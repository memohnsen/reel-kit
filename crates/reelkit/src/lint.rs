//! Guardrails. Exact checks run on the manifest; the encoded file is then
//! checked with ffprobe, EBU R128 and pixel sampling. ERROR fails the reel.

use crate::brand::{BrandId, EndCardKind, Tokens};
use crate::color::{Rgb, hue_distance, hue_of};
use crate::components::endcard::{EndCard, STAGE_OUT_LEAD};
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP, violates, zones_hit};
use crate::findings::Finding;
use crate::ledger::LedgerRow;
use crate::manifest::{Manifest, Track, VISIBLE};
use crate::spec::Spec;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SLOGANS: [&str; 12] = [
    "try free", "try it free", "try it now", "try atlas", "free trial", "download now", "download today", "sign up", "link in bio", "get started", "start free", "start your free",
];
pub const SUPERLATIVES: [&str; 5] = ["all", "every", "first", "only", "most"];

#[derive(Default)]
pub struct LintInput<'a> {
    pub video: Option<&'a Path>,
    pub manifest: Option<&'a Manifest>,
    pub spec: Option<&'a Spec>,
    pub spec_dir: Option<&'a Path>,
    /// This brand's ledger rows, oldest first.
    pub ledger: &'a [LedgerRow],
    pub allow_repeat: bool,
    pub deny_names: Vec<String>,
    pub track_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measurements {
    pub max_frame_diff: Option<f32>,
    pub max_frame_diff_at: Option<usize>,
    pub integrated_lufs: Option<f32>,
    pub true_peak_dbtp: Option<f32>,
    pub duration: Option<f32>,
}

pub fn read_deny_list(kit_root: &Path) -> Vec<String> {
    std::fs::read_to_string(kit_root.join("lint/athlete-names.deny.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_lowercase)
        .collect()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(String::from).collect()
}

fn contains_phrase(text: &str, phrase: &str) -> bool {
    let w = words(text);
    let p = words(phrase);
    !p.is_empty() && w.windows(p.len()).any(|win| win == p.as_slice())
}

/// Copy rules over every on-screen string.
pub fn lint_copy(texts: &[String], brand: BrandId) -> Vec<Finding> {
    let mut f = Vec::new();
    for t in texts {
        if t.contains('\u{2014}') {
            f.push(Finding::error("copy-em-dash", format!("em dash in {t:?}")));
        }
        if t.char_indices().any(|(i, c)| c == '#' && t[i + 1..].chars().next().is_some_and(|n| n.is_alphanumeric() || n == '_')) {
            f.push(Finding::error("copy-hashtag", format!("hashtag in {t:?}")));
        }
        let w = words(t);
        if brand == BrandId::Meetcal && w.iter().any(|x| x == "lifter" || x == "lifters") {
            f.push(Finding::error("copy-lifters", format!("MeetCal copy says athletes, never lifters: {t:?}")));
        }
        if w.iter().any(|x| x == "official") {
            f.push(Finding::error("copy-official", format!("the word \"official\" in {t:?}")));
        }
        for s in SLOGANS {
            if contains_phrase(t, s) {
                f.push(Finding::error("copy-slogan", format!("slogan line {s:?} in {t:?}")));
            }
        }
        for s in SUPERLATIVES {
            if w.iter().any(|x| x == s) {
                f.push(Finding::warn("copy-superlative", format!("superlative {s:?} in {t:?}; check the claim is true")));
            }
        }
    }
    f
}

pub fn lint_names(texts: &[String], deny: &[String]) -> Vec<Finding> {
    let mut f = Vec::new();
    for t in texts {
        for name in deny {
            if contains_phrase(t, name) {
                f.push(Finding::error("names-deny", format!("{t:?} contains a denied athlete name")));
            }
        }
    }
    f
}

pub fn lint_reuse(centerpiece: &str, ledger: &[LedgerRow], allow: bool) -> Vec<Finding> {
    let last = crate::ledger::last_centerpieces(ledger, 2);
    if last.iter().any(|c| c == centerpiece) {
        if allow {
            return vec![Finding::warn(
                "centerpiece-repeat-override",
                format!("!!! {centerpiece} is among this brand's last 2 reels ({}); --allow-repeat-centerpiece overrides it and the ledger records the override", last.join(", ")),
            )];
        }
        return vec![Finding::error("centerpiece-repeat", format!("{centerpiece} is among this brand's last 2 reels ({}); pick or remix another centerpiece, or open a data story on another chart", last.join(", ")))];
    }
    Vec::new()
}

pub fn lint_track(track: Option<&str>, ledger: &[LedgerRow]) -> Vec<Finding> {
    match track {
        Some(t) if crate::ledger::last_tracks(ledger, 3).iter().any(|x| x == t) => vec![Finding::warn("track-recent", format!("track {t} was used in one of this brand's last 3 reels"))],
        _ => Vec::new(),
    }
}

/// The longest reel, the shortest, and the shortest with more than one headline.
pub const MAX_SECONDS: f32 = 30.0;
pub const MIN_SECONDS: f32 = 7.0;
pub const MIN_MULTI_BEAT_SECONDS: f32 = 18.0;
/// A headline stays this long, or this long when something is pressed under it.
pub const MIN_BEAT_SECONDS: f32 = 4.0;
pub const MIN_CLICK_BEAT_SECONDS: f32 = 6.0;
/// After a press, nothing else happens for this long.
pub const MIN_CLICK_HOLD_SECONDS: f32 = 1.0;
/// Timing slack: a frame of rounding either way.
const SLACK: f32 = 2.0 / 30.0;

pub fn lint_length(seconds: f32) -> Option<Finding> {
    if seconds > MAX_SECONDS + SLACK {
        Some(Finding::error("length", format!("duration {seconds:.2}s is longer than {MAX_SECONDS:.0}s")))
    } else if seconds < MIN_SECONDS {
        Some(Finding::warn("length", format!("duration {seconds:.2}s is shorter than {MIN_SECONDS:.0}s")))
    } else {
        None
    }
}

/// Maddisen's pacing rules (Dec 18, 2026): time to read every headline and to see what
/// every press did. They warn, so a deliberate quick beat is possible.
pub fn lint_pacing(m: &Manifest) -> Vec<Finding> {
    let mut f = Vec::new();
    // The last headline leaves with the stage, just before the end card.
    let stage_out = m.end_card_start.map_or(m.duration, |s| s - STAGE_OUT_LEAD);
    // When each headline shows. A beat may be left without lines, so indexes can skip.
    let mut beats: BTreeMap<usize, (f32, f32)> = BTreeMap::new();
    for e in &m.texts {
        let Some(beat) = e.id.strip_prefix("hook.b").and_then(|id| id.split('.').next()?.parse().ok()) else { continue };
        let (start, end) = beats.entry(beat).or_insert((e.start, e.end));
        *start = start.min(e.start);
        *end = end.max(e.end);
    }
    let beats: Vec<(f32, f32)> = beats.into_values().collect();
    if beats.len() > 1 && m.duration < MIN_MULTI_BEAT_SECONDS - SLACK {
        f.push(Finding::warn("pacing-length", format!("{} headlines in {:.1}s; a reel with several usually needs {MIN_MULTI_BEAT_SECONDS:.0} to {MAX_SECONDS:.0}s", beats.len(), m.duration)));
    }
    for (i, &(start, gone)) in beats.iter().enumerate() {
        let end = beats.get(i + 1).map_or(stage_out, |next| next.0).min(gone);
        let pressed = m.clicks.iter().any(|c| (start..end).contains(c));
        let (min, why) = if pressed { (MIN_CLICK_BEAT_SECONDS, " because something is pressed under it") } else { (MIN_BEAT_SECONDS, "") };
        if end - start < min - SLACK {
            f.push(Finding::warn("pacing-beat", format!("headline {} is up for {:.1}s ({start:.1} to {end:.1}s); give it {min:.0}s or more{why}", i + 1, end - start)));
        }
    }
    let mut clicks = m.clicks.clone();
    clicks.sort_by(f32::total_cmp);
    for (i, &click) in clicks.iter().enumerate() {
        let next_beat = beats.iter().map(|b| b.0).find(|s| *s > click).unwrap_or(stage_out);
        let (next, what) = match clicks.get(i + 1) {
            Some(&c) if c < next_beat => (c, "the next press"),
            _ if next_beat < stage_out => (next_beat, "the next headline"),
            _ => (stage_out, "the end card"),
        };
        if next - click < MIN_CLICK_HOLD_SECONDS - SLACK {
            f.push(Finding::warn("pacing-hold", format!("the press at {click:.1}s is followed by {what} {:.1}s later; hold the result for 1 to 1.5s", next - click)));
        }
    }
    f
}

/// The picture, and the first number of a reel that is about numbers, are up by now.
pub const OPENING_SECONDS: f32 = 2.0;
/// The share of the stage a picture covers.
const MIN_PICTURE: f32 = 0.05;
/// Thinner shapes are axes and rules, and smaller text is labels: an empty chart, not a picture.
const MIN_SHAPE: f32 = 8.0;
const MIN_PICTURE_TEXT: f32 = 84.0;
/// A still number shorter than this (its whole line, in px) labels an axis or a reference line.
const MIN_VALUE_HEIGHT: f32 = 42.0;

/// `41%`, `1,096+`, `322 reps` or `1 in 6`, but not `2nd`, `6-12 mo` or a sentence.
fn is_value(text: &str) -> bool {
    let number = text.trim_start_matches(['+', '-', '$']);
    let unit = number.trim_start_matches(|c: char| c.is_ascii_digit() || c == ',' || c == '.');
    if unit.len() == number.len() {
        return false;
    }
    match unit.strip_prefix(' ') {
        Some(word) => word.chars().all(char::is_alphabetic) || word.strip_prefix("in ").is_some_and(|n| n.parse::<u32>().is_ok()),
        None => matches!(unit, "" | "%" | "+" | "x"),
    }
}

/// Whether a headline already gives a number, other than a year.
fn states_a_number(line: &str) -> bool {
    line.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '%' | '+'))).any(|w| {
        let year = w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.chars().all(|c| c.is_ascii_digit());
        is_value(w) && !year
    })
}

/// People decide in the first seconds whether to stay, so the opening shows the picture, not
/// a headline over an empty stage or a chart still waiting for its numbers.
pub fn lint_opening(m: &Manifest, tokens: &Tokens) -> Vec<Finding> {
    let mut f = Vec::new();
    let limit = OPENING_SECONDS + SLACK;
    let stage: Vec<&Track> = m.tracks.iter().filter(|t| !matches!(t.role.as_str(), "background" | "hook" | "debug") && !t.role.starts_with("end-card")).collect();
    let sample = |t: &Track, frame: usize| t.samples.binary_search_by(|s| (s[0] as usize).cmp(&frame)).ok().map(|i| t.samples[i]);

    // How much of the stage is covered, on a grid of 20 px cells.
    let s = tokens.stage;
    let covered = |frame: usize| {
        let drawn = |t: &Track| {
            let s = sample(t, frame)?;
            let (w, h) = (s[3] - s[1], s[4] - s[2]);
            let picture = if t.kind == "text" { h >= MIN_PICTURE_TEXT } else { w.min(h) >= MIN_SHAPE };
            (picture && s[5] >= 0.5).then_some(s)
        };
        let boxes: Vec<[f32; 6]> = stage.iter().filter_map(|t| drawn(t)).collect();
        let (columns, rows) = ((s.w / 20.0) as usize, (s.h / 20.0) as usize);
        let cells = (0..columns * rows).filter(|i| {
            let (x, y) = (s.x + 20.0 * ((i % columns) as f32 + 0.5), s.y + 20.0 * ((i / columns) as f32 + 0.5));
            boxes.iter().any(|b| x + 10.0 > b[1] && x - 10.0 < b[3] && y + 10.0 > b[2] && y - 10.0 < b[4])
        });
        cells.count() as f32 / (columns * rows) as f32
    };
    match (0..m.frames).find(|frame| covered(*frame) >= MIN_PICTURE).map(|frame| frame as f32 / m.fps) {
        Some(at) if at <= limit => {}
        Some(at) => f.push(Finding::warn("opening-picture", format!("the stage has no picture until {at:.1}s, only labels at most; bring it in by {OPENING_SECONDS:.0}s"))),
        None => f.push(Finding::warn("opening-picture", format!("the stage never has a picture, only labels at most; show one by {OPENING_SECONDS:.0}s"))),
    }

    // App screens and icons are what their reel is about, and a headline with the number in it
    // gives the answer while the chart builds up to it.
    let headline = m.texts.iter().filter(|e| e.id.starts_with("hook.b0.")).any(|e| states_a_number(&e.text));
    if headline || stage.iter().any(|t| t.kind == "image" && t.samples.iter().any(|s| s[0] / m.fps <= limit && s[5] >= 0.5)) {
        return f;
    }
    let first = m
        .texts
        .iter()
        .filter(|e| e.role == "centerpiece")
        .filter_map(|e| {
            let (at, text) = e.landed.as_ref()?;
            let line = stage.iter().find(|t| t.id == e.id).and_then(|t| sample(t, (at * m.fps).round() as usize))?;
            let shown = e.counts || e.color == tokens.colors.accent || line[4] - line[2] >= MIN_VALUE_HEIGHT;
            (is_value(text) && shown).then_some((*at, text))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((at, text)) = first.filter(|(at, _)| *at > limit) {
        f.push(Finding::warn("opening-number", format!("the first number, {text:?}, is only there to read at {at:.1}s; start it sooner or count faster, so it lands by {OPENING_SECONDS:.0}s")));
    }
    f
}

pub fn lint_manifest(m: &Manifest, tokens: &Tokens) -> Vec<Finding> {
    let mut f = Vec::new();
    f.extend(lint_length(m.duration));
    f.extend(lint_pacing(m));
    f.extend(lint_opening(m, tokens));
    match m.hook_settled {
        Some(s) if s <= 1.0 + 1e-3 => {}
        Some(s) => f.push(Finding::error("hook-late", format!("the hook is fully on screen only at {s:.2}s; it must be readable by 1.0s"))),
        None => f.push(Finding::error("hook-late", "the hook never settles fully on screen")),
    }
    if !m.texts.iter().any(|e| e.id.starts_with("hook.b0.") && e.start <= 1.0 / 30.0 + 1e-3) {
        f.push(Finding::warn("hook-first-frame", "no hook line is visible by frame 1"));
    }
    for e in m.texts.iter().filter(|e| e.role == "hook") {
        let Some(at) = e.settled_at else { continue };
        let frame = (at * 30.0).round() as usize;
        for tr in m.tracks.iter().filter(|t| (t.kind == "rect" || t.kind == "path") && t.role != "background" && t.role != "debug") {
            if let Some(s) = tr.samples.iter().find(|s| s[0] as usize == frame) {
                let b = [s[1], s[2], s[3], s[4]];
                let tb = e.bbox;
                let covered = (b[2].min(tb[2]) - b[0].max(tb[0])).max(0.0) * (b[3].min(tb[3]) - b[1].max(tb[1])).max(0.0);
                let area = ((tb[2] - tb[0]) * (tb[3] - tb[1])).max(1.0);
                if s[5] > 0.05 && covered / area > 0.6 {
                    f.push(Finding::error("hook-box", format!("hook line {:?} sits on a box or pill ({})", e.text, tr.id)));
                }
            }
        }
    }
    for c in &m.colors {
        let pill_only = c.roles.iter().all(|r| r == "end-card-pill");
        if !tokens.is_allowed_color(c.color, pill_only) {
            f.push(Finding::error("accent", format!("colour {} is off the {} palette (used by {})", c.color.hex(), tokens.brand, c.ids.join(", "))));
        }
    }
    let mut zone_hits = 0;
    for tr in m.tracks.iter().filter(|t| t.role != "background") {
        if tr.role == "debug" {
            f.push(Finding::error("debug-overlay", "the safe-zone debug overlay is in the cut"));
            break;
        }
        if let Some(s) = tr.samples.iter().find(|s| s[5] > 0.01 && violates([s[1], s[2], s[3], s[4]])) {
            if zone_hits < 6 {
                f.push(Finding::error(
                    "safe-zone",
                    format!("{} enters the {} at {:.2}s (bounds {:.0},{:.0} to {:.0},{:.0})", tr.id, zones_hit([s[1], s[2], s[3], s[4]]).join(" and "), s[0] / 30.0, s[1], s[2], s[3], s[4]),
                ));
            }
            zone_hits += 1;
        }
    }
    if zone_hits > 6 {
        f.push(Finding::error("safe-zone", format!("... and {} more elements in the safe zones", zone_hits - 6)));
    }
    lint_end_card(m, tokens, &mut f);
    let texts: Vec<String> = m.texts.iter().filter(|e| e.max_opacity >= VISIBLE).map(|e| e.text.clone()).collect();
    f.extend(lint_copy(&texts, tokens.brand));
    f
}

fn lint_end_card(m: &Manifest, tokens: &Tokens, f: &mut Vec<Finding>) {
    let dur = m.duration;
    let Some(start) = m.end_card_start else {
        f.push(Finding::error("end-card-missing", "no brand end card in the last 1.8s"));
        return;
    };
    if start > dur - 1.8 + 1e-3 {
        f.push(Finding::warn("end-card-short", format!("the end card starts at {start:.2}s, so it is shorter than 1.8s")));
    }
    let last = (m.frames - 1) as f32;
    let at_end = |id: &str| m.tracks.iter().find(|t| t.id == id).and_then(|t| t.samples.iter().find(|s| s[0] == last)).map(|s| s[5]).unwrap_or(0.0);
    let expected = EndCard::expected_texts(tokens);
    for want in &expected {
        if !m.texts.iter().any(|e| e.role == "end-card-text" && &e.text == want && e.end >= dur - 1e-3) {
            f.push(Finding::error("end-card-missing", format!("the end card does not show {want:?} at the end")));
        }
    }
    if at_end("endcard.logo") < 0.95 {
        f.push(Finding::error("end-card-missing", "the brand logo is not on screen at the end"));
    }
    match m.end_card_pill_settled {
        Some(s) if s <= dur - 1.2 + 1e-3 => {}
        Some(s) => f.push(Finding::error("end-card-pill", format!("the pill settles at {s:.2}s, less than 1.2s before the end"))),
        None => f.push(Finding::error("end-card-pill", "the CTA pill never settles")),
    }
    for e in m.visible_texts_between(dur - 1.8, dur) {
        let allowed = e.role == "end-card-text" && expected.contains(&e.text);
        if !allowed {
            f.push(Finding::error("end-card-extra-text", format!("{:?} is on screen during the end card; the card is logo, wordmark and pill only", e.text)));
        }
    }
    if tokens.end_card.kind == EndCardKind::MeetcalTile {
        for id in ["endcard.tile", "endcard.logo"] {
            if let Some(tr) = m.tracks.iter().find(|t| t.id == id) {
                if tr.samples.iter().any(|s| s[5] < 0.999) {
                    f.push(Finding::error("end-card-logo-dimmed", format!("{id} is dimmed during a transition; the MeetCal tile stays at full brightness")));
                }
            }
        }
    }
}

#[derive(Debug, Default)]
struct Probe {
    width: u64,
    height: u64,
    rate: String,
    codec: String,
    profile: String,
    pix_fmt: String,
    audio_codec: Option<String>,
    audio_rate: Option<String>,
    duration: f32,
}

fn probe(path: &Path) -> anyhow::Result<Probe> {
    let out = Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(path).output()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let mut p = Probe::default();
    for s in v["streams"].as_array().cloned().unwrap_or_default() {
        match s["codec_type"].as_str() {
            Some("video") if p.codec.is_empty() => {
                p.width = s["width"].as_u64().unwrap_or(0);
                p.height = s["height"].as_u64().unwrap_or(0);
                p.rate = s["r_frame_rate"].as_str().unwrap_or("").into();
                p.codec = s["codec_name"].as_str().unwrap_or("").into();
                p.profile = s["profile"].as_str().unwrap_or("").into();
                p.pix_fmt = s["pix_fmt"].as_str().unwrap_or("").into();
            }
            Some("audio") if p.audio_codec.is_none() => {
                p.audio_codec = s["codec_name"].as_str().map(String::from);
                p.audio_rate = s["sample_rate"].as_str().map(String::from);
            }
            _ => {}
        }
    }
    p.duration = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    Ok(p)
}

fn moov_before_mdat(path: &Path) -> Option<bool> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 8];
    let mut offset = 0u64;
    use std::io::{Seek, SeekFrom};
    for _ in 0..64 {
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut header).ok()?;
        let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as u64;
        match &header[4..8] {
            b"moov" => return Some(true),
            b"mdat" => return Some(false),
            _ => {}
        }
        if size < 8 {
            return None;
        }
        offset += size;
    }
    None
}

pub fn lint_format(path: &Path, meas: &mut Measurements) -> Vec<Finding> {
    let mut f = Vec::new();
    let p = match probe(path) {
        Ok(p) => p,
        Err(e) => return vec![Finding::error("format", format!("ffprobe failed: {e}"))],
    };
    meas.duration = Some(p.duration);
    if p.width != 1080 || p.height != 1920 {
        f.push(Finding::error("format", format!("{}x{}, not 1080x1920", p.width, p.height)));
    }
    if p.rate != "30/1" {
        f.push(Finding::error("format", format!("frame rate {}, not 30/1", p.rate)));
    }
    if p.codec != "h264" {
        f.push(Finding::error("format", format!("video codec {}, not H.264", p.codec)));
    } else if p.profile != "High" {
        f.push(Finding::warn("format", format!("H.264 profile {}, expected High", p.profile)));
    }
    if p.pix_fmt != "yuv420p" {
        f.push(Finding::warn("format", format!("pixel format {}, expected yuv420p", p.pix_fmt)));
    }
    if moov_before_mdat(path) == Some(false) {
        f.push(Finding::warn("format", "not faststart (moov after mdat)"));
    }
    f.extend(lint_length(p.duration));
    match (&p.audio_codec, &p.audio_rate) {
        (None, _) => f.push(Finding::error("audio-missing", "no audio stream")),
        (Some(c), r) => {
            if c != "aac" || r.as_deref() != Some("48000") {
                f.push(Finding::error("audio-format", format!("audio is {c} at {} Hz, not AAC 48 kHz", r.clone().unwrap_or_default())));
            }
            match crate::audio::measure_ebur128(path) {
                Ok(l) => {
                    meas.integrated_lufs = Some(l.integrated_lufs);
                    meas.true_peak_dbtp = Some(l.true_peak_dbtp);
                    if (l.integrated_lufs + 14.0).abs() > 1.5 {
                        f.push(Finding::error("loudness", format!("integrated loudness {:.1} LUFS is outside -14 +/- 1.5", l.integrated_lufs)));
                    }
                    if l.true_peak_dbtp > -1.0 {
                        f.push(Finding::error("true-peak", format!("true peak {:.1} dBTP is above -1.0", l.true_peak_dbtp)));
                    }
                }
                Err(e) => f.push(Finding::error("loudness", format!("could not measure loudness: {e}"))),
            }
        }
    }
    f
}

fn inside(rects: &[[f32; 4]], x: usize, y: usize) -> bool {
    let (x, y) = (x as f32, y as f32);
    rects.iter().any(|r| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3])
}

/// Decode every frame and check hard cuts, safe-zone pixels, off-palette hues
/// (outside capture/icon/logo rects) and the end card's pill colour. Frames are decoded at
/// half size without smoothing: every second pixel of every second row.
pub fn lint_pixels(path: &Path, tokens: &Tokens, m: Option<&Manifest>, meas: &mut Measurements) -> Vec<Finding> {
    let mut f = Vec::new();
    const STEP: usize = 2;
    let (w, h) = (1080 / STEP, 1920 / STEP);
    let mut child = match Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-vf", &format!("scale={w}:{h}:flags=neighbor"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return vec![Finding::error("pixels", format!("could not decode: {e}"))],
    };
    let mut stdout = child.stdout.take().expect("piped");
    let mut prev: Option<Vec<u8>> = None;
    let mut buf = vec![0u8; w * h * 3];
    let hues = tokens.accent_hues(true);
    let luma_max = tokens.lint.safe_zone_luma as f32;
    let mut frame = 0usize;
    let mut max_diff = 0.0f32;
    let mut max_at = 0usize;
    let (mut zone_errors, mut accent_errors, mut diff_errors, mut diff_warns) = (0, 0, 0, 0);
    if m.is_none() {
        f.push(Finding::warn("pixels-no-manifest", "no manifest next to the file: accent pixels inside captures and icons cannot be excluded"));
    }
    while stdout.read_exact(&mut buf).is_ok() {
        if let Some(p) = &prev {
            let mut sum = 0u64;
            let mut n = 0u64;
            for y in 0..h {
                let row = y * w * 3;
                for x in 0..w {
                    let i = row + x * 3;
                    sum += (buf[i] as i32 - p[i] as i32).unsigned_abs() as u64 + (buf[i + 1] as i32 - p[i + 1] as i32).unsigned_abs() as u64 + (buf[i + 2] as i32 - p[i + 2] as i32).unsigned_abs() as u64;
                    n += 3;
                }
            }
            let d = sum as f32 / n as f32;
            if d > max_diff {
                max_diff = d;
                max_at = frame;
            }
            if d >= 20.0 {
                if diff_errors < 3 {
                    f.push(Finding::error("frame-diff", format!("frame {frame} ({:.2}s) differs from the previous by {d:.1} (a hard cut; limit 20)", frame as f32 / 30.0)));
                }
                diff_errors += 1;
            } else if d >= 12.0 {
                if diff_warns < 3 {
                    f.push(Finding::warn("frame-diff", format!("frame {frame} ({:.2}s) differs by {d:.1} (12 to 20 is a near cut)", frame as f32 / 30.0)));
                }
                diff_warns += 1;
            }
        }
        if frame % 5 == 0 {
            let media = m.map(|m| m.media_rects(frame, 4.0)).unwrap_or_default();
            let mut zone = 0usize;
            let mut off = 0usize;
            let mut off_sample = None;
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 3;
                    let (x, y) = (x * STEP, y * STEP);
                    let (r, g, b) = (buf[i], buf[i + 1], buf[i + 2]);
                    let in_zone = (y as f32) < SAFE_TOP || (y as f32) >= SAFE_BOTTOM || (x as f32) >= SAFE_RIGHT;
                    let luma = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
                    if in_zone && luma > luma_max {
                        zone += 1;
                    }
                    let mx = r.max(g).max(b);
                    let chroma = mx - r.min(g).min(b);
                    if chroma > 48 && mx > 80 && !inside(&media, x, y) {
                        let hue = hue_of(r, g, b);
                        if hues.iter().all(|a| hue_distance(*a, hue) > 22.0) {
                            off += 1;
                            off_sample.get_or_insert(Rgb(r, g, b));
                        }
                    }
                }
            }
            if zone > 10 {
                if zone_errors < 3 {
                    f.push(Finding::error("safe-zone-pixels", format!("frame {frame} ({:.2}s) has about {} visible pixels in the safe zones", frame as f32 / 30.0, zone * 4)));
                }
                zone_errors += 1;
            }
            if off > 40 {
                if accent_errors < 3 {
                    f.push(Finding::error(
                        "accent-pixels",
                        format!("frame {frame} ({:.2}s) has about {} off-palette pixels outside captures (e.g. {})", frame as f32 / 30.0, off * 4, off_sample.map(|c| c.hex()).unwrap_or_default()),
                    ));
                }
                accent_errors += 1;
            }
        }
        let spare = prev.take().unwrap_or_else(|| vec![0u8; w * h * 3]);
        prev = Some(std::mem::replace(&mut buf, spare));
        frame += 1;
    }
    let _ = child.wait();
    meas.max_frame_diff = Some(max_diff);
    meas.max_frame_diff_at = Some(max_at);
    if frame == 0 {
        f.push(Finding::error("pixels", "no frames decoded"));
    }
    if let (Some(m), Some(last)) = (m, prev) {
        if let Some(tr) = m.tracks.iter().find(|t| t.id == "endcard.pill") {
            if let Some(s) = tr.samples.last() {
                let (cx, cy) = (((s[1] + s[3]) / 2.0) as usize / STEP, ((s[2] + s[4]) / 2.0 - 30.0) as usize / STEP);
                let mut acc = [0u64; 3];
                let mut n = 0;
                for y in cy.saturating_sub(2)..(cy + 2).min(h) {
                    for x in cx.saturating_sub(60)..(cx + 60).min(w) {
                        let i = (y * w + x) * 3;
                        if (last[i] as u32 + last[i + 1] as u32 + last[i + 2] as u32) < 700 {
                            acc[0] += last[i] as u64;
                            acc[1] += last[i + 1] as u64;
                            acc[2] += last[i + 2] as u64;
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    let c = Rgb((acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8);
                    if hues.iter().all(|a| hue_distance(*a, c.hue()) > 20.0) || c.chroma() < 30 {
                        f.push(Finding::error("end-card-pixels", format!("the last frame's pill reads as {}, not the brand CTA colour", c.hex())));
                    }
                }
            }
        }
    }
    f
}

/// OCR captures declared `names: "none"` and match the deny list (tesseract when installed).
pub fn lint_ocr(spec: &Spec, spec_dir: &Path, deny: &[String]) -> Vec<Finding> {
    if spec.names.as_deref() != Some("none") || spec.captures.is_empty() {
        return Vec::new();
    }
    if Command::new("tesseract").arg("--version").output().is_err() {
        return vec![Finding::warn("ocr-skipped", "tesseract is not installed, so captures declared names: none were not OCR-checked")];
    }
    let mut f = Vec::new();
    for c in &spec.captures {
        let p: PathBuf = crate::media::resolve_relative(&c.path, spec_dir);
        if crate::media::is_video_path(&p) {
            f.push(Finding::info("ocr-video", format!("capture {} is a video; OCR checks stills only, so check it by eye", c.id)));
            continue;
        }
        let out = Command::new("tesseract").arg(&p).arg("stdout").stderr(Stdio::null()).output();
        if let Ok(o) = out {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            for name in deny {
                if contains_phrase(&text, name) {
                    f.push(Finding::error("names-ocr", format!("capture {} declared names: none, but OCR finds a denied name", c.id)));
                }
            }
        }
    }
    f
}

/// Everything, in order.
pub fn lint(input: &LintInput, tokens: &Tokens) -> (Vec<Finding>, Measurements) {
    let mut f = Vec::new();
    let mut meas = Measurements::default();
    let centerpiece = input.manifest.map(|m| m.centerpiece.clone()).or_else(|| input.spec.map(|s| s.look()));
    if let (Some(spec), Some(dir)) = (input.spec, input.spec_dir) {
        f.extend(spec.validate(dir).into_iter().filter(|x| x.code != "length" || input.manifest.is_none()));
        f.extend(lint_ocr(spec, dir, &input.deny_names));
        if input.manifest.is_none() {
            f.extend(lint_copy(&spec.copy_lines(), tokens.brand));
        }
    } else if let Some(m) = input.manifest {
        match m.names.as_deref() {
            None => f.push(Finding::error("names-undeclared", "the reel never declared `names`")),
            Some("real") => f.push(Finding::error("names-real", "names: \"real\" is not allowed")),
            _ => {}
        }
    }
    if let Some(cp) = &centerpiece {
        if crate::centerpieces::find(cp).is_none() && !cp.starts_with("legacy:") {
            f.push(Finding::error("centerpiece-unknown", format!("unknown centerpiece {cp:?}")));
        }
        f.extend(lint_reuse(cp, input.ledger, input.allow_repeat));
    }
    f.extend(lint_track(input.track_id.as_deref(), input.ledger));
    if let Some(m) = input.manifest {
        f.extend(lint_manifest(m, tokens));
        let texts: Vec<String> = m.texts.iter().map(|e| e.text.clone()).collect();
        f.extend(lint_names(&texts, &input.deny_names));
    } else if let Some(spec) = input.spec {
        f.extend(lint_names(&spec.copy_lines(), &input.deny_names));
    }
    if let Some(v) = input.video {
        f.extend(lint_format(v, &mut meas));
        f.extend(lint_pixels(v, tokens, input.manifest, &mut meas));
    }
    f.push(Finding::info("logos", "check any logo visible in the captures by eye: no USAW, WSO or host marks"));
    if input.spec.map(|s| s.demo_data).unwrap_or(false) || input.manifest.map(|m| m.demo_data).unwrap_or(false) {
        f.push(Finding::info("demo-data", "this reel shows invented demo numbers; do not present them as real data"));
    }
    dedupe(&mut f);
    (f, meas)
}

pub fn dedupe(f: &mut Vec<Finding>) {
    let mut seen = std::collections::HashSet::new();
    f.retain(|x| seen.insert((x.level, x.code.clone(), x.message.clone())));
}
