//! Camera commands fed a still image (`--image`), the only way to run them
//! without a camera: `scan` appends a record and saves the frame it used,
//! `snap` writes the frame, `watch` emits one record for a stable code set and
//! not again while it stays.
//!
//! Spec: CLAUDE.md "CLI (phase 1)" ("Every camera command can save the frame
//! it used"), README "Use" and "Scan record (schema 1)" (`image_sha256` of the
//! PNG saved for a camera scan); `--help` of each command.

mod common;

use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use common::*;

#[test]
fn scan_appends_a_record_and_saves_the_frame_it_decoded() {
    let dir = TempDir::new("scan");
    let img = label_image();
    save(&img, &dir.join("feed.png"));
    let prior = "{\"schema\":1,\"note\":\"written before\"}\n";
    fs::write(dir.join("scans.jsonl"), prior).expect("seed log");
    for _ in 0..2 {
        let o = squint(
            &[
                "scan",
                "--image",
                "feed.png",
                "--out",
                "scans.jsonl",
                "--save-images",
                "frames",
            ],
            dir.path(),
        );
        assert!(o.status.success(), "{}", describe(&o));
    }
    let text = fs::read_to_string(dir.join("scans.jsonl")).expect("log");
    assert!(
        text.starts_with(prior),
        "existing log content changed:\n{text}"
    );
    let recs = jsonl(&text[prior.len()..]);
    assert_eq!(recs.len(), 2, "{text}");
    assert_ne!(recs[0]["scan_id"], recs[1]["scan_id"]);
    for r in &recs {
        let v = schema_violations(r, Some(img.dimensions()));
        assert!(v.is_empty(), "{}\n{r}", v.join("\n"));
        assert_eq!(symbols_of(r), label_codes(), "{r}");
        let path = r["image_path"]
            .as_str()
            .unwrap_or_else(|| panic!("--save-images given but no image_path: {r}"));
        let saved = dir.path().join(path);
        let bytes = fs::read(&saved).unwrap_or_else(|e| panic!("image_path {path}: {e}"));
        assert!(
            saved
                .canonicalize()
                .expect("canon")
                .starts_with(dir.join("frames").canonicalize().expect("canon")),
            "frame saved outside --save-images: {path}"
        );
        assert_eq!(
            r["image_sha256"].as_str(),
            Some(sha256_hex(&bytes).as_str()),
            "image_sha256 must be the hash of the saved PNG"
        );
        let frame = image::load_from_memory(&bytes)
            .expect("saved frame decodes")
            .to_luma8();
        assert_eq!(frame.dimensions(), img.dimensions());
        assert_eq!(
            frame.as_raw(),
            img.as_raw(),
            "saved frame differs from the frame fed in"
        );
    }
    assert_ne!(
        recs[0]["image_path"], recs[1]["image_path"],
        "second scan overwrote the first frame"
    );
}

#[test]
fn scan_without_save_images_still_appends_a_valid_record() {
    let dir = TempDir::new("scan-nosave");
    let img = label_image();
    save(&img, &dir.join("feed.png"));
    let o = squint(
        &["scan", "--image", "feed.png", "--out", "log.jsonl"],
        dir.path(),
    );
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&fs::read_to_string(dir.join("log.jsonl")).expect("log"));
    assert_eq!(recs.len(), 1);
    let v = schema_violations(&recs[0], Some(img.dimensions()));
    assert!(v.is_empty(), "{}\n{}", v.join("\n"), recs[0]);
    assert_eq!(symbols_of(&recs[0]), label_codes());
}

#[test]
fn scan_of_a_blank_feed_records_no_symbols() {
    let dir = TempDir::new("scan-blank");
    save(&blank_image(), &dir.join("feed.png"));
    let o = squint(
        &["scan", "--image", "feed.png", "--out", "log.jsonl"],
        dir.path(),
    );
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&fs::read_to_string(dir.join("log.jsonl")).expect("log"));
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0]["symbols"], serde_json::json!([]));
}

#[test]
fn scan_with_a_missing_feed_fails_without_writing_a_record() {
    let dir = TempDir::new("scan-missing");
    let o = squint(
        &["scan", "--image", "nope.png", "--out", "log.jsonl"],
        dir.path(),
    );
    assert!(!o.status.success(), "{}", describe(&o));
    let log = fs::read_to_string(dir.join("log.jsonl")).unwrap_or_default();
    assert!(log.is_empty(), "a record was written: {log}");
}

#[test]
fn snap_writes_the_frame() {
    let dir = TempDir::new("snap");
    let img = label_image();
    save(&img, &dir.join("feed.png"));
    let o = squint(
        &["snap", "--image", "feed.png", "-o", "out.png"],
        dir.path(),
    );
    assert!(o.status.success(), "{}", describe(&o));
    let got = image::open(dir.join("out.png"))
        .expect("snap output decodes")
        .to_luma8();
    assert_eq!(got.dimensions(), img.dimensions());
    assert_eq!(
        got.as_raw(),
        img.as_raw(),
        "snapped frame differs from the feed"
    );
}

/// `watch` on a still feed: one record once the code set is stable, and no
/// second record while the same codes stay in view. The feed never changes,
/// so any later record is a repeat whenever it arrives; the 3 s window only
/// bounds how long the test looks for one.
#[test]
fn watch_emits_one_record_for_a_code_set_that_stays() {
    let dir = TempDir::new("watch");
    let img = label_image();
    save(&img, &dir.join("feed.png"));
    let mut child = Command::new(BIN)
        .args([
            "watch",
            "--image",
            "feed.png",
            "--out",
            "w.jsonl",
            "--save-images",
            "frames",
        ])
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(fs::File::create(dir.join("w.stdout")).expect("stdout"))
        .stderr(fs::File::create(dir.join("w.stderr")).expect("stderr"))
        .spawn()
        .expect("spawn watch");
    struct Kill<'a>(&'a mut std::process::Child);
    impl Drop for Kill<'_> {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let guard = Kill(&mut child);
    let log = dir.join("w.jsonl");
    let first = wait_for(60, "the first watch record", || {
        let t = fs::read_to_string(&log).ok()?;
        let recs = jsonl(&t);
        (!recs.is_empty()).then(|| recs[0].clone())
    });
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        matches!(guard.0.try_wait(), Ok(None)),
        "watch exited: {}",
        fs::read_to_string(dir.join("w.stderr")).unwrap_or_default()
    );
    drop(guard);
    let recs = jsonl(&fs::read_to_string(&log).expect("log"));
    assert_eq!(
        recs.len(),
        1,
        "a repeat record for an unchanged code set: {recs:?}"
    );
    let v = schema_violations(&first, Some(img.dimensions()));
    assert!(v.is_empty(), "{}\n{first}", v.join("\n"));
    assert_eq!(symbols_of(&first), label_codes());
    let path = first["image_path"]
        .as_str()
        .unwrap_or_else(|| panic!("--save-images given but no image_path: {first}"));
    let bytes = fs::read(dir.path().join(path)).expect("saved watch frame");
    assert_eq!(
        first["image_sha256"].as_str(),
        Some(sha256_hex(&bytes).as_str())
    );
    // stdout carries the same record.
    let out = jsonl(&fs::read_to_string(dir.join("w.stdout")).unwrap_or_default());
    assert_eq!(out, recs, "stdout and the log disagree");
}

/// "A record is emitted when a new non-empty code set is stable": a feed with
/// no codes never produces one.
#[test]
fn watch_emits_nothing_for_an_empty_view() {
    let dir = TempDir::new("watch-empty");
    save(&blank_image(), &dir.join("feed.png"));
    let mut child = Command::new(BIN)
        .args(["watch", "--image", "feed.png", "--out", "w.jsonl"])
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn watch");
    std::thread::sleep(Duration::from_secs(4));
    let still_running = matches!(child.try_wait(), Ok(None));
    let _ = child.kill();
    let _ = child.wait();
    assert!(still_running, "watch exited on an empty view");
    let log = fs::read_to_string(dir.join("w.jsonl")).unwrap_or_default();
    assert!(log.trim().is_empty(), "record for an empty view: {log}");
}
