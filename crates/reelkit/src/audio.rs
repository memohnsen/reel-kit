//! Royalty-free tracks and the audio mux. A track is usable only when
//! `audio/royalty-free/LICENSES.md` has a `## Track: <id>` entry with its title,
//! artist, source URL, license URL, download date and file. Music and sound
//! effects are never synthesised.

use crate::ledger::LedgerRow;
use crate::media::run;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const TARGET_LUFS: f32 = -14.0;
pub const LIMIT_DB: f32 = -1.5;
pub const FADE_IN: f32 = 0.08;
pub const FADE_OUT: f32 = 0.8;

#[derive(Clone, Debug, Serialize)]
pub struct TrackLicense {
    pub id: String,
    pub file: String,
    pub title: String,
    pub artist: String,
    pub source: String,
    pub license: String,
    pub downloaded: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackFile {
    pub id: String,
    pub path: PathBuf,
    pub license: Option<TrackLicense>,
}

/// `mixkit-1024-delayed-flight.mp3` -> `mixkit-1024`; other names -> their stem.
pub fn track_id(file_name: &str) -> String {
    let stem = file_name.rsplit_once('.').map(|(s, _)| s).unwrap_or(file_name);
    let mut parts = stem.splitn(3, '-');
    match (parts.next(), parts.next()) {
        (Some(src @ ("mixkit" | "pixabay")), Some(num)) if num.chars().all(|c| c.is_ascii_digit()) => format!("{src}-{num}"),
        _ => stem.to_string(),
    }
}

pub fn parse_licenses(md: &str) -> Vec<TrackLicense> {
    let mut out = Vec::new();
    let mut current: Option<(String, Vec<(String, String)>)> = None;
    let flush = |cur: &mut Option<(String, Vec<(String, String)>)>, out: &mut Vec<TrackLicense>| {
        if let Some((id, fields)) = cur.take() {
            let get = |k: &str| fields.iter().find(|(f, _)| f.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
            if let (Some(file), Some(title), Some(artist), Some(source), Some(license), Some(downloaded)) =
                (get("File"), get("Title"), get("Artist"), get("Source"), get("License"), get("Downloaded"))
            {
                out.push(TrackLicense { id, file: file.trim_matches('`').to_string(), title, artist, source, license, downloaded });
            }
        }
    };
    for line in md.lines() {
        if let Some(id) = line.strip_prefix("## Track:") {
            flush(&mut current, &mut out);
            current = Some((id.trim().to_string(), Vec::new()));
        } else if line.starts_with("## ") || line.starts_with("# ") {
            flush(&mut current, &mut out);
        } else if let Some((_, fields)) = current.as_mut() {
            if let Some(rest) = line.trim().strip_prefix("- ") {
                if let Some((k, v)) = rest.split_once(':') {
                    fields.push((k.trim().to_string(), v.trim().to_string()));
                }
            }
        }
    }
    flush(&mut current, &mut out);
    out
}

pub fn list(dir: &Path) -> Result<Vec<TrackFile>> {
    let md = std::fs::read_to_string(dir.join("LICENSES.md")).unwrap_or_default();
    let licenses = parse_licenses(&md);
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let p = e?.path();
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg") {
            continue;
        }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let id = track_id(&name);
        let license = licenses.iter().find(|l| l.id == id && l.file == name).cloned();
        v.push(TrackFile { id, path: p, license });
    }
    v.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(v)
}

/// The track to use: `requested` if given (must be licensed), otherwise the
/// licensed track this brand used longest ago (never used first), skipping the
/// brand's last 3. Ties go to the track least used across every ledger.
pub fn pick<'a>(tracks: &'a [TrackFile], brand_rows: &[LedgerRow], all_rows: &[LedgerRow], requested: Option<&str>) -> Result<&'a TrackFile> {
    if let Some(id) = requested {
        let t = tracks.iter().find(|t| t.id == id || t.path.file_name().and_then(|n| n.to_str()) == Some(id)).with_context(|| format!("no track {id} in audio/royalty-free"))?;
        if t.license.is_none() {
            bail!("track {} has no complete `## Track: {}` entry in LICENSES.md; add title, artist, source URL, license URL, date and file first", t.id, t.id);
        }
        return Ok(t);
    }
    let recent = crate::ledger::last_tracks(brand_rows, 3);
    let last_use = |rows: &[LedgerRow], id: &str| rows.iter().rposition(|r| r.track.as_deref() == Some(id));
    let uses = |id: &str| all_rows.iter().filter(|r| r.track.as_deref() == Some(id)).count();
    tracks
        .iter()
        .filter(|t| t.license.is_some() && !recent.contains(&t.id))
        .min_by_key(|t| (last_use(brand_rows, &t.id).map(|i| i as i64).unwrap_or(-1), uses(&t.id), t.id.clone()))
        .context("no licensed track is free of this brand's last 3 reels; add a track (see README)")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loudness {
    pub integrated_lufs: f32,
    pub true_peak_dbtp: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuxReport {
    pub gain_db: f32,
    pub limit_db: f32,
    pub track_start: f32,
    pub loudness: Loudness,
}

pub fn duration_of(path: &Path) -> Result<f32> {
    let out = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(path).output()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().with_context(|| format!("reading duration of {}", path.display()))
}

fn audio_filter(gain: f32, limit: f32, fade_out_at: f32) -> String {
    format!(
        "volume={gain:.2}dB,alimiter=limit={limit:.2}dB:level=false,afade=t=in:d={FADE_IN},afade=t=out:st={fade_out_at:.3}:d={FADE_OUT}:curve=cub"
    )
}

fn render_wav(track: &Path, start: f32, dur: f32, filter: &str, wav: &Path) -> Result<()> {
    run(Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-ss", &format!("{start:.3}"), "-t", &format!("{dur:.3}"), "-i"])
        .arg(track)
        .args(["-af", filter, "-ar", "48000", "-ac", "2"])
        .arg(wav))
}

/// EBU R128 integrated loudness and true peak of a finished file.
pub fn measure_ebur128(path: &Path) -> Result<Loudness> {
    let out = Command::new("ffmpeg").args(["-nostats", "-v", "info", "-i"]).arg(path).args(["-map", "0:a:0", "-af", "ebur128=peak=true", "-f", "null", "-"]).output()?;
    let err = String::from_utf8_lossy(&out.stderr);
    let summary = err.rsplit("Summary:").next().unwrap_or("");
    let num = |key: &str| -> Option<f32> {
        summary.lines().find(|l| l.trim_start().starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse().ok())
    };
    let i = num("I:").context("ebur128 printed no integrated loudness (is there an audio stream?)")?;
    let tp_section = summary.split("True peak:").nth(1).unwrap_or("");
    let tp = tp_section
        .lines()
        .find(|l| l.trim_start().starts_with("Peak:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    Ok(Loudness { integrated_lufs: i, true_peak_dbtp: tp })
}

/// How far from the target the finished loudness may land before another pass.
const TOLERANCE_LU: f32 = 0.2;
const MAX_PASSES: usize = 8;

/// Cut `dur` seconds of `track` to AAC 192k 48 kHz stereo at `out`: 0.08s fade in, 0.8s
/// cubic fade out, and a limiter, with the gain corrected until the encoded file is at -14
/// LUFS and its true peak is at most -1.5 dBTP. The result is cached under `cache_dir` by
/// track, start and length, so rendering the same reel again reuses it.
pub fn prepare(track: &Path, start: f32, dur: f32, out: &Path, work: &Path, cache_dir: &Path) -> Result<MuxReport> {
    std::fs::create_dir_all(work)?;
    std::fs::create_dir_all(cache_dir)?;
    let bytes = std::fs::read(track).with_context(|| format!("reading {}", track.display()))?;
    let recipe = format!("{}|{start:.3}|{dur:.3}|{TARGET_LUFS}|{LIMIT_DB}|{FADE_IN}|{FADE_OUT}|{TOLERANCE_LU}", crate::media::hex_digest(&bytes));
    let key = &crate::media::hex_digest(recipe.as_bytes())[..16];
    let cached = cache_dir.join(format!("audio-{key}.m4a"));
    let cached_report = cache_dir.join(format!("audio-{key}.json"));
    if let (true, Ok(json)) = (cached.is_file(), std::fs::read(&cached_report)) {
        std::fs::copy(&cached, out)?;
        return serde_json::from_slice(&json).with_context(|| format!("reading {}", cached_report.display()));
    }

    let fade_out_at = (dur - FADE_OUT).max(0.0);
    let wav = work.join("audio.wav");
    let mut limit = LIMIT_DB;
    render_wav(track, start, dur, &audio_filter(0.0, limit, fade_out_at), &wav)?;
    let mut gain = TARGET_LUFS - measure_ebur128(&wav)?.integrated_lufs;
    let mut pass = 1;
    let report = loop {
        render_wav(track, start, dur, &audio_filter(gain, limit, fade_out_at), &wav)?;
        run(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&wav).args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2"]).arg(out))?;
        let loudness = measure_ebur128(out)?;
        let short = TARGET_LUFS - loudness.integrated_lufs;
        let over_peak = loudness.true_peak_dbtp - LIMIT_DB;
        if (over_peak <= 0.05 && short.abs() <= TOLERANCE_LU) || pass == MAX_PASSES {
            break MuxReport { gain_db: gain, limit_db: limit, track_start: start, loudness };
        }
        if over_peak > 0.05 {
            limit -= over_peak + 0.1;
        }
        gain += short;
        pass += 1;
    };
    // Rename into place, the report last, so another render never reads a half-written entry.
    let tmp = cache_dir.join(format!("audio-{key}.{}.tmp", std::process::id()));
    std::fs::copy(out, &tmp)?;
    std::fs::rename(&tmp, &cached)?;
    std::fs::write(&tmp, serde_json::to_vec(&report)?)?;
    std::fs::rename(&tmp, &cached_report)?;
    Ok(report)
}

/// Join the silent cut and the prepared audio without re-encoding either.
pub fn mux(video: &Path, audio: &Path, out: &Path) -> Result<()> {
    run(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(video).arg("-i").arg(audio).args(["-map", "0:v:0", "-map", "1:a:0", "-c", "copy", "-shortest", "-movflags", "+faststart"]).arg(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn row(track: &str) -> LedgerRow {
        LedgerRow {
            date: "2026-12-12".into(),
            slug: "t".into(),
            brand: "atlas".into(),
            centerpiece: "x".into(),
            format: "x".into(),
            track: Some(track.into()),
            duration: None,
            file: None,
            repeat_override: false,
            note: None,
        }
    }

    #[test]
    fn only_tracks_with_a_full_license_entry_are_usable() {
        assert_eq!(track_id("mixkit-1024-delayed-flight.mp3"), "mixkit-1024");
        assert_eq!(track_id("pixabay-123456-some-song.mp3"), "pixabay-123456");
        let tracks = list(&kit().join("audio/royalty-free")).unwrap();
        if !tracks.iter().any(|t| t.id == "wrapped-mixkit-traveling-along-94") {
            eprintln!("skipped: the track files are not in this checkout (see LICENSES.md)");
            return;
        }
        let unlicensed: Vec<&str> = tracks.iter().filter(|t| t.license.is_none()).map(|t| t.id.as_str()).collect();
        assert_eq!(unlicensed, vec!["wrapped-mixkit-traveling-along-94"]);
        assert!(pick(&tracks, &[], &[], Some("wrapped-mixkit-traveling-along-94")).is_err());
    }

    #[test]
    fn auto_pick_skips_the_brands_last_three() {
        let tracks = list(&kit().join("audio/royalty-free")).unwrap();
        if tracks.iter().filter(|t| t.license.is_some()).count() < 4 {
            eprintln!("skipped: the track files are not in this checkout (see LICENSES.md)");
            return;
        }
        let rows = vec![row("mixkit-1024"), row("mixkit-1048"), row("mixkit-1164")];
        let t = pick(&tracks, &rows, &rows, None).unwrap();
        assert!(!["mixkit-1024", "mixkit-1048", "mixkit-1164"].contains(&t.id.as_str()));
        assert!(t.license.is_some());
    }
}
