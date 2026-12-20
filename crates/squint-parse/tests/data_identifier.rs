//! One data identifier in front of the data, black-box against docs/parse.md:
//! never part of `parse`; `parse_prefix` tries it only on Code 128, Code 39,
//! Code 93 and DataMatrix, only on text that declares no syntax, only for the
//! listed identifiers, with at least one character of ASCII 0x20-0x7E data;
//! reported as `syntax: data_identifier`, `basis: prefix`, with no titles.

mod common;

use common::*;

/// Plain part numbers that start like data identifiers (docs/parse.md names
/// the first two; the third is the coordinator's round-2 example).
const PART_NUMBERS: [(&str, &str, &str); 3] = [
    ("P00930-B21", "P", "00930-B21"),
    ("KSM32RD4/32MEI", "K", "SM32RD4/32MEI"),
    ("SNP1CXP8C/64G", "S", "NP1CXP8C/64G"),
];

#[test]
fn parse_never_reads_a_prefix() {
    let texts = ["1PABC-123", "S0042", "PABC", "4LUS", "11SSERIAL1", "1P ABC"];
    for text in texts.iter().copied().chain(PART_NUMBERS.map(|p| p.0)) {
        for sym in all_symbologies() {
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn part_numbers_have_no_parse_by_default() {
    for (text, id, value) in PART_NUMBERS {
        for sym in all_symbologies() {
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
        // The doc's reason: with the guess turned on, they read as an
        // identifier and data, which is why the guess is opt-in.
        for sym in DI_SYMBOLOGIES {
            assert_eq!(
                prefix_checked(sym, text),
                prefix(id, value),
                "{sym} {text:?}"
            );
        }
    }
}

#[test]
fn doc_example_1p_on_each_allowed_symbology() {
    for sym in DI_SYMBOLOGIES {
        assert_eq!(
            prefix_checked(sym, "1PABC-123"),
            prefix("1P", "ABC-123"),
            "{sym}"
        );
    }
}

#[test]
fn a_prefix_reading_carries_no_title() {
    for id in LISTED_DIS {
        for sym in DI_SYMBOLOGIES {
            let p = prefix_checked(sym, &format!("{id}X1")).expect("parses");
            assert_eq!(p.elements[0].title, None, "{sym} {id}: {p:?}");
        }
    }
}

#[test]
fn every_listed_identifier_is_read_whole() {
    // Longest match: "11S" is not "1" + "1S…", "20P" is not "2P" + "0…".
    for id in LISTED_DIS {
        for sym in DI_SYMBOLOGIES {
            let text = format!("{id}X9-a");
            assert_eq!(
                prefix_checked(sym, &text),
                prefix(id, "X9-a"),
                "{sym} {text:?}"
            );
        }
    }
}

#[test]
fn data_starting_with_digits_stays_in_the_value() {
    for (text, id, value) in [
        ("S0042", "S", "0042"),
        ("1P123", "1P", "123"),
        ("10D2612", "10D", "2612"),
        ("Q12", "Q", "12"),
        ("PP", "P", "P"),
        ("1PP1", "1P", "P1"),
        ("SS", "S", "S"),
    ] {
        assert_eq!(
            prefix_checked("Code128", text),
            prefix(id, value),
            "{text:?}"
        );
    }
}

#[test]
fn unlisted_identifiers_are_not_tried() {
    for text in [
        "2SABC", "5PABC", "ZABC", "25PABC", "21PABC", "1ABC", "01PABC", "001PABC", "BABC", "6DABC",
        "4KABC", "LABC", "99SABC", "3PABC", "13DABC", "2LUS", "XABC",
    ] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(prefix_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn other_symbologies_never_get_the_prefix_reading() {
    for sym in OTHER_SYMBOLOGIES.iter().copied().chain([
        "",
        "Unknown",
        "code128",
        "CODE128",
        "Code 128",
        "Datamatrix",
        " Code128",
    ]) {
        for text in ["1PABC-123", "S0042", "PABC", "4LUS"] {
            assert_eq!(prefix_checked(sym, text), None, "{sym:?} {text:?}");
        }
    }
}

#[test]
fn fifteen_character_serial_with_four_leading_digits_is_not_parsed() {
    for text in [
        "1234P56789ABCDE",
        "2025S1234567890",
        "9999D0000000000",
        "1110S0000000000",
        "0001PABCDEFGHIJ",
        "4321K0000000001",
    ] {
        assert_eq!(text.len(), 15);
        for sym in DI_SYMBOLOGIES {
            assert_eq!(prefix_checked(sym, text), None, "{sym} {text:?}");
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn lowercase_identifier_is_not_tried() {
    for text in ["1pABC-123", "sABC", "pABC", "11sABC", "4lUS", "1vX"] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(prefix_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn identifier_with_no_data_is_not_a_reading() {
    for id in LISTED_DIS {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(prefix_checked(sym, id), None, "{sym} {id:?}");
        }
    }
}

#[test]
fn data_outside_ascii_0x20_to_0x7e_refuses() {
    for text in [
        "1PABC\u{1d}DEF",
        "1PABC\u{1e}",
        "1PABC\u{4}",
        "1PABC\tDEF",
        "1PABC\u{0}",
        "S\u{0}0042",
        "S0042\u{7f}",
        "S0042\r\n",
        "S0042\n",
        "1P\u{1b}[31mRED",
        "S\u{85}1",
        "1PABC\u{9b}31m",
        "1PCAFÉ",
        "1P😀",
        "S\u{a0}0042",
        "S0042\u{200b}",
        "1PＡＢＣ",
    ] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(prefix_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn values_are_never_trimmed_or_cased() {
    // Space (0x20) and tilde (0x7E) are the ends of the allowed range.
    for (text, id, value) in [
        ("1Pabc-Def", "1P", "abc-Def"),
        ("1P ABC-123 ", "1P", " ABC-123 "),
        ("S 0042", "S", " 0042"),
        ("S0042 ", "S", "0042 "),
        ("S ", "S", " "),
        ("Q~", "Q", "~"),
        (
            "T!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
            "T",
            "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
        ),
    ] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(
                prefix_checked(sym, text),
                prefix(id, value),
                "{sym} {text:?}"
            );
        }
    }
}

#[test]
fn text_parse_accepts_is_never_guessed_at() {
    let msg = msg06(&["1PABC-123"]);
    assert_eq!(
        parse_checked("DataMatrix", &msg),
        iso(vec![di("1P", "ABC-123")])
    );
    assert_eq!(prefix_checked("DataMatrix", &msg), None);
    let g = format!("]d201{GTIN}");
    assert_eq!(
        parse_checked("DataMatrix", &g),
        gs1(vec![ai("01", GTIN)], "")
    );
    assert_eq!(prefix_checked("DataMatrix", &g), None);
    let g = format!("]C101{GTIN}");
    assert_eq!(parse_checked("Code128", &g), gs1(vec![ai("01", GTIN)], ""));
    assert_eq!(prefix_checked("Code128", &g), None);
}
