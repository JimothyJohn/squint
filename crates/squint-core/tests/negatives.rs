//! "Exact or absent": images with no code must decode to nothing, and images
//! built to tempt a wrong read must decode to a drawn value or to nothing.
//!
//! Spec: CLAUDE.md design principles ("A missed read is acceptable; a wrong
//! value never is"); README "How decoding works" step 4.

mod common;

use common::*;
use image::{GrayImage, Luma};
use rxing::BarcodeFormat as F;
use squint_core::{decode, DecodeOptions, GrayFrame, Mode, Symbol};

fn run(img: &GrayImage, mode: Mode) -> Vec<Symbol> {
    let frame = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("valid frame");
    decode(
        frame,
        &DecodeOptions {
            mode,
            ..DecodeOptions::default()
        },
    )
}

/// Runs both modes; every symbol reported is a failure.
fn assert_nothing(name: &str, img: &GrayImage) {
    for mode in [Mode::Exhaustive, Mode::Fallback] {
        let got = run(img, mode);
        assert!(
            got.is_empty(),
            "{name} ({mode:?}): reported a code from an image with none: {got:?}"
        );
    }
}

/// Every symbol reported must be one of `allowed` (symbology, text).
fn assert_only(name: &str, img: &GrayImage, allowed: &[(&str, &str)]) -> Vec<Symbol> {
    let got = run(img, Mode::Exhaustive);
    let wrong: Vec<_> = got
        .iter()
        .filter(|s| !allowed.contains(&(s.symbology.as_str(), s.text.as_str())))
        .collect();
    assert!(
        wrong.is_empty(),
        "{name}: WRONG VALUES {wrong:?} (allowed {allowed:?})"
    );
    got
}

#[test]
fn blank_frames_decode_to_nothing() {
    for (w, h) in [(640, 480), (1920, 1080), (97, 13)] {
        for grey in [0u8, 128, 255] {
            assert_nothing(&format!("blank {w}x{h} grey {grey}"), &canvas(w, h, grey));
        }
    }
}

#[test]
fn uniform_noise_decodes_to_nothing() {
    for seed in 1..=4u64 {
        let mut rng = Rng::new(seed);
        let mut img = canvas(800, 600, 0);
        for p in img.pixels_mut() {
            p.0[0] = rng.range(0, 256) as u8;
        }
        assert_nothing(&format!("noise seed {seed}"), &img);
    }
}

/// Salt-and-pepper at a scale where single "modules" are several pixels.
#[test]
fn blocky_binary_noise_decodes_to_nothing() {
    for (seed, block) in [(11u64, 3u32), (12, 5), (13, 8)] {
        let mut rng = Rng::new(seed);
        let mut img = canvas(900, 700, 255);
        for by in 0..700 / block {
            for bx in 0..900 / block {
                if rng.range(0, 2) == 0 {
                    for y in 0..block {
                        for x in 0..block {
                            img.put_pixel(bx * block + x, by * block + y, Luma([0]));
                        }
                    }
                }
            }
        }
        assert_nothing(&format!("blocky noise seed {seed} block {block}"), &img);
    }
}

/// Random filled rectangles of random grey.
fn clutter(seed: u64) -> GrayImage {
    let mut rng = Rng::new(seed);
    let mut img = canvas(1280, 960, 200);
    for _ in 0..150 {
        let (w, h) = (rng.range(4, 200), rng.range(4, 200));
        let (x, y) = (rng.range(0, 1280 - w), rng.range(0, 960 - h));
        let g = rng.range(0, 256) as u8;
        for yy in y..y + h {
            for xx in x..x + w {
                img.put_pixel(xx, yy, Luma([g]));
            }
        }
    }
    img
}

#[test]
fn clutter_decodes_to_nothing() {
    for seed in 21..=24u64 {
        assert_nothing(&format!("clutter seed {seed}"), &clutter(seed));
    }
}

/// Lines of glyph-sized dark blocks: printed text at label scale.
fn text_rows(seed: u64) -> GrayImage {
    let mut rng = Rng::new(seed);
    let mut img = canvas(1200, 800, 245);
    let mut y = 20;
    while y + 30 < 800 {
        let mut x = 20;
        while x + 20 < 1200 {
            let (gw, gh) = (rng.range(2, 14), rng.range(8, 22));
            if rng.range(0, 6) != 0 {
                for yy in y + 22 - gh..y + 22 {
                    for xx in x..x + gw {
                        img.put_pixel(xx, yy, Luma([20]));
                    }
                }
            }
            x += gw + rng.range(2, 6);
        }
        y += 34;
    }
    img
}

#[test]
fn text_like_rows_decode_to_nothing() {
    for seed in 31..=33u64 {
        assert_nothing(&format!("text rows seed {seed}"), &text_rows(seed));
    }
}

/// Vertical stripes of random widths, the closest thing to a 1D code that is
/// not one.
fn stripes(seed: u64) -> GrayImage {
    let mut rng = Rng::new(seed);
    let mut img = canvas(1000, 300, 255);
    let mut x = 60;
    let mut dark = true;
    while x < 940 {
        let w = rng.range(1, 9);
        if dark {
            for xx in x..(x + w).min(940) {
                for yy in 40..260 {
                    img.put_pixel(xx, yy, Luma([0]));
                }
            }
        }
        dark = !dark;
        x += w;
    }
    img
}

#[test]
fn random_stripes_decode_to_nothing() {
    for seed in 41..=48u64 {
        assert_nothing(&format!("random stripes seed {seed}"), &stripes(seed));
    }
}

/// Regular gratings and a checkerboard.
#[test]
fn periodic_patterns_decode_to_nothing() {
    for period in [2u32, 3, 4, 6, 10] {
        let img = GrayImage::from_fn(800, 400, |x, _| {
            Luma([if (x / period) % 2 == 0 { 0 } else { 255 }])
        });
        assert_nothing(&format!("grating period {period}"), &img);
    }
    for cell in [4u32, 9] {
        let img = GrayImage::from_fn(800, 800, |x, y| {
            Luma([if (x / cell + y / cell) % 2 == 0 {
                0
            } else {
                255
            }])
        });
        assert_nothing(&format!("checkerboard cell {cell}"), &img);
    }
}

/// An EAN-13 whose left half comes from one code and right half from another.
/// The result fails the check digit: it is not a valid symbol, so nothing may be
/// reported (neither source code is drawn either).
#[test]
fn spliced_ean13_with_bad_check_digit_decodes_to_nothing() {
    let a = render(F::EAN_13, "4006381333931", 3, 50, 6);
    let b = render(F::EAN_13, "9780201379624", 3, 50, 6);
    assert_eq!(a.dimensions(), b.dimensions());
    let half = a.width() / 2;
    let spliced = GrayImage::from_fn(a.width(), a.height(), |x, y| {
        if x < half {
            *a.get_pixel(x, y)
        } else {
            *b.get_pixel(x, y)
        }
    });
    let mut img = canvas(spliced.width() + 200, spliced.height() + 200, 240);
    paste(&mut img, &spliced, 100, 100);
    // 400638 137962 + check: the drawn check digit 4 is wrong (it should be 5).
    assert_nothing("spliced EAN13", &img);
}

/// Two codes of one symbology joined along a diagonal: rows near the top read
/// code A, rows near the bottom code B, rows in between a mixture that no one
/// printed. Only A or B may be reported. The symbologies without a check
/// character are the dangerous ones.
const SPLICE_PAIRS: [(F, &str, &str, &str); 6] = [
    (F::CODE_39, "Code39", "AAAAAAAA", "BBBBBBBB"),
    (F::CODE_39, "Code39", "12345678", "87654321"),
    (F::CODABAR, "Codabar", "A11111111B", "A22222222B"),
    (F::ITF, "ITF", "11111111111111", "22222222222222"),
    (F::CODE_128, "Code128", "AAAAAAAAAA", "BBBBBBBBBB"),
    (F::CODE_93, "Code93", "AAAAAAAA", "BBBBBBBB"),
];

/// Codes `ta` and `tb` joined along a diagonal on a light canvas, and the
/// values a read may report.
fn diagonal_splice(
    fmt: F,
    name: &'static str,
    ta: &'static str,
    tb: &'static str,
) -> (GrayImage, [(&'static str, &'static str); 4]) {
    let a = render(fmt, ta, 3, 80, 6);
    let b = render(fmt, tb, 3, 80, 6);
    assert_eq!(
        a.dimensions(),
        b.dimensions(),
        "{name}: renders differ in size"
    );
    let (w, h) = a.dimensions();
    let spliced = GrayImage::from_fn(w, h, |x, y| {
        // Above the diagonal: A. Below: B.
        if (x as u64) * (h as u64) > (y as u64) * (w as u64) {
            *a.get_pixel(x, y)
        } else {
            *b.get_pixel(x, y)
        }
    });
    let mut img = canvas(w + 200, h + 200, 240);
    paste(&mut img, &spliced, 100, 100);
    // Codabar may report with or without its start/stop characters.
    let strip = |t: &'static str| -> &'static str {
        if name == "Codabar" {
            &t[1..t.len() - 1]
        } else {
            t
        }
    };
    let allowed = [(name, ta), (name, tb), (name, strip(ta)), (name, strip(tb))];
    (img, allowed)
}

#[test]
fn diagonally_spliced_codes_never_report_a_mixture() {
    for (fmt, name, ta, tb) in SPLICE_PAIRS {
        let (img, allowed) = diagonal_splice(fmt, name, ta, tb);
        assert_only(&format!("{name} diagonal splice"), &img, &allowed);
    }
}

/// Two different codes stacked with no gap: whatever is read must be one of
/// them, never a row that mixes both.
#[test]
fn stacked_codes_report_only_drawn_values() {
    for (fmt, name, ta, tb) in [
        (F::CODE_39, "Code39", "ABC123", "ABC124"),
        (F::CODE_128, "Code128", "STACK-A-01", "STACK-B-02"),
        (F::ITF, "ITF", "12345678901231", "12345678901248"),
    ] {
        let a = render(fmt, ta, 3, 30, 0);
        let b = render(fmt, tb, 3, 30, 0);
        let (w, h) = a.dimensions();
        let mut img = canvas(w + 200, 2 * h + 200, 255);
        paste(&mut img, &a, 100, 100);
        paste(&mut img, &b, 100, 100 + h);
        assert_only(&format!("{name} stacked"), &img, &[(name, ta), (name, tb)]);
    }
}

/// A clean code damaged by a scratch, a blot and a missing chunk: the result is
/// the drawn value or nothing.
#[test]
fn damaged_codes_report_drawn_value_or_nothing() {
    let mut rng = Rng::new(51);
    let mut errs = Vec::new();
    for c in CASES {
        let sym = render_case(c, 3);
        let (w, h) = sym.dimensions();
        for damage in 0..4 {
            let mut d = sym.clone();
            match damage {
                // A white vertical scratch through the middle.
                0 => {
                    for y in 0..h {
                        for x in w / 2 - 2..w / 2 + 2 {
                            d.put_pixel(x, y, Luma([255]));
                        }
                    }
                }
                // A black horizontal scratch.
                1 => {
                    for y in h / 2 - 2..h / 2 + 2 {
                        for x in 0..w {
                            d.put_pixel(x, y, Luma([0]));
                        }
                    }
                }
                // Random dark blots.
                2 => {
                    for _ in 0..12 {
                        let (bx, by) = (rng.range(0, w - 8), rng.range(0, h - 8));
                        for y in by..by + 8 {
                            for x in bx..bx + 8 {
                                d.put_pixel(x, y, Luma([0]));
                            }
                        }
                    }
                }
                // The right fifth torn off.
                _ => {
                    for y in 0..h {
                        for x in w * 4 / 5..w {
                            d.put_pixel(x, y, Luma([255]));
                        }
                    }
                }
            }
            let mut img = canvas(w + 200, h + 200, 240);
            paste(&mut img, &d, 100, 100);
            let allowed: Vec<(&str, &str)> = c.accept.iter().map(|t| (c.name, *t)).collect();
            let label = format!("{} damage {damage}", c.name);
            match std::panic::catch_unwind(|| run(&img, Mode::Exhaustive)) {
                Err(_) => errs.push(format!("{label}: decode PANICKED")),
                Ok(got) => {
                    for s in got {
                        if !allowed.contains(&(s.symbology.as_str(), s.text.as_str())) {
                            errs.push(format!("{label}: WRONG VALUE {s:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// A code next to clutter, noise and text: the code decodes, nothing else does.
#[test]
fn code_amid_clutter_reports_only_the_code() {
    let mut rng = Rng::new(61);
    let mut img = canvas(1600, 1000, 210);
    for p in img.pixels_mut() {
        p.0[0] = (p.0[0] as u32 + rng.range(0, 30)) as u8;
    }
    for _ in 0..60 {
        let (w, h) = (rng.range(4, 120), rng.range(4, 120));
        let (x, y) = (rng.range(0, 1600 - w), rng.range(0, 1000 - h));
        let g = rng.range(0, 256) as u8;
        for yy in y..y + h {
            for xx in x..x + w {
                img.put_pixel(xx, yy, Luma([g]));
            }
        }
    }
    let qr = case("QR");
    let c128 = case("Code128");
    paste(&mut img, &render_case(&qr, 4), 1100, 500);
    paste(&mut img, &render_case(&c128, 3), 150, 650);
    let got = assert_only(
        "clutter scene",
        &img,
        &[(qr.name, qr.accept[0]), (c128.name, c128.accept[0])],
    );
    assert_eq!(got.len(), 2, "both codes should be found: {got:?}");
}

// --- At the small tilts between the rotation passes ---
//
// A pass that reads labels tilted between level and 45° must not find codes
// in what has none, nor mix two codes, at those tilts.

#[test]
fn text_like_rows_at_small_tilts_decode_to_nothing() {
    for (i, deg) in SMALL_TILTS.iter().enumerate() {
        let seed = 31 + (i as u64 % 3);
        let img = rotate(&text_rows(seed), *deg, 245);
        assert_nothing(&format!("text rows seed {seed} at {deg}°"), &img);
    }
}

#[test]
fn clutter_at_small_tilts_decodes_to_nothing() {
    for (i, deg) in SMALL_TILTS.iter().enumerate() {
        let seed = 21 + (i as u64 % 4);
        let img = rotate(&clutter(seed), *deg, 200);
        assert_nothing(&format!("clutter seed {seed} at {deg}°"), &img);
    }
}

#[test]
fn random_stripes_at_small_tilts_decode_to_nothing() {
    for (i, deg) in SMALL_TILTS.iter().enumerate() {
        let seed = 41 + (i as u64 % 8);
        let img = rotate(&stripes(seed), *deg, 255);
        assert_nothing(&format!("random stripes seed {seed} at {deg}°"), &img);
    }
}

/// A label's worth of printed text (seven-segment glyphs, whose vertical
/// strokes look like bars), at the size of the real label's text (91 px) and
/// at 3 px a module's equivalent (39 px), level and at every small tilt.
fn printed_text(gh: u32, seed: u64) -> GrayImage {
    let mut img = canvas(1500, 900, 250);
    let mut y = 30;
    let mut k = seed;
    while y + gh + 30 < 900 {
        let line = text_line(1400 / (gh * 55 / 100 + gh / 4), gh, k);
        overprint(&mut img, &line, 40, y as i64);
        y += gh + gh / 3;
        k += 1;
    }
    img
}

#[test]
fn printed_text_at_small_tilts_decodes_to_nothing() {
    for (i, deg) in std::iter::once(0.0).chain(SMALL_TILTS).enumerate() {
        let gh = if i % 2 == 0 { 91 } else { 39 };
        let img = printed_text(gh, 500 + i as u64);
        let img = if deg == 0.0 {
            img
        } else {
            rotate(&img, deg, 250)
        };
        assert_nothing(&format!("printed text {gh} px at {deg}°"), &img);
    }
}

/// Random stripes with lines of text printed over their top and bottom, the
/// middle clear, level and at ±9°: what a label code with print over it looks
/// like when it is not a code.
#[test]
fn random_stripes_with_print_over_them_decode_to_nothing() {
    for seed in 41..=48u64 {
        let mut img = stripes(seed);
        // Stripes span x 60..940, y 40..260.
        overprint(&mut img, &text_line(16, 60, seed * 7), 40, 30);
        overprint(&mut img, &text_line(14, 60, seed * 7 + 1), 300, 210);
        for deg in [0.0, -9.0, 9.0] {
            let scene = if deg == 0.0 {
                img.clone()
            } else {
                rotate(&img, deg, 255)
            };
            assert_nothing(
                &format!("random stripes seed {seed} with print over them at {deg}°"),
                &scene,
            );
        }
    }
}

#[test]
fn diagonally_spliced_codes_at_small_tilts_never_report_a_mixture() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in SPLICE_PAIRS {
        let (img, allowed) = diagonal_splice(fmt, name, ta, tb);
        for deg in SMALL_TILTS {
            let scene = rotate(&img, deg, 240);
            for s in run(&scene, Mode::Exhaustive) {
                if !allowed.contains(&(s.symbology.as_str(), s.text.as_str())) {
                    errs.push(format!(
                        "{name} {ta}/{tb} diagonal splice at {deg}°: WRONG VALUE {s:?}"
                    ));
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn stacked_codes_at_small_tilts_report_only_drawn_values() {
    for (fmt, name, ta, tb) in [
        (F::CODE_39, "Code39", "ABC123", "ABC124"),
        (F::CODE_128, "Code128", "STACK-A-01", "STACK-B-02"),
        (F::ITF, "ITF", "12345678901231", "12345678901248"),
    ] {
        let a = render(fmt, ta, 3, 30, 0);
        let b = render(fmt, tb, 3, 30, 0);
        let (w, h) = a.dimensions();
        let mut img = canvas(w + 200, 2 * h + 200, 255);
        paste(&mut img, &a, 100, 100);
        paste(&mut img, &b, 100, 100 + h);
        for deg in SMALL_TILTS {
            let scene = rotate(&img, deg, 255);
            assert_only(
                &format!("{name} stacked at {deg}°"),
                &scene,
                &[(name, ta), (name, tb)],
            );
        }
    }
}

// --- Round 2: short strips of symbologies with no check character ---
//
// Code39, ITF and Codabar must read the same text in four bands across the
// bars' height, or two when the strip is under 12 rows. Strips 9 to 14 px
// high sit either side of that line.

/// `text` as `fmt`, `module` px a module, bars exactly `h` px high, on white
/// with a ten-module quiet zone, on a light canvas.
fn short_strip(fmt: F, text: &str, module: u32, h: u32) -> GrayImage {
    let row = render(fmt, text, module, 1, 10);
    // `render` puts the bars in rows 10*module..11*module; repeat one of them.
    let y = 10 * module;
    let mut img = canvas(row.width() + 120, h + 20 * module + 120, 240);
    let mut white = GrayImage::from_pixel(row.width(), h + 20 * module, Luma([255]));
    for yy in 0..h {
        for x in 0..row.width() {
            white.put_pixel(x, 10 * module + yy, *row.get_pixel(x, y));
        }
    }
    paste(&mut img, &white, 60, 60);
    img
}

const CHECKLESS_PAIRS: [(F, &str, &str, &str); 4] = [
    (F::CODE_39, "Code39", "AAAAAAAA", "BBBBBBBB"),
    (F::CODE_39, "Code39", "12345678", "87654321"),
    (F::ITF, "ITF", "11111111111111", "22222222222222"),
    (F::CODABAR, "Codabar", "A11111111B", "A22222222B"),
];

const STRIP_HEIGHTS: [u32; 6] = [9, 10, 11, 12, 13, 14];

/// Both values of a pair, Codabar with and without start/stop characters.
fn checkless_allowed(
    name: &'static str,
    ta: &'static str,
    tb: &'static str,
) -> [(&'static str, &'static str); 4] {
    let strip = |t: &'static str| -> &'static str {
        if name == "Codabar" {
            &t[1..t.len() - 1]
        } else {
            t
        }
    };
    [(name, ta), (name, tb), (name, strip(ta)), (name, strip(tb))]
}

/// Collects every reported symbol outside `allowed`, level and at ±5°.
fn judge_strip(tag: &str, img: &GrayImage, allowed: &[(&str, &str)], errs: &mut Vec<String>) {
    for deg in [0.0, -5.0, 5.0] {
        let scene = if deg == 0.0 {
            img.clone()
        } else {
            rotate(img, deg, 240)
        };
        for s in run(&scene, Mode::Exhaustive) {
            if !allowed.contains(&(s.symbology.as_str(), s.text.as_str())) {
                errs.push(format!("{tag} at {deg}°: WRONG VALUE {s:?}"));
            }
        }
    }
}

/// Two codes joined along the strip's diagonal: every row but the first and
/// last mixes them. Only A or B may come back.
#[test]
fn short_checkless_strips_spliced_on_the_diagonal_never_report_a_mixture() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in CHECKLESS_PAIRS {
        for module in [2, 3] {
            for h in STRIP_HEIGHTS {
                let a = short_strip(fmt, ta, module, h);
                let b = short_strip(fmt, tb, module, h);
                assert_eq!(a.dimensions(), b.dimensions(), "{name}: renders differ");
                let (w, hh) = a.dimensions();
                // Bars occupy rows y0..y0+h; splice along their diagonal.
                let y0 = 60 + 10 * module;
                let img = GrayImage::from_fn(w, hh, |x, y| {
                    let below =
                        y >= y0 && ((y - y0) as u64) * (w as u64) >= (x as u64) * (h as u64);
                    if below {
                        *b.get_pixel(x, y)
                    } else {
                        *a.get_pixel(x, y)
                    }
                });
                let tag =
                    format!("{name} {ta}/{tb} strip {h} px, module {module}, diagonal splice");
                judge_strip(&tag, &img, &checkless_allowed(name, ta, tb), &mut errs);
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Top rows from one code, the rest from the other, the seam at a third and
/// at a half of the strip: each band may read a whole code; a read of one
/// band must never be reported as the other's, nor a mixture.
#[test]
fn short_checkless_strips_spliced_across_report_only_drawn_values() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in CHECKLESS_PAIRS {
        for module in [2, 3] {
            for h in STRIP_HEIGHTS {
                let a = short_strip(fmt, ta, module, h);
                let b = short_strip(fmt, tb, module, h);
                let y0 = 60 + 10 * module;
                for seam in [h / 3, h / 2] {
                    let img = GrayImage::from_fn(a.width(), a.height(), |x, y| {
                        if y >= y0 + seam {
                            *b.get_pixel(x, y)
                        } else {
                            *a.get_pixel(x, y)
                        }
                    });
                    let tag = format!(
                        "{name} {ta}/{tb} strip {h} px, module {module}, seam after {seam} rows"
                    );
                    judge_strip(&tag, &img, &checkless_allowed(name, ta, tb), &mut errs);
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Short strips torn: the right 30% or the right 10% whited out (the stop
/// pattern gone). Nothing whole is drawn: nothing may come back.
#[test]
fn short_checkless_strips_torn_decode_to_nothing() {
    let mut errs = Vec::new();
    for (fmt, name, ta, _) in CHECKLESS_PAIRS {
        for module in [2, 3] {
            for h in STRIP_HEIGHTS {
                let a = short_strip(fmt, ta, module, h);
                let bars = ink_rect(&a);
                for frac in [0.1, 0.3] {
                    let mut t = a.clone();
                    let from = bars[0] + bars[2] - (bars[2] as f64 * frac) as u32;
                    for y in bars[1]..bars[1] + bars[3] {
                        for x in from..bars[0] + bars[2] {
                            t.put_pixel(x, y, Luma([255]));
                        }
                    }
                    let tag = format!(
                        "{name} {ta} strip {h} px, module {module}, torn {:.0}% from the right",
                        frac * 100.0
                    );
                    judge_strip(&tag, &t, &[], &mut errs);
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Short, whole, legitimate codes with no check character, bars 12 to 20 px
/// high: the drawn value or nothing. How many come back is printed, not
/// asserted (a miss is allowed).
#[test]
fn short_checkless_codes_decode_exactly_or_not_at_all() {
    let mut errs = Vec::new();
    let (mut read, mut total) = (0, 0);
    for (fmt, name, text) in [
        (F::CODE_39, "Code39", "SQUINT-39"),
        (F::ITF, "ITF", "00123456789012"),
        (F::CODABAR, "Codabar", "A40156B"),
    ] {
        let allowed = checkless_allowed(name, text, text);
        for module in [2, 3] {
            for h in [12, 14, 16, 18, 20] {
                let img = short_strip(fmt, text, module, h);
                for deg in [0.0, -5.0, 5.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    total += 1;
                    let got = run(&scene, Mode::Exhaustive);
                    if !got.is_empty() {
                        read += 1;
                    }
                    for s in got {
                        if !allowed.contains(&(s.symbology.as_str(), s.text.as_str())) {
                            errs.push(format!(
                                "{name} {text} {h} px, module {module}, at {deg}°: WRONG VALUE {s:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    eprintln!("short check-less codes read: {read}/{total}");
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
