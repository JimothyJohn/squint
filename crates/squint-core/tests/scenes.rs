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
    judge_at(scene, got, drawn, ink_of, 3)
}

/// `judge` for symbols drawn at `module` pixels per module.
fn judge_at(
    scene: &str,
    got: &[Symbol],
    drawn: &[Drawn],
    ink_of: impl Fn([u32; 4]) -> [u32; 4],
    module: u32,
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
                let slack = bars_slack(module) + 2;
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

// --- Tilts between the rotation passes; print over and beside the bars ---
//
// The first real target (docs/test-targets.md "Real targets"): a Code128 on a
// RAM module label, tilted about 9°, with the model number printed over the
// top of the bars, the serial overlapping their bottom, and a word about ten
// modules before the first bar. Each cause is isolated here, then combined.

/// One 1D code alone on a light canvas, module 3, 30 modules tall: the long,
/// low shape of a label code, where a small tilt leaves no level line across
/// every bar.
fn lone_code(c: Case) -> (GrayImage, Vec<Drawn>) {
    let sym = render(c.format, c.encode, 3, 30, 6);
    let mut img = canvas(sym.width() + 200, sym.height() + 200, 240);
    paste(&mut img, &sym, 100, 100);
    let r = ink_rect(&sym);
    let ink = [r[0] + 100, r[1] + 100, r[2], r[3]];
    (img, vec![Drawn { case: c, ink }])
}

/// Decodes `img` turned by each angle; every drawn symbol exactly once, its
/// box on the bars, nothing else.
fn judge_tilts(tag: &str, img: &GrayImage, drawn: &[Drawn], module: u32, angles: &[f64]) {
    let (w, h) = img.dimensions();
    let mut errs = Vec::new();
    for &deg in angles {
        let scene = if deg == 0.0 {
            img.clone()
        } else {
            rotate(img, deg, 240)
        };
        let got = run(&scene);
        let e = judge_at(
            &format!("{tag} at {deg}°"),
            &got,
            drawn,
            |r| rotated_rect(r, w, h, deg),
            module,
        );
        if !e.is_empty() {
            errs.extend(e);
            errs.push(format!("    decoded at {deg}°: {got:?}"));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn code128_tilted_between_the_rotation_passes_decodes_exactly() {
    let (img, drawn) = lone_code(case("Code128"));
    judge_tilts("Code128 tilted", &img, &drawn, 3, &SMALL_TILTS);
}

#[test]
fn code93_tilted_between_the_rotation_passes_decodes_exactly() {
    let (img, drawn) = lone_code(case("Code93"));
    judge_tilts("Code93 tilted", &img, &drawn, 3, &SMALL_TILTS);
}

/// README "How decoding works" steps 2 and 4: of 1D codes only Code128 and
/// Code93 are read tilted between the passes; Code39 is held to the older
/// rules, so a tilted one may be missed (and at ±5° it reads with the box the
/// older rules give). It must still never read as anything but itself.
#[test]
fn code39_tilted_between_the_rotation_passes_reports_drawn_value_or_nothing() {
    let c = case("Code39");
    let (img, _) = lone_code(c);
    let mut errs = Vec::new();
    for deg in SMALL_TILTS {
        for s in run(&rotate(&img, deg, 240)) {
            if !(s.symbology == c.name && c.accept.contains(&s.text.as_str())) {
                errs.push(format!("Code39 tilted {deg}°: WRONG VALUE {s:?}"));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Text printed on a label around and over a 1D code. Spans are fractions of
/// the bar width (they may run past either end); distances are in modules.
#[derive(Clone, Copy, Default)]
struct Print {
    /// Text lines over the top of the bars.
    top: &'static [(f64, f64)],
    /// Text lines over the bottom of the bars.
    bottom: &'static [(f64, f64)],
    /// Modules of bar height each line over the bars covers.
    cover: u32,
    /// A word whose ink ends this many modules before the first bar, at the
    /// height of the bars' upper part, with another word and blocks beyond.
    left: Option<u32>,
    /// The same, after the last bar.
    right: Option<u32>,
    /// The side text is three lines covering the whole bar height.
    side_full_height: bool,
    /// The rest of a label: lines above and below, a line ending ten modules
    /// before the bars at their foot, a mark well past the end.
    rest_of_label: bool,
}

/// Nothing printed: the base the scenes below build on.
const NO_PRINT: Print = Print {
    top: &[],
    bottom: &[],
    cover: 0,
    left: None,
    right: None,
    side_full_height: false,
    rest_of_label: false,
};

/// `bars` (bars only, no quiet zone) on a white label with `p` printed on it,
/// the label on a `ground` canvas. Returns the scene and the bars' rectangle
/// in it. Glyphs are 13 modules tall, as on the real label.
fn printed_label(
    bars: &GrayImage,
    module: u32,
    p: Print,
    ground: u8,
    seed: u64,
) -> (GrayImage, [u32; 4]) {
    let m = module;
    let gh = 13 * m;
    let (bw, bh) = bars.dimensions();
    let (mx, my) = (80 * m, 34 * m);
    let mut label = canvas(bw + 2 * mx, bh + 2 * my, 250);
    let (bx, by) = (mx as i64, my as i64);
    paste(&mut label, bars, mx, my);
    let (m_, gh_, bw_, bh_) = (m as i64, gh as i64, bw as i64, bh as i64);
    let mut k = seed * 1000;
    let mut line = |label: &mut GrayImage, from: f64, to: f64, y: i64| {
        k += 1;
        let advance = (gh * 55 / 100 + gh / 4) as f64;
        let n = (((to - from) * bw as f64) / advance).round().max(1.0) as u32;
        let t = text_line(n, gh, k);
        overprint(label, &t, bx + (from * bw as f64) as i64, y);
    };
    for &(from, to) in p.top {
        line(&mut label, from, to, by + p.cover as i64 * m_ - gh_);
    }
    for &(from, to) in p.bottom {
        line(&mut label, from, to, by + bh_ - p.cover as i64 * m_);
    }
    // Side text: a word `gap` modules from the bars, a second word beyond it,
    // and dark blocks beyond that (all outside the quiet zone).
    let side = |label: &mut GrayImage, gap: u32, before: bool, s: u64| {
        let rows: Vec<i64> = if p.side_full_height {
            (0..3).map(|i| by - 2 * m_ + i * (gh_ + m_)).collect()
        } else {
            vec![by - m_]
        };
        for (i, &y) in rows.iter().enumerate() {
            let word = text_line(3, gh, s * 10 + i as u64);
            let other = text_line(4, gh, s * 10 + 5 + i as u64);
            let (ww, ow) = (word.width() as i64, other.width() as i64);
            let space = gh_ / 2;
            if before {
                let x = bx - gap as i64 * m_ - ww;
                overprint(label, &word, x, y);
                overprint(label, &other, x - space - ow, y);
            } else {
                let x = bx + bw_ + gap as i64 * m_;
                overprint(label, &word, x, y);
                overprint(label, &other, x + ww + space, y);
            }
        }
        let mut rng = Rng::new(s);
        for _ in 0..6 {
            let (w, h) = (rng.range(m, 6 * m), rng.range(2 * m, 14 * m));
            let y = (by + rng.range(0, bh) as i64).max(0) as u32;
            let x = if before {
                rng.range(0, (mx - (gap + 35) * m).max(1))
            } else {
                mx + bw + (gap + 35) * m + rng.range(0, (mx - (gap + 35) * m).max(1))
            };
            fill(label, [x, y, w, h], 30);
        }
    };
    if let Some(g) = p.left {
        side(&mut label, g, true, seed + 7);
    }
    if let Some(g) = p.right {
        side(&mut label, g, false, seed + 8);
    }
    if p.rest_of_label {
        // A short word up and to the left, a line along the bottom, a line
        // ending ten modules before the bars at their foot, a mark well past
        // the end.
        overprint(
            &mut label,
            &text_line(3, gh, seed + 11),
            bx - 60 * m_,
            by - 3 * m_ - 2 * gh_,
        );
        line(&mut label, -0.45, 1.1, by + bh_ + 5 * m_);
        let foot = text_line(12, gh, seed + 12);
        overprint(
            &mut label,
            &foot,
            bx - 10 * m_ - foot.width() as i64,
            by + bh_ - gh_,
        );
        fill(
            &mut label,
            [
                (bx + bw_ + 40 * m_) as u32,
                by as u32 + bh / 3,
                10 * m,
                12 * m,
            ],
            30,
        );
    }
    let border = 60;
    let mut img = canvas(
        label.width() + 2 * border,
        label.height() + 2 * border,
        ground,
    );
    paste(&mut img, &label, border, border);
    (img, [mx + border, my + border, bw, bh])
}

/// Level Code128 with `variants` printed on its label, 36 modules tall (the
/// real label's shape: about 250 px of bars at 7 px a module), at 3 px a
/// module and at the real label's 7.
fn level_print_scenes(name: &str, tag: &str, variants: &[(&str, Print)]) {
    let c = case(name);
    let mut errs = Vec::new();
    for module in [3, 7] {
        let bars = crop_to_bars(&render(c.format, c.encode, module, 36, 0));
        for (i, (what, p)) in variants.iter().enumerate() {
            let (img, ink) = printed_label(&bars, module, *p, 240, 100 + i as u64);
            let got = run(&img);
            let e = judge_at(
                &format!("{tag}: {what} ({module} px a module)"),
                &got,
                &[Drawn { case: c, ink }],
                |r| r,
                module,
            );
            if !e.is_empty() {
                errs.extend(e);
                errs.push(format!("    decoded: {got:?}"));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Level Code128, text printed over the top third of the bars, over and below
/// the bottom third, or both: the middle third stays clear, and a level line
/// through it crosses every bar and both quiet zones.
#[test]
fn code128_with_print_over_the_bars_decodes_exactly() {
    level_print_scenes("Code128", "Code128 with print over the bars", &PRINT_OVER);
}

#[test]
fn code93_with_print_over_the_bars_decodes_exactly() {
    level_print_scenes("Code93", "Code93 with print over the bars", &PRINT_OVER);
}

/// Text over the top third, over and under the bottom third, both, and both
/// running ten modules past the ends.
const PRINT_OVER: [(&str, Print); 5] = [
    (
        "text over the top third",
        Print {
            top: &[(0.0, 0.75)],
            cover: 12,
            ..NO_PRINT
        },
    ),
    (
        "text over the bottom third",
        Print {
            bottom: &[(0.4, 1.0)],
            cover: 12,
            ..NO_PRINT
        },
    ),
    (
        "text under the bars, overlapping their foot",
        Print {
            bottom: &[(0.4, 1.0)],
            cover: 5,
            ..NO_PRINT
        },
    ),
    (
        "text over the top and bottom thirds",
        Print {
            top: &[(0.0, 0.75)],
            bottom: &[(0.4, 1.0)],
            cover: 12,
            ..NO_PRINT
        },
    ),
    (
        "text over the top and bottom thirds, running ten modules past both ends",
        Print {
            top: &[(-0.05, 0.75)],
            bottom: &[(0.4, 1.05)],
            cover: 12,
            ..NO_PRINT
        },
    ),
];

/// Level Code128 with a printed word ten modules (the symbology's minimum
/// quiet zone) or twelve before or after the bars, more text and blocks
/// beyond it.
#[test]
fn code128_with_text_ten_modules_from_the_bars_decodes_exactly() {
    level_print_scenes("Code128", "Code128 with text beside it", &TEXT_BESIDE);
}

#[test]
fn code93_with_text_ten_modules_from_the_bars_decodes_exactly() {
    level_print_scenes("Code93", "Code93 with text beside it", &TEXT_BESIDE);
}

/// A word 10 or 12 modules before or after the bars, both sides, and three
/// lines of it the bars' full height.
const TEXT_BESIDE: [(&str, Print); 5] = [
    (
        "a word 10 modules before the first bar",
        Print {
            left: Some(10),
            ..NO_PRINT
        },
    ),
    (
        "a word 12 modules before the first bar",
        Print {
            left: Some(12),
            ..NO_PRINT
        },
    ),
    (
        "a word 10 modules after the last bar",
        Print {
            right: Some(10),
            ..NO_PRINT
        },
    ),
    (
        "words 10 modules before and after",
        Print {
            left: Some(10),
            right: Some(10),
            ..NO_PRINT
        },
    ),
    (
        "three lines of text, the bars' full height, 10 modules before",
        Print {
            left: Some(10),
            side_full_height: true,
            ..NO_PRINT
        },
    ),
];

const REAL_SERIAL: Case = Case {
    format: rxing::BarcodeFormat::CODE_128,
    name: "Code128",
    encode: "1605A5000473338",
    accept: &["1605A5000473338"],
    is_2d: false,
};

/// The real target's layout, drawn: the same 15-character serial in code set
/// B (200 modules) at 7 px a module, 36 modules tall, the model number over
/// the top 11 modules, more text over the top right, the serial over the
/// bottom 11 and ten modules past the end, a word ten modules before the first
/// bar, the rest of the label around it, on a dark ground with light noise.
fn real_like_label() -> (GrayImage, [u32; 4]) {
    let bars = crop_to_bars(&render_code128_set_b(REAL_SERIAL.encode, 7, 36, 0));
    let p = Print {
        top: &[(-0.02, 0.75), (0.82, 1.4)],
        bottom: &[(0.4, 1.05)],
        cover: 11,
        left: Some(10),
        rest_of_label: true,
        ..NO_PRINT
    };
    let (mut img, ink) = printed_label(&bars, 7, p, 90, 900);
    let mut rng = Rng::new(901);
    for px in img.pixels_mut() {
        px.0[0] = (px.0[0] as i32 + rng.range(0, 13) as i32 - 6).clamp(0, 255) as u8;
    }
    (img, ink)
}

/// Every cause at once, level and tilted 9° either way (the real label is
/// turned clockwise, -9 here).
#[test]
fn label_like_the_first_real_target_decodes_exactly() {
    let (img, ink) = real_like_label();
    let drawn = [Drawn {
        case: REAL_SERIAL,
        ink,
    }];
    judge_tilts("real-like label", &img, &drawn, 7, &[0.0, -9.0, 9.0]);
}

/// Harness check: the scenes above are what they claim. On the real-like
/// label the print reaches into the bars' top and bottom and stops short of
/// their middle; the word before the bars ends exactly ten modules from the
/// first bar; and the middle band alone, cut out level, is read by rxing
/// itself as the drawn value. So a miss on these scenes is squint's, not the
/// scene's.
#[test]
fn harness_real_like_label_is_readable_between_the_print() {
    let (img, [x, y, w, h]) = real_like_label();
    let m = 7;
    let bars = crop_to_bars(&render_code128_set_b(REAL_SERIAL.encode, 7, 36, 0));
    // Ink in the bars' gaps (white in `bars`, dark in the scene) by band.
    let ink_in_gaps = |y0: u32, y1: u32| {
        (y0..y1)
            .flat_map(|yy| (0..w).map(move |xx| (xx, yy)))
            .filter(|&(xx, yy)| {
                bars.get_pixel(xx, yy).0[0] > 128 && img.get_pixel(x + xx, y + yy).0[0] < 100
            })
            .count()
    };
    assert!(
        ink_in_gaps(0, 11 * m) > 1000,
        "no print over the top of the bars"
    );
    assert!(
        ink_in_gaps(h - 11 * m, h) > 1000,
        "no print over the bottom of the bars"
    );
    assert_eq!(
        ink_in_gaps(11 * m + 2, h - 11 * m - 2),
        0,
        "print in the clear middle"
    );
    // The nearest ink left of the first bar, along a row through the word.
    // Below the model number's line (it starts four modules before the first
    // bar, as on the real label) and still within the word.
    let row = y + 11 * m + 3;
    let nearest = (0..x).rev().find(|&xx| img.get_pixel(xx, row).0[0] < 100);
    assert_eq!(
        nearest.map(|n| x - n - 1),
        Some(10 * m),
        "gap before the first bar"
    );
    // rxing alone on the clear band, quiet zones and the neighbouring print
    // included.
    let (b0, b1) = (y + 11 * m + 3, y + h - 11 * m - 3);
    let band = image::imageops::crop_imm(&img, 0, b0, img.width(), b1 - b0).to_image();
    let r = rxing::helpers::detect_in_luma(
        band.as_raw().clone(),
        band.width(),
        band.height(),
        Some(rxing::BarcodeFormat::CODE_128),
    )
    .expect("rxing reads the clear band");
    assert_eq!(r.getText(), REAL_SERIAL.encode);
}

/// EAN-13, EAN-8 and UPC-A, 40 modules tall at 3 px a module, with a 3-module
/// bar or a printed word 8, 9 or 10 modules before or after the bars: decoded
/// exactly, once. `dev` before the tilted-label change read every one of
/// these (a bar from 8 modules, a word from 4; measured 2026-12-20), and the
/// change keeps those symbologies on dev's rules.
#[test]
fn ean_and_upc_with_a_bar_or_word_eight_to_ten_modules_away_decode_exactly() {
    use rxing::BarcodeFormat as F;
    let m = 3;
    let mut errs = Vec::new();
    for (fmt, name, text) in [
        (F::EAN_13, "EAN13", "4006381333931"),
        (F::EAN_8, "EAN8", "96385074"),
        (F::UPC_A, "UPCA", "036000291452"),
    ] {
        let bars = draw_modules(&modules(fmt, text), m, 40 * m);
        for kind in ["bar", "word"] {
            let obstacle = if kind == "bar" {
                draw_modules(&[true, true, true], m, 40 * m)
            } else {
                text_line(3, 13 * m, 77)
            };
            let oy = ((bars.height() - obstacle.height()) / 2) as i64;
            for before in [true, false] {
                for d in [8u32, 9, 10] {
                    let w = obstacle.width() + d * m + bars.width();
                    let mut row = GrayImage::from_pixel(w, bars.height(), image::Luma([255]));
                    if before {
                        overprint(&mut row, &obstacle, 0, oy);
                        paste(&mut row, &bars, obstacle.width() + d * m, 0);
                    } else {
                        paste(&mut row, &bars, 0, 0);
                        overprint(&mut row, &obstacle, (bars.width() + d * m) as i64, oy);
                    }
                    let got = run(&on_label(&row, 20 * m));
                    let ok = got.len() == 1 && got[0].symbology == name && got[0].text == text;
                    if !ok {
                        errs.push(format!(
                            "{name} with a {kind} {d} modules {}: expected exactly {name} {text:?}, got {got:?}",
                            if before { "before it" } else { "after it" }
                        ));
                    }
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
