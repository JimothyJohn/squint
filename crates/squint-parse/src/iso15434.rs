//! ISO/IEC 15434 message envelope.
//!
//! ```text
//! [)> RS  06 GS <DI><data> GS <DI><data> … RS  EOT
//!         05 GS <AI><data> GS <AI><data> … RS
//! ```
//!
//! A message may carry several formats, each ended by RS; EOT ends the
//! message. Decoders and label printers often drop the trailing RS and EOT, so
//! a message that simply stops is accepted. Anything after EOT is not.

use crate::{di, gs1, Basis, Element, Parsed, Scheme, Syntax, EOT, GS, RS};

pub const HEADER: &str = "[)>\u{1e}";

pub fn parse(body: &str) -> Option<Parsed> {
    let body = match body.split_once(EOT) {
        Some((before, "")) => before,
        Some(_) => return None,
        None => body,
    };
    let body = body.strip_suffix(RS).unwrap_or(body);
    if body.is_empty() {
        return None;
    }
    let mut elements = Vec::new();
    let mut rest = String::new();
    let mut formats = body.split(RS).peekable();
    while let Some(format) = formats.next() {
        let number = format.get(..2)?;
        if !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let data = &format[2..];
        match number {
            "06" => {
                let fields = data.strip_prefix(GS)?;
                for field in fields.split(GS) {
                    elements.push(di::element(field)?);
                }
            }
            "05" => {
                let fields = data.strip_prefix(GS)?;
                let parsed = gs1::parse(fields, Basis::Declared)?;
                elements.extend(parsed.elements);
                if !parsed.rest.is_empty() {
                    // An application identifier outside the table: stop here
                    // and hand back everything from it on.
                    rest = parsed.rest;
                    for later in formats.by_ref() {
                        rest.push(RS);
                        rest.push_str(later);
                    }
                    break;
                }
            }
            _ => elements.push(Element {
                scheme: Scheme::Format,
                id: number.to_string(),
                value: data.to_string(),
                title: None,
            }),
        }
    }
    Some(Parsed {
        syntax: Syntax::Iso15434,
        basis: Basis::Declared,
        elements,
        rest,
    })
}
