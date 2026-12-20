//! GS1 element strings, black-box against docs/parse.md: only behind the AIM
//! symbology identifier that belongs to the symbol's own symbology (`]C1`
//! Code128, `]d2` DataMatrix, `]Q3` QR, `]e0` DataBar/DataBarExpanded);
//! predefined-length data runs into the next AI, other data ends at GS or the
//! end; too long, too short, non-digits, or other data that is not printable
//! ASCII without space fail the whole parse; 00/01/02 need a correct check
//! digit; text that does not start with a table AI stops the parse with the
//! rest returned untouched, and is no parse when it comes before any element.

mod common;

use common::*;
use squint_parse::{Basis, Syntax, EOT, GS, RS};

/// The identifier and the first symbology it belongs to.
fn pairs() -> Vec<(&'static str, &'static str)> {
    GS1_IDS
        .iter()
        .flat_map(|(id, syms)| syms.iter().map(move |s| (*id, *s)))
        .collect()
}

#[test]
fn the_check_digit_helper_agrees_with_published_examples() {
    // GS1's example GTIN and SSCC, and the SSCC these tests use.
    assert_eq!(gs1_check_digit("0950110153000"), '3');
    assert_eq!(gs1_check_digit("10614141123456789"), '7');
    assert_eq!(with_check("00095011015300000"), SSCC);
    assert_eq!(with_check(&GTIN[..13]), GTIN);
    assert_ne!(with_check(&GTIN_BAD[..13]), GTIN_BAD);
}

#[test]
fn each_gs1_identifier_declares_gs1_on_its_own_symbology() {
    for (sid, sym) in pairs() {
        let text = format!("{sid}01{GTIN}");
        assert_eq!(
            parse_checked(sym, &text),
            gs1(vec![ai("01", GTIN)], ""),
            "{sym} {text:?}"
        );
    }
}

#[test]
fn a_gs1_identifier_on_another_symbology_is_data() {
    for (sid, _) in GS1_IDS {
        let text = format!("{sid}01{GTIN}");
        for sym in all_symbologies() {
            if declares_gs1(sym, &text) {
                continue;
            }
            assert_eq!(parse_checked(sym, &text), None, "{sym} {text:?}");
        }
    }
    // The coordinator's example, and the reverse pairings spelled out.
    for (sym, text) in [
        ("QR", format!("]C101{GTIN}")),
        ("Code128", format!("]Q301{GTIN}")),
        ("Code128", format!("]d201{GTIN}")),
        ("DataMatrix", format!("]C101{GTIN}")),
        ("DataMatrix", format!("]e001{GTIN}")),
        ("QR", format!("]d201{GTIN}")),
        ("Code39", format!("]C101{GTIN}")),
        ("EAN13", format!("]e001{GTIN}")),
    ] {
        assert_eq!(parse_checked(sym, &text), None, "{sym} {text:?}");
    }
}

#[test]
fn j1_and_other_identifiers_are_not_gs1() {
    for sid in [
        "]J1", "]J0", "]C0", "]C2", "]C4", "]d1", "]d0", "]Q1", "]Q0", "]e1", "]e2", "]E0", "]c1",
        "]D2", "]q3", "]E4", "]I1", "]C", "]", "C1", " ]C1",
    ] {
        let text = format!("{sid}01{GTIN}");
        for sym in all_symbologies() {
            let p = parse_checked(sym, &text);
            assert_eq!(p, None, "{sym} {text:?} -> {p:?}");
        }
    }
}

#[test]
fn a_digit_string_without_an_identifier_is_never_gs1() {
    for text in [
        format!("01{GTIN}"),
        format!("01{GTIN}17261231"),
        format!("01{GTIN}10LOT{GS}21SN1"),
        format!("00{SSCC}"),
        format!("{GS}01{GTIN}"),
        "4220276".to_string(),
    ] {
        for sym in all_symbologies() {
            assert_eq!(parse_checked(sym, &text), None, "{sym} {text:?}");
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
    let text = format!("]C100{SSCC}202611261231");
    assert_eq!(
        parse_checked("Code128", &text),
        gs1(vec![ai("00", SSCC), ai("20", "26"), ai("11", "261231")], "")
    );
}

#[test]
fn every_fixed_length_ai_in_a_run() {
    let run = format!("00{SSCC}01{GTIN}02{GTIN}11260101130202151526030317260430");
    // 20, then 422 with four digits before the GS: too long.
    let text = format!("]d2{run}20994222761{GS}10L1");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
    let text = format!("]d2{run}2099422276{GS}10L1");
    assert_eq!(
        parse_checked("DataMatrix", &text),
        gs1(
            vec![
                ai("00", SSCC),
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
    // A trailing GS ends the last element and adds nothing.
    assert_eq!(
        parse_checked("DataBar", &format!("]e010A{GS}")),
        gs1(vec![ai("10", "A")], "")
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
fn other_data_must_be_printable_ascii_without_space() {
    for value in [
        " lot", "lot a", "lot ", "A\tB", "A\u{7f}", "é", "Ａ", "A\u{0}B", "A\u{a0}", "😀",
        "A\u{1e}",
    ] {
        for ai_id in ["10", "21", "240", "400"] {
            let text = format!("]C1{ai_id}{value}");
            assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
            // After a good element too.
            let text = format!("]C101{GTIN}{ai_id}{value}");
            assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
        }
    }
    // The ends of the range are fine.
    assert_eq!(
        parse_checked("QR", &format!("]Q310!~{GS}21\"/%_")),
        gs1(vec![ai("10", "!~"), ai("21", "\"/%_")], "")
    );
}

#[test]
fn values_are_never_trimmed_or_cased() {
    assert_eq!(
        parse_checked("QR", &format!("]Q310lot-A/b{GS}21aBc%_")),
        gs1(vec![ai("10", "lot-A/b"), ai("21", "aBc%_")], "")
    );
}

#[test]
fn a_wrong_check_digit_fails_the_whole_parse() {
    let sscc_bad = format!(
        "{}{}",
        &SSCC[..17],
        (b'0' + (SSCC.as_bytes()[17] - b'0' + 1) % 10) as char
    );
    for text in [
        format!("]C101{GTIN_BAD}"),
        format!("]C102{GTIN_BAD}3712"),
        format!("]C100{sscc_bad}"),
        // After good elements, and before ones that would be fine.
        format!("]C110LOT{GS}01{GTIN_BAD}"),
        format!("]C101{GTIN}02{GTIN_BAD}3712"),
        format!("]C100{sscc_bad}01{GTIN}"),
    ] {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
    let text = format!("{HEADER}05{GS}01{GTIN_BAD}{RS}{EOT}");
    assert_eq!(parse_checked("DataMatrix", &text), None, "{text:?}");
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
    fn digits(&mut self, n: usize) -> String {
        (0..n)
            .map(|_| char::from(b'0' + (self.next() % 10) as u8))
            .collect()
    }
}

/// For a random body, exactly one of the ten final digits parses, and it is
/// the one the GS1 algorithm gives.
#[test]
fn exactly_one_final_digit_parses_for_any_body() {
    let mut rng = Rng(0x00c0_ffee_0000_0101);
    for (id, body_len) in [("01", 13), ("02", 13), ("00", 17)] {
        for _ in 0..500 {
            let body = rng.digits(body_len);
            let ok: Vec<char> = ('0'..='9')
                .filter(|d| {
                    let v = format!("{body}{d}");
                    let text = format!("]C1{id}{v}");
                    let p = parse_checked("Code128", &text);
                    if let Some(p) = &p {
                        assert_eq!(p.elements, [ai(id, &v)], "{text:?}");
                    }
                    p.is_some()
                })
                .collect();
            assert_eq!(
                ok,
                [gs1_check_digit(&body)],
                "AI {id} body {body}: digits that parse"
            );
        }
    }
}

#[test]
fn text_that_is_not_a_table_ai_stops_with_the_rest_untouched() {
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
    // Not an AI at all: still the rest (doc: "Text that does not start with
    // an identifier from the table").
    assert_eq!(
        parse_checked("QR", &format!("]Q310A{GS}[)>")),
        gs1(vec![ai("10", "A")], "[)>")
    );
    assert_eq!(
        parse_checked("QR", &format!("]Q301{GTIN}X")),
        gs1(vec![ai("01", GTIN)], "X")
    );
}

#[test]
fn a_stop_before_any_element_is_no_parse() {
    for (sid, sym) in pairs() {
        for tail in [
            "91ABC",
            "X",
            "[)>",
            "é",
            "7003260101",
            "\u{1d}0109501101530003",
        ] {
            let text = format!("{sid}{tail}");
            assert_eq!(parse_checked(sym, &text), None, "{sym} {text:?}");
        }
    }
}

#[test]
fn an_unknown_ai_does_not_rescue_an_earlier_error() {
    for text in [
        "]C1010950110153091XYZ".to_string(),
        format!("]C110{}{GS}91X", "A".repeat(21)),
        format!("]C1422DE{GS}91X"),
        format!("]C101{GTIN_BAD}91X"),
    ] {
        assert_eq!(parse_checked("Code128", &text), None, "{text:?}");
    }
}

#[test]
fn identifier_alone_is_no_parse() {
    for (sid, sym) in pairs() {
        let p = parse_checked(sym, sid);
        assert_eq!(p, None, "{sym} {sid:?}");
    }
}

#[test]
fn gs1_results_are_declared() {
    let p = parse_checked("Code128", &format!("]C101{GTIN}")).expect("parses");
    assert_eq!((p.syntax, p.basis), (Syntax::Gs1, Basis::Declared));
}
