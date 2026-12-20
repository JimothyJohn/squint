//! Helpers for the `squint-parse` black-box tests: element builders and the
//! invariants every `Some` result must satisfy, all taken from `docs/parse.md`.

#![allow(dead_code)]

use squint_parse::{
    application_identifier_title, data_identifier_title, parse, Basis, Element, Parsed, Scheme,
    Syntax, EOT, GS, RS,
};

/// `[)>` RS: the ISO/IEC 15434 message header.
pub const HEADER: &str = "[)>\u{1e}";

/// The symbologies the single-data-identifier reading is tried on.
pub const DI_SYMBOLOGIES: [&str; 4] = ["Code128", "Code39", "Code93", "DataMatrix"];

/// README symbology names it is never tried on.
pub const OTHER_SYMBOLOGIES: [&str; 14] = [
    "EAN13",
    "EAN8",
    "UPCA",
    "UPCE",
    "ITF",
    "Codabar",
    "DataBar",
    "DataBarExpanded",
    "QR",
    "MicroQR",
    "rMQR",
    "PDF417",
    "Aztec",
    "MaxiCode",
];

/// The data identifiers docs/parse.md lists for the single-prefix reading.
pub const LISTED_DIS: [&str; 23] = [
    "P", "1P", "2P", "20P", "30P", "S", "1S", "3S", "11S", "T", "1T", "D", "9D", "10D", "12D",
    "14D", "16D", "Q", "V", "1V", "4L", "K", "1K",
];

/// The AIM symbology identifiers docs/parse.md lists for GS1 data.
pub const GS1_IDS: [&str; 5] = ["]C1", "]d2", "]Q3", "]e0", "]J1"];

/// The application identifier table in docs/parse.md, with each AI's data
/// format per the GS1 General Specifications: (ai, numeric, min, max).
pub const AI_TABLE: [(&str, bool, usize, usize); 17] = [
    ("00", true, 18, 18),
    ("01", true, 14, 14),
    ("02", true, 14, 14),
    ("10", false, 1, 20),
    ("11", true, 6, 6),
    ("13", true, 6, 6),
    ("15", true, 6, 6),
    ("17", true, 6, 6),
    ("20", true, 2, 2),
    ("21", false, 1, 20),
    ("240", false, 1, 30),
    ("241", false, 1, 30),
    ("250", false, 1, 30),
    ("30", true, 1, 8),
    ("37", true, 1, 8),
    ("400", false, 1, 30),
    ("422", true, 3, 3),
];

/// A made-up GTIN-14 with a valid check digit.
pub const GTIN: &str = "09501101530003";

pub fn di(id: &str, value: &str) -> Element {
    Element {
        scheme: Scheme::Di,
        id: id.into(),
        value: value.into(),
        title: data_identifier_title(id).map(|t| t.to_string()),
    }
}

pub fn ai(id: &str, value: &str) -> Element {
    Element {
        scheme: Scheme::Ai,
        id: id.into(),
        value: value.into(),
        title: application_identifier_title(id).map(|t| t.to_string()),
    }
}

pub fn parsed(syntax: Syntax, basis: Basis, elements: Vec<Element>, rest: &str) -> Parsed {
    Parsed {
        syntax,
        basis,
        elements,
        rest: rest.into(),
    }
}

pub fn iso(elements: Vec<Element>) -> Option<Parsed> {
    Some(parsed(Syntax::Iso15434, Basis::Declared, elements, ""))
}

pub fn gs1(elements: Vec<Element>, rest: &str) -> Option<Parsed> {
    Some(parsed(Syntax::Gs1, Basis::Declared, elements, rest))
}

pub fn prefix(id: &str, value: &str) -> Option<Parsed> {
    Some(parsed(
        Syntax::DataIdentifier,
        Basis::Prefix,
        vec![di(id, value)],
        "",
    ))
}

/// One ISO/IEC 15434 format 06 message: header, `06` GS fields, RS EOT.
pub fn msg06(fields: &[&str]) -> String {
    format!("{HEADER}06{GS}{}{RS}{EOT}", fields.join(&GS.to_string()))
}

/// Runs every input, collecting each kind of violation once (with its first
/// example) instead of stopping at the first, and fails listing them all.
#[derive(Default)]
pub struct Sweep {
    found: std::collections::BTreeMap<String, String>,
    pub some: [usize; 3],
}

impl Sweep {
    pub fn run(&mut self, symbology: &str, text: &str) {
        let p = parse(symbology, text);
        if p != parse(symbology, text) {
            self.found
                .entry("not deterministic".into())
                .or_insert(format!("{symbology} {text:?}"));
        }
        if let Some(p) = p {
            self.some[match p.syntax {
                Syntax::Iso15434 => 0,
                Syntax::Gs1 => 1,
                Syntax::DataIdentifier => 2,
            }] += 1;
            for v in violations(symbology, text, &p) {
                // The kind is the message up to its first quote or colon.
                let kind = v.split(['"', ':']).next().unwrap_or("").trim().to_string();
                self.found
                    .entry(kind)
                    .or_insert(format!("{v}\n    {symbology} {text:?}\n    -> {p:?}"));
            }
        }
    }

    pub fn assert_clean(&self) {
        assert!(
            self.found.is_empty(),
            "{} kind(s) of violation:\n{}",
            self.found.len(),
            self.found
                .values()
                .map(|v| format!("- {v}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// Parses and checks the doc's invariants on any `Some`, with a message
/// naming the input.
pub fn parse_checked(symbology: &str, text: &str) -> Option<Parsed> {
    let p = parse(symbology, text);
    let again = parse(symbology, text);
    assert_eq!(p, again, "not deterministic for {symbology} {text:?}");
    if let Some(p) = &p {
        let v = violations(symbology, text, p);
        assert!(
            v.is_empty(),
            "{symbology} {text:?} -> {p:?}\n{}",
            v.join("\n")
        );
    }
    p
}

/// What docs/parse.md rules out for any result, whatever the input.
pub fn violations(symbology: &str, text: &str, p: &Parsed) -> Vec<String> {
    let mut e = Vec::new();
    match p.syntax {
        Syntax::Iso15434 => {
            if !text.starts_with(HEADER) {
                e.push("iso15434 without the [)> RS header".into());
            }
            if p.basis != Basis::Declared {
                e.push("iso15434 basis is not declared".into());
            }
        }
        Syntax::Gs1 => {
            if !GS1_IDS.iter().any(|s| text.starts_with(s)) {
                e.push("gs1 without a GS1 symbology identifier at the start".into());
            }
            if p.basis != Basis::Declared {
                e.push("gs1 basis is not declared".into());
            }
            if p.elements.iter().any(|el| el.scheme != Scheme::Ai) {
                e.push("gs1 element that is not an ai".into());
            }
        }
        Syntax::DataIdentifier => {
            if !DI_SYMBOLOGIES.contains(&symbology) {
                e.push("data_identifier on a symbology not listed for it".into());
            }
            if p.basis != Basis::Prefix {
                e.push("data_identifier basis is not prefix".into());
            }
            if p.elements.len() != 1 {
                e.push("data_identifier with other than one element".into());
            }
            if !p.rest.is_empty() {
                e.push("data_identifier with a rest".into());
            }
            for el in &p.elements {
                if el.scheme != Scheme::Di || !LISTED_DIS.contains(&el.id.as_str()) {
                    e.push(format!("prefix element {:?} not a listed di", el.id));
                }
                if format!("{}{}", el.id, el.value) != text {
                    e.push("prefix element is not exactly the text".into());
                }
                if el.value.chars().any(char::is_control) {
                    e.push("prefix value holds a control character".into());
                }
            }
        }
    }
    if !text.ends_with(p.rest.as_str()) {
        e.push(format!("rest {:?} is not the end of the text", p.rest));
    }
    // Elements appear in the text, in order, exactly as given.
    let mut from = 0;
    for el in &p.elements {
        let whole = format!("{}{}", el.id, el.value);
        let needle = if el.scheme == Scheme::Format {
            el.value.as_str()
        } else {
            whole.as_str()
        };
        match text.get(from..).and_then(|t| t.find(needle)) {
            Some(at) => from += at + needle.len(),
            None => e.push(format!(
                "element {el:?} is not in the text after byte {from}"
            )),
        }
        match el.scheme {
            Scheme::Di => {
                let b = el.id.as_bytes();
                let n = b.len();
                let ok = (1..=4).contains(&n)
                    && b[n - 1].is_ascii_uppercase()
                    && b[..n - 1].iter().all(u8::is_ascii_digit);
                if !ok {
                    e.push(format!("di id {:?} is not 0-3 digits and a capital", el.id));
                }
                let want = data_identifier_title(&el.id).map(|t| t.to_string());
                if el.title != want {
                    e.push(format!(
                        "di {:?} title {:?}, table {want:?}",
                        el.id, el.title
                    ));
                }
                if el.value.contains([GS, RS, EOT]) {
                    e.push(format!("di value {:?} holds a separator", el.value));
                }
            }
            Scheme::Ai => match AI_TABLE.iter().find(|(a, ..)| *a == el.id) {
                None => e.push(format!("ai {:?} is not in the table", el.id)),
                Some(&(_, numeric, min, max)) => {
                    let n = el.value.chars().count();
                    if n < min || n > max {
                        e.push(format!("ai {} value {:?} length {n}", el.id, el.value));
                    }
                    if numeric && !el.value.bytes().all(|b| b.is_ascii_digit()) {
                        e.push(format!("ai {} value {:?} not digits", el.id, el.value));
                    }
                    if el.value.contains([GS, RS, EOT]) {
                        e.push(format!("ai value {:?} holds a separator", el.value));
                    }
                    let want = application_identifier_title(&el.id).map(|t| t.to_string());
                    if el.title != want {
                        e.push(format!(
                            "ai {:?} title {:?}, table {want:?}",
                            el.id, el.title
                        ));
                    }
                }
            },
            Scheme::Format => {
                if p.syntax != Syntax::Iso15434 {
                    e.push("format element outside a 15434 message".into());
                }
                if el.id.len() != 2 || !el.id.bytes().all(|b| b.is_ascii_digit()) {
                    e.push(format!("format id {:?} is not two digits", el.id));
                }
                if matches!(el.id.as_str(), "05" | "06") {
                    e.push(format!("format {} kept whole instead of split", el.id));
                }
                if el.value.contains([RS, EOT]) {
                    e.push(format!("format value {:?} runs past RS/EOT", el.value));
                }
            }
        }
    }
    e
}
