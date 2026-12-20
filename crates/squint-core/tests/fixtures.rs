//! Decode over the real captures in `fixtures/images/`, checked against the
//! hand-written `fixtures/expected/<stem>.json` (README "Expected files").
//!
//! Two tests, reported separately:
//! * `fixtures_report_no_wrong_values`: nothing decoded that the expected file
//!   does not list. A value listed once but reported twice counts as wrong (a
//!   phantom second code); list a value twice when it is in view twice.
//! * `fixtures_find_every_expected_symbol`: every listed symbol was decoded.
//!
//! Both fail, rather than skip, on fixture-set problems: an image with no
//! expected file, an expected file with no image, an unreadable image or a
//! malformed expected file. An empty or absent fixture set passes with a
//! message on stderr saying nothing was checked.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use squint_core::{decode, DecodeOptions, GrayFrame};

const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "bmp"];

#[derive(Default, Debug)]
struct Report {
    checked: usize,
    wrong: Vec<String>,
    missed: Vec<String>,
    problems: Vec<String>,
}

fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn expected_symbols(path: &Path) -> Result<Vec<(String, String)>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    let list = v
        .get("symbols")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{}: no \"symbols\" array", path.display()))?;
    list.iter()
        .map(|s| {
            match (
                s.get("symbology").and_then(Value::as_str),
                s.get("text").and_then(Value::as_str),
            ) {
                (Some(sym), Some(text)) => Ok((sym.to_string(), text.to_string())),
                _ => Err(format!(
                    "{}: entry without string symbology/text: {s}",
                    path.display()
                )),
            }
        })
        .collect()
}

fn check(images: &Path, expected: &Path) -> Report {
    let mut r = Report::default();
    let mut stems = Vec::new();
    // Git keeps no empty directories: a fresh clone has no fixtures/images.
    if !images.exists() {
        return r;
    }
    let mut entries: Vec<PathBuf> = match fs::read_dir(images) {
        Ok(d) => d.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(e) => {
            r.problems
                .push(format!("cannot read {}: {e}", images.display()));
            return r;
        }
    };
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !IMAGE_EXTS.contains(&ext.as_str()) {
            r.problems
                .push(format!("{name}: not an image ({IMAGE_EXTS:?})"));
            continue;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        stems.push(stem.clone());
        let exp_path = expected.join(format!("{stem}.json"));
        if !exp_path.exists() {
            r.problems.push(format!(
                "{name}: no expected file {} (write it by hand from the object)",
                exp_path.display()
            ));
            continue;
        }
        let want = match expected_symbols(&exp_path) {
            Ok(w) => w,
            Err(e) => {
                r.problems.push(e);
                continue;
            }
        };
        let img = match image::open(&path) {
            Ok(i) => i.to_luma8(),
            Err(e) => {
                r.problems.push(format!("{name}: unreadable: {e}"));
                continue;
            }
        };
        let frame = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("frame");
        let got = decode(frame, &DecodeOptions::default());
        r.checked += 1;
        let mut budget: HashMap<(String, String), usize> = HashMap::new();
        for w in &want {
            *budget.entry(w.clone()).or_default() += 1;
        }
        let mut left = budget.clone();
        for s in &got {
            let key = (s.symbology.clone(), s.text.clone());
            match left.get_mut(&key) {
                Some(n) if *n > 0 => *n -= 1,
                Some(_) => r.wrong.push(format!(
                    "{name}: {} {:?} reported more often than listed ({}x) at {:?} by {}",
                    s.symbology, s.text, budget[&key], s.bbox, s.variant
                )),
                None => r.wrong.push(format!(
                    "{name}: WRONG VALUE {} {:?} at {:?} by {}",
                    s.symbology, s.text, s.bbox, s.variant
                )),
            }
        }
        for ((sym, text), n) in left {
            if n > 0 {
                r.missed
                    .push(format!("{name}: missed {sym} {text:?} ({n}x)"));
            }
        }
    }
    if let Ok(d) = fs::read_dir(expected) {
        for e in d.flatten() {
            let p = e.path();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.starts_with('.') {
                continue;
            }
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if p.extension().and_then(|e| e.to_str()) != Some("json") || !stems.contains(&stem) {
                r.problems
                    .push(format!("expected/{name}: no matching image in images/"));
            }
        }
    }
    r.missed.sort();
    r
}

fn real() -> Report {
    let root = fixtures_root();
    let r = check(&root.join("images"), &root.join("expected"));
    if r.checked == 0 && r.problems.is_empty() {
        eprintln!(
            "fixtures: no images in {}: nothing was checked",
            root.join("images").display()
        );
    } else {
        eprintln!("fixtures: {} image(s) checked", r.checked);
    }
    r
}

#[test]
fn fixtures_report_no_wrong_values() {
    let r = real();
    let mut errs = r.problems.clone();
    errs.extend(r.wrong.iter().cloned());
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn fixtures_find_every_expected_symbol() {
    let r = real();
    let mut errs = r.problems.clone();
    errs.extend(r.missed.iter().cloned());
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// The checker itself: a temporary fixture set with a known-good image, a
/// wrong expectation, a missing expectation and an orphan. Guards against the
/// two real tests passing for the wrong reason once captures arrive.
#[test]
fn harness_flags_bad_fixture_sets() {
    use common::*;
    let dir = std::env::temp_dir().join(format!("squint-fixtures-{}", std::process::id()));
    let (images, expected) = (dir.join("images"), dir.join("expected"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&images).expect("mkdir");
    fs::create_dir_all(&expected).expect("mkdir");
    let qr = case("QR");
    let mut img = canvas(500, 500, 240);
    paste(&mut img, &render_case(&qr, 4), 60, 60);
    img.save(images.join("good.png")).expect("save");
    fs::write(
        expected.join("good.json"),
        format!(
            r#"{{"symbols": [{{"symbology": "QR", "text": "{}"}}]}}"#,
            qr.accept[0]
        ),
    )
    .expect("write");

    let r = check(&images, &expected);
    assert_eq!(
        (r.checked, r.wrong.len(), r.missed.len(), r.problems.len()),
        (1, 0, 0, 0),
        "{r:?}"
    );

    // The decoder's correct read is not what the file says: wrong + missed.
    fs::write(
        expected.join("good.json"),
        r#"{"symbols": [{"symbology": "QR", "text": "something else"}]}"#,
    )
    .expect("write");
    let r = check(&images, &expected);
    assert_eq!((r.wrong.len(), r.missed.len()), (1, 1), "{r:?}");

    // Listed twice, decoded once: missed, not wrong.
    fs::write(
        expected.join("good.json"),
        format!(
            r#"{{"symbols": [{{"symbology": "QR", "text": "{0}"}}, {{"symbology": "QR", "text": "{0}"}}]}}"#,
            qr.accept[0]
        ),
    )
    .expect("write");
    let r = check(&images, &expected);
    assert_eq!((r.wrong.len(), r.missed.len()), (0, 1), "{r:?}");

    // An image with no expected file, an orphan expected file, a stray file
    // and a malformed expected file are all problems.
    img.save(images.join("unlabelled.png")).expect("save");
    fs::write(expected.join("orphan.json"), r#"{"symbols": []}"#).expect("write");
    fs::write(images.join("notes.txt"), "x").expect("write");
    fs::write(expected.join("good.json"), "{not json").expect("write");
    let r = check(&images, &expected);
    assert_eq!(r.problems.len(), 4, "{r:?}");
    let _ = fs::remove_dir_all(&dir);
}
