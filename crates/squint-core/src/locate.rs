//! Locating a 1D symbol's full extent.
//!
//! The decoder reports a 1D code as two points on one scan line. That says
//! nothing about how tall the bars are, which is needed for a bounding box, for
//! masking the symbol out before looking for the next one, and for cutting an
//! independent strip to re-decode as a cross-check.

use image::GrayImage;

use crate::geom::{inside, sample, Pt};

/// Bars shorter than this (in pixels across the scan line) are not trusted.
const MIN_HEIGHT: f32 = 6.0;
/// Fraction of samples that may disagree with the reference scan line.
const MAX_MISMATCH: f32 = 0.22;
/// Consecutive bad lines tolerated (dirt, glare) before the walk stops.
const MAX_MISSES: u32 = 2;

/// How a 1D symbol's surroundings are judged. It follows what the decoded
/// symbology can vouch for by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    /// For symbologies with a strong checksum (Code 128, Code 93): a quiet
    /// zone of six narrow elements, the extent measured along the code's own
    /// axis, and quiet zones needed only over the clean rows where print
    /// covers the rest. A piece of something else rarely passes for one of
    /// these, and the decode step proof-reads what was let in on these
    /// terms, so labels with print set tight round the code may be read.
    Lenient,
    /// For everything else: a quiet zone of six median runs over the whole
    /// height of the bars, measured on the decoder's own line. A symbology
    /// with a weak check or none reads a piece of another code as a value,
    /// and the surroundings are the only evidence against it.
    Strict,
}

pub struct Extent {
    /// Corners in image coordinates: start/top, end/top, end/bottom, start/bottom.
    pub quad: [Pt; 4],
    /// The same outline grown into the quiet zones, for painting the symbol
    /// out.
    pub paint: [Pt; 4],
    /// The symbol resampled upright: scan direction along x, quiet zones kept.
    pub strip: GrayImage,
    /// Number of bars between the quiet zones (median over three scan lines).
    pub bars: usize,
    /// The bars were still going when the image ended, above or below.
    pub clipped: bool,
    /// Columns of `strip` that hold the symbol itself, first and last bar
    /// included, with a couple of samples of slack: what lies outside is
    /// quiet zone and whatever stands beyond it.
    pub cols: (usize, usize),
}

struct Walk {
    /// Offset across the scan line where the bars stop.
    offset: f32,
    /// Shift along the scan line at that offset, in samples (tilted codes).
    drift: i32,
    /// The walk ended at the image edge, not where the bars stopped.
    clipped: bool,
}

/// Bars leaning by less than this (pixels along the scan line per pixel
/// across it, about half a degree) are measured as they are.
const MIN_SLANT: f32 = 0.01;
/// The rows whose quiet zones are clean must make up at least this share of
/// the bars' height, in one run through the scan line, when print covers the
/// rest.
const MIN_CLEAR_SHARE: u32 = 3;

/// Follows the bars away from the scan line `p0 -> p1` in both directions.
///
/// The decoder's scan line is a row of the image, so on a tilted code it
/// crosses the bars at a slant, and lines above and below it run off the top
/// or bottom of the code after a short way. Once the first walk has shown how
/// far the bars lean, the symbol is measured again along its own axis: that
/// gives the true height and outline, and a strip whose rows each cross the
/// whole code.
pub fn linear_extent(img: &GrayImage, p0: Pt, p1: Pt, rules: Rules) -> Option<Extent> {
    let turns = if rules == Rules::Lenient { 2 } else { 0 };
    extent_along(img, p0, p1, rules, turns)
}

/// `turns` is how many more times the line may be turned onto the bars' axis:
/// the first turn is measured over the short band a slanted line can follow,
/// the second over the whole height, which settles what the first left.
fn extent_along(img: &GrayImage, p0: Pt, p1: Pt, rules: Rules, turns: u8) -> Option<Extent> {
    let (p0, p1, quiet) = refine_ends(img, p0, p1, rules)?;
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 8.0 {
        return None;
    }
    let u = (dx / len, dy / len);
    let n = (-u.1, u.0);
    // Sample spacing along the scan line: one pixel, coarser for huge codes.
    let spacing = (len * 1.3 / 2048.0).max(1.0);
    // The strip keeps a margin each side wide enough to hold the quiet zone.
    let margin = (len * 0.12).max(12.0).max(quiet + 3.0 * spacing).ceil();
    let total = len + 2.0 * margin;
    let count = (total / spacing).ceil() as usize;
    let pad = (margin / spacing).floor() as usize;
    if pad < 4 || count <= 2 * pad + 8 {
        return None;
    }

    let line = |offset: f32, out: &mut Vec<f32>| -> bool {
        out.clear();
        let cx = p0.0 + u.0 * (len / 2.0) + n.0 * offset;
        let cy = p0.1 + u.1 * (len / 2.0) + n.1 * offset;
        if !inside(img, cx, cy) {
            return false;
        }
        for i in 0..count {
            let t = i as f32 * spacing - margin;
            out.push(sample(
                img,
                p0.0 + u.0 * t + n.0 * offset,
                p0.1 + u.1 * t + n.1 * offset,
            ));
        }
        true
    };

    let mut reference = Vec::with_capacity(count);
    if !line(0.0, &mut reference) {
        return None;
    }
    let (ref_bits, ref_contrast) = binarize(&reference[pad..count - pad]);
    if ref_contrast < 24.0 {
        return None;
    }
    let ref_mid = reference[pad..count - pad]
        .iter()
        .copied()
        .fold(f32::MAX, f32::min)
        + ref_contrast / 2.0;

    // One pixel at a time, so the measured height is not short by a step.
    let step = (len / 1500.0).max(1.0);
    let max_offset = len * 3.0;
    let max_drift = pad as i32 - 2;
    let mut scratch = Vec::with_capacity(count);
    let mut walk = |dir: f32| -> Walk {
        let mut good = Walk {
            offset: 0.0,
            drift: 0,
            clipped: false,
        };
        let mut drift = 0i32;
        let mut misses = 0u32;
        let mut k = 1.0f32;
        loop {
            let offset = dir * k * step;
            if offset.abs() > max_offset {
                break;
            }
            if !line(offset, &mut scratch) {
                good.clipped = misses == 0;
                break;
            }
            let mut best: Option<(f32, i32)> = None;
            for s in [drift, drift - 1, drift + 1] {
                if s.abs() > max_drift {
                    continue;
                }
                let lo = (pad as i32 + s) as usize;
                let window = &scratch[lo..lo + ref_bits.len()];
                let (bits, contrast) = binarize(window);
                if contrast < ref_contrast * 0.4 {
                    continue;
                }
                let wrong = bits.iter().zip(&ref_bits).filter(|(a, b)| a != b).count();
                let frac = wrong as f32 / ref_bits.len() as f32;
                if best.is_none_or(|(b, _)| frac < b) {
                    best = Some((frac, s));
                }
            }
            match best {
                Some((frac, s)) if frac <= MAX_MISMATCH => {
                    drift = s;
                    misses = 0;
                    good = Walk {
                        offset,
                        drift,
                        clipped: false,
                    };
                }
                _ => {
                    misses += 1;
                    if misses > MAX_MISSES {
                        break;
                    }
                }
            }
            k += 1.0;
        }
        good
    };

    let up = walk(-1.0);
    let down = walk(1.0);
    let height = down.offset - up.offset;
    if height < MIN_HEIGHT {
        return None;
    }

    if turns > 0 {
        // How far the bars shift along the line per pixel across it.
        let slant = (down.drift - up.drift) as f32 * spacing / height;
        if slant.abs() > MIN_SLANT {
            // The bars run along n + slant * u; the code's axis is square to
            // that. Pivot on the middle of what was walked.
            let mid = (up.offset + down.offset) / 2.0;
            let lean = (up.drift + down.drift) as f32 * spacing / 2.0;
            let c = (
                p0.0 + u.0 * (len / 2.0 + lean) + n.0 * mid,
                p0.1 + u.1 * (len / 2.0 + lean) + n.1 * mid,
            );
            let (ax, ay) = (u.0 - slant * n.0, u.1 - slant * n.1);
            let norm = (ax * ax + ay * ay).sqrt();
            let half = len / 2.0;
            let a = (ax / norm * half, ay / norm * half);
            let turned = extent_along(
                img,
                (c.0 - a.0, c.1 - a.1),
                (c.0 + a.0, c.1 + a.1),
                rules,
                turns - 1,
            );
            if turned.is_some() {
                return turned;
            }
            // The turned line found no symbol; what the level one shows
            // still gets the checks below.
        }
    }

    let corner = |t: f32, w: &Walk| -> Pt {
        let along = t + w.drift as f32 * spacing;
        (
            p0.0 + u.0 * along + n.0 * w.offset,
            p0.1 + u.1 * along + n.1 * w.offset,
        )
    };
    // Reported outline: the bars themselves, plus the half pixel the
    // threshold crossing sits inside them.
    let quad = [
        corner(-1.5, &up),
        corner(len + 1.5, &up),
        corner(len + 1.5, &down),
        corner(-1.5, &down),
    ];
    let edge = margin * 0.5;
    let paint = [
        corner(-edge, &up),
        corner(len + edge, &up),
        corner(len + edge, &down),
        corner(-edge, &down),
    ];

    // One row per pixel of height (at most 256), each following the drift so
    // tilted bars come out vertical: (offset across the line, shift along it).
    let rows = (height.floor() as u32 + 1).min(256);
    let row_step = height / (rows.max(2) - 1) as f32;
    let row_at = |r: u32| -> (f32, f32) {
        let offset = up.offset + r as f32 * row_step;
        let drift = if offset < 0.0 {
            up.drift as f32 * (offset / up.offset.min(-f32::EPSILON))
        } else {
            down.drift as f32 * (offset / down.offset.max(f32::EPSILON))
        };
        (offset, drift)
    };

    // The quiet zones must hold over the height of the bars, not just on the
    // decoder's scan line. A line that cuts across part of a bigger symbol (a
    // diagonal code, or one clipped by a crop) has light at both ends too,
    // but on the lines above and below it the neighbouring bars run straight
    // through that "quiet zone". Samples off the image do not count as quiet
    // either.
    let zone = (quiet / spacing).floor() as i32;
    let start_i = (margin / spacing).round() as i32;
    let end_i = ((len + margin) / spacing).round() as i32;
    let clean: Vec<bool> = (0..rows)
        .map(|r| {
            let (offset, drift) = row_at(r);
            (start_i - zone..start_i - 1)
                .chain(end_i + 2..=end_i + zone)
                .all(|i| {
                    let t = (i as f32 + drift) * spacing - margin;
                    let x = p0.0 + u.0 * t + n.0 * offset;
                    let y = p0.1 + u.1 * t + n.1 * offset;
                    inside(img, x, y) && sample(img, x, y) >= ref_mid
                })
        })
        .collect();
    let noisy_rows = clean.iter().filter(|c| !**c).count() as u32;
    // Nearly all rows clean: the whole height is used. Otherwise print may
    // lie over the top or bottom of the bars and past their ends (a label
    // with text set tight around the code). Then the rows used are the one
    // clean run through the scan line, and it has to be a real share of the
    // height: beside a bigger symbol's bars only a sliver stays clean.
    let (first_row, last_row) = if noisy_rows * 10 <= rows {
        (0, rows - 1)
    } else if rules == Rules::Strict {
        return None;
    } else {
        let here = ((-up.offset / row_step).round() as u32).min(rows - 1);
        if !clean[here as usize] {
            return None;
        }
        let mut lo = here;
        while lo > 0 && clean[lo as usize - 1] {
            lo -= 1;
        }
        let mut hi = here;
        while hi + 1 < rows && clean[hi as usize + 1] {
            hi += 1;
        }
        let run = hi - lo + 1;
        if run * MIN_CLEAR_SHARE < rows || (run as f32) * row_step < MIN_HEIGHT {
            return None;
        }
        (lo, hi)
    };

    // The upright strip the cross-check decodes: the rows chosen above.
    let strip_rows = last_row - first_row + 1;
    let mut strip = GrayImage::new(count as u32, strip_rows);
    for r in 0..strip_rows {
        let (offset, drift) = row_at(first_row + r);
        for i in 0..count {
            let t = (i as f32 + drift) * spacing - margin;
            let v = sample(
                img,
                p0.0 + u.0 * t + n.0 * offset,
                p0.1 + u.1 * t + n.1 * offset,
            );
            strip.put_pixel(i as u32, r, image::Luma([v.round() as u8]));
        }
    }
    let rows = strip_rows;

    // Bars between the quiet zones, counted on three lines of the strip.
    let first = pad.saturating_sub(2);
    let last = (((len + margin) / spacing).ceil() as usize + 2).min(count - 1);
    let mut counts: Vec<usize> = [rows / 4, rows / 2, rows * 3 / 4]
        .into_iter()
        .map(|r| {
            let row: Vec<f32> = (first..=last)
                .map(|i| f32::from(strip.get_pixel(i as u32, r).0[0]))
                .collect();
            let (bits, _) = binarize(&row);
            let mut bars = usize::from(bits[0]);
            for pair in bits.windows(2) {
                if pair[1] && !pair[0] {
                    bars += 1;
                }
            }
            bars
        })
        .collect();
    counts.sort_unstable();
    let bars = counts[1];

    Some(Extent {
        quad,
        paint,
        strip,
        bars,
        clipped: up.clipped || down.clipped,
        cols: (first, last),
    })
}

/// Finds where the symbol really starts and ends along the decoder's scan
/// line, from the image alone.
///
/// The decoder's two points only fix the line and a spot on the symbol. What
/// they mark differs per symbology, and rxing 0.9.4 gets them wrong in places
/// (Code 39 reports a right-hand point mid-symbol, and two points a few pixels
/// apart when it read the row reversed). So: take the whole line across the
/// image, start from the points' midpoint and grow outward until a quiet zone
/// on each side.
fn refine_ends(img: &GrayImage, p0: Pt, p1: Pt, rules: Rules) -> Option<(Pt, Pt, f32)> {
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = (dx * dx + dy * dy).sqrt();
    // Coincident points carry no direction; the decoder scans rows.
    let u = if len < 1.0 {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    };
    let centre = ((p0.0 + p1.0) / 2.0, (p0.1 + p1.1) / 2.0);
    if !inside(img, centre.0, centre.1) {
        return None;
    }
    let at = |t: f32| (centre.0 + u.0 * t, centre.1 + u.1 * t);
    // The line's span inside the image, in whole pixels either side of centre.
    let reach = |dir: f32| -> i32 {
        let mut t = 0;
        loop {
            let (x, y) = at((t + 1) as f32 * dir);
            if !inside(img, x, y) || t >= 8192 {
                return t;
            }
            t += 1;
        }
    };
    let (back, fwd) = (reach(-1.0), reach(1.0));
    let samples: Vec<f32> = (-back..=fwd)
        .map(|t| {
            let (x, y) = at(t as f32);
            sample(img, x, y)
        })
        .collect();
    let origin = back as usize;

    // Threshold from the neighbourhood of the points.
    let half = ((len / 2.0).ceil() as usize).max(48);
    let lo_i = origin.saturating_sub(half);
    let hi_i = (origin + half).min(samples.len() - 1);
    let (_, contrast) = binarize(&samples[lo_i..=hi_i]);
    if contrast < 24.0 {
        return None;
    }
    let floor = samples[lo_i..=hi_i]
        .iter()
        .copied()
        .fold(f32::MAX, f32::min);
    let mid = floor + contrast / 2.0;

    // Runs of dark/light along the whole line: (is_dark, start, length).
    let mut runs: Vec<(bool, usize, usize)> = Vec::new();
    for (i, &v) in samples.iter().enumerate() {
        let dark = v < mid;
        match runs.last_mut() {
            Some(r) if r.0 == dark => r.2 += 1,
            _ => runs.push((dark, i, 1)),
        }
    }
    let here = runs
        .iter()
        .position(|r| origin >= r.1 && origin < r.1 + r.2)?;

    // Grow from the run under the centre. A light run of six typical element
    // widths is quiet zone (the widest element in any supported 1D symbology
    // is four modules). The typical width is re-estimated as the span grows.
    let (mut first, mut last) = (here, here);
    let mut quiet = 8;
    for _ in 0..6 {
        quiet = match rules {
            Rules::Lenient => quiet_zone(&runs[first..=last]),
            Rules::Strict => {
                let mut widths: Vec<usize> = runs[first..=last].iter().map(|r| r.2).collect();
                widths.sort_unstable();
                (widths[widths.len() / 2] * 6).max(8)
            }
        };
        let (was_first, was_last) = (first, last);
        while first > 0 && (runs[first - 1].0 || runs[first - 1].2 < quiet) {
            first -= 1;
        }
        while last + 1 < runs.len() && (runs[last + 1].0 || runs[last + 1].2 < quiet) {
            last += 1;
        }
        if (first, last) == (was_first, was_last) {
            break;
        }
    }
    // Trim to the outermost dark runs.
    while first < last && !runs[first].0 {
        first += 1;
    }
    while last > first && !runs[last].0 {
        last -= 1;
    }
    if !runs[first].0 || last - first < 8 {
        return None;
    }
    // Both ends must be a real quiet zone inside the image. A symbol that runs
    // off the edge (of the frame, or of a crop) ends there without one, and
    // what is left of it can parse as something else.
    let quiet_before = first > 0 && !runs[first - 1].0 && runs[first - 1].2 >= quiet;
    let quiet_after = last + 1 < runs.len() && !runs[last + 1].0 && runs[last + 1].2 >= quiet;
    if !quiet_before || !quiet_after {
        return None;
    }
    let start = runs[first].1 as f32 - origin as f32;
    let end = (runs[last].1 + runs[last].2 - 1) as f32 - origin as f32;
    Some((at(start), at(end), quiet as f32))
}

/// The light run that counts as a quiet zone for a span of runs under
/// [`Rules::Lenient`]: six narrow elements. The widest element inside any supported 1D symbology is four
/// modules, so six cannot be a space within the code.
///
/// The narrow element is the lower quartile of the run widths, taken for bars
/// and spaces apart and averaged: blur and ink spread fatten one and thin the
/// other by the same amount, and the average cancels it. (The median run is
/// not the narrow one: in Code 128 it is about two modules, which asked for a
/// quiet zone of twelve and refused labels printed to the standard's ten.)
fn quiet_zone(span: &[(bool, usize, usize)]) -> usize {
    let quartile = |dark: bool| -> Option<f32> {
        let mut w: Vec<usize> = span.iter().filter(|r| r.0 == dark).map(|r| r.2).collect();
        if w.is_empty() {
            return None;
        }
        w.sort_unstable();
        Some(w[w.len() / 4] as f32)
    };
    let narrow = match (quartile(true), quartile(false)) {
        (Some(d), Some(l)) => (d + l) / 2.0,
        (Some(v), None) | (None, Some(v)) => v,
        (None, None) => 1.0,
    };
    ((narrow * 6.0).round() as usize).max(8)
}

/// Thresholds a scan line at the midpoint of its range. Returns the bits and
/// the range.
fn binarize(samples: &[f32]) -> (Vec<bool>, f32) {
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for &v in samples {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let mid = (lo + hi) / 2.0;
    (samples.iter().map(|&v| v < mid).collect(), hi - lo)
}
