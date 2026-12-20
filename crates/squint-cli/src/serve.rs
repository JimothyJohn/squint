//! `squint serve`: the web UI.
//!
//! A LAN-only development tool with no authentication. It binds every
//! interface so a laptop on the same network can see the camera; never expose
//! it beyond the local network.

use std::convert::Infallible;
use std::io::Cursor;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use squint_core::{Mode, Symbol};
use tokio::sync::watch as tokio_watch;
use tokio_stream::wrappers::WatchStream;
use tokio_stream::StreamExt;

use crate::record::{self, ScanRecord};
use crate::site;
use crate::source::Hub;
use crate::watch::Stability;

const PAGE: &str = include_str!("ui.html");
const BOUNDARY: &str = "squintframe";
/// Live view is a preview: capped in size and frame rate.
const PREVIEW_MAX_WIDTH: u32 = 1280;
const PREVIEW_INTERVAL: Duration = Duration::from_millis(125);

#[derive(Clone, Default, Serialize)]
struct Live {
    seq: u64,
    image_size: [u32; 2],
    decode_ms: u64,
    symbols: Vec<Symbol>,
}

struct App {
    hub: Hub,
    log: PathBuf,
    images: PathBuf,
    live: Mutex<Live>,
    preview: tokio_watch::Sender<Option<Bytes>>,
}

type Shared = Arc<App>;

fn lan_ip() -> Option<String> {
    // Connecting a UDP socket sends nothing; it only asks the OS which local
    // address routes outward.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

pub fn run(hub: Hub, port: u16, log: PathBuf, images: PathBuf, watch: bool) -> Result<()> {
    let (preview, _) = tokio_watch::channel(None);
    let app = Arc::new(App {
        hub,
        log,
        images,
        live: Mutex::new(Live::default()),
        preview,
    });

    let for_preview = app.clone();
    thread::Builder::new()
        .name("preview".into())
        .spawn(move || preview_loop(&for_preview))?;
    let for_live = app.clone();
    thread::Builder::new()
        .name("live-decode".into())
        .spawn(move || live_loop(&for_live, watch))?;

    let router = Router::new()
        .route("/", get(page))
        .route("/stream.mjpg", get(stream))
        .route("/frame.png", get(current_frame))
        .route("/scans.jsonl", get(download_log))
        .route("/frames/{name}", get(saved_frame))
        .route("/api/live", get(live))
        .route("/api/log", get(log_tail))
        .route("/api/scan", post(scan))
        .route("/docs", get(site::redirect))
        .route("/docs/", get(site::index))
        .route("/docs/{*path}", get(site::file))
        .with_state(app.clone());

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("starting the async runtime")?;
    runtime.block_on(async move {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("binding {addr}"))?;
        // With --port 0 the OS picks the port: report the one actually bound.
        let port = listener.local_addr().map_or(port, |a| a.port());
        let host = lan_ip().unwrap_or_else(record::station_id);
        println!("squint serve: http://{host}:{port}/  (LAN-only, no auth)");
        println!("source: {}", app.hub.description);
        println!(
            "log: {}  frames: {}",
            app.log.display(),
            app.images.display()
        );
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                // If the signal handler cannot be installed, run until killed.
                if tokio::signal::ctrl_c().await.is_err() {
                    std::future::pending::<()>().await;
                }
            })
            .await
            .context("serving")
    })
}

/// Encodes a reduced JPEG of each new frame while anyone is watching.
fn preview_loop(app: &App) {
    let mut seq = 0;
    loop {
        if app.preview.receiver_count() == 0 {
            thread::sleep(Duration::from_millis(200));
            continue;
        }
        let started = Instant::now();
        let Ok(frame) = app.hub.next(seq, Duration::from_secs(5)) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        seq = frame.seq;
        let (w, h) = frame.image.dimensions();
        let mut jpeg = Cursor::new(Vec::new());
        let encoded = if w > PREVIEW_MAX_WIDTH {
            let nh = (u64::from(h) * u64::from(PREVIEW_MAX_WIDTH) / u64::from(w)).max(1) as u32;
            let small =
                image::imageops::resize(&frame.image, PREVIEW_MAX_WIDTH, nh, FilterType::Triangle);
            JpegEncoder::new_with_quality(&mut jpeg, 75).encode_image(&small)
        } else {
            JpegEncoder::new_with_quality(&mut jpeg, 75).encode_image(&frame.image)
        };
        if encoded.is_ok() {
            app.preview
                .send_replace(Some(Bytes::from(jpeg.into_inner())));
        }
        thread::sleep(PREVIEW_INTERVAL.saturating_sub(started.elapsed()));
    }
}

/// Decodes the newest frame over and over for the overlay, and (with
/// `--watch`) appends a record when a new code set is stable in view.
fn live_loop(app: &App, watch: bool) {
    let mut stability = Stability::default();
    let mut seq = 0;
    loop {
        let Ok(frame) = app.hub.next(seq, Duration::from_secs(5)) else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };
        seq = frame.seq;
        let gray = record::to_gray(&frame.image);
        let (symbols, decode_ms) = record::decode_gray(&gray, Mode::Fallback);
        let stable = watch && stability.observe(&symbols);
        {
            let mut live = app.live.lock().unwrap_or_else(|e| e.into_inner());
            *live = Live {
                seq,
                image_size: [frame.image.width(), frame.image.height()],
                decode_ms,
                symbols,
            };
        }
        if stable {
            let saved = record::scan_frame(&frame.image, Some(&app.images))
                .and_then(|rec| record::append(&app.log, &rec));
            if let Err(e) = saved {
                eprintln!("watch: could not record scan: {e:#}");
            }
        }
    }
}

async fn page() -> Html<&'static str> {
    Html(PAGE)
}

async fn stream(State(app): State<Shared>) -> Response {
    let frames = WatchStream::new(app.preview.subscribe()).filter_map(|jpeg| {
        let jpeg = jpeg?;
        let mut part = Vec::with_capacity(jpeg.len() + 96);
        part.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                jpeg.len()
            )
            .as_bytes(),
        );
        part.extend_from_slice(&jpeg);
        part.extend_from_slice(b"\r\n");
        Some(Ok::<_, Infallible>(Bytes::from(part)))
    });
    (
        [
            (
                header::CONTENT_TYPE,
                format!("multipart/x-mixed-replace; boundary={BOUNDARY}"),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Body::from_stream(frames),
    )
        .into_response()
}

#[derive(Serialize)]
struct LiveReply {
    #[serde(flatten)]
    live: Live,
    source: String,
    error: Option<String>,
}

async fn live(State(app): State<Shared>) -> Json<LiveReply> {
    let live = app.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Json(LiveReply {
        live,
        source: app.hub.description.clone(),
        error: app.hub.error(),
    })
}

fn failure(e: impl std::fmt::Display) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response()
}

async fn scan(State(app): State<Shared>) -> Response {
    let work = tokio::task::spawn_blocking(move || -> Result<ScanRecord> {
        // A frame captured after the button was pressed, not a stale one.
        let after = app.hub.latest().map_or(0, |f| f.seq);
        let frame = app.hub.next(after, Duration::from_secs(10))?;
        let rec = record::scan_frame(&frame.image, Some(&app.images))?;
        record::append(&app.log, &rec)?;
        Ok(rec)
    })
    .await;
    match work {
        Ok(Ok(rec)) => Json(rec).into_response(),
        Ok(Err(e)) => failure(format!("{e:#}")),
        Err(e) => failure(e),
    }
}

#[derive(Deserialize)]
struct TailQuery {
    n: Option<usize>,
}

async fn log_tail(State(app): State<Shared>, Query(q): Query<TailQuery>) -> Response {
    let n = q.n.unwrap_or(50).min(1000);
    match tokio::task::spawn_blocking(move || record::tail(&app.log, n)).await {
        Ok(records) => Json(records).into_response(),
        Err(e) => failure(e),
    }
}

async fn current_frame(State(app): State<Shared>) -> Response {
    let work = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let frame = app.hub.next(0, Duration::from_secs(10))?;
        record::encode_png(&frame.image)
    })
    .await;
    match work {
        Ok(Ok(png)) => ([(header::CONTENT_TYPE, "image/png")], png).into_response(),
        Ok(Err(e)) => failure(format!("{e:#}")),
        Err(e) => failure(e),
    }
}

async fn download_log(State(app): State<Shared>) -> Response {
    let body = tokio::fs::read(&app.log).await.unwrap_or_default();
    ([(header::CONTENT_TYPE, "application/x-ndjson")], body).into_response()
}

/// Saved frames are named `<scan_id>.png`. Anything else is refused, so the
/// name can never reach outside the frames directory.
fn is_frame_name(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|stem| {
        !stem.is_empty()
            && stem.len() <= 64
            && stem.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    })
}

async fn saved_frame(State(app): State<Shared>, UrlPath(name): UrlPath<String>) -> Response {
    if !is_frame_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(app.images.join(&name)).await {
        Ok(png) => ([(header::CONTENT_TYPE, "image/png")], png).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
