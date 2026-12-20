//! Hostile input: empty, truncated, huge, multibyte characters where a byte
//! index would land mid-character, NULs, and seeded random token soup, through
//! both `parse` and `parse_prefix`. Never a panic, never both accepting one
//! text, and every `Some` keeps the invariants docs/parse.md states (see
//! `common::violations`).

mod common;

use common::*;
use squint_parse::{Syntax, EOT, GS, RS};

fn every_symbology() -> Vec<&'static str> {
    DI_SYMBOLOGIES
        .iter()
        .chain(OTHER_SYMBOLOGIES.iter())
        .copied()
        .chain(["", "Unknown", "\u{0}", "Code128\u{0}", "é"])
        .collect()
}

/// Well-formed inputs of every syntax, the seeds for truncation and splicing.
fn seeds() -> Vec<String> {
    vec![
        format!("{HEADER}06{GS}1PABC-123{GS}S0042{RS}{EOT}"),
        format!("{HEADER}05{GS}01{GTIN}1726123110LOT{GS}21SN1{RS}{EOT}"),
        format!("{HEADER}06{GS}1PA{RS}12XYZ{RS}05{GS}422276{RS}{EOT}"),
        format!("]C101{GTIN}1726123110LOT42{GS}21SN-0042{GS}91REST"),
        format!("]d2422276{GS}240PN-1{GS}30123"),
        "]Q300000950110153000003".to_string(),
        "1PABC-123".to_string(),
        "11SSERIAL0001".to_string(),
        "20PZX".to_string(),
    ]
}

#[test]
fn empty_and_header_only_inputs_give_none() {
    for text in [
        "", "[", "[)", "[)>", HEADER, "]", "]C", "\u{0}", "\u{1d}", "\u{1e}", "\u{4}",
    ] {
        for sym in every_symbology() {
            let p = parse_checked(sym, text);
            assert!(
                p.as_ref()
                    .is_none_or(|p| p.elements.is_empty() && p.rest.is_empty()),
                "{sym:?} {text:?} -> {p:?}"
            );
        }
    }
    for sym in every_symbology() {
        assert_eq!(parse_checked(sym, ""), None, "{sym:?}");
        assert_eq!(prefix_checked(sym, ""), None, "{sym:?}");
        assert_eq!(parse_checked(sym, HEADER), None, "{sym:?}");
    }
}

#[test]
fn every_truncation_of_a_well_formed_input_is_safe() {
    let mut sweep = Sweep::default();
    for seed in seeds() {
        for (i, _) in seed.char_indices().chain([(seed.len(), ' ')]) {
            for sym in every_symbology() {
                sweep.run(sym, &seed[..i]);
                sweep.run(sym, &seed[i..]);
            }
        }
    }
    sweep.assert_clean();
}

#[test]
fn multibyte_characters_spliced_anywhere_never_panic() {
    // 2, 3 and 4 byte UTF-8, a combining mark and a lone BOM.
    let inserts = [
        "é", "€", "😀", "e\u{301}", "\u{feff}", "\u{0}", "\u{1d}", "\u{1e}", "\u{4}",
    ];
    let mut sweep = Sweep::default();
    for seed in seeds() {
        for (i, _) in seed.char_indices().chain([(seed.len(), ' ')]) {
            for ins in inserts {
                let spliced = format!("{}{ins}{}", &seed[..i], &seed[i..]);
                // Replacing the character at i, too.
                let replaced = {
                    let mut s = seed[..i].to_string();
                    s.push_str(ins);
                    s.extend(seed[i..].chars().skip(1));
                    s
                };
                for sym in every_symbology() {
                    sweep.run(sym, &spliced);
                    sweep.run(sym, &replaced);
                }
            }
        }
    }
    sweep.assert_clean();
}

#[test]
fn multibyte_right_after_each_prefix_never_panics() {
    let prefixes = [
        "[)>",
        HEADER,
        "[)>\u{1e}0",
        "[)>\u{1e}06",
        "[)>\u{1e}06\u{1d}",
        "[)>\u{1e}06\u{1d}1",
        "[)>\u{1e}06\u{1d}12",
        "[)>\u{1e}06\u{1d}123",
        "[)>\u{1e}05\u{1d}",
        "[)>\u{1e}05\u{1d}0",
        "[)>\u{1e}05\u{1d}01",
        "[)>\u{1e}05\u{1d}42",
        "]",
        "]C",
        "]C1",
        "]C10",
        "]C101",
        "]C1010",
        "]C142",
        "]C1422",
        "]C124",
        "]C1240",
        "]d2",
        "]Q",
        "1",
        "11",
        "11S",
        "20",
        "4",
        "4L",
        "1P",
    ];
    let mut sweep = Sweep::default();
    for p in prefixes {
        for ins in ["é", "€", "😀", "\u{10ffff}"] {
            for tail in ["", "0", "A", "\u{1d}", "\u{1e}\u{4}"] {
                let text = format!("{p}{ins}{tail}");
                for sym in every_symbology() {
                    sweep.run(sym, &text);
                }
            }
        }
    }
    sweep.assert_clean();
}

#[test]
fn nuls_never_panic_and_never_enter_a_prefix_value() {
    for text in [
        "\u{0}",
        "1P\u{0}",
        "\u{0}1PABC",
        "S\u{0}\u{0}",
        "]C1\u{0}",
        "]C101\u{0}",
    ] {
        for sym in every_symbology() {
            let p = parse_checked(sym, text);
            if let Some(p) = p {
                assert_ne!(p.syntax, Syntax::DataIdentifier, "{sym} {text:?} -> {p:?}");
            }
            assert_eq!(prefix_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn huge_inputs_are_exact_or_absent() {
    let mb = 1 << 20;
    // One megabyte of part number behind 1P.
    let long = format!("1P{}", "A".repeat(mb));
    assert_eq!(parse_checked("Code128", &long), None);
    if let Some(p) = prefix_checked("Code128", &long) {
        assert_eq!(p.elements.len(), 1);
        assert_eq!(p.elements[0].value.len(), mb);
    }
    // 100 000 fields in one 15434 message: every one, in order.
    let n = 100_000;
    let fields: Vec<String> = (0..n).map(|i| format!("S{i:06}")).collect();
    let refs: Vec<&str> = fields.iter().map(String::as_str).collect();
    let text = msg06(&refs);
    let p = parse_checked("DataMatrix", &text).expect("a long but well-formed message parses");
    assert_eq!(p.elements.len(), n);
    for (i, e) in p.elements.iter().enumerate() {
        assert_eq!(
            (e.id.as_str(), e.value.as_str()),
            ("S", format!("{i:06}").as_str())
        );
    }
    // A megabyte of data behind a variable-length AI is too long.
    assert_eq!(
        parse_checked("Code128", &format!("]C110{}", "A".repeat(mb))),
        None
    );
    // A megabyte of digits behind a GS1 identifier: whatever comes back holds.
    parse_checked("Code128", &format!("]C1{}", "0".repeat(mb)));
    parse_checked(
        "Code128",
        &format!("]C1{}", format!("01{GTIN}").repeat(50_000)),
    );
    // A megabyte of separators.
    parse_checked("DataMatrix", &format!("{HEADER}{}", "\u{1e}".repeat(mb)));
    parse_checked("DataMatrix", &format!("{HEADER}06{}", "\u{1d}".repeat(mb)));
}

/// xorshift64*: deterministic, seeded, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
}

#[test]
fn random_token_soup_keeps_the_invariants() {
    let starts = [
        "",
        HEADER,
        "[)>\u{1e}06\u{1d}",
        "[)>\u{1e}05\u{1d}",
        "]C1",
        "]d2",
        "]Q3",
        "]e0",
        "]J1",
    ];
    let tokens = [
        "[)>", "\u{1e}", "\u{1d}", "\u{4}", "06", "05", "12", "1P", "S", "P", "11S", "20P", "4L",
        "1", "12", "123", "1234", "01", GTIN, GTIN_BAD, SSCC, "00", "10", "17", "261231", "21",
        "240", "422", "276", "91", "30", "37", "A", "z", "-", " ", "0", "9", "é", "€", "😀",
        "\u{0}", "\t", "\u{7f}", "]C1", "\r\n",
    ];
    let syms = [
        "Code128",
        "Code39",
        "Code93",
        "DataMatrix",
        "QR",
        "EAN13",
        "PDF417",
        "DataBar",
        "",
    ];
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut sweep = Sweep::default();
    for _ in 0..100_000 {
        let mut text = rng.pick(&starts).to_string();
        let n = rng.next() % 12;
        for _ in 0..n {
            let token = *rng.pick(&tokens);
            text.push_str(token);
        }
        let sym = *rng.pick(&syms);
        sweep.run(sym, &text);
    }
    // The soup must reach every syntax, or it proves nothing about them.
    assert!(
        sweep.some.iter().all(|&n| n > 100),
        "parsed counts per syntax (iso15434, gs1, data_identifier): {:?}",
        sweep.some
    );
    sweep.assert_clean();
}
