//! Test helpers: render barcodes with rxing's encoders, compose scenes, and a
//! seeded PRNG. Shared with `squint-cli`'s tests via `#[path]`.
//!
//! Everything here is deterministic: no wall clock, no OS randomness.

#![allow(dead_code)]

use image::{GrayImage, Luma};
use rxing::{BarcodeFormat, MultiFormatWriter, Writer};

/// One symbology the README names and rxing can encode, with a payload whose
/// decoded text is known in advance.
#[derive(Debug, Clone, Copy)]
pub struct Case {
    pub format: BarcodeFormat,
    /// The symbology name the README promises in records.
    pub name: &'static str,
    /// What is handed to the encoder.
    pub encode: &'static str,
    /// Texts an exact read may report. More than one only where the spec does
    /// not pin the form down (Codabar start/stop characters).
    pub accept: &'static [&'static str],
    pub is_2d: bool,
}

/// Every README symbology rxing 0.9.4 can render. Not renderable here:
/// DataBar, DataBarExpanded, MicroQR, rMQR, MaxiCode. Telepen is renderable
/// but no longer supported (README): see `TELEPEN`.
pub const CASES: &[Case] = &[
    Case {
        format: BarcodeFormat::CODE_128,
        name: "Code128",
        encode: "SQ-128/abc:42",
        accept: &["SQ-128/abc:42"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::CODE_39,
        name: "Code39",
        encode: "SQUINT-39",
        accept: &["SQUINT-39"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::CODE_93,
        name: "Code93",
        encode: "CODE93 TEST",
        accept: &["CODE93 TEST"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::EAN_13,
        name: "EAN13",
        encode: "4006381333931",
        accept: &["4006381333931"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::EAN_8,
        name: "EAN8",
        encode: "96385074",
        accept: &["96385074"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::UPC_A,
        name: "UPCA",
        encode: "036000291452",
        accept: &["036000291452"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::UPC_E,
        name: "UPCE",
        encode: "01234565",
        accept: &["01234565"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::ITF,
        name: "ITF",
        encode: "00123456789012",
        accept: &["00123456789012"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::CODABAR,
        name: "Codabar",
        encode: "A40156B",
        // The README does not say whether start/stop characters are part of
        // the text; either form is the exact payload.
        accept: &["A40156B", "40156"],
        is_2d: false,
    },
    Case {
        format: BarcodeFormat::DATA_MATRIX,
        name: "DataMatrix",
        encode: "DM-0042-XYZ",
        accept: &["DM-0042-XYZ"],
        is_2d: true,
    },
    Case {
        format: BarcodeFormat::QR_CODE,
        name: "QR",
        encode: "https://example.com/q?id=77",
        accept: &["https://example.com/q?id=77"],
        is_2d: true,
    },
    Case {
        format: BarcodeFormat::PDF_417,
        name: "PDF417",
        encode: "PDF417 payload 12345",
        accept: &["PDF417 payload 12345"],
        is_2d: true,
    },
    Case {
        format: BarcodeFormat::AZTEC,
        name: "Aztec",
        encode: "AZTEC-99",
        accept: &["AZTEC-99"],
        is_2d: true,
    },
];

/// Tilts between level and the 45° rotation pass, both ways: where a label
/// that is not quite square under the camera sits (the first real target was
/// at about -9°).
pub const SMALL_TILTS: [f64; 14] = [
    5.0, 9.0, 12.0, 15.0, 20.0, 25.0, 30.0, -5.0, -9.0, -12.0, -15.0, -20.0, -25.0, -30.0,
];

/// Telepen: rendered as a foreign code that must decode to nothing (README:
/// "Telepen is deliberately not decoded"). `accept` is empty.
pub const TELEPEN: Case = Case {
    format: BarcodeFormat::TELEPEN,
    name: "Telepen",
    encode: "Telepen1",
    accept: &[],
    is_2d: false,
};

/// The supported 1D cases.
pub fn linear_cases() -> Vec<Case> {
    CASES.iter().copied().filter(|c| !c.is_2d).collect()
}

pub fn case(name: &str) -> Case {
    *CASES
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no case named {name}"))
}

/// Renders `text` as `format`: `module` pixels per module, 1D bars
/// `bar_modules` modules tall, `quiet` modules of white around the symbol on
/// top of whatever margin the encoder adds.
pub fn render(
    format: BarcodeFormat,
    text: &str,
    module: u32,
    bar_modules: u32,
    quiet: u32,
) -> GrayImage {
    let m = MultiFormatWriter
        .encode(text, &format, 1, 1)
        .unwrap_or_else(|e| panic!("encode {format:?} {text:?}: {e:?}"));
    draw_matrix(&m, module, bar_modules, quiet)
}

/// A Code128 forced to code set B, one symbol per character, the way many
/// label printers encode it: `n` characters take `11 * (n + 3) + 2` modules.
pub fn render_code128_set_b(text: &str, module: u32, bar_modules: u32, quiet: u32) -> GrayImage {
    let hints = rxing::EncodeHints {
        ForceCodeSet: Some("B".to_string()),
        ..Default::default()
    };
    let m = MultiFormatWriter
        .encode_with_hints(text, &BarcodeFormat::CODE_128, 1, 1, &hints)
        .unwrap_or_else(|e| panic!("encode Code128 set B {text:?}: {e:?}"));
    draw_matrix(&m, module, bar_modules, quiet)
}

fn draw_matrix(
    m: &rxing::common::BitMatrix,
    module: u32,
    bar_modules: u32,
    quiet: u32,
) -> GrayImage {
    let (mw, mh) = (m.width(), m.height());
    let one_d = mh == 1;
    let rows = if one_d { bar_modules } else { mh };
    let w = (mw + 2 * quiet) * module;
    let h = (rows + 2 * quiet) * module;
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));
    for my in 0..rows {
        for mx in 0..mw {
            let dark = if one_d { m.get(mx, 0) } else { m.get(mx, my) };
            if !dark {
                continue;
            }
            for dy in 0..module {
                for dx in 0..module {
                    img.put_pixel(
                        (mx + quiet) * module + dx,
                        (my + quiet) * module + dy,
                        Luma([0]),
                    );
                }
            }
        }
    }
    img
}

pub fn render_case(c: &Case, module: u32) -> GrayImage {
    render(c.format, c.encode, module, 50, 6)
}

/// Bounding rectangle `[x, y, w, h]` of the dark pixels (< 128) of `img`.
pub fn ink_rect(img: &GrayImage) -> [u32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p.0[0] < 128 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    assert!(x0 != u32::MAX, "image has no ink");
    [x0, y0, x1 - x0 + 1, y1 - y0 + 1]
}

/// Copies `src` onto `dst` with its top-left corner at `(x, y)`.
pub fn paste(dst: &mut GrayImage, src: &GrayImage, x: u32, y: u32) {
    for (sx, sy, p) in src.enumerate_pixels() {
        let (dx, dy) = (x + sx, y + sy);
        assert!(dx < dst.width() && dy < dst.height(), "paste out of bounds");
        dst.put_pixel(dx, dy, *p);
    }
}

pub fn canvas(w: u32, h: u32, grey: u8) -> GrayImage {
    GrayImage::from_pixel(w, h, Luma([grey]))
}

/// Rotates `img` by `degrees` (counter-clockwise on screen) about its centre,
/// growing the canvas to fit; uncovered pixels are `fill`. Bilinear.
pub fn rotate(img: &GrayImage, degrees: f64, fill: u8) -> GrayImage {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let t = degrees.to_radians();
    let (s, c) = t.sin_cos();
    let nw = (w * c.abs() + h * s.abs()).ceil() as u32;
    let nh = (w * s.abs() + h * c.abs()).ceil() as u32;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (ncx, ncy) = (nw as f64 / 2.0, nh as f64 / 2.0);
    let mut out = GrayImage::from_pixel(nw, nh, Luma([fill]));
    for oy in 0..nh {
        for ox in 0..nw {
            let (dx, dy) = (ox as f64 + 0.5 - ncx, oy as f64 + 0.5 - ncy);
            // Inverse rotation; screen y points down, so CCW on screen is
            // the matrix [c, s; -s, c] applied to (dx, dy).
            let sx = c * dx - s * dy + cx - 0.5;
            let sy = s * dx + c * dy + cy - 0.5;
            if let Some(v) = bilinear(img, sx, sy) {
                out.put_pixel(ox, oy, Luma([v]));
            }
        }
    }
    out
}

fn bilinear(img: &GrayImage, x: f64, y: f64) -> Option<u8> {
    if x < -0.5 || y < -0.5 || x > img.width() as f64 - 0.5 || y > img.height() as f64 - 0.5 {
        return None;
    }
    let x = x.clamp(0.0, img.width() as f64 - 1.0);
    let y = y.clamp(0.0, img.height() as f64 - 1.0);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = (
        (x0 + 1).min(img.width() - 1),
        (y0 + 1).min(img.height() - 1),
    );
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let p = |x, y| img.get_pixel(x, y).0[0] as f64;
    let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
    let bot = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
    Some((top * (1.0 - fy) + bot * fy).round() as u8)
}

/// Maps 0..=255 onto `lo..=hi`.
pub fn squash(img: &GrayImage, lo: u8, hi: u8) -> GrayImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        let v = p.0[0] as u32;
        p.0[0] = (lo as u32 + v * (hi as u32 - lo as u32) / 255) as u8;
    }
    out
}

pub fn invert(img: &GrayImage) -> GrayImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        p.0[0] = 255 - p.0[0];
    }
    out
}

/// xorshift64*: fixed seeds give fixed scenes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `lo..hi`.
    pub fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next_u64() % (hi - lo) as u64) as u32
    }
}

/// The bars of `img` alone: its columns cropped to the ink, full height.
pub fn crop_to_bars(img: &GrayImage) -> GrayImage {
    let [x, y, w, h] = ink_rect(img);
    image::imageops::crop_imm(img, x, y, w, h).to_image()
}

/// Fills `[x, y, w, h]` with `grey`, clipped to the image.
pub fn fill(img: &mut GrayImage, r: [u32; 4], grey: u8) {
    let [x, y, w, h] = r;
    for yy in y..(y + h).min(img.height()) {
        for xx in x..(x + w).min(img.width()) {
            img.put_pixel(xx, yy, Luma([grey]));
        }
    }
}

/// Prints `src` onto `dst` with its top-left corner at `(x, y)`: each pixel
/// keeps the darker of the two (ink over ink stays ink, as on a label printed
/// in two passes). Parts outside `dst` are dropped.
pub fn overprint(dst: &mut GrayImage, src: &GrayImage, x: i64, y: i64) {
    for (sx, sy, p) in src.enumerate_pixels() {
        let (dx, dy) = (x + sx as i64, y + sy as i64);
        if dx < 0 || dy < 0 || dx >= dst.width() as i64 || dy >= dst.height() as i64 {
            continue;
        }
        let d = dst.get_pixel_mut(dx as u32, dy as u32);
        d.0[0] = d.0[0].min(p.0[0]);
    }
}

/// A line of `n` glyphs that look like printed text: seven-segment strokes,
/// `height` pixels tall, chosen by a seeded generator, now and then a word
/// space. White ground, cropped to the ink. Their vertical strokes are about
/// as wide as a bar a few modules wide, which is what makes text beside or over
/// a 1D code a hazard. Deterministic.
pub fn text_line(n: u32, height: u32, seed: u64) -> GrayImage {
    let mut rng = Rng::new(seed);
    let gw = (height * 55 / 100).max(3);
    let t = (height / 8).max(2);
    let advance = gw + (height / 4).max(1);
    let h = height;
    let mut img = GrayImage::from_pixel(n * advance + 2, h + 2, Luma([255]));
    for i in 0..n {
        let x = 1 + i * advance;
        if i > 0 && i + 1 < n && rng.range(0, 7) == 0 {
            continue; // a space
        }
        let mut mask = rng.range(0, 128);
        if mask.count_ones() < 2 {
            mask |= 0b000_0110; // "1"
        }
        if i == 0 {
            mask |= 0b011_0000; // left strokes, so the ink starts at the glyph
        }
        if i + 1 == n {
            mask |= 0b000_0110; // right strokes, so the ink ends at the glyph
        }
        // Segments a b c d e f g: top, top-right, bottom-right, bottom,
        // bottom-left, top-left, middle.
        let segs = [
            [x, 1, gw, t],
            [x + gw - t, 1, t, h / 2],
            [x + gw - t, 1 + h / 2, t, h - h / 2],
            [x, 1 + h - t, gw, t],
            [x, 1 + h / 2, t, h - h / 2],
            [x, 1, t, h / 2],
            [x, 1 + h / 2 - t / 2, gw, t],
        ];
        for (b, r) in segs.iter().enumerate() {
            if mask & (1 << (6 - b)) != 0 {
                fill(&mut img, *r, 25);
            }
        }
    }
    crop_to_bars(&img)
}

/// Does `outer` (`[x, y, w, h]`) contain `inner`, allowing `slack` pixels on
/// every side?
pub fn contains(outer: [u32; 4], inner: [u32; 4], slack: u32) -> bool {
    let [ox, oy, ow, oh] = outer.map(i64::from);
    let [ix, iy, iw, ih] = inner.map(i64::from);
    let s = i64::from(slack);
    ox - s <= ix && oy - s <= iy && ix + iw <= ox + ow + s && iy + ih <= oy + oh + s
}

/// Slack for a 1D box that is "the bars themselves": one module plus three
/// pixels of resampling blur on each side. Any quiet zone the encoder adds is
/// ten modules or more, so a box reaching into it fails.
pub fn bars_slack(module: u32) -> u32 {
    module + 3
}

/// `r` grown by `by` pixels on every side (not clamped).
pub fn grow(r: [u32; 4], by: u32) -> [u32; 4] {
    [
        r[0].saturating_sub(by),
        r[1].saturating_sub(by),
        r[2] + 2 * by,
        r[3] + 2 * by,
    ]
}

/// The modules of a 1D code from its first bar to its last, `true` dark, as
/// the encoder draws them (no quiet zone).
pub fn modules(format: BarcodeFormat, text: &str) -> Vec<bool> {
    let m = MultiFormatWriter
        .encode(text, &format, 1, 1)
        .unwrap_or_else(|e| panic!("encode {format:?} {text:?}: {e:?}"));
    let row: Vec<bool> = (0..m.width()).map(|x| m.get(x, 0)).collect();
    let first = row.iter().position(|&d| d).expect("a 1D code has bars");
    let last = row.iter().rposition(|&d| d).expect("a 1D code has bars");
    row[first..=last].to_vec()
}

/// `seq` drawn at `module` px a module, `height` px high, white ground, no
/// quiet zone.
pub fn draw_modules(seq: &[bool], module: u32, height: u32) -> GrayImage {
    GrayImage::from_fn(seq.len() as u32 * module, height, |x, _| {
        Luma([if seq[(x / module) as usize] { 0 } else { 255 }])
    })
}

/// `img` on white with `quiet` px of quiet zone all round, on a light
/// canvas with a 60 px border.
pub fn on_label(img: &GrayImage, quiet: u32) -> GrayImage {
    let mut white = GrayImage::from_pixel(
        img.width() + 2 * quiet,
        img.height() + 2 * quiet,
        Luma([255]),
    );
    paste(&mut white, img, quiet, quiet);
    let mut out = canvas(white.width() + 120, white.height() + 120, 240);
    paste(&mut out, &white, 60, 60);
    out
}

/// The GS1 mod-10 check digit for `digits` (the data digits, without it).
pub fn gs1_check(digits: &str) -> char {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| (b - b'0') as u32 * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    char::from(b'0' + ((10 - sum % 10) % 10) as u8)
}

/// `modules` for a Code128 forced to code set B: character `i` of `text`
/// occupies modules `11 * (i + 1)..11 * (i + 2)`.
pub fn modules_code128_set_b(text: &str) -> Vec<bool> {
    let hints = rxing::EncodeHints {
        ForceCodeSet: Some("B".to_string()),
        ..Default::default()
    };
    let m = MultiFormatWriter
        .encode_with_hints(text, &BarcodeFormat::CODE_128, 1, 1, &hints)
        .unwrap_or_else(|e| panic!("encode Code128 set B {text:?}: {e:?}"));
    let row: Vec<bool> = (0..m.width()).map(|x| m.get(x, 0)).collect();
    let first = row.iter().position(|&d| d).expect("a 1D code has bars");
    let last = row.iter().rposition(|&d| d).expect("a 1D code has bars");
    row[first..=last].to_vec()
}

/// Single tilted codes in which fallback mode once read nothing that
/// exhaustive mode read (the cheap passes only disputed them):
/// (symbology, text, scene). Three were red at ab267bc in the seeded sweep of
/// `random_damage.rs` (seeds 50106, 50209, 50143), rebuilt here as that
/// sweep draws them; the last is the 2026-12-20 review's scene (ITF
/// `426722525427`, 35 modules tall, 4 px, 9°) as rendered here, which did not
/// reproduce the failure but stays as a guard.
pub fn fallback_scenes() -> Vec<(&'static str, &'static str, GrayImage)> {
    let one = |format: BarcodeFormat, text: &str, module: u32, rows: u32, deg: f64| {
        let bars = draw_modules(&modules(format, text), module, rows * module);
        rotate(&on_label(&bars, 20 * module), deg, 240)
    };
    vec![
        (
            "ITF",
            "753231763542",
            one(BarcodeFormat::ITF, "753231763542", 2, 35, 5.0),
        ),
        (
            "Code128",
            "plB)unH3N,\"<",
            one(BarcodeFormat::CODE_128, "plB)unH3N,\"<", 2, 39, -5.0),
        ),
        (
            "Code39",
            "TD0/8A",
            one(BarcodeFormat::CODE_39, "TD0/8A", 2, 38, 9.0),
        ),
        (
            "ITF",
            "426722525427",
            one(BarcodeFormat::ITF, "426722525427", 4, 35, 9.0),
        ),
    ]
}
