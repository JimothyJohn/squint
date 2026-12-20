//! Black-box helpers for the `squint` binary: temp dirs, running the binary,
//! rendered input images, a minimal HTTP/1.1 client and a server guard that
//! always stops the server it started, by pid.

#![allow(dead_code)]

#[path = "../../../squint-core/tests/common/mod.rs"]
pub mod render;

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use image::GrayImage;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const BIN: &str = env!("CARGO_BIN_EXE_squint");

/// The README's symbology names (Telepen is no longer one).
pub const SYMBOLOGIES: [&str; 18] = [
    "Code128",
    "Code39",
    "Code93",
    "EAN13",
    "EAN8",
    "UPCA",
    "UPCE",
    "ITF",
    "Codabar",
    "DataBar",
    "DataBarExpanded",
    "DataMatrix",
    "QR",
    "MicroQR",
    "rMQR",
    "PDF417",
    "Aztec",
    "MaxiCode",
];

/// The README's pass names ("How decoding works" step 2).
pub const VARIANTS: [&str; 11] = [
    "raw",
    "contrast",
    "down2",
    "down3",
    "down4",
    "sharpen",
    "threshold",
    "invert",
    "rot45",
    "rot135",
    "deskew",
];

/// A directory under the system temp dir, removed on drop.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "squint-cli-test-{}-{tag}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("create temp dir");
        Self(p)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn join(&self, s: &str) -> PathBuf {
        self.0.join(s)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn squint(args: &[&str], cwd: &Path) -> Output {
    // Spawned under the socket lock (see `NET`), waited for outside it.
    let child = {
        let _guard = net_lock();
        Command::new(BIN)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run squint")
    };
    child.wait_with_output().expect("wait for squint")
}

pub fn describe(o: &Output) -> String {
    format!(
        "status {:?}\n--- stdout\n{}\n--- stderr\n{}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A label with a QR code and a Code128, the two codes `LABEL_CODES` lists.
pub fn label_image() -> GrayImage {
    use render::*;
    let mut img = canvas(1000, 520, 240);
    paste(&mut img, &render_case(&case("QR"), 4), 40, 40);
    paste(&mut img, &render_case(&case("Code128"), 3), 300, 330);
    img
}

pub fn label_codes() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = ["QR", "Code128"]
        .iter()
        .map(|n| {
            let c = render::case(n);
            (c.name.to_string(), c.accept[0].to_string())
        })
        .collect();
    v.sort();
    v
}

pub fn blank_image() -> GrayImage {
    render::canvas(640, 480, 235)
}

pub fn save(img: &GrayImage, path: &Path) {
    img.save(path).expect("save png");
}

pub fn jsonl(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON ({e}): {l}")))
        .collect()
}

pub fn symbols_of(record: &Value) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = record["symbols"]
        .as_array()
        .unwrap_or_else(|| panic!("no symbols array: {record}"))
        .iter()
        .map(|s| {
            (
                s["symbology"].as_str().unwrap_or_default().to_string(),
                s["text"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Checks a record against README schema 1. `image_size` is checked when
/// given; returns a list of violations.
pub fn schema_violations(r: &Value, image_size: Option<(u32, u32)>) -> Vec<String> {
    let mut e = Vec::new();
    let Some(obj) = r.as_object() else {
        return vec![format!("not an object: {r}")];
    };
    let allowed = [
        "schema",
        "scan_id",
        "timestamp",
        "station_id",
        "image_sha256",
        "image_path",
        "image_size",
        "decode_ms",
        "symbols",
    ];
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            e.push(format!("unexpected key {k:?}"));
        }
    }
    for k in allowed.iter().filter(|k| **k != "image_path") {
        if !obj.contains_key(*k) {
            e.push(format!("missing key {k:?}"));
        }
    }
    if r["schema"] != 1 {
        e.push(format!("schema is {}", r["schema"]));
    }
    match r["scan_id"].as_str() {
        Some(id) if is_uuid_v7(id) => {}
        other => e.push(format!("scan_id {other:?} is not a UUID v7")),
    }
    match r["timestamp"].as_str() {
        Some(t) if is_rfc3339_utc(t) => {}
        other => e.push(format!("timestamp {other:?} is not RFC 3339 UTC")),
    }
    match r["station_id"].as_str() {
        Some(s) if !s.is_empty() => {}
        other => e.push(format!("station_id {other:?}")),
    }
    match r["image_sha256"].as_str() {
        Some(h)
            if h.len() == 64
                && h.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => {}
        other => e.push(format!(
            "image_sha256 {other:?} is not 64 lowercase hex digits"
        )),
    }
    if let Some(p) = obj.get("image_path") {
        if !(p.is_string() || p.is_null()) {
            e.push(format!("image_path {p}"));
        }
    }
    match r["image_size"].as_array() {
        Some(a) if a.len() == 2 && a.iter().all(|v| v.as_u64().is_some_and(|n| n > 0)) => {
            if let Some((w, h)) = image_size {
                if a[0] != w || a[1] != h {
                    e.push(format!("image_size {a:?}, image is {w}x{h}"));
                }
            }
        }
        other => e.push(format!("image_size {other:?}")),
    }
    if r["decode_ms"].as_u64().is_none() {
        e.push(format!(
            "decode_ms {} is not a non-negative integer",
            r["decode_ms"]
        ));
    }
    match r["symbols"].as_array() {
        None => e.push("symbols is not an array".into()),
        Some(syms) => {
            for s in syms {
                let keys: Vec<_> = s
                    .as_object()
                    .map(|o| o.keys().cloned().collect())
                    .unwrap_or_default();
                let mut keys = keys;
                keys.sort();
                if keys != ["bbox", "symbology", "text", "variant"] {
                    e.push(format!("symbol keys {keys:?}: {s}"));
                }
                if !s["symbology"]
                    .as_str()
                    .is_some_and(|n| SYMBOLOGIES.contains(&n))
                {
                    e.push(format!("symbology not a README name: {s}"));
                }
                if !s["variant"].as_str().is_some_and(|n| VARIANTS.contains(&n)) {
                    e.push(format!("variant not a README pass: {s}"));
                }
                if !s["text"].is_string() {
                    e.push(format!("text not a string: {s}"));
                }
                match s["bbox"].as_array() {
                    Some(b) if b.len() == 4 && b.iter().all(|v| v.as_u64().is_some()) => {
                        if let Some((w, h)) = image_size {
                            let n: Vec<u64> = b.iter().filter_map(Value::as_u64).collect();
                            if n[0] + n[2] > w as u64 || n[1] + n[3] > h as u64 {
                                e.push(format!("bbox leaves the {w}x{h} image: {s}"));
                            }
                        }
                    }
                    _ => e.push(format!("bbox not [x, y, w, h] integers: {s}")),
                }
            }
        }
    }
    e
}

fn is_uuid_v7(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
        && b.iter().enumerate().all(|(i, c)| {
            [8, 13, 18, 23].contains(&i) || c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
        })
        && b[14] == b'7'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

/// `YYYY-MM-DDTHH:MM:SS[.frac](Z|+00:00)`.
fn is_rfc3339_utc(s: &str) -> bool {
    let (body, ok_tz) = if let Some(b) = s.strip_suffix('Z') {
        (b, true)
    } else if let Some(b) = s.strip_suffix("+00:00") {
        (b, true)
    } else {
        (s, false)
    };
    if !ok_tz || body.len() < 19 {
        return false;
    }
    let b = body.as_bytes();
    let digits = |r: std::ops::Range<usize>| r.into_iter().all(|i| b[i].is_ascii_digit());
    let frac_ok = body.len() == 19 || (b[19] == b'.' && body.len() > 20 && digits(20..body.len()));
    digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19)
        && frac_ok
}

/// Serialises creating sockets with spawning children, within this test
/// process.
///
/// On macOS, std creates a socket and marks it close-on-exec in a second
/// step. A child spawned by another test thread between the two inherits the
/// socket. When that socket is `free_port`'s probe listener, it is then bound
/// to 127.0.0.1:P and listening inside an unrelated `squint serve`, where
/// nothing accepts on it. The real server for P binds 0.0.0.0:P beside it,
/// connections to 127.0.0.1:P prefer the more specific phantom, sit in its
/// queue, and are reset when its holder is killed (seen: `serve` tests
/// failing with ConnectionReset about once in 20 runs).
static NET: Mutex<()> = Mutex::new(());

fn net_lock() -> MutexGuard<'static, ()> {
    NET.lock().unwrap_or_else(|e| e.into_inner())
}

/// A port nothing was using a moment ago (bound and released).
///
/// Probed on 0.0.0.0, the address `squint serve` binds. A 127.0.0.1 probe
/// can return a port that a long-lived connection holds on a LAN address
/// (seen: sockets in CLOSE_WAIT on 10.0.0.10 from another program); that
/// port is free on loopback but not on the wildcard, and the server then
/// fails with "Address already in use".
pub fn free_port() -> u16 {
    let _guard = net_lock();
    TcpListener::bind("0.0.0.0:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port()
}

fn connect(port: u16, timeout: Duration) -> std::io::Result<TcpStream> {
    let _guard = net_lock();
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), timeout)
}

/// A running `squint serve`; killed (by pid) and reaped on drop.
pub struct Server {
    pub child: Child,
    pub port: u16,
    pub log: PathBuf,
}

impl Server {
    pub fn start(args: &[&str], cwd: &Path, port: u16) -> Self {
        let err = cwd.join("serve.stderr");
        let out = cwd.join("serve.stdout");
        let (stdout, stderr) = (
            fs::File::create(&out).expect("stdout file"),
            fs::File::create(&err).expect("stderr file"),
        );
        let child = {
            let _guard = net_lock();
            Command::new(BIN)
                .arg("serve")
                .args(["--port", &port.to_string()])
                .args(args)
                .current_dir(cwd)
                .stdin(Stdio::null())
                .stdout(stdout)
                .stderr(stderr)
                .spawn()
                .expect("spawn squint serve")
        };
        let mut s = Server {
            child,
            port,
            log: err,
        };
        // Ready means: our child printed its start line (it does so only once
        // it holds the port; on a bind error it exits instead), it is still
        // running, and the port accepts. A connect alone could reach a
        // different process.
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(Some(status)) = s.child.try_wait() {
                panic!("serve exited early ({status}): {}", s.stderr());
            }
            let started = fs::read_to_string(&out)
                .map(|o| o.contains("squint serve:"))
                .unwrap_or(false);
            if started && connect(port, Duration::from_secs(1)).is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "serve never listened: {}",
                s.stderr()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        s
    }

    pub fn stderr(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    pub fn get(&self, path: &str) -> Response {
        http(self.port, "GET", path, &[])
    }

    pub fn post(&self, path: &str) -> Response {
        http(self.port, "POST", path, &[])
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("body is not JSON ({e}): {}", self.text()))
    }
}

/// One request, raw path sent as given (no normalisation), `Connection: close`.
pub fn http(port: u16, method: &str, path: &str, body: &[u8]) -> Response {
    let mut s = connect(port, Duration::from_secs(10)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(60)))
        .expect("timeout");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    // Head and body in one write, as clients send small requests. Written
    // separately, a body that arrives after the server has answered from the
    // headers and closed draws a TCP reset, which can discard the response
    // (seen on refused methods; reported, not asserted here).
    let mut msg = req.into_bytes();
    msg.extend_from_slice(body);
    s.write_all(&msg).expect("write request");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("read response");
    parse_response(&raw)
}

/// Reads at most `limit` bytes of a response that may never end (a stream).
pub fn http_prefix(port: u16, path: &str, limit: usize) -> Vec<u8> {
    let mut s = connect(port, Duration::from_secs(10)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(30)))
        .expect("timeout");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    s.write_all(req.as_bytes()).expect("write");
    let mut out = Vec::new();
    let mut buf = [0u8; 16384];
    while out.len() < limit {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => panic!("reading {path}: {e} after {} bytes", out.len()),
        }
    }
    out
}

fn parse_response(raw: &[u8]) -> Response {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no header end in {:?}", String::from_utf8_lossy(raw)));
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("bad status line {status_line:?}"));
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let mut body = raw[end + 4..].to_vec();
    let chunked = headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.eq_ignore_ascii_case("chunked")
    });
    if chunked {
        body = dechunk(&body);
    }
    Response {
        status,
        headers,
        body,
    }
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(nl) = b.windows(2).position(|w| w == b"\r\n") {
        let size_str = String::from_utf8_lossy(&b[..nl]);
        let size = usize::from_str_radix(size_str.split(';').next().unwrap_or("0").trim(), 16)
            .unwrap_or(0);
        b = &b[nl + 2..];
        if size == 0 || b.len() < size {
            break;
        }
        out.extend_from_slice(&b[..size]);
        b = &b[(size + 2).min(b.len())..];
    }
    out
}

/// Polls `f` until it returns `Some`, or panics with `what` after `secs`.
pub fn wait_for<T>(secs: u64, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}
