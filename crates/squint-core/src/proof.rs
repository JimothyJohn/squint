//! Proof-reading a 1D read against the bars.
//!
//! A checksum says the characters fit each other; it does not say they are
//! the ones printed. Where two symbols of one kind meet along a seam, a scan
//! line that crosses from one into the other reads the head of one and the
//! tail of the other, and now and then the check characters of such a
//! mixture fit. On a slanted seam there are many mixtures to try.
//!
//! The decoded characters say exactly how wide every bar and space must be.
//! The symbol is re-drawn from them and laid over what was measured, twice:
//!
//! * over each quarter of the strip's height, averaged down its rows, which
//!   must match closely;
//! * over every single row, none of which may show other characters. A
//!   slanted seam sits in a different place on every row, so rows away from
//!   the one that was decoded print the characters of one symbol where the
//!   mixture has the other's.
//!
//! What is compared is the distance from each edge to the next edge of the
//! same kind (a bar plus the space after it, a space plus the bar after it),
//! as in the reference decode algorithms of the symbology standards. Ink
//! spread, blur and a threshold set too high or low move both edges of such
//! a pair the same way, so the distance holds where the single widths do
//! not: on the first real label, out of focus towards one end, bars were up
//! to 0.6 module thin and these distances within 0.1.

use image::GrayImage;

use crate::ean::element_widths;

/// Bands of the strip that are each compared with the printed layout.
const BANDS: u32 = 4;

/// How far an edge-to-similar-edge distance in a band may sit from the
/// printed one, in modules. Two different characters differ by a whole
/// module somewhere.
const TOLERANCE: f32 = 0.35;

/// A single row is noisier than a band. One that is this far out, with the
/// right number of bars, is showing other characters.
const CONTRADICTION: f32 = 0.65;

/// Whether the bars in columns `cols` (inclusive) of `strip` (the symbol
/// upright, scan direction along x) are the ones printed as `expected`:
/// element widths in modules, first bar first, ending on the last bar.
pub fn printed_as(strip: &GrayImage, cols: (usize, usize), expected: &[f32]) -> bool {
    let (w, h) = strip.dimensions();
    let (first, last) = (cols.0 as u32, (cols.1 as u32).min(w.saturating_sub(1)));
    // The strip's outermost rows are where the bars end, and bars do not all
    // end on the same row: an eighth of the height is left out of the bands
    // at each side.
    let skip = h / 8;
    let rows = (h - 2 * skip) / BANDS;
    if expected.len() < 3 || rows == 0 || first >= last {
        return false;
    }
    let band = |top: u32| -> Vec<u8> {
        (first..=last)
            .map(|x| {
                let sum: u32 = (top..top + rows)
                    .map(|y| u32::from(strip.get_pixel(x, y).0[0]))
                    .sum();
                (sum / rows) as u8
            })
            .collect()
    };
    // The decoder may have read the row right to left.
    let Some(reversed) = [false, true].into_iter().find(|reversed| {
        worst(&band(skip), expected, *reversed).is_some_and(|miss| miss <= TOLERANCE)
    }) else {
        return false;
    };
    if !(1..BANDS).all(|b| {
        worst(&band(skip + b * rows), expected, reversed).is_some_and(|miss| miss <= TOLERANCE)
    }) {
        return false;
    }
    // Row by row. The strip's first and last rows are where the bars run
    // out, cut at whatever slant is left, and say nothing reliable; they are
    // left out. A row with another number of bars is dirt or a ragged end and
    // proves nothing either way, but there may not be many of those.
    let edge = (h / 32).max(1);
    let mut unreadable = 0;
    for y in edge..h - edge {
        let row: Vec<u8> = (first..=last).map(|x| strip.get_pixel(x, y).0[0]).collect();
        match worst(&row, expected, reversed) {
            Some(miss) if miss > CONTRADICTION => return false,
            Some(_) => {}
            None => unreadable += 1,
        }
    }
    unreadable * 4 <= h - 2 * edge
}

/// The largest difference, in modules, between the edge-to-similar-edge
/// distances measured on `row` and the printed ones. `None` if the row does
/// not hold the printed number of elements.
fn worst(row: &[u8], expected: &[f32], reversed: bool) -> Option<f32> {
    let mut measured = element_widths(row)?;
    if measured.len() != expected.len() {
        return None;
    }
    if reversed {
        measured.reverse();
    }
    // Everything before the last bar runs from the leading edge of one bar
    // to the leading edge of another, so its length gives the module without
    // ink spread in it.
    let body = expected.len() - 1;
    let module = measured[..body].iter().sum::<f32>() / expected[..body].iter().sum::<f32>();
    if module <= 0.0 {
        return None;
    }
    Some(
        measured
            .windows(2)
            .zip(expected.windows(2))
            .map(|(m, e)| ((m[0] + m[1]) / module - (e[0] + e[1])).abs())
            .fold(0.0, f32::max),
    )
}
