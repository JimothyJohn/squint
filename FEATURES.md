# Features

What a user can reach, how, and what should happen. Each row is checked by
the tests named in the last column (`crates/*/tests/`). Camera rows are
exercised with `--image <file>` (a still image replayed as the feed): no test
needs a camera.

## Decode core (`squint-core`)

| Feature | How to reach it | Expected result | Tests |
|---|---|---|---|
| Decode every symbology | `decode(frame, &DecodeOptions::default())` | Code128, Code39, Code93, EAN13, EAN8, UPCA, UPCE, ITF, Codabar, DataMatrix, QR, PDF417, Aztec round-trip with exact text and the README's name. DataBar, DataBarExpanded, MicroQR, rMQR and MaxiCode are not covered (no encoder to render them) | `roundtrip.rs` |
| Telepen not decoded | a frame holding only a Telepen, intact or damaged | Nothing reported, by any pass, in any mode; never a panic; "Telepen" never appears as a symbology | `roundtrip.rs`, `api.rs`, `foreign.rs`, `file_cmd.rs` |
| No foreign reads | a 1D code torn, truncated at either end, cut to a middle fragment, joined to half of another, or with a slice of another code's bars attached, at 0/45/90° (and torn or spliced at 10/30/135/180/225/270/315°); any code (1D or 2D) cut by a frame edge; two codes touching with no quiet zone, of different or the same symbology | The drawn value(s) or nothing; never another symbology's value, never a value spanning two codes | `foreign.rs` |
| Exact or absent | any image | A decoded value is always one that was drawn. Blank, noise, clutter, text-like rows, stripes, gratings, damaged and spliced codes give the drawn value or nothing | `negatives.rs` |
| Many symbols per frame | a frame with several codes | Each code reported once; two copies of one code are two symbols; 20 codes all come back with default options (`max_symbols` defaults to 64 and bounds each pass) | `scenes.rs`, `api.rs` |
| Rotation, polarity, contrast | rotated 90/180/270/±45°, inverted, low contrast with a ramp | All codes decoded exactly; bbox contains the drawn symbol | `scenes.rs` |
| 1D boxes are the bars | any 1D code, any rotation, alone or next to another code | The box holds the bars and does not reach into the quiet zones; a neighbour being painted out never clips it | `roundtrip.rs`, `scenes.rs` |
| Off-centre codes | a small code in a corner of a 1920x1080 frame | Decoded, bbox on the symbol | `roundtrip.rs` |
| Hostile frames | `GrayFrame::new` with zero, mismatched or overflowing dimensions | `Err`, never a panic; degenerate valid frames (1x1, 4000x2…) decode to nothing without panicking | `api.rs` |
| Passes | `Variant::ALL`, `name`, `from_name`, `decode_variant` | README order and names; coordinates in frame space; `merge` of all passes equals `decode` | `api.rs` |
| Merge rules | `merge(passes)` | Same read at one place is one symbol credited to the first pass; conflicting reads dropped unless a 2D read beats a 1D one; same text elsewhere is a second symbol | `merge.rs` |
| Fixtures | `cargo test` with images in `fixtures/images/` and `fixtures/expected/<stem>.json` | No value outside the expected file; every expected symbol found. An image with no expected file fails | `fixtures.rs` |

## Data elements (`squint-parse`)

Spec: `docs/parse.md`. Exact or absent: text that breaks a syntax gives `None`, never a repaired value.

| Feature | How to reach it | Expected result | Tests |
|---|---|---|---|
| ISO/IEC 15434 format 06 | `parse(sym, "[)>␞06␝1PABC-123␝S0042␞␄")`, any symbology | `iso15434`, `declared`, one `di` element per field with id, value and title exactly as the doc's example. Missing trailer accepted; text after EOT, a field without a well-formed identifier (none, lowercase, 4 digits, empty field) gives `None`; unlisted well-formed identifiers and empty values are elements | `iso15434.rs` |
| ISO/IEC 15434 other formats | format `05` (GS1 element string), any other two-digit format, several formats in one message | `05` split into `ai` elements; others one `format` element with the data whole; elements in message order; a bad format fails the whole message; an AI outside the table puts everything from it on in `rest` | `iso15434.rs` |
| GS1 element strings | text starting `]C1`, `]d2`, `]Q3`, `]e0` or `]J1` | `gs1`, `declared`, `ai` elements. Predefined-length data runs into the next AI, other data ends at GS; too long, too short or non-digit data gives `None`; an AI outside the table stops with the earlier elements and `rest`. A digit string without one of those identifiers is never GS1 | `gs1.rs` |
| Single data identifier | `parse("Code128" \| "Code39" \| "Code93" \| "DataMatrix", "1PABC-123")` | `data_identifier`, `prefix`, one element, only for the doc's 23 identifiers with printable data. Never on other symbologies, lowercase or unlisted identifiers, 4-digit-prefixed serials, or data with control characters | `data_identifier.rs` |
| Hostile text | empty, header only, every truncation, multibyte characters spliced at every position, NULs, 1 MiB inputs, 100 000 seeded random token strings | Never a panic; every `Some` keeps the doc's invariants (elements in the text in order, ids well-formed, titles from the tables, `rest` the end of the text) | `hostile.rs` |

## CLI (`squint`)

| Feature | How to reach it | Expected result | Tests |
|---|---|---|---|
| Decode stored images | `squint file a.png b.png` | One schema-1 record per image on stdout, in argument order; `image_sha256` is the SHA-256 of the file; no codes gives `"symbols": []`; PNG, JPEG, BMP | `file_cmd.rs` |
| Append to a log | `squint file … --out scans.jsonl` | Records appended, existing lines untouched, file created if missing; same records as stdout | `file_cmd.rs` |
| Bad input | `squint file missing.png` / a non-image | Non-zero exit (not 2), message on stderr, no record | `file_cmd.rs` |
| Report | `squint file --report images/x.png [--expected DIR]` | Exit 2 when a decoded value or symbology is not in `expected/x.json` (default: `expected/` beside the image directory); exit 0 on matches and on misses; malformed expected file does not exit 0 | `file_cmd.rs` |
| Scan | `squint scan --image f.png --out log.jsonl --save-images dir/` | One record appended per run; the frame saved in `dir/`; `image_path` points at it; `image_sha256` is the saved PNG's hash | `still_feed.rs` |
| Snap | `squint snap --image f.png -o out.png` | `out.png` holds the frame, pixel for pixel | `still_feed.rs` |
| Watch | `squint watch --image f.png --out log.jsonl` | One record once the code set is stable; none while it stays; none for an empty view | `still_feed.rs` |
| Parse records | `squint parse scans.jsonl …`, or `squint file x.png \| squint parse` | Records to stdout in input order (stdin or files in argument order), blank lines skipped; each symbol whose text parses gains `data` (the doc's JSON), others have no `data` key (a stale one is removed); every other field as it was; the logs byte-for-byte unchanged | `parse_cmd.rs` |
| Parse bad input | `squint parse` on a non-JSON line, a record without `symbols`, a missing file | Non-zero exit, message on stderr, never a panic | `parse_cmd.rs` |
| List cameras | `squint devices` | Index, name, description per camera | not tested (needs a camera) |

## Web UI (`squint serve`)

| Feature | How to reach it | Expected result | Tests |
|---|---|---|---|
| Page | `GET /` | 200 HTML page | `serve.rs` |
| Live view | `GET /stream.mjpg` | `multipart/x-mixed-replace` stream of JPEG frames | `serve.rs` |
| Live symbols | `GET /api/live` | JSON with the symbols in view (exact), `image_size`, bboxes inside the frame | `serve.rs` |
| Scan button | `POST /api/scan` | 200 with a schema-1 record; record appended to the log; frame saved in `frames/` beside the log | `serve.rs` |
| Log panel | `GET /api/log` | The latest records | `serve.rs` |
| Saved frame | `GET /frames/<name>` | The saved PNG, byte for byte. Never a file outside the frames directory: traversal, encoded traversal, absolute paths, NUL, odd names and symlinks are refused | `serve.rs` |
| Downloads | `GET /frame.png`, `GET /scans.jsonl` | The current full-resolution frame; the log file's bytes | `serve.rs` |
| Refusals | unknown routes, `GET /api/scan`, other methods | 4xx, nothing recorded | `serve.rs` |
| Concurrent scans | several `POST /api/scan` at once | One whole record per press, no torn lines | `serve.rs` |
| Watch in the UI | `squint serve --watch` | A record when a new code set is stable | not tested separately (covered by `watch`) |
