//! Region proposals: where in the frame something barcode-like might be.
//!
//! Decoding the whole frame at once misses symbols. Several of the decoder's
//! 2D detectors start their search at the image centre, so an Aztec or
//! DataMatrix code off to one side of a label is never found. Barcodes are
//! dense in edges, so pooling gradient energy over small blocks and grouping
//! the busy blocks gives candidate rectangles; each one is then decoded as its
//! own crop, with the symbol near the middle.
//!
//! This only proposes. A region with no barcode in it (text, a connector, a
//! heatsink) costs a little time and decodes to nothing.

use image::{GrayImage, Luma};
use imageproc::distance_transform::Norm;
use imageproc::morphology::dilate;
use imageproc::region_labelling::{connected_components, Connectivity};

/// Blocks are sized so the pooled map is about this long on its longer side.
const MAP_SIDE: u32 = 240;
/// Mean gradient per pixel below this is never barcode-like.
const MIN_ENERGY: u8 = 6;
const MAX_REGIONS: usize = 16;

/// A candidate rectangle in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Proposes regions, largest first. Empty for frames too small to be worth
/// splitting; the whole-frame pass covers those.
pub fn propose(img: &GrayImage) -> Vec<Region> {
    let (w, h) = img.dimensions();
    if w < 128 || h < 128 {
        return Vec::new();
    }
    let block = w.max(h).div_ceil(MAP_SIDE).max(2);
    let (mw, mh) = (w / block, h / block);
    if mw < 8 || mh < 8 {
        return Vec::new();
    }

    // Mean absolute gradient per block, taken at full resolution so bars
    // narrower than a block still count.
    let raw = img.as_raw();
    let stride = w as usize;
    let mut energy = GrayImage::new(mw, mh);
    for by in 0..mh {
        for bx in 0..mw {
            let mut sum = 0u32;
            for y in by * block..(by + 1) * block {
                let row = y as usize * stride;
                let below = (y + 1).min(h - 1) as usize * stride;
                for x in bx * block..(bx + 1) * block {
                    let here = i32::from(raw[row + x as usize]);
                    let right = i32::from(raw[row + (x + 1).min(w - 1) as usize]);
                    let down = i32::from(raw[below + x as usize]);
                    sum += (here - right).unsigned_abs() + (here - down).unsigned_abs();
                }
            }
            let mean = sum / (block * block);
            energy.put_pixel(bx, by, Luma([mean.min(255) as u8]));
        }
    }

    // Busy means well above the frame's own background texture (sensor noise,
    // paper grain): three times the median block. Otsu alone splits "strong"
    // from "weak" and loses low-contrast symbols, so it only ever lowers the
    // bar. A frame that is busy everywhere yields no regions and falls
    // through to the whole-frame passes.
    let mut sorted: Vec<u8> = energy.as_raw().clone();
    sorted.sort_unstable();
    let median = u32::from(sorted[sorted.len() / 2]);
    let above_background = (median * 3 + 3).min(255) as u8;
    let level = imageproc::contrast::otsu_level(&energy)
        .min(above_background)
        .max(MIN_ENERGY);
    let mut busy = GrayImage::new(mw, mh);
    for (src, dst) in energy.iter().zip(busy.iter_mut()) {
        *dst = if *src > level { 255 } else { 0 };
    }
    // Join the bars of one symbol (and its quiet-zone-separated parts).
    let busy = dilate(&busy, Norm::LInf, 2);
    let labels = connected_components(&busy, Connectivity::Eight, Luma([0u8]));

    // Bounding box per label, in map blocks: (x0, y0, x1, y1) inclusive.
    let mut boxes: Vec<Option<(u32, u32, u32, u32)>> = Vec::new();
    for (x, y, label) in labels.enumerate_pixels() {
        let id = label.0[0] as usize;
        if id == 0 {
            continue;
        }
        if boxes.len() <= id {
            boxes.resize(id + 1, None);
        }
        let b = boxes[id].get_or_insert((x, y, x, y));
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    }

    let mut regions: Vec<Region> = boxes
        .into_iter()
        .flatten()
        .filter_map(|(x0, y0, x1, y1)| {
            let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
            // The dilation alone makes a lone busy block 5x5: require more.
            if bw < 6 && bh < 6 {
                return None;
            }
            // Pad for quiet zones.
            let pad_x = bw / 6 + 2;
            let pad_y = bh / 6 + 2;
            let x = x0.saturating_sub(pad_x) * block;
            let y = y0.saturating_sub(pad_y) * block;
            let right = ((x1 + 1 + pad_x) * block).min(w);
            let bottom = ((y1 + 1 + pad_y) * block).min(h);
            Some(Region {
                x,
                y,
                w: right - x,
                h: bottom - y,
            })
        })
        .collect();
    regions.sort_by_key(|r| std::cmp::Reverse(u64::from(r.w) * u64::from(r.h)));
    regions.truncate(MAX_REGIONS);
    regions
}
