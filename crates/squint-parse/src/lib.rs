//! Syntax-level parsing of decoded barcode text.
//!
//! `squint-core` reports a symbology and a string and attaches no meaning to
//! either. This crate is the optional next step: where the string follows a
//! published data syntax, it is split into the data elements that syntax
//! declares. It knows three syntaxes and nothing about any object:
//!
//! * **ISO/IEC 15434** message envelopes (`[)>` RS, then formats), with format
//!   `06` (ASC MH10 data identifiers) and format `05` (GS1 application
//!   identifiers) split into elements. Other formats are kept whole.
//! * **GS1 element strings**, when the read says it is GS1 data: an AIM
//!   symbology identifier (`]C1`, `]d2`, `]Q3`, `]e0`, `]J1`) at the start.
//! * **A single ASC MH10 data identifier** in front of the data of a linear
//!   or DataMatrix code (`1P` + part number, `S` + serial). Nothing in such a code says it
//!   uses data identifiers, so this is reported with [`Basis::Prefix`]: a
//!   reading the consumer may accept or refuse, never a declared fact.
//!
//! The rule is the core's: **exact or absent**. Text that does not follow a
//! syntax to the letter gives `None`, and an element this crate cannot bound
//! (an application identifier outside its table) ends the parse with the rest
//! returned untouched in [`Parsed::rest`]. Values are never trimmed, cased or
//! repaired.

mod di;
mod gs1;
mod iso15434;

use serde::{Deserialize, Serialize};

pub use di::data_identifier_title;
pub use gs1::application_identifier_title;

/// Group separator: between data elements.
pub const GS: char = '\u{1d}';
/// Record separator: ends an ISO/IEC 15434 format.
pub const RS: char = '\u{1e}';
/// End of transmission: ends an ISO/IEC 15434 message.
pub const EOT: char = '\u{04}';

/// Which syntax the text followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Syntax {
    /// An ISO/IEC 15434 message.
    Iso15434,
    /// A GS1 element string (application identifiers).
    Gs1,
    /// One ASC MH10 data identifier in front of the data.
    DataIdentifier,
}

/// Why the text was read that way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// The data says so itself: a 15434 header, or a GS1 symbology identifier.
    Declared,
    /// The text only starts like a data identifier. A bare serial or part
    /// number can start the same way; the consumer decides.
    Prefix,
}

/// Which identifier scheme an element's `id` belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// ASC MH10 data identifier (ANSI MH10.8.2), e.g. `1P`, `S`.
    Di,
    /// GS1 application identifier, e.g. `01`, `21`.
    Ai,
    /// A whole 15434 format this crate does not split; `id` is its number.
    Format,
}

/// One data element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    pub scheme: Scheme,
    /// The identifier exactly as it appeared.
    pub id: String,
    /// The data that followed it, untouched.
    pub value: String,
    /// The identifier's title in its standard, where this crate lists it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The result of a parse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parsed {
    pub syntax: Syntax,
    pub basis: Basis,
    /// Elements in the order they appeared.
    pub elements: Vec<Element>,
    /// Text after the last element that could be bounded. Empty when the
    /// whole string was consumed.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub rest: String,
}

/// Parses the text of one decoded symbol. `symbology` is the name
/// `squint-core` reports (`Code128`, `DataMatrix`, …); it only decides whether
/// the single-data-identifier reading is tried: Code 128, Code 39, Code 93 and
/// DataMatrix, the symbologies component labels use for one bare field.
///
/// Returns `None` when the text follows none of the syntaxes.
pub fn parse(symbology: &str, text: &str) -> Option<Parsed> {
    if let Some(body) = text.strip_prefix(iso15434::HEADER) {
        return iso15434::parse(body);
    }
    if let Some(body) = gs1::strip_symbology_identifier(text) {
        return gs1::parse(body, Basis::Declared);
    }
    if carries_single_field(symbology) {
        return di::parse_single(text);
    }
    None
}

fn carries_single_field(symbology: &str) -> bool {
    matches!(symbology, "Code128" | "Code39" | "Code93" | "DataMatrix")
}
