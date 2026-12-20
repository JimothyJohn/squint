//! Scan records (schema v1) and the append-only JSONL log.

use std::fs::{self, OpenOptions};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

use anyhow::{Context, Result};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{GrayImage, ImageEncoder, RgbImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use squint_core::{DecodeOptions, Detection, GrayFrame, Mode, Symbol, Variant};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub const SCHEMA: u32 = 1;

/// One scan. `image_sha256` is the SHA-256 of the image file's bytes: the PNG
/// written to `image_path` for camera scans, the input file for `squint file`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRecord {
    pub schema: u32,
    pub scan_id: String,
    pub timestamp: String,
    pub station_id: String,
    pub image_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    pub image_size: [u32; 2],
    pub decode_ms: u64,
    pub symbols: Vec<Symbol>,
}

pub fn station_id() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn encode_png(image: &RgbImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgb8,
        )
        .context("encoding PNG")?;
    Ok(out.into_inner())
}

/// Runs the given passes on separate threads, results in the order given.
fn run_passes(
    frame: GrayFrame<'_>,
    passes: &[Variant],
    opts: &DecodeOptions,
) -> Vec<Vec<Detection>> {
    thread::scope(|scope| {
        let handles: Vec<_> = passes
            .iter()
            .map(|&v| scope.spawn(move || squint_core::decode_variant(frame, v, opts)))
            .collect();
        handles
            .into_iter()
            // A panicking pass contributes nothing rather than taking the
            // scan down.
            .map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

/// Decodes a grayscale image, running the passes on separate threads.
/// Returns the symbols and the wall-clock decode time in milliseconds.
///
/// `Mode::Fallback` does what the core's own `decode` does (the primary
/// passes, then the rest only if those found nothing), but each stage in
/// parallel: one after another, a full-resolution frame with nothing readable
/// in view takes seconds, and that is the live view's usual case.
pub fn decode_gray(gray: &GrayImage, mode: Mode) -> (Vec<Symbol>, u64) {
    let started = Instant::now();
    let opts = DecodeOptions {
        mode,
        ..DecodeOptions::default()
    };
    let Ok(frame) = GrayFrame::new(gray.as_raw(), gray.width(), gray.height()) else {
        return (Vec::new(), 0);
    };
    let passes = match mode {
        Mode::Exhaustive => run_passes(frame, &Variant::ALL, &opts),
        Mode::Fallback => {
            let mut found = run_passes(frame, &Variant::PRIMARY, &opts);
            // A read that only disputes its place is not a result.
            if found.iter().flatten().all(|d| d.disputes_only) {
                let rest: Vec<Variant> = Variant::ALL
                    .into_iter()
                    .filter(|v| !Variant::PRIMARY.contains(v))
                    .collect();
                found.extend(run_passes(frame, &rest, &opts));
            }
            found
        }
    };
    (
        squint_core::merge(passes),
        started.elapsed().as_millis() as u64,
    )
}

pub fn to_gray(image: &RgbImage) -> GrayImage {
    image::imageops::grayscale(image)
}

fn new_record(
    image_sha256: String,
    image_path: Option<String>,
    image_size: [u32; 2],
    decode_ms: u64,
    symbols: Vec<Symbol>,
) -> Result<ScanRecord> {
    Ok(ScanRecord {
        schema: SCHEMA,
        scan_id: uuid::Uuid::now_v7().to_string(),
        timestamp: OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .context("formatting timestamp")?,
        station_id: station_id(),
        image_sha256,
        image_path,
        image_size,
        decode_ms,
        symbols,
    })
}

/// Decodes a captured frame into a record. When `save_dir` is given the frame
/// is written there as `<scan_id>.png`.
pub fn scan_frame(image: &RgbImage, save_dir: Option<&Path>) -> Result<ScanRecord> {
    let (symbols, decode_ms) = decode_gray(&to_gray(image), Mode::Exhaustive);
    record_frame(image, save_dir, symbols, decode_ms)
}

/// Builds a record for a frame whose symbols are already known.
pub fn record_frame(
    image: &RgbImage,
    save_dir: Option<&Path>,
    symbols: Vec<Symbol>,
    decode_ms: u64,
) -> Result<ScanRecord> {
    let png = encode_png(image)?;
    let mut record = new_record(
        sha256_hex(&png),
        None,
        [image.width(), image.height()],
        decode_ms,
        symbols,
    )?;
    if let Some(dir) = save_dir {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = dir.join(format!("{}.png", record.scan_id));
        fs::write(&path, &png).with_context(|| format!("writing {}", path.display()))?;
        record.image_path = Some(path.to_string_lossy().into_owned());
    }
    Ok(record)
}

/// Decodes an image file into a record.
pub fn scan_file(path: &Path) -> Result<(ScanRecord, GrayImage)> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let gray = image::load_from_memory(&bytes)
        .with_context(|| format!("decoding {}", path.display()))?
        .to_luma8();
    let (symbols, decode_ms) = decode_gray(&gray, Mode::Exhaustive);
    let record = new_record(
        sha256_hex(&bytes),
        Some(path.to_string_lossy().into_owned()),
        [gray.width(), gray.height()],
        decode_ms,
        symbols,
    )?;
    Ok((record, gray))
}

/// Appends one record as a single line. The line is written with one `write`
/// call on an `O_APPEND` handle so concurrent writers do not interleave.
pub fn append(log: &Path, record: &ScanRecord) -> Result<()> {
    if let Some(parent) = log.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let mut line = serde_json::to_string(record).context("serializing record")?;
    line.push('\n');
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .with_context(|| format!("appending to {}", log.display()))
}

/// The last `n` records in the log, oldest first. Unparseable lines are
/// skipped.
pub fn tail(log: &Path, n: usize) -> Vec<ScanRecord> {
    let Ok(text) = fs::read_to_string(log) else {
        return Vec::new();
    };
    let mut records: Vec<ScanRecord> = text
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str(l).ok())
        .take(n)
        .collect();
    records.reverse();
    records
}

pub fn default_images_dir(log: &Path) -> PathBuf {
    log.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("frames"), |p| p.join("frames"))
}
