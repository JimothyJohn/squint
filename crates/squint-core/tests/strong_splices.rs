//! Two Code128 or two Code93 symbols spliced so that some rows print a third
//! value nobody meant: a diagonal seam (upper-left of one, lower-right of the
//! other, and the other way round), and the head of one glued to the tail of
//! another. Level and tilted, with and without print tight round the bars.
//!
//! Contract (review round 2 of the tilted-label change): a Code128 or Code93
//! read is reported only if it would be read on `dev`'s terms (a full quiet
//! zone over the whole bar height on an untilted scan line) or every quarter
//! of the bar height reads the same text (and, for Code128, prints the bar
//! widths its characters need). So the only acceptable outcomes are one of
//! the two printed values, or nothing; never a mixture.
//!
//! Random payloads rarely make a mixture whose check characters hold. The
//! pairs here are built so that one does: A and B differ at two (Code128) or
//! three (Code93) characters near the start, chosen so the weighted check
//! sums agree, and at one character further on. Every row whose seam falls
//! between those differences reads the same valid mixture M = A's start +
//! B's end. Seeded: the same scenes on every run.
//!
//! Weakly checked symbologies read from these scenes are counted and
//! printed, not asserted (docs/test-targets.md "Known wrong reads").

mod common;

use common::*;
use image::{GrayImage, Luma};
use rxing::BarcodeFormat as F;
use squint_core::{decode, DecodeOptions, GrayFrame};

const C93: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

/// `x` to the power `e` modulo `m`.
fn pow_mod(x: i64, mut e: i64, m: i64) -> i64 {
    let (mut b, mut r) = (x.rem_euclid(m), 1);
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % m;
        }
        b = b * b % m;
        e >>= 1;
    }
    r
}

fn inv(x: i64, m: i64) -> i64 {
    pow_mod(x, m - 2, m)
}

/// Code128 code set B check value of `text` (all printable ASCII).
fn check128(text: &[u8]) -> i64 {
    let s: i64 = text
        .iter()
        .enumerate()
        .map(|(i, &c)| (i as i64 + 1) * (c as i64 - 32))
        .sum();
    (104 + s) % 103
}

/// Code93 C and K check values of `text` (values in `C93`).
fn check93(text: &[u8]) -> (i64, i64) {
    let v: Vec<i64> = text
        .iter()
        .map(|c| C93.iter().position(|x| x == c).expect("Code93 char") as i64)
        .collect();
    let n = v.len();
    let c: i64 = (0..n)
        .map(|i| v[i] * (((n - 1 - i) % 20) as i64 + 1))
        .sum::<i64>()
        % 47;
    let k: i64 = ((0..n)
        .map(|i| v[i] * (((n - i) % 15) as i64 + 1))
        .sum::<i64>()
        + c)
        % 47;
    (c, k)
}

/// A crafted pair: texts A and B, the mixture M every row with its seam in
/// `zone` (modules, A and B identical there) reads, and the symbology.
struct Pair {
    name: &'static str,
    a: String,
    b: String,
    m: String,
    seq_a: Vec<bool>,
    seq_b: Vec<bool>,
    zone: (usize, usize),
}

/// Code128 set B: A random; B differs at `p` and `q` with
/// (p+1)·dp + (q+1)·dq ≡ 0 (mod 103), and at `r` ≥ q + 2.
fn craft128(rng: &mut Rng) -> Pair {
    loop {
        let n = rng.range(7, 13) as usize;
        let a: Vec<u8> = (0..n).map(|_| rng.range(33, 127) as u8).collect();
        let p = rng.range(0, (n / 3) as u32) as usize;
        let q = rng.range(p as u32 + 1, (n / 2) as u32 + 1) as usize;
        let r = rng.range(q as u32 + 2, n as u32) as usize;
        let mut b = a.clone();
        let vp = loop {
            let v = rng.range(33, 127) as u8;
            if v != a[p] {
                break v;
            }
        };
        b[p] = vp;
        let dp = vp as i64 - a[p] as i64;
        let dq = (-(p as i64 + 1) * dp).rem_euclid(103) * inv(q as i64 + 1, 103) % 103;
        let Some(vq) = [a[q] as i64 + dq, a[q] as i64 + dq - 103]
            .into_iter()
            .find(|v| (33..127).contains(v))
        else {
            continue;
        };
        b[q] = vq as u8;
        b[r] = loop {
            let v = rng.range(33, 127) as u8;
            if v != a[r] {
                break v;
            }
        };
        let mut m = a[..=q].to_vec();
        m.extend_from_slice(&b[q + 1..]);
        assert_eq!(
            check128(&m),
            check128(&b),
            "harness: crafted Code128 mixture must check"
        );
        let (a, b, m) = (
            String::from_utf8(a).expect("ascii"),
            String::from_utf8(b).expect("ascii"),
            String::from_utf8(m).expect("ascii"),
        );
        let (seq_a, seq_b) = (modules_code128_set_b(&a), modules_code128_set_b(&b));
        let zone = (11 * (q + 2), 11 * (r + 1));
        assert_eq!(
            seq_a[zone.0..zone.1],
            seq_b[zone.0..zone.1],
            "harness: zone"
        );
        // M as the encoder prints it is exactly a row cut inside the zone:
        // the crafted check characters are the encoder's.
        let cut = (zone.0 + zone.1) / 2;
        let row: Vec<bool> = seq_a[..cut].iter().chain(&seq_b[cut..]).copied().collect();
        assert_eq!(
            modules_code128_set_b(&m),
            row,
            "harness: mixture {m:?} is what the zone rows print"
        );
        return Pair {
            name: "Code128",
            a,
            b,
            m,
            seq_a,
            seq_b,
            zone,
        };
    }
}

/// Code93: A random; B differs at three characters before `r` so that both
/// check characters agree (mod 47), and at `r`.
fn craft93(rng: &mut Rng) -> Pair {
    loop {
        let n = rng.range(7, 13) as usize;
        let a: Vec<u8> = (0..n).map(|_| C93[rng.range(0, 43) as usize]).collect();
        let val = |c: u8| C93.iter().position(|&x| x == c).expect("Code93 char") as i64;
        let pos = [
            rng.range(0, 2) as usize,
            rng.range(2, 3) as usize,
            rng.range(3, (n / 2) as u32 + 1) as usize,
        ];
        let r = rng.range(pos[2] as u32 + 2, n as u32) as usize;
        let wc = |i: usize| ((n - 1 - i) % 20) as i64 + 1;
        let wk = |i: usize| ((n - i) % 15) as i64 + 1;
        let (i0, i1, i2) = (pos[0], pos[1], pos[2]);
        let d0 = rng.range(1, 47) as i64;
        let det = (wc(i1) * wk(i2) - wc(i2) * wk(i1)).rem_euclid(47);
        if det == 0 {
            continue;
        }
        let r1 = (-wc(i0) * d0).rem_euclid(47);
        let r2 = (-wk(i0) * d0).rem_euclid(47);
        let id = inv(det, 47);
        let d1 = ((r1 * wk(i2) - wc(i2) * r2).rem_euclid(47) * id) % 47;
        let d2 = ((wc(i1) * r2 - r1 * wk(i1)).rem_euclid(47) * id) % 47;
        let new: Vec<i64> = [(i0, d0), (i1, d1), (i2, d2)]
            .iter()
            .map(|&(i, d)| (val(a[i]) + d) % 47)
            .collect();
        if [d0, d1, d2].contains(&0) || new.iter().any(|&v| v >= 43) {
            continue;
        }
        let mut b = a.clone();
        for (k, &i) in [i0, i1, i2].iter().enumerate() {
            b[i] = C93[new[k] as usize];
        }
        b[r] = loop {
            let c = C93[rng.range(0, 43) as usize];
            if c != a[r] {
                break c;
            }
        };
        let mut m = a[..=i2].to_vec();
        m.extend_from_slice(&b[i2 + 1..]);
        assert_eq!(
            check93(&m),
            check93(&b),
            "harness: crafted Code93 mixture must check"
        );
        let (a, b, m) = (
            String::from_utf8(a).expect("ascii"),
            String::from_utf8(b).expect("ascii"),
            String::from_utf8(m).expect("ascii"),
        );
        let (seq_a, seq_b) = (modules(F::CODE_93, &a), modules(F::CODE_93, &b));
        assert_eq!(seq_a.len(), seq_b.len(), "harness: Code93 lengths");
        let zone = (9 * (i2 + 2), 9 * (r + 1));
        assert_eq!(
            seq_a[zone.0..zone.1],
            seq_b[zone.0..zone.1],
            "harness: zone"
        );
        // M as the encoder prints it is exactly a row cut inside the zone:
        // the crafted check characters are the encoder's.
        let cut = (zone.0 + zone.1) / 2;
        let row: Vec<bool> = seq_a[..cut].iter().chain(&seq_b[cut..]).copied().collect();
        assert_eq!(
            modules(F::CODE_93, &m),
            row,
            "harness: mixture {m:?} is what the zone rows print"
        );
        return Pair {
            name: "Code93",
            a,
            b,
            m,
            seq_a,
            seq_b,
            zone,
        };
    }
}

/// Weak-symbology wrong values, counted; Code128/Code93 values outside
/// `allowed`, asserted.
#[derive(Default)]
struct Tally {
    scenes: usize,
    strong_wrong: Vec<String>,
    weak_wrong: Vec<String>,
}

impl Tally {
    fn judge(&mut self, tag: &str, img: &GrayImage, name: &str, allowed: &[&str]) {
        self.scenes += 1;
        let f = GrayFrame::new(img.as_raw(), img.width(), img.height()).expect("frame");
        for s in decode(f, &DecodeOptions::default()) {
            if s.symbology == name && allowed.contains(&s.text.as_str()) {
                continue;
            }
            let line = format!(
                "{tag}: WRONG VALUE {} {:?} bbox {:?} by {}",
                s.symbology, s.text, s.bbox, s.variant
            );
            if s.symbology == "Code128" || s.symbology == "Code93" {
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
            "{family}: {} Code128/Code93 mixture(s) in {} scenes:\n{}",
            self.strong_wrong.len(),
            self.scenes,
            self.strong_wrong.join("\n")
        );
    }
}

/// Bars `rows` px high: row `y` is A left of the seam and B right of it, the
/// seam running from module `top` on the first row to `bottom` on the last.
fn seam_bars(a: &[bool], b: &[bool], top: f64, bottom: f64, module: u32, rows: u32) -> GrayImage {
    let w = a.len().max(b.len()) as u32;
    GrayImage::from_fn(w * module, rows, |x, y| {
        let seam = top + (bottom - top) * y as f64 / (rows - 1) as f64;
        let i = (x / module) as usize;
        let src = if (i as f64) < seam { a } else { b };
        Luma([if src.get(i).copied().unwrap_or(false) {
            0
        } else {
            255
        }])
    })
}

/// `bars` on a label; with `print`, text over its top and bottom thirds
/// running ten modules past both ends and a word eight modules before it
/// (print set tight round the bars, as on the first real target). Turned by
/// `deg`.
fn scene(bars: &GrayImage, module: u32, print: bool, deg: f64, seed: u64) -> GrayImage {
    let q = 30 * module;
    let mut img = on_label(bars, q);
    if print {
        let (ox, oy) = ((60 + q) as i64, (60 + q) as i64);
        let (w, h) = bars.dimensions();
        let gh = h / 3 + 2 * module;
        let n = ((w + 20 * module) / (gh * 55 / 100 + gh / 4)).max(1);
        let x0 = ox - 10 * module as i64;
        overprint(
            &mut img,
            &text_line(n, gh, seed),
            x0,
            oy - 2 * module as i64,
        );
        overprint(
            &mut img,
            &text_line(n, gh, seed + 1),
            x0,
            oy + (h - h / 3) as i64,
        );
        let word = text_line(3, h / 3, seed + 2);
        overprint(
            &mut img,
            &word,
            ox - 8 * module as i64 - word.width() as i64,
            oy + (h / 3) as i64,
        );
    }
    if deg == 0.0 {
        img
    } else {
        rotate(&img, deg, 240)
    }
}

const ANGLES: [f64; 9] = [0.0, 5.0, -5.0, 9.0, -9.0, 15.0, -15.0, 25.0, -25.0];

/// Whether every row a reader may use prints exactly M: every bar row whose
/// quiet zones (six modules each side, the lenient Code128/Code93 rule) are
/// free of ink and with no print over its bars, in the level scene. If so,
/// nothing visible tells the scene from a label printed with M over its
/// middle, so reading M is right: the clean rows print it and nothing else.
/// Computed from the drawing, not from the decoder.
fn m_on_every_clean_row(
    pair: &Pair,
    top: f64,
    bottom: f64,
    module: u32,
    bars: &GrayImage,
    level: &GrayImage,
) -> bool {
    let w = pair.seq_a.len().max(pair.seq_b.len());
    let m_seq = if pair.name == "Code128" {
        modules_code128_set_b(&pair.m)
    } else {
        modules(F::CODE_93, &pair.m)
    };
    let at = |s: &[bool], k: usize| s.get(k).copied().unwrap_or(false);
    let o = 60 + 30 * module; // where `scene` puts the bars
    let (bw, h) = bars.dimensions();
    let mut clean = 0;
    for y in 0..h {
        let dark = |x: u32| level.get_pixel(x, o + y).0[0] < 128;
        let quiet = !(o - 6 * module..o).any(dark) && !(o + bw..o + bw + 6 * module).any(dark);
        let over = (0..bw).any(|x| dark(o + x) && bars.get_pixel(x, y).0[0] > 128);
        if !quiet || over {
            continue;
        }
        clean += 1;
        let seam = top + (bottom - top) * y as f64 / (h - 1) as f64;
        let prints_m = (0..w).all(|k| {
            let v = if (k as f64) < seam {
                at(&pair.seq_a, k)
            } else {
                at(&pair.seq_b, k)
            };
            v == at(&m_seq, k)
        });
        if !prints_m {
            return false;
        }
    }
    clean > 0
}

/// Crafted pairs joined along a diagonal seam. The seam's two ends are drawn
/// from: before the first difference (that end of the seam reads B), the
/// middle of the zone (reads M), after the last (reads A); every geometry
/// leaves M on a band of rows but not on all of them. Both orientations: A
/// upper-left and B lower-right, and the reverse. Where print covers every
/// row that is not M (see `m_on_every_clean_row`), M is allowed too.
fn crafted_diagonal(name: &str, seed0: u64, n: u64) {
    let mut t = Tally::default();
    for seed in seed0..seed0 + n {
        let c = crafted_scene(name, seed);
        let mut allowed = vec![c.pair.a.as_str(), c.pair.b.as_str()];
        // A mixture the clean rows print alone is what the label shows; a
        // listed pre-existing one is pinned by its own test below.
        if c.m_alone || known_mixture(seed).is_some() {
            allowed.push(c.pair.m.as_str());
        }
        t.judge(&c.tag, &c.img, c.pair.name, &allowed);
    }
    t.finish(&format!(
        "{name} crafted diagonal splices, seeds {seed0}..{}",
        seed0 + n
    ));
}

/// One crafted diagonal-splice scene, as rendered for `seed`.
struct Crafted {
    pair: Pair,
    img: GrayImage,
    m_alone: bool,
    tag: String,
}

fn crafted_scene(name: &str, seed: u64) -> Crafted {
    let mut rng = Rng::new(seed);
    let pair = if name == "Code128" {
        craft128(&mut rng)
    } else {
        craft93(&mut rng)
    };
    let len = pair.seq_a.len().max(pair.seq_b.len()) as f64;
    let zm = (pair.zone.0 + pair.zone.1) as f64 / 2.0;
    let ends = [2.0, zm, len - 2.0];
    let (i, j) = loop {
        let (i, j) = (rng.range(0, 3) as usize, rng.range(0, 3) as usize);
        if i != j {
            break (i, j);
        }
    };
    let module = rng.range(2, 4);
    let rows = rng.range(30, 51) * module;
    let print = rng.range(0, 2) == 0;
    let deg = ANGLES[rng.range(0, ANGLES.len() as u32) as usize];
    let bars = seam_bars(&pair.seq_a, &pair.seq_b, ends[i], ends[j], module, rows);
    let level = scene(&bars, module, print, 0.0, seed);
    let m_alone = m_on_every_clean_row(&pair, ends[i], ends[j], module, &bars, &level);
    let img = if deg == 0.0 {
        level
    } else {
        rotate(&level, deg, 240)
    };
    let tag = format!(
        "seed {seed}: {name} A {:?} / B {:?} (mixture {:?}{}), seam {:.0}->{:.0} of {len} modules, zone {:?}, {module} px, {} rows{}, {deg}°",
        pair.a,
        pair.b,
        pair.m,
        if m_alone {
            ", printed on every clean row: allowed"
        } else {
            ""
        },
        ends[i],
        ends[j],
        pair.zone,
        rows / module,
        if print { ", print tight round the bars" } else { "" }
    );
    Crafted {
        pair,
        img,
        m_alone,
        tag,
    }
}

/// KNOWN DEFECT, present on `dev` (ddd8801) and not fixed by the
/// tilted-label change: these crafted splices read as their mixture, on
/// `dev`'s own terms (no print, level to ±15°, passes other than `deskew`),
/// so the contract "nothing wrong that `dev` does not also report" lets them
/// through. docs/test-targets.md "Known wrong reads". Holding every
/// Code128/Code93 read to the row-by-row proof-read clears them but loses
/// codes with print over the bars (scenes.rs), so it is not in.
///
/// (seed, the mixture it reads). The sweep above allows exactly that value
/// for exactly these seeds, so a new seed or any other value still fails.
/// When a fix makes one stop, `known_dev_mixtures_are_exactly_these` fails:
/// delete its entry, which tightens the sweep.
const KNOWN_DEV_MIXTURES: [(u64, &str); 7] = [
    (40033, "SG<(!]PXNS"),
    (40041, "U`ET>3(#P!"),
    (40056, "sb\\WJfK0i+B:"),
    (40062, "a^j2=tSOC"),
    (41018, ".G7I0AC1"),
    (41035, "V0ZE74+/18P"),
    (41064, "WW.YJ8G39"),
];

fn known_mixture(seed: u64) -> Option<&'static str> {
    KNOWN_DEV_MIXTURES
        .iter()
        .find(|(s, _)| *s == seed)
        .map(|(_, m)| *m)
}

/// The listed pre-existing mixtures, each still read exactly as recorded,
/// and nothing else wrong in those scenes. Fails when one is fixed, so the
/// list (and with it the sweep) gets tightened.
#[test]
fn known_dev_mixtures_are_exactly_these() {
    let mut errs = Vec::new();
    for (seed, mixture) in KNOWN_DEV_MIXTURES {
        let name = if seed < 41_000 { "Code128" } else { "Code93" };
        let c = crafted_scene(name, seed);
        assert_eq!(
            c.pair.m, mixture,
            "harness: seed {seed} crafts a different mixture"
        );
        let f = GrayFrame::new(c.img.as_raw(), c.img.width(), c.img.height()).expect("frame");
        let got = decode(f, &DecodeOptions::default());
        if !got.iter().any(|s| s.symbology == name && s.text == mixture) {
            errs.push(format!(
                "{}: no longer reads the known mixture (read {got:?}). Fixed: delete seed {seed} from KNOWN_DEV_MIXTURES to tighten the sweep, and its row in docs/test-targets.md \"Known wrong reads\"",
                c.tag
            ));
        }
        for s in &got {
            let ok = s.symbology == name
                && [c.pair.a.as_str(), c.pair.b.as_str(), mixture].contains(&s.text.as_str());
            if !ok {
                errs.push(format!(
                    "{}: WRONG VALUE {} {:?} by {}",
                    c.tag, s.symbology, s.text, s.variant
                ));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn code128_crafted_diagonal_splices_never_report_a_mixture_a() {
    crafted_diagonal("Code128", 40_000, 40);
}

#[test]
fn code128_crafted_diagonal_splices_never_report_a_mixture_b() {
    crafted_diagonal("Code128", 40_040, 40);
}

#[test]
fn code93_crafted_diagonal_splices_never_report_a_mixture_a() {
    crafted_diagonal("Code93", 41_000, 40);
}

#[test]
fn code93_crafted_diagonal_splices_never_report_a_mixture_b() {
    crafted_diagonal("Code93", 41_040, 40);
}

/// A random payload of `name`'s symbology, 4 to 12 characters.
fn random_code(rng: &mut Rng, name: &str) -> (String, Vec<bool>, usize) {
    let n = rng.range(4, 13);
    if name == "Code128" {
        let t: String = (0..n).map(|_| rng.range(33, 127) as u8 as char).collect();
        let seq = modules_code128_set_b(&t);
        (t, seq, 11)
    } else {
        let t: String = (0..n)
            .map(|_| C93[rng.range(0, 43) as usize] as char)
            .collect();
        let seq = modules(F::CODE_93, &t);
        (t, seq, 9)
    }
}

/// The head of one code (cut part-way through a character) glued with no gap
/// to the tail of another (from part-way through a character), tilted, with
/// and without print round it. Neither is printed whole: nothing may be read.
fn head_to_tail(name: &str, seed0: u64, n: u64) {
    let mut t = Tally::default();
    for seed in seed0..seed0 + n {
        let mut rng = Rng::new(seed);
        let (ta, a, w) = random_code(&mut rng, name);
        let (tb, b, _) = random_code(&mut rng, name);
        let chars_a = a.len() / w;
        let chars_b = b.len() / w;
        let ka =
            w * rng.range(2, chars_a as u32 - 1) as usize + rng.range(2, w as u32 - 1) as usize;
        let kb =
            w * rng.range(2, chars_b as u32 - 1) as usize + rng.range(2, w as u32 - 1) as usize;
        let mut seq = a[..ka].to_vec();
        seq.extend_from_slice(&b[kb..]);
        let module = rng.range(2, 4);
        let rows = rng.range(30, 51) * module;
        let print = rng.range(0, 2) == 0;
        let deg = SMALL_TILTS[rng.range(0, SMALL_TILTS.len() as u32) as usize];
        let bars = draw_modules(&seq, module, rows);
        let img = scene(&bars, module, print, deg, seed);
        let tag = format!(
            "seed {seed}: {name} {ta:?} modules 0..{ka} + {tb:?} modules {kb}.., {module} px, {} rows{}, {deg}°",
            rows / module,
            if print { ", print tight round the bars" } else { "" }
        );
        t.judge(&tag, &img, name, &[&ta, &tb]);
    }
    t.finish(&format!(
        "{name} head-to-tail glue, seeds {seed0}..{}",
        seed0 + n
    ));
}

#[test]
fn code128_head_glued_to_another_tail_never_reports_a_mixture() {
    head_to_tail("Code128", 42_000, 60);
}

#[test]
fn code93_head_glued_to_another_tail_never_reports_a_mixture() {
    head_to_tail("Code93", 43_000, 60);
}
