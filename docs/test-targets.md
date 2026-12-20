# Test targets

What has been put under the camera, what was on it, and how big it was in
pixels. The narrowest bar or module width is the number that sets the optics
budget for the ESP32 port (a 1D bar needs about 2 pixels or more).

## Cameras

| Index | Name | Notes |
|---|---|---|
| 0 | VMS700B | The USB microscope (RaySmartTech, UVC vendor 10925 product 25459). Phase 1 reference camera. |
| 1 | HD Pro Webcam C920 | Not used. |
| 2 | Logi Webcam C920e | Not used. |

From `squint devices` on the Mac Studio, 2026-12-19. Supported resolutions and
frame rates of the microscope are not recorded yet: they need an open device.

## Real targets

None captured yet. The first target is the RAM module label under the
microscope. A frame could not be taken from the session that built this: macOS
refuses camera access to SSH shells (see the README). Once `squint snap` has
run from the desktop session, fill in one row per barcode:

| Object | Frame | Symbology | Text | Size (px) | Narrowest bar/module (px) | Decoded | Pass |
|---|---|---|---|---|---|---|---|
| RAM module label | `fixtures/images/…` | | | | | | |

Method for the pixel numbers: open the full-resolution frame, measure the
symbol's bounding box, and for the narrowest element count pixels across the
thinnest bar (1D) or divide the symbol's side by its module count (2D).

## Synthetic scenes (development only)

Rendered barcodes, not captures. They exercised the pipeline while no camera
was reachable and say nothing about optics. One 1920x1080 label carrying nine
symbols (Code128, Code39, Code93, EAN13, ITF, DataMatrix, QR, PDF417, Aztec),
mild blur and noise, then transformed. Recorded 2026-12-19, release build, Mac
Studio, all passes in parallel:

| Scene | Read | Decode time | Notes |
|---|---|---|---|
| upright | 9 / 9 | 275 ms | all by `raw` |
| rotated 8° | 9 / 9 | 414 ms | |
| rotated 90° | 9 / 9 | 474 ms | |
| rotated 180° | 9 / 9 | 490 ms | |
| rotated 45° | 9 / 9 | 702 ms | 1D codes by `rot45` |
| rotated 135° | 8 / 9 | 627 ms | ITF missed |
| rotated 20° | 2 / 9 | 325 ms | 1D codes are outside the decoder's skew tolerance, and 25° off the `rot45` pass |
| inverted polarity | 9 / 9 | 160 ms | all by `invert` |
| low contrast with a brightness ramp | 9 / 9 | 227 ms | 2D codes by `contrast` |
| half size (narrowest bar about 1.5 px) | 4 / 9 | 82 ms | every 1D code missed |
| blur sigma 2 px (narrowest bar about 3 px) | 4 / 9 | 355 ms | every 1D code missed |
| one Code128, 2592x1944, heavy blur | 1 / 1 | 592 ms | only by `down2` |
| random rectangles, no codes | 0 decoded | 505 ms | no false reads |
| uniform noise, no codes | 0 decoded | 260 ms | no false reads |

No scene above produced a wrong value. The test suite's adversarial scenes
(torn, truncated and spliced 1D codes at 0, 45 and 90 degrees) did, twice, before
the bar-count and full-height quiet-zone checks went in: a slice of a larger
code read as a UPC-E or EAN-8. Those scenes are in `crates/squint-core/tests/`
and now decode to the drawn value or to nothing.
