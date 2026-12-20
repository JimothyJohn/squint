quint (working name)

A vision-based barcode reader. Point a camera at an object, decode every 1D and
2D barcode in view, and log what was read. It's a general-purpose reader: no
object-specific parsing, no domain logic.

Two phases, one codebase:

1. **Host (now):** USB UVC microscope → Mac Studio → Rust CLI + web UI.
2. **Embedded (later):** Seeed XIAO ESP32-S3 Sense (onboard camera, 8 MB PSRAM),
   same decode core.

   Do not start phase 2 until phase 1 meets its acceptance criteria below.

   **Barcodes only.** No OCR. No interpreting what a decoded string means.

   ---

## First task

The microscope is a UVC device already connected to this Mac Studio (it has been
used from this machine before in another project). The test object under it
right now is a RAM module with a label. It's just a convenient first target.
Before writing pipeline code:

1. Enumerate cameras and identify the microscope.
2. Grab a full-resolution frame and save it.
3. Look at the frame and record in `docs/test-targets.md`: every barcode
   visible, its symbology, its size in pixels, and the narrowest bar/module width
      in pixels. That last number sets the optics budget for the ESP32 port.
      4. Get `serve` (the web UI) running early, so the developer can see the camera
         feed from a laptop.
         5. Build the decode pipeline. Decode all symbologies from the start. The decoder
            supports them, so there's no reason to restrict to the first one seen.

            ## Bench setup (current)

            - Microscope: looking straight down at the label, well lit. This is the phase 1
            -   reference camera.
            -   - XIAO ESP32-S3 Sense: also mounted over the same label, roughly 45° off-axis and
            -     probably too far away. Its position is temporary and can be moved on request.
            -       Ask for a specific move (closer, steeper, rotate) rather than tuning
            -         around a bad mount.
            -         - Lighting is currently good. Don't build lighting compensation until a test
            -           shows it's needed.
            -
            -           ## Off-axis / perspective
            -
            -           The 45° view is a useful robustness test, but final deployments put the camera
            -           at a fixed, known pose in front of the code. So:
            -
            -           - Measure first: run the fixture set at the oblique angle and report hit rates
            -             per symbology. `rxing` tolerates moderate skew on its own.
            -             - If oblique reads fail, add one cheap preprocessing variant (e.g. anisotropic
            -               rescale along the tilt axis) and measure again.
            -               - Don't build general homography / quad-detection rectification unless the
            -                 numbers show it's needed. A fixed mount is the real fix.
            -
            -                 ## Design principles
            -
            -                 - **Decoded symbols are exact or absent.** A missed read is acceptable; a wrong
            -                   value never is.
            -                   - **Generic output.** A record is a list of decoded symbols plus scan metadata.
            -                     Any meaning attached to the strings belongs to whatever consumes the log, not here.
  The one exception is syntax, not meaning: `squint-parse` (opt-in, `squint parse`)
  splits text that follows ISO/IEC 15434, GS1 or a data identifier into its declared
  elements. It knows no object, and never runs inside `squint-core`.
            -                     - **The core crate stays portable.** No camera, filesystem, network or OS deps in
            -                       `squint-core`. It takes a grayscale buffer and returns symbols. It must build
            -                         for `xtensa-esp32s3-espidf` (std) from day one.
            -                         - Keep scope tight: no database, no auth, no ML.
            -
            -                         ---
            -
            -                         ## Repository layout
            -
            -                         ```
            crates/
              squint-core/     # portable: preprocessing, decode, result types
                squint-cli/      # host only: camera capture, CLI, web UI, JSONL output
                firmware/
                  xiao-s3/         # phase 2; NOT a default workspace member (different target)
                  fixtures/
                    images/          # real captures, one per test case
                      expected/        # hand-verified expected symbols per image
                      docs/
                        test-targets.md  # what's been tested: objects, symbologies, sizes in pixels
                        ```

                        ## Stack (and why)

                        | Concern | Choice | Notes / rejected alternatives |
                        |---|---|---|
                        | Barcode decode | `rxing` (pure-Rust ZXing port) | Code128, Code39, Code93, EAN/UPC, ITF, Codabar, DataMatrix, QR, PDF417, Aztec in one crate. Pure Rust is what makes the ESP32 port plausible. Rejected: `zbar` FFI (no DataMatrix), Apple Vision (not portable). |
                        | Image ops | `image`, `imageproc` | Grayscale, contrast stretch, adaptive threshold, rotate, crop, downscale. |
                        | Camera (Mac) | `nokhwa` (AVFoundation backend) | Fallback if it misbehaves: `ffmpeg -f avfoundation` piping frames. |
                        | Web UI | `axum`, `tokio` | Host only, in `squint-cli`. Never a dependency of core. |
                        | Output | JSON Lines (`serde_json`) | One record per scan, append-only. |
                        | CLI | `clap` | |
                        | Errors | `thiserror` in libs, `anyhow` in the CLI | |

                        ## CLI (phase 1)

                        ```
                        squint devices                           # list cameras
                        squint snap  [-o frame.png]              # grab one frame to disk
                        squint scan  [--device N] [--out scans.jsonl] [--save-images dir/]
                        squint file  <image>... [--report]       # run decode on stored images (no camera)
                        squint watch [--device N]                # continuous: emit a record when a new code set is stable in view
                        squint serve [--device N] [--port 8080]  # web UI, the primary dev interface
                        ```

                        Every camera command can save the frame it used.

                        ## Web UI (`squint serve`)

                        Development happens from a laptop on the couch, not at the Studio's screen. The
                        web UI is how the developer sees what the camera sees. No SSH, no scp.

                        - `axum` server in `squint-cli`, binds `0.0.0.0`, prints the LAN URL on start.
                        - - One page; HTML/CSS/JS embedded in the binary (`include_str!`). No JS framework,
                        -   no build step.
                        -   - Live view: MJPEG stream (`multipart/x-mixed-replace`) at a reduced frame rate,
                        -     with decoded symbol bounding boxes, symbology and text drawn as an overlay.
                        -     - "Scan" button: decodes a full-res frame, appends to the JSONL log, shows the record.
                        -     - Log panel: last N records; click one to see its saved frame.
                        -     - Download links for the current full-res frame and the JSONL file.
                        -     - UVC controls (focus, exposure, gain) if `nokhwa` exposes them; skip if it's a fight.
                        -     - No auth: LAN-only dev tool. Never expose it beyond the local network; say so in
                        -       the README.
                        -
                        -       One capture thread owns the camera; the stream, the Scan button and `watch` all
                        -       read from it. Never open the device in more than one place.
                        -
                        -       ## Pipeline
                        -
                        -       1. Capture frame (full sensor res).
                        -       2. Grayscale → contrast normalize. Try decode on the raw image first; only if
                        -          nothing decodes, try threshold / sharpen / rotation / downscale variants.
                        -             1D codes often decode better after downscaling a high-magnification frame.
                        -             3. Decode all symbologies, multiple symbols per image. Deduplicate symbols found
                        -                by more than one variant.
                        -                4. Emit record.
                        -
                        -                ## Scan record schema (v1)
                        -
                        -                ```json
                        -                {
                          "schema": 1,
                            "scan_id": "uuid-v7",
                              "timestamp": "RFC3339 UTC",
                                "station_id": "hostname or device MAC",
                                  "image_sha256": "hex",
                                    "image_path": "optional",
                                      "image_size": [w, h],
                                        "decode_ms": 42,
                                        "symbols": [
                                            {"symbology": "Code128", "text": "...", "bbox": [x, y, w, h], "variant": "raw"}
                                              
                                        ]
                                        }
                                        ```

                                        `variant` records which preprocessing pass found the symbol, so the reliable
                                        passes can be identified and the rest dropped on the ESP32.

                                        ## Testing

                                        - Every captured image that exposed a bug goes into `fixtures/` with
                                        -   hand-verified expected symbols. `cargo test` runs decode over all of them.
                                        -   - `squint file --report` prints per-symbology hit rates and timing over the
                                        -     fixture set, so preprocessing changes can be compared numerically.
                                        -
                                        -     ## Phase 1 acceptance criteria (Mac + microscope)
                                        -
                                        -     - Decodes every barcode on ≥ 20 distinct real objects, covering at least one 1D
                                        -       and one 2D symbology, with zero wrong values.
                                        -       - Web UI shows live view with overlays from a laptop on the LAN.
                                        -       - `squint-core` builds for the ESP32-S3 target.
                                        -       - Scan-to-record under 1 s on the Mac Studio.
                                        -
                                        -       ## Phase 2 notes (XIAO ESP32-S3 Sense), do not implement yet
                                        -
                                        -       - Hardware is two boards: the XIAO ESP32S3 base (USB-C, the MCU) plus the
                                        -         camera expansion board ("XIAO ESP32S3 EXP board V1.0") that clips onto it. A
                                        -           carrier board is also available.
                                        -           - Rust on `esp-idf-svc` (std), camera via the `esp32-camera` IDF component.
                                        -           - Sensor is OV2640 (newer boards may ship OV3660; confirm on hardware).
                                        -             Capture grayscale; decode at the lowest resolution that works.
                                        -             - **Biggest risk is optics, not compute.** Small label codes are a few mm across.
                                        -               Expect to refocus the lens or add a macro lens, a fixed working-distance jig
                                        -                 and controlled lighting. Solve with fixtures before code.
                                        -                 - 1D codes need resolution along the bar axis: the narrowest bar must span
                                        -                   roughly ≥ 2 pixels. Size the field of view to the code, not the whole object.
                                        -                   - **Second risk:** `rxing` memory footprint and speed on-device. If it doesn't
                                        -                     fit, fall back to C decoders via FFI (Espressif's `esp-code-scanner` for 1D/QR,
                                        -                       `libdmtx` for DataMatrix) behind the same core API.
                                        -                       - Device output: decoded symbols over USB serial first (later Wi-Fi).
                                        -
                                        -                       ## Conventions
                                        -
                                        -                       - `cargo fmt`, `cargo clippy -D warnings` clean.
                                        -                       - No `unwrap()` outside tests and the CLI's top level.
                                        -                       - Commit fixtures with every decoder change.
                                        -                       - Don't add dependencies to `squint-core` without checking they build for
                                        -                         `xtensa-esp32s3-espidf`.
                                        ```
                        -                }```
                        ```
                        ```
                        ```
            -                         ```
