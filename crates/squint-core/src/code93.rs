//! What a Code 93 read prints, for [`crate::proof`].
//!
//! The decoder hands back the text only, so the symbol is encoded again from
//! it: full-ASCII characters as their shift pairs, then the two check
//! characters. A symbol that spelled a character some other way than the
//! standard's table does not match, and is treated as unproven.

/// The 43 characters with a pattern of their own, in value order. Values 43
/// to 46 are the four shift characters and 47 is start/stop.
const ALPHABET: &[u8; 43] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";
const SHIFT_DOLLAR: u8 = 43;
const SHIFT_PERCENT: u8 = 44;
const SHIFT_SLASH: u8 = 45;
const SHIFT_PLUS: u8 = 46;
const START_STOP: u8 = 47;

/// Widths, in modules, of the six elements (bar first) of values 0 to 47:
/// nine modules each.
#[rustfmt::skip]
const PATTERNS: [[u8; 6]; 48] = [
    [1, 3, 1, 1, 1, 2], [1, 1, 1, 2, 1, 3], [1, 1, 1, 3, 1, 2], [1, 1, 1, 4, 1, 1], [1, 2, 1, 1, 1, 3], [1, 2, 1, 2, 1, 2],
    [1, 2, 1, 3, 1, 1], [1, 1, 1, 1, 1, 4], [1, 3, 1, 2, 1, 1], [1, 4, 1, 1, 1, 1], [2, 1, 1, 1, 1, 3], [2, 1, 1, 2, 1, 2],
    [2, 1, 1, 3, 1, 1], [2, 2, 1, 1, 1, 2], [2, 2, 1, 2, 1, 1], [2, 3, 1, 1, 1, 1], [1, 1, 2, 1, 1, 3], [1, 1, 2, 2, 1, 2],
    [1, 1, 2, 3, 1, 1], [1, 2, 2, 1, 1, 2], [1, 3, 2, 1, 1, 1], [1, 1, 1, 1, 2, 3], [1, 1, 1, 2, 2, 2], [1, 1, 1, 3, 2, 1],
    [1, 2, 1, 1, 2, 2], [1, 3, 1, 1, 2, 1], [2, 1, 2, 1, 1, 2], [2, 1, 2, 2, 1, 1], [2, 1, 1, 1, 2, 2], [2, 1, 1, 2, 2, 1],
    [2, 2, 1, 1, 2, 1], [2, 2, 2, 1, 1, 1], [1, 1, 2, 1, 2, 2], [1, 1, 2, 2, 2, 1], [1, 2, 2, 1, 2, 1], [1, 2, 3, 1, 1, 1],
    [1, 2, 1, 1, 3, 1], [3, 1, 1, 1, 1, 2], [3, 1, 1, 2, 1, 1], [3, 2, 1, 1, 1, 1], [1, 1, 2, 1, 3, 1], [1, 1, 3, 1, 2, 1],
    [2, 1, 1, 1, 3, 1], [1, 2, 1, 2, 2, 1], [3, 1, 2, 1, 1, 1], [3, 1, 1, 1, 2, 1], [1, 2, 2, 2, 1, 1], [1, 1, 1, 1, 4, 1],
];

fn value(c: u8) -> Option<u8> {
    ALPHABET.iter().position(|a| *a == c).map(|i| i as u8)
}

/// `text` as character values, full-ASCII characters as shift pairs.
fn values(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 2);
    for c in text.bytes() {
        let (shift, letter) = match c {
            b' ' | b'$' | b'%' | b'+' | b'-'..=b'9' | b'A'..=b'Z' => {
                out.push(value(c)?);
                continue;
            }
            0 => (SHIFT_PERCENT, b'U'),
            1..=26 => (SHIFT_DOLLAR, b'A' + c - 1),
            27..=31 => (SHIFT_PERCENT, b'A' + c - 27),
            b'!'..=b',' => (SHIFT_SLASH, b'A' + c - b'!'),
            b':' => (SHIFT_SLASH, b'Z'),
            b';'..=b'?' => (SHIFT_PERCENT, b'F' + c - b';'),
            b'@' => (SHIFT_PERCENT, b'V'),
            b'['..=b'_' => (SHIFT_PERCENT, b'K' + c - b'['),
            b'`' => (SHIFT_PERCENT, b'W'),
            b'a'..=b'z' => (SHIFT_PLUS, b'A' + c - b'a'),
            b'{'..=127 => (SHIFT_PERCENT, b'P' + c - b'{'),
            _ => return None,
        };
        out.push(shift);
        out.push(value(letter)?);
    }
    Some(out)
}

/// Check character over `values`: weights 1 to `max_weight` from the right,
/// modulo 47.
fn check(values: &[u8], max_weight: u32) -> u8 {
    let total: u32 = values
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| u32::from(*v) * (i as u32 % max_weight + 1))
        .sum();
    (total % 47) as u8
}

/// Element widths in modules for a symbol holding `text`: start, data, the
/// two check characters, stop, and the bar that ends the symbol.
pub fn layout(text: &str) -> Option<Vec<f32>> {
    let mut all = values(text)?;
    if all.is_empty() {
        return None;
    }
    all.push(check(&all, 20));
    all.push(check(&all, 15));
    let mut widths = Vec::with_capacity((all.len() + 2) * 6 + 1);
    let chars = std::iter::once(START_STOP)
        .chain(all)
        .chain(std::iter::once(START_STOP));
    for v in chars {
        widths.extend(PATTERNS[usize::from(v)].iter().map(|w| f32::from(*w)));
    }
    widths.push(1.0);
    Some(widths)
}
