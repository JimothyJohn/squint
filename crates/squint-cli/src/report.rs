//! `squint file --report`: hit rates and timing over a set of stored images,
//! so a preprocessing change can be judged by numbers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use serde::Deserialize;
use squint_core::{DecodeOptions, GrayFrame, Symbol, Variant};

/// Hand-verified truth for one image: `fixtures/expected/<image stem>.json`.
#[derive(Debug, Deserialize)]
pub struct Expected {
    pub symbols: Vec<ExpectedSymbol>,
}

#[derive(Debug, Deserialize, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExpectedSymbol {
    pub symbology: String,
    pub text: String,
}

#[derive(Default)]
struct Tally {
    expected: usize,
    hit: usize,
    wrong: usize,
    unverified: usize,
}

#[derive(Default)]
struct PassTally {
    found: usize,
    hit: usize,
    wrong: usize,
    ms: u128,
}

/// Where the expected file for `image` lives: `dir` if given, otherwise an
/// `expected/` directory beside the image's own directory.
pub fn expected_path(image: &Path, dir: Option<&Path>) -> Option<PathBuf> {
    let stem = image.file_stem()?;
    let dir = match dir {
        Some(d) => d.to_path_buf(),
        None => image.parent()?.parent()?.join("expected"),
    };
    Some(dir.join(stem).with_extension("json"))
}

fn load_expected(image: &Path, dir: Option<&Path>) -> Result<Option<Expected>> {
    let Some(path) = expected_path(image, dir) else {
        return Ok(None);
    };
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let expected =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(Some(expected))
}

/// Matches found symbols against expected ones as multisets of
/// (symbology, text). Returns (hits, wrong) as lists.
fn score(found: &[Symbol], expected: &[ExpectedSymbol]) -> (Vec<ExpectedSymbol>, Vec<Symbol>) {
    let mut remaining = expected.to_vec();
    let mut hits = Vec::new();
    let mut wrong = Vec::new();
    for s in found {
        match remaining
            .iter()
            .position(|e| e.symbology == s.symbology && e.text == s.text)
        {
            Some(i) => hits.push(remaining.remove(i)),
            None => wrong.push(s.clone()),
        }
    }
    (hits, wrong)
}

/// Prints the report. Returns `false` if any decoded value contradicts an
/// expected file (a wrong value, or a symbol that should not be there).
pub fn run(images: &[PathBuf], expected_dir: Option<&Path>) -> Result<bool> {
    let opts = DecodeOptions::default();
    let mut by_symbology: BTreeMap<String, Tally> = BTreeMap::new();
    let mut by_pass: Vec<PassTally> = Variant::ALL.iter().map(|_| PassTally::default()).collect();
    let mut total_ms = 0u128;
    let mut clean = true;
    let mut verified = 0usize;

    println!(
        "{:<40} {:>9} {:>6} {:>6} {:>6} {:>8}",
        "image", "expected", "hit", "miss", "wrong", "ms"
    );
    for path in images {
        let gray = image::open(path)
            .with_context(|| format!("reading {}", path.display()))?
            .to_luma8();
        let frame = GrayFrame::new(gray.as_raw(), gray.width(), gray.height())
            .with_context(|| format!("{}", path.display()))?;
        let expected = load_expected(path, expected_dir)?;

        let mut passes = Vec::new();
        let mut image_ms = 0u128;
        for (i, v) in Variant::ALL.into_iter().enumerate() {
            let t = Instant::now();
            let found = squint_core::decode_variant(frame, v, &opts);
            let ms = t.elapsed().as_millis();
            image_ms += ms;
            by_pass[i].ms += ms;
            // What the pass would report alone: reads that only dispute
            // another pass's read are not results.
            let alone: Vec<Symbol> = found
                .iter()
                .filter(|d| !d.disputes_only)
                .map(|d| d.symbol.clone())
                .collect();
            by_pass[i].found += alone.len();
            if let Some(exp) = &expected {
                let (hits, wrong) = score(&alone, &exp.symbols);
                by_pass[i].hit += hits.len();
                by_pass[i].wrong += wrong.len();
            }
            passes.push(found);
        }
        total_ms += image_ms;
        let merged = squint_core::merge(passes);
        let name = path.file_name().map_or_else(
            || path.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );

        match &expected {
            Some(exp) => {
                verified += 1;
                let (hits, wrong) = score(&merged, &exp.symbols);
                for e in &exp.symbols {
                    by_symbology
                        .entry(e.symbology.clone())
                        .or_default()
                        .expected += 1;
                }
                for h in &hits {
                    by_symbology.entry(h.symbology.clone()).or_default().hit += 1;
                }
                for w in &wrong {
                    by_symbology.entry(w.symbology.clone()).or_default().wrong += 1;
                    clean = false;
                }
                println!(
                    "{:<40} {:>9} {:>6} {:>6} {:>6} {:>8}",
                    name,
                    exp.symbols.len(),
                    hits.len(),
                    exp.symbols.len() - hits.len(),
                    wrong.len(),
                    image_ms
                );
                for w in &wrong {
                    println!(
                        "    WRONG  {} {:?} (pass {})",
                        w.symbology, w.text, w.variant
                    );
                }
                let mut missed = exp.symbols.clone();
                for h in &hits {
                    if let Some(i) = missed.iter().position(|m| m == h) {
                        missed.remove(i);
                    }
                }
                for m in &missed {
                    println!("    missed {} {:?}", m.symbology, m.text);
                }
            }
            None => {
                for s in &merged {
                    by_symbology
                        .entry(s.symbology.clone())
                        .or_default()
                        .unverified += 1;
                }
                println!(
                    "{:<40} {:>9} {:>6} {:>6} {:>6} {:>8}",
                    name,
                    "-",
                    merged.len(),
                    "-",
                    "-",
                    image_ms
                );
            }
        }
    }

    println!();
    println!(
        "{:<18} {:>9} {:>6} {:>8} {:>6} {:>11}",
        "symbology", "expected", "hit", "rate", "wrong", "unverified"
    );
    for (name, t) in &by_symbology {
        let rate = if t.expected > 0 {
            format!("{:.0}%", 100.0 * t.hit as f64 / t.expected as f64)
        } else {
            "-".to_string()
        };
        println!(
            "{:<18} {:>9} {:>6} {:>8} {:>6} {:>11}",
            name, t.expected, t.hit, rate, t.wrong, t.unverified
        );
    }

    println!();
    println!(
        "{:<18} {:>9} {:>6} {:>6} {:>10}",
        "pass (alone)", "found", "hit", "wrong", "ms/image"
    );
    for (v, t) in Variant::ALL.iter().zip(&by_pass) {
        println!(
            "{:<18} {:>9} {:>6} {:>6} {:>10.1}",
            v.name(),
            t.found,
            t.hit,
            t.wrong,
            t.ms as f64 / images.len().max(1) as f64
        );
    }
    println!();
    println!(
        "{} image(s), {} with expected symbols; all passes run one after another: {:.1} ms/image",
        images.len(),
        verified,
        total_ms as f64 / images.len().max(1) as f64
    );
    if !clean {
        println!("FAIL: decoded values that are not in the expected files (see WRONG above)");
    }
    Ok(clean)
}
