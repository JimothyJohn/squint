//! `squint parse`, black-box: reads scan records (JSON Lines) from files or
//! stdin and writes each to stdout, with a `data` key on each symbol whose
//! text declares its syntax (with `--prefix`, also a leading data identifier)
//! and every other field with the value it had. The logs are not changed.
//! Key order is not kept (docs/parse.md), so records compare as values.
//!
//! Spec: docs/parse.md; `squint parse --help`.

mod common;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::*;
use serde_json::{json, Value};

/// Runs `squint parse` with `args` in `cwd`, feeding `stdin`.
fn parse_cmd(args: &[&str], cwd: &Path, stdin: &[u8]) -> Output {
    let mut child = Command::new(BIN)
        .arg("parse")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run squint parse");
    let mut input = child.stdin.take().expect("stdin");
    let bytes = stdin.to_vec();
    // Written from a thread so a large input cannot deadlock against stdout.
    let writer = std::thread::spawn(move || {
        let _ = input.write_all(&bytes);
    });
    let out = child.wait_with_output().expect("wait for squint parse");
    writer.join().expect("stdin writer");
    out
}

fn stdout_records(o: &Output) -> Vec<Value> {
    assert!(o.status.success(), "{}", describe(o));
    assert!(
        !String::from_utf8_lossy(&o.stderr).contains("panicked"),
        "{}",
        describe(o)
    );
    jsonl(&String::from_utf8_lossy(&o.stdout))
}

fn line(v: &Value) -> String {
    format!("{v}\n")
}

/// A record shaped like `squint file`'s, around the given symbols.
fn record(n: u64, symbols: Value) -> Value {
    json!({
        "schema": 1,
        "scan_id": format!("0190a1b2-c3d4-7e5f-8a9b-{n:012}"),
        "timestamp": "2026-12-19T10:00:00Z",
        "station_id": "bench-a",
        "image_sha256": "0".repeat(64),
        "image_size": [640, 480],
        "decode_ms": n,
        "symbols": symbols,
    })
}

fn sym(symbology: &str, text: &str) -> Value {
    json!({"symbology": symbology, "text": text, "bbox": [1, 2, 3, 4], "variant": "raw"})
}

/// The record with every symbol's `data` key removed.
fn without_data(r: &Value) -> Value {
    let mut r = r.clone();
    if let Some(syms) = r["symbols"].as_array_mut() {
        for s in syms {
            if let Some(o) = s.as_object_mut() {
                o.remove("data");
            }
        }
    }
    r
}

const DOC_TEXT: &str = "[)>\u{1e}06\u{1d}1PABC-123\u{1d}S0042\u{1e}\u{4}";

#[test]
fn doc_example_symbol_gains_the_doc_data_exactly() {
    let dir = TempDir::new("parse-doc");
    let input = record(1, json!([sym("DataMatrix", DOC_TEXT)]));
    let o = parse_cmd(&[], dir.path(), line(&input).as_bytes());
    let recs = stdout_records(&o);
    assert_eq!(recs.len(), 1, "{}", describe(&o));
    // docs/parse.md, the example block, verbatim.
    let want = json!({"symbology": "DataMatrix", "text": DOC_TEXT, "bbox": [1,2,3,4], "variant": "raw",
        "data": {"syntax": "iso15434", "basis": "declared", "elements": [
            {"scheme": "di", "id": "1P", "value": "ABC-123", "title": "Item identification code assigned by supplier"},
            {"scheme": "di", "id": "S",  "value": "0042",    "title": "Serial number assigned by supplier"}]}});
    assert_eq!(recs[0]["symbols"][0], want, "{}", recs[0]);
    assert_eq!(without_data(&recs[0]), input);
}

#[test]
fn each_syntax_and_basis_in_json() {
    let dir = TempDir::new("parse-kinds");
    let input = record(
        1,
        json!([
            sym("Code128", "1PABC-123"),
            sym("QR", "]Q30109501101530003\u{1d}10LOT-7"),
            sym("Code128", "]C1010950110153000391INTERNAL"),
            sym("DataMatrix", "[)>\u{1e}06\u{1d}999OHELLO\u{1e}\u{4}"),
        ]),
    );
    let o = parse_cmd(&[], dir.path(), line(&input).as_bytes());
    let recs = stdout_records(&o);
    let s = &recs[0]["symbols"];
    assert!(
        s[0].get("data").is_none(),
        "no prefix guess without --prefix: {}",
        recs[0]
    );
    let gs1 = &s[1]["data"];
    assert_eq!(gs1["syntax"], "gs1", "{}", recs[0]);
    assert_eq!(gs1["basis"], "declared", "{}", recs[0]);
    let ids: Vec<_> = gs1["elements"]
        .as_array()
        .unwrap_or_else(|| panic!("no elements: {gs1}"))
        .iter()
        .map(|e| (e["scheme"].clone(), e["id"].clone(), e["value"].clone()))
        .collect();
    assert_eq!(
        ids,
        [
            (json!("ai"), json!("01"), json!("09501101530003")),
            (json!("ai"), json!("10"), json!("LOT-7")),
        ]
    );
    assert!(
        gs1.get("rest").is_none(),
        "rest is absent when everything was consumed: {gs1}"
    );
    // An AI outside the table: the elements so far, and `rest`.
    let stop = &s[2]["data"];
    assert_eq!(stop["rest"], "91INTERNAL", "{}", recs[0]);
    assert_eq!(stop["elements"].as_array().map(Vec::len), Some(1), "{stop}");
    // An unlisted identifier: element present, `title` key absent (not null),
    // or exactly what the library's table says.
    let el = &s[3]["data"]["elements"][0];
    assert_eq!(
        (&el["id"], &el["value"]),
        (&json!("999O"), &json!("HELLO")),
        "{el}"
    );
    match squint_parse::data_identifier_title("999O").map(|t| t.to_string()) {
        None => assert!(el.get("title").is_none(), "{el}"),
        Some(t) => assert_eq!(el["title"], t, "{el}"),
    }
}

#[test]
fn symbols_that_do_not_parse_have_no_data_key() {
    let dir = TempDir::new("parse-none");
    let input = record(
        1,
        json!([
            sym("QR", "1PABC-123"),
            sym("EAN13", "0123456789012"),
            sym("Code128", "0109501101530003"),
            sym("Code128", "hello world"),
            sym("Code128", "1234P56789ABCDE"),
            sym("DataMatrix", "[)>\u{1e}06\u{1d}-bad\u{1e}\u{4}"),
            sym("Code128", ""),
            // Declared syntaxes broken by the round-2 rules.
            sym("QR", "]C10109501101530003"),
            sym("Code128", "]Q30109501101530003"),
            sym("Code128", "]J10109501101530003"),
            sym("Code128", "]C10109501101530001"),
            sym("Code128", "]C110LOT 7"),
            sym("Code128", "]C191ABC"),
        ]),
    );
    let o = parse_cmd(&[], dir.path(), line(&input).as_bytes());
    let recs = stdout_records(&o);
    assert_eq!(recs, std::slice::from_ref(&input), "{}", describe(&o));
    for s in recs[0]["symbols"].as_array().expect("symbols") {
        assert!(s.get("data").is_none(), "{s}");
    }
}

#[test]
fn stale_data_is_removed_or_replaced() {
    let dir = TempDir::new("parse-stale");
    let stale = json!({"syntax": "gs1", "basis": "declared",
        "elements": [{"scheme": "ai", "id": "01", "value": "99999999999999"}]});
    let mut a = sym("QR", "no syntax here");
    a["data"] = stale.clone();
    let mut b = sym("DataMatrix", DOC_TEXT);
    b["data"] = stale.clone();
    // Text that only the guess would read: without --prefix, stale data goes.
    let mut d = sym("Code128", "1PABC-123");
    d["data"] = stale.clone();
    let mut c = sym("Code128", "hello");
    c["data"] = json!(null);
    let input = record(1, json!([a, b, c, d]));
    let o = parse_cmd(&[], dir.path(), line(&input).as_bytes());
    let recs = stdout_records(&o);
    let s = &recs[0]["symbols"];
    assert!(s[3].get("data").is_none(), "stale data kept: {}", s[3]);
    assert!(
        s[0].get("data").is_none(),
        "stale data kept on text that does not parse: {}",
        s[0]
    );
    assert!(s[2].get("data").is_none(), "null data kept: {}", s[2]);
    assert_eq!(s[1]["data"]["syntax"], "iso15434", "{}", s[1]);
    assert_eq!(s[1]["data"]["elements"][0]["value"], "ABC-123", "{}", s[1]);
    assert_eq!(s[1]["data"]["elements"][1]["value"], "0042", "{}", s[1]);
    assert_eq!(without_data(&recs[0]), without_data(&input));
}

#[test]
fn unknown_fields_pass_through_untouched() {
    let dir = TempDir::new("parse-passthrough");
    let mut s = sym("DataMatrix", DOC_TEXT);
    s["confidence"] = json!(0.93);
    s["vendor"] = json!({"raw": [1, null, "x", {"k": [true, false]}]});
    s["text_hex"] = json!("53 30 30 34 32");
    let mut q = sym("QR", "plain \u{0} nul, \"quote\", é, 😀, \u{1b}[31m");
    q["extra"] = json!([]);
    let mut r = record(7, json!([s, q]));
    r["note"] = json!("operator: \"line 3\"\nsecond line");
    r["nested"] = json!({"a": {"b": {"c": [1.5, -2, 0, 1e-7]}}});
    r["empty_obj"] = json!({});
    r["u64_max"] = json!(u64::MAX);
    r["i64_min"] = json!(i64::MIN);
    let o = parse_cmd(&[], dir.path(), line(&r).as_bytes());
    let recs = stdout_records(&o);
    assert_eq!(recs.len(), 1);
    assert_eq!(without_data(&recs[0]), r, "{}", describe(&o));
    assert_eq!(
        recs[0]["symbols"][0]["data"]["elements"][1]["value"],
        "0042"
    );
    assert!(recs[0].get("data").is_none(), "data on the record itself");
}

#[test]
fn a_number_too_big_for_a_float_is_not_rounded() {
    // A field from another reader holding a 30-digit integer: rounding it to
    // a float would change the value, not pass it through "as it was".
    let dir = TempDir::new("parse-bignum");
    let big = "123456789012345678901234567890";
    let input = format!(
        "{{\"schema\":1,\"lot_no\":{big},\"symbols\":[{{\"symbology\":\"QR\",\"text\":\"x\",\"bbox\":[0,0,1,1],\"variant\":\"raw\"}}]}}\n"
    );
    let o = parse_cmd(&[], dir.path(), input.as_bytes());
    if o.status.success() {
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(out.contains(big), "value changed: {}", describe(&o));
    } else {
        // Refusing the record is acceptable; silently changing it is not.
        assert!(!o.stderr.is_empty(), "{}", describe(&o));
    }
}

#[test]
fn stdin_and_a_file_give_the_same_records() {
    let dir = TempDir::new("parse-stdin-file");
    let text: String = [
        record(1, json!([sym("DataMatrix", DOC_TEXT)])),
        record(2, json!([sym("QR", "hello")])),
        record(3, json!([])),
    ]
    .iter()
    .map(line)
    .collect();
    fs::write(dir.join("scans.jsonl"), &text).expect("write");
    let from_file = stdout_records(&parse_cmd(&["scans.jsonl"], dir.path(), b""));
    let from_stdin = stdout_records(&parse_cmd(&[], dir.path(), text.as_bytes()));
    assert_eq!(from_file.len(), 3);
    assert_eq!(from_file, from_stdin);
    assert_eq!(from_file[2]["symbols"], json!([]));
}

#[test]
fn several_files_come_out_in_argument_order() {
    let dir = TempDir::new("parse-order");
    let a: String = [1, 2]
        .iter()
        .map(|&n| line(&record(n, json!([sym("Code128", "S0042")]))))
        .collect();
    let b = line(&record(3, json!([sym("QR", "x")])));
    fs::write(dir.join("a.jsonl"), &a).expect("write");
    fs::write(dir.join("b.jsonl"), &b).expect("write");
    let o = parse_cmd(&["b.jsonl", "a.jsonl", "b.jsonl"], dir.path(), b"");
    let recs = stdout_records(&o);
    let order: Vec<_> = recs.iter().map(|r| r["decode_ms"].clone()).collect();
    assert_eq!(
        order,
        [json!(3), json!(1), json!(2), json!(3)],
        "{}",
        describe(&o)
    );
    // Each record is one line, newline-terminated.
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.ends_with('\n'), "{}", describe(&o));
    assert_eq!(out.lines().count(), 4, "{}", describe(&o));
}

#[test]
fn blank_lines_are_skipped() {
    let dir = TempDir::new("parse-blank");
    let r1 = record(1, json!([sym("Code128", "S0042")]));
    let r2 = record(2, json!([]));
    // Blank lines around and between, and no newline after the last record.
    let text = format!("\n\n{}\n\n\n{}", r1, r2);
    fs::write(dir.join("gaps.jsonl"), &text).expect("write");
    for o in [
        parse_cmd(&["gaps.jsonl"], dir.path(), b""),
        parse_cmd(&[], dir.path(), text.as_bytes()),
    ] {
        let recs = stdout_records(&o);
        assert_eq!(recs.len(), 2, "{}", describe(&o));
        assert_eq!(without_data(&recs[0]), r1);
        assert_eq!(recs[1], r2);
    }
}

#[test]
fn empty_input_is_no_output_and_success() {
    let dir = TempDir::new("parse-empty");
    fs::write(dir.join("empty.jsonl"), "").expect("write");
    for o in [
        parse_cmd(&[], dir.path(), b""),
        parse_cmd(&["empty.jsonl"], dir.path(), b""),
    ] {
        assert!(o.status.success(), "{}", describe(&o));
        assert!(o.stdout.is_empty(), "{}", describe(&o));
    }
}

#[test]
fn the_input_log_is_left_byte_for_byte() {
    let dir = TempDir::new("parse-untouched");
    let mut stale = sym("QR", "x");
    stale["data"] = json!({"syntax": "gs1"});
    // CRLF-free but otherwise odd: blank lines, stale data, a parsing symbol,
    // unusual spacing inside the JSON.
    let text = format!(
        "\n{}\n\n{{ \"schema\" : 1 , \"symbols\" : [ ] }}\n{}\n",
        record(1, json!([sym("DataMatrix", DOC_TEXT), stale])),
        record(2, json!([sym("Code128", "1PABC-123")]))
    );
    let p = dir.join("scans.jsonl");
    fs::write(&p, &text).expect("write");
    let before = sha256_hex(&fs::read(&p).expect("read"));
    let o = parse_cmd(&["scans.jsonl"], dir.path(), b"");
    assert_eq!(stdout_records(&o).len(), 3, "{}", describe(&o));
    assert_eq!(
        sha256_hex(&fs::read(&p).expect("read")),
        before,
        "the log changed"
    );
    let names: Vec<_> = fs::read_dir(dir.path())
        .expect("ls")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["scans.jsonl"], "files appeared beside the log");
}

#[test]
fn a_non_json_line_fails_with_a_message() {
    let dir = TempDir::new("parse-badjson");
    let good = line(&record(1, json!([sym("Code128", "S0042")])));
    let bads: [&[u8]; 6] = [
        b"not json\n",
        b"{\n",
        b"{\"schema\":1,\"symbols\":[}\n",
        b"\xff\xfe{}\n",
        b"{\"schema\":1,\"symbols\":[]}{\"schema\":1,\"symbols\":[]}\n",
        b"{\"symbols\":[{\"symbology\":\"QR\",\"text\":\"\xc3\x28\"}]}\n",
    ];
    for bad in bads {
        let input = [good.as_bytes(), bad, good.as_bytes()].concat();
        let o = parse_cmd(&[], dir.path(), &input);
        assert!(
            !o.status.success(),
            "{:?}: {}",
            String::from_utf8_lossy(bad),
            describe(&o)
        );
        assert!(
            !o.stderr.is_empty(),
            "{:?}: no message",
            String::from_utf8_lossy(bad)
        );
        assert!(
            !String::from_utf8_lossy(&o.stderr).contains("panicked"),
            "{}",
            describe(&o)
        );
        // From a file too.
        fs::write(dir.join("bad.jsonl"), &input).expect("write");
        let o = parse_cmd(&["bad.jsonl"], dir.path(), b"");
        assert!(!o.status.success(), "file: {}", describe(&o));
        assert!(!o.stderr.is_empty(), "file: no message");
    }
}

#[test]
fn a_record_without_symbols_fails_with_a_message() {
    let dir = TempDir::new("parse-nosymbols");
    for bad in [
        "{\"schema\":1}",
        "{}",
        "[]",
        "42",
        "\"symbols\"",
        "null",
        "{\"schema\":1,\"Symbols\":[]}",
    ] {
        let o = parse_cmd(&[], dir.path(), format!("{bad}\n").as_bytes());
        assert!(!o.status.success(), "{bad}: {}", describe(&o));
        assert!(!o.stderr.is_empty(), "{bad}: no message");
        assert!(
            !String::from_utf8_lossy(&o.stderr).contains("panicked"),
            "{bad}: {}",
            describe(&o)
        );
    }
}

#[test]
fn odd_symbol_shapes_never_panic() {
    // Not covered by the doc either way: whatever the exit, no panic, and a
    // record that is printed keeps its odd symbols as they were.
    let dir = TempDir::new("parse-odd");
    for symbols in [
        json!([42]),
        json!([null]),
        json!([{"symbology": "Code128"}]),
        json!([{"text": "1PABC"}]),
        json!([{"symbology": 7, "text": "1PABC"}]),
        json!([{"symbology": "Code128", "text": ["1PABC"]}]),
        json!("not an array"),
        json!({"0": {"symbology": "Code128", "text": "1PABC"}}),
    ] {
        let r = json!({"schema": 1, "symbols": symbols});
        let o = parse_cmd(&[], dir.path(), line(&r).as_bytes());
        assert!(
            !String::from_utf8_lossy(&o.stderr).contains("panicked"),
            "{r}: {}",
            describe(&o)
        );
        if o.status.success() {
            let recs = jsonl(&String::from_utf8_lossy(&o.stdout));
            if let Some(out) = recs.first() {
                assert_eq!(out["symbols"], r["symbols"], "{r}: {}", describe(&o));
            }
        } else {
            assert!(!o.stderr.is_empty(), "{r}: no message");
        }
    }
}

#[test]
fn missing_log_file_fails_with_a_message() {
    let dir = TempDir::new("parse-missing");
    let o = parse_cmd(&["missing.jsonl"], dir.path(), b"");
    assert!(!o.status.success(), "{}", describe(&o));
    assert!(!o.stderr.is_empty(), "no message");
    fs::create_dir(dir.join("adir")).expect("mkdir");
    let o = parse_cmd(&["adir"], dir.path(), b"");
    assert!(!o.status.success(), "a directory: {}", describe(&o));
}

#[test]
fn ten_thousand_records_through_stdin() {
    let dir = TempDir::new("parse-many");
    let n = 10_000u64;
    let text: String = (0..n)
        .map(|i| {
            line(&record(
                i,
                json!([sym("DataMatrix", DOC_TEXT), sym("QR", &format!("q{i}"))]),
            ))
        })
        .collect();
    let o = parse_cmd(&[], dir.path(), text.as_bytes());
    let recs = stdout_records(&o);
    assert_eq!(recs.len() as u64, n);
    for (i, r) in recs.iter().enumerate() {
        assert_eq!(r["decode_ms"], json!(i), "out of order at {i}");
        assert_eq!(r["symbols"][0]["data"]["elements"][1]["value"], "0042");
        assert!(r["symbols"][1].get("data").is_none());
    }
}

/// `squint file label.png | squint parse` (docs/parse.md): the decoded
/// records come back whole, and each symbol's `data` is the library's
/// reading of its symbology and text, serialised: `parse`, and with
/// `--prefix` the guess on text `parse` does not accept.
#[test]
fn file_then_parse_end_to_end() {
    let dir = TempDir::new("parse-pipe");
    save(&label_image(), &dir.join("label.png"));
    let f = squint(&["file", "label.png"], dir.path());
    assert!(f.status.success(), "{}", describe(&f));
    let input = jsonl(&String::from_utf8_lossy(&f.stdout));
    for args in [&[][..], &["--prefix"][..]] {
        let o = parse_cmd(args, dir.path(), &f.stdout);
        let recs = stdout_records(&o);
        assert_eq!(recs.len(), input.len());
        for (out, inp) in recs.iter().zip(&input) {
            assert_eq!(&without_data(out), inp);
            for s in out["symbols"].as_array().expect("symbols") {
                let (sy, tx) = (
                    s["symbology"].as_str().unwrap_or_default(),
                    s["text"].as_str().unwrap_or_default(),
                );
                let mut want = squint_parse::parse(sy, tx);
                if args.contains(&"--prefix") && want.is_none() {
                    want = squint_parse::parse_prefix(sy, tx);
                }
                let want = want.map(|p| serde_json::to_value(p).expect("serialise"));
                assert_eq!(s.get("data").cloned(), want, "{args:?} {s}");
            }
        }
    }
}

/// Plain part numbers that start like data identifiers (docs/parse.md).
const PART_NUMBERS: [(&str, &str, &str); 3] = [
    ("P00930-B21", "P", "00930-B21"),
    ("KSM32RD4/32MEI", "K", "SM32RD4/32MEI"),
    ("SNP1CXP8C/64G", "S", "NP1CXP8C/64G"),
];

#[test]
fn part_numbers_get_no_data_without_prefix() {
    let dir = TempDir::new("parse-parts");
    let syms: Vec<Value> = PART_NUMBERS
        .iter()
        .flat_map(|(t, ..)| ["Code128", "Code39", "Code93", "DataMatrix"].map(|s| sym(s, t)))
        .collect();
    let input = record(1, json!(syms));
    let o = parse_cmd(&[], dir.path(), line(&input).as_bytes());
    let recs = stdout_records(&o);
    assert_eq!(recs, std::slice::from_ref(&input), "{}", describe(&o));
}

#[test]
fn prefix_flag_adds_the_untitled_guess() {
    let dir = TempDir::new("parse-prefix");
    let mut syms = vec![sym("Code128", "1PABC-123")];
    syms.extend(PART_NUMBERS.iter().map(|(t, ..)| sym("Code39", t)));
    // Never on other symbologies, nor on bad data, even with the flag.
    syms.extend([
        sym("QR", "1PABC-123"),
        sym("EAN13", "S0042"),
        sym("Code128", "1PCAFÉ"),
        sym("Code128", "1P"),
        sym("Code128", "2SABC"),
    ]);
    let input = record(1, json!(syms));
    let text = line(&input);
    fs::write(dir.join("scans.jsonl"), &text).expect("write");
    for o in [
        parse_cmd(&["--prefix"], dir.path(), text.as_bytes()),
        parse_cmd(&["--prefix", "scans.jsonl"], dir.path(), b""),
    ] {
        let recs = stdout_records(&o);
        assert_eq!(recs.len(), 1, "{}", describe(&o));
        let s = &recs[0]["symbols"];
        // The doc's JSON shape for a prefix reading: no `title` key at all.
        assert_eq!(
            s[0]["data"],
            json!({"syntax": "data_identifier", "basis": "prefix", "elements": [
                {"scheme": "di", "id": "1P", "value": "ABC-123"}]}),
            "{}",
            recs[0]
        );
        for (i, (_, id, value)) in PART_NUMBERS.iter().enumerate() {
            assert_eq!(
                s[i + 1]["data"],
                json!({"syntax": "data_identifier", "basis": "prefix", "elements": [
                    {"scheme": "di", "id": id, "value": value}]}),
                "{}",
                recs[0]
            );
        }
        for x in &s.as_array().expect("symbols")[4..] {
            assert!(x.get("data").is_none(), "{x}");
        }
        assert_eq!(without_data(&recs[0]), input);
    }
}

#[test]
fn prefix_flag_does_not_change_declared_readings() {
    let dir = TempDir::new("parse-prefix-declared");
    let input = record(
        1,
        json!([
            sym("DataMatrix", DOC_TEXT),
            sym("Code128", "]C10109501101530003"),
            sym("DataMatrix", "[)>\u{1e}06\u{1d}-bad\u{1e}\u{4}"),
        ]),
    );
    let plain = stdout_records(&parse_cmd(&[], dir.path(), line(&input).as_bytes()));
    let flag = stdout_records(&parse_cmd(
        &["--prefix"],
        dir.path(),
        line(&input).as_bytes(),
    ));
    assert_eq!(plain, flag);
    assert_eq!(flag[0]["symbols"][0]["data"]["basis"], "declared");
    assert_eq!(flag[0]["symbols"][1]["data"]["syntax"], "gs1");
    assert!(flag[0]["symbols"][2].get("data").is_none());
}
