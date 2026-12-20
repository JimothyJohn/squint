//! Continuous mode: emit a record when a new set of codes is stable in view.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use squint_core::{Mode, Symbol};

use crate::record::{self, ScanRecord};
use crate::source::Hub;

/// Consecutive frames that must agree before a code set counts as stable, and
/// consecutive empty frames before the view counts as cleared.
const STABLE_FRAMES: u32 = 3;

type CodeSet = BTreeSet<(String, String)>;

fn code_set(symbols: &[Symbol]) -> CodeSet {
    symbols
        .iter()
        .map(|s| (s.symbology.clone(), s.text.clone()))
        .collect()
}

/// Tracks what is in view from one frame to the next.
#[derive(Default)]
pub struct Stability {
    candidate: CodeSet,
    streak: u32,
    empty_streak: u32,
    emitted: CodeSet,
}

impl Stability {
    /// Feeds one frame's symbols. Returns `true` when this frame completes a
    /// stable, non-empty code set that differs from the last one emitted.
    /// Removing the object (several empty frames) re-arms the same set.
    pub fn observe(&mut self, symbols: &[Symbol]) -> bool {
        let set = code_set(symbols);
        if set.is_empty() {
            self.streak = 0;
            self.candidate.clear();
            self.empty_streak += 1;
            if self.empty_streak >= STABLE_FRAMES {
                self.emitted.clear();
            }
            return false;
        }
        self.empty_streak = 0;
        if set == self.candidate {
            self.streak += 1;
        } else {
            self.candidate = set;
            self.streak = 1;
        }
        if self.streak == STABLE_FRAMES && self.candidate != self.emitted {
            self.emitted = self.candidate.clone();
            return true;
        }
        false
    }
}

/// Runs until the capture fails. Calls `emit` for every new stable code set.
pub fn run(
    hub: &Hub,
    log: Option<&Path>,
    save_dir: Option<&Path>,
    mut emit: impl FnMut(&ScanRecord),
) -> Result<()> {
    let mut stability = Stability::default();
    let mut seq = 0;
    loop {
        let frame = hub.next(seq, Duration::from_secs(30))?;
        seq = frame.seq;
        let gray = record::to_gray(&frame.image);
        let (symbols, decode_ms) = record::decode_gray(&gray, Mode::Exhaustive);
        if stability.observe(&symbols) {
            let rec = record::record_frame(&frame.image, save_dir, symbols, decode_ms)?;
            if let Some(log) = log {
                record::append(log, &rec)?;
            }
            emit(&rec);
        }
    }
}
