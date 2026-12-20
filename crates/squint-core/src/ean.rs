//! Proof-reading an EAN/UPC read against the bars.
//!
//! The EAN/UPC family carries one check digit, and the decoder accepts bars
//! that only roughly fit a digit. So a stretch of some other code's bars, cut
//! off by white on both sides, parses as an EAN-8 or a UPC about one time in
//! ten. Bar count and the two-band cross-check do not catch that: the stretch
//! has the right number of bars and reads the same on every line.
//!
//! What does: the digits that were read say exactly how wide every bar and
//! space must be. Each digit is two bars and two spaces, seven modules in
//! all, in one of ten width patterns (or its mirror image, in the positions
//! that allow it). The symbol is re-drawn from the text and laid over what
//! was measured; every element has to agree to a fraction of a module.

use image::GrayImage;

/// Widths, in modules, of the four elements of each digit (set A/"L"; set C
/// /"R" has the same widths with bars and spaces swapped; set B/"G" is the
/// mirror image).
const DIGITS: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];

/// How far a measured element may sit from its printed width, in modules,
/// once even ink spread has been taken out. Half a module is where one width
/// turns into the next.
const TOLERANCE: f32 = 0.35;

/// A group of elements as printed: fixed widths, or a digit that may be
/// mirrored.
enum Part {
    Guard(&'static [u8]),
    Digit(u8),
    /// A digit in a position that may use the mirrored set.
    EitherWay(u8),
}

/// The printed layout for `text` in `symbology`, or `None` for a symbology
/// this does not cover or text that is not what that symbology holds.
fn layout(symbology: &str, text: &str) -> Option<Vec<Part>> {
    let digits: Vec<u8> = text
        .bytes()
        .map(|b| b.is_ascii_digit().then(|| b - b'0'))
        .collect::<Option<_>>()?;
    const END: &[u8] = &[1, 1, 1];
    const CENTRE: &[u8] = &[1, 1, 1, 1, 1];
    const UPCE_END: &[u8] = &[1, 1, 1, 1, 1, 1];
    let mut parts = vec![Part::Guard(END)];
    match (symbology, digits.len()) {
        ("EAN8", 8) => {
            parts.extend(digits[..4].iter().map(|d| Part::Digit(*d)));
            parts.push(Part::Guard(CENTRE));
            parts.extend(digits[4..].iter().map(|d| Part::Digit(*d)));
            parts.push(Part::Guard(END));
        }
        // The first digit of an EAN-13 is not printed: it picks which of the
        // left-hand digits are mirrored.
        ("EAN13", 13) => {
            parts.extend(digits[1..7].iter().map(|d| Part::EitherWay(*d)));
            parts.push(Part::Guard(CENTRE));
            parts.extend(digits[7..].iter().map(|d| Part::Digit(*d)));
            parts.push(Part::Guard(END));
        }
        ("UPCA", 12) => {
            parts.extend(digits[..6].iter().map(|d| Part::Digit(*d)));
            parts.push(Part::Guard(CENTRE));
            parts.extend(digits[6..].iter().map(|d| Part::Digit(*d)));
            parts.push(Part::Guard(END));
        }
        // Number system, six printed digits, check digit: only the six are
        // printed, each either way round.
        ("UPCE", 8) => {
            parts.extend(digits[1..7].iter().map(|d| Part::EitherWay(*d)));
            parts.push(Part::Guard(UPCE_END));
        }
        _ => return None,
    }
    Some(parts)
}

/// Whether `symbology` is one this module can proof-read.
pub fn covers(symbology: &str) -> bool {
    matches!(symbology, "EAN8" | "EAN13" | "UPCA" | "UPCE")
}

/// Whether the bars in columns `cols` (inclusive) of `strip` (the symbol
/// upright, scan direction along x) are the ones `text` prints in
/// `symbology`. Only those columns are read: print beyond the quiet zone is
/// not the symbol's business.
///
/// Checked on several rows; most of them must hold the right number of
/// elements, and the row-by-row median of each element is what is compared.
pub fn printed_as(strip: &GrayImage, cols: (usize, usize), symbology: &str, text: &str) -> bool {
    let Some(parts) = layout(symbology, text) else {
        return false;
    };
    let elements: usize = parts
        .iter()
        .map(|p| match p {
            Part::Guard(g) => g.len(),
            _ => 4,
        })
        .sum();
    let (w, h) = strip.dimensions();
    let (first, last) = (cols.0 as u32, (cols.1 as u32).min(w.saturating_sub(1)));
    if h == 0 || w == 0 || first >= last {
        return false;
    }
    const ROWS: u32 = 5;
    let mut rows: Vec<Vec<f32>> = Vec::new();
    for k in 1..=ROWS {
        let y = (h * k / (ROWS + 1)).min(h - 1);
        let row: Vec<u8> = (first..=last).map(|x| strip.get_pixel(x, y).0[0]).collect();
        if let Some(runs) = element_widths(&row) {
            if runs.len() == elements {
                rows.push(runs);
            }
        }
    }
    if rows.len() * 2 <= ROWS as usize {
        return false;
    }
    let mut measured: Vec<f32> = (0..elements)
        .map(|i| {
            let mut v: Vec<f32> = rows.iter().map(|r| r[i]).collect();
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        })
        .collect();
    // The decoder may have read the row right to left.
    if fits(&measured, &parts) {
        return true;
    }
    measured.reverse();
    fits(&measured, &parts)
}

/// Widths in pixels of the alternating dark and light runs from the first
/// dark sample to the last, thresholded half way between the row's extremes.
/// Edges are placed between samples by interpolation, so a width is good to
/// a fraction of a pixel.
pub(crate) fn element_widths(row: &[u8]) -> Option<Vec<f32>> {
    let lo = f32::from(*row.iter().min()?);
    let hi = f32::from(*row.iter().max()?);
    if hi - lo < 24.0 {
        return None;
    }
    let mid = (lo + hi) / 2.0;
    // Positions where the row crosses the threshold.
    let mut edges: Vec<f32> = Vec::new();
    for (i, pair) in row.windows(2).enumerate() {
        let (a, b) = (f32::from(pair[0]), f32::from(pair[1]));
        if (a < mid) != (b < mid) {
            edges.push(i as f32 + (a - mid) / (a - b));
        }
    }
    // A symbol starts and ends with a bar: an even number of edges, first
    // one going dark.
    if edges.len() < 2 || !edges.len().is_multiple_of(2) || f32::from(row[0]) < mid {
        return None;
    }
    Some(edges.windows(2).map(|e| e[1] - e[0]).collect())
}

/// Compares measured element widths (pixels) with the printed layout.
fn fits(measured: &[f32], parts: &[Part]) -> bool {
    let modules: u32 = parts
        .iter()
        .map(|p| match p {
            Part::Guard(g) => g.iter().map(|v| u32::from(*v)).sum(),
            _ => 7,
        })
        .sum();
    let total: f32 = measured.iter().sum();
    let module = total / modules as f32;
    if module <= 0.0 {
        return false;
    }
    let widths: Vec<f32> = measured.iter().map(|v| v / module).collect();

    // Try each digit's allowed orientations; pick the nearer one.
    let mut expected: Vec<f32> = Vec::with_capacity(widths.len());
    let mut at = 0;
    for part in parts {
        match part {
            Part::Guard(g) => {
                expected.extend(g.iter().map(|v| f32::from(*v)));
                at += g.len();
            }
            Part::Digit(d) | Part::EitherWay(d) => {
                let forward = DIGITS[*d as usize];
                let mut mirrored = forward;
                mirrored.reverse();
                let seen = &widths[at..at + 4];
                let miss = |p: &[u8; 4]| -> f32 {
                    p.iter()
                        .zip(seen)
                        .map(|(e, s)| (f32::from(*e) - s).abs())
                        .sum()
                };
                let use_mirror =
                    matches!(part, Part::EitherWay(_)) && miss(&mirrored) < miss(&forward);
                let chosen = if use_mirror { mirrored } else { forward };
                expected.extend(chosen.iter().map(|v| f32::from(*v)));
                at += 4;
            }
        }
    }

    // Ink spread (or blur and threshold) widens every bar and narrows every
    // space by the same amount: take the average of that out first.
    let n = widths.len() as f32;
    let spread: f32 = widths
        .iter()
        .zip(&expected)
        .enumerate()
        .map(|(i, (s, e))| if i % 2 == 0 { s - e } else { e - s })
        .sum::<f32>()
        / n;
    // More than half a module of spread and neighbouring widths are no
    // longer told apart at all.
    if spread.abs() > 0.5 {
        return false;
    }
    widths.iter().zip(&expected).enumerate().all(|(i, (s, e))| {
        let corrected = if i % 2 == 0 { s - spread } else { s + spread };
        (corrected - e).abs() <= TOLERANCE
    })
}
