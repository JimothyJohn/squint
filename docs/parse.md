# Data elements (`squint-parse`, `squint parse`)

The reader reports a symbology and a string. Where that string follows a
published data syntax, `squint-parse` splits it into the data elements the
syntax declares. It knows syntaxes, not objects: what a serial or a part number
means for a given label is the consumer's business.

```
squint parse scans.jsonl          # records to stdout, logs untouched
squint file label.png | squint parse
squint parse --prefix scans.jsonl # also guess at a leading data identifier (below)
```

Each symbol whose text parses gains a `data` key. A symbol whose text follows
no syntax is passed through with no `data` key (one it arrived with is
removed). Every other field of the record passes through with the value it
had; the order of keys in a record is not kept.

The library has the same split: `squint_parse::parse` for text that declares
its syntax, `squint_parse::parse_prefix` for the guess.

```json
{"symbology": "DataMatrix", "text": "[)>\u001e06\u001d1PABC-123\u001dS0042\u001e\u0004", "bbox": [0,0,1,1], "variant": "raw",
 "data": {"syntax": "iso15434", "basis": "declared", "elements": [
   {"scheme": "di", "id": "1P", "value": "ABC-123", "title": "Item identification code assigned by supplier"},
   {"scheme": "di", "id": "S",  "value": "0042",    "title": "Serial number assigned by supplier"}]}}
```

| Field | Values |
|---|---|
| `syntax` | `iso15434`, `gs1`, `data_identifier` |
| `basis` | `declared`: the data says what it is (a 15434 header, a GS1 symbology identifier). `prefix`: the text only starts like a data identifier; only with `--prefix` |
| `elements[].scheme` | `di` (ASC MH10 data identifier), `ai` (GS1 application identifier), `format` (a whole 15434 format that is not split; `id` is its two-digit number) |
| `elements[].id`, `.value` | The identifier and its data, exactly as they appeared. Nothing is trimmed, cased or repaired |
| `elements[].title` | The identifier's meaning in its standard, where listed. Absent otherwise, and always absent on a `prefix` reading |
| `rest` | Text after the last element that could be bounded. Absent when everything was consumed |

## What is recognised

**ISO/IEC 15434 message.** Text starting `[)>` RS (0x1E). Then one or more
formats, each a two-digit number and its data, ended by RS; EOT (0x04) ends the
message. A message that stops without the trailing RS or EOT is accepted;
anything after EOT is not.

- Format `06`: GS (0x1D), then fields separated by GS. Each field is a data
  identifier (one capital letter, optionally preceded by one to three digits)
  and its data. Any well-formed identifier is accepted, listed or not; a field
  that does not start with one fails the whole parse. An identifier with no
  data is an element with an empty value.
- Format `05`: GS, then a GS1 element string (below).
- Any other format: one `format` element holding everything after the
  two-digit number, a leading GS included.

**GS1 element string.** Only when the text starts with the AIM symbology
identifier for GS1 data that belongs to the symbol's own symbology: `]C1` on
Code128, `]d2` on DataMatrix, `]Q3` on QR, `]e0` on DataBar or
DataBarExpanded. On any other symbology those characters are data. A string of
digits is never taken for GS1 on its looks. An SSCC or GTIN (00, 01, 02) whose
check digit is wrong fails the whole parse. Application identifiers are read from a
table (00, 01, 02, 10, 11, 13, 15, 17, 20, 21, 240, 241, 250, 30, 37, 400,
422). Data of predefined length runs into the next identifier; all other data
ends at GS or the end of the text. Data that is too long, too short, or not
digits where digits are required fails the whole parse; other data must be
printable ASCII with no space. Text that does not start with an identifier from
the table stops the parse: the elements so far are returned and everything from
that point on is in `rest` (inside a 15434 message, to the end of the message,
trailer included). If that happens before any element, there is no parse.

**One data identifier in front of the data** (`--prefix` only) of a Code 128,
Code 39, Code 93 or DataMatrix symbol, e.g. `1PABC-123`. Tried only on text
that declares no syntax, and only for the listed identifiers (P,
1P, 2P, 20P, 30P, S, 1S, 3S, 11S, T, 1T, D, 9D, 10D, 12D, 14D, 16D, Q, V, 1V,
4L, K, 1K) with at least one character of data after them, all of it ASCII
0x20 to 0x7E. Nothing in such a symbol says it
uses data identifiers, and bare part numbers start the same way: `P00930-B21`
would read as identifier `P`, `KSM32RD4/32MEI` as an order number `K`. So it is
off unless asked for, the result is `basis: prefix`, and it carries no titles:
a reading to accept or refuse, not a fact.

## Limits

- `squint-core` does not yet pass on the symbology identifier, and its decoder
  drops the FNC1 that marks a GS1-128 symbol. Until it does, a GS1 symbol read
  by `squint` arrives without `]C1` / `]d2` and is not parsed as GS1. Records
  from a reader that does send the identifier parse today.
- Titles are the standards' meanings (ANSI MH10.8.2-2021, 2025-09-09 update;
  GS1 data titles). Issuers reuse identifiers their own way.
- Sources: the MH10.8.2 identifier list was read directly. ISO/IEC 15434 and
  the GS1 General Specifications were read through vendor guides and a mirror,
  not the standards' own text. That one data identifier on a linear code is
  written with no separator was not confirmed from a primary source.
