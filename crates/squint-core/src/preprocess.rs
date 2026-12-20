//! Preprocessing passes. Each pass produces an image to decode and the affine
//! map from that image's coordinates back to the original frame.

use image::{imageops, GrayImage};

use crate::geom::{rotate_expand, Affine};

/// A preprocessing pass. The name is recorded on every symbol so the passes
/// that actually earn their keep can be identified (and the rest dropped on the
/// ESP32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    /// The frame as captured.
    Raw,
    /// Percentile contrast stretch.
    Contrast,
    /// Contrast stretch, then box downscale by 2 / 3 / 4. High-magnification
    /// 1D codes often only decode once the bars are a few pixels wide.
    Down2,
    Down3,
    Down4,
    /// Unsharp mask on the stretched image.
    Sharpen,
    /// Local adaptive threshold (uneven lighting, low contrast print).
    Threshold,
    /// Inverted polarity (light-on-dark marks, e.g. laser etch).
    Invert,
    /// Rotated 45° either way, for 1D codes lying on a diagonal. The decoder
    /// already handles 0° and 90°. The corners the rotation uncovers are
    /// filled black, never white: white would pass for a quiet zone beside a
    /// symbol the crop cut through.
    Rot45,
    Rot135,
    /// Turned level: the image is rotated by its own measured tilt, for codes
    /// lying a few degrees to some tens of degrees off the axes, which the
    /// decoder does not follow and no fixed rotation is near. Skipped when
    /// the image is already level or has no dominant direction. Fill is
    /// black, as for the fixed rotations.
    Deskew,
}

impl Variant {
    /// Every pass, cheapest and most trusted first. Order matters: when two
    /// passes find the same symbol, the earlier one is credited.
    pub const ALL: [Variant; 11] = [
        Variant::Raw,
        Variant::Contrast,
        Variant::Down2,
        Variant::Down3,
        Variant::Down4,
        Variant::Sharpen,
        Variant::Threshold,
        Variant::Invert,
        Variant::Rot45,
        Variant::Rot135,
        Variant::Deskew,
    ];

    /// The passes that always run in [`crate::Mode::Fallback`].
    pub const PRIMARY: [Variant; 2] = [Variant::Raw, Variant::Contrast];

    pub fn name(self) -> &'static str {
        match self {
            Variant::Raw => "raw",
            Variant::Contrast => "contrast",
            Variant::Down2 => "down2",
            Variant::Down3 => "down3",
            Variant::Down4 => "down4",
            Variant::Sharpen => "sharpen",
            Variant::Threshold => "threshold",
            Variant::Invert => "invert",
            Variant::Rot45 => "rot45",
            Variant::Rot135 => "rot135",
            Variant::Deskew => "deskew",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// Builds the image for this pass. Returns `None` when the pass makes no
    /// sense for this frame (e.g. downscaling something already tiny).
    pub(crate) fn prepare(self, src: &GrayImage) -> Option<(GrayImage, Affine)> {
        match self {
            Variant::Raw => Some((src.clone(), Affine::IDENTITY)),
            Variant::Contrast => Some((stretch(src), Affine::IDENTITY)),
            Variant::Down2 => downscale(&stretch(src), 2),
            Variant::Down3 => downscale(&stretch(src), 3),
            Variant::Down4 => downscale(&stretch(src), 4),
            Variant::Sharpen => {
                Some((imageops::unsharpen(&stretch(src), 2.0, 2), Affine::IDENTITY))
            }
            Variant::Threshold => {
                let radius = (src.width().min(src.height()) / 16).clamp(8, 64);
                Some((
                    imageproc::contrast::adaptive_threshold(src, radius, 8),
                    Affine::IDENTITY,
                ))
            }
            Variant::Invert => {
                let mut img = stretch(src);
                imageops::invert(&mut img);
                Some((img, Affine::IDENTITY))
            }
            Variant::Rot45 => Some(rotate_expand(&stretch(src), 45.0, 0)),
            Variant::Rot135 => Some(rotate_expand(&stretch(src), 135.0, 0)),
            Variant::Deskew => {
                let tilt = tilt_degrees(src)?;
                if tilt.abs() < MIN_TILT {
                    return None;
                }
                Some(rotate_expand(&stretch(src), -tilt, 0))
            }
        }
    }
}

/// Below this many degrees the decoder copes by itself and `raw` has it.
const MIN_TILT: f32 = 2.0;
/// How much of the edge energy must share one direction (mod 90 degrees) for
/// the tilt to mean anything. Noise and round shapes score near zero.
const MIN_COHERENCE: f64 = 0.25;

/// The tilt of the image's edges from the axes, in degrees within (-45, 45].
///
/// Bars, module grids and lines of print all put their edges along two
/// perpendicular directions. Each pixel's gradient direction is taken four
/// times over, which folds those directions onto one, and summed weighted by
/// its strength; the angle of the sum, divided by four, is the tilt. `None`
/// when the image is too small or the edges agree on no direction.
pub(crate) fn tilt_degrees(src: &GrayImage) -> Option<f32> {
    let (w, h) = (src.width() as usize, src.height() as usize);
    if w < 16 || h < 16 {
        return None;
    }
    let raw = src.as_raw();
    // A thousand samples a side is plenty; bigger images are subsampled.
    let step = (w.max(h) / 1024).max(1);
    let (mut re, mut im, mut total) = (0f64, 0f64, 0f64);
    for y in (1..h - 1).step_by(step) {
        for x in (1..w - 1).step_by(step) {
            let gx = f64::from(raw[y * w + x + 1]) - f64::from(raw[y * w + x - 1]);
            let gy = f64::from(raw[(y + 1) * w + x]) - f64::from(raw[(y - 1) * w + x]);
            let m2 = gx * gx + gy * gy;
            // Sensor noise and soft shading carry no direction worth a vote.
            if m2 < 256.0 {
                continue;
            }
            // (gx + i gy)^4 / |g|^2: strength |g|^2, angle four times over.
            let (a, b) = (gx * gx - gy * gy, 2.0 * gx * gy);
            re += (a * a - b * b) / m2;
            im += 2.0 * a * b / m2;
            total += m2;
        }
    }
    if total == 0.0 || re.hypot(im) / total < MIN_COHERENCE {
        return None;
    }
    Some((im.atan2(re) / 4.0).to_degrees() as f32)
}

/// Linear stretch between the 1st and 99th percentile.
pub(crate) fn stretch(src: &GrayImage) -> GrayImage {
    let mut hist = [0u32; 256];
    for &v in src.as_raw() {
        hist[v as usize] += 1;
    }
    let total = src.as_raw().len() as u32;
    let cut = total / 100;
    let mut lo = 0usize;
    let mut acc = 0u32;
    while lo < 255 {
        acc += hist[lo];
        if acc > cut {
            break;
        }
        lo += 1;
    }
    let mut hi = 255usize;
    acc = 0;
    while hi > lo {
        acc += hist[hi];
        if acc > cut {
            break;
        }
        hi -= 1;
    }
    if hi <= lo {
        return src.clone();
    }
    let scale = 255.0 / (hi - lo) as f32;
    let mut lut = [0u8; 256];
    for (i, out) in lut.iter_mut().enumerate() {
        *out = ((i as f32 - lo as f32) * scale).clamp(0.0, 255.0).round() as u8;
    }
    let mut out = src.clone();
    for v in out.iter_mut() {
        *v = lut[*v as usize];
    }
    out
}

/// Box-filter downscale by an integer factor.
fn downscale(src: &GrayImage, factor: u32) -> Option<(GrayImage, Affine)> {
    let (w, h) = (src.width() / factor, src.height() / factor);
    if w < 64 || h < 64 {
        return None;
    }
    let raw = src.as_raw();
    let stride = src.width() as usize;
    let f = factor as usize;
    let area = (f * f) as u32;
    let mut out = GrayImage::new(w, h);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (sx, sy) = (x as usize * f, y as usize * f);
        let mut sum = 0u32;
        for dy in 0..f {
            let row = (sy + dy) * stride + sx;
            for v in &raw[row..row + f] {
                sum += u32::from(*v);
            }
        }
        px.0[0] = ((sum + area / 2) / area) as u8;
    }
    Some((out, Affine::upscale(factor as f32)))
}
