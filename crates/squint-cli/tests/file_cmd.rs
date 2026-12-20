//! `squint file`, black-box: records are schema 1 with the input file's hash,
//! `--out` appends, `--report` exits 2 exactly when a decoded value is not in
//! the expected file.
//!
//! Spec: README "Use", "Scan record (schema 1)", "Expected files", and the
//! `--report` paragraph; `squint file --help`.

mod common;

use std::fs;

use common::*;

#[test]
fn file_prints_one_schema_1_record_with_the_file_hash() {
    let dir = TempDir::new("file-record");
    let img = label_image();
    let p = dir.join("label.png");
    save(&img, &p);
    let o = squint(&["file", "label.png"], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
    assert_eq!(recs.len(), 1, "{}", describe(&o));
    let r = &recs[0];
    let v = schema_violations(r, Some(img.dimensions()));
    assert!(v.is_empty(), "{}\n{r}", v.join("\n"));
    assert_eq!(
        r["image_sha256"].as_str(),
        Some(sha256_hex(&fs::read(&p).expect("read")).as_str()),
        "hash must be of the input file's bytes"
    );
    assert_eq!(symbols_of(r), label_codes(), "{r}");
}

#[test]
fn file_on_several_images_prints_one_record_each_in_order() {
    let dir = TempDir::new("file-many");
    // Four inputs told apart by size, the first and last byte-identical.
    let label = label_image();
    let mut wide = render::canvas(label.width() + 100, label.height() + 80, 240);
    render::paste(&mut wide, &label, 50, 40);
    save(&label, &dir.join("a.png"));
    save(&blank_image(), &dir.join("b.png"));
    save(&wide, &dir.join("c.png"));
    let o = squint(&["file", "a.png", "b.png", "c.png", "a.png"], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
    assert_eq!(recs.len(), 4, "{}", describe(&o));
    let sizes: Vec<_> = recs.iter().map(|r| r["image_size"].clone()).collect();
    assert_eq!(
        sizes,
        [
            serde_json::json!([label.width(), label.height()]),
            serde_json::json!([640, 480]),
            serde_json::json!([wide.width(), wide.height()]),
            serde_json::json!([label.width(), label.height()]),
        ],
        "records not in argument order"
    );
    assert_eq!(symbols_of(&recs[0]), label_codes());
    assert!(symbols_of(&recs[1]).is_empty(), "{}", recs[1]);
    assert_eq!(symbols_of(&recs[2]), label_codes());
    assert_eq!(symbols_of(&recs[3]), label_codes());
    let mut ids: Vec<_> = recs
        .iter()
        .map(|r| r["scan_id"].as_str().unwrap_or("").to_string())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4, "scan_id must differ per record: {ids:?}");
    // Identical bytes, identical hash; different bytes, different hash.
    assert_eq!(recs[0]["image_sha256"], recs[3]["image_sha256"]);
    assert_ne!(recs[0]["image_sha256"], recs[1]["image_sha256"]);
    assert_ne!(recs[0]["image_sha256"], recs[2]["image_sha256"]);
}

#[test]
fn file_with_no_codes_is_a_record_with_no_symbols() {
    let dir = TempDir::new("file-blank");
    save(&blank_image(), &dir.join("blank.png"));
    let o = squint(&["file", "blank.png"], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0]["symbols"], serde_json::json!([]), "{}", recs[0]);
}

#[test]
fn file_reads_jpeg_and_bmp_too() {
    let dir = TempDir::new("file-formats");
    let img = label_image();
    img.save(dir.join("l.bmp")).expect("bmp");
    img.save(dir.join("l.jpg")).expect("jpg");
    let o = squint(&["file", "l.bmp", "l.jpg"], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
    assert_eq!(recs.len(), 2);
    for (r, name) in recs.iter().zip(["l.bmp", "l.jpg"]) {
        assert_eq!(
            r["image_sha256"].as_str(),
            Some(sha256_hex(&fs::read(dir.join(name)).expect("read")).as_str())
        );
        assert_eq!(symbols_of(r), label_codes(), "{name}: {r}");
    }
}

#[test]
fn file_out_appends_and_never_truncates() {
    let dir = TempDir::new("file-out");
    save(&label_image(), &dir.join("a.png"));
    let log = dir.join("scans.jsonl");
    let prior = "{\"schema\":1,\"note\":\"written before\"}\n";
    fs::write(&log, prior).expect("seed log");
    let o1 = squint(&["file", "a.png", "--out", "scans.jsonl"], dir.path());
    assert!(o1.status.success(), "{}", describe(&o1));
    let o2 = squint(
        &["file", "a.png", "a.png", "--out", "scans.jsonl"],
        dir.path(),
    );
    assert!(o2.status.success(), "{}", describe(&o2));
    let text = fs::read_to_string(&log).expect("read log");
    assert!(text.starts_with(prior), "existing content changed:\n{text}");
    assert!(text.ends_with('\n'), "last record not newline-terminated");
    let recs = jsonl(&text[prior.len()..]);
    assert_eq!(recs.len(), 3, "{text}");
    for r in &recs {
        let v = schema_violations(r, None);
        assert!(v.is_empty(), "{}\n{r}", v.join("\n"));
    }
    // The log carries the same records that went to stdout.
    let printed: Vec<_> = jsonl(&String::from_utf8_lossy(&o1.stdout))
        .into_iter()
        .chain(jsonl(&String::from_utf8_lossy(&o2.stdout)))
        .collect();
    assert_eq!(recs, printed);
}

#[test]
fn file_out_creates_a_missing_log() {
    let dir = TempDir::new("file-out-new");
    save(&blank_image(), &dir.join("a.png"));
    let o = squint(&["file", "a.png", "--out", "new.jsonl"], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    let recs = jsonl(&fs::read_to_string(dir.join("new.jsonl")).expect("log created"));
    assert_eq!(recs.len(), 1);
}

#[test]
fn file_rejects_missing_and_non_image_inputs() {
    let dir = TempDir::new("file-bad");
    fs::write(dir.join("junk.png"), b"this is not a png").expect("write");
    fs::write(dir.join("empty.png"), b"").expect("write");
    for name in ["missing.png", "junk.png", "empty.png"] {
        let o = squint(&["file", name], dir.path());
        assert!(!o.status.success(), "{name}: {}", describe(&o));
        assert!(
            o.stdout.is_empty(),
            "{name}: a record was printed: {}",
            describe(&o)
        );
        assert!(!o.stderr.is_empty(), "{name}: no error message");
        assert!(
            o.status.code() != Some(2),
            "{name}: exit 2 is reserved for a wrong value"
        );
    }
    let o = squint(&["file"], dir.path());
    assert!(!o.status.success(), "no image arguments: {}", describe(&o));
}

/// Lays out `images/label.png` and `expected/label.json` (the README layout).
fn report_dir(expected: &str) -> TempDir {
    let dir = TempDir::new("report");
    fs::create_dir_all(dir.join("images")).expect("mkdir");
    fs::create_dir_all(dir.join("expected")).expect("mkdir");
    save(&label_image(), &dir.join("images/label.png"));
    fs::write(dir.join("expected/label.json"), expected).expect("write");
    dir
}

fn expected_json(codes: &[(String, String)]) -> String {
    let items: Vec<_> = codes
        .iter()
        .map(|(s, t)| serde_json::json!({"symbology": s, "text": t}))
        .collect();
    serde_json::json!({ "symbols": items }).to_string()
}

#[test]
fn report_exits_0_when_every_value_is_expected() {
    let dir = report_dir(&expected_json(&label_codes()));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(0), "{}", describe(&o));
}

#[test]
fn report_exits_0_on_a_miss_alone() {
    let mut codes = label_codes();
    codes.push(("DataMatrix".into(), "not in the image".into()));
    let dir = report_dir(&expected_json(&codes));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(
        o.status.code(),
        Some(0),
        "a miss is not a wrong value: {}",
        describe(&o)
    );
}

#[test]
fn report_exits_2_when_a_value_contradicts_the_expected_file() {
    let mut codes = label_codes();
    codes[0].1.push('X');
    let dir = report_dir(&expected_json(&codes));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(2), "{}", describe(&o));
}

#[test]
fn report_exits_2_when_the_symbology_contradicts_the_expected_file() {
    let codes: Vec<_> = label_codes()
        .into_iter()
        .map(|(s, t)| {
            (
                if s == "QR" {
                    "DataMatrix".to_string()
                } else {
                    s
                },
                t,
            )
        })
        .collect();
    let dir = report_dir(&expected_json(&codes));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(2), "{}", describe(&o));
}

#[test]
fn report_exits_2_when_the_expected_file_lists_nothing() {
    let dir = report_dir(r#"{"symbols": []}"#);
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(2), "{}", describe(&o));
}

#[test]
fn report_takes_expected_dir_from_the_flag() {
    // The default location says "wrong", the flag's says "right": the flag wins.
    let dir = report_dir(r#"{"symbols": []}"#);
    fs::create_dir_all(dir.join("elsewhere")).expect("mkdir");
    fs::write(
        dir.join("elsewhere/label.json"),
        expected_json(&label_codes()),
    )
    .expect("write");
    let o = squint(
        &[
            "file",
            "--report",
            "--expected",
            "elsewhere",
            "images/label.png",
        ],
        dir.path(),
    );
    assert_eq!(o.status.code(), Some(0), "{}", describe(&o));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(2), "{}", describe(&o));
}

#[test]
fn report_over_several_images_exits_2_if_any_is_wrong() {
    let dir = report_dir(&expected_json(&label_codes()));
    save(&label_image(), &dir.join("images/other.png"));
    fs::write(dir.join("expected/other.json"), r#"{"symbols": []}"#).expect("write");
    let o = squint(
        &["file", "--report", "images/label.png", "images/other.png"],
        dir.path(),
    );
    assert_eq!(o.status.code(), Some(2), "{}", describe(&o));
}

#[test]
fn report_on_a_blank_image_with_an_empty_expected_file_exits_0() {
    let dir = report_dir(r#"{"symbols": []}"#);
    save(&blank_image(), &dir.join("images/label.png"));
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_eq!(o.status.code(), Some(0), "{}", describe(&o));
}

/// A malformed expected file cannot vouch for anything: it must not be read as
/// "everything expected" (exit 0 with a wrong value let through).
#[test]
fn report_with_a_malformed_expected_file_does_not_pass() {
    let dir = report_dir("{not json");
    let o = squint(&["file", "--report", "images/label.png"], dir.path());
    assert_ne!(o.status.code(), Some(0), "{}", describe(&o));
}

/// README: Telepen is not decoded. A Telepen-only image, intact or with the
/// two round-1 damages (black scratch: panicked; right fifth torn: read as
/// UPCE), gives a record with no symbols and exit 0.
#[test]
fn file_on_telepen_images_reports_no_symbols() {
    use render::*;
    let dir = TempDir::new("file-telepen");
    let sym = render_case(&TELEPEN, 3);
    let (w, h) = sym.dimensions();
    let mut scratched = sym.clone();
    let mut torn = sym.clone();
    for x in 0..w {
        for y in h / 2 - 2..h / 2 + 2 {
            scratched.put_pixel(x, y, image::Luma([0]));
        }
        if x >= w * 4 / 5 {
            for y in 0..h {
                torn.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    let names = ["intact.png", "scratched.png", "torn.png"];
    for (name, s) in names.iter().zip([&sym, &scratched, &torn]) {
        let mut img = canvas(w + 200, h + 200, 240);
        paste(&mut img, s, 100, 100);
        save(&img, &dir.join(name));
    }
    let o = squint(&["file", names[0], names[1], names[2]], dir.path());
    assert!(o.status.success(), "{}", describe(&o));
    assert!(
        !String::from_utf8_lossy(&o.stderr).contains("panicked"),
        "{}",
        describe(&o)
    );
    let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
    assert_eq!(recs.len(), 3, "{}", describe(&o));
    for (r, name) in recs.iter().zip(names) {
        assert_eq!(r["symbols"], serde_json::json!([]), "{name}: {r}");
    }
}
