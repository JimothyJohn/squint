//! `merge`, as documented on the function:
//!
//! * the same symbology and text at the same place is one symbol, credited to
//!   the first pass that found it;
//! * different text at the same place is a conflict: a 2D read beats a 1D
//!   read, otherwise both are dropped and that place stays rejected;
//! * the same text at a different place is a second symbol.
//!
//! "Same place": either outline holds the other's centre (`Detection` docs).
//!
//! A detection with `disputes_only` set (a read that failed only a stricter
//! check) is never reported, but still disputes its place: different text
//! at the same place drops both; the same symbology and text from a pass
//! that is not dispute-only is reported, under the first read's outline and
//! pass.

mod common;

use common::Rng;
use squint_core::{merge, Detection, Symbol};

type Quad = [(f32, f32); 4];
/// (symbology, text, variant)
type Read3 = (String, String, String);

fn rect(x: f32, y: f32, w: f32, h: f32) -> Quad {
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// A diamond (square rotated 45°) centred on (cx, cy), half-diagonal r.
fn diamond(cx: f32, cy: f32, r: f32) -> Quad {
    [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]
}

fn det(symbology: &str, text: &str, variant: &str, quad: Quad) -> Detection {
    let xs = quad.map(|p| p.0);
    let ys = quad.map(|p| p.1);
    let x0 = xs.iter().cloned().fold(f32::MAX, f32::min);
    let y0 = ys.iter().cloned().fold(f32::MAX, f32::min);
    let x1 = xs.iter().cloned().fold(f32::MIN, f32::max);
    let y1 = ys.iter().cloned().fold(f32::MIN, f32::max);
    Detection {
        symbol: Symbol {
            symbology: symbology.into(),
            text: text.into(),
            bbox: [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32],
            variant: variant.into(),
        },
        quad,
        disputes_only: false,
    }
}

/// `det` with `disputes_only` set.
fn dispute(symbology: &str, text: &str, variant: &str, quad: Quad) -> Detection {
    Detection {
        disputes_only: true,
        ..det(symbology, text, variant, quad)
    }
}

fn texts(v: &[Symbol]) -> Vec<(String, String, String)> {
    let mut t: Vec<_> = v
        .iter()
        .map(|s| (s.symbology.clone(), s.text.clone(), s.variant.clone()))
        .collect();
    t.sort();
    t
}

fn t3(a: &str, b: &str, c: &str) -> (String, String, String) {
    (a.into(), b.into(), c.into())
}

#[test]
fn nothing_in_nothing_out() {
    assert!(merge(vec![]).is_empty());
    assert!(merge(vec![vec![], vec![]]).is_empty());
}

#[test]
fn single_read_passes_through_unchanged() {
    let d = det("QR", "hello", "contrast", rect(10.0, 20.0, 100.0, 100.0));
    let out = merge(vec![vec![d.clone()]]);
    assert_eq!(out, vec![d.symbol]);
}

#[test]
fn same_read_same_place_is_one_symbol_credited_to_first_pass() {
    let a = det("Code128", "ABC", "raw", rect(100.0, 100.0, 300.0, 60.0));
    let b = det("Code128", "ABC", "down2", rect(104.0, 98.0, 296.0, 64.0));
    let c = det(
        "Code128",
        "ABC",
        "threshold",
        rect(98.0, 101.0, 301.0, 58.0),
    );
    let out = merge(vec![vec![a], vec![b], vec![c]]);
    assert_eq!(texts(&out), [t3("Code128", "ABC", "raw")]);
    // Earliest pass first: reversing the passes credits the other one.
    let a = det("Code128", "ABC", "raw", rect(100.0, 100.0, 300.0, 60.0));
    let b = det("Code128", "ABC", "down2", rect(104.0, 98.0, 296.0, 64.0));
    let out = merge(vec![vec![b], vec![a]]);
    assert_eq!(texts(&out), [t3("Code128", "ABC", "down2")]);
}

#[test]
fn same_read_elsewhere_is_a_second_symbol() {
    let a = det("QR", "X", "raw", rect(0.0, 0.0, 100.0, 100.0));
    let b = det("QR", "X", "raw", rect(500.0, 0.0, 100.0, 100.0));
    let out = merge(vec![vec![a, b]]);
    assert_eq!(out.len(), 2, "{out:?}");
}

#[test]
fn conflicting_1d_reads_at_one_place_are_both_dropped() {
    let a = det("Code39", "ABC", "raw", rect(100.0, 100.0, 300.0, 60.0));
    let b = det("Code39", "ABD", "sharpen", rect(102.0, 100.0, 300.0, 60.0));
    let keep = det("QR", "elsewhere", "raw", rect(900.0, 900.0, 80.0, 80.0));
    let out = merge(vec![vec![a, keep], vec![b]]);
    assert_eq!(texts(&out), [t3("QR", "elsewhere", "raw")]);
}

#[test]
fn conflicting_1d_reads_of_different_symbologies_are_both_dropped() {
    let a = det(
        "EAN13",
        "4006381333931",
        "raw",
        rect(100.0, 100.0, 300.0, 60.0),
    );
    let b = det("UPCE", "01234565", "rot45", rect(150.0, 90.0, 100.0, 80.0));
    let out = merge(vec![vec![a], vec![b]]);
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn rejected_place_stays_rejected_when_a_later_pass_agrees_with_one_side() {
    let r = rect(100.0, 100.0, 300.0, 60.0);
    let out = merge(vec![
        vec![det("Code128", "A1", "raw", r)],
        vec![det("Code128", "B2", "contrast", r)],
        vec![det("Code128", "A1", "down2", r)],
        vec![det("Code128", "A1", "down3", r)],
    ]);
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn a_2d_read_beats_a_conflicting_1d_read_in_either_order() {
    let q = rect(100.0, 100.0, 120.0, 120.0);
    for flip in [false, true] {
        let two = det("DataMatrix", "DM-1", "raw", q);
        let one = det("Code128", "junk", "rot45", rect(110.0, 110.0, 100.0, 100.0));
        let passes = if flip {
            vec![vec![one], vec![two]]
        } else {
            vec![vec![two], vec![one]]
        };
        let out = merge(passes);
        assert_eq!(
            texts(&out)
                .iter()
                .map(|t| (t.0.clone(), t.1.clone()))
                .collect::<Vec<_>>(),
            [("DataMatrix".to_string(), "DM-1".to_string())],
            "flip {flip}: {out:?}"
        );
    }
}

#[test]
fn conflicting_2d_reads_at_one_place_are_both_dropped() {
    let q = rect(100.0, 100.0, 120.0, 120.0);
    let out = merge(vec![
        vec![det("QR", "one", "raw", q)],
        vec![det("QR", "two", "contrast", q)],
    ]);
    assert!(out.is_empty(), "{out:?}");
}

/// A small read inside a large one: the large outline holds the small one's
/// centre, so they are one place.
#[test]
fn nested_outlines_are_one_place() {
    let big = det("Code128", "BIG", "raw", rect(0.0, 0.0, 600.0, 100.0));
    let small = det("Code128", "SMALL", "rot45", rect(400.0, 30.0, 40.0, 40.0));
    let out = merge(vec![vec![big], vec![small]]);
    assert!(out.is_empty(), "{out:?}");
}

/// Neighbouring codes on a diagonal: axis-aligned boxes overlap, outlines do
/// not hold each other's centre. Two places, two symbols.
#[test]
fn diagonal_neighbours_with_overlapping_boxes_are_two_places() {
    let a = det("Code128", "LEFT", "rot45", diamond(100.0, 100.0, 60.0));
    let b = det("Code128", "RIGHT", "rot45", diamond(170.0, 170.0, 60.0));
    // Their bboxes overlap...
    let [ax, ay, aw, ah] = a.symbol.bbox;
    let [bx, by, _, _] = b.symbol.bbox;
    assert!(
        bx < ax + aw && by < ay + ah,
        "test setup: boxes should overlap"
    );
    let out = merge(vec![vec![a, b]]);
    assert_eq!(out.len(), 2, "{out:?}");
}

/// Property check against the documented rules, on random reads laid out in
/// well-separated cells (so "same place" is "same cell" without ambiguity).
///
/// One case the docs leave open: two different 1D reads and one 2D read at a
/// place. "A 2D read beats a 1D read" says the 2D read survives; "that place
/// stays rejected" says nothing does once the 1D reads have conflicted. Both
/// outcomes are accepted there; any other output is a failure.
#[test]
fn random_reads_follow_documented_rules() {
    const PASSES: [&str; 5] = ["raw", "contrast", "down2", "invert", "rot45"];
    // Each text has a fixed symbology so "same text" implies "same symbology".
    const READS: [(&str, &str, bool); 6] = [
        ("QR", "q1", true),
        ("QR", "q2", true),
        ("DataMatrix", "d1", true),
        ("Code128", "c1", false),
        ("Code128", "c2", false),
        ("EAN13", "e1", false),
    ];
    let mut rng = Rng::new(0xD00D);
    for round in 0..400 {
        let cells = rng.range(1, 5);
        let mut passes: Vec<Vec<Detection>> = vec![Vec::new(); PASSES.len()];
        // Per cell: the exact expected output, and whether empty is also fine.
        let mut expected: Vec<(Vec<Read3>, bool)> = Vec::new();
        for cell in 0..cells {
            let (cx, cy) = (cell as f32 * 1000.0, 0.0);
            // (pass index, read index) in pass order.
            let mut reads: Vec<(usize, usize)> = Vec::new();
            for p in 0..PASSES.len() {
                if rng.range(0, 3) == 0 {
                    let r = rng.range(0, READS.len() as u32) as usize;
                    let jitter = rng.range(0, 10) as f32;
                    passes[p].push(det(
                        READS[r].0,
                        READS[r].1,
                        PASSES[p],
                        rect(cx + jitter, cy + jitter, 200.0, 200.0),
                    ));
                    reads.push((p, r));
                }
            }
            let mut distinct: Vec<usize> = reads.iter().map(|&(_, r)| r).collect();
            distinct.sort();
            distinct.dedup();
            let twod: Vec<usize> = distinct.iter().copied().filter(|&r| READS[r].2).collect();
            let oned = distinct.len() - twod.len();
            let (winner, may_be_empty) = match distinct.as_slice() {
                [] => (None, false),
                [r] => (Some(*r), false),
                _ if twod.len() == 1 => (Some(twod[0]), oned >= 2),
                _ => (None, false),
            };
            let want = winner
                .map(|r| {
                    let first = reads
                        .iter()
                        .find(|&&(_, rr)| rr == r)
                        .map(|&(p, _)| p)
                        .expect("read");
                    vec![t3(READS[r].0, READS[r].1, PASSES[first])]
                })
                .unwrap_or_default();
            expected.push((want, may_be_empty));
        }
        let out = merge(passes.clone());
        for (cell, (want, may_be_empty)) in expected.iter().enumerate() {
            let x0 = cell as u32 * 1000;
            let got: Vec<Symbol> = out
                .iter()
                .filter(|s| s.bbox[0] >= x0 && s.bbox[0] < x0 + 1000)
                .cloned()
                .collect();
            let got = texts(&got);
            assert!(
                got == *want || (*may_be_empty && got.is_empty()),
                "round {round} cell {cell}: got {got:?}, want {want:?}{}\npasses {passes:?}",
                if *may_be_empty { " or nothing" } else { "" }
            );
        }
        assert!(
            out.iter().all(|s| (s.bbox[0] / 1000) < cells),
            "round {round}: symbol outside every cell: {out:?}"
        );
    }
}

// --- Dispute-only reads ---

#[test]
fn a_dispute_only_read_alone_reports_nothing() {
    let r = rect(100.0, 100.0, 300.0, 60.0);
    let out = merge(vec![vec![dispute("Code128", "A1", "deskew", r)]]);
    assert!(out.is_empty(), "{out:?}");
    // Two passes agreeing, both dispute-only: still nothing.
    let out = merge(vec![
        vec![dispute("Code128", "A1", "raw", r)],
        vec![dispute("Code128", "A1", "deskew", r)],
    ]);
    assert!(out.is_empty(), "{out:?}");
}

/// Different text at one place, one of them dispute-only: both are dropped,
/// whichever pass came first, and whether the texts differ in symbology or
/// only in text.
#[test]
fn a_dispute_only_read_drops_a_different_read_of_its_place_in_either_order() {
    let r = rect(100.0, 100.0, 300.0, 60.0);
    let r2 = rect(103.0, 99.0, 298.0, 62.0);
    for (sa, ta, sb, tb) in [
        ("Code128", "A1", "Code128", "B2"),
        ("Code128", "A1", "Codabar", "-5"),
        ("Code93", "X9", "Code39", "X9"),
    ] {
        for dispute_first in [true, false] {
            let d = dispute(sb, tb, "deskew", r2);
            let clean = det(sa, ta, "raw", r);
            let passes = if dispute_first {
                vec![vec![d], vec![clean]]
            } else {
                vec![vec![clean], vec![d]]
            };
            let out = merge(passes);
            assert!(
                out.is_empty(),
                "{sa} {ta} vs dispute-only {sb} {tb} (dispute-only first: {dispute_first}): {out:?}"
            );
        }
    }
}

/// The same read from a pass that is not dispute-only: reported once, under
/// the first read's outline and pass (the dispute-only one when it came
/// first).
#[test]
fn a_dispute_only_read_agreeing_with_a_clean_read_reports_it_once_under_the_first() {
    let first = rect(100.0, 100.0, 300.0, 60.0);
    let second = rect(104.0, 98.0, 296.0, 64.0);
    for dispute_first in [true, false] {
        let (a, b) = if dispute_first {
            (
                dispute("Code128", "A1", "raw", first),
                det("Code128", "A1", "deskew", second),
            )
        } else {
            (
                det("Code128", "A1", "raw", first),
                dispute("Code128", "A1", "deskew", second),
            )
        };
        let want = a.symbol.clone();
        let out = merge(vec![vec![a], vec![b]]);
        assert_eq!(
            out,
            vec![want],
            "dispute-only first: {dispute_first}: reported once, under the first read"
        );
    }
}

#[test]
fn a_dispute_only_read_elsewhere_leaves_a_clean_read_alone() {
    let clean = det("Code128", "A1", "raw", rect(100.0, 100.0, 300.0, 60.0));
    let want = clean.symbol.clone();
    for dispute_first in [true, false] {
        let d = dispute("Code128", "B2", "deskew", rect(900.0, 600.0, 300.0, 60.0));
        let passes = if dispute_first {
            vec![vec![d], vec![clean.clone()]]
        } else {
            vec![vec![clean.clone()], vec![d]]
        };
        assert_eq!(
            merge(passes),
            vec![want.clone()],
            "dispute-only first: {dispute_first}"
        );
    }
}

/// A place a dispute-only read has rejected stays rejected when later passes
/// agree with the clean side.
#[test]
fn a_place_rejected_by_a_dispute_only_read_stays_rejected() {
    let r = rect(100.0, 100.0, 300.0, 60.0);
    let out = merge(vec![
        vec![det("Code128", "A1", "raw", r)],
        vec![dispute("Code128", "B2", "deskew", r)],
        vec![det("Code128", "A1", "down2", r)],
        vec![det("Code128", "A1", "down3", r)],
    ]);
    assert!(out.is_empty(), "{out:?}");
}

/// Property check of the rules above on random 1D reads with random
/// dispute-only flags, in well-separated cells. Per cell: one distinct
/// (symbology, text) with at least one read that is not dispute-only is
/// reported once, credited to the first read of it in pass order; anything
/// else (no clean read, or two distinct reads) reports nothing. (1D only: how
/// a dispute-only read meets the 2D-beats-1D rule is not documented.)
#[test]
fn random_reads_with_dispute_only_flags_follow_the_rules() {
    const PASSES: [&str; 5] = ["raw", "contrast", "down2", "sharpen", "deskew"];
    const READS: [(&str, &str); 4] = [
        ("Code128", "c1"),
        ("Code128", "c2"),
        ("Code93", "c1"),
        ("Codabar", "-5"),
    ];
    let mut rng = Rng::new(0xD15B);
    for round in 0..400 {
        let cells = rng.range(1, 5);
        let mut passes: Vec<Vec<Detection>> = vec![Vec::new(); PASSES.len()];
        let mut expected: Vec<Option<Symbol>> = Vec::new();
        for cell in 0..cells {
            let x = cell as f32 * 1000.0;
            // (read index, dispute-only, the detection) in pass order.
            let mut reads: Vec<(usize, bool, Detection)> = Vec::new();
            for (p, pass) in PASSES.iter().enumerate() {
                if rng.range(0, 3) == 0 {
                    let r = rng.range(0, READS.len() as u32) as usize;
                    let d_only = rng.range(0, 2) == 0;
                    let jitter = rng.range(0, 10) as f32;
                    let q = rect(x + jitter, jitter, 200.0, 200.0);
                    let d = if d_only {
                        dispute(READS[r].0, READS[r].1, pass, q)
                    } else {
                        det(READS[r].0, READS[r].1, pass, q)
                    };
                    passes[p].push(d.clone());
                    reads.push((r, d_only, d));
                }
            }
            let mut distinct: Vec<usize> = reads.iter().map(|r| r.0).collect();
            distinct.sort();
            distinct.dedup();
            let want = match distinct.as_slice() {
                [_] if reads.iter().any(|r| !r.1) => Some(reads[0].2.symbol.clone()),
                _ => None,
            };
            expected.push(want);
        }
        let out = merge(passes.clone());
        for (cell, want) in expected.iter().enumerate() {
            let x0 = cell as u32 * 1000;
            let got: Vec<Symbol> = out
                .iter()
                .filter(|s| s.bbox[0] >= x0 && s.bbox[0] < x0 + 1000)
                .cloned()
                .collect();
            let want: Vec<Symbol> = want.iter().cloned().collect();
            assert_eq!(got, want, "round {round} cell {cell}\npasses {passes:?}");
        }
    }
}
