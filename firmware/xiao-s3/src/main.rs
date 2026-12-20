//! Capture-only camera view for the Seeed XIAO ESP32-S3 Sense.
//!
//! A troubleshooting aid for camera placement and focus. It never decodes
//! anything. Two modes, chosen at build time:
//!
//! * Wi-Fi (credentials in `cfg.toml` or SQUINT_WIFI_SSID/SQUINT_WIFI_PSK):
//!   HTTP server with `/`, `/frame.jpg`, `/stream.mjpg`; the IP is printed
//!   on the serial console.
//! * USB serial (no credentials): a frame every ~half second as
//!   `SQFRAME <len> <width> <height> <sensor-pid-hex>\n<jpeg bytes>\n`,
//!   read by `scripts/esp-frame.py`.

use std::error::Error;
use std::io::Write;
use std::sync::Mutex;
use std::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::http::server::{Configuration as HttpConfig, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write as _;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::camera as cam;
use esp_idf_svc::sys::{self, esp};
use esp_idf_svc::wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};

// Pin map: Seeed XIAO ESP32S3 Sense, CAMERA_MODEL_XIAO_ESP32S3 in
// https://github.com/espressif/arduino-esp32/blob/master/libraries/ESP32/examples/Camera/CameraWebServer/camera_pins.h
// (read 2026-12-19). Seeed wiki: https://wiki.seeedstudio.com/xiao_esp32s3_camera_usage/
const PIN_XCLK: i32 = 10;
const PIN_SIOD: i32 = 40;
const PIN_SIOC: i32 = 39;
const PIN_Y9: i32 = 48;
const PIN_Y8: i32 = 11;
const PIN_Y7: i32 = 12;
const PIN_Y6: i32 = 14;
const PIN_Y5: i32 = 16;
const PIN_Y4: i32 = 18;
const PIN_Y3: i32 = 17;
const PIN_Y2: i32 = 15;
const PIN_VSYNC: i32 = 38;
const PIN_HREF: i32 = 47;
const PIN_PCLK: i32 = 13;

const WIFI_SSID: Option<&str> = option_env!("SQUINT_WIFI_SSID");
const WIFI_PSK: Option<&str> = option_env!("SQUINT_WIFI_PSK");

static CAM_LOCK: Mutex<()> = Mutex::new(());

const INDEX_HTML: &str = "<!doctype html><meta charset=utf-8><title>squint camera</title>\
<body style=\"margin:0;background:#111;color:#ccc;font:14px sans-serif\">\
<p style=\"margin:8px\">Capture only (placement/focus). <a style=\"color:#8cf\" href=\"/frame.jpg\">frame.jpg</a></p>\
<img src=\"/stream.mjpg\" style=\"max-width:100%\"></body>";

/// One camera frame buffer; returned to the driver on drop.
struct Frame(*mut cam::camera_fb_t);

impl Frame {
    fn get() -> Result<Frame, Box<dyn Error>> {
        let fb = unsafe { cam::esp_camera_fb_get() };
        if fb.is_null() {
            return Err("camera returned no frame".into());
        }
        Ok(Frame(fb))
    }
    fn data(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts((*self.0).buf, (*self.0).len) }
    }
    fn size(&self) -> (usize, usize) {
        unsafe { ((*self.0).width, (*self.0).height) }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { cam::esp_camera_fb_return(self.0) }
    }
}

fn camera_init() -> Result<u16, Box<dyn Error>> {
    let mut cfg: cam::camera_config_t = unsafe { std::mem::zeroed() };
    cfg.pin_pwdn = -1;
    cfg.pin_reset = -1;
    cfg.pin_xclk = PIN_XCLK;
    cfg.__bindgen_anon_1.pin_sccb_sda = PIN_SIOD;
    cfg.__bindgen_anon_2.pin_sccb_scl = PIN_SIOC;
    cfg.pin_d7 = PIN_Y9;
    cfg.pin_d6 = PIN_Y8;
    cfg.pin_d5 = PIN_Y7;
    cfg.pin_d4 = PIN_Y6;
    cfg.pin_d3 = PIN_Y5;
    cfg.pin_d2 = PIN_Y4;
    cfg.pin_d1 = PIN_Y3;
    cfg.pin_d0 = PIN_Y2;
    cfg.pin_vsync = PIN_VSYNC;
    cfg.pin_href = PIN_HREF;
    cfg.pin_pclk = PIN_PCLK;
    cfg.xclk_freq_hz = 20_000_000;
    cfg.ledc_timer = sys::ledc_timer_t_LEDC_TIMER_0;
    cfg.ledc_channel = sys::ledc_channel_t_LEDC_CHANNEL_0;
    cfg.pixel_format = cam::pixformat_t_PIXFORMAT_JPEG;
    cfg.frame_size = cam::framesize_t_FRAMESIZE_UXGA; // 1600x1200
    cfg.jpeg_quality = 12;
    cfg.fb_count = 2;
    cfg.fb_location = cam::camera_fb_location_t_CAMERA_FB_IN_PSRAM;
    cfg.grab_mode = cam::camera_grab_mode_t_CAMERA_GRAB_LATEST;
    cfg.sccb_i2c_port = -1;
    esp!(unsafe { cam::esp_camera_init(&cfg) })?;
    let sensor = unsafe { cam::esp_camera_sensor_get() };
    if sensor.is_null() {
        return Err("no sensor after init".into());
    }
    Ok(unsafe { (*sensor).id.PID })
}

fn serial_loop(pid: u16) -> ! {
    // Keep ESP_LOG output out of the binary stream.
    unsafe { sys::esp_log_level_set(c"*".as_ptr(), sys::esp_log_level_t_ESP_LOG_NONE) };
    let mut out = std::io::stdout().lock();
    loop {
        if let Ok(f) = Frame::get() {
            let (w, h) = f.size();
            let _ = write!(out, "\nSQFRAME {} {} {} {:x}\n", f.data().len(), w, h, pid);
            let _ = out.write_all(f.data());
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn wifi_loop(ssid: &str, psk: &str, pid: u16) -> Result<(), Box<dyn Error>> {
    let p = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;
    let mut wifi = BlockingWifi::wrap(EspWifi::new(p.modem, sysloop.clone(), Some(nvs))?, sysloop)?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: ssid.try_into().map_err(|_| "ssid too long")?,
        password: psk.try_into().map_err(|_| "psk too long")?,
        auth_method: if psk.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
        ..Default::default()
    }))?;
    wifi.start()?;
    wifi.connect()?;
    wifi.wait_netif_up()?;

    let mut server = EspHttpServer::new(&HttpConfig { stack_size: 10240, ..Default::default() })?;
    server.fn_handler::<Box<dyn Error>, _>("/", Method::Get, |req| {
        req.into_response(200, None, &[("Content-Type", "text/html")])?
            .write_all(INDEX_HTML.as_bytes())?;
        Ok(())
    })?;
    server.fn_handler::<Box<dyn Error>, _>("/frame.jpg", Method::Get, |req| {
        let _g = CAM_LOCK.lock().map_err(|_| "camera lock poisoned")?;
        let f = Frame::get()?;
        req.into_response(200, None, &[("Content-Type", "image/jpeg"), ("Cache-Control", "no-store")])?
            .write_all(f.data())?;
        Ok(())
    })?;
    server.fn_handler::<Box<dyn Error>, _>("/stream.mjpg", Method::Get, |req| {
        let mut resp = req.into_response(
            200,
            None,
            &[("Content-Type", "multipart/x-mixed-replace;boundary=frame"), ("Cache-Control", "no-store")],
        )?;
        loop {
            let _g = CAM_LOCK.lock().map_err(|_| "camera lock poisoned")?;
            let f = Frame::get()?;
            let head = format!("--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", f.data().len());
            // A closed browser tab surfaces as a write error: end the stream.
            if resp.write_all(head.as_bytes()).is_err()
                || resp.write_all(f.data()).is_err()
                || resp.write_all(b"\r\n").is_err()
            {
                return Ok(());
            }
        }
    })?;

    loop {
        let ip = wifi.wifi().sta_netif().get_ip_info()?.ip;
        println!("squint camera: sensor pid 0x{pid:x}; http://{ip}/  (/frame.jpg, /stream.mjpg)");
        std::thread::sleep(Duration::from_secs(5));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    sys::link_patches();
    println!("squint xiao-s3 capture-only firmware");
    let pid = camera_init()?;
    let name = match pid {
        0x26 => "OV2640",
        0x3660 => "OV3660",
        _ => "unknown",
    };
    println!("camera ok: sensor pid 0x{pid:x} ({name}), UXGA JPEG");
    match WIFI_SSID {
        Some(ssid) => wifi_loop(ssid, WIFI_PSK.unwrap_or(""), pid),
        None => {
            println!("no Wi-Fi credentials built in: streaming frames over USB serial");
            serial_loop(pid)
        }
    }
}
