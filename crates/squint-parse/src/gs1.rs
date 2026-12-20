//! GS1 element strings: application identifiers (AIs) followed by data.
//!
//! An AI is two to four digits and decides the length of its data. Data of a
//! fixed length runs straight into the next AI; data of a variable length ends
//! at a GS (how a decoder reports FNC1) or at the end of the string. Splitting
//! an AI from its data needs the AI's definition, so parsing stops at the
//! first AI outside [`TABLE`] and returns everything from there untouched.

use crate::{Basis, Element, Parsed, Scheme, Syntax, GS};

/// AIM symbology identifiers that mark GS1 data: GS1-128, GS1 DataMatrix,
/// GS1 QR Code, GS1 DataBar, GS1 DotCode.
const IDENTIFIERS: &[&str] = &["]C1", "]d2", "]Q3", "]e0", "]J1"];

pub fn strip_symbology_identifier(text: &str) -> Option<&str> {
    IDENTIFIERS.iter().find_map(|id| text.strip_prefix(id))
}

#[derive(Clone, Copy)]
enum Len {
    /// Exactly this many characters; no separator needed after it.
    Fixed(usize),
    /// One to this many characters, ended by GS or the end of the string.
    UpTo(usize),
}

struct Ai {
    id: &'static str,
    title: &'static str,
    len: Len,
    numeric: bool,
}

const fn ai(id: &'static str, title: &'static str, len: Len, numeric: bool) -> Ai {
    Ai {
        id,
        title,
        len,
        numeric,
    }
}

/// The AIs this crate can bound, with their GS1 data titles. A subset of the
/// GS1 General Specifications: identification, lot, serial, dates, counts and
/// origin, which is what part and component labels carry.
const TABLE: &[Ai] = &[
    ai("00", "SSCC", Len::Fixed(18), true),
    ai("01", "GTIN", Len::Fixed(14), true),
    ai("02", "CONTENT", Len::Fixed(14), true),
    ai("10", "BATCH/LOT", Len::UpTo(20), false),
    ai("11", "PROD DATE", Len::Fixed(6), true),
    ai("13", "PACK DATE", Len::Fixed(6), true),
    ai("15", "BEST BEFORE or BEST BY", Len::Fixed(6), true),
    ai("17", "USE BY OR EXPIRY", Len::Fixed(6), true),
    ai("20", "VARIANT", Len::Fixed(2), true),
    ai("21", "SERIAL", Len::UpTo(20), false),
    ai("240", "ADDITIONAL ID", Len::UpTo(30), false),
    ai("241", "CUST. PART No.", Len::UpTo(30), false),
    ai("250", "SECONDARY SERIAL", Len::UpTo(30), false),
    ai("30", "VAR. COUNT", Len::UpTo(8), true),
    ai("37", "COUNT", Len::UpTo(8), true),
    ai("400", "ORDER NUMBER", Len::UpTo(30), false),
    ai("422", "ORIGIN", Len::Fixed(3), true),
];

/// GS1 General Specifications, "element strings with predefined length using
/// GS1 Application Identifiers": decided by the AI's first two digits. Every
/// other AI needs a separator after its data, even when that data has a fixed
/// length (422).
fn predefined(id: &str) -> bool {
    matches!(
        &id[..2],
        "00" | "01"
            | "02"
            | "03"
            | "04"
            | "11"
            | "12"
            | "13"
            | "14"
            | "15"
            | "16"
            | "17"
            | "18"
            | "19"
            | "20"
            | "31"
            | "32"
            | "33"
            | "34"
            | "35"
            | "36"
            | "41"
    )
}

/// The GS1 data title of an application identifier, where this crate lists it.
pub fn application_identifier_title(id: &str) -> Option<&'static str> {
    TABLE.iter().find(|a| a.id == id).map(|a| a.title)
}

/// GS1 data is the printable subset of ISO/IEC 646 (GS1 General
/// Specifications, character set 82); numeric AIs take digits only.
fn valid(value: &str, numeric: bool) -> bool {
    if numeric {
        value.bytes().all(|b| b.is_ascii_digit())
    } else {
        value.bytes().all(|b| b.is_ascii_graphic())
    }
}

pub fn parse(mut text: &str, basis: Basis) -> Option<Parsed> {
    let mut elements = Vec::new();
    while !text.is_empty() {
        let Some(def) = TABLE.iter().find(|a| text.starts_with(a.id)) else {
            break;
        };
        let data = &text[def.id.len()..];
        let (value, after) = match def.len {
            Len::Fixed(n) => {
                let value = data.get(..n)?;
                let after = &data[n..];
                match after.strip_prefix(GS) {
                    Some(next) => (value, next),
                    // Only AIs of predefined length may run into the next one.
                    None if after.is_empty() || predefined(def.id) => (value, after),
                    None => return None,
                }
            }
            Len::UpTo(max) => {
                let (value, after) = data.split_once(GS).unwrap_or((data, ""));
                if value.is_empty() || value.len() > max {
                    return None;
                }
                (value, after)
            }
        };
        if !valid(value, def.numeric) {
            return None;
        }
        elements.push(Element {
            scheme: Scheme::Ai,
            id: def.id.to_string(),
            value: value.to_string(),
            title: Some(def.title.to_string()),
        });
        text = after;
    }
    if elements.is_empty() {
        return None;
    }
    Some(Parsed {
        syntax: Syntax::Gs1,
        basis,
        elements,
        rest: text.to_string(),
    })
}
