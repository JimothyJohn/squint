//! Small 2D geometry helpers: affine maps, bilinear sampling, rectangles.

use image::GrayImage;

pub type Pt = (f32, f32);

/// Affine map `(x, y) -> (a*x + b*y + c, d*x + e*y + f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 0.0,
        e: 1.0,
        f: 0.0,
    };

    /// Maps pixel centres of an image shrunk by `factor` back to the original.
    pub fn upscale(factor: f32) -> Self {
        let off = (factor - 1.0) / 2.0;
        Self {
            a: factor,
            b: 0.0,
            c: off,
            d: 0.0,
            e: factor,
            f: off,
        }
    }

    /// This map followed by a shift of `(dx, dy)`.
    pub fn then_translate(mut self, dx: f32, dy: f32) -> Self {
        self.c += dx;
        self.f += dy;
        self
    }

    pub fn apply(&self, p: Pt) -> Pt {
        (
            self.a * p.0 + self.b * p.1 + self.c,
            self.d * p.0 + self.e * p.1 + self.f,
        )
    }
}

/// Bilinear sample with edge clamping.
pub fn sample(img: &GrayImage, x: f32, y: f32) -> f32 {
    let (w, h) = img.dimensions();
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let raw = img.as_raw();
    let at = |xx: u32, yy: u32| f32::from(raw[(yy * w + xx) as usize]);
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bot = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    top * (1.0 - fy) + bot * fy
}

pub fn inside(img: &GrayImage, x: f32, y: f32) -> bool {
    x >= 0.0 && y >= 0.0 && x <= (img.width() - 1) as f32 && y <= (img.height() - 1) as f32
}

/// Rotates `img` by `degrees` onto a canvas large enough to hold all of it.
/// Uncovered corners are filled with `fill`. Returns the rotated image and the
/// map from its coordinates back to `img`.
pub fn rotate_expand(img: &GrayImage, degrees: f32, fill: u8) -> (GrayImage, Affine) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let nw = (w * cos.abs() + h * sin.abs()).ceil().max(1.0);
    let nh = (w * sin.abs() + h * cos.abs()).ceil().max(1.0);
    let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
    let (ncx, ncy) = ((nw - 1.0) / 2.0, (nh - 1.0) / 2.0);
    // out -> src: rotate about the centres.
    let back = Affine {
        a: cos,
        b: sin,
        c: cx - cos * ncx - sin * ncy,
        d: -sin,
        e: cos,
        f: cy + sin * ncx - cos * ncy,
    };
    let mut out = GrayImage::new(nw as u32, nh as u32);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (sx, sy) = back.apply((x as f32, y as f32));
        px.0[0] = if inside(img, sx, sy) {
            sample(img, sx, sy).round() as u8
        } else {
            fill
        };
    }
    (out, back)
}

/// Axis-aligned rectangle in pixel coordinates, `x1`/`y1` exclusive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Rect {
    pub fn bounding(points: &[Pt]) -> Option<Self> {
        let first = points.first()?;
        let mut r = Rect {
            x0: first.0,
            y0: first.1,
            x1: first.0,
            y1: first.1,
        };
        for p in &points[1..] {
            r.x0 = r.x0.min(p.0);
            r.y0 = r.y0.min(p.1);
            r.x1 = r.x1.max(p.0);
            r.y1 = r.y1.max(p.1);
        }
        Some(r)
    }

    /// Clamps to an image and rounds outward to `[x, y, w, h]`.
    pub fn to_bbox(self, width: u32, height: u32) -> [u32; 4] {
        let x0 = self.x0.floor().clamp(0.0, (width - 1) as f32) as u32;
        let y0 = self.y0.floor().clamp(0.0, (height - 1) as f32) as u32;
        let x1 = (self.x1.ceil().max(0.0) as u32).clamp(x0 + 1, width);
        let y1 = (self.y1.ceil().max(0.0) as u32).clamp(y0 + 1, height);
        [x0, y0, x1 - x0, y1 - y0]
    }
}

pub fn quad_centre(q: &[Pt; 4]) -> Pt {
    (
        q.iter().map(|p| p.0).sum::<f32>() / 4.0,
        q.iter().map(|p| p.1).sum::<f32>() / 4.0,
    )
}

/// Whether `p` lies inside the convex quadrilateral `q` (corners in order,
/// either winding).
pub fn quad_contains(q: &[Pt; 4], p: Pt) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if cross == 0.0 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}
