//! Portable barcode decode core.
//!
//! Takes an 8-bit grayscale buffer and returns every 1D and 2D symbol found in
//! it. No camera, filesystem, network or OS dependencies: this crate has to
//! build for `xtensa-esp32s3-espidf` as well as the host.
//!
//! Two rules shape the code:
//!
//! * **Exact or absent.** A missed read is acceptable, a wrong value is not.
//!   1D reads are re-decoded on independent scan bands before they are
//!   reported, and conflicting reads of one location are dropped.
//! * **Generic output.** A [`Symbol`] is a symbology name, the decoded text and
//!   where it was found. Nothing here interprets the text.

mod code128;
mod code93;
mod decode;
mod ean;
mod geom;
mod locate;
mod preprocess;
mod proof;
mod regions;

use serde::{Deserialize, Serialize};

pub use decode::{decode, decode_variant, merge, Detection};
pub use preprocess::Variant;

/// Errors from the decode entry points. "Nothing found" is not an error: it is
/// an empty result.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("image dimensions {width}x{height} do not match buffer length {len}")]
    DimensionMismatch { width: u32, height: u32, len: usize },
    #[error("image is empty")]
    Empty,
}

/// A borrowed 8-bit grayscale frame, row-major, one byte per pixel.
#[derive(Debug, Clone, Copy)]
pub struct GrayFrame<'a> {
    data: &'a [u8],
    width: u32,
    height: u32,
}

impl<'a> GrayFrame<'a> {
    pub fn new(data: &'a [u8], width: u32, height: u32) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            return Err(Error::Empty);
        }
        if (width as usize).checked_mul(height as usize) != Some(data.len()) {
            return Err(Error::DimensionMismatch {
                width,
                height,
                len: data.len(),
            });
        }
        Ok(Self {
            data,
            width,
            height,
        })
    }

    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

/// One decoded barcode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    /// Symbology name, e.g. `Code128`, `DataMatrix`, `QR`.
    pub symbology: String,
    /// Decoded text, exactly as the decoder returned it.
    pub text: String,
    /// `[x, y, w, h]` in pixels of the frame that was passed in.
    pub bbox: [u32; 4],
    /// Which preprocessing pass found it (see [`Variant::name`]).
    pub variant: String,
}

/// How much work [`decode`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Run the cheap passes (`raw`, `contrast`); run the rest only if those
    /// found nothing. For live view.
    Fallback,
    /// Run every pass and merge. Finds the codes a single pass misses; this is
    /// what a recorded scan uses.
    #[default]
    Exhaustive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeOptions {
    pub mode: Mode,
    /// Upper bound on symbols reported per pass, to bound the work on a
    /// pathological frame. Anything past it is silently not reported.
    pub max_symbols: usize,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            max_symbols: 64,
        }
    }
}
