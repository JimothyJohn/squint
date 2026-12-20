//! Frame sources and the capture hub.
//!
//! Exactly one thread owns the camera. Everything else (the MJPEG stream, the
//! Scan button, `watch`, `snap`, `scan`) reads the latest frame from the
//! [`Hub`]. Never open the device anywhere else.

use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use image::RgbImage;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{ApiBackend, CameraIndex, RequestedFormat, RequestedFormatType};
use nokhwa::Camera;

/// Where frames come from.
#[derive(Debug, Clone)]
pub enum SourceSpec {
    /// Camera by index into [`list_devices`].
    Camera(u32),
    /// A still image replayed as a feed. For working on the UI and pipeline
    /// where no camera is reachable (e.g. over SSH).
    Still(PathBuf),
}

pub struct Frame {
    pub seq: u64,
    pub image: RgbImage,
}

#[derive(Default)]
struct State {
    latest: Option<Arc<Frame>>,
    error: Option<String>,
}

#[derive(Clone)]
pub struct Hub {
    inner: Arc<(Mutex<State>, Condvar)>,
    pub description: String,
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A poisoned lock only means a reader panicked mid-read; the state is
        // a pair of Options and is still coherent.
        self.inner.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn publish(&self, image: RgbImage) {
        let mut st = self.lock();
        let seq = st.latest.as_ref().map_or(1, |f| f.seq + 1);
        st.latest = Some(Arc::new(Frame { seq, image }));
        st.error = None;
        self.inner.1.notify_all();
    }

    fn fail(&self, msg: String) {
        let mut st = self.lock();
        st.error = Some(msg);
        self.inner.1.notify_all();
    }

    /// The capture thread's last error, if it is currently failing.
    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    pub fn latest(&self) -> Option<Arc<Frame>> {
        self.lock().latest.clone()
    }

    /// Blocks until a frame newer than `after` arrives.
    pub fn next(&self, after: u64, timeout: Duration) -> Result<Arc<Frame>> {
        let deadline = Instant::now() + timeout;
        let mut st = self.lock();
        loop {
            if let Some(f) = &st.latest {
                if f.seq > after {
                    return Ok(f.clone());
                }
            }
            if let Some(e) = &st.error {
                bail!("capture failed: {e}");
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                bail!("no frame from {} within {:?}", self.description, timeout);
            }
            st = self
                .inner
                .1
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// A frame taken after the sensor has had time to settle.
    pub fn settled(&self) -> Result<Arc<Frame>> {
        let first = self.next(0, Duration::from_secs(20))?;
        // Skip a few frames so auto exposure is not mid-adjustment.
        self.next(first.seq + 4, Duration::from_secs(10))
    }
}

pub struct Device {
    pub index: u32,
    pub name: String,
    pub description: String,
}

pub fn list_devices() -> Result<Vec<Device>> {
    let found = nokhwa::query(ApiBackend::AVFoundation).context("enumerating cameras")?;
    Ok(found
        .into_iter()
        .enumerate()
        .map(|(i, info)| Device {
            index: match info.index() {
                CameraIndex::Index(n) => *n,
                CameraIndex::String(_) => i as u32,
            },
            name: info.human_name(),
            description: info.description().to_string(),
        })
        .collect())
}

const PERMISSION_HELP: &str = "camera access is not authorized for this process. macOS only \
grants it from the desktop session: run squint from Terminal on the Mac itself (or as a \
LaunchAgent, see README) and approve the camera prompt once. An SSH session cannot be granted \
camera access.";

fn ensure_permission() -> Result<()> {
    if nokhwa::nokhwa_check() {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    nokhwa::nokhwa_initialize(move |granted| {
        if let Ok(tx) = tx.lock() {
            // The receiver may have timed out and gone; nothing to do then.
            let _ = tx.send(granted);
        }
    });
    match rx.recv_timeout(Duration::from_secs(120)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(anyhow!(PERMISSION_HELP)),
        Err(_) => Err(anyhow!(
            "timed out waiting for the camera permission prompt. {PERMISSION_HELP}"
        )),
    }
}

/// Starts the capture thread and returns the hub it publishes to.
pub fn start(spec: SourceSpec) -> Result<Hub> {
    match spec {
        SourceSpec::Still(path) => {
            let image = image::open(&path)
                .with_context(|| format!("reading {}", path.display()))?
                .to_rgb8();
            let hub = Hub {
                inner: Arc::default(),
                description: format!("still image {}", path.display()),
            };
            let feed = hub.clone();
            thread::Builder::new()
                .name("still-feed".into())
                .spawn(move || loop {
                    feed.publish(image.clone());
                    thread::sleep(Duration::from_millis(200));
                })?;
            Ok(hub)
        }
        SourceSpec::Camera(index) => {
            ensure_permission()?;
            let name = list_devices()?
                .into_iter()
                .find(|d| d.index == index)
                .map(|d| d.name)
                .ok_or_else(|| anyhow!("no camera with index {index}; see `squint devices`"))?;
            let hub = Hub {
                inner: Arc::default(),
                description: format!("camera {index} ({name})"),
            };
            let feed = hub.clone();
            // The camera handle is not Send, so it is created on its thread;
            // the open result comes back over a channel.
            let (tx, rx) = mpsc::channel::<Result<String>>();
            thread::Builder::new()
                .name("capture".into())
                .spawn(move || capture_loop(index, &feed, &tx))?;
            let format = rx
                .recv_timeout(Duration::from_secs(30))
                .context("camera did not open within 30 s")??;
            eprintln!("capturing from {}: {format}", hub.description);
            Ok(hub)
        }
    }
}

fn open_camera(index: u32) -> Result<Camera> {
    // Full sensor resolution: the frame rate is whatever the device offers
    // there.
    let requested =
        RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution);
    let mut camera = Camera::new(CameraIndex::Index(index), requested)
        .with_context(|| format!("opening camera {index}"))?;
    camera.open_stream().context("starting the camera stream")?;
    Ok(camera)
}

fn capture_loop(index: u32, hub: &Hub, opened: &mpsc::Sender<Result<String>>) {
    let mut camera = match open_camera(index) {
        Ok(c) => {
            let _ = opened.send(Ok(c.camera_format().to_string()));
            c
        }
        Err(e) => {
            let _ = opened.send(Err(e));
            return;
        }
    };
    let mut failures = 0u32;
    loop {
        let frame = camera
            .frame()
            .and_then(|buf| buf.decode_image::<RgbFormat>());
        match frame {
            Ok(image) => {
                failures = 0;
                hub.publish(image);
            }
            Err(e) => {
                failures += 1;
                if failures >= 30 {
                    hub.fail(format!("{e} ({failures} consecutive failures)"));
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}
