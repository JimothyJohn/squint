//! ASC MH10 data identifiers (ANSI MH10.8.2).
//!
//! An identifier is one letter, optionally preceded by up to three digits:
//! `S`, `1P`, `30P`. Inside a 15434 format 06 every field starts with one, so
//! any well-formed identifier is accepted there. On its own in front of a
//! linear code's data the same shape is only a guess, so that reading is
//! limited to the identifiers listed in [`TITLES`].

use crate::{Basis, Element, Parsed, Scheme, Syntax};

/// Meanings from ANSI MH10.8.2-2021 (the 2025-09-09 update of the data
/// identifier list), shortened, for the identifiers that turn up on part and
/// component labels. Not the whole standard. An issuer may use an identifier
/// its own way; the title is the standard's meaning, not the label's.
const TITLES: &[(&str, &str)] = &[
    ("P", "Item identification code assigned by customer"),
    ("1P", "Item identification code assigned by supplier"),
    ("2P", "Revision level of the item"),
    (
        "20P",
        "Additional item identification, first level, customer assigned",
    ),
    (
        "30P",
        "Additional item identification, first level, supplier assigned",
    ),
    ("S", "Serial number assigned by supplier"),
    ("1S", "Additional lifetime code assigned by supplier"),
    ("3S", "Unique package identification assigned by supplier"),
    ("11S", "Fixed asset identification code"),
    (
        "T",
        "Traceability (lot, batch, heat) number assigned by customer",
    ),
    (
        "1T",
        "Traceability (lot, batch, heat) number assigned by supplier",
    ),
    ("D", "Date, YYMMDD"),
    ("9D", "Date, structure mutually defined"),
    ("10D", "Date, YYWW"),
    ("12D", "Date, YYYYMMDD"),
    ("14D", "Expiration date, YYYYMMDD"),
    ("16D", "Production date, YYYYMMDD"),
    ("Q", "Quantity"),
    ("V", "Supplier code assigned by customer"),
    ("1V", "Supplier code assigned by supplier"),
    ("4L", "Country of origin, ISO 3166 two-letter code"),
    ("K", "Order number assigned by customer"),
    ("1K", "Order number assigned by supplier"),
];

/// The title of a data identifier, where this crate lists it.
pub fn data_identifier_title(id: &str) -> Option<&'static str> {
    TITLES.iter().find(|(k, _)| *k == id).map(|(_, t)| *t)
}

/// Splits `field` into identifier and data. `None` if it does not start with
/// a well-formed identifier. The data may be empty: issuers send an
/// identifier with nothing after it for a field they leave blank.
fn split(field: &str) -> Option<(&str, &str)> {
    let digits = field.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 3 {
        return None;
    }
    let letter = *field.as_bytes().get(digits)?;
    if !letter.is_ascii_uppercase() {
        return None;
    }
    Some(field.split_at(digits + 1))
}

/// One field of a format 06 message.
pub fn element(field: &str) -> Option<Element> {
    let (id, value) = split(field)?;
    Some(Element {
        scheme: Scheme::Di,
        id: id.to_string(),
        value: value.to_string(),
        title: data_identifier_title(id).map(str::to_string),
    })
}

/// The whole text of a linear code read as one listed identifier plus data.
pub fn parse_single(text: &str) -> Option<Parsed> {
    let (id, value) = split(text)?;
    data_identifier_title(id)?;
    if value.is_empty() {
        return None;
    }
    // Data of a linear code is printable ASCII; control characters mean the
    // text is something else.
    if !value.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return None;
    }
    Some(Parsed {
        syntax: Syntax::DataIdentifier,
        basis: Basis::Prefix,
        elements: vec![Element {
            scheme: Scheme::Di,
            id: id.to_string(),
            value: value.to_string(),
            title: None,
        }],
        rest: String::new(),
    })
}
