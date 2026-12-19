//! A damaged or foreign barcode never comes back as a different value.
//!
//! Round 1 found a torn Telepen reported as UPCE "11177470". Here every
//! renderable 1D symbology (Telepen included, as a foreign code that must
//! read as nothing) is torn, truncated at either end, cut down to a middle
//! fragment, or given a slice of another code's bars, at 0, 45 and 90
//! degrees. The result is the drawn value or nothing; a panic is a failure.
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
/// before or after the code, touching it or two modules away. Only the
/// intact code's own value may come back.
#[test]
fn codes_with_foreign_bars_attached_report_only_their_own_value() {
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
                for gap in [0, 2 * MODULE] {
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
    }
    finish(errs);
}

/// Two codes' halves joined: the left half of one, the right half of
/// another. Neither is drawn whole.
#[test]
fn half_and_half_chimeras_decode_to_nothing() {
    let mut errs = Vec::new();
    let all = subjects();
    for (i, c) in all.iter().enumerate() {
        let donor = &all[(i + 1) % all.len()];
        let (a, b) = (bars(c), bars(donor));
        let left = cols(&a, 0, a.width() / 2);
        let right = cols(&b, b.width() / 2, b.width());
        let tag = format!("left half of {} + right half of {}", c.name, donor.name);
        judge(&tag, &compose(&[&left, &right], 0), &[], c, &mut errs);
    }
    finish(errs);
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
