//! Damaged 1D codes with random payloads, random cut points and random
//! neighbours: the families of `foreign.rs` and `negatives.rs`, drawn at
//! random so a rule tuned to fixed payloads cannot pass by luck.
//!
//! What is asserted follows README "How decoding works" step 4: Code128 and
//! Code93 carry strong checksums, so any Code128 or Code93 value reported
//! must be a value drawn in the scene. For the weakly checked symbologies
//! (Code39, ITF, Codabar, EAN/UPC) "exact or absent" is an aim with known
//! exceptions (docs/test-targets.md "Known wrong reads"): their wrong values
//! are counted and printed (`--nocapture`), not asserted, so the trend can be
//! followed from run to run.
//!
//! Every scene comes from a fixed seed: the same scenes on every run.

mod common;

use common::*;
use image::GrayImage;
use rxing::BarcodeFormat as F;
use squint_core::{decode, decode_variant, DecodeOptions, GrayFrame, Mode, Symbol, Variant};

/// One rendered code: what was encoded and the texts an exact read may give.
#[derive(Clone)]
struct Code {
    name: &'static str,
    accept: Vec<String>,
    seq: Vec<bool>,
}

const C39: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

fn pick(rng: &mut Rng, set: &[u8], n: u32) -> String {
    (0..n)
        .map(|_| set[rng.range(0, set.len() as u32) as usize] as char)
        .collect()
}

fn digits(rng: &mut Rng, n: u32) -> String {
    pick(rng, b"0123456789", n)
}

/// A random payload of `name`'s symbology, `len` characters where the
/// symbology lets it vary (`None`: random length).
fn code(rng: &mut Rng, name: &str, len: Option<u32>) -> Code {
    let (format, name, text, accept): (F, &'static str, String, Vec<String>) = match name {
        "Code128" => {
            let set: Vec<u8> = (33u8..=126).collect();
            let n = len.unwrap_or_else(|| rng.range(3, 13));
            let t = pick(rng, &set, n);
            (F::CODE_128, "Code128", t.clone(), vec![t])
        }
        "Code93" => {
            let n = len.unwrap_or_else(|| rng.range(3, 11));
            let t = pick(rng, C39, n);
            (F::CODE_93, "Code93", t.clone(), vec![t])
        }
        "Code39" => {
            let n = len.unwrap_or_else(|| rng.range(3, 11));
            let t = pick(rng, C39, n);
            (F::CODE_39, "Code39", t.clone(), vec![t])
        }
        "ITF" => {
            let n = len.unwrap_or_else(|| rng.range(2, 8));
            let t = digits(rng, 2 * n);
            (F::ITF, "ITF", t.clone(), vec![t])
        }
        "Codabar" => {
            let n = len.unwrap_or_else(|| rng.range(2, 11));
            let body = pick(rng, b"0123456789-$:/.+", n);
            let ends = b"ABCD";
            let (s, e) = (
                ends[rng.range(0, 4) as usize] as char,
                ends[rng.range(0, 4) as usize] as char,
            );
            let t = format!("{s}{body}{e}");
            (F::CODABAR, "Codabar", t.clone(), vec![t, body])
        }
        "EAN13" => {
            let d = digits(rng, 12);
            let t = format!("{d}{}", gs1_check(&d));
            (F::EAN_13, "EAN13", t.clone(), vec![t])
        }
        "EAN8" => {
            let d = digits(rng, 7);
            let t = format!("{d}{}", gs1_check(&d));
            (F::EAN_8, "EAN8", t.clone(), vec![t])
        }
        "UPCA" => {
            let d = digits(rng, 11);
            let t = format!("{d}{}", gs1_check(&d));
            (F::UPC_A, "UPCA", t.clone(), vec![t])
        }
        other => panic!("no generator for {other}"),
    };
    let seq = modules(format, &text);
    Code { name, accept, seq }
}

const NAMES: [&str; 8] = [
    "Code128", "Code93", "Code39", "ITF", "Codabar", "EAN13", "EAN8", "UPCA",
];
const STRONG: [&str; 2] = ["Code128", "Code93"];

/// Results of one family: asserted failures and counted weak wrong values.
#[derive(Default)]
struct Tally {
    scenes: usize,
    strong_wrong: Vec<String>,
    weak_wrong: Vec<String>,
}

impl Tally {
    /// Decodes `img`; any value outside `drawn` is a strong failure if it is
    /// Code128/Code93, a counted weak wrong value otherwise.
    fn judge(&mut self, tag: &str, img: &GrayImage, drawn: &[&Code]) {
        self.scenes += 1;
        let f = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("frame");
        for s in decode(f, &DecodeOptions::default()) {
            let ok = drawn
                .iter()
                .any(|c| c.name == s.symbology && c.accept.contains(&s.text));
            if ok {
                continue;
            }
            let line = format!(
                "{tag}: WRONG VALUE {} {:?} by {}",
                s.symbology, s.text, s.variant
            );
            if STRONG.contains(&s.symbology.as_str()) {
                self.strong_wrong.push(line);
            } else {
                self.weak_wrong.push(line);
            }
        }
    }

    fn finish(self, family: &str) {
        eprintln!(
            "{family}: {} weak-symbology wrong value(s) in {} scenes",
            self.weak_wrong.len(),
            self.scenes
        );
        for w in &self.weak_wrong {
            eprintln!("  {w}");
        }
        assert!(
            self.strong_wrong.is_empty(),
            "{family}: {} Code128/Code93 wrong value(s):\n{}",
            self.strong_wrong.len(),
            self.strong_wrong.join("\n")
        );
    }
}

fn tilt(rng: &mut Rng, angles: &[f64]) -> f64 {
    angles[rng.range(0, angles.len() as u32) as usize]
}

fn turned(img: GrayImage, deg: f64) -> GrayImage {
    if deg == 0.0 {
        img
    } else {
        rotate(&img, deg, 240)
    }
}

/// A truncated subject (its first or last part cut off at a random module)
/// with a neighbour 6 to 12 modules away: a whole code, a slice of one, a
/// bar of 1 to 4 modules, or printed text. Level or at ±5/±9°.
fn truncated_with_neighbour(seed0: u64, n: u64) {
    let mut t = Tally::default();
    for seed in seed0..seed0 + n {
        let mut rng = Rng::new(seed);
        let pick_name = NAMES[rng.range(0, 8) as usize];
        let subject = code(&mut rng, pick_name, None);
        let len = subject.seq.len() as u32;
        let k = rng.range(len * 3 / 10, len * 9 / 10) as usize;
        let keep_head = rng.range(0, 2) == 0;
        let cut: Vec<bool> = if keep_head {
            subject.seq[..k].to_vec()
        } else {
            subject.seq[k..].to_vec()
        };
        let module = rng.range(2, 4);
        let rows = rng.range(30, 51);
        let h = rows * module;
        let pick_name = NAMES[rng.range(0, 8) as usize];
        let other = code(&mut rng, pick_name, None);
        let kind = rng.range(0, 4);
        let (neighbour, what): (GrayImage, String) = match kind {
            0 => (
                draw_modules(&other.seq, module, h),
                format!("whole {}", other.name),
            ),
            1 => {
                let l = other.seq.len();
                let a = rng.range(0, (l / 2) as u32) as usize;
                let b = (a + l * 3 / 10).min(l);
                (
                    draw_modules(&other.seq[a..b], module, h),
                    format!("{} slice {a}..{b}", other.name),
                )
            }
            2 => {
                let w = rng.range(1, 5) as usize;
                (
                    draw_modules(&vec![true; w], module, h),
                    format!("{w}-module bar"),
                )
            }
            _ => (
                text_line(rng.range(2, 6), rng.range(8, 15) * module, seed),
                "text".to_string(),
            ),
        };
        let cut_img = draw_modules(&cut, module, h);
        let gap = rng.range(6, 13) * module;
        let before = rng.range(0, 2) == 0;
        let w = cut_img.width() + gap + neighbour.width();
        let mut row = GrayImage::from_pixel(w, h, image::Luma([255]));
        let ny = ((h as i64) - neighbour.height() as i64) / 2;
        if before {
            overprint(&mut row, &neighbour, 0, ny);
            paste(&mut row, &cut_img, neighbour.width() + gap, 0);
        } else {
            paste(&mut row, &cut_img, 0, 0);
            overprint(&mut row, &neighbour, (cut_img.width() + gap) as i64, ny);
        }
        let deg = tilt(&mut rng, &[0.0, 0.0, 5.0, -5.0, 9.0, -9.0]);
        let img = turned(on_label(&row, 20 * module), deg);
        let mut drawn = vec![&subject];
        if kind == 0 {
            drawn.push(&other);
        }
        let tag = format!(
            "seed {seed}: {} {:?} keeping {} {k} of {len} modules, {what} {} modules {} it, {module} px, {rows} tall, {deg}°",
            subject.name,
            subject.accept[0],
            if keep_head { "the first" } else { "all after" },
            gap / module,
            if before { "before" } else { "after" }
        );
        t.judge(&tag, &img, &drawn);
    }
    t.finish(&format!(
        "truncated with a neighbour, seeds {seed0}..{}",
        seed0 + n
    ));
}

#[test]
fn random_truncated_codes_with_a_neighbour_a() {
    truncated_with_neighbour(10_000, 100);
}

#[test]
fn random_truncated_codes_with_a_neighbour_b() {
    truncated_with_neighbour(10_100, 100);
}

#[test]
fn random_truncated_codes_with_a_neighbour_c() {
    truncated_with_neighbour(10_200, 100);
}

/// Two codes of one symbology with payloads of one length, joined along a
/// seam from a random module at the top to another at the bottom; half with
/// text over the top and bottom thirds running ten modules past both ends.
/// Level or at ±5/±9°.
fn diagonal_splices(seed0: u64, n: u64) {
    let mut t = Tally::default();
    for seed in seed0..seed0 + n {
        let mut rng = Rng::new(seed);
        let name =
            ["Code128", "Code93", "Code39", "ITF", "Codabar", "EAN13"][rng.range(0, 6) as usize];
        let len = rng.range(3, 10);
        let a = code(&mut rng, name, Some(len));
        let b = code(&mut rng, name, Some(len));
        let w = a.seq.len().max(b.seq.len());
        let module = rng.range(2, 4);
        let rows = rng.range(30, 51);
        let h = rows * module;
        let (s0, s1) = (rng.range(0, w as u32) as f64, rng.range(0, w as u32) as f64);
        let bars = GrayImage::from_fn(w as u32 * module, h, |x, y| {
            let seam = s0 + (s1 - s0) * y as f64 / (h - 1) as f64;
            let i = (x / module) as usize;
            let src = if (i as f64) < seam { &a.seq } else { &b.seq };
            image::Luma([if src.get(i).copied().unwrap_or(false) {
                0
            } else {
                255
            }])
        });
        let q = 25 * module;
        let mut img = on_label(&bars, q);
        let print = rng.range(0, 2) == 0;
        if print {
            let origin = ((60 + q) as i64, (60 + q) as i64);
            let gh = h / 3 + 2 * module;
            let span = bars.width() + 20 * module;
            let count = (span / (gh * 55 / 100 + gh / 4)).max(1);
            let x0 = origin.0 - 10 * module as i64;
            overprint(
                &mut img,
                &text_line(count, gh, seed * 3),
                x0,
                origin.1 - 2 * module as i64,
            );
            overprint(
                &mut img,
                &text_line(count, gh, seed * 3 + 1),
                x0,
                origin.1 + (h - h / 3) as i64,
            );
        }
        let deg = tilt(&mut rng, &[0.0, 0.0, 5.0, -5.0, 9.0, -9.0]);
        let img = turned(img, deg);
        let tag = format!(
            "seed {seed}: {name} {:?}/{:?} seam {s0}->{s1}, {module} px, {rows} tall{}, {deg}°",
            a.accept[0],
            b.accept[0],
            if print { ", print over the thirds" } else { "" }
        );
        t.judge(&tag, &img, &[&a, &b]);
    }
    t.finish(&format!("diagonal splices, seeds {seed0}..{}", seed0 + n));
}

#[test]
fn random_diagonal_splices_a() {
    diagonal_splices(20_000, 100);
}

#[test]
fn random_diagonal_splices_b() {
    diagonal_splices(20_100, 100);
}

#[test]
fn random_diagonal_splices_c() {
    diagonal_splices(20_200, 100);
}

/// A code with one or two random runs of 3 to 12 modules whited out, at a
/// random small tilt (or level).
fn torn_at_small_tilts(seed0: u64, n: u64) {
    let mut t = Tally::default();
    let mut angles = SMALL_TILTS.to_vec();
    angles.push(0.0);
    for seed in seed0..seed0 + n {
        let mut rng = Rng::new(seed);
        let pick_name = NAMES[rng.range(0, 8) as usize];
        let c = code(&mut rng, pick_name, None);
        let mut seq = c.seq.clone();
        let len = seq.len() as u32;
        let mut tears = Vec::new();
        for _ in 0..rng.range(1, 3) {
            let w = rng.range(3, 13);
            let a = rng.range(0, len.saturating_sub(w).max(1));
            for i in a..(a + w).min(len) {
                seq[i as usize] = false;
            }
            tears.push((a, a + w));
        }
        let module = rng.range(2, 5);
        let rows = rng.range(30, 51);
        let deg = tilt(&mut rng, &angles);
        let img = turned(
            on_label(&draw_modules(&seq, module, rows * module), 20 * module),
            deg,
        );
        let tag = format!(
            "seed {seed}: {} {:?} torn at modules {tears:?} of {len}, {module} px, {rows} tall, {deg}°",
            c.name, c.accept[0]
        );
        t.judge(&tag, &img, &[&c]);
    }
    t.finish(&format!(
        "torn at small tilts, seeds {seed0}..{}",
        seed0 + n
    ));
}

#[test]
fn random_torn_codes_at_small_tilts_a() {
    torn_at_small_tilts(30_000, 100);
}

#[test]
fn random_torn_codes_at_small_tilts_b() {
    torn_at_small_tilts(30_100, 100);
}

#[test]
fn random_torn_codes_at_small_tilts_c() {
    torn_at_small_tilts(30_200, 100);
}

fn sorted(mut v: Vec<Symbol>) -> Vec<Symbol> {
    v.sort_by(|a, b| (&a.symbology, &a.text, a.bbox).cmp(&(&b.symbology, &b.text, b.bbox)));
    v
}

/// Whole codes with random payloads, alone, at a random small tilt. Whenever
/// the cheap passes (`Variant::PRIMARY`) return nothing but dispute-only
/// detections, fallback mode has found nothing and must run the rest: its
/// result is then exhaustive mode's, symbol for symbol (`Mode::Fallback`;
/// a dispute-only read is not a hit). Prints how many scenes met that
/// condition.
fn fallback_matches_exhaustive(seed0: u64, n: u64) {
    let fallback = DecodeOptions {
        mode: Mode::Fallback,
        ..DecodeOptions::default()
    };
    let mut errs = Vec::new();
    let mut checked = 0;
    for seed in seed0..seed0 + n {
        let mut rng = Rng::new(seed);
        let pick_name = NAMES[rng.range(0, 8) as usize];
        let c = code(&mut rng, pick_name, None);
        let module = rng.range(2, 5);
        let rows = rng.range(30, 51);
        let deg = tilt(&mut rng, &SMALL_TILTS);
        let img = turned(
            on_label(&draw_modules(&c.seq, module, rows * module), 20 * module),
            deg,
        );
        let f = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("frame");
        let primary_found_nothing = Variant::PRIMARY.iter().all(|&v| {
            decode_variant(f, v, &DecodeOptions::default())
                .iter()
                .all(|d| d.disputes_only)
        });
        if !primary_found_nothing {
            continue;
        }
        checked += 1;
        let all = sorted(decode(f, &DecodeOptions::default()));
        let live = sorted(decode(f, &fallback));
        if live != all {
            errs.push(format!(
                "seed {seed}: {} {:?}, {module} px, {rows} tall, {deg}°: exhaustive {all:?}, fallback {live:?}",
                c.name, c.accept[0]
            ));
        }
    }
    eprintln!(
        "fallback vs exhaustive, seeds {seed0}..{}: {checked} scenes where the cheap passes found nothing",
        seed0 + n
    );
    assert!(
        errs.is_empty(),
        "{} scene(s):\n{}",
        errs.len(),
        errs.join("\n")
    );
}

#[test]
fn random_tilted_codes_fallback_reads_what_exhaustive_reads_a() {
    fallback_matches_exhaustive(50_000, 100);
}

#[test]
fn random_tilted_codes_fallback_reads_what_exhaustive_reads_b() {
    fallback_matches_exhaustive(50_100, 100);
}

#[test]
fn random_tilted_codes_fallback_reads_what_exhaustive_reads_c() {
    fallback_matches_exhaustive(50_200, 100);
}
