//! The decode loop: per-pass multi-symbol search, 1D verification, merging.

use std::collections::HashSet;
use std::panic::{self, AssertUnwindSafe};

use image::{GrayImage, Luma};
use imageproc::drawing::draw_polygon_mut;
use imageproc::point::Point;
use rxing::common::{GlobalHistogramBinarizer, HybridBinarizer};
use rxing::{
    BarcodeFormat, BinaryBitmap, DecodeHints, Luma8Source, MultiUseMultiFormatReader, RXingResult,
    Reader,
};

use crate::code128;
use crate::code93;
use crate::ean;
use crate::geom::{quad_centre, quad_contains, Affine, Pt, Rect};
use crate::locate::{linear_extent, Extent, Rules};
use crate::preprocess::Variant;
use crate::proof;
use crate::regions::propose;
use crate::{DecodeOptions, GrayFrame, Mode, Symbol};

/// A symbol found by one pass, with its outline in frame coordinates. The
/// outline (not the axis-aligned `bbox`) is what [`merge`] compares: the boxes
/// of neighbouring codes on a diagonal overlap, their outlines do not.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub symbol: Symbol,
    /// Corners in order around the symbol.
    pub quad: [(f32, f32); 4],
    /// The read passed the basic cross-checks and failed a stricter one. It
    /// is never reported, but [`merge`] still lets it dispute another read of
    /// the same place: two passes that disagree about a place are both
    /// dropped, and a stricter check that silenced one of them must not let
    /// the other through.
    pub disputes_only: bool,
}

/// Two reads are of the same place when either outline holds the other's
/// centre.
fn same_place(a: &Detection, b: &Detection) -> bool {
    quad_contains(&a.quad, quad_centre(&b.quad)) || quad_contains(&b.quad, quad_centre(&a.quad))
}

/// Symbologies the decoder is asked for, with the name used in records.
const FORMATS: [(BarcodeFormat, &str, bool); 18] = [
    (BarcodeFormat::CODE_128, "Code128", true),
    (BarcodeFormat::CODE_39, "Code39", true),
    (BarcodeFormat::CODE_93, "Code93", true),
    (BarcodeFormat::EAN_13, "EAN13", true),
    (BarcodeFormat::EAN_8, "EAN8", true),
    (BarcodeFormat::UPC_A, "UPCA", true),
    (BarcodeFormat::UPC_E, "UPCE", true),
    (BarcodeFormat::ITF, "ITF", true),
    (BarcodeFormat::CODABAR, "Codabar", true),
    (BarcodeFormat::RSS_14, "DataBar", true),
    (BarcodeFormat::RSS_EXPANDED, "DataBarExpanded", true),
    (BarcodeFormat::DATA_MATRIX, "DataMatrix", false),
    (BarcodeFormat::QR_CODE, "QR", false),
    (BarcodeFormat::MICRO_QR_CODE, "MicroQR", false),
    (BarcodeFormat::RECTANGULAR_MICRO_QR_CODE, "rMQR", false),
    (BarcodeFormat::PDF_417, "PDF417", false),
    (BarcodeFormat::AZTEC, "Aztec", false),
    (BarcodeFormat::MAXICODE, "MaxiCode", false),
];

/// 1D symbologies with no mandatory check character: both verification bands
/// must agree before one of these is reported.
const UNCHECKED: [&str; 3] = ["Code39", "ITF", "Codabar"];

/// Symbologies with a checksum over every character: Code 128 (modulo 103,
/// between a start and a stop pattern) and Code 93 (two check characters).
/// Only these are read under the lenient rules and from the `deskew` pass;
/// see [`Rules`]. The checksum alone is not proof (a mixture of two Code 128
/// symbols passes about once in a hundred), so a read that needed the
/// lenient rules must also pass [`hardened`].
const SELF_CHECKING: [&str; 2] = ["Code128", "Code93"];

fn describe(format: &BarcodeFormat) -> Option<(&'static str, bool)> {
    FORMATS
        .iter()
        .find(|(f, _, _)| f == format)
        .map(|(_, name, linear)| (*name, *linear))
}

fn is_linear(symbology: &str) -> bool {
    FORMATS
        .iter()
        .any(|(_, name, linear)| *name == symbology && *linear)
}

fn hints(only: Option<BarcodeFormat>) -> DecodeHints {
    let formats: HashSet<BarcodeFormat> = match only {
        Some(f) => HashSet::from([f]),
        None => FORMATS.iter().map(|(f, _, _)| *f).collect(),
    };
    DecodeHints {
        TryHarder: Some(true),
        PossibleFormats: Some(formats),
        ..DecodeHints::default()
    }
}

fn hints_without(skipped: &[BarcodeFormat]) -> DecodeHints {
    let mut h = hints(None);
    if let Some(formats) = h.PossibleFormats.as_mut() {
        formats.retain(|f| !skipped.contains(f));
    }
    h
}

/// Decodes every symbol in `frame`.
///
/// Runs the passes selected by `opts.mode` and merges their results. Returns
/// an empty vector when nothing decodes.
pub fn decode(frame: GrayFrame<'_>, opts: &DecodeOptions) -> Vec<Symbol> {
    let mut found = Vec::new();
    for v in Variant::PRIMARY {
        found.push(decode_variant(frame, v, opts));
    }
    // A read that only disputes its place is not a result: it must not keep
    // the other passes from being tried.
    let primary_hit = found
        .iter()
        .any(|f: &Vec<Detection>| f.iter().any(|d| !d.disputes_only));
    if opts.mode == Mode::Exhaustive || !primary_hit {
        for v in Variant::ALL {
            if !Variant::PRIMARY.contains(&v) {
                found.push(decode_variant(frame, v, opts));
            }
        }
    }
    merge(found)
}

/// Runs a single preprocessing pass. Coordinates in the result are in the
/// original frame. Exposed so a host can run passes on separate threads and
/// [`merge`] them (in [`Variant::ALL`] order).
///
/// The pass is applied to each proposed region as its own crop. The `raw`
/// pass also covers the whole frame, as a net under the region proposals; so
/// does every pass when there are no proposals at all.
pub fn decode_variant(
    frame: GrayFrame<'_>,
    variant: Variant,
    opts: &DecodeOptions,
) -> Vec<Detection> {
    let Some(src) = GrayImage::from_raw(frame.width(), frame.height(), frame.data().to_vec())
    else {
        return Vec::new();
    };
    let dims = (frame.width(), frame.height());
    let regions = propose(&src);
    let mut out = Vec::new();
    for r in &regions {
        let crop = image::imageops::crop_imm(&src, r.x, r.y, r.w, r.h).to_image();
        if let Some((img, to_crop)) = variant.prepare(&crop) {
            let to_frame = to_crop.then_translate(r.x as f32, r.y as f32);
            out.extend(find_all(
                img,
                &to_frame,
                dims,
                variant,
                opts.max_symbols,
                true,
            ));
        }
    }
    if variant == Variant::Raw || regions.is_empty() {
        if let Some((img, to_frame)) = variant.prepare(&src) {
            out.extend(find_all(
                img,
                &to_frame,
                dims,
                variant,
                opts.max_symbols,
                false,
            ));
        }
    }
    let mut out = dedupe(out, true);
    out.truncate(opts.max_symbols);
    out
}

/// Finds symbols one at a time, painting each one out before looking again.
fn find_all(
    pristine: GrayImage,
    to_frame: &Affine,
    frame: (u32, u32),
    variant: Variant,
    max_symbols: usize,
    is_crop: bool,
) -> Vec<Detection> {
    // Symbols are measured and cross-checked on the untouched image; only the
    // search runs on the copy that gets painted, so painting one symbol out
    // can never clip the outline of its neighbour.
    let mut work = pristine.clone();
    let mut reader = MultiUseMultiFormatReader::default();
    let mut wanted = hints(None);
    let mut skipped: Vec<BarcodeFormat> = Vec::new();
    let fill = Luma([background(&work)]);
    let binarize = binarizer_for(variant);
    let mut out = Vec::new();
    // Rejected reads are painted out too, so allow a few extra rounds.
    for _ in 0..max_symbols + 8 {
        if out.len() >= max_symbols {
            break;
        }
        let Some(result) = decode_one(&mut reader, &work, &wanted, binarize) else {
            break;
        };
        let Some((name, linear)) = describe(result.getBarcodeFormat()) else {
            break;
        };
        let points: Vec<Pt> = result.getPoints().iter().map(|p| (p.x, p.y)).collect();

        let (quad, paint, accepted) = if linear {
            if points.len() < 2 {
                break;
            }
            let (p0, p1) = (points[0], points[points.len() - 1]);
            let self_checking = SELF_CHECKING.contains(&name);
            let rules = if self_checking {
                Rules::Lenient
            } else {
                Rules::Strict
            };
            match linear_extent(&pristine, p0, p1, rules) {
                Some(extent) => {
                    // Bars that run off the edge of a region crop are only
                    // part of the symbol's height; the region that holds it
                    // whole reports it. At the edge of the frame itself there
                    // is no more to see, so that read stands.
                    // A turned-level image shows the weakly checked
                    // symbologies in poses they were never readable in, and
                    // every new pose is a new way to misread a piece of
                    // something else: those are not taken from this pass.
                    let basic = (self_checking || variant != Variant::Deskew)
                        && !(is_crop && extent.clipped)
                        && bars_match(name, result.getText(), extent.bars)
                        && confirm(&extent.strip, &result, name);
                    // The stricter checks sit on top of the basic ones. A
                    // read that fails only these still disputes its place.
                    let strict = !basic
                        || if self_checking {
                            // Either the read stands up to the hardened
                            // checks, or it is one the strict rules would
                            // have taken on their own.
                            hardened(&extent, &result, name)
                                || (variant != Variant::Deskew
                                    && passes_strict(&pristine, p0, p1, is_crop, &result, name))
                        } else {
                            (!ean::covers(name)
                                || ean::printed_as(
                                    &extent.strip,
                                    extent.cols,
                                    name,
                                    result.getText(),
                                ))
                                && confirm_quarters(&extent.strip, &result, name)
                        };
                    let verdict = match (basic, strict) {
                        (true, true) => Verdict::Report,
                        (true, false) => Verdict::DisputeOnly,
                        (false, _) => Verdict::Drop,
                    };
                    (extent.quad, extent.paint, verdict)
                }
                // No measurable bar height: not trusted, but paint the scan
                // line out so the search moves on.
                None => {
                    let thin = thin_quad(p0, p1);
                    (thin, thin, Verdict::Drop)
                }
            }
        } else {
            match locate_matrix(&pristine, &points, name, &result) {
                Some(q) => (q, q, Verdict::Report),
                // The decoder read it but its points do not lead back to it.
                // Without a location there is nothing to report or to paint
                // out. Stop asking for that symbology in this pass so the
                // search can go on; another pass or region usually places it.
                None => {
                    skipped.push(*result.getBarcodeFormat());
                    wanted = hints_without(&skipped);
                    continue;
                }
            }
        };

        if accepted != Verdict::Drop {
            let mapped = quad.map(|p| to_frame.apply(p));
            if let Some(rect) = Rect::bounding(&mapped) {
                out.push(Detection {
                    symbol: Symbol {
                        symbology: name.to_string(),
                        text: result.getText().to_string(),
                        bbox: rect.to_bbox(frame.0, frame.1),
                        variant: variant.name().to_string(),
                    },
                    quad: mapped,
                    disputes_only: accepted == Verdict::DisputeOnly,
                });
            }
        }
        paint_out(&mut work, &paint, fill);
    }
    out
}

/// What becomes of one read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Report,
    /// Kept out of the results, kept in the argument: see
    /// [`Detection::disputes_only`].
    DisputeOnly,
    Drop,
}

/// Which binarizer a decode attempt uses. The decoder's local (hybrid)
/// binarizer suits 2D codes and uneven light; the global histogram one does
/// better on some 1D codes. One attempt per pass keeps the cost of a miss down.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Binarize {
    Hybrid,
    Global,
}

fn binarizer_for(variant: Variant) -> Binarize {
    match variant {
        // A linear stretch barely changes what the hybrid binarizer sees, so
        // the stretched pass is where the global binarizer gets its turn. The
        // thresholded image is already two-level.
        Variant::Contrast | Variant::Threshold => Binarize::Global,
        _ => Binarize::Hybrid,
    }
}

fn decode_one(
    reader: &mut MultiUseMultiFormatReader,
    img: &GrayImage,
    hints: &DecodeHints,
    binarize: Binarize,
) -> Option<RXingResult> {
    let (w, h) = img.dimensions();
    let source = Luma8Source::new_with_slice(img.as_raw(), w, h).ok()?;
    // The decoder has arithmetic that overflows on odd input (seen in its
    // Telepen reader). Where panics unwind, a panic is a failed read and the
    // reader is replaced, since its state can no longer be trusted.
    let attempt = panic::catch_unwind(AssertUnwindSafe(|| match binarize {
        Binarize::Hybrid => {
            let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
            reader.decode_with_hints(&mut bitmap, hints).ok()
        }
        Binarize::Global => {
            let mut bitmap = BinaryBitmap::new(GlobalHistogramBinarizer::new(source));
            reader.decode_with_hints(&mut bitmap, hints).ok()
        }
    }));
    match attempt {
        Ok(result) => result,
        Err(_) => {
            *reader = MultiUseMultiFormatReader::default();
            None
        }
    }
}

/// Whether the number of bars seen between the quiet zones is the number this
/// symbology needs for this text.
///
/// The two-band cross-check cannot catch a systematic misread: a damaged code
/// of one symbology that happens to parse as another reads the same way on
/// every scan line (a torn Telepen was reported as a UPC-E this way). Bar
/// count can. It is fixed for the EAN/UPC family, the very ones with a weak
/// check digit, and follows from the text length for the symbologies with no
/// check character at all. The rest carry stronger checksums and are left to
/// the band check.
fn bars_match(name: &str, text: &str, bars: usize) -> bool {
    let len = text.chars().count();
    match name {
        "UPCE" => bars == 17,
        "EAN8" => bars == 22,
        "EAN13" | "UPCA" => bars == 30,
        // Start (2 bars), five bars per digit pair, stop (2 bars).
        "ITF" => bars == len / 2 * 5 + 4,
        // Five bars per character, plus start and stop characters.
        "Code39" => bars == (len + 2) * 5,
        // Four bars per character; the text may or may not carry the start
        // and stop characters.
        "Codabar" => bars == len * 4 || bars == (len + 2) * 4,
        _ => true,
    }
}

/// Cross-checks a 1D read: the upright strip is cut into an upper and a lower
/// band and each is decoded on its own. A band that reads something else
/// rejects the symbol; at least one band (both, for symbologies without a
/// check character) must reproduce the text.
fn confirm(strip: &GrayImage, result: &RXingResult, name: &str) -> bool {
    if strip.height() < 6 {
        return false;
    }
    let Some(halves) = bands_agreeing(strip, result, 2) else {
        return false;
    };
    if UNCHECKED.contains(&name) {
        halves == 2
    } else {
        halves >= 1
    }
}

/// The stricter cross-check for a symbology without a check character (Code
/// 39, ITF, Codabar): the text must also be reproduced in each quarter of
/// the strip, when the strip has rows enough.
///
/// Where two such codes are joined along a slanted seam, a scan line that
/// meets the seam between two characters reads a clean mixture, and so does
/// every line a little above and below it, which is enough to satisfy two
/// halves; further out the seam falls inside a character.
fn confirm_quarters(strip: &GrayImage, result: &RXingResult, name: &str) -> bool {
    // Quarters need a few rows each to be worth decoding.
    !UNCHECKED.contains(&name) || strip.height() < 12 || bands_agreeing(strip, result, 4) == Some(4)
}

/// What a Code 128 or Code 93 read must pass when it was taken under the
/// lenient rules: the bars are the ones its characters print (see
/// [`proof`]), and every quarter of the strip decodes to the same text.
///
/// One agreeing half is enough for the decoder's scan line and its
/// neighbours, and that is all a mixture of two symbols needs: the lines
/// just above and below the one that crossed the seam cross it in nearly the
/// same place. Even four agreeing quarters do not settle it, since a band
/// agrees when any one of its rows reads; the proof-read looks at every row.
fn hardened(extent: &Extent, result: &RXingResult, name: &str) -> bool {
    let printed = match name {
        "Code128" => code128::layout(result.getRawBytes()),
        "Code93" => code93::layout(result.getText()),
        _ => None,
    };
    // Quarters need a few rows each to be worth decoding.
    extent.strip.height() >= 12
        && printed.is_some_and(|p| proof::printed_as(&extent.strip, extent.cols, &p))
        && bands_agreeing(&extent.strip, result, 4) == Some(4)
}

/// Whether the read also stands under [`Rules::Strict`], the rules every
/// other 1D symbology is held to: a full quiet zone over the whole height of
/// the bars on the decoder's own line.
fn passes_strict(
    img: &GrayImage,
    p0: Pt,
    p1: Pt,
    is_crop: bool,
    result: &RXingResult,
    name: &str,
) -> bool {
    linear_extent(img, p0, p1, Rules::Strict)
        .is_some_and(|e| !(is_crop && e.clipped) && confirm(&e.strip, result, name))
}

/// Decodes `strip` in `bands` equal bands. Returns how many reproduced the
/// text, or `None` if one read something else.
fn bands_agreeing(strip: &GrayImage, result: &RXingResult, bands: u32) -> Option<u32> {
    let (w, h) = strip.dimensions();
    let rows = h / bands;
    let only = hints(Some(*result.getBarcodeFormat()));
    let mut reader = MultiUseMultiFormatReader::default();
    let mut agree = 0;
    for i in 0..bands {
        // The last band ends on the strip's last row.
        let top = if i + 1 == bands { h - rows } else { i * rows };
        let start = (top * w) as usize;
        let band = &strip.as_raw()[start..start + (rows * w) as usize];
        let band = GrayImage::from_raw(w, rows, band.to_vec())?;
        let read = decode_one(&mut reader, &band, &only, Binarize::Hybrid)
            .or_else(|| decode_one(&mut reader, &band, &only, Binarize::Global));
        match read {
            Some(r) if r.getText() == result.getText() => agree += 1,
            Some(_) => return None,
            None => {}
        }
    }
    Some(agree)
}

/// Places a 2D symbol and proves the placement by decoding that patch alone.
///
/// The decoder's points are not always in this image's frame: when rxing finds
/// a PDF417 on one of its internal rotated retries, the points come back in
/// the rotated frame. Those placements are tried after the literal one.
fn locate_matrix(
    img: &GrayImage,
    points: &[Pt],
    name: &str,
    result: &RXingResult,
) -> Option<[Pt; 4]> {
    let quad = matrix_quad(points, name)?;
    let (w, h) = (img.width() as f32 - 1.0, img.height() as f32 - 1.0);
    // As given; then as if reported in a frame turned 180 or 90 degrees
    // either way.
    let candidates = [
        quad,
        quad.map(|p| (w - p.0, h - p.1)),
        quad.map(|p| (w - p.1, p.0)),
        quad.map(|p| (p.1, h - p.0)),
    ];
    let only = hints(Some(*result.getBarcodeFormat()));
    let mut reader = MultiUseMultiFormatReader::default();
    for candidate in candidates {
        let rect = Rect::bounding(&candidate)?;
        // Room for the quiet zone, and for the detector to find its footing.
        let pad_x = (rect.x1 - rect.x0) * 0.2 + 8.0;
        let pad_y = (rect.y1 - rect.y0) * 0.2 + 8.0;
        let padded = Rect {
            x0: rect.x0 - pad_x,
            y0: rect.y0 - pad_y,
            x1: rect.x1 + pad_x,
            y1: rect.y1 + pad_y,
        };
        let [x, y, cw, ch] = padded.to_bbox(img.width(), img.height());
        let patch = image::imageops::crop_imm(img, x, y, cw, ch).to_image();
        let read = decode_one(&mut reader, &patch, &only, Binarize::Hybrid)
            .or_else(|| decode_one(&mut reader, &patch, &only, Binarize::Global));
        if read.is_some_and(|r| r.getText() == result.getText()) {
            return Some(candidate);
        }
    }
    None
}

/// Outline of a 2D symbol from the decoder's result points.
fn matrix_quad(points: &[Pt], name: &str) -> Option<[Pt; 4]> {
    // QR-family points sit on the finder patterns, inside the symbol: grow
    // further for those.
    let grow = if matches!(name, "QR" | "MicroQR" | "rMQR") {
        1.3
    } else {
        1.1
    };
    let r = Rect::bounding(points)?;
    let (cx, cy) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
    let hw = (r.x1 - r.x0) / 2.0 * grow + 3.0;
    let hh = (r.y1 - r.y0) / 2.0 * grow + 3.0;
    Some([
        (cx - hw, cy - hh),
        (cx + hw, cy - hh),
        (cx + hw, cy + hh),
        (cx - hw, cy + hh),
    ])
}

fn thin_quad(p0: Pt, p1: Pt) -> [Pt; 4] {
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let n = (-dy / len * 3.0, dx / len * 3.0);
    [
        (p0.0 - n.0, p0.1 - n.1),
        (p1.0 - n.0, p1.1 - n.1),
        (p1.0 + n.0, p1.1 + n.1),
        (p0.0 + n.0, p0.1 + n.1),
    ]
}

fn paint_out(img: &mut GrayImage, quad: &[Pt; 4], fill: Luma<u8>) {
    // Grow the quad a few pixels about its centre so no sliver of the symbol
    // survives at the edges and gets decoded again.
    let cx = quad.iter().map(|p| p.0).sum::<f32>() / 4.0;
    let cy = quad.iter().map(|p| p.1).sum::<f32>() / 4.0;
    let mut poly: Vec<Point<i32>> = quad
        .iter()
        .map(|p| {
            let x = p.0 + 4.0 * (p.0 - cx).signum();
            let y = p.1 + 4.0 * (p.1 - cy).signum();
            Point::new(x.round() as i32, y.round() as i32)
        })
        .collect();
    poly.dedup();
    // draw_polygon_mut rejects a closed or degenerate polygon.
    while poly.len() > 1 && poly.first() == poly.last() {
        poly.pop();
    }
    if poly.len() >= 3 {
        draw_polygon_mut(img, &poly, fill);
    }
}

/// A bright level to paint with: the 90th percentile of the image.
fn background(img: &GrayImage) -> u8 {
    let mut hist = [0u32; 256];
    for &v in img.as_raw() {
        hist[v as usize] += 1;
    }
    let target = img.as_raw().len() as u32 / 10;
    let mut acc = 0u32;
    for level in (0..256usize).rev() {
        acc += hist[level];
        if acc > target {
            return level as u8;
        }
    }
    255
}

/// Merges per-pass results, earliest pass first.
///
/// * The same symbology and text at the same place is one symbol, credited to
///   the first pass that found it.
/// * Different text at the same place is a conflict. A 2D read (error
///   corrected) beats a 1D read; otherwise both are dropped and that place
///   stays rejected, because a wrong value is worse than a missing one.
/// * The same text at a different place is a second symbol.
pub fn merge(passes: Vec<Vec<Detection>>) -> Vec<Symbol> {
    dedupe(passes.into_iter().flatten().collect(), false)
        .into_iter()
        .map(|d| d.symbol)
        .collect()
}

/// `keep_disputes` leaves the reads that only dispute in the result, for a
/// later merge across passes; without it they are dropped once they have had
/// their say.
fn dedupe(found: Vec<Detection>, keep_disputes: bool) -> Vec<Detection> {
    let mut kept: Vec<Detection> = Vec::new();
    let mut rejected: Vec<Detection> = Vec::new();
    for det in found {
        if rejected.iter().any(|r| same_place(r, &det)) {
            continue;
        }
        let Some(i) = kept.iter().position(|k| same_place(k, &det)) else {
            kept.push(det);
            continue;
        };
        let other = &kept[i].symbol;
        if other.symbology == det.symbol.symbology && other.text == det.symbol.text {
            // The same read again. If this one passed every check, the place
            // is reported, under the first read's outline and pass.
            if !det.disputes_only {
                kept[i].disputes_only = false;
            }
            continue;
        }
        match (
            is_linear(&other.symbology),
            is_linear(&det.symbol.symbology),
        ) {
            (false, true) => {}
            (true, false) => kept[i] = det,
            _ => {
                rejected.push(kept.remove(i));
                rejected.push(det);
            }
        }
    }
    if !keep_disputes {
        kept.retain(|d| !d.disputes_only);
    }
    kept
}
