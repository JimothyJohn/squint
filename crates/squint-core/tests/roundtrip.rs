//! Round-trip: render each symbology the README names (where rxing can encode
//! it), decode, and check the exact text, the README's symbology name, a known
//! pass name, and a bounding box around what was drawn (for 1D: the bars, not
//! the quiet zones). Telepen, renderable but unsupported, decodes to nothing.
//!
//! Spec: README "Scan record" (symbology names, `variant`), CLAUDE.md design
//! principles ("decoded symbols are exact or absent").

mod common;

use common::*;
use image::GrayImage;
use squint_core::{decode, DecodeOptions, GrayFrame, Mode, Symbol, Variant};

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

/// Places `sym` at `(x, y)` on a `w`x`h` light-grey canvas and returns the
/// scene and the drawn symbol's ink rectangle in scene coordinates.
fn scene_with(sym: &GrayImage, w: u32, h: u32, x: u32, y: u32) -> (GrayImage, [u32; 4]) {
    let mut c = canvas(w, h, 235);
    paste(&mut c, sym, x, y);
    let ink = ink_rect(sym);
    (c, [ink[0] + x, ink[1] + y, ink[2], ink[3]])
}

fn variant_names() -> Vec<&'static str> {
    Variant::ALL.iter().map(|v| v.name()).collect()
}

/// Every symbol must carry an accepted text for its case and a known variant;
/// returns a description of anything wrong.
fn check_exact(
    got: &[Symbol],
    c: &Case,
    ink: [u32; 4],
    img: &GrayImage,
    module: u32,
) -> Vec<String> {
    let mut errs = Vec::new();
    if got.len() != 1 {
        errs.push(format!(
            "{}: expected exactly one symbol, got {got:?}",
            c.name
        ));
    }
    for s in got {
        if s.symbology != c.name || !c.accept.contains(&s.text.as_str()) {
            errs.push(format!(
                "{}: WRONG VALUE {:?} {:?} (drew {:?})",
                c.name, s.symbology, s.text, c.encode
            ));
        }
        if !variant_names().contains(&s.variant.as_str()) {
            errs.push(format!("{}: unknown variant {:?}", c.name, s.variant));
        }
        if !contains(s.bbox, ink, 2) {
            errs.push(format!(
                "{}: bbox {:?} does not contain the drawn symbol {:?}",
                c.name, s.bbox, ink
            ));
        }
        // A box is drawn on the overlay: it must sit inside the frame and near
        // the symbol, not around half the scene.
        let [x, y, w, h] = s.bbox;
        if x + w > img.width() || y + h > img.height() {
            errs.push(format!("{}: bbox {:?} leaves the frame", c.name, s.bbox));
        }
        // A 1D box is the bars themselves, not the quiet zones; a 2D box
        // must at least sit near the symbol.
        let margin = if c.is_2d {
            ink[2].max(ink[3]) / 2
        } else {
            bars_slack(module)
        };
        if !contains(grow(ink, margin), s.bbox, 0) {
            errs.push(format!(
                "{}: bbox {:?} is larger than the drawn symbol {:?} (slack {margin} px)",
                c.name, s.bbox, ink
            ));
        }
    }
    errs
}

#[test]
fn every_renderable_symbology_round_trips() {
    let mut errs = Vec::new();
    for c in CASES {
        let sym = render_case(c, 3);
        let (img, ink) = scene_with(&sym, sym.width() + 200, sym.height() + 160, 100, 80);
        let got = run(&img, Mode::Exhaustive);
        errs.extend(check_exact(&got, c, ink, &img, 3));
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn every_renderable_symbology_round_trips_in_fallback_mode() {
    let mut errs = Vec::new();
    for c in CASES {
        let sym = render_case(c, 3);
        let (img, ink) = scene_with(&sym, sym.width() + 200, sym.height() + 160, 100, 80);
        let got = run(&img, Mode::Fallback);
        errs.extend(check_exact(&got, c, ink, &img, 3));
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Several codes are small next to the frame and away from its centre, the
/// case the README says rxing's centre-first 2D detectors miss on their own.
#[test]
fn symbols_off_centre_in_a_large_frame() {
    let mut errs = Vec::new();
    let corners = [(40u32, 40u32), (1, 0), (0, 1), (1, 1)];
    for c in CASES {
        for (i, &(cx, cy)) in corners.iter().enumerate() {
            let sym = render_case(c, 2);
            let (w, h) = (1920u32, 1080u32);
            let x = if i == 0 {
                cx
            } else {
                cx * (w - sym.width() - 30) + (1 - cx) * 30
            };
            let y = if i == 0 {
                cy
            } else {
                cy * (h - sym.height() - 30) + (1 - cy) * 30
            };
            let (img, ink) = scene_with(&sym, w, h, x, y);
            let got = run(&img, Mode::Exhaustive);
            errs.extend(
                check_exact(&got, c, ink, &img, 2)
                    .into_iter()
                    .map(|e| format!("corner {i} at ({x},{y}): {e}")),
            );
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Seeded random payloads: whatever decodes must equal what was drawn, and
/// clean renders must decode.
#[test]
fn random_payloads_round_trip_exactly() {
    use rxing::BarcodeFormat as F;
    let mut rng = Rng::new(0x51_5549_4E54);
    let alnum = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let printable: Vec<u8> = (0x20u8..0x7F).collect();
    let mut errs = Vec::new();
    for i in 0..12 {
        let n = rng.range(1, 24) as usize;
        let t128: String = (0..n)
            .map(|_| printable[rng.range(0, printable.len() as u32) as usize] as char)
            .collect();
        let n = rng.range(1, 12) as usize;
        let t39: String = (0..n)
            .map(|_| alnum[rng.range(0, alnum.len() as u32) as usize] as char)
            .collect();
        let n = rng.range(1, 120) as usize;
        let tqr: String = (0..n)
            .map(|_| printable[rng.range(0, printable.len() as u32) as usize] as char)
            .collect();
        let n = rng.range(1, 60) as usize;
        let tdm: String = (0..n)
            .map(|_| printable[rng.range(0, printable.len() as u32) as usize] as char)
            .collect();
        for (fmt, name, text, module) in [
            (F::CODE_128, "Code128", &t128, 3),
            (F::CODE_39, "Code39", &t39, 3),
            (F::QR_CODE, "QR", &tqr, 4),
            (F::DATA_MATRIX, "DataMatrix", &tdm, 4),
        ] {
            let sym = render(fmt, text, module, 50, 6);
            let (img, _) = scene_with(&sym, sym.width() + 120, sym.height() + 120, 60, 60);
            let got = run(&img, Mode::Exhaustive);
            let want = vec![(name.to_string(), text.clone())];
            let have: Vec<_> = got
                .iter()
                .map(|s| (s.symbology.clone(), s.text.clone()))
                .collect();
            if have != want {
                errs.push(format!("#{i} {name}: drew {text:?}, decoded {have:?}"));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Unicode text in a QR code comes back byte-exact.
#[test]
fn qr_unicode_text_is_exact() {
    let texts = ["Grüße, 東京 — ✓", "line1\nline2\ttab", "\u{1F600} emoji"];
    let mut errs = Vec::new();
    for t in texts {
        let sym = render(rxing::BarcodeFormat::QR_CODE, t, 5, 0, 6);
        let (img, _) = scene_with(&sym, sym.width() + 100, sym.height() + 100, 50, 50);
        let got = run(&img, Mode::Exhaustive);
        let have: Vec<_> = got
            .iter()
            .map(|s| (s.symbology.as_str(), s.text.as_str()))
            .collect();
        if have != [("QR", t)] {
            errs.push(format!("drew {t:?}, decoded {have:?}"));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// README: "Telepen is deliberately not decoded". An intact Telepen, alone in
/// the frame, at any of several sizes and rotations, decodes to nothing; and
/// the name never appears.
#[test]
fn telepen_decodes_to_nothing() {
    let mut errs = Vec::new();
    for text in ["Telepen1", "ABC-123", "x"] {
        for module in [2u32, 3, 5] {
            let sym = render(rxing::BarcodeFormat::TELEPEN, text, module, 50, 6);
            let (img, _) = scene_with(&sym, sym.width() + 200, sym.height() + 160, 100, 80);
            for deg in [0.0, 45.0, 90.0, 180.0] {
                let r = if deg == 0.0 {
                    img.clone()
                } else {
                    rotate(&img, deg, 235)
                };
                for mode in [Mode::Exhaustive, Mode::Fallback] {
                    match std::panic::catch_unwind(|| run(&r, mode)) {
                        Err(_) => errs.push(format!(
                            "{text:?} module {module} at {deg}° {mode:?}: PANICKED"
                        )),
                        Ok(got) if !got.is_empty() => errs.push(format!(
                            "{text:?} module {module} at {deg}° {mode:?}: {got:?}"
                        )),
                        Ok(_) => {}
                    }
                }
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}
