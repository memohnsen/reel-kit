# reel-kit

A standalone kit for the daily Atlas and MeetCal vertical reels, built on
[fframes](https://github.com/dmtrKovalenko/fframes) 1.4.0 (CPU backend, MIT).
The kit owns the frame and the plumbing: canvas, hook, capture frames, end card,
safe zones, audio, export, cover, lint and ledger. Each reel supplies one crafted
**centerpiece** from a growing library, remixed through its parameters.

```
brands/<brand>/      tokens.json (the single source of every colour, font and size), fonts, logo, icons
crates/reelkit/      the library: components/, centerpieces/, manifest, lint, pipeline
crates/reelkit-cli/  the `reel` binary
audio/royalty-free/  licensed tracks + LICENSES.md (one `## Track:` entry per usable file)
ledger/<brand>.jsonl one JSON row per finished reel, newest last
lint/                athlete-names.deny.txt
specs/               demo specs (at least one per centerpiece) and the fake demo capture
samples/             the two acceptance reels: specs and sidecars (the .mp4s and covers are gitignored)
scripts/             render-demos.sh, reference-mux.sh (the original recipe)
vendor/svgr/         the drawing library with one change (see its REEL-KIT.md)
```

## Setup

Needs Rust (stable), `ffmpeg`/`ffprobe`, ImageMagick (`magick`, for icon mip
levels) and optionally `tesseract` (OCR of captures).

```bash
cd ~/reel-kit
cargo build --release          # first build compiles ffmpeg-sys for fframes: ~5 min
export PATH="$PWD/target/release:$PATH"
reel selftest                  # ~1 min; proves the lint catches every guardrail
```

`Cargo.lock` pins fframes 1.4.0 with fframes-media 1.4.0 and svgr-macro 1.4.1, the
set the earlier Atlas reels used. Keep it; fframes-media 1.4.4 does not compile
against fframes 1.4.0.

## Files you download yourself

Two kinds of files are not in this repository, because their licences do not allow
redistributing them. Put them back in place before rendering:

- **Tracks** in `audio/royalty-free/`: Mixkit's licence forbids sharing the raw
  files. Every entry in `audio/royalty-free/LICENSES.md` names its file and its
  Mixkit page; download each track and save it under the listed `File:` name.
  `reel tracks` shows which ones are present and licensed.
- **Connector icons** in `brands/atlas/connectors/` (`oura.png`, `apple-health.png`,
  `health-connect.png`, `samsung-health.png`): third-party store icons.
  `connectors/SOURCES.md` lists each store listing and the one edit allowed (the
  22.37% rounded mask, 512 px). Only the logo-snap specs need them.

Everything else (fonts under the SIL OFL, the Atlas and MeetCal marks, specs,
code) is here. Rendered reels and covers are never committed.

## A reel in 5 minutes

1. Copy the closest spec: `cp specs/demo-chart-build.json specs/my-reel.json`.
2. Edit the copy: `slug`, `hook` (setup line, then the punch line with
   `"accent": true`), optional `beats`, `centerpiece` + `params`, `captures`,
   `names`, `duration`, `out`.
3. Check it in under a second, without rendering:
   `reel check --spec specs/my-reel.json`
4. See the whole reel in one picture, each frame labelled with its time (about a second):
   `reel sheet --spec specs/my-reel.json`, or one full-size frame:
   `reel still --spec specs/my-reel.json --at 3.2`. Both take `--safe-zones` for the red
   zone overlay.
5. Watch it move, at half size with sound (a few seconds):
   `reel draft --spec specs/my-reel.json`. Add `--from 6 --to 9` for only the part you
   changed. Repeat 3 to 5 until it is right; none of them touch the ledger.
6. Render it once: `reel render --spec specs/my-reel.json`

`reel render` validates the spec, refuses an off-guardrail plan before rendering,
draws the frames (1080x1920, 30 fps, CPU, repeated frames once) straight into H.264
High yuv420p with faststart, cuts a licensed track to -14 LUFS alongside, exports
`<slug>.cover.png` at 1500 ms, writes `<slug>.manifest.json` and
`<slug>.reel.json` (`thumbnailOffset: 1500`, track, spec hash, lint result),
lints the file and, only when lint passes, appends to `ledger/<brand>.jsonl`.
A 10 to 12 s reel takes about 2 to 4 s on a 6-core Apple M5 Pro and 5 to 15 s on a
4-core Linux machine.

Without a spec file:

```bash
reel render --brand atlas --centerpiece chart-build --slug weekly-reps \
  --hook "Twelve weeks of reps" --hook "Built up one bar at a time" \
  --params @params.json --names none --duration 10
```

## Spec fields

| Field | Meaning |
| --- | --- |
| `brand` | `atlas` or `meetcal` |
| `slug` | lowercase-dash name of the files |
| `centerpiece`, `params` | registry id and its parameters (see the header of its file) |
| `hook` | `[{text, accent?}]`; on screen from frame 0, settled before 1.0 s. With no `accent` flags the last line takes the accent |
| `data` | the numbers of a `data-story` reel, with their sample sizes (see MeetCal data reels) |
| `beats` | later headlines: `[{at?, lines: [...]}]`, default every 4.5 s |
| `captures` | `[{id, path, crop?, role}]`; params refer to them as `capture:<id>` |
| `names` | required: `none`, `demo` or `blurred` (`real` is refused) |
| `duration` | seconds, up to 30; 18 to 30 for a reel with several headlines (see Pacing) |
| `track`, `trackStart` | a track id from `reel tracks` (default: auto pick) and its start offset |
| `audioFile` | Maddisen's own track or voice instead of the library |
| `out` | output folder, relative to the spec |
| `format` | text for the ledger's format column (default: the centerpiece summary) |
| `demoData` | true when any number on screen is invented |
| `endCard` | drafts only: `false` drops the end card, which lint then refuses |

Media references in params: `brand:<path>` (under `brands/<brand>/`), `kit:<path>`,
`capture:<id>`, or a path relative to the spec. Images and videos both work.

## Commands

```
reel render --spec <file> [--track id] [--audio-file f] [--out dir] [--ledger-dir dir]
            [--no-ledger] [--force-ledger] [--allow-repeat-centerpiece] [--threads n]
reel draft --spec <file> [--from s] [--to s] [--track id] [--out dir]   half size, with sound
reel sheet --spec <file> [--frames 24] [--from s] [--to s] [--safe-zones] [--out png]
reel check --spec <file>               validate + manifest lint, no rendering
reel still --spec <file> --at <s> [--safe-zones]
reel lint <file.mp4> --brand atlas|meetcal [--spec f] [--new]
reel centerpieces
reel tracks
reel new-centerpiece <id> [--brand atlas|meetcal] [--screens]
reel selftest
scripts/render-demos.sh                every demo spec, against a scratch ledger
```

## Centerpieces

| id | what it does |
| --- | --- |
| `logo-snap` | the connector reel's "depth fall into the board": icons fall far to near through dim parallax copies, squash-land on tiles, each landing grows its tile and spills the chart outward |
| `chart-build` | a chart tile grows from an anchor, draws outward (line, bars, stacked, hbars), lands a highlight; optional count-up stat tiles |
| `number-countup` | MeetCal data-highlight: big tabular numbers count up with coral labels, 1 to 3 per beat, progress line |
| `calendar-fill` | month or N-week grid; meet or training days fill in a wave; highlighted date; running count |
| `meet-cards-stack` | real capture crops stack in with depth; a highlight border sweeps to the key row |
| `countup-calendar` | composite: the count climbs in step with the calendar filling below it |
| `device-handoff` | a real watch capture in an unaltered product bezel (or bare) lifts toward the viewer in 3D (perspective strips), steps through real frames with a log press, then crops of each logged set fly on an arc to the phone capture and land with a bounce, revealing its after-state row by row |
| `filmstrip-rewind` | sheet tabs (kit-drawn) flick past into a real editor capture; a cursor opens a real panel that slides in beside it; the panel's real entries come loose as film frames (one per session) on a band with moving sprocket rails, rewind with motion blur, hold on chosen frames, then stop on one that docks above the editor while real after-frames settle row by row |
| `slot-match-cut` | real screenshot crops flip past, a pointer clicks a real action and the app's real confirmation shows, then one real card lifts out and match-cuts into its exact slot on a second real capture (one card, never a whole grid) |
| `clean-tiles-snap` | real capture layers (a sheet, then the app) step through real frames under an eased camera while a pointer clicks into the edited cells; one new blue tile per round leaves the edited cell, arcs and snaps into an editorial tally of clean and jerk tiles beside the capture, the clean total steps up and the jerk tiles stay put |
| `tempo-rest-drop` | split screen, coach console above and athlete iPhone (unaltered bezel) below: a pointer clicks through real console frames crossfaded at one scroll position (real popups drawn past the panel edge, held drags), then crops of the values it set lift off the panel toward the viewer, drop on an arc into the phone and land with a squash and an accent ring as the phone switches to its real after-frame, wave by wave; then the camera pushes in on the phone |
| `data-story` | MeetCal data reels without new code: one chart per headline from 14 chart types, drawn from the spec's `data` block (see below) |

Every centerpiece file starts with a "How to remix" section listing the
parameters that change its look. Lint refuses a centerpiece used in either of
the brand's last two ledger rows (`--allow-repeat-centerpiece` overrides it
loudly and records the override).

## MeetCal data reels

`data-story` needs a spec and no Rust. Copy the `specs/demo-data-*.json` whose charts are
closest, put your numbers in `data`, and pick one chart per headline in `params.charts`
(`null` keeps a chart up for another headline).

```json
"data": {
  "filter": "Open classes at 44 national meets since 2013",
  "series": {
    "leaders": {
      "counted": "classes",
      "rows": [
        { "label": "Best snatch", "count": 470, "n": 599 },
        { "label": "Best clean and jerk", "count": 529, "n": 616 }
      ]
    }
  }
},
"params": { "charts": [{ "kind": "share-bars", "series": "leaders" }] },
"hook": [{ "text": "Lead the snatch and" }, { "text": "you win {leaders.Best snatch} of the time." }]
```

- Write each number once, in `data`. Headlines quote it as `{series.row}`, so changing the
  data changes both. A typed percentage, "1 in 4" or `12,367` that no row gives is refused
  (what a row leaves over counts too: 36% missed, from 64% made).
- Every row needs its sample size. It stays on screen under the chart, with the `filter`.
- `reel check` refuses data that would not read: labels that shrink below 24 px or land on
  each other, parts that do not add up to 100%, a series no chart draws.
- The chart a reel opens on is what may not repeat within two reels. The ledger records it,
  e.g. `data-story:columns`.

| Demo spec | Charts, in order |
| --- | --- |
| `demo-data-lights` | `attempt-lights`, `ring`, `share-bars` |
| `demo-data-columns` | `columns` with a hopping ball, `flow`, `histogram` with a zoom |
| `demo-data-crowd` | `crowd`, `count-dots`, `one-in-n` |
| `demo-data-lines` | `lines` with a ride and a second line, `stacks` |
| `demo-data-scale` | `scale` with a rule, `near-tie`, `bars` |

The header of `centerpieces/data_story/mod.rs` lists every chart's settings, and `data.rs`
the data block's. For a new chart, add a type there that implements `Chart` and name it in
`ChartSpec`; it gets the checks, the sample size and the filter with nothing else to write.

## Adding a centerpiece

```bash
reel new-centerpiece ring-sweep --brand meetcal
```

That writes `crates/reelkit/src/centerpieces/ring_sweep.rs` (a working template
implementing the `Centerpiece` trait, with `INFO` and the remix header), adds
`pub mod ring_sweep;` and `ring_sweep::INFO,` to `centerpieces/mod.rs`, and writes
`specs/demo-ring-sweep.json`.

For a reel that tours real app screens, add `--screens`. The new file then starts with
working screens, camera, phone frame and pointer (stand-in captures until you swap in
real ones) and holds only the hero move. Then:

1. Write the motion in `nodes()`: it is pure (time in, nodes out, no I/O).
   Build nodes with `display::{RectNode, text, tabular_text, ImageNode, PathBuilder}`
   and group them with `Node::group(..).transform(..).opacity(..).clip(..)`.
   Read colours and sizes from `cx.tokens`, never literals. Use `ease::*`
   (soft eases, critically damped springs) and `components::safezones::band_alpha`
   for anything that travels near an edge.
2. `cargo build --release && reel check --spec specs/demo-ring-sweep.json`
3. `reel sheet` and `reel draft` it after each change, then `reel render` it.

Nothing else changes: the harness, manifest and lint pick it up from the registry.

### Shared parts

Use these instead of copying from another centerpiece, so a fix reaches every reel.
Each file starts with its parameters.

| In `components/` | What it does |
| --- | --- |
| `scene.rs` | capture layers under an eased camera, crossfaded frames, pieces that land (`pop`, `grow`, `drop`, `slide`, `wipe`, `fade`), dims, rings, a phone or watch frame per layer, and pointers that stay on their target while the camera moves. `Scene::clicks()` feeds the pacing check |
| `pointer.rs` | the arrow, its press, its click ring and drags, for a centerpiece with its own cursor path |
| `device.rs` | a capture in an unaltered product bezel, and `tilted` for a 3D tilt |
| `capture.rs` | `Shot`, one capture placed or cropped onto the canvas, and `CaptureFrame` |

## Adding a track

Only Mixkit (Stock Music Free License) or Pixabay Music (Pixabay Content
License). Download it into `audio/royalty-free/` as `mixkit-<id>-<title>.mp3`
or `pixabay-<id>-<title>.mp3`, add a `## Track: mixkit-<id>` entry to
`audio/royalty-free/LICENSES.md` with File, Title, Artist, Source, License and
Downloaded, and check `reel tracks` shows `ok`. A track without a complete entry
is refused. Never synthesise music or sound effects.

The auto pick takes a licensed track this brand has not used in its last 3
ledger rows, preferring the one it used longest ago. The audio follows
`scripts/reference-mux.sh`: trim to the video, 0.08 s fade in, 0.8 s cubic fade
out, `alimiter` at -1.5 dB, AAC 192k 48 kHz stereo, faststart. The gain is corrected
until the AAC is within 0.2 LU of -14 LUFS, and the limiter is lowered while its true
peak is above -1.5 dBTP. The result is cached in `.cache/audio`, so rendering the same
length again reuses it.

## Guardrails (lint)

The renderer writes a manifest from the same display list it draws, so most
checks are exact: every string with its bounding box and time range, every text
and shape colour, every element's bounds on every frame (rotations included,
clips applied), the end card start and the pill's settle time. The encoded file
is then checked with ffprobe, EBU R128 and pixel sampling (captures, icons and
logos are excluded from the hue check using the manifest's image rects).

ERROR: longer than 30 s; not 1080x1920 / 30 fps / H.264; no audio; audio not
AAC 48 kHz; loudness outside -14 +/- 1.5 LUFS; true peak above -1.0 dBTP; hook
not settled by 1.0 s; a hook line on a box or pill; any colour off the brand
palette (manifest and pixels); no end card, missing logo/wordmark/pill, pill
settled less than 1.2 s before the end, or any other text in the last 1.8 s; a
dimmed MeetCal tile; anything in the top 250 px, bottom 400 px or right of
x=960 (manifest bounds and pixels); a denied athlete name (manifest and OCR of
`names: "none"` captures); `names` missing or `real`; em dashes, hashtags,
"official", slogan lines, "lifters" on MeetCal; a centerpiece from the brand's
last 2 reels, or a data story opening on the same chart as one of them; a number in a data
story's copy that its data does not give; a frame differing from the previous by 20 or more.

WARN: shorter than 7 s; anything under Pacing or The first 2 seconds below; more than 3 lines in a beat; end card shorter
than 1.8 s; frame difference 12 to 20; the words all, every, first, only, most;
a track from the brand's last 3 reels. Every report also reminds you to check
captures for USAW, WSO and host logos by eye.

### Pacing

Maddisen's rule since Dec 18, 2026 is to slow down. `reel check`, `reel draft` and
`reel render` warn, before drawing anything, when:

- a headline is up for less than 4 s, or less than 6 s when something is pressed under it
- the next press, headline or end card comes less than 1 s after a press (aim for 1 to 1.5 s)
- a reel with several headlines is shorter than 18 s

These are warnings, so fix them by giving the beat more time or cutting a screen, not by
speeding the motion up. The kit knows about presses only when the centerpiece reports
them: implement `clicks()` in any centerpiece with a pointer or a button press. It cannot
judge how fast a cursor or camera moves, so watch the draft for that.

### The first 2 seconds

People decide early whether to keep watching, so `reel check`, `reel draft` and
`reel render` also warn, before drawing anything, when by 2 s:

- the stage has no picture yet. A chart that is only an axis and labels is not one
- a reel about numbers has none to read yet, in the headline or on the stage. A count is
  there to read when it stops, not while it runs, and axis and reference labels do not count

Reels that open on app screens or icons only need the picture. Fix a warning with the
centerpiece's own timing, such as `startAt`, `firstAt` or `raceAt`; its header lists them.
A `data-story` opens in time by itself, except `lines` with a `ride` and no `highlight`. The check cannot tell whether the first number is
the one the headline is about, so look at the opening in `reel sheet`.

## Brand rules the components enforce

- Atlas: canvas #080808, nothing behind it; IBM Plex Sans 400/600/700 only;
  accent #7ea6f5 only (charts too); end card = logo, "Atlas", "Open Atlas" pill, held
  2.6 s.
- MeetCal: ink #0C0B10 with one faint static coral glow near the top; Inter 800 at
  -0.025em only; coral #FA7275 (deep coral #E4484D only as the pill gradient end);
  end card = full-brightness white logo tile (spring pop) and "meetcal.app" pill.
- Captures are real app frames only; the kit never draws app screens, stick
  figures or lifters. MeetCal captures span the content width (about x 100 to 930,
  no bezel) because nothing may sit right of x=960.
