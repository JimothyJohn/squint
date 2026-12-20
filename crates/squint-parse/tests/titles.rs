//! Titles pinned against sources outside the crate, so a wrong entry in the
//! crate's own tables cannot pass by being compared with itself (the other
//! test files take expected titles from the crate's title functions).
//!
//! - Data identifiers: the two titles docs/parse.md quotes (1P, S). The other
//!   MH10.8.2 titles are not independently checked here.
//! - Application identifiers: the data titles in the GS1 Barcode Syntax
//!   Dictionary, gs1/gs1-syntax-dictionary `gs1-syntax-dictionary.txt`,
//!   commit d8d212a (2026-12-16), for every AI in the doc's table.

mod common;

use common::*;
use squint_parse::{application_identifier_title, data_identifier_title, parse_prefix, GS};

const DI_TITLES: [(&str, &str); 2] = [
    ("1P", "Item identification code assigned by supplier"),
    ("S", "Serial number assigned by supplier"),
];

const AI_TITLES: [(&str, &str); 17] = [
    ("00", "SSCC"),
    ("01", "GTIN"),
    ("02", "CONTENT"),
    ("10", "BATCH/LOT"),
    ("11", "PROD DATE"),
    ("13", "PACK DATE"),
    ("15", "BEST BEFORE or BEST BY"),
    ("17", "USE BY or EXPIRY"),
    ("20", "IVN"),
    ("21", "SERIAL"),
    ("240", "ADDITIONAL ID"),
    ("241", "CUST. PART No."),
    ("250", "SECONDARY SERIAL"),
    ("30", "VAR. COUNT"),
    ("37", "COUNT"),
    ("400", "ORDER NUMBER"),
    ("422", "ORIGIN"),
];

#[test]
fn data_identifier_titles_quoted_in_the_doc() {
    for (id, title) in DI_TITLES {
        assert_eq!(
            data_identifier_title(id).map(|t| t.to_string()).as_deref(),
            Some(title),
            "{id}"
        );
    }
    // And on the elements of a declared message.
    let p = parse_checked("DataMatrix", &msg06(&["1PABC-123", "S0042"])).expect("parses");
    let got: Vec<_> = p.elements.iter().map(|e| e.title.as_deref()).collect();
    assert_eq!(got, [Some(DI_TITLES[0].1), Some(DI_TITLES[1].1)]);
}

#[test]
fn application_identifier_titles_match_the_gs1_dictionary() {
    let wrong: Vec<String> = AI_TITLES
        .iter()
        .filter_map(|(id, want)| {
            let got = application_identifier_title(id).map(|t| t.to_string());
            (got.as_deref() != Some(*want)).then(|| format!("{id}: got {got:?}, GS1 {want:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn ai_titles_reach_the_elements() {
    // AIs whose table entry is checked above; this only shows the titles
    // reach the elements.
    let text = format!("]C101{GTIN}10LOT{GS}21SN1{GS}400PO-1");
    let p = parse_checked("Code128", &text).expect("parses");
    let got: Vec<_> = p
        .elements
        .iter()
        .map(|e| (e.id.as_str(), e.title.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            ("01", Some("GTIN")),
            ("10", Some("BATCH/LOT")),
            ("21", Some("SERIAL")),
            ("400", Some("ORDER NUMBER")),
        ]
    );
}

#[test]
fn identifiers_outside_the_tables_have_no_title() {
    for id in ["91", "99", "7003", "", "0", "001", "1"] {
        assert_eq!(
            application_identifier_title(id).map(|t| t.to_string()),
            None,
            "{id:?}"
        );
    }
    for id in ["", "1", "p", "1p", "1234P", "[)>"] {
        assert_eq!(
            data_identifier_title(id).map(|t| t.to_string()),
            None,
            "{id:?}"
        );
    }
}

#[test]
fn a_prefix_reading_has_no_title_even_where_the_table_has_one() {
    let p = parse_prefix("Code128", "1PABC-123").expect("parses");
    assert_eq!(p.elements[0].title, None, "{p:?}");
    assert!(data_identifier_title("1P").is_some());
}
