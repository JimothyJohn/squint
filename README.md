# squint

A vision-based barcode reader. Point a camera at an object, decode every 1D and
2D barcode in view, log what was read. General purpose: it reports symbology
and text, and attaches no meaning to either.

Phase 1 (this code) runs on a Mac with a USB UVC microscope. Phase 2 moves the
same decode core to a Seeed XIAO ESP32-S3 Sense and has not been started.

## Layout

```
crates/squint-core/   portable: region proposals, preprocessing, decode, result types
crates/squint-parse/  portable, optional: splits decoded text into the data elements its syntax declares
crates/squint-cli/    host only: camera capture, CLI, web UI, JSONL output
fixtures/images/      real captures, one per test case
fixtures/expected/    hand-verified expected symbols per image (<image stem>.json)
docs/test-targets.md  what has been tested: objects, symbologies, sizes in pixels
scripts/              what the Makefile wraps
```

## Use

```
make help
make build

squint devices                           # list cameras
squint snap  [-o frame.png]              # grab one frame to disk
squint scan  [--out scans.jsonl] [--save-images dir/]
squint file  <image>... [--report]       # decode stored images, no camera
squint watch [--out scans.jsonl]         # a record whenever a new code set is stable in view
squint serve [--port 8080] [--watch]     # web UI
squint parse [--prefix] [scans.jsonl...]  # add the data elements a symbol declares (ISO/IEC 15434, GS1); see docs/parse.md
```

Camera commands take `--device N` (index from `squint devices`) or
`--image <file>`, which replays a still image as the feed. The still feed is
how the UI and pipeline are worked on where no camera is reachable.

### Camera access on macOS

macOS grants camera access only to processes in the desktop session. **An SSH
shell is refused outright, with no prompt**, so `snap`, `scan`, `watch` and
`serve` fail over SSH with a message saying so. Two ways to run them:

- From Terminal on the Mac itself: `make serve`. Approve the camera prompt once.
- As a LaunchAgent, which can be started over SSH once someone is logged in at
  the Mac's desktop:

  ```
  make agent-start        # DEVICE=0 PORT=8080 by default; prints the LAN URL
  make agent-status
  make agent-logs
  make agent-stop         # stops it and removes the plist
  ```

  The first start raises the camera prompt on the Mac's display; approve it
  there or over Screen Sharing. The agent does not restart itself and writes to
  `scans/` and `~/Library/Logs/squint-serve.log`.

### Web UI

`squint serve` binds `0.0.0.0` and prints the LAN URL. One page: live MJPEG
view with decoded symbols drawn over it, a Scan button (full-resolution decode,
appended to the log, frame saved), the last records with their frames, and
downloads for the current frame and the JSONL log.

**There is no authentication. It is a LAN-only development tool: never expose
it beyond the local network.**

One capture thread owns the camera; the stream, the Scan button and `--watch`
all read from it.

## ESP32-S3 capture view (placement and focus aid)

`firmware/xiao-s3/` is a capture-only firmware for the Seeed XIAO ESP32-S3
Sense: it shows what the board's camera sees, for aiming and focusing it. It
does no decoding. It is not a member of the root workspace (own target, own
`Cargo.lock`); `cargo build`, `make lint` and `make test` ignore it. The
sensor is read at runtime (OV2640 reports pid 0x26, OV3660 0x3660) and frames
are UXGA (1600x1200) JPEG.

Prerequisites: the `esp` rustup toolchain, `~/export-esp.sh`, `espflash`, and
`ldproxy`, installed locally (not into `~/.cargo/bin`):

```
cargo install --locked --version 0.3.5 --root scratch/tools ldproxy
```

`make esp-flash` uses `ldproxy` from `PATH` first, else `$(ESP_TOOLS)/bin`
(default `scratch/tools`), and says so if it is in neither. The first build
downloads ESP-IDF v5.5.7 and its toolchain into `firmware/xiao-s3/.embuild/`.

```
make esp-flash                       # build + flash; ESP_PORT=/dev/cu.usbmodem83201 by default
make esp-frame OUT=scratch/esp/f.jpg # one JPEG over USB serial (works over SSH)
make esp-view                        # a page of the newest frame at http://<this-mac>:8091/ (Ctrl-C stops)
```

`make esp-view` keeps the serial port open and serves the newest frame on the
LAN (`/`, `/frame.jpg`, `/status`), for watching the camera from a laptop
while it is moved. Only one program can hold the serial port: stop the view
before `make esp-frame` or `make esp-flash`. Like the web UI it has no auth
and is for the local network only.

Without Wi-Fi credentials the board streams a frame about every half second
over USB serial and `scripts/esp-frame.py` (stdlib only) saves one. Opening the
port resets the board, so the first frame takes a few seconds.

Wi-Fi viewer: copy `firmware/xiao-s3/cfg.toml.example` to `cfg.toml` (gitignored),
fill in `wifi_ssid` and `wifi_psk` (or set `SQUINT_WIFI_SSID` / `SQUINT_WIFI_PSK`),
then `make esp-flash`. The credentials are compiled into the binary, so do not
share the `.bin`. The board then prints `http://<ip>/` on the serial console
every 5 s and serves `/`, `/frame.jpg` and `/stream.mjpg`. In Wi-Fi mode it
does not send serial frames.

Stop or replace it: there is no service to stop; the board runs it on power.
Reflash with `make esp-flash`, or restore another image with
`espflash write-bin 0x0 <full-8MB-image.bin> --port /dev/cu.usbmodem83201`.

## Docs site

`docs/` holds a small site that explains what squint is, how it reads, why a
value is exact or absent, and what has been measured, with a reading path per
role. `squint serve` carries it at `/docs/` (the "How it works" button on the
page), or open `docs/index.html` from a checkout.

The pages are assembled from `docs/src/*.html` by `make site`, which writes the
shared head and navbar. The assembled `docs/*.html` are committed because the
binary embeds them; `make lint` fails if they are stale. To add a page, add its
source, a line to `NAV` in `scripts/site.sh` and an entry in
`crates/squint-cli/src/site.rs`.

## Scan record (schema 1)

One JSON object per line, append-only:

```json
{
  "schema": 1,
  "scan_id": "uuid-v7",
  "timestamp": "RFC 3339, UTC",
  "station_id": "hostname",
  "image_sha256": "hex",
  "image_path": "optional",
  "image_size": [w, h],
  "decode_ms": 42,
  "symbols": [
    {"symbology": "Code128", "text": "...", "bbox": [x, y, w, h], "variant": "raw"}
  ]
}
```

`image_sha256` is the SHA-256 of the image file's bytes: the PNG saved for a
camera scan, the input file for `squint file`. `variant` is the preprocessing
pass that found the symbol.

Symbology names: `Code128`, `Code39`, `Code93`, `EAN13`, `EAN8`, `UPCA`,
`UPCE`, `ITF`, `Codabar`, `DataBar`, `DataBarExpanded`, `DataMatrix`, `QR`,
`MicroQR`, `rMQR`, `PDF417`, `Aztec`, `MaxiCode`.

Telepen is deliberately not decoded: rxing 0.9.4's Telepen reader overflows on
damaged input.

## How decoding works

1. **Propose regions.** Gradient energy is pooled over small blocks; blocks
   well above the frame's background are grouped into candidate rectangles.
   Each is decoded as its own crop. This matters because several of rxing's 2D
   detectors start at the image centre and never find a code off to one side.
2. **Passes.** Each region goes through `raw`, `contrast`, `down2/3/4`,
   `sharpen`, `threshold`, `invert`, `rot45`, `rot135`, `deskew`. `deskew`
   measures the region's own tilt from the directions of its edges and turns
   it level: the decoder follows a 1D code only a few degrees off the axes,
   and labels sit at any angle. Of 1D codes only Code128 and Code93 are taken
   from it (see step 4). The `raw` pass also
   runs on the whole frame as a net under the proposals. A recorded scan runs
   every pass (in parallel on the host); the live overlay runs `raw` and
   `contrast` and the rest only if those find nothing.
3. **One symbol at a time.** Within a pass, each symbol found is painted out
   and the search repeats.
4. **Exact or absent.** A 1D read is located from the image (the decoder's own
   points are not reliable) and resampled upright. The upright strip is cut
   into bands and each is decoded again: a band that reads something else
   rejects the read. How much else is asked depends on what the symbology can
   vouch for itself:
   - **Code128 and Code93** carry a checksum over every character, so they
     may be read on easier terms: a quiet zone of six narrow elements,
     measured along the code's own axis at any tilt, and where print covers
     part of the bars' height the quiet zones are needed only over the clean
     rows through the scan line, if those are at least a third of it. This is
     what reads a label with print set tight round its barcode. The checksum
     alone is not proof (two Code128 symbols joined along a seam read as a
     mixture about once in a hundred tries), so a read that needed those
     terms is proof-read: its characters say how wide every bar and space is,
     and the distance from each edge to the next edge of the same kind must
     match to a third of a module in each quarter of the height, with no
     single row showing other characters. All four quarters must also decode
     to the same text. A read that meets the stricter rules below needs one
     agreeing band of two and is not proof-read, as before.
   - **Everything else** is held to the older, stricter rules: a quiet zone of
     six median runs over the whole height of the bars, measured on the
     decoder's own line, and nothing from the `deskew` pass. Code39, ITF and
     Codabar have no check character and must agree in four bands (two when
     the strip is under 12 rows) and have the bar count their text needs. The
     EAN/UPC family must have its bar count and is proof-read: its digits say
     how wide every bar and space is, and the bars must match to a third of a
     module.

   For those weakly checked symbologies the rule is an aim, not a guarantee:
   a torn or spliced code can still read as a shorter or mixed value. Two
   Code128 or two Code93 symbols joined along a slanted seam can too, when
   the mixture's check characters happen to fit. The known cases are listed
   in `docs/test-targets.md`. A consumer that needs certainty should take
   Code128, Code93 and the 2D symbologies only, and expect one label to
   carry one symbol per place.
   A 2D read must decode again from its own patch. Two different reads of one
   place are both dropped, except that a 2D read beats a 1D one.
5. **Merge.** Same symbology and text at the same place is one symbol,
   credited to the earliest pass.

`squint file --report <images>` prints hit rates per symbology and per pass
against `fixtures/expected`, with timing, and exits 2 on any value that is not
in the expected file.

### Expected files

`fixtures/expected/<image stem>.json`, written by hand from the object, not
from the decoder's output:

```json
{"symbols": [{"symbology": "Code128", "text": "ABC123"}]}
```

## Development

```
make lint        # cargo fmt --check, clippy -D warnings
make test
make report      # needs fixtures/images
make esp-check   # squint-core for xtensa-esp32s3-espidf (compile only)
```

Dependencies added to `squint-core` must build for `xtensa-esp32s3-espidf`;
`make esp-check` is the test.

Video stays out of git: recordings go in `~/Movies/squint/`.
