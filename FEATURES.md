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
| No foreign reads | a 1D code torn, truncated at either end, cut to a middle fragment, joined to half of another, or with a slice of another code's bars attached, at 0/45/90° (and torn or spliced at 10/30/135/180/225/270/315°); the same damages, and two codes touching (different or same symbology), at every tilt of ±5/9/12/15/20/25/30°; a slice of another code's bars 5 to 10 modules away, level and at ±9°; two codes of one symbology 6 to 9 modules apart, whole or cut (one without its stop, the other without its start), level and at ±9°; a whole code with another code's bars (another symbology's, or its own symbology's start and stop) fused to both ends except in a clean sliver of rows 30/34/36% of the bars' height, level and at ±9°; horizontal strips cut from 2D symbols, and whole 2D symbols at every small tilt; damaged and foreign codes with text printed over their top and bottom, level and at ±9°; any code (1D or 2D) cut by a frame edge; two codes touching with no quiet zone, of different or the same symbology; the 2026-12-20 review's scenes (a cut Code128 beside a Code39 piece or a bar; ITF, Code39 and Codabar diagonal splices with and without print; a torn ITF at ±9°); random payloads, cut points and neighbours (truncated codes with a neighbour 6 to 12 modules away, diagonal splices with and without print, torn codes at small tilts; 900 seeded scenes) | For the listed scenes, every renderable 1D symbology with the payloads shown: the drawn value(s) or nothing; never another symbology's value, never a value spanning two codes, never a truncated code's partial value. On random payloads this is asserted for Code128 and Code93 only. Code39, ITF, Codabar and EAN/UPC (weak check or none) have known exceptions beyond these scenes, listed in docs/test-targets.md "Known wrong reads"; random_damage.rs prints how many it meets per family (counted, not asserted). The cut Code128 that reads as Codabar `-5` on its own (a known read) is checked only for a neighbour adding no value | `foreign.rs`, `random_damage.rs` |
| Exact or absent | any image | A decoded value is always one that was drawn: guaranteed for Code128, Code93 and the 2D symbologies; for Code39, ITF, Codabar and EAN/UPC an aim with known exceptions (README "How decoding works" step 4; docs/test-targets.md "Known wrong reads"). Blank, noise, clutter, text-like rows, printed text, stripes (also with text printed over them), gratings, damaged, spliced and stacked codes give the drawn value or nothing, level and at every tilt of ±5/9/12/15/20/25/30°. Code39, ITF and Codabar strips 9 to 14 px high (2 and 3 px a module), spliced on the diagonal or across, or torn, level and at ±5°, give a drawn value or nothing (torn: nothing); whole ones 12 to 20 px high give the drawn value or nothing | `negatives.rs` |
| Many symbols per frame | a frame with several codes | Each code reported once; two copies of one code are two symbols; 20 codes all come back with default options (`max_symbols` defaults to 64 and bounds each pass) | `scenes.rs`, `api.rs` |
| Rotation, polarity, contrast | rotated 90/180/270/±45°, inverted, low contrast with a ramp | All codes decoded exactly; bbox contains the drawn symbol | `scenes.rs` |
| Tilts between the rotation passes | a Code128 or Code93, long and low (30 modules tall), tilted ±5/9/12/15/20/25/30° on a clean ground; a Code39 at the same tilts | Code128 and Code93: decoded exactly, once; bbox contains the tilted bars and does not reach into the quiet zones. Code39 (held to the older rules, README "How decoding works" steps 2 and 4): its value or nothing, no box promised | `scenes.rs` |
| Print over and beside the bars | a level Code128 or Code93 (3 and 7 px a module) with text printed over the top third of its bars, over or under the bottom third, or both (middle third clear), or running ten modules past both ends; a printed word 10 or 12 modules before or after the bars (the symbology's minimum quiet zone), with more text and blocks beyond it, or three lines of it the bars' full height; all of it together on a label like the first real target (7 px a module, the real serial in code set B), level and tilted ±9° | Decoded exactly, once; bbox on the bars, not reaching into the text | `scenes.rs` |
| 1D boxes are the bars | any 1D code, any rotation, alone or next to another code | The box holds the bars and does not reach into the quiet zones; a neighbour being painted out never clips it | `roundtrip.rs`, `scenes.rs` |
| EAN/UPC beside a bar or word | EAN13, EAN8 or UPCA, 40 modules tall, with a 3-module bar or a printed word 8, 9 or 10 modules before or after the bars | Decoded exactly, once, as on `dev` before the tilted-label change (which read a bar from 8 modules, a word from 4) | `scenes.rs` |
| Off-centre codes | a small code in a corner of a 1920x1080 frame | Decoded, bbox on the symbol | `roundtrip.rs` |
| Hostile frames | `GrayFrame::new` with zero, mismatched or overflowing dimensions | `Err`, never a panic; degenerate valid frames (1x1, 4000x2…) decode to nothing without panicking | `api.rs` |
| Passes | `Variant::ALL`, `name`, `from_name`, `decode_variant` | README order and names: eleven, `raw` … `rot135`, then `deskew`; `PRIMARY` is `raw`, `contrast`; coordinates in frame space, level and tilted 12° (where `deskew` finds codes); `deskew` reports nothing on a level scene; `merge` of all passes equals `decode`, level, at 45°, inverted and at 12° | `api.rs` |
| Merge rules | `merge(passes)` | Same read at one place is one symbol credited to the first pass; conflicting reads dropped unless a 2D read beats a 1D one; same text elsewhere is a second symbol | `merge.rs` |
| Fixtures | `cargo test` with images in `fixtures/images/` and `fixtures/expected/<stem>.json` | No value outside the expected file; every expected symbol found. An image with no expected file fails. `ram-label-2026-12-19.png` (the first real target, docs/test-targets.md): one Code128 `1605A5000473338` | `fixtures.rs` |
| Known wrong reads | the scenes in docs/test-targets.md "Known wrong reads" (weakly checked symbologies, present on `dev`) | Not covered: they are known, not fixed, and not asserted; revisit when the quiet-zone search stops growing across gaps inside a damaged code. `random_damage.rs` prints the count it meets | not tested |

## Data elements (`squint-parse`)

Spec: `docs/parse.md`. Exact or absent: text that breaks a syntax gives `None`, never a repaired value. `parse` reads only text that declares its syntax; the data identifier guess is the separate, opt-in `parse_prefix`.

| Feature | How to reach it | Expected result | Tests |
|---|---|---|---|
| ISO/IEC 15434 format 06 | `parse(sym, "[)>␞06␝1PABC-123␝S0042␞␄")`, any symbology | `iso15434`, `declared`, one `di` element per field with id, value and title exactly as the doc's example. Missing trailer accepted; text after EOT, a field without a well-formed identifier (none, lowercase, 4 digits, empty field) gives `None`; unlisted well-formed identifiers and empty values are elements | `iso15434.rs` |
| ISO/IEC 15434 other formats | format `05` (GS1 element string), any other two-digit format, several formats in one message | `05` split into `ai` elements under the GS1 rules below; others one `format` element holding everything after the number, a leading GS included; elements in message order; a bad format fails the whole message; text that is not a table AI puts everything from it to the end of the message, trailer included, in `rest` | `iso15434.rs` |
| GS1 element strings | `parse` on text starting with the identifier of its own symbology: `]C1` Code128, `]d2` DataMatrix, `]Q3` QR, `]e0` DataBar/DataBarExpanded | `gs1`, `declared`, `ai` elements. Predefined-length data runs into the next AI, other data ends at GS; too long, too short, non-digit, or (alphanumeric AIs) not printable ASCII without space gives `None`; 00/01/02 with a wrong check digit give `None` (for 500 random bodies per AI exactly one final digit parses, the GS1 mod-10 one); text that is not a table AI stops with the earlier elements and `rest`, and before any element is `None`. Another symbology's identifier, `]J1`, or a bare digit string is never GS1 | `gs1.rs` |
| Data identifier guess | `parse_prefix("Code128" \| "Code39" \| "Code93" \| "DataMatrix", "1PABC-123")` | `data_identifier`, `prefix`, one untitled element, only for the doc's 23 identifiers with at least one character of ASCII 0x20-0x7E data; never on text `parse` accepts, other symbologies, lowercase or unlisted identifiers, or 4-digit-prefixed serials. `parse` never returns it: part numbers `P00930-B21`, `KSM32RD4/32MEI`, `SNP1CXP8C/64G` give `None` from `parse` | `data_identifier.rs` |
| Hostile text | `parse` and `parse_prefix` on empty, header only, every truncation, multibyte characters spliced at every position, NULs, 1 MiB inputs, 100 000 seeded random token strings | Never a panic; never both accepting one text; every `Some` keeps the doc's invariants (elements in the text in order, ids well-formed, GS1 only on its own symbology, check digits right, `rest` the end of the text) | `hostile.rs` |
| Titles | `data_identifier_title`, `application_identifier_title`, element `title` | 1P and S as quoted in the doc; all 17 AIs as the GS1 Barcode Syntax Dictionary (commit d8d212a, 2026-12-16) titles them; none on a `prefix` reading. Other MH10.8.2 data identifier titles are not independently checked (the other tests take them from the crate's own table) | `titles.rs` |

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
| Parse records | `squint parse scans.jsonl …`, or `squint file x.png \| squint parse` | Records to stdout in input order (stdin or files in argument order), blank lines skipped; each symbol whose text declares its syntax gains `data` (the doc's JSON), others have no `data` key (a stale one is removed), so plain part numbers get none; every other field with the value it had (a 30-digit integer included), key order not kept; the logs byte-for-byte unchanged | `parse_cmd.rs` |
| Parse with the guess | `squint parse --prefix scans.jsonl` (or stdin) | As above, plus an untitled `data_identifier`/`prefix` reading on Code128/39/93 and DataMatrix text that declares no syntax; declared readings unchanged | `parse_cmd.rs` |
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
| Docs link | `GET /`, the "How it works" button | The main page links to `/docs/` | `docs_site.rs` |
| Docs site | `GET /docs/`, `GET /docs/index.html`; `GET /docs` | The same 200 HTML page for both; `/docs` redirects (3xx) to `/docs/` | `docs_site.rs` |
| Docs pages and assets | `GET /docs/<name>.html` for index, how, exact, use, record, embedded, measured, glossary; `/docs/assets/site.css`, `/docs/assets/label.jpg` | 200 text/html for each page; text/css; image/jpeg that decodes as a JPEG; byte for byte the committed `docs/` files | `docs_site.rs` |
| Docs navbar | any docs page | The same navbar on every page, linking all eight; exactly the page's own entry carries `aria-current="page"` | `docs_site.rs` |
| Docs links | every `href`/`src` in every page, and `url()` in the stylesheet | Every relative link, stylesheet and image is served; every `#fragment` names an id in its target page | `docs_site.rs` |
| Docs confinement | unknown names, `/docs/src/…`, files beside the server, traversal (`..`, encoded, double-encoded, overlong UTF-8, absolute, backslash, NUL) | 404, never a repo or local file | `docs_site.rs` |
| Docs methods | POST, PUT, DELETE, PATCH on `/docs`, `/docs/`, pages and assets | 4xx | `docs_site.rs` |
| Docs up to date | `scripts/site.sh --check` (`make site-check`, part of `make lint`) | Exit 0 on the committed pages; non-zero when a `docs/src/*.html` changed without `make site`, when an assembled page is hand-edited or missing; never writes files | `docs_site.rs` (on a temp copy of `docs/` and `scripts/`) |
