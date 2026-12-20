//! GS1 element strings, black-box against docs/parse.md: only behind an AIM
//! symbology identifier for GS1 data (`]C1`, `]d2`, `]Q3`, `]e0`, `]J1`);
//! predefined-length data runs into the next AI, other data ends at GS or the
//! end; too long, too short or non-digits fail the whole parse; an AI outside
//! the table stops the parse with the rest returned untouched.

mod common;

use common::*;
use squint_parse::{Basis, Syntax, GS};

/// Every symbology name, and some that are not: the identifier in the text
/// declares GS1, whatever the symbology says.
fn symbologies() -> Vec<&'static str> {
    DI_SYMBOLOGIES
        .iter()
        .chain(OTHER_SYMBOLOGIES.iter())
        .copied()
        .chain(["", "Unknown"])
        .collect()
}

#[test]
fn each_gs1_symbology_identifier_declares_gs1() {
    for sid in GS1_IDS {
        for sym in symbologies() {
            let text = format!("{sid}01{GTIN}");
            assert_eq!(
                parse_checked(sym, &text),
                gs1(vec![ai("01", GTIN)], ""),
                "{sym} {text:?}"
            );
        }
    }
}

#[test]
fn other_symbology_identifiers_are_not_gs1() {
    for sid in [
        "]C0", "]C2", "]C4", "]d1", "]d0", "]Q1", "]Q0", "]e1", "]e2", "]J0", "]E0", "]c1", "]D2",
        "]q3", "]E4", "]I1", "]C", "]", "C1", " ]C1",
    ] {
        let text = format!("{sid}01{GTIN}");
        for sym in symbologies() {
            let p = parse_checked(sym, &text);
            assert!(
                p.as_ref().is_none_or(|p| p.syntax != Syntax::Gs1),
                "{sym} {text:?} -> {p:?}"
            );
        }
    }
}

#[test]
fn a_digit_string_without_an_identifier_is_never_gs1() {
    for text in [
        format!("01{GTIN}"),
        format!("01{GTIN}17261231"),
        format!("01{GTIN}10LOT{GS}21SN1"),
        "00095011010000000017".to_string(),
        format!("{GS}01{GTIN}"),
        "4220276".to_string(),
    ] {
        for sym in symbologies() {
            let p = parse_checked(sym, &text);
            assert!(
                p.as_ref().is_none_or(|p| p.syntax != Syntax::Gs1),
                "{sym} {text:?} -> {p:?}"
            );
        }
    }
}

#[test]
fn predefined_length_runs_into_the_next_ai() {
    let text = format!("]C101{GTIN}1726123110LOT42");
    assert_eq!(
        parse_checked("Code128", &text),
        gs1(
            vec![ai("01", GTIN), ai("17", "261231"), ai("10", "LOT42")],
            ""
        )
    );
    let text = "]C100000950110153000003202611261231";
    assert_eq!(
        parse_checked("Code128", text),
        gs1(
            vec![
                ai("00", "000950110153000003"),
                ai("20", "26"),
                ai("11", "261231"),
            ],
            ""
        )
    );
}

#[test]
fn every_fixed_length_ai_in_a_run() {
    let run = format!("0000095011015300000301{GTIN}02{GTIN}11260101130202151526030317260430");
    // 20, then 422 with four digits before the GS: too long.
    let text = format!("]d2{run}20994222761{GS}10L1");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    let text = format!("]d2{run}2099422276{GS}10L1");
    assert_eq!(
        parse_checked("DataMatrix", &text),
        gs1(
            vec![
                ai("00", "000950110153000003"),
                ai("01", GTIN),
                ai("02", GTIN),
                ai("11", "260101"),
                ai("13", "020215"),
                ai("15", "260303"),
                ai("17", "260430"),
                ai("20", "99"),
                ai("422", "276"),
                ai("10", "L1"),
            ],
            ""
        ),
        "{text:?}"
    );
}

#[test]
fn variable_length_ends_at_gs_or_the_end() {
    assert_eq!(
        parse_checked("Code128", &format!("]C110LOT42{GS}17261231")),
        gs1(vec![ai("10", "LOT42"), ai("17", "261231")], "")
    );
    // Without GS, everything after 10 is its data (13 characters, within 20).
    assert_eq!(
        parse_checked("Code128", "]C110LOT4217261231"),
        gs1(vec![ai("10", "LOT4217261231")], "")
    );
    assert_eq!(
        parse_checked(
            "QR",
            &format!("]Q321SN-0042{GS}240PN-77-a{GS}30123{GS}3712345678")
        ),
        gs1(
            vec![
                ai("21", "SN-0042"),
                ai("240", "PN-77-a"),
                ai("30", "123"),
                ai("37", "12345678"),
            ],
            ""
        )
    );
    assert_eq!(
        parse_checked("QR", &format!("]Q3241CUST-1{GS}250SECOND{GS}400PO123/4")),
        gs1(
            vec![
                ai("241", "CUST-1"),
                ai("250", "SECOND"),
                ai("400", "PO123/4"),
            ],
            ""
        )
    );
}

#[test]
fn ai_422_needs_a_separator() {
    assert_eq!(
        parse_checked("Code128", &format!("]C1422276{GS}10LOT")),
        gs1(vec![ai("422", "276"), ai("10", "LOT")], "")
    );
    assert_eq!(
        parse_checked("Code128", "]C1422276"),
        gs1(vec![ai("422", "276")], "")
    );
    // Without GS, 422's data would be "27610LOT": too long and not digits.
    assert_eq!(parse_checked("Code128", "]C142227610LOT"), None);
    assert_eq!(
        parse_checked("Code128", &format!("]C142227601{GTIN}")),
        None
    );
}

#[test]
fn data_too_long_fails_the_whole_parse() {
    let cases = [
        format!("]C110{}", "A".repeat(21)),
        format!("]C121{}", "7".repeat(21)),
        format!("]C1240{}", "x".repeat(31)),
        format!("]C1241{}", "x".repeat(31)),
        format!("]C1250{}", "x".repeat(31)),
        format!("]C1400{}", "x".repeat(31)),
        "]C130123456789".to_string(),
        "]C137123456789".to_string(),
        "]C14222760".to_string(),
        // An error after good elements still fails the whole parse.
        format!("]C101{GTIN}10{}", "A".repeat(21)),
        format!("]C110OK{GS}30123456789"),
    ];
    for text in cases {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
    // The limits themselves are fine.
    for (id, n) in [("10", 20), ("21", 20), ("240", 30), ("400", 30)] {
        let v = "Z".repeat(n);
        assert_eq!(
            parse_checked("Code128", &format!("]C1{id}{v}")),
            gs1(vec![ai(id, &v)], ""),
            "{id} at {n}"
        );
    }
    assert_eq!(
        parse_checked("Code128", "]C13012345678"),
        gs1(vec![ai("30", "12345678")], "")
    );
}

#[test]
fn data_too_short_fails_the_whole_parse() {
    let cases = [
        "]C10109501101530".to_string(), // 13 digits
        "]C100".to_string(),
        "]C1000950110153000".to_string(),
        "]C1171231".to_string(),
        "]C1202".to_string(),
        "]C142227".to_string(),
        "]C111".to_string(),
        format!("]C110{GS}21SN1"), // empty variable data
        format!("]C1422{GS}10L"),  // empty fixed data
        format!("]C101{GTIN}10"),  // AI with nothing after it
        format!("]C101{GTIN}30{GS}"),
    ];
    for text in cases {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
}

#[test]
fn non_digits_where_digits_are_required_fail() {
    let cases = [
        "]C1010950110153000A".to_string(),
        "]C101 9501101530003".to_string(),
        "]C10109501101530003172612A1".to_string(),
        "]C10109501101530003176l1231".to_string(),
        "]C1422DEU".to_string(),
        "]C1301.5".to_string(),
        "]C137-12".to_string(),
        "]C120A1".to_string(),
        "]C1000950110153000O03".to_string(),
        // Full-width and Arabic-Indic digits are not ASCII digits.
        "]C101０９５０１１０１５３０００３".to_string(),
        "]C117٢٦١٢٣١".to_string(),
    ];
    for text in cases {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
}

#[test]
fn ai_outside_the_table_stops_with_the_rest_untouched() {
    assert_eq!(
        parse_checked("Code128", &format!("]C101{GTIN}91INTERNAL")),
        gs1(vec![ai("01", GTIN)], "91INTERNAL")
    );
    assert_eq!(
        parse_checked("Code128", &format!("]C110LOT{GS}7003260101{GS}21ignored")),
        gs1(vec![ai("10", "LOT")], &format!("7003260101{GS}21ignored"))
    );
    assert_eq!(
        parse_checked("DataMatrix", &format!("]d201{GTIN}1726123199x y é")),
        gs1(vec![ai("01", GTIN), ai("17", "261231")], "99x y é")
    );
    // The first AI unknown: the doc does not say whether "the elements so
    // far" may be none, so None is fine; if not None, everything is in rest.
    if let Some(p) = parse_checked("QR", "]Q391ABC") {
        assert_eq!(Some(p), gs1(vec![], "91ABC"));
    }
}

#[test]
fn an_unknown_ai_does_not_rescue_an_earlier_error() {
    for text in [
        "]C1010950110153091XYZ".to_string(),
        format!("]C110{}{GS}91X", "A".repeat(21)),
        format!("]C1422DE{GS}91X"),
    ] {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
}

#[test]
fn gs1_values_are_never_trimmed_or_cased() {
    // Characters of the GS1 alphanumeric set, mixed case.
    assert_eq!(
        parse_checked("QR", &format!("]Q310lot-A/b{GS}21aBc%_")),
        gs1(vec![ai("10", "lot-A/b"), ai("21", "aBc%_")], "")
    );
    // Spaces are not in that set and the doc does not say whether the set is
    // checked: refusal is fine, a trimmed value is not.
    for (text, value) in [("]Q310 lot a ", " lot a "), ("]Q321SN1 ", "SN1 ")] {
        if let Some(p) = parse_checked("QR", text) {
            assert_eq!(p.elements[0].value, value, "{text:?} -> {p:?}");
        }
    }
}

#[test]
fn identifier_alone_is_exact_or_absent() {
    for sid in GS1_IDS {
        if let Some(p) = parse_checked("Code128", sid) {
            assert_eq!(p, gs1(vec![], "").expect("some"), "{sid:?}");
            assert_eq!((p.syntax, p.basis), (Syntax::Gs1, Basis::Declared));
        }
    }
}
