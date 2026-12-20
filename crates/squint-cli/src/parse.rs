//! `squint parse`: adds the data elements of each symbol's text to scan
//! records, where the text follows a syntax `squint-parse` knows.
//!
//! Records are handled as JSON values, so fields this build does not know
//! pass through untouched. A symbol whose text follows no syntax is left as
//! it was: no `data` key.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde_json::Value;

/// Adds `data` to every symbol of one record that parses.
fn annotate(record: &mut Value) -> Result<()> {
    let Some(symbols) = record.get_mut("symbols").and_then(Value::as_array_mut) else {
        bail!("not a scan record: no \"symbols\" array");
    };
    for symbol in symbols {
        let (Some(symbology), Some(text)) = (
            symbol.get("symbology").and_then(Value::as_str),
            symbol.get("text").and_then(Value::as_str),
        ) else {
            bail!("not a scan record: a symbol lacks \"symbology\" or \"text\"");
        };
        let parsed = squint_parse::parse(symbology, text);
        let Some(fields) = symbol.as_object_mut() else {
            continue;
        };
        match parsed {
            Some(parsed) => {
                fields.insert("data".to_string(), serde_json::to_value(parsed)?);
            }
            // A stale `data` from an earlier build must not outlive the text
            // it described.
            None => {
                fields.remove("data");
            }
        }
    }
    Ok(())
}

fn pass(input: impl BufRead, name: &str, out: &mut impl Write) -> Result<()> {
    for (n, line) in input.lines().enumerate() {
        let line = line.with_context(|| format!("reading {name}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let mut record: Value = serde_json::from_str(&line)
            .with_context(|| format!("{name}, line {}: not JSON", n + 1))?;
        annotate(&mut record).with_context(|| format!("{name}, line {}", n + 1))?;
        writeln!(out, "{}", serde_json::to_string(&record)?)?;
    }
    Ok(())
}

/// Reads scan records (JSONL) from the logs, or stdin when none is given, and
/// writes them to stdout with `data` added.
pub fn run(logs: &[PathBuf]) -> Result<()> {
    let mut out = io::stdout().lock();
    if logs.is_empty() {
        return pass(io::stdin().lock(), "stdin", &mut out);
    }
    for path in logs {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        pass(BufReader::new(file), &path.display().to_string(), &mut out)?;
    }
    Ok(())
}
