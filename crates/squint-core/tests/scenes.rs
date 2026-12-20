//! Scenes: several symbols in one frame, rotation, inverted polarity, low
//! contrast. Each scene must decode to exactly the symbols drawn (recall), and
//! never to a value that was not drawn (precision, the hard rule).
//!
//! Spec: CLAUDE.md "Pipeline" (multiple symbols per image, rotation variants)
//! and design principles; docs/test-targets.md synthetic results (9/9 upright,
//! 90°, 180°, 45°, inverted, low contrast).

mod common;

use common::*;
use image::GrayImage;
use squint_core::{decode, DecodeOptions, GrayFrame, Symbol};

fn run(img: &GrayImage) -> Vec<Symbol> {
    let frame = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("valid frame");
    decode(frame, &DecodeOptions::default())
}

/// One drawn symbol: the case and its ink rectangle in scene coordinates.
struct Drawn {
    case: Case,
    ink: [u32; 4],
}

/// A 1600x1300 label with eight symbols, 1D and 2D, on a grid.
fn label() -> (GrayImage, Vec<Drawn>) {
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
        let (col, row) = ((i % 2) as u32, (i / 2) as u32);
        let (x, y) = (60 + col * 800, 40 + row * 310);
        paste(&mut img, &sym, x, y);
        let r = ink_rect(&sym);
        drawn.push(Drawn {
            case: c,
            ink: [r[0] + x, r[1] + y, r[2], r[3]],
        });
    }
    (img, drawn)
}

/// Checks `got` against `drawn`. `ink_of` maps a drawn rectangle into the
/// scene's coordinates (identity unless the scene was transformed).
fn judge(
    scene: &str,
    got: &[Symbol],
    drawn: &[Drawn],
    ink_of: impl Fn([u32; 4]) -> [u32; 4],
) -> Vec<String> {
    let mut errs = Vec::new();
    for s in got {
        let ok = drawn
            .iter()
            .any(|d| d.case.name == s.symbology && d.case.accept.contains(&s.text.as_str()));
        if !ok {
            errs.push(format!(
                "{scene}: WRONG VALUE {} {:?} at {:?}",
                s.symbology, s.text, s.bbox
            ));
        }
    }
    for d in drawn {
        let hits: Vec<_> = got
            .iter()
            .filter(|s| s.symbology == d.case.name && d.case.accept.contains(&s.text.as_str()))
            .collect();
        match hits.as_slice() {
            [] => errs.push(format!(
                "{scene}: missed {} {:?}",
                d.case.name, d.case.encode
            )),
            [s] => {
                let ink = ink_of(d.ink);
                if !contains(s.bbox, ink, 3) {
                    errs.push(format!(
                        "{scene}: {} bbox {:?} does not contain the drawn symbol {:?}",
                        d.case.name, s.bbox, ink
                    ));
                }
                // A 1D box is the bars themselves, at any rotation: the
                // axis-aligned bound of the drawn bars, plus resampling slack.
                let slack = bars_slack(3) + 2;
                if !d.case.is_2d && !contains(grow(ink, slack), s.bbox, 0) {
                    errs.push(format!(
                        "{scene}: {} bbox {:?} reaches past the drawn bars {:?} (slack {slack} px)",
                        d.case.name, s.bbox, ink
                    ));
                }
            }
            many => errs.push(format!(
                "{scene}: {} reported {} times: {many:?}",
                d.case.name,
                many.len()
            )),
        }
    }
    errs
}

#[test]
fn label_with_eight_symbols_decodes_all_exactly() {
    let (img, drawn) = label();
    let got = run(&img);
    let errs = judge("upright", &got, &drawn, |r| r);
    assert!(errs.is_empty(), "{}\nall: {got:?}", errs.join("\n"));
}

/// Axis-aligned bound of `r` after the scene rotation `rotate()` applies.
fn rotated_rect(r: [u32; 4], w: u32, h: u32, degrees: f64) -> [u32; 4] {
    let t = degrees.to_radians();
    let (s, c) = t.sin_cos();
    let (fw, fh) = (w as f64, h as f64);
    let nw = (fw * c.abs() + fh * s.abs()).ceil();
    let nh = (fw * s.abs() + fh * c.abs()).ceil();
    let corners = [
        (r[0] as f64, r[1] as f64),
        ((r[0] + r[2]) as f64, r[1] as f64),
        (r[0] as f64, (r[1] + r[3]) as f64),
        ((r[0] + r[2]) as f64, (r[1] + r[3]) as f64),
    ];
    let pts: Vec<(f64, f64)> = corners
        .iter()
        .map(|&(x, y)| {
            let (dx, dy) = (x - fw / 2.0, y - fh / 2.0);
            // Forward of the inverse used in `rotate`.
            (c * dx + s * dy + nw / 2.0, -s * dx + c * dy + nh / 2.0)
        })
        .collect();
    let x0 = pts
        .iter()
        .map(|p| p.0)
        .fold(f64::MAX, f64::min)
        .floor()
        .max(0.0);
    let y0 = pts
        .iter()
        .map(|p| p.1)
        .fold(f64::MAX, f64::min)
        .floor()
        .max(0.0);
    let x1 = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max).ceil();
    let y1 = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil();
    [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32]
}

fn rotated_scene(degrees: f64) {
    let (img, drawn) = label();
    let rot = rotate(&img, degrees, 240);
    let got = run(&rot);
    let (w, h) = (img.width(), img.height());
    let errs = judge(&format!("rotated {degrees}°"), &got, &drawn, |r| {
        rotated_rect(r, w, h, degrees)
    });
    assert!(errs.is_empty(), "{}\nall: {got:?}", errs.join("\n"));
}

#[test]
fn label_rotated_90() {
    rotated_scene(90.0);
}

#[test]
fn label_rotated_180() {
    rotated_scene(180.0);
}

#[test]
fn label_rotated_270() {
    rotated_scene(270.0);
}

#[test]
fn label_rotated_45() {
    rotated_scene(45.0);
}

#[test]
fn label_rotated_minus_45() {
    rotated_scene(-45.0);
}

/// Light marks on a dark ground (laser etch).
#[test]
fn inverted_polarity_label_decodes_all_exactly() {
    let (img, drawn) = label();
    let inv = invert(&img);
    let got = run(&inv);
    let errs = judge("inverted", &got, &drawn, |r| r);
    assert!(errs.is_empty(), "{}\nall: {got:?}", errs.join("\n"));
}

/// Contrast squeezed to 30 grey levels, plus a left-to-right brightness ramp.
#[test]
fn low_contrast_with_ramp_decodes_all_exactly() {
    let (img, drawn) = label();
    let mut low = squash(&img, 105, 135);
    let w = low.width();
    for (x, _, p) in low.enumerate_pixels_mut() {
        p.0[0] = (p.0[0] as u32 + 60 * x / w) as u8;
    }
    let got = run(&low);
    let errs = judge("low contrast", &got, &drawn, |r| r);
    assert!(errs.is_empty(), "{}\nall: {got:?}", errs.join("\n"));
}

/// Two copies of the same code in one frame are two symbols ("the same text at
/// a different place is a second symbol").
#[test]
fn two_copies_of_one_code_are_two_symbols() {
    for n in ["QR", "Code128", "DataMatrix"] {
        let c = case(n);
        let sym = render_case(&c, 3);
        let mut img = canvas(sym.width() * 2 + 300, sym.height() + 200, 240);
        paste(&mut img, &sym, 100, 100);
        paste(&mut img, &sym, sym.width() + 200, 100);
        let got = run(&img);
        let same: Vec<_> = got
            .iter()
            .filter(|s| s.symbology == c.name && c.accept.contains(&s.text.as_str()))
            .collect();
        assert_eq!(same.len(), 2, "{n}: expected two symbols, got {got:?}");
        assert_eq!(got.len(), 2, "{n}: unexpected extra symbols: {got:?}");
        assert_ne!(
            same[0].bbox, same[1].bbox,
            "{n}: both copies share one bbox: {got:?}"
        );
    }
}

/// Twenty QR codes in one frame with default options (the default
/// `max_symbols` is above twenty). All must come back, each once.
#[test]
fn many_symbols_in_one_frame() {
    let mut img = canvas(2000, 1700, 240);
    let mut want = Vec::new();
    for i in 0..20u32 {
        let t = format!("QR-{i:02}");
        let sym = render(rxing::BarcodeFormat::QR_CODE, &t, 6, 0, 4);
        paste(&mut img, &sym, 40 + (i % 5) * 390, 40 + (i / 5) * 410);
        want.push(t);
    }
    let frame = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("valid frame");
    let got = decode(frame, &DecodeOptions::default());
    let mut texts: Vec<_> = got.iter().map(|s| s.text.clone()).collect();
    texts.sort();
    let mut extra: Vec<_> = texts.iter().filter(|t| !want.contains(t)).collect();
    extra.dedup();
    assert!(extra.is_empty(), "WRONG VALUES {extra:?}");
    want.sort();
    assert_eq!(texts, want, "each of the 20 codes once");
}

/// Harness check: `rotated_rect` predicts where `rotate` puts a drawn symbol,
/// so the bbox assertions above compare against the right place.
#[test]
fn harness_rotated_rect_matches_rotate() {
    let sym = render_case(&case("Code128"), 2);
    let mut img = canvas(900, 700, 255);
    paste(&mut img, &sym, 300, 200);
    let ink = ink_rect(&img);
    for deg in [45.0, -45.0, 90.0, 180.0, 270.0, 30.0] {
        let rot = rotate(&img, deg, 255);
        let actual = ink_rect(&rot);
        let predicted = rotated_rect(ink, img.width(), img.height(), deg);
        assert!(
            contains(grow(actual, 2), predicted, 0) && contains(grow(predicted, 2), actual, 0),
            "{deg}°: predicted {predicted:?}, rotate() drew {actual:?}"
        );
    }
}

/// Point 4 of the round-2 contract: painting one symbol out must not clip a
/// neighbour's box. Pairs of 1D codes side by side and stacked, separated by
/// only their quiet zones, at eight rotations. Every symbol reported must be
/// a drawn one, and its box must hold its own bars and no more.
#[test]
fn neighbouring_1d_boxes_are_whole_at_every_rotation() {
    let pairs = [
        ("Code128", "EAN13"),
        ("Code39", "ITF"),
        ("Code93", "UPCA"),
        ("Codabar", "EAN8"),
    ];
    let mut errs = Vec::new();
    for (na, nb) in pairs {
        for stacked in [false, true] {
            let (a, b) = (case(na), case(nb));
            let (sa, sb) = (render_case(&a, 3), render_case(&b, 3));
            let (w, h) = if stacked {
                (
                    sa.width().max(sb.width()) + 160,
                    sa.height() + sb.height() + 160,
                )
            } else {
                (
                    sa.width() + sb.width() + 160,
                    sa.height().max(sb.height()) + 160,
                )
            };
            let mut img = canvas(w, h, 240);
            let (bx, by) = if stacked {
                (80, 80 + sa.height())
            } else {
                (80 + sa.width(), 80)
            };
            paste(&mut img, &sa, 80, 80);
            paste(&mut img, &sb, bx, by);
            let ra = ink_rect(&sa);
            let rb = ink_rect(&sb);
            let drawn = [
                Drawn {
                    case: a,
                    ink: [ra[0] + 80, ra[1] + 80, ra[2], ra[3]],
                },
                Drawn {
                    case: b,
                    ink: [rb[0] + bx, rb[1] + by, rb[2], rb[3]],
                },
            ];
            for deg in [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
                let scene = rotate(&img, deg, 240);
                let got = run(&scene);
                let tag = format!(
                    "{na}+{nb} {} at {deg}°",
                    if stacked { "stacked" } else { "side by side" }
                );
                for s in &got {
                    let Some(d) = drawn.iter().find(|d| {
                        d.case.name == s.symbology && d.case.accept.contains(&s.text.as_str())
                    }) else {
                        errs.push(format!("{tag}: WRONG VALUE {} {:?}", s.symbology, s.text));
                        continue;
                    };
                    let ink = rotated_rect(d.ink, w, h, deg);
                    if !contains(s.bbox, ink, 3) {
                        errs.push(format!(
                            "{tag}: {} bbox {:?} clips its bars {ink:?}",
                            s.symbology, s.bbox
                        ));
                    }
                    if !contains(grow(ink, bars_slack(3) + 2), s.bbox, 0) {
                        errs.push(format!(
                            "{tag}: {} bbox {:?} reaches past its bars {ink:?}",
                            s.symbology, s.bbox
                        ));
                    }
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
