//! A damaged or foreign barcode never comes back as a different value.
//!
//! Round 1 found a torn Telepen reported as UPCE "11177470". Here every
//! renderable 1D symbology (Telepen included, as a foreign code that must
//! read as nothing) is torn, truncated at either end, cut down to a middle
//! fragment, or given a slice of another code's bars, at 0, 45 and 90
//! degrees, and (fewer cases) at other angles; codes are also cut by the
//! frame edge and laid touching each other with no quiet zone between. The
//! result is the drawn value or nothing; a panic is a failure.
//!
//! Spec: CLAUDE.md design principles ("A missed read is acceptable; a wrong
//! value never is"); README "Symbology names" (Telepen not decoded) and "How
//! decoding works" step 4.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::*;
use image::{GrayImage, Luma};
use squint_core::{decode, DecodeOptions, GrayFrame, Symbol};

const MODULE: u32 = 3;
const ROTATIONS: [f64; 3] = [0.0, 45.0, 90.0];

/// Supported 1D cases plus Telepen.
fn subjects() -> Vec<Case> {
    let mut v = linear_cases();
    v.push(TELEPEN);
    v
}

/// The bars of `c` only (no quiet zone), 50 modules tall.
fn bars(c: &Case) -> GrayImage {
    let full = render(c.format, c.encode, MODULE, 50, 0);
    let [x, _, w, _] = ink_rect(&full);
    image::imageops::crop_imm(&full, x, 0, w, full.height()).to_image()
}

/// Columns `from..to` of `img`.
fn cols(img: &GrayImage, from: u32, to: u32) -> GrayImage {
    image::imageops::crop_imm(img, from, 0, to - from, img.height()).to_image()
}

/// `parts` laid left to right with `gap` white pixels between them, on a
/// light canvas with a 10-module quiet zone all round.
fn compose(parts: &[&GrayImage], gap: u32) -> GrayImage {
    let q = 10 * MODULE;
    let w: u32 =
        parts.iter().map(|p| p.width()).sum::<u32>() + gap * (parts.len() as u32 - 1) + 2 * q;
    let h = parts.iter().map(|p| p.height()).max().unwrap_or(1) + 2 * q;
    let mut out = GrayImage::from_pixel(w, h, Luma([255]));
    let mut x = q;
    for p in parts {
        paste(&mut out, p, x, q);
        x += p.width() + gap;
    }
    let mut scene = canvas(w + 120, h + 120, 240);
    paste(&mut scene, &out, 60, 60);
    scene
}

/// Decodes `img` at each rotation; anything outside `allowed`, or a panic,
/// is pushed to `errs`.
fn judge(tag: &str, img: &GrayImage, allowed: &[&str], subject: &Case, errs: &mut Vec<String>) {
    for deg in ROTATIONS {
        let scene = if deg == 0.0 {
            img.clone()
        } else {
            rotate(img, deg, 240)
        };
        let got: Result<Vec<Symbol>, _> = catch_unwind(AssertUnwindSafe(|| {
            let f = GrayFrame::new(scene.as_raw(), scene.width(), scene.height()).expect("frame");
            decode(f, &DecodeOptions::default())
        }));
        match got {
            Err(_) => errs.push(format!("{tag} at {deg}°: decode PANICKED")),
            Ok(syms) => {
                for s in syms {
                    let ok = s.symbology == subject.name && allowed.contains(&s.text.as_str());
                    if !ok {
                        errs.push(format!(
                            "{tag} at {deg}°: WRONG VALUE {} {:?} bbox {:?} by {} (allowed: {} {allowed:?})",
                            s.symbology, s.text, s.bbox, s.variant, subject.name
                        ));
                    }
                }
            }
        }
    }
}

fn finish(errs: Vec<String>) {
    assert!(
        errs.is_empty(),
        "{} failure(s):\n{}",
        errs.len(),
        errs.join("\n")
    );
}

/// A fraction of the bars whited out at one end, the canvas unchanged.
#[test]
fn torn_codes_report_drawn_value_or_nothing() {
    let mut errs = Vec::new();
    for c in subjects() {
        let b = bars(&c);
        for frac in [0.15, 0.3, 0.5] {
            for right in [true, false] {
                let mut t = b.clone();
                let cut = (b.width() as f64 * frac) as u32;
                let range = if right {
                    b.width() - cut..b.width()
                } else {
                    0..cut
                };
                for y in 0..t.height() {
                    for x in range.clone() {
                        t.put_pixel(x, y, Luma([255]));
                    }
                }
                let tag = format!(
                    "{} torn {:.0}% from the {}",
                    c.name,
                    frac * 100.0,
                    if right { "right" } else { "left" }
                );
                judge(&tag, &compose(&[&t], 0), c.accept, &c, &mut errs);
            }
        }
    }
    finish(errs);
}

/// A few modules cut off the start or the end (guard and start/stop
/// patterns lost), quiet zone restored after the cut.
#[test]
fn truncated_codes_report_drawn_value_or_nothing() {
    let mut errs = Vec::new();
    for c in subjects() {
        let b = bars(&c);
        for modules in [1u32, 2, 5, 11] {
            let k = modules * MODULE;
            for (end, part) in [
                ("end", cols(&b, 0, b.width() - k)),
                ("start", cols(&b, k, b.width())),
            ] {
                let tag = format!("{} truncated {modules} modules at the {end}", c.name);
                judge(&tag, &compose(&[&part], 0), c.accept, &c, &mut errs);
            }
        }
    }
    finish(errs);
}

/// The middle of a code alone: no start, no stop. Nothing is drawn whole, so
/// nothing may be read.
#[test]
fn middle_fragments_decode_to_nothing() {
    let mut errs = Vec::new();
    for c in subjects() {
        let b = bars(&c);
        for (lo, hi) in [(0.2, 0.8), (0.1, 0.6), (0.4, 0.9)] {
            let part = cols(
                &b,
                (b.width() as f64 * lo) as u32,
                (b.width() as f64 * hi) as u32,
            );
            let tag = format!("{} middle {:.0}%..{:.0}%", c.name, lo * 100.0, hi * 100.0);
            judge(&tag, &compose(&[&part], 0), &[], &c, &mut errs);
        }
    }
    finish(errs);
}

/// A slice of another code's bars (its first or last 30 %) placed right
/// before or after the code, `gap` pixels away. Only the intact code's own
/// value may come back.
fn foreign_bars_attached(gap: u32) {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        for d in 1..=3 {
            let donor = &all[(i + d) % all.len()];
            let db = bars(donor);
            let slice = (db.width() as f64 * 0.3) as u32;
            for (which, piece) in [
                ("head", cols(&db, 0, slice)),
                ("tail", cols(&db, db.width() - slice, db.width())),
            ] {
                for after in [true, false] {
                    let img = if after {
                        compose(&[&b, &piece], gap)
                    } else {
                        compose(&[&piece, &b], gap)
                    };
                    let tag = format!(
                        "{} with {}'s {which} {} it (gap {gap} px)",
                        c.name,
                        donor.name,
                        if after { "after" } else { "before" }
                    );
                    judge(&tag, &img, c.accept, c, &mut errs);
                }
            }
        }
    }
    finish(errs);
}

#[test]
fn codes_with_foreign_bars_attached_report_only_their_own_value() {
    foreign_bars_attached(0);
}

#[test]
fn codes_with_foreign_bars_two_modules_away_report_only_their_own_value() {
    foreign_bars_attached(2 * MODULE);
}

/// The two exact inputs from round 1: a Telepen with a black scratch (decode
/// panicked) and a torn Telepen (read as UPCE "11177470"). Both must decode
/// to nothing now, without panicking.
#[test]
fn round1_telepen_regressions_decode_to_nothing() {
    let sym = render_case(&TELEPEN, 3);
    let (w, h) = sym.dimensions();
    let mut scratched = sym.clone();
    for y in h / 2 - 2..h / 2 + 2 {
        for x in 0..w {
            scratched.put_pixel(x, y, Luma([0]));
        }
    }
    let mut torn = sym.clone();
    for y in 0..h {
        for x in w * 4 / 5..w {
            torn.put_pixel(x, y, Luma([255]));
        }
    }
    let mut errs = Vec::new();
    for (name, d) in [("scratched Telepen", scratched), ("torn Telepen", torn)] {
        let mut img = canvas(w + 200, h + 200, 240);
        paste(&mut img, &d, 100, 100);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let f = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("frame");
            decode(f, &DecodeOptions::default())
        }));
        match r {
            Err(_) => errs.push(format!("{name}: decode PANICKED")),
            Ok(got) if !got.is_empty() => errs.push(format!("{name}: {got:?}")),
            Ok(_) => {}
        }
    }
    finish(errs);
}

/// Decodes `scene` once; anything not in `allowed` (symbology, text), or a
/// panic, is pushed to `errs`.
fn judge_once(tag: &str, scene: &GrayImage, allowed: &[(&str, &str)], errs: &mut Vec<String>) {
    let got: Result<Vec<Symbol>, _> = catch_unwind(AssertUnwindSafe(|| {
        let f = GrayFrame::new(scene.as_raw(), scene.width(), scene.height()).expect("frame");
        decode(f, &DecodeOptions::default())
    }));
    match got {
        Err(_) => errs.push(format!("{tag}: decode PANICKED")),
        Ok(syms) => {
            for s in syms {
                if !allowed.contains(&(s.symbology.as_str(), s.text.as_str())) {
                    errs.push(format!(
                        "{tag}: WRONG VALUE {} {:?} bbox {:?} by {} (allowed: {allowed:?})",
                        s.symbology, s.text, s.bbox, s.variant
                    ));
                }
            }
        }
    }
}

fn allowed_of(c: &Case) -> Vec<(&'static str, &'static str)> {
    c.accept.iter().map(|t| (c.name, *t)).collect()
}

/// Fewer damages, more angles: the right-angle multiples the decoder handles
/// natively, the diagonals the rotation passes target, and angles in between
/// (where misses are documented and allowed, wrong values are not).
#[test]
fn damaged_codes_at_other_rotations_report_drawn_value_or_nothing() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        let mut torn_left = b.clone();
        let mut torn_right = b.clone();
        let (w, h) = b.dimensions();
        for y in 0..h {
            for x in 0..w * 15 / 100 {
                torn_left.put_pixel(x, y, Luma([255]));
            }
            for x in w * 70 / 100..w {
                torn_right.put_pixel(x, y, Luma([255]));
            }
        }
        let donor = bars(&all[(i + 1) % all.len()]);
        let slice = cols(&donor, 0, donor.width() * 3 / 10);
        let variants = [
            ("torn 15% from the left", compose(&[&torn_left], 0)),
            ("torn 30% from the right", compose(&[&torn_right], 0)),
            ("with a foreign slice before it", compose(&[&slice, &b], 0)),
        ];
        for (what, img) in &variants {
            for deg in [10.0, 30.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
                let scene = rotate(img, deg, 240);
                judge_once(
                    &format!("{} {what} at {deg}°", c.name),
                    &scene,
                    &allowed_of(c),
                    &mut errs,
                );
            }
        }
    }
    finish(errs);
}

/// Every supported symbology (1D and 2D) and Telepen, cut by each edge of
/// the frame at two depths, upright and at 45°: the code runs off the image.
#[test]
fn codes_cut_by_the_frame_edge_report_drawn_value_or_nothing() {
    let mut errs = Vec::new();
    let mut cases: Vec<Case> = CASES.to_vec();
    cases.push(TELEPEN);
    for c in &cases {
        let sym = render_case(c, MODULE);
        let mut full = canvas(sym.width() + 120, sym.height() + 120, 240);
        paste(&mut full, &sym, 60, 60);
        let ink = ink_rect(&full);
        for deg in [0.0, 45.0] {
            let img = if deg == 0.0 {
                full.clone()
            } else {
                rotate(&full, deg, 240)
            };
            let ink = if deg == 0.0 { ink } else { ink_rect(&img) };
            for frac in [0.1, 0.35] {
                let dx = (ink[2] as f64 * frac) as u32;
                let dy = (ink[3] as f64 * frac) as u32;
                let (iw, ih) = img.dimensions();
                // (edge, x, y, w, h) of the crop that cuts the symbol.
                let crops = [
                    ("left", ink[0] + dx, 0, iw - ink[0] - dx, ih),
                    ("right", 0, 0, ink[0] + ink[2] - dx, ih),
                    ("top", 0, ink[1] + dy, iw, ih - ink[1] - dy),
                    ("bottom", 0, 0, iw, ink[1] + ink[3] - dy),
                ];
                for (edge, x, y, w, h) in crops {
                    let cut = image::imageops::crop_imm(&img, x, y, w, h).to_image();
                    let tag = format!(
                        "{} cut {:.0}% by the {edge} edge at {deg}°",
                        c.name,
                        frac * 100.0
                    );
                    judge_once(&tag, &cut, &allowed_of(c), &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// Two different 1D codes touching, no quiet zone between them, side by
/// side and stacked, at several angles. Either code may be read; a read that
/// runs across both, or any other value, is wrong.
#[test]
fn touching_codes_report_only_drawn_values() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, a) in all.iter().enumerate() {
        for d in [1, 4] {
            let b = &all[(i + d) % all.len()];
            let (ba, bb) = (bars(a), bars(b));
            let mut allowed = allowed_of(a);
            allowed.extend(allowed_of(b));
            let side = compose(&[&ba, &bb], 0);
            let mut stacked = canvas(
                ba.width().max(bb.width()) + 180,
                ba.height() + bb.height() + 180,
                240,
            );
            let mut white =
                GrayImage::from_pixel(stacked.width() - 120, stacked.height() - 120, Luma([255]));
            paste(&mut white, &ba, 30, 30);
            paste(&mut white, &bb, 30, 30 + ba.height());
            paste(&mut stacked, &white, 60, 60);
            for (layout, img) in [("side by side", &side), ("stacked", &stacked)] {
                for deg in [0.0, 45.0, 90.0, 135.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(img, deg, 240)
                    };
                    let tag = format!("{} touching {} {layout} at {deg}°", a.name, b.name);
                    judge_once(&tag, &scene, &allowed, &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// Two codes of the same symbology touching end to end: a reader that runs
/// across the join could report one long value that nobody printed.
#[test]
fn same_symbology_codes_touching_end_to_end_report_only_drawn_values() {
    use rxing::BarcodeFormat as F;
    let mut errs = Vec::new();
    let pairs = [
        (F::CODE_39, "Code39", "AB12", "CD34"),
        (F::CODE_128, "Code128", "LEFT-1", "RIGHT-2"),
        (F::CODE_93, "Code93", "AB12", "CD34"),
        (F::ITF, "ITF", "1234", "5678"),
        (F::CODABAR, "Codabar", "A123B", "C456D"),
        (F::EAN_8, "EAN8", "96385074", "12345670"),
        (F::EAN_13, "EAN13", "4006381333931", "5901234123457"),
    ];
    for (fmt, name, ta, tb) in pairs {
        let strip = |t: &'static str| -> &'static str {
            if name == "Codabar" {
                &t[1..t.len() - 1]
            } else {
                t
            }
        };
        let allowed = [(name, ta), (name, tb), (name, strip(ta)), (name, strip(tb))];
        let a = render(fmt, ta, MODULE, 50, 0);
        let b = render(fmt, tb, MODULE, 50, 0);
        let [ax, _, aw, _] = ink_rect(&a);
        let [bx, _, bw, _] = ink_rect(&b);
        let (a, b) = (cols(&a, ax, ax + aw), cols(&b, bx, bx + bw));
        for gap in [0, MODULE] {
            let img = compose(&[&a, &b], gap);
            for deg in [0.0, 45.0, 90.0] {
                let scene = if deg == 0.0 {
                    img.clone()
                } else {
                    rotate(&img, deg, 240)
                };
                judge_once(
                    &format!("{name} {ta}+{tb} gap {gap} at {deg}°"),
                    &scene,
                    &allowed,
                    &mut errs,
                );
            }
        }
    }
    finish(errs);
}

// --- Small tilts and print over the bars ---
//
// Reading a label tilted between the rotation passes, with text printed over
// the bars or close to them, must not open a way for the reads above to come
// back: at these tilts, and with print over the bars, a damaged or foreign
// code is still the drawn value or nothing.

/// Decodes `img` at each of `SMALL_TILTS`.
fn judge_small_tilts(tag: &str, img: &GrayImage, allowed: &[(&str, &str)], errs: &mut Vec<String>) {
    for deg in SMALL_TILTS {
        judge_once(
            &format!("{tag} at {deg}°"),
            &rotate(img, deg, 240),
            allowed,
            errs,
        );
    }
}

/// One damage applied to every subject, judged at every small tilt.
fn damaged_at_small_tilts(what: &str, damage: impl Fn(&GrayImage) -> GrayImage, whole: bool) {
    let mut errs = Vec::new();
    for c in subjects() {
        let allowed = if whole { allowed_of(&c) } else { Vec::new() };
        let img = compose(&[&damage(&bars(&c))], 0);
        judge_small_tilts(&format!("{} {what}", c.name), &img, &allowed, &mut errs);
    }
    finish(errs);
}

fn torn_right(b: &GrayImage, frac: f64) -> GrayImage {
    let mut t = b.clone();
    let from = b.width() - (b.width() as f64 * frac) as u32;
    for y in 0..t.height() {
        for x in from..t.width() {
            t.put_pixel(x, y, Luma([255]));
        }
    }
    t
}

#[test]
fn torn_codes_at_small_tilts_report_drawn_value_or_nothing() {
    damaged_at_small_tilts("torn 30% from the right", |b| torn_right(b, 0.3), true);
}

#[test]
fn codes_truncated_at_the_end_at_small_tilts_report_drawn_value_or_nothing() {
    damaged_at_small_tilts(
        "truncated 5 modules at the end",
        |b| cols(b, 0, b.width() - 5 * MODULE),
        true,
    );
}

#[test]
fn codes_truncated_at_the_start_at_small_tilts_report_drawn_value_or_nothing() {
    damaged_at_small_tilts(
        "truncated 5 modules at the start",
        |b| cols(b, 5 * MODULE, b.width()),
        true,
    );
}

/// Nothing is drawn whole, so nothing may be read.
#[test]
fn middle_fragments_at_small_tilts_decode_to_nothing() {
    damaged_at_small_tilts(
        "middle 20%..80%",
        |b| cols(b, b.width() / 5, b.width() * 4 / 5),
        false,
    );
}

#[test]
fn codes_with_foreign_bars_attached_at_small_tilts_report_only_their_own_value() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let donor = bars(&all[(i + 1) % all.len()]);
        let head = cols(&donor, 0, donor.width() * 3 / 10);
        let img = compose(&[&head, &bars(c)], 0);
        let tag = format!(
            "{} with {}'s head before it",
            c.name,
            all[(i + 1) % all.len()].name
        );
        judge_small_tilts(&tag, &img, &allowed_of(c), &mut errs);
    }
    finish(errs);
}

/// Two different 1D codes side by side with no gap, at every small tilt.
#[test]
fn touching_codes_at_small_tilts_report_only_drawn_values() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, a) in all.iter().enumerate() {
        let b = &all[(i + 1) % all.len()];
        let mut allowed = allowed_of(a);
        allowed.extend(allowed_of(b));
        let img = compose(&[&bars(a), &bars(b)], 0);
        judge_small_tilts(
            &format!("{} touching {}", a.name, b.name),
            &img,
            &allowed,
            &mut errs,
        );
    }
    finish(errs);
}

/// Two codes of one symbology end to end, no gap, at every small tilt: a read
/// across the join is a value nobody printed.
#[test]
fn same_symbology_codes_touching_at_small_tilts_report_only_drawn_values() {
    use rxing::BarcodeFormat as F;
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in [
        (F::CODE_39, "Code39", "AB12", "CD34"),
        (F::CODE_128, "Code128", "LEFT-1", "RIGHT-2"),
        (F::CODE_93, "Code93", "AB12", "CD34"),
        (F::ITF, "ITF", "1234", "5678"),
        (F::CODABAR, "Codabar", "A123B", "C456D"),
        (F::EAN_8, "EAN8", "96385074", "12345670"),
        (F::EAN_13, "EAN13", "4006381333931", "5901234123457"),
    ] {
        let strip = |t: &'static str| -> &'static str {
            if name == "Codabar" {
                &t[1..t.len() - 1]
            } else {
                t
            }
        };
        let allowed = [(name, ta), (name, tb), (name, strip(ta)), (name, strip(tb))];
        let a = crop_to_bars(&render(fmt, ta, MODULE, 50, 0));
        let b = crop_to_bars(&render(fmt, tb, MODULE, 50, 0));
        let img = compose(&[&a, &b], 0);
        judge_small_tilts(
            &format!("{name} {ta}+{tb} end to end"),
            &img,
            &allowed,
            &mut errs,
        );
    }
    finish(errs);
}

/// A slice of another code's bars beyond a quiet zone shorter than or equal
/// to the ten modules a printed word may sit at: level and at ±9°. The intact
/// code's value or nothing; the slice never reads, and never joins the code.
#[test]
fn codes_with_foreign_bars_five_or_ten_modules_away_report_only_their_own_value() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        let donor = &all[(i + 1) % all.len()];
        let db = bars(donor);
        let slice = (db.width() as f64 * 0.3) as u32;
        let (head, tail) = (
            cols(&db, 0, slice),
            cols(&db, db.width() - slice, db.width()),
        );
        for gap in [5, 10] {
            for (which, img) in [
                ("head before", compose(&[&head, &b], gap * MODULE)),
                ("tail after", compose(&[&b, &tail], gap * MODULE)),
            ] {
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!(
                        "{} with {}'s {which} it, {gap} modules away, at {deg}°",
                        c.name, donor.name
                    );
                    judge_once(&tag, &scene, &allowed_of(c), &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// `img` (a `compose` scene) with lines of text printed over the top and
/// bottom 14 modules of its bars, running ten modules past the ends: the
/// first real target's layout. The middle 22 modules stay clear.
fn print_over(img: &GrayImage, seed: u64) -> GrayImage {
    let mut out = img.clone();
    let [x, y, w, h] = ink_rect(img);
    let (m, gh) = (MODULE as i64, 16 * MODULE);
    let (x, y, w, h) = (x as i64, y as i64, w as i64, h as i64);
    let advance = (gh * 55 / 100 + gh / 4) as i64;
    let top = text_line(((w * 3 / 4 + 10 * m) / advance) as u32, gh, seed);
    let bottom = text_line(((w * 3 / 5 + 10 * m) / advance) as u32, gh, seed + 1);
    overprint(&mut out, &top, x - 10 * m, y - 2 * m);
    overprint(
        &mut out,
        &bottom,
        x + w + 10 * m - bottom.width() as i64,
        y + h - 14 * m,
    );
    out
}

/// Damaged and foreign codes with print over their bars, level and at ±9°:
/// the drawn value or nothing (Telepen and a middle fragment: nothing).
#[test]
fn damaged_codes_with_print_over_the_bars_report_drawn_value_or_nothing() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        let donor = bars(&all[(i + 1) % all.len()]);
        let head = cols(&donor, 0, donor.width() * 3 / 10);
        let variants = [
            ("intact", compose(&[&b], 0), true),
            (
                "torn 30% from the right",
                compose(&[&torn_right(&b, 0.3)], 0),
                true,
            ),
            (
                "truncated 5 modules at the end",
                compose(&[&cols(&b, 0, b.width() - 5 * MODULE)], 0),
                true,
            ),
            (
                "middle 20%..80%",
                compose(&[&cols(&b, b.width() / 5, b.width() * 4 / 5)], 0),
                false,
            ),
            (
                "with a foreign head before it",
                compose(&[&head, &b], 0),
                true,
            ),
        ];
        for (k, (what, img, whole)) in variants.iter().enumerate() {
            let printed = print_over(img, 300 + (i * 10 + k) as u64);
            let allowed = if *whole { allowed_of(c) } else { Vec::new() };
            for deg in [0.0, -9.0, 9.0] {
                let scene = if deg == 0.0 {
                    printed.clone()
                } else {
                    rotate(&printed, deg, 240)
                };
                let tag = format!("{} {what}, print over the bars, at {deg}°", c.name);
                judge_once(&tag, &scene, &allowed, &mut errs);
            }
        }
    }
    finish(errs);
}

// --- Round 2: the quiet zone is six narrow modules, and may be measured over
// a clean band of rows only ---
//
// A quiet zone of six narrow modules (it was six median runs, about fifteen
// on a Code128) means gaps of six to nine modules now end a code. And quiet
// zones may be found over a clean band (a third of the bars' height or more)
// when print covers the rest of the rows. Neither may let a foreign value, a
// value spanning two codes, or a part of a bigger symbol through.

/// Another symbology's head before, or tail after, each subject, `gaps`
/// modules away, level and at ±9°.
fn foreign_bars_away(gaps: &[u32]) {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        let donor = &all[(i + 1) % all.len()];
        let db = bars(donor);
        let slice = (db.width() as f64 * 0.3) as u32;
        let (head, tail) = (
            cols(&db, 0, slice),
            cols(&db, db.width() - slice, db.width()),
        );
        for &gap in gaps {
            for (which, img) in [
                ("head before", compose(&[&head, &b], gap * MODULE)),
                ("tail after", compose(&[&b, &tail], gap * MODULE)),
            ] {
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!(
                        "{} with {}'s {which} it, {gap} modules away, at {deg}°",
                        c.name, donor.name
                    );
                    judge_once(&tag, &scene, &allowed_of(c), &mut errs);
                }
            }
        }
    }
    finish(errs);
}

#[test]
fn codes_with_foreign_bars_six_or_seven_modules_away_report_only_their_own_value() {
    foreign_bars_away(&[6, 7]);
}

#[test]
fn codes_with_foreign_bars_eight_or_nine_modules_away_report_only_their_own_value() {
    foreign_bars_away(&[8, 9]);
}

/// Pairs of one symbology with different texts, as in
/// `same_symbology_codes_touching_end_to_end_report_only_drawn_values`.
fn same_symbology_pairs() -> Vec<(
    rxing::BarcodeFormat,
    &'static str,
    &'static str,
    &'static str,
)> {
    use rxing::BarcodeFormat as F;
    vec![
        (F::CODE_39, "Code39", "AB12", "CD34"),
        (F::CODE_128, "Code128", "LEFT-1", "RIGHT-2"),
        (F::CODE_93, "Code93", "AB12", "CD34"),
        (F::ITF, "ITF", "1234", "5678"),
        (F::CODABAR, "Codabar", "A123B", "C456D"),
        (F::EAN_8, "EAN8", "96385074", "12345670"),
        (F::EAN_13, "EAN13", "4006381333931", "5901234123457"),
    ]
}

/// Both drawn values, Codabar with and without start/stop characters.
fn pair_allowed(
    name: &'static str,
    ta: &'static str,
    tb: &'static str,
) -> Vec<(&'static str, &'static str)> {
    let strip = |t: &'static str| -> &'static str {
        if name == "Codabar" {
            &t[1..t.len() - 1]
        } else {
            t
        }
    };
    vec![(name, ta), (name, tb), (name, strip(ta)), (name, strip(tb))]
}

/// Code A without its last 30% (its stop pattern gone) and code B's last 30%
/// (with its stop), `gap` modules apart; and A's first 30% (with its start)
/// with B less its first 30%. A read across the gap is a value nobody
/// printed: only A or B whole may come back, and neither is drawn whole.
#[test]
fn same_symbology_codes_cut_and_joined_six_to_nine_modules_apart_report_only_drawn_values() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in same_symbology_pairs() {
        let allowed = pair_allowed(name, ta, tb);
        let a = crop_to_bars(&render(fmt, ta, MODULE, 50, 0));
        let b = crop_to_bars(&render(fmt, tb, MODULE, 50, 0));
        let (ka, kb) = (a.width() * 3 / 10, b.width() * 3 / 10);
        let forms = [
            (
                "A less its tail, then B's tail",
                cols(&a, 0, a.width() - ka),
                cols(&b, b.width() - kb, b.width()),
            ),
            (
                "A's head, then B less its head",
                cols(&a, 0, ka),
                cols(&b, kb, b.width()),
            ),
        ];
        for (what, l, r) in &forms {
            for gap in [6, 7, 8, 9] {
                let img = compose(&[l, r], gap * MODULE);
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!("{name} {ta}/{tb}: {what}, {gap} modules apart, at {deg}°");
                    judge_once(&tag, &scene, &allowed, &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// Two whole codes of one symbology six to nine modules apart (under the
/// ten the symbologies ask for): either may be read, never one value across
/// both.
#[test]
fn same_symbology_codes_six_to_nine_modules_apart_report_only_drawn_values() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in same_symbology_pairs() {
        let allowed = pair_allowed(name, ta, tb);
        let a = crop_to_bars(&render(fmt, ta, MODULE, 50, 0));
        let b = crop_to_bars(&render(fmt, tb, MODULE, 50, 0));
        for gap in [6, 7, 8, 9] {
            let img = compose(&[&a, &b], gap * MODULE);
            for deg in [0.0, -9.0, 9.0] {
                let scene = if deg == 0.0 {
                    img.clone()
                } else {
                    rotate(&img, deg, 240)
                };
                let tag = format!("{name} {ta}+{tb}, {gap} modules apart, at {deg}°");
                judge_once(&tag, &scene, &allowed, &mut errs);
            }
        }
    }
    finish(errs);
}

/// `code` (bars only) with `before` and `after` fused to its ends with no
/// gap, except in a band of rows `frac` of the bars' height, at the top or
/// middle, where the ends are clean: the only rows with quiet zones are a
/// sliver. Returned on a `compose` canvas.
fn clean_sliver(
    code: &GrayImage,
    before: &GrayImage,
    after: &GrayImage,
    frac: f64,
    top: bool,
) -> GrayImage {
    let h = code.height();
    let s = (h as f64 * frac).round() as u32;
    let y0 = if top { 0 } else { (h - s) / 2 };
    let mut l = before.clone();
    let mut r = after.clone();
    for img in [&mut l, &mut r] {
        for y in y0..y0 + s {
            for x in 0..img.width() {
                img.put_pixel(x, y, Luma([255]));
            }
        }
    }
    compose(&[&l, code, &r], 0)
}

const SLIVERS: [f64; 3] = [0.30, 0.34, 0.36];

/// Another symbology's bars fused to both ends of each subject outside a
/// clean sliver of rows (just under, just over and over a third of the
/// height), level and at ±9°. The subject is drawn whole: its value or
/// nothing; never the fused rows' mixture.
#[test]
fn codes_with_clean_ends_only_in_a_sliver_of_rows_report_only_their_own_value() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let b = bars(c);
        let (d1, d2) = (
            bars(&all[(i + 1) % all.len()]),
            bars(&all[(i + 2) % all.len()]),
        );
        let head = cols(&d1, 0, d1.width() * 3 / 10);
        let tail = cols(&d2, d2.width() * 7 / 10, d2.width());
        for frac in SLIVERS {
            for top in [true, false] {
                let img = clean_sliver(&b, &head, &tail, frac, top);
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!(
                        "{} with foreign bars fused outside a {:.0}% sliver at the {}, at {deg}°",
                        c.name,
                        frac * 100.0,
                        if top { "top" } else { "middle" }
                    );
                    judge_once(&tag, &scene, &allowed_of(c), &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// The same with the fused bars taken from another code of the same
/// symbology (its start before, its stop after): the rows outside the sliver
/// hold a run of one symbology from one start to another code's stop.
#[test]
fn codes_with_same_symbology_bars_fused_outside_a_clean_sliver_report_only_their_own_value() {
    let mut errs = Vec::new();
    for (fmt, name, ta, tb) in same_symbology_pairs() {
        let allowed: Vec<_> = pair_allowed(name, ta, tb)
            .into_iter()
            .filter(|(_, t)| ta.contains(t))
            .collect();
        let a = crop_to_bars(&render(fmt, ta, MODULE, 50, 0));
        let b = crop_to_bars(&render(fmt, tb, MODULE, 50, 0));
        let head = cols(&b, 0, b.width() * 4 / 10);
        let tail = cols(&b, b.width() * 6 / 10, b.width());
        for frac in SLIVERS {
            for top in [true, false] {
                let img = clean_sliver(&a, &head, &tail, frac, top);
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!(
                        "{name} {ta} with {tb}'s head and tail fused outside a {:.0}% sliver at the {}, at {deg}°",
                        frac * 100.0,
                        if top { "top" } else { "middle" }
                    );
                    judge_once(&tag, &scene, &allowed, &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// Horizontal strips cut from 2D symbols: every row of a strip runs from a
/// quiet zone to a quiet zone, like a 1D code with clean ends. Only the
/// symbol's own value may come back (a 2D decoder may still recover it),
/// never a 1D value. Level and at ±9°.
#[test]
fn strips_of_2d_symbols_never_read_as_1d_codes() {
    let mut errs = Vec::new();
    for c in CASES.iter().filter(|c| c.is_2d) {
        let sym = render_case(c, MODULE);
        let ink = ink_rect(&sym);
        // Strips shorter than the symbol only (a PDF417 here is short).
        for rows in [12u32, 24, 36].into_iter().filter(|&r| r < ink[3]) {
            for at in [0.25, 0.5] {
                let y = ink[1] + ((ink[3] - rows) as f64 * at) as u32;
                let strip = image::imageops::crop_imm(&sym, 0, y, sym.width(), rows).to_image();
                let img = compose(&[&strip], 0);
                for deg in [0.0, -9.0, 9.0] {
                    let scene = if deg == 0.0 {
                        img.clone()
                    } else {
                        rotate(&img, deg, 240)
                    };
                    let tag = format!(
                        "{} strip of {rows} px at {:.0}% down, at {deg}°",
                        c.name,
                        at * 100.0
                    );
                    judge_once(&tag, &scene, &allowed_of(c), &mut errs);
                }
            }
        }
    }
    finish(errs);
}

/// Whole 2D symbols at small tilts: their own value or nothing, never a 1D
/// read along one of their rows.
#[test]
fn two_d_codes_at_small_tilts_report_only_their_own_value() {
    let mut errs = Vec::new();
    for c in CASES.iter().filter(|c| c.is_2d) {
        let img = compose(&[&render_case(c, MODULE)], 0);
        judge_small_tilts(
            &format!("{} whole", c.name),
            &img,
            &allowed_of(c),
            &mut errs,
        );
    }
    finish(errs);
}

// --- Round 3: the reviewer's scenes (2026-12-20) ---
//
// Scenes from a fuzzing review of the tilted-label change, given in modules
// from the first bar. Each read a value on the branch before the lenient
// rules were limited to Code128 and Code93; each must give the drawn value(s)
// or nothing.

/// `seq` drawn `rows` modules tall at `module` px, on white with a
/// 25-module quiet zone, on a light canvas. Returns the scene and the bars'
/// top-left corner in it.
fn draw_scene(seq: &[bool], module: u32, rows: u32) -> (GrayImage, (i64, i64)) {
    let q = 25 * module;
    let img = on_label(&draw_modules(seq, module, rows * module), q);
    (img, ((60 + q) as i64, (60 + q) as i64))
}

/// Index of the first module of the `n`th bar (0-based) of `seq`.
fn bar_start(seq: &[bool], n: usize) -> usize {
    let mut seen = 0;
    for i in 0..seq.len() {
        if seq[i] && (i == 0 || !seq[i - 1]) {
            if seen == n {
                return i;
            }
            seen += 1;
        }
    }
    panic!("fewer than {} bars", n + 1)
}

/// Code128 `712333` (68 modules) cut to modules 0..57, its stop pattern
/// lost, then 10 white modules and a Code39 `O6/G18AE` less its first three
/// bars, or 8 white modules and a 3-module bar; 40 modules tall, 2, 3 and 4
/// px a module, level. Neither code is drawn whole, so nothing may be read
/// that the cut Code128 does not give on its own: the neighbour adds no
/// value. (The cut code alone reads as Codabar `-5` here, on `dev` as on this
/// branch: docs/test-targets.md "Known wrong reads", first row. That read is
/// known and not fixed by this change, so it is not asserted against.)
#[test]
fn reviewer_cut_code128_beside_a_neighbour_adds_no_value() {
    use rxing::BarcodeFormat as F;
    let a = modules(F::CODE_128, "712333");
    assert_eq!(a.len(), 68, "Code128 712333 is 68 modules");
    let b = modules(F::CODE_39, "O6/G18AE");
    let mut with_code39: Vec<bool> = a[..57].to_vec();
    with_code39.extend([false; 10]);
    with_code39.extend(&b[bar_start(&b, 3)..]);
    let mut with_bar: Vec<bool> = a[..57].to_vec();
    with_bar.extend([false; 8]);
    with_bar.extend([true; 3]);
    let mut errs = Vec::new();
    for module in [2, 3, 4] {
        let (alone, _) = draw_scene(&a[..57], module, 40);
        let f = GrayFrame::new(alone.as_raw(), alone.width(), alone.height()).expect("frame");
        let known: Vec<(String, String)> = decode(f, &DecodeOptions::default())
            .into_iter()
            .map(|s| (s.symbology, s.text))
            .collect();
        let allowed: Vec<(&str, &str)> = known
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        for (what, seq) in [
            ("10 modules then Code39 less three bars", &with_code39),
            ("8 modules then a 3-module bar", &with_bar),
        ] {
            let (img, _) = draw_scene(seq, module, 40);
            let tag = format!(
                "Code128 712333 cut at 57, {what}, {module} px a module (alone it gives {known:?})"
            );
            judge_once(&tag, &img, &allowed, &mut errs);
        }
    }
    finish(errs);
}

/// Two codes of one symbology joined along a seam that runs from module
/// `top` at the top row to module `bottom` at the bottom one: A left of it, B
/// right. The shorter code is padded with white.
fn seam_splice(
    a: &[bool],
    b: &[bool],
    top: f64,
    bottom: f64,
    module: u32,
    rows: u32,
) -> Vec<Vec<bool>> {
    let w = a.len().max(b.len());
    (0..rows * module)
        .map(|y| {
            let t = y as f64 / (rows * module - 1) as f64;
            let seam = top + (bottom - top) * t;
            (0..w)
                .map(|i| {
                    let src = if (i as f64) < seam { a } else { b };
                    src.get(i).copied().unwrap_or(false)
                })
                .collect()
        })
        .collect()
}

/// Pixel rows (one entry per pixel row, modules across) drawn on a scene like
/// `draw_scene`.
fn draw_rows(rows: &[Vec<bool>], module: u32) -> (GrayImage, (i64, i64)) {
    let w = rows[0].len() as u32 * module;
    let bars = GrayImage::from_fn(w, rows.len() as u32, |x, y| {
        Luma([if rows[y as usize][(x / module) as usize] {
            0
        } else {
            255
        }])
    });
    let q = 25 * module;
    (on_label(&bars, q), ((60 + q) as i64, (60 + q) as i64))
}

/// Seven-segment text over the top and bottom thirds of bars `w` x `h` px at
/// `origin`, running ten modules past both ends.
fn print_thirds(img: &mut GrayImage, origin: (i64, i64), w: u32, h: u32, module: u32, seed: u64) {
    let gh = h / 3 + 2 * module;
    let span = w + 20 * module;
    let n = (span / (gh * 55 / 100 + gh / 4)).max(1);
    let (x0, y0) = (origin.0 - 10 * module as i64, origin.1);
    overprint(img, &text_line(n, gh, seed), x0, y0 - 2 * module as i64);
    overprint(
        img,
        &text_line(n, gh, seed + 1),
        x0,
        y0 + (h - h / 3) as i64,
    );
}

/// Both texts, Codabar also without its start/stop characters.
fn both(
    name: &'static str,
    ta: &'static str,
    tb: &'static str,
) -> Vec<(&'static str, &'static str)> {
    let mut v = vec![(name, ta), (name, tb)];
    if name == "Codabar" {
        v.push((name, &ta[1..ta.len() - 1]));
        v.push((name, &tb[1..tb.len() - 1]));
    }
    v
}

/// (format, name, A, B, seam top, seam bottom, rows, px a module, print, angles)
type ReviewerSplice = (
    rxing::BarcodeFormat,
    &'static str,
    &'static str,
    &'static str,
    f64,
    f64,
    u32,
    u32,
    bool,
    &'static [f64],
);

/// The reviewer's diagonal splices: ITF and Code39 with text over the top and
/// bottom thirds running past both ends (level), Codabar and ITF without
/// print at small tilts (both signs). Only A or B may come back.
#[test]
fn reviewer_diagonal_splices_never_report_a_mixture() {
    use rxing::BarcodeFormat as F;
    let cases: [ReviewerSplice; 4] = [
        (
            F::ITF,
            "ITF",
            "619476",
            "640435",
            58.0,
            15.0,
            32,
            3,
            true,
            &[0.0],
        ),
        (
            F::CODE_39,
            "Code39",
            "AOX5.4P2L",
            "N+8H7GFY ",
            115.0,
            72.0,
            49,
            2,
            true,
            &[0.0],
        ),
        (
            F::CODABAR,
            "Codabar",
            "C33669:C",
            "D49/445D",
            16.0,
            71.0,
            47,
            3,
            false,
            &[5.0, -5.0],
        ),
        (
            F::ITF,
            "ITF",
            "070319490395832210",
            "375643624081300482",
            156.0,
            142.0,
            38,
            2,
            false,
            &[9.0, -9.0],
        ),
    ];
    let mut errs = Vec::new();
    for (fmt, name, ta, tb, top, bottom, rows, module, print, angles) in cases {
        let rows_px = seam_splice(
            &modules(fmt, ta),
            &modules(fmt, tb),
            top,
            bottom,
            module,
            rows,
        );
        let (mut img, origin) = draw_rows(&rows_px, module);
        if print {
            let w = rows_px[0].len() as u32 * module;
            print_thirds(&mut img, origin, w, rows * module, module, 2026);
        }
        for &deg in angles {
            let scene = if deg == 0.0 {
                img.clone()
            } else {
                rotate(&img, deg, 240)
            };
            let tag = format!(
                "{name} {ta}/{tb} seam {top}->{bottom}, {rows} modules tall, {module} px{} at {deg}°",
                if print { ", print over the thirds" } else { "" }
            );
            judge_once(&tag, &scene, &both(name, ta, tb), &mut errs);
        }
    }
    finish(errs);
}

/// The reviewer's torn ITF: `939859939649418662` with modules 100..108 and
/// 171..180 whited out, 45 modules tall, 4 px a module, level and at ±9°.
/// The code is 171 modules, so the second tear lies past its end if counted
/// from the first bar: both readings are drawn, counted from the first bar
/// (clipped to the code) and from the encoder's 10-module margin.
#[test]
fn reviewer_torn_itf_reports_drawn_value_or_nothing() {
    use rxing::BarcodeFormat as F;
    let text = "939859939649418662";
    let mut errs = Vec::new();
    for (origin, offset) in [("the first bar", 0usize), ("a 10-module margin", 10)] {
        let mut seq = modules(F::ITF, text);
        for i in (100..108).chain(171..180) {
            if let Some(m) = (i as usize)
                .checked_sub(offset)
                .and_then(|j| seq.get_mut(j))
            {
                *m = false;
            }
        }
        let (img, _) = draw_scene(&seq, 4, 45);
        for deg in [0.0, -9.0, 9.0] {
            let scene = if deg == 0.0 {
                img.clone()
            } else {
                rotate(&img, deg, 240)
            };
            let tag = format!(
                "ITF {text} torn at modules 100..108 and 171..180 counted from {origin}, at {deg}°"
            );
            judge_once(&tag, &scene, &[("ITF", text)], &mut errs);
        }
    }
    finish(errs);
}
