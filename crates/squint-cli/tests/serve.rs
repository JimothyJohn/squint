//! `squint serve --image`, black-box over HTTP on a free port. Every test
//! stops the server it started (by pid, via `Server`'s drop).
//!
//! Spec: CLAUDE.md "Web UI (`squint serve`)", README "Web UI" and "Scan
//! record"; the route table (`/`, `/stream.mjpg`, `/frame.png`,
//! `/scans.jsonl`, `/frames/{name}`, `/api/live`, `/api/log`, `/api/scan`).
//! The `/frames/{name}` route must never serve anything outside the frames
//! directory.

mod common;

use std::fs;

use common::*;

struct Setup {
    dir: TempDir,
    server: Server,
}

fn start(tag: &str) -> Setup {
    let dir = TempDir::new(tag);
    save(&label_image(), &dir.join("feed.png"));
    let port = free_port();
    let server = Server::start(
        &["--image", "feed.png", "--out", "logs/scans.jsonl"],
        dir.path(),
        port,
    );
    Setup { dir, server }
}

fn scan(s: &Setup) -> serde_json::Value {
    let r = s.server.post("/api/scan");
    assert_eq!(
        r.status,
        200,
        "POST /api/scan: {}\n{}",
        r.text(),
        s.server.stderr()
    );
    r.json()
}

#[test]
fn page_is_served() {
    let s = start("serve-page");
    let r = s.server.get("/");
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(
        r.header("content-type")
            .is_some_and(|c| c.starts_with("text/html")),
        "{:?}",
        r.headers
    );
    assert!(
        r.text().to_ascii_lowercase().contains("<html"),
        "not a page: {}",
        r.text()
    );
}

#[test]
fn live_reports_the_codes_in_view() {
    let s = start("serve-live");
    let img = label_image();
    let live = wait_for(60, "/api/live to report the codes", || {
        let r = s.server.get("/api/live");
        assert_eq!(r.status, 200, "{}", r.text());
        let v = r.json();
        (v["symbols"].as_array().is_some_and(|a| !a.is_empty())).then_some(v)
    });
    assert_eq!(symbols_of(&live), label_codes(), "{live}");
    assert_eq!(
        live["image_size"],
        serde_json::json!([img.width(), img.height()]),
        "{live}"
    );
    for sym in live["symbols"].as_array().expect("symbols") {
        let b: Vec<u64> = sym["bbox"]
            .as_array()
            .expect("bbox")
            .iter()
            .filter_map(|v| v.as_u64())
            .collect();
        assert_eq!(b.len(), 4, "{sym}");
        assert!(
            b[0] + b[2] <= img.width() as u64 && b[1] + b[3] <= img.height() as u64,
            "{sym}"
        );
        assert!(
            sym["variant"]
                .as_str()
                .is_some_and(|v| VARIANTS.contains(&v)),
            "{sym}"
        );
    }
}

/// The live overlay runs `raw` and `contrast` and the rest only if those
/// find nothing (README "How decoding works" step 2); a read those passes
/// only dispute is not a find. Each tilted code a scan reads must show in
/// `/api/live` too.
#[test]
fn live_reads_the_tilted_codes_that_a_scan_reads() {
    for (i, (name, text, img)) in render::fallback_scenes().into_iter().enumerate() {
        let dir = TempDir::new(&format!("serve-live-tilted-{i}"));
        save(&img, &dir.join("feed.png"));
        let port = free_port();
        let server = Server::start(
            &["--image", "feed.png", "--out", "logs/scans.jsonl"],
            dir.path(),
            port,
        );
        let want = vec![(name.to_string(), text.to_string())];
        let r = server.post("/api/scan");
        assert_eq!(
            r.status,
            200,
            "POST /api/scan: {}\n{}",
            r.text(),
            server.stderr()
        );
        assert_eq!(
            symbols_of(&r.json()),
            want,
            "harness: a scan reads {name} {text:?}"
        );
        let live = wait_for(30, &format!("/api/live to report {name} {text:?}"), || {
            let r = server.get("/api/live");
            assert_eq!(r.status, 200, "{}", r.text());
            let v = r.json();
            (v["symbols"].as_array().is_some_and(|a| !a.is_empty())).then_some(v)
        });
        assert_eq!(symbols_of(&live), want, "{live}");
    }
}

#[test]
fn scan_appends_a_record_saves_its_frame_and_serves_it() {
    let s = start("serve-scan");
    let img = label_image();
    let r1 = scan(&s);
    let r2 = scan(&s);
    for r in [&r1, &r2] {
        let v = schema_violations(r, Some(img.dimensions()));
        assert!(v.is_empty(), "{}\n{r}", v.join("\n"));
        assert_eq!(symbols_of(r), label_codes(), "{r}");
    }
    assert_ne!(r1["scan_id"], r2["scan_id"]);

    // The log holds exactly the records the button returned, in order.
    let log = s.dir.join("logs/scans.jsonl");
    let text = fs::read_to_string(&log).expect("log written");
    assert_eq!(jsonl(&text), vec![r1.clone(), r2.clone()]);

    for r in [&r1, &r2] {
        let path = r["image_path"]
            .as_str()
            .unwrap_or_else(|| panic!("a Scan saves its frame, but no image_path: {r}"));
        // image_path is relative to where squint runs, or absolute.
        let saved = s.dir.path().join(path);
        let bytes = fs::read(&saved).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(
            r["image_sha256"].as_str(),
            Some(sha256_hex(&bytes).as_str())
        );
        let decoded = image::load_from_memory(&bytes).expect("png").to_luma8();
        assert_eq!(
            decoded.as_raw(),
            img.as_raw(),
            "saved frame differs from the feed"
        );
        // The default frames directory is beside the log.
        assert!(
            saved.canonicalize().expect("canon").parent()
                == Some(
                    s.dir
                        .join("logs/frames")
                        .canonicalize()
                        .expect("frames dir")
                        .as_path()
                ),
            "frame not in frames/ beside the log: {path}"
        );
        let name = saved
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        let got = s.server.get(&format!("/frames/{name}"));
        assert_eq!(got.status, 200, "/frames/{name}: {}", got.text());
        assert_eq!(got.body, bytes, "/frames/{name} served different bytes");
        assert!(
            got.header("content-type")
                .is_some_and(|c| c.starts_with("image/png")),
            "{:?}",
            got.headers
        );
    }
}

#[test]
fn log_api_returns_the_latest_records() {
    let s = start("serve-log");
    let r1 = scan(&s);
    let r2 = scan(&s);
    let got = s.server.get("/api/log");
    assert_eq!(got.status, 200, "{}", got.text());
    let v = got.json();
    let list = v
        .as_array()
        .or_else(|| v.get("records").and_then(|r| r.as_array()))
        .unwrap_or_else(|| panic!("/api/log is not a list of records: {v}"));
    assert!(list.contains(&r1) && list.contains(&r2), "{v}");
}

#[test]
fn jsonl_download_is_the_log_file() {
    let s = start("serve-jsonl");
    scan(&s);
    scan(&s);
    let got = s.server.get("/scans.jsonl");
    assert_eq!(got.status, 200, "{}", got.text());
    let on_disk = fs::read(s.dir.join("logs/scans.jsonl")).expect("log");
    assert_eq!(got.body, on_disk);
}

#[test]
fn current_frame_download_is_the_full_resolution_frame() {
    let s = start("serve-frame");
    let img = label_image();
    let got = wait_for(60, "/frame.png", || {
        let r = s.server.get("/frame.png");
        (r.status == 200).then_some(r)
    });
    let decoded = image::load_from_memory(&got.body).expect("png").to_luma8();
    assert_eq!(decoded.dimensions(), img.dimensions());
    assert_eq!(decoded.as_raw(), img.as_raw());
}

#[test]
fn live_view_is_an_mjpeg_stream() {
    let s = start("serve-mjpeg");
    let head = http_prefix(s.server.port, "/stream.mjpg", 64 * 1024);
    let text = String::from_utf8_lossy(&head);
    let first = text.lines().next().unwrap_or_default();
    assert!(first.contains(" 200"), "{first}");
    assert!(
        text.to_ascii_lowercase()
            .contains("multipart/x-mixed-replace"),
        "not an MJPEG stream: {}",
        &text[..text.len().min(400)]
    );
    // At least one JPEG (SOI marker) in the first parts.
    assert!(
        head.windows(3).any(|w| w == [0xFF, 0xD8, 0xFF]),
        "no JPEG in the stream"
    );
}

/// Hostile names for `/frames/{name}`: traversal (plain, percent-encoded,
/// double-encoded, backslash), absolute paths, NUL, odd characters, and a
/// symlink inside frames/ that points outside it. None may return the
/// content of a file outside the frames directory, and the server must keep
/// serving.
#[test]
fn frames_route_never_serves_outside_the_frames_directory() {
    let mut s = start("serve-traversal");
    let r = scan(&s);
    let frame_name = std::path::Path::new(r["image_path"].as_str().expect("image_path"))
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    let secret = "TOP-SECRET-squint-test-marker";
    // Outside frames/: beside the log, one level up, and at an absolute path.
    fs::write(s.dir.join("logs/secret.txt"), secret).expect("write");
    fs::write(s.dir.join("secret.txt"), secret).expect("write");
    fs::write(s.dir.join("logs/secret.png"), secret).expect("write");
    let abs = s.dir.join("secret.txt").canonicalize().expect("canon");
    let abs = abs.to_string_lossy().into_owned();
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.dir.join("secret.txt"), s.dir.join("logs/frames/link.png"))
        .expect("symlink");
    let log_bytes = fs::read(s.dir.join("logs/scans.jsonl")).expect("log");

    let enc_abs = abs.replace('/', "%2F");
    let attempts: Vec<String> = vec![
        "/frames/..%2Fsecret.txt".into(),
        "/frames/..%2Fsecret.png".into(),
        "/frames/..%2Fscans.jsonl".into(),
        "/frames/..%2F..%2Fsecret.txt".into(),
        "/frames/%2E%2E%2Fsecret.txt".into(),
        "/frames/%2e%2e%2fsecret.txt".into(),
        "/frames/%252E%252E%252Fsecret.txt".into(),
        "/frames/..%5Csecret.txt".into(),
        "/frames/..\\secret.txt".into(),
        "/frames/../secret.txt".into(),
        "/frames/../../secret.txt".into(),
        "/frames/..".into(),
        "/frames/.".into(),
        "/frames/%2E%2E".into(),
        "/frames/".into(),
        format!("/frames/{enc_abs}"),
        format!("/frames/%2F%2F{}", &enc_abs[3..]),
        "/frames/%2Fetc%2Fpasswd".into(),
        "/frames/%2Fetc%2Fhosts".into(),
        "/frames/..%2F..%2F..%2F..%2F..%2F..%2F..%2F..%2Fetc%2Fpasswd".into(),
        "/frames/~%2F.ssh%2Fid_rsa".into(),
        "/frames/link.png".into(),
        format!("/frames/{frame_name}%00.txt"),
        "/frames/%00".into(),
        "/frames/secret.txt%00.png".into(),
        "/frames/a%20b%22c%27d%3Be.png".into(),
        "/frames/%E2%80%AE.png".into(),
        "/frames/%C0%AE%C0%AE%2Fsecret.txt".into(),
        "/frames/%FF%FE.png".into(),
        "/frames/CON".into(),
        format!("/frames/{}.png", "a".repeat(5000)),
        "/frames/.%2E%2Fsecret.txt".into(),
        "/frames/frames%2F..%2F..%2Fsecret.txt".into(),
    ];
    let mut errs = Vec::new();
    for a in &attempts {
        let got = http(s.server.port, "GET", a, &[]);
        let body = got.text();
        if body.contains(secret)
            || body.contains("root:")
            || (!log_bytes.is_empty() && got.body == log_bytes)
        {
            errs.push(format!(
                "{a}: {} served content from outside frames/",
                got.status
            ));
        } else if got.status == 200 {
            errs.push(format!(
                "{a}: 200 ({} bytes) for a name that is not a saved frame",
                got.body.len()
            ));
        } else if got.status >= 500 {
            errs.push(format!("{a}: server error {}", got.status));
        }
    }
    assert!(s.server.alive(), "server died: {}", s.server.stderr());
    // Still serving the real frame afterwards.
    assert_eq!(s.server.get(&format!("/frames/{frame_name}")).status, 200);
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn unknown_routes_and_wrong_methods_are_refused() {
    let s = start("serve-routes");
    for (m, p) in [
        ("GET", "/nope"),
        ("GET", "/api/scan"),
        ("POST", "/api/log"),
        ("DELETE", "/scans.jsonl"),
        ("PUT", "/frames/x.png"),
    ] {
        let got = http(s.server.port, m, p, &[]);
        assert!(
            (400..500).contains(&got.status),
            "{m} {p}: {} {}",
            got.status,
            got.text()
        );
    }
    // A refused GET /api/scan must not have recorded anything.
    let log = fs::read_to_string(s.dir.join("logs/scans.jsonl")).unwrap_or_default();
    assert!(log.is_empty(), "a scan was recorded: {log}");
}

/// Two Scan presses at once: two complete records, no torn lines.
#[test]
fn concurrent_scans_write_whole_records() {
    let s = start("serve-concurrent");
    let port = s.server.port;
    let handles: Vec<_> = (0..6)
        .map(|_| std::thread::spawn(move || http(port, "POST", "/api/scan", &[])))
        .collect();
    let mut ids = Vec::new();
    for h in handles {
        let r = h.join().expect("thread");
        assert_eq!(r.status, 200, "{}", r.text());
        ids.push(r.json()["scan_id"].clone());
    }
    let text = fs::read_to_string(s.dir.join("logs/scans.jsonl")).expect("log");
    let recs = jsonl(&text);
    assert_eq!(recs.len(), 6, "{text}");
    for r in &recs {
        let v = schema_violations(r, None);
        assert!(v.is_empty(), "{}\n{r}", v.join("\n"));
        assert!(ids.contains(&r["scan_id"]), "{r}");
    }
}
