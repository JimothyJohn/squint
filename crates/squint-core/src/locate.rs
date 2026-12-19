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

pub struct Extent {
    /// Corners in image coordinates: start/top, end/top, end/bottom, start/bottom.
    pub quad: [Pt; 4],
    /// The symbol resampled upright: scan direction along x, quiet zones kept.
    pub strip: GrayImage,
}

struct Walk {
    /// Offset across the scan line where the bars stop.
    offset: f32,
    /// Shift along the scan line at that offset, in samples (tilted codes).
    drift: i32,
}

/// Follows the bars away from the scan line `p0 -> p1` in both directions.
pub fn linear_extent(img: &GrayImage, p0: Pt, p1: Pt) -> Option<Extent> {
    let (p0, p1) = refine_ends(img, p0, p1)?;
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 8.0 {
        return None;
    }
    let u = (dx / len, dy / len);
    let n = (-u.1, u.0);
    let margin = (len * 0.12).max(12.0).ceil();
    let total = len + 2.0 * margin;
    // Sample spacing along the scan line: one pixel, coarser for huge codes.
    let spacing = (total / 2048.0).max(1.0);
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

    let step = (len / 200.0).max(1.0);
    let max_offset = len * 3.0;
    let max_drift = pad as i32 - 2;
    let mut scratch = Vec::with_capacity(count);
    let mut walk = |dir: f32| -> Walk {
        let mut good = Walk {
            offset: 0.0,
            drift: 0,
        };
        let mut drift = 0i32;
        let mut misses = 0u32;
        let mut k = 1.0f32;
        loop {
            let offset = dir * k * step;
            if offset.abs() > max_offset || !line(offset, &mut scratch) {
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
                    good = Walk { offset, drift };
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

    let corner = |t: f32, w: &Walk| -> Pt {
        let along = t + w.drift as f32 * spacing;
        (
            p0.0 + u.0 * along + n.0 * w.offset,
            p0.1 + u.1 * along + n.1 * w.offset,
        )
    };
    let edge = margin * 0.5;
    let quad = [
        corner(-edge, &up),
        corner(len + edge, &up),
        corner(len + edge, &down),
        corner(-edge, &down),
    ];

    // Upright strip, following the drift so tilted bars come out vertical.
    let rows = (height.floor() as u32 + 1).min(256);
    let row_step = height / (rows.max(2) - 1) as f32;
    let mut strip = GrayImage::new(count as u32, rows);
    for r in 0..rows {
        let offset = up.offset + r as f32 * row_step;
        let drift = if offset < 0.0 {
            up.drift as f32 * (offset / up.offset.min(-f32::EPSILON))
        } else {
            down.drift as f32 * (offset / down.offset.max(f32::EPSILON))
        };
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

    Some(Extent { quad, strip })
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
fn refine_ends(img: &GrayImage, p0: Pt, p1: Pt) -> Option<(Pt, Pt)> {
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
    for _ in 0..6 {
        let mut widths: Vec<usize> = runs[first..=last].iter().map(|r| r.2).collect();
        widths.sort_unstable();
        let quiet = (widths[widths.len() / 2] * 6).max(8);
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
    let start = runs[first].1 as f32 - origin as f32;
    let end = (runs[last].1 + runs[last].2 - 1) as f32 - origin as f32;
    Some((at(start), at(end)))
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
