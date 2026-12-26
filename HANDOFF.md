# Handoff: reel-kit (Dec 12 2026)

Git repo at `~/reel-kit`, public at github.com/memohnsen/reel-kit (code, specs
and docs only). No reel was posted, scheduled, uploaded or sent, and atlas-rn and the MeetCal repos were not modified.

## Commands

```bash
cd ~/reel-kit && cargo build --release && export PATH="$PWD/target/release:$PATH"
reel render --spec samples/atlas/atlas-health-connectors-sample.json   # one command, end to end
reel check --spec <spec>        # validate + manifest lint in under a second
reel sheet --spec <spec>        # the whole reel in one labelled picture
reel draft --spec <spec>        # half-size cut with sound [--from s --to s]
reel still --spec <spec> --at 3.2 [--safe-zones]
reel lint <file.mp4> --brand atlas|meetcal [--new]
reel centerpieces | reel tracks | reel new-centerpiece <id> --brand <b>
reel selftest                   # every guardrail fails for its reason (~1 min)
scripts/render-demos.sh         # all demo specs against a scratch ledger
cargo test --release            # 19 tests, including the spec-level selftest
```

## Acceptance status

| # | Item | Status |
| --- | --- | --- |
| 1 | `cargo build --release` on the Mac mini, README with setup and the one command | done |
| 2 | Atlas sample (`samples/atlas/`, logo-snap, 12 s) | PASS, 0 errors / 0 warnings; mixkit-1048 at -14.2 LUFS, -1.9 dBTP; max frame diff 3.1; cover at 1500 ms |
| 2 | MeetCal sample (`samples/meetcal/`, countup-calendar, 11 s) | PASS, 0 errors / 0 warnings; mixkit-1024 at -14.2 LUFS, -1.8 dBTP; max frame diff 3.8; cover at 1500 ms |
| 3 | logo-snap reusable | `specs/demo-logo-snap-three-icons.json`: 3 different icons, 3 depth layers, 3 full-width tiles, other timings, no code change |
| 4 | Five seed centerpieces + demo specs | all six registered (five seeds + the countup-calendar composite), each with a demo spec that renders and passes |
| 5 | Lint catches failures | `reel selftest`: 26 spec cases (too long, rushed headlines, a stage or first number that comes late, wrong accent, missing end card, bottom zone, right edge, repeated centerpiece, undeclared names, real names, denied name, em dash, hashtag, slogan, "official", "lifters", unknown centerpiece, a headline number the data does not give, data nothing draws, a data story opening on the same chart, superlative WARN, good baseline) and 6 synthetic bad videos (31 s, no audio, hard cut, pixels in the bottom 400 px, green pixels, wrong size) |
| 6 | Ledger seeded, render appends, repeat refused | seeded from the format logs; samples appended; the selftest renders a demo twice against a scratch ledger and the second run is refused (`centerpiece-repeat`) before rendering |
| 7 | Commits, renders gitignored | done (`.mp4`, covers, manifests, `.work/`, `out/`, `.cache/` ignored; specs and sidecars committed). Published at github.com/memohnsen/reel-kit (public) without the Mixkit mp3s or the store icons; see README, "Files you download yourself" |

## The connector centerpiece (logo-snap)

Ported from the real v3 code, not just the spec. The project folder is gone, but
the Claude session that built it (`~/.claude-proxy/projects/-home-maddisen-dev-atlas-rn/cfd48fca-...jsonl`)
still has the `lib-v3-head.rs` it wrote and the v4/v5 edits. I read it without
changing anything and sent nothing to the T3 thread. Carried over exactly: the
mulberry seed 20261206 and nearest-neighbour depth placement (14 candidates),
the far/mid layers (46 px / 0.22 / 45 px/s and 80 px / 0.40 / 85 px/s, 14 px sway
over 7 s, up to 30 deg/s spin), the hero flight (size 84 to 170 on p^1.4,
smoothstep x, ease-out y, 40 px drift, decaying tumble), the headline-box
dimming (0.35 until the icon's top edge clears the box), the bottom-anchored
squash, 0.35 s hold, shrink to 0.7 and fade, the tile grow from the 170 px
square, and the outward chart reveal. Apple Health starts at x=884, as in v3. The
sample uses the final v5 set: Oura on Sleep Duration and Health Connect on
Resting Heart Rate (the v3b swap), Samsung Health in WHOOP's old HRV slot,
Apple Health on Body Weight. WHOOP is not live, so it is removed from the kit,
and `connectors/SOURCES.md` says why.

Not recoverable: `derive/gen.mjs` and its data. The sample tiles use the
prototype layout and clearly invented demo values (`demoData: true`), and charts
are blue only (the old red, green and yellow plates are gone, as the brief
requires). The "Make Rate" legend line in the story tile is not drawn.

## Where things are

- Centerpieces: `crates/reelkit/src/centerpieces/` (registry in `mod.rs`).
- Brand tokens: `brands/<brand>/tokens.json`. Components read only these.
- Ledger: `ledger/atlas.jsonl`, `ledger/meetcal.jsonl`.
- Track licences: `audio/royalty-free/LICENSES.md`; the original log is kept at the bottom.
- Deny list: `lint/athlete-names.deny.txt` (empty apart from its header).

## Adding a centerpiece / a track

See README: `reel new-centerpiece <id>` writes the file, its registry line and a
demo spec. A track needs a download from Mixkit or Pixabay Music and a complete
`## Track:` entry in LICENSES.md before `reel` will use it.

## Things to know, and what I could not do

- **The two sample rows are in the real ledgers** (they are the last line of
  each file, with note "demo data; not a posted reel"), because the brief asks a
  successful render to append. While they stand, the next Atlas reel cannot use
  logo-snap and the next MeetCal reel cannot use countup-calendar, and tracks
  mixkit-1048 (Atlas) and mixkit-1024 (MeetCal) count as recent. Delete those
  lines if the samples should not count.
- **Samsung Health icon**: the v5 copy was deleted with `~/reels`, so I
  re-fetched it from its Google Play listing and applied the same 22.37% rounded
  mask (alpha matches the other icons to 0.11%). The raw file and provenance are
  in `brands/atlas/connectors/`.
- **`wrapped-mixkit-traveling-along-94.mp3`** had no licence entry in the seed, so
  `reel` refuses it. Confirm its Mixkit page and add an entry to use it.
- **No real MeetCal capture was in the seed.** The meet-cards demo uses a
  generated stand-in marked DEMO with "Demo City, ST" rows (`names: "demo"`).
  Video captures work (tested with a throwaway clip through fframes' video
  decoder) but have not been tried with a real screen recording.
- **Lint on cuts made outside the kit**: with no `<name>.manifest.json` next to
  the file, the hue check cannot exclude icons or captures and says so. On the
  reference cuts it flags the connector reel (silent, icon colours) and the
  Masters reel (true peak -0.8 dBTP; the logo's blue cells).
- **MeetCal "full width" captures** span the content width (about x 100 to 930,
  no bezel), not the whole frame, because nothing may sit right of x=960.
- **Tabular figures** are laid out digit by digit (usvg ignores
  `font-feature-settings`), so numbers never jitter; the comma keeps its own width.
- **The MeetCal sample's cover** shows the count at 3, with only the first
  calendar days filled. It is legible, but a later `calendar.startAt` would show
  more at 1500 ms if the cover matters for that reel.
- **OCR** runs tesseract on still captures declared `names: "none"` against the deny
  list. With the list empty it finds nothing by design, and video captures get an
  INFO to check by eye.
- **USAW/WSO/host logos** cannot be detected; every report prints the reminder.
