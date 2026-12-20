//! The public API's contract: hostile frame inputs are errors, never panics;
//! every pass survives degenerate frames; `max_symbols` bounds a pass;
//! `decode_variant` reports frame coordinates; running the passes separately
//! and merging them equals `decode`; `Variant` names round-trip.
//!
//! Spec: lib.rs public docs (`Error`, `DecodeOptions`, `Mode`, `decode`,
//! `decode_variant`, `Variant`), README "How decoding works" (pass names and
//! order), README "Scan record" (symbol fields).

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::*;
use image::GrayImage;
use squint_core::{
    decode, decode_variant, merge, DecodeOptions, Error, GrayFrame, Mode, Symbol, Variant,
};

fn frame(img: &GrayImage) -> GrayFrame<'_> {
    GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("valid frame")
}

#[test]
fn gray_frame_rejects_zero_dimensions() {
    let buf = [0u8; 16];
    for (w, h, len) in [
        (0, 0, 0),
        (0, 4, 0),
        (4, 0, 0),
        (0, 4, 16),
        (4, 0, 16),
        (0, u32::MAX, 0),
    ] {
        let r = GrayFrame::new(&buf[..len], w, h);
        assert!(matches!(r, Err(Error::Empty)), "{w}x{h} len {len}: {r:?}");
    }
}

#[test]
fn gray_frame_rejects_mismatched_length() {
    let buf = [0u8; 101];
    for (w, h, len) in [
        (10, 10, 99),
        (10, 10, 101),
        (10, 10, 0),
        (1, 1, 0),
        (1, 1, 2),
        (3, 5, 16),
    ] {
        let r = GrayFrame::new(&buf[..len], w, h);
        assert!(
            matches!(r, Err(Error::DimensionMismatch { .. })),
            "{w}x{h} len {len}: {r:?}"
        );
    }
}

/// Dimensions whose product overflows 32 bits (and on a 32-bit target,
/// usize): must be a clean error, not a panic and not a wrapped "match".
#[test]
fn gray_frame_rejects_overflowing_dimensions() {
    let buf = [0u8; 64];
    let cases = [
        (u32::MAX, u32::MAX, 1),
        (u32::MAX, 2, 0),
        (65_536, 65_536, 0),
        // 2^16 * 2^16 wraps to 0 in u32 arithmetic; with an empty buffer a
        // wrapping check would accept it.
        (65_536, 65_536, 1),
        (4_294_967_295, 1, 63),
    ];
    for (w, h, len) in cases {
        let r = catch_unwind(|| GrayFrame::new(&buf[..len], w, h).map(|_| ()));
        match r {
            Err(_) => panic!("{w}x{h} len {len}: GrayFrame::new panicked"),
            Ok(Ok(())) => panic!("{w}x{h} len {len}: accepted"),
            Ok(Err(_)) => {}
        }
    }
}

#[test]
fn gray_frame_accepts_exact_buffer_and_reports_it() {
    let buf: Vec<u8> = (0..12).collect();
    let f = GrayFrame::new(&buf, 4, 3).expect("4x3 with 12 bytes");
    assert_eq!((f.width(), f.height(), f.data()), (4, 3, &buf[..]));
}

/// Degenerate but valid frames: every pass and both modes must return
/// (normally nothing) without panicking.
#[test]
fn degenerate_frames_never_panic() {
    let sizes = [
        (1u32, 1u32),
        (1, 2),
        (2, 1),
        (2, 2),
        (3, 3),
        (5, 7),
        (1, 999),
        (999, 1),
        (4000, 2),
        (2, 4000),
        (16, 16),
    ];
    let mut errs = Vec::new();
    for (w, h) in sizes {
        for fill in 0..3 {
            let img = GrayImage::from_fn(w, h, |x, y| {
                image::Luma([match fill {
                    0 => 0,
                    1 => 255,
                    _ => {
                        if (x + y) % 2 == 0 {
                            0
                        } else {
                            255
                        }
                    }
                }])
            });
            let f = frame(&img);
            for mode in [Mode::Exhaustive, Mode::Fallback] {
                let opts = DecodeOptions {
                    mode,
                    ..DecodeOptions::default()
                };
                match catch_unwind(AssertUnwindSafe(|| decode(f, &opts))) {
                    Err(_) => errs.push(format!("{w}x{h} fill {fill} decode {mode:?} panicked")),
                    Ok(got) if !got.is_empty() => {
                        errs.push(format!("{w}x{h} fill {fill}: {got:?}"))
                    }
                    Ok(_) => {}
                }
            }
            for v in Variant::ALL {
                let r = catch_unwind(AssertUnwindSafe(|| {
                    decode_variant(f, v, &DecodeOptions::default())
                }));
                match r {
                    Err(_) => errs.push(format!("{w}x{h} fill {fill} pass {} panicked", v.name())),
                    Ok(got) if !got.is_empty() => {
                        errs.push(format!("{w}x{h} fill {fill} pass {}: {got:?}", v.name()))
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// The README lists the passes in this order; `ALL` is that order, names are
/// unique and round-trip through `from_name`.
#[test]
fn variant_names_match_readme_and_round_trip() {
    let names: Vec<_> = Variant::ALL.iter().map(|v| v.name()).collect();
    assert_eq!(
        names,
        [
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
            "deskew"
        ]
    );
    for v in Variant::ALL {
        assert_eq!(Variant::from_name(v.name()), Some(v), "{}", v.name());
    }
    let prim: Vec<_> = Variant::PRIMARY.iter().map(|v| v.name()).collect();
    assert_eq!(
        prim,
        ["raw", "contrast"],
        "README: the live overlay runs raw and contrast"
    );
}

#[test]
fn variant_from_name_rejects_unknown_names() {
    for n in [
        "", "RAW", "Raw", " raw", "raw ", "raw\0", "rot90", "down", "down1", "down5", "invert\n",
        "räw",
    ] {
        assert_eq!(Variant::from_name(n), None, "{n:?}");
    }
}

#[test]
fn default_options_are_exhaustive() {
    assert_eq!(DecodeOptions::default().mode, Mode::Exhaustive);
}

/// Round-2 contract: "The default is now 64, so 20 codes in view all come
/// back" (behaviour checked in scenes.rs).
#[test]
fn default_max_symbols_is_64() {
    assert_eq!(DecodeOptions::default().max_symbols, 64);
}

/// "Telepen" is no longer a symbology: no pass reports it, even for a
/// frame holding nothing but a Telepen.
#[test]
fn no_pass_reports_telepen() {
    let sym = render_case(&TELEPEN, 3);
    let mut img = canvas(sym.width() + 200, sym.height() + 200, 240);
    paste(&mut img, &sym, 100, 100);
    for v in Variant::ALL {
        let got = decode_variant(frame(&img), v, &DecodeOptions::default());
        assert!(got.is_empty(), "{} reported {got:?}", v.name());
    }
}

/// The per-pass bound holds on a frame with more codes than the bound.
#[test]
fn max_symbols_bounds_each_pass_with_twenty_codes() {
    let mut img = canvas(2000, 1700, 240);
    for i in 0..20u32 {
        let sym = render(
            rxing::BarcodeFormat::QR_CODE,
            &format!("QR-{i:02}"),
            6,
            0,
            4,
        );
        paste(&mut img, &sym, 40 + (i % 5) * 390, 40 + (i / 5) * 410);
    }
    for max in [1usize, 5, 19] {
        let opts = DecodeOptions {
            max_symbols: max,
            ..DecodeOptions::default()
        };
        for v in Variant::ALL {
            let n = decode_variant(frame(&img), v, &opts).len();
            assert!(n <= max, "{} with max_symbols {max}: {n} symbols", v.name());
        }
    }
    let opts = DecodeOptions {
        max_symbols: 20,
        ..DecodeOptions::default()
    };
    assert_eq!(
        decode_variant(frame(&img), Variant::Raw, &opts).len(),
        20,
        "raw with max_symbols 20"
    );
}

/// The fields of a symbol serialise under the record schema's names.
#[test]
fn symbol_serialises_with_schema_field_names() {
    let s = Symbol {
        symbology: "Code128".into(),
        text: "a\"b\n".into(),
        bbox: [1, 2, 3, 4],
        variant: "raw".into(),
    };
    let v: serde_json::Value = serde_json::to_value(&s).expect("serialise");
    let obj = v.as_object().expect("object");
    let mut keys: Vec<_> = obj.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["bbox", "symbology", "text", "variant"]);
    assert_eq!(v["bbox"], serde_json::json!([1, 2, 3, 4]));
    let back: Symbol = serde_json::from_value(v).expect("deserialise");
    assert_eq!(back, s);
}

/// A scene of eight codes, for the pass-level tests below.
fn scene() -> (GrayImage, Vec<(&'static str, [u32; 4])>) {
    let names = [
        "Code128",
        "QR",
        "EAN13",
        "DataMatrix",
        "Code39",
        "PDF417",
        "Aztec",
        "ITF",
    ];
    let mut img = canvas(1600, 1300, 240);
    let mut drawn = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let c = case(n);
        let sym = render_case(&c, 3);
        let (x, y) = (60 + (i as u32 % 2) * 800, 40 + (i as u32 / 2) * 310);
        paste(&mut img, &sym, x, y);
        let r = ink_rect(&sym);
        drawn.push((c.name, [r[0] + x, r[1] + y, r[2], r[3]]));
    }
    (img, drawn)
}

fn sorted(mut v: Vec<Symbol>) -> Vec<Symbol> {
    v.sort_by(|a, b| (&a.symbology, &a.text, a.bbox).cmp(&(&b.symbology, &b.text, b.bbox)));
    v
}

/// `decode_variant` is exposed so a host can run passes on separate threads
/// and merge them in `Variant::ALL` order: that must equal `decode`.
#[test]
fn passes_merged_in_order_equal_exhaustive_decode() {
    for (name, img) in [
        ("upright", scene().0),
        ("rotated 45", rotate(&scene().0, 45.0, 240)),
        ("inverted", invert(&scene().0)),
        ("tilted 12", rotate(&scene().0, 12.0, 240)),
    ] {
        let f = frame(&img);
        let opts = DecodeOptions::default();
        let passes: Vec<_> = Variant::ALL
            .iter()
            .map(|&v| decode_variant(f, v, &opts))
            .collect();
        let merged = sorted(merge(passes));
        let direct = sorted(decode(f, &opts));
        assert!(!direct.is_empty(), "{name}: nothing decoded");
        assert_eq!(
            merged, direct,
            "{name}: merge(decode_variant(ALL)) != decode"
        );
    }
}

/// "Coordinates in the result are in the original frame": every detection,
/// from every pass, sits on the symbol it names.
#[test]
fn every_pass_reports_frame_coordinates() {
    let (img, drawn) = scene();
    let f = frame(&img);
    let mut errs = Vec::new();
    let mut seen = 0;
    for v in Variant::ALL {
        for d in decode_variant(f, v, &DecodeOptions::default()) {
            seen += 1;
            let Some(&(_, ink)) = drawn.iter().find(|(n, _)| *n == d.symbol.symbology) else {
                errs.push(format!("{}: unexpected {:?}", v.name(), d.symbol));
                continue;
            };
            let (cx, cy) = d
                .quad
                .iter()
                .fold((0.0, 0.0), |a, p| (a.0 + p.0 / 4.0, a.1 + p.1 / 4.0));
            let inside = |x: f32, y: f32, slack: f32| {
                x >= ink[0] as f32 - slack
                    && y >= ink[1] as f32 - slack
                    && x <= (ink[0] + ink[2]) as f32 + slack
                    && y <= (ink[1] + ink[3]) as f32 + slack
            };
            if !inside(cx, cy, 0.0) {
                errs.push(format!(
                    "{}: {} quad centre ({cx:.0},{cy:.0}) is off the drawn symbol {ink:?}",
                    v.name(),
                    d.symbol.symbology
                ));
            }
            if !contains(d.symbol.bbox, ink, 3) {
                errs.push(format!(
                    "{}: {} bbox {:?} does not contain the drawn symbol {ink:?}",
                    v.name(),
                    d.symbol.symbology,
                    d.symbol.bbox
                ));
            }
            if d.symbol.variant != v.name() {
                errs.push(format!(
                    "{}: symbol credited to {:?}",
                    v.name(),
                    d.symbol.variant
                ));
            }
        }
    }
    assert!(seen > 0, "no pass found anything");
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// The symbologies whose reads a tilted scene can promise (README "How
/// decoding works" steps 2 and 4: of 1D codes only Code128 and Code93 are
/// taken from `deskew`), laid out like `scene`.
fn tilt_scene() -> (GrayImage, Vec<(&'static str, [u32; 4])>) {
    let names = ["Code128", "QR", "Code93", "DataMatrix", "PDF417", "Aztec"];
    let mut img = canvas(1600, 1000, 240);
    let mut drawn = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let c = case(n);
        let sym = render_case(&c, 3);
        let (x, y) = (60 + (i as u32 % 2) * 800, 40 + (i as u32 / 2) * 310);
        paste(&mut img, &sym, x, y);
        let r = ink_rect(&sym);
        drawn.push((c.name, [r[0] + x, r[1] + y, r[2], r[3]]));
    }
    (img, drawn)
}

/// The same on a scene tilted by 12°, between the fixed rotations, where
/// `deskew` turns a region level: every detection from every pass sits on the
/// symbol it names in the tilted frame, and `deskew` does find some.
#[test]
fn every_pass_reports_frame_coordinates_on_a_tilted_scene() {
    let deg = 12.0;
    let (img, drawn) = tilt_scene();
    let tilted = rotate(&img, deg, 240);
    // Each symbol's ink in the tilted frame: draw it alone, turn it the same way.
    let ink_in_tilted: Vec<(&str, [u32; 4])> = drawn
        .iter()
        .map(|&(name, ink)| {
            let mut alone = canvas(img.width(), img.height(), 240);
            let sym = image::imageops::crop_imm(&img, ink[0], ink[1], ink[2], ink[3]).to_image();
            paste(&mut alone, &sym, ink[0], ink[1]);
            (name, ink_rect(&rotate(&alone, deg, 240)))
        })
        .collect();
    let f = frame(&tilted);
    let mut errs = Vec::new();
    let mut by_deskew = 0;
    for v in Variant::ALL {
        for d in decode_variant(f, v, &DecodeOptions::default()) {
            if v.name() == "deskew" {
                by_deskew += 1;
            }
            let Some(&(_, ink)) = ink_in_tilted.iter().find(|(n, _)| *n == d.symbol.symbology)
            else {
                errs.push(format!("{}: unexpected {:?}", v.name(), d.symbol));
                continue;
            };
            let (cx, cy) = d
                .quad
                .iter()
                .fold((0.0, 0.0), |a, p| (a.0 + p.0 / 4.0, a.1 + p.1 / 4.0));
            if cx < ink[0] as f32
                || cy < ink[1] as f32
                || cx > (ink[0] + ink[2]) as f32
                || cy > (ink[1] + ink[3]) as f32
            {
                errs.push(format!(
                    "{}: {} quad centre ({cx:.0},{cy:.0}) is off the drawn symbol {ink:?}",
                    v.name(),
                    d.symbol.symbology
                ));
            }
            if !contains(d.symbol.bbox, ink, 3) {
                errs.push(format!(
                    "{}: {} bbox {:?} does not contain the drawn symbol {ink:?}",
                    v.name(),
                    d.symbol.symbology,
                    d.symbol.bbox
                ));
            }
            if d.symbol.variant != v.name() {
                errs.push(format!(
                    "{}: symbol credited to {:?}",
                    v.name(),
                    d.symbol.variant
                ));
            }
        }
    }
    assert!(
        by_deskew > 0,
        "deskew found nothing in a scene tilted {deg}°"
    );
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// `deskew` turns a region level by its own tilt; a scene that is already
/// level gives it nothing to do.
#[test]
fn deskew_reports_nothing_on_a_level_scene() {
    let (img, _) = scene();
    let v = Variant::from_name("deskew").expect("deskew is a pass");
    let got = decode_variant(frame(&img), v, &DecodeOptions::default());
    assert!(got.is_empty(), "deskew on a level scene: {got:?}");
}

/// `max_symbols` is an upper bound on what one pass reports.
#[test]
fn max_symbols_bounds_each_pass() {
    let (img, _) = scene();
    let f = frame(&img);
    for max in [0usize, 1, 3] {
        let opts = DecodeOptions {
            max_symbols: max,
            ..DecodeOptions::default()
        };
        for v in Variant::ALL {
            let got = decode_variant(f, v, &opts);
            assert!(
                got.len() <= max,
                "{} with max_symbols {max}: {} symbols",
                v.name(),
                got.len()
            );
        }
        if max == 0 {
            assert!(
                decode(f, &opts).is_empty(),
                "max_symbols 0 still reported symbols"
            );
        }
    }
}

/// Fallback runs the expensive passes when the cheap ones find nothing: an
/// inverted code still decodes in the live view.
#[test]
fn fallback_mode_falls_back_when_primary_passes_find_nothing() {
    let c = case("QR");
    let sym = invert(&render_case(&c, 4));
    let mut img = canvas(sym.width() + 100, sym.height() + 100, 15);
    paste(&mut img, &sym, 50, 50);
    let got = decode(
        frame(&img),
        &DecodeOptions {
            mode: Mode::Fallback,
            ..DecodeOptions::default()
        },
    );
    let texts: Vec<_> = got
        .iter()
        .map(|s| (s.symbology.as_str(), s.text.as_str()))
        .collect();
    assert_eq!(texts, [(c.name, c.accept[0])], "{got:?}");
}

/// A pass result holding only dispute-only detections counts as "found
/// nothing" (`Mode::Fallback`, `Detection::disputes_only`): in each of these
/// tilted codes, which `raw` and `contrast` only dispute, fallback reads what
/// exhaustive reads. They once came back empty in fallback mode alone.
#[test]
fn fallback_reads_the_tilted_codes_that_exhaustive_reads() {
    let fallback = DecodeOptions {
        mode: Mode::Fallback,
        ..DecodeOptions::default()
    };
    let mut errs = Vec::new();
    for (name, text, img) in fallback_scenes() {
        let all = sorted(decode(frame(&img), &DecodeOptions::default()));
        assert!(
            all.iter().any(|s| s.symbology == name && s.text == text),
            "harness: exhaustive reads {name} {text:?}: {all:?}"
        );
        let live = sorted(decode(frame(&img), &fallback));
        if live != all {
            errs.push(format!(
                "{name} {text:?}: exhaustive {all:?}, fallback {live:?}"
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Same input, same output.
#[test]
fn decode_is_deterministic() {
    let (img, _) = scene();
    let a = sorted(decode(frame(&img), &DecodeOptions::default()));
    for _ in 0..3 {
        assert_eq!(sorted(decode(frame(&img), &DecodeOptions::default())), a);
    }
}
