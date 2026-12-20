//! One data identifier in front of the data, black-box against docs/parse.md:
//! tried only on Code 128, Code 39, Code 93 and DataMatrix, only for the
//! listed identifiers, with printable data after them; reported as
//! `syntax: data_identifier`, `basis: prefix`.

mod common;

use common::*;
use squint_parse::{Basis, Syntax};

#[test]
fn doc_example_1p_on_each_allowed_symbology() {
    for sym in DI_SYMBOLOGIES {
        let p = parse_checked(sym, "1PABC-123");
        assert_eq!(p, prefix("1P", "ABC-123"), "{sym}");
        let p = p.expect("some");
        assert_eq!((p.syntax, p.basis), (Syntax::DataIdentifier, Basis::Prefix));
        assert_eq!(
            p.elements[0].title.as_deref(),
            Some("Item identification code assigned by supplier")
        );
    }
}

#[test]
fn every_listed_identifier_is_read_whole() {
    // Longest match: "11S" is not "1" + "1S…", "20P" is not "2P" + "0…".
    for id in LISTED_DIS {
        for sym in DI_SYMBOLOGIES {
            let text = format!("{id}X9-a");
            assert_eq!(
                parse_checked(sym, &text),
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
            parse_checked("Code128", text),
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
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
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
            assert_eq!(parse_checked(sym, text), None, "{sym:?} {text:?}");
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
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn lowercase_identifier_is_not_tried() {
    for text in ["1pABC-123", "sABC", "pABC", "11sABC", "4lUS", "1vX"] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn control_characters_in_the_data_refuse() {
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
    ] {
        for sym in DI_SYMBOLOGIES {
            assert_eq!(parse_checked(sym, text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn values_are_never_trimmed_or_cased() {
    // Lowercase data is printable: it must come back as it was.
    for sym in DI_SYMBOLOGIES {
        assert_eq!(
            parse_checked(sym, "1Pabc-Def"),
            prefix("1P", "abc-Def"),
            "{sym}"
        );
    }
    // Spaces and non-ASCII: whether they count as printable is not settled
    // by the doc, so refusal is fine; a changed value is not.
    for (text, value) in [
        ("1P ABC-123 ", " ABC-123 "),
        ("S 0042", " 0042"),
        ("S0042 ", "0042 "),
        ("1PCAFÉ", "CAFÉ"),
        ("1P😀", "😀"),
    ] {
        for sym in DI_SYMBOLOGIES {
            if let Some(p) = parse_checked(sym, text) {
                assert_eq!(
                    Some(p),
                    prefix(&text[..text.len() - value.len()], value),
                    "{sym} {text:?}"
                );
            }
        }
    }
}

#[test]
fn a_declared_syntax_wins_over_the_prefix_reading() {
    // DataMatrix allows the prefix reading, but a 15434 header or a GS1
    // identifier says what the data is.
    let text = msg06(&["1PABC-123"]);
    assert_eq!(
        parse_checked("DataMatrix", &text),
        iso(vec![di("1P", "ABC-123")])
    );
    assert_eq!(
        parse_checked("DataMatrix", &format!("]d201{GTIN}")),
        gs1(vec![ai("01", GTIN)], "")
    );
}
