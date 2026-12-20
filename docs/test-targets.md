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

From `squint devices` on the Mac Studio, 2026-12-19. Opened at its highest
resolution the microscope delivers 3200x1800 (YUYV, reported as 30 fps).

## Real targets

One so far, 2026-12-19: a RAM module label (part number F4-3000C15Q-16GVRB), one
3200x1800 frame taken through `squint serve` running as the LaunchAgent, kept
as `fixtures/images/ram-label-2026-12-19.png`.

| Object | Frame | Symbology | Text | Size (px) | Narrowest bar/module (px) | Decoded | Pass |
|---|---|---|---|---|---|---|---|
| RAM module label | `fixtures/images/ram-label-2026-12-19.png` | Code128 | `1605A5000473338` | about 1470 x 250 (about 100 clear of print), tilted about 9 degrees | about 7 (1465 px over at most 200 modules) | yes | `deskew` |

The text matches the serial printed under the bars. It took two changes to
read it, and each failure was separate (checked with `rxing` called directly
and with zxing-cpp as an independent reader):

- **The tilt.** `rxing` reads nothing from the frame as captured and reads it
  once the frame is turned by 9 degrees: a long, low code has no level scan
  line across all its bars, and the nearest fixed rotation is 45. The `deskew`
  pass measures the tilt (10.2 degrees here) and turns the region level.
- **The quiet zone.** Turned level, `rxing` read it and squint refused it. The
  quiet zone was asked to be six *median* run widths, about 15 modules on a
  Code 128, and this label has the word "Feb" 10 modules before the first bar.
  It is now six narrow elements. The label also prints its model number over
  the top of the bars and the serial over the bottom, running past both ends;
  the quiet zones are now required over the clean band between the print, if
  that band is at least a third of the bars' height and holds the scan line.
  Both relaxations apply to Code128 and Code93 only (README, step 4): tried
  on every symbology, they let pieces of codes read as Codabar, ITF and EAN-8
  values.

Whole-frame decode of this frame: about 460 ms (release, Mac Studio, all
passes in parallel).

Method for the pixel numbers: open the full-resolution frame, measure the
symbol's bounding box, and for the narrowest element count pixels across the
thinnest bar (1D) or divide the symbol's side by its module count (2D).

## Known wrong reads

"Exact or absent" does not fully hold for the symbologies with a weak check or
none. A review on 2026-12-20 rendered about 24,000 damaged scenes with random
payloads and found these on `dev` as it stood before the tilted-label change
(they are not caused by it, and it does not fix them):

| Scene (level unless said) | Reported |
|---|---|
| Code128 `712333` cut after module 57 of 68 (stop pattern lost), alone on white | Codabar `-5` |
| ITF `1440045799` with 12 and 9 white modules inserted at modules 64 and 97, 4 px a module | ITF `144004` |
| EAN-13 `622637748837` with modules 51 to 59 whited out, 3 px a module | UPC-E `12263776` |
| Codabar `D1725379:21647.D` with modules 71 to 80 and 163 to 172 whited out, 2 px a module | Codabar `172537:21647.` |
| Two Code39, ITF or Codabar codes of one length joined along a diagonal seam | a mixture, about 6 times in 2,000 random pairs |
| Two Code128 or two Code93 codes of one length joined along a diagonal seam, level or tilted up to 15 degrees | a mixture: 8 of 4,000 random pairs (`dev`: 14); 7 of 160 pairs built so the mixture's check characters fit (`crates/squint-core/tests/strong_splices.rs`, the same 7 on `dev`) |
| The head of one Code128 glued to the tail of another | a mixture: 1 of 4,000 random scenes (`dev`: 5) |

The tilted-label change proof-reads the Code128 and Code93 reads it adds
(tilted, print tight round the bars, the `deskew` pass); a review on
2026-12-20 found no wrong value among those in about 31,000 scenes. The
splices above are reads `dev` already made under the stricter quiet-zone
rules, which are not proof-read. Proof-reading those too closes them but
loses labels with text printed over part of the bars.

One of them is new with the change, though it does not come from the new
rules. Code128 `91886087939186` up to module 51, 3 white modules, then
Code128 `8314156442799794489` from module 29, 45 modules tall, 2 px a module,
tilted -9 degrees: reported as `91886026154342799794489` by `sharpen`. On
`dev` the `threshold` pass read a second mixture at the same place and the
two cancelled; here that second read is measured along the code's own axis,
fails its band check and is dropped before it can dispute. Two attempts to
keep it as a dispute brought back more mixtures than they removed.

What the rest share: the decoder accepts the fragment as a whole symbol, the
fragment reads the same on every line, and nothing in the symbology says a
piece is missing. The quiet-zone search also grows across gaps inside a
damaged code and never checks them. Until that is closed, a consumer that
needs certainty should ignore Code39, ITF, Codabar, UPC-E and short Codabar
reads, or take Code128, Code93 and 2D symbologies only.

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
