//! ISO/IEC 15434 messages, black-box against docs/parse.md "What is
//! recognised": `[)>` RS, formats ended by RS, EOT ending the message; format
//! 06 split into data identifiers, 05 into GS1 application identifiers, any
//! other format kept whole. Exact or absent: a message that breaks the syntax
//! gives `None`, never a repaired reading.

mod common;

use common::*;
use squint_parse::{data_identifier_title, Basis, Scheme, Syntax, EOT, GS, RS};

/// Every symbology: a 15434 header declares the syntax whatever the code.
#[test]
fn format_06_doc_example_parses_to_the_doc_elements() {
    let text = format!("{HEADER}06{GS}1PABC-123{GS}S0042{RS}{EOT}");
    for sym in all_symbologies() {
        let p = parse_checked(sym, &text);
        assert_eq!(p, iso(vec![di("1P", "ABC-123"), di("S", "0042")]), "{sym}");
    }
}

#[test]
fn doc_titles_for_1p_and_s() {
    assert_eq!(
        data_identifier_title("1P")
            .map(|t| t.to_string())
            .as_deref(),
        Some("Item identification code assigned by supplier")
    );
    assert_eq!(
        data_identifier_title("S").map(|t| t.to_string()).as_deref(),
        Some("Serial number assigned by supplier")
    );
    let p = parse_checked("DataMatrix", &msg06(&["1PABC-123", "S0042"])).expect("parses");
    assert_eq!(
        p.elements[0].title.as_deref(),
        Some("Item identification code assigned by supplier")
    );
    assert_eq!(
        p.elements[1].title.as_deref(),
        Some("Serial number assigned by supplier")
    );
}

#[test]
fn message_without_trailing_eot_or_rs_is_accepted() {
    let want = iso(vec![di("1P", "ABC-123"), di("S", "0042")]);
    for text in [
        format!("{HEADER}06{GS}1PABC-123{GS}S0042{RS}"),
        format!("{HEADER}06{GS}1PABC-123{GS}S0042"),
    ] {
        assert_eq!(parse_checked("DataMatrix", &text), want, "{text:?}");
    }
}

#[test]
fn anything_after_eot_fails_the_parse() {
    for tail in [
        "X",
        "\r",
        "\n",
        "\r\n",
        "0",
        " ",
        "\u{4}",
        "06\u{1d}SX",
        "é",
    ] {
        let text = format!("{}{tail}", msg06(&["1PABC-123", "S0042"]));
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn a_field_without_an_identifier_fails_the_whole_parse() {
    // ("ABC" would be the well-formed identifier "A" with data "BC"; see
    // `unlisted_well_formed_identifier_is_accepted`.)
    for bad in ["-XYZ", "123", " S42", "\u{e9}S42", "\u{0}S42", "[)>"] {
        let text = msg06(&["1PABC-123", bad, "S0042"]);
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn an_empty_field_fails_the_whole_parse() {
    // Two GS in a row, and a GS right before RS: a field that does not start
    // with an identifier.
    for text in [
        format!("{HEADER}06{GS}1PABC-123{GS}{GS}S0042{RS}{EOT}"),
        format!("{HEADER}06{GS}1PABC-123{GS}S0042{GS}{RS}{EOT}"),
        format!("{HEADER}06{GS}{GS}1PABC-123{RS}{EOT}"),
        format!("{HEADER}06{GS}{RS}{EOT}"),
    ] {
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn four_digits_before_the_letter_is_not_an_identifier() {
    for bad in ["1234PABC", "0001PABC", "9999S0042", "12345S1"] {
        let text = msg06(&["1PABC-123", bad]);
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
        let text = msg06(&[bad]);
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn three_digits_before_the_letter_is_an_identifier() {
    let text = msg06(&["123PABC", "999S0042"]);
    assert_eq!(
        parse_checked("DataMatrix", &text),
        iso(vec![di("123P", "ABC"), di("999S", "0042")])
    );
}

#[test]
fn lowercase_identifier_fails_the_whole_parse() {
    for bad in ["1pABC-123", "s0042", "11sX", "pABC"] {
        let text = msg06(&["1PABC-123", bad]);
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn identifier_with_no_data_is_an_empty_value() {
    let text = msg06(&["1P", "S0042"]);
    assert_eq!(
        parse_checked("DataMatrix", &text),
        iso(vec![di("1P", ""), di("S", "0042")])
    );
    let text = msg06(&["1PABC-123", "S"]);
    assert_eq!(
        parse_checked("DataMatrix", &text),
        iso(vec![di("1P", "ABC-123"), di("S", "")])
    );
}

#[test]
fn unlisted_well_formed_identifier_is_accepted() {
    // Well-formed identifiers whether or not the standard lists them; the
    // title is whatever the crate's own table says (absent where unlisted).
    let text = msg06(&["999OHELLO", "ABC", "7Z1", "1PX"]);
    let p = parse_checked("DataMatrix", &text);
    assert_eq!(
        p,
        iso(vec![
            di("999O", "HELLO"),
            di("A", "BC"),
            di("7Z", "1"),
            di("1P", "X"),
        ])
    );
}

#[test]
fn values_are_never_trimmed_cased_or_repaired() {
    let fields = [
        "1P ABC-123 ",
        "S  0042",
        "1Tlot-a\u{20}",
        "2Pmixed Case",
        "Q00",
    ];
    let text = msg06(&fields);
    let p = parse_checked("DataMatrix", &text);
    assert_eq!(
        p,
        iso(vec![
            di("1P", " ABC-123 "),
            di("S", "  0042"),
            di("1T", "lot-a "),
            di("2P", "mixed Case"),
            di("Q", "00"),
        ]),
        "{text:?}"
    );
}

/// The doc puts no rule on format 06 data, so non-ASCII and control
/// characters may be refused; what is never allowed is a changed value.
#[test]
fn odd_characters_in_a_value_are_kept_exactly_or_refused() {
    for value in ["CAFÉ", "\u{3000}x", "\u{0}", "a\tb", "x\u{7f}", "😀"] {
        let text = msg06(&["1PABC-123", &format!("S{value}")]);
        let p = parse_checked("DataMatrix", &text);
        if let Some(p) = p {
            assert_eq!(
                p,
                iso(vec![di("1P", "ABC-123"), di("S", value)]).expect("some"),
                "{text:?}"
            );
        }
    }
}

#[test]
fn several_formats_in_one_message() {
    let text =
        format!("{HEADER}06{GS}1PABC-123{GS}S0042{RS}05{GS}01{GTIN}10LOT-7{RS}12XYZ 1{RS}{EOT}");
    let p = parse_checked("DataMatrix", &text).unwrap_or_else(|| panic!("{text:?} gave None"));
    assert_eq!((p.syntax, p.basis), (Syntax::Iso15434, Basis::Declared));
    assert!(p.rest.is_empty(), "{p:?}");
    assert_eq!(p.elements.len(), 5, "{p:?}");
    assert_eq!(
        p.elements[..4],
        [
            di("1P", "ABC-123"),
            di("S", "0042"),
            ai("01", GTIN),
            ai("10", "LOT-7"),
        ],
        "{p:?}"
    );
    // A format element's title is not specified; scheme, id and value are.
    let f = &p.elements[4];
    assert_eq!(
        (f.scheme, f.id.as_str(), f.value.as_str()),
        (Scheme::Format, "12", "XYZ 1"),
        "{p:?}"
    );
}

#[test]
fn a_bad_format_06_anywhere_fails_the_whole_message() {
    let text = format!("{HEADER}05{GS}01{GTIN}{RS}06{GS}1PABC{GS}-bad{RS}{EOT}");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
}

#[test]
fn unknown_format_is_kept_whole() {
    // docs/parse.md: everything after the two-digit number, a leading GS
    // included.
    for (id, data) in [
        ("02", "ISA*00*          *00*"),
        ("12", "free text, kept as is "),
        ("99", ""),
        ("07", "a\u{1d}b\u{1d}c"),
        ("12", "\u{1d}abc"),
        ("01", "\u{1d}96\u{1d}1Z9999\u{1d}"),
        ("09", "\u{1d}\u{1d}"),
    ] {
        let text = format!("{HEADER}{id}{data}{RS}{EOT}");
        let p = parse_checked("QR", &text).unwrap_or_else(|| panic!("{text:?} gave None"));
        assert_eq!(p.syntax, Syntax::Iso15434);
        assert_eq!(p.elements.len(), 1, "{p:?}");
        let e = &p.elements[0];
        assert_eq!(e.scheme, Scheme::Format, "{p:?}");
        assert_eq!(e.id, id, "{p:?}");
        assert_eq!(e.value, data, "{p:?}");
        assert!(p.rest.is_empty(), "{p:?}");
    }
}

#[test]
fn format_05_is_a_gs1_element_string() {
    // 01 and 17 are predefined length and run into the next AI; 10 is ended
    // by GS, 21 by RS.
    let text = format!("{HEADER}05{GS}01{GTIN}1726123110LOT-7{GS}21SN0042{RS}{EOT}");
    assert_eq!(
        parse_checked("DataMatrix", &text),
        iso(vec![
            ai("01", GTIN),
            ai("17", "261231"),
            ai("10", "LOT-7"),
            ai("21", "SN0042"),
        ]),
        "{text:?}"
    );
}

#[test]
fn format_05_with_bad_gs1_data_fails() {
    for body in [
        "01095011015300",          // GTIN too short
        "0109501101530A03",        // not digits
        "422ABC",                  // 422 is numeric
        "42227",                   // 422 is three digits
        "10ABCDEFGHIJKLMNOPQRSTU", // 21 characters, 10 is X..20
        "0109501101530001",        // wrong check digit
        "10LOT 7",                 // space in alphanumeric data
        "91ABC",                   // a stop before any element
    ] {
        let text = format!("{HEADER}05{GS}{body}{RS}{EOT}");
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

/// "An identifier outside the table stops the parse: the elements so far are
/// returned and everything from that identifier on is in `rest`." Inside a
/// message that is everything to the end of the text: later formats are not
/// dropped, and nothing in between is trimmed off.
#[test]
fn format_05_unknown_ai_puts_everything_from_it_on_in_rest() {
    for (text, elements) in [
        (
            format!("{HEADER}05{GS}01{GTIN}91X{RS}06{GS}1PABC{RS}{EOT}"),
            vec![ai("01", GTIN)],
        ),
        (
            format!("{HEADER}06{GS}1PABC{RS}05{GS}01{GTIN}91X{RS}12KEEP{RS}{EOT}"),
            vec![di("1P", "ABC"), ai("01", GTIN)],
        ),
    ] {
        let at = text.find("91X").expect("marker");
        let want = iso(elements).map(|mut p| {
            p.rest = text[at..].to_string();
            p
        });
        assert_eq!(parse_checked("DataMatrix", &text), want, "{text:?}");
    }
}

#[test]
fn format_05_without_the_gs_after_the_format_number_fails() {
    let text = format!("{HEADER}0501{GTIN}{RS}{EOT}");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
}

#[test]
fn format_06_requires_the_gs_after_the_format_number() {
    let text = format!("{HEADER}061PABC-123{RS}{EOT}");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
}

#[test]
fn format_number_must_be_two_digits() {
    for text in [
        format!("{HEADER}6{GS}1PABC{RS}{EOT}"),
        format!("{HEADER}A6{GS}1PABC{RS}{EOT}"),
        format!("{HEADER}0{RS}{EOT}"),
        format!("{HEADER}{GS}1PABC{RS}{EOT}"),
        // A second "format" that is not a number.
        format!("{HEADER}06{GS}1PABC{RS}X"),
        format!("{HEADER}06{GS}1PABC{RS}XY{RS}{EOT}"),
    ] {
        assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    }
}

#[test]
fn header_alone_or_with_no_format_is_not_a_message() {
    for text in [
        "[)>".to_string(),
        HEADER.to_string(),
        format!("{HEADER}{EOT}"),
        format!("{HEADER}{RS}{EOT}"),
        format!("{HEADER}{RS}"),
    ] {
        for sym in all_symbologies() {
            assert_eq!(parse_checked(sym, &text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn near_miss_headers_are_not_15434() {
    for text in [
        format!("[)>{GS}06{GS}1PABC{RS}{EOT}"),
        format!("[)> {RS}06{GS}1PABC{RS}{EOT}"),
        format!(" {HEADER}06{GS}1PABC{RS}{EOT}"),
        format!("[)]{RS}06{GS}1PABC{RS}{EOT}"),
        format!("[)>\\x1e06{GS}1PABC{RS}{EOT}"),
    ] {
        for sym in all_symbologies() {
            let p = parse_checked(sym, &text);
            assert!(
                p.as_ref().is_none_or(|p| p.syntax != Syntax::Iso15434),
                "{sym} {text:?} -> {p:?}"
            );
        }
    }
}
