//! Helpers for the `squint-parse` black-box tests: element builders, an
//! independent GS1 check digit, and the invariants every `Some` result must
//! satisfy, all taken from `docs/parse.md`.

#![allow(dead_code)]

use squint_parse::{
    application_identifier_title, data_identifier_title, parse, parse_prefix, Basis, Element,
    Parsed, Scheme, Syntax, EOT, GS, RS,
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

/// Every README symbology name, plus names that are none.
pub fn all_symbologies() -> Vec<&'static str> {
    DI_SYMBOLOGIES
        .iter()
        .chain(OTHER_SYMBOLOGIES.iter())
        .copied()
        .chain(["", "Unknown", "code128", "QRCode"])
        .collect()
}

/// The data identifiers docs/parse.md lists for the single-prefix reading.
pub const LISTED_DIS: [&str; 23] = [
    "P", "1P", "2P", "20P", "30P", "S", "1S", "3S", "11S", "T", "1T", "D", "9D", "10D", "12D",
    "14D", "16D", "Q", "V", "1V", "4L", "K", "1K",
];

/// docs/parse.md: each GS1 symbology identifier counts only on its own
/// symbology.
pub const GS1_IDS: [(&str, &[&str]); 4] = [
    ("]C1", &["Code128"]),
    ("]d2", &["DataMatrix"]),
    ("]Q3", &["QR"]),
    ("]e0", &["DataBar", "DataBarExpanded"]),
];

/// True when `text` starts with a GS1 identifier that belongs to `symbology`.
pub fn declares_gs1(symbology: &str, text: &str) -> bool {
    GS1_IDS
        .iter()
        .any(|(id, syms)| text.starts_with(id) && syms.contains(&symbology))
}

/// The application identifier table in docs/parse.md, with each AI's data
/// format from the GS1 Barcode Syntax Dictionary (gs1/gs1-syntax-dictionary,
/// commit d8d212a, 2026-12-16): (ai, numeric, min, max).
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

/// GS1 mod-10 check digit of a digit string (the data without its check
/// digit): weights 3, 1, 3, … from the right, check = (10 - sum % 10) % 10.
/// Written from the GS1 General Specifications' algorithm, independently of
/// the crate.
pub fn gs1_check_digit(body: &str) -> char {
    let sum: u32 = body
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    char::from(b'0' + ((10 - sum % 10) % 10) as u8)
}

/// `body` with its correct check digit appended.
pub fn with_check(body: &str) -> String {
    format!("{body}{}", gs1_check_digit(body))
}

/// The GS1 example GTIN-14 (valid check digit).
pub const GTIN: &str = "09501101530003";
/// The same GTIN with a wrong check digit.
pub const GTIN_BAD: &str = "09501101530001";
/// An SSCC with a valid check digit (asserted in `gs1.rs`).
pub const SSCC: &str = "000950110153000003";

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

/// A prefix reading: one untitled `di` element.
pub fn prefix(id: &str, value: &str) -> Option<Parsed> {
    Some(parsed(
        Syntax::DataIdentifier,
        Basis::Prefix,
        vec![Element {
            scheme: Scheme::Di,
            id: id.into(),
            value: value.into(),
            title: None,
        }],
        "",
    ))
}

/// One ISO/IEC 15434 format 06 message: header, `06` GS fields, RS EOT.
pub fn msg06(fields: &[&str]) -> String {
    format!("{HEADER}06{GS}{}{RS}{EOT}", fields.join(&GS.to_string()))
}

/// Runs every input through `parse` and `parse_prefix`, collecting each kind
/// of violation once (with its first example) instead of stopping at the
/// first, and fails listing them all.
#[derive(Default)]
pub struct Sweep {
    found: std::collections::BTreeMap<String, String>,
    /// Results per syntax: iso15434, gs1, data_identifier.
    pub some: [usize; 3],
}

impl Sweep {
    pub fn run(&mut self, symbology: &str, text: &str) {
        let p = parse(symbology, text);
        let q = parse_prefix(symbology, text);
        let mut v = Vec::new();
        if p != parse(symbology, text) || q != parse_prefix(symbology, text) {
            v.push("not deterministic".to_string());
        }
        if p.is_some() && q.is_some() {
            v.push("parse_prefix guessed at text parse accepts".to_string());
        }
        for (r, from_prefix) in [(&p, false), (&q, true)] {
            if let Some(r) = r {
                self.some[match r.syntax {
                    Syntax::Iso15434 => 0,
                    Syntax::Gs1 => 1,
                    Syntax::DataIdentifier => 2,
                }] += 1;
                v.extend(violations(symbology, text, r, from_prefix));
            }
        }
        for v in v {
            // The kind is the message up to its first quote or colon.
            let kind = v.split(['"', ':']).next().unwrap_or("").trim().to_string();
            self.found.entry(kind).or_insert(format!(
                "{v}\n    {symbology} {text:?}\n    -> {p:?} / {q:?}"
            ));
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

/// `parse`, with the doc's invariants checked on any `Some`.
pub fn parse_checked(symbology: &str, text: &str) -> Option<Parsed> {
    let p = parse(symbology, text);
    assert_eq!(
        p,
        parse(symbology, text),
        "not deterministic for {symbology} {text:?}"
    );
    if let Some(p) = &p {
        let v = violations(symbology, text, p, false);
        assert!(
            v.is_empty(),
            "{symbology} {text:?} -> {p:?}\n{}",
            v.join("\n")
        );
    }
    p
}

/// `parse_prefix`, with the doc's invariants checked on any `Some`.
pub fn prefix_checked(symbology: &str, text: &str) -> Option<Parsed> {
    let q = parse_prefix(symbology, text);
    assert_eq!(
        q,
        parse_prefix(symbology, text),
        "not deterministic for {symbology} {text:?}"
    );
    if let Some(q) = &q {
        let mut v = violations(symbology, text, q, true);
        if let Some(p) = parse(symbology, text) {
            v.push(format!("parse also accepts it: {p:?}"));
        }
        assert!(
            v.is_empty(),
            "{symbology} {text:?} -> {q:?}\n{}",
            v.join("\n")
        );
    }
    q
}

/// What docs/parse.md rules out for any result, whatever the input.
/// `from_prefix`: the result came from `parse_prefix`, not `parse`.
pub fn violations(symbology: &str, text: &str, p: &Parsed, from_prefix: bool) -> Vec<String> {
    let mut e = Vec::new();
    if from_prefix != (p.syntax == Syntax::DataIdentifier) {
        e.push(format!(
            "syntax {:?} from {}",
            p.syntax,
            if from_prefix { "parse_prefix" } else { "parse" }
        ));
    }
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
            if !declares_gs1(symbology, text) {
                e.push("gs1 without its symbology's own GS1 identifier at the start".into());
            }
            if p.basis != Basis::Declared {
                e.push("gs1 basis is not declared".into());
            }
            if p.elements.is_empty() {
                e.push("gs1 with no element".into());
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
                if el.value.is_empty() || !el.value.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
                    e.push("prefix value empty or not ASCII 0x20-0x7E".into());
                }
                if el.title.is_some() {
                    e.push("prefix element with a title".into());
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
                if p.basis == Basis::Declared {
                    let want = data_identifier_title(&el.id).map(|t| t.to_string());
                    if el.title != want {
                        e.push(format!(
                            "di {:?} title {:?}, table {want:?}",
                            el.id, el.title
                        ));
                    }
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
                    if !numeric && !el.value.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
                        e.push(format!(
                            "ai {} value {:?} not printable ASCII without space",
                            el.id, el.value
                        ));
                    }
                    if matches!(el.id.as_str(), "00" | "01" | "02")
                        && n == max
                        && numeric
                        && el.value.bytes().all(|b| b.is_ascii_digit())
                    {
                        let (body, check) = el.value.split_at(n - 1);
                        if gs1_check_digit(body).to_string() != check {
                            e.push(format!("ai {} {:?} check digit wrong", el.id, el.value));
                        }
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
