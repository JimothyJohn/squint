//! Proof-reading a Code 128 read against the bars.
//!
//! Code 128 carries one check character, modulo 103, and the decoder accepts
//! bars that only roughly fit a character. Where two Code 128 symbols meet
//! along a seam, a scan line that crosses from one into the other reads the
//! head of one and the tail of the other, and about one such mixture in a
//! hundred has a check character that fits. On a slanted seam there are many
//! mixtures to try.
//!
//! The decoded characters say exactly how wide every bar and space must be:
//! each is three bars and three spaces, eleven modules in all. The symbol is
//! re-drawn from the characters and laid over what was measured, in each
//! quarter of the strip's height on its own. A slanted seam sits in a
//! different place in every quarter, so the quarters it crosses hold
//! characters smeared out of two symbols; a seam that cuts through a
//! character leaves bars no character prints.
//!
//! What is compared is the distance from each edge to the next edge of the
//! same kind (a bar plus the space after it, a space plus the bar after it),
//! as in the reference decode algorithm of ISO/IEC 15417. Ink spread, blur
//! and a threshold set too high or low move both edges of such a pair the
//! same way, so the distance holds where the single widths do not: on the
//! first real label, out of focus towards one end, bars were up to 0.6
//! module thin and these distances within 0.1.

use image::GrayImage;

use crate::ean::element_widths;

/// Widths, in modules, of the six elements (bar first) of characters 0 to
/// 105, from ISO/IEC 15417.
#[rustfmt::skip]
const PATTERNS: [[u8; 6]; 106] = [
    [2, 1, 2, 2, 2, 2], [2, 2, 2, 1, 2, 2], [2, 2, 2, 2, 2, 1], [1, 2, 1, 2, 2, 3], [1, 2, 1, 3, 2, 2], [1, 3, 1, 2, 2, 2],
    [1, 2, 2, 2, 1, 3], [1, 2, 2, 3, 1, 2], [1, 3, 2, 2, 1, 2], [2, 2, 1, 2, 1, 3], [2, 2, 1, 3, 1, 2], [2, 3, 1, 2, 1, 2],
    [1, 1, 2, 2, 3, 2], [1, 2, 2, 1, 3, 2], [1, 2, 2, 2, 3, 1], [1, 1, 3, 2, 2, 2], [1, 2, 3, 1, 2, 2], [1, 2, 3, 2, 2, 1],
    [2, 2, 3, 2, 1, 1], [2, 2, 1, 1, 3, 2], [2, 2, 1, 2, 3, 1], [2, 1, 3, 2, 1, 2], [2, 2, 3, 1, 1, 2], [3, 1, 2, 1, 3, 1],
    [3, 1, 1, 2, 2, 2], [3, 2, 1, 1, 2, 2], [3, 2, 1, 2, 2, 1], [3, 1, 2, 2, 1, 2], [3, 2, 2, 1, 1, 2], [3, 2, 2, 2, 1, 1],
    [2, 1, 2, 1, 2, 3], [2, 1, 2, 3, 2, 1], [2, 3, 2, 1, 2, 1], [1, 1, 1, 3, 2, 3], [1, 3, 1, 1, 2, 3], [1, 3, 1, 3, 2, 1],
    [1, 1, 2, 3, 1, 3], [1, 3, 2, 1, 1, 3], [1, 3, 2, 3, 1, 1], [2, 1, 1, 3, 1, 3], [2, 3, 1, 1, 1, 3], [2, 3, 1, 3, 1, 1],
    [1, 1, 2, 1, 3, 3], [1, 1, 2, 3, 3, 1], [1, 3, 2, 1, 3, 1], [1, 1, 3, 1, 2, 3], [1, 1, 3, 3, 2, 1], [1, 3, 3, 1, 2, 1],
    [3, 1, 3, 1, 2, 1], [2, 1, 1, 3, 3, 1], [2, 3, 1, 1, 3, 1], [2, 1, 3, 1, 1, 3], [2, 1, 3, 3, 1, 1], [2, 1, 3, 1, 3, 1],
    [3, 1, 1, 1, 2, 3], [3, 1, 1, 3, 2, 1], [3, 3, 1, 1, 2, 1], [3, 1, 2, 1, 1, 3], [3, 1, 2, 3, 1, 1], [3, 3, 2, 1, 1, 1],
    [3, 1, 4, 1, 1, 1], [2, 2, 1, 4, 1, 1], [4, 3, 1, 1, 1, 1], [1, 1, 1, 2, 2, 4], [1, 1, 1, 4, 2, 2], [1, 2, 1, 1, 2, 4],
    [1, 2, 1, 4, 2, 1], [1, 4, 1, 1, 2, 2], [1, 4, 1, 2, 2, 1], [1, 1, 2, 2, 1, 4], [1, 1, 2, 4, 1, 2], [1, 2, 2, 1, 1, 4],
    [1, 2, 2, 4, 1, 1], [1, 4, 2, 1, 1, 2], [1, 4, 2, 2, 1, 1], [2, 4, 1, 2, 1, 1], [2, 2, 1, 1, 1, 4], [4, 1, 3, 1, 1, 1],
    [2, 4, 1, 1, 1, 2], [1, 3, 4, 1, 1, 1], [1, 1, 1, 2, 4, 2], [1, 2, 1, 1, 4, 2], [1, 2, 1, 2, 4, 1], [1, 1, 4, 2, 1, 2],
    [1, 2, 4, 1, 1, 2], [1, 2, 4, 2, 1, 1], [4, 1, 1, 2, 1, 2], [4, 2, 1, 1, 1, 2], [4, 2, 1, 2, 1, 1], [2, 1, 2, 1, 4, 1],
    [2, 1, 4, 1, 2, 1], [4, 1, 2, 1, 2, 1], [1, 1, 1, 1, 4, 3], [1, 1, 1, 3, 4, 1], [1, 3, 1, 1, 4, 1], [1, 1, 4, 1, 1, 3],
    [1, 1, 4, 3, 1, 1], [4, 1, 1, 1, 1, 3], [4, 1, 1, 3, 1, 1], [1, 1, 3, 1, 4, 1], [1, 1, 4, 1, 3, 1], [3, 1, 1, 1, 4, 1],
    [4, 1, 1, 1, 3, 1], [2, 1, 1, 4, 1, 2], [2, 1, 1, 2, 1, 4], [2, 1, 1, 2, 3, 2],
];

/// The stop pattern: four bars, thirteen modules.
const STOP: [u8; 7] = [2, 3, 3, 1, 1, 1, 2];
const STOP_CODE: u8 = 106;

/// Bands of the strip that are each compared with the printed layout.
const BANDS: u32 = 4;

/// How far an edge-to-similar-edge distance may sit from the printed one, in
/// modules. Two different characters differ by a whole module somewhere.
const TOLERANCE: f32 = 0.35;

/// Element widths in modules for the characters the decoder read: start
/// character, data, check character, stop. `None` if that is not what
/// `codes` holds.
fn layout(codes: &[u8]) -> Option<Vec<f32>> {
    let (stop, rest) = codes.split_last()?;
    // Start, at least the check character, stop.
    if *stop != STOP_CODE || rest.len() < 2 {
        return None;
    }
    let mut widths = Vec::with_capacity(rest.len() * 6 + STOP.len());
    for code in rest {
        let pattern = PATTERNS.get(usize::from(*code))?;
        widths.extend(pattern.iter().map(|v| f32::from(*v)));
    }
    widths.extend(STOP.iter().map(|v| f32::from(*v)));
    Some(widths)
}

/// Whether the bars in columns `cols` (inclusive) of `strip` (the symbol
/// upright, scan direction along x) are the ones the characters `codes`
/// print, in every quarter of the strip's height.
///
/// Each quarter is averaged down its rows first: the bars stand upright in
/// the strip, so that takes noise out and leaves the widths.
pub fn printed_as(strip: &GrayImage, cols: (usize, usize), codes: &[u8]) -> bool {
    let Some(expected) = layout(codes) else {
        return false;
    };
    let (w, h) = strip.dimensions();
    let (first, last) = (cols.0 as u32, (cols.1 as u32).min(w.saturating_sub(1)));
    // The strip's outermost rows are where the bars end, and bars do not all
    // end on the same row: an eighth of the height is left out at each side.
    let skip = h / 8;
    let rows = (h - 2 * skip) / BANDS;
    if rows == 0 || first >= last {
        return false;
    }
    (0..BANDS).all(|band| {
        let top = skip + band * rows;
        let profile: Vec<u8> = (first..=last)
            .map(|x| {
                let sum: u32 = (top..top + rows)
                    .map(|y| u32::from(strip.get_pixel(x, y).0[0]))
                    .sum();
                (sum / rows) as u8
            })
            .collect();
        let Some(mut measured) = element_widths(&profile) else {
            return false;
        };
        if measured.len() != expected.len() {
            return false;
        }
        // The decoder may have read the row right to left.
        if fits(&measured, &expected) {
            return true;
        }
        measured.reverse();
        fits(&measured, &expected)
    })
}

/// Compares measured element widths (pixels, first bar first) with the
/// printed ones (modules), by the distances between like edges.
fn fits(measured: &[f32], expected: &[f32]) -> bool {
    // Everything before the stop pattern runs from the leading edge of one
    // bar to the leading edge of another, so its length gives the module
    // without ink spread in it.
    let body = expected.len() - STOP.len();
    let module = measured[..body].iter().sum::<f32>() / expected[..body].iter().sum::<f32>();
    if module <= 0.0 {
        return false;
    }
    measured
        .windows(2)
        .zip(expected.windows(2))
        .all(|(m, e)| ((m[0] + m[1]) / module - (e[0] + e[1])).abs() <= TOLERANCE)
}
