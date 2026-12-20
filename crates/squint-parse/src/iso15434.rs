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

pub fn parse(message: &str) -> Option<Parsed> {
    let body = match message.split_once(EOT) {
        Some((before, "")) => before,
        Some(_) => return None,
        None => message,
    };
    let body = body.strip_suffix(RS).unwrap_or(body);
    if body.is_empty() {
        return None;
    }
    let mut elements = Vec::new();
    let mut rest = "";
    // Byte offset in `message` just past the format being read.
    let mut end = 0;
    for format in body.split(RS) {
        end += format.len();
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
                    // An application identifier outside the table: stop, and
                    // hand back the message from it on, trailer included.
                    rest = &message[end - parsed.rest.len()..];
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
        end += RS.len_utf8();
    }
    Some(Parsed {
        syntax: Syntax::Iso15434,
        basis: Basis::Declared,
        elements,
        rest: rest.to_string(),
    })
}
