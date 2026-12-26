//! One command: validate, draw and encode, mux, cover, lint, ledger. Drafts and contact
//! sheets draw the same frames smaller, for looking at a reel while it is being made.

use crate::audio::{self, MuxReport};
use crate::brand::Tokens;
use crate::findings::{Finding, Level, has_errors, report};
use crate::ledger::{self, LedgerRow};
use crate::lint::{self, LintInput, Measurements};
use crate::manifest::Manifest;
use crate::media::run;
use crate::plan::Plan;
use crate::spec::{LoadedSpec, Spec};
use crate::video::{HEIGHT, ReelVideo, WIDTH};
use anyhow::{Context, Result, anyhow, bail};
use fframes::sheet::{SheetCell, contact_sheet};
use fframes::{CpuFrameRenderer, MediaDirectory, Previewer, RgbaFrame};
use serde::Serialize;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::Instant;

pub const COVER_MS: u32 = 1500;

#[derive(Clone, Debug, Default)]
pub struct RenderOptions {
    pub kit_root: PathBuf,
    pub out_dir: Option<PathBuf>,
    pub ledger_dir: Option<PathBuf>,
    pub track: Option<String>,
    pub audio_file: Option<PathBuf>,
    pub force_ledger: bool,
    pub no_ledger: bool,
    pub allow_repeat: bool,
    pub threads: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sidecar {
    pub slug: String,
    pub brand: String,
    pub centerpiece: String,
    pub duration: f32,
    pub thumbnail_offset: u32,
    pub track: Option<String>,
    pub audio_file: Option<String>,
    pub spec_hash: String,
    pub names: Option<String>,
    pub demo_data: bool,
    pub file: String,
    pub cover: String,
    pub manifest: String,
    pub lint: LintSummary,
    pub audio: Option<MuxReport>,
    pub rendered_at: String,
    pub repeat_override: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LintSummary {
    pub pass: bool,
    pub errors: usize,
    pub warnings: usize,
    pub findings: Vec<Finding>,
    pub measurements: Measurements,
}

pub fn ledger_dir(opts: &RenderOptions) -> PathBuf {
    opts.ledger_dir.clone().unwrap_or_else(|| opts.kit_root.join("ledger"))
}

pub fn summary(findings: &[Finding], meas: Measurements) -> LintSummary {
    LintSummary {
        pass: !has_errors(findings),
        errors: findings.iter().filter(|f| f.level == Level::Error).count(),
        warnings: findings.iter().filter(|f| f.level == Level::Warn).count(),
        findings: findings.to_vec(),
        measurements: meas,
    }
}

/// The size and x264 settings frames are drawn and encoded with.
struct Quality {
    scale: f64,
    preset: &'static str,
    crf: &'static str,
}

const FINAL: Quality = Quality { scale: 1.0, preset: "slow", crf: "16" };
const DRAFT: Quality = Quality { scale: 0.5, preset: "ultrafast", crf: "20" };
const SHEET_SCALE: f64 = 1.0 / 3.0;
const SHEET_COLUMNS: usize = 6;

/// The staged media of a plan plus the brand's fonts, as fframes loads them.
fn open_media(plan: &Plan, media_dir: &Path) -> Result<MediaDirectory> {
    for f in &plan.tokens.font.files {
        let src = plan.tokens.dir.join(&f.file);
        std::fs::copy(&src, media_dir.join(src.file_name().context("font file name")?))?;
    }
    MediaDirectory::read_folder(media_dir).map_err(|e| anyhow!("{e:?}"))
}

/// Draw `frames` on several threads and hand them to `each` in order. Worker `w` of `n`
/// draws every `n`th frame, so order needs no reordering buffer and memory stays bounded.
fn draw_frames(plan: &Plan, media_dir: &Path, scale: f64, threads: usize, frames: &[usize], mut each: impl FnMut(usize, RgbaFrame) -> Result<()>) -> Result<()> {
    let dir = open_media(plan, media_dir)?;
    let provider = dir.process_media_source().map_err(|e| anyhow!("{e:?}"))?;
    let workers = threads.clamp(1, frames.len().max(1));
    std::thread::scope(|scope| {
        let lanes: Vec<_> = (0..workers)
            .map(|w| {
                let (tx, rx) = sync_channel(2);
                let provider = &provider;
                scope.spawn(move || {
                    let video = ReelVideo::new(plan);
                    let options = fframes::RenderOptions { media: Some(provider), scale_resolution: scale, ..Default::default() };
                    let mut previewer = match Previewer::new(&video, &options) {
                        Ok(p) => p,
                        Err(e) => {
                            let _ = tx.send(Err(anyhow!("{e:?}")));
                            return;
                        }
                    };
                    let mut renderer = CpuFrameRenderer::new(32);
                    for &frame in frames.iter().skip(w).step_by(workers) {
                        let drawn = previewer.render(frame, &mut renderer).map_err(|e| anyhow!("drawing frame {frame}: {e:?}"));
                        // The receiver is gone when another frame or the encoder failed.
                        if tx.send(drawn).is_err() {
                            return;
                        }
                    }
                });
                rx
            })
            .collect();
        for i in 0..frames.len() {
            each(i, lanes[i % workers].recv().context("a drawing thread stopped")??)?;
        }
        Ok(())
    })
}

/// The frames of `range` that differ from the one before, and how long each one shows.
/// Holds repeat the same display list, so they only need drawing once. A video capture
/// moves without changing the list, so then every frame counts as different.
fn distinct_frames(plan: &Plan, range: Range<usize>) -> (Vec<usize>, Vec<usize>) {
    let has_video = plan.media.entries.iter().any(|e| e.is_video);
    let (mut frames, mut shown) = (Vec::new(), Vec::new());
    let mut previous = String::new();
    for frame in range {
        if !has_video {
            let nodes = format!("{:?}", plan.nodes_at(frame));
            if nodes == previous {
                *shown.last_mut().expect("a repeat follows a frame") += 1;
                continue;
            }
            previous = nodes;
        }
        frames.push(frame);
        shown.push(1);
    }
    (frames, shown)
}

/// Draw `range` (CPU) straight into x264: H.264 High, yuv420p, 30 fps, faststart, no audio.
fn encode_silent(plan: &Plan, media_dir: &Path, range: Range<usize>, quality: &Quality, threads: usize, out: &Path) -> Result<()> {
    let (frames, shown) = distinct_frames(plan, range);
    let size = |side: usize| (side as f64 * quality.scale).round() as usize;
    let mut encoder = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-r", "30", "-s", &format!("{}x{}", size(WIDTH), size(HEIGHT)), "-i", "-"])
        .args(["-vf", "scale=out_color_matrix=bt601:out_range=tv,format=yuv420p", "-colorspace", "smpte170m", "-color_range", "tv"])
        .args(["-c:v", "libx264", "-profile:v", "high", "-preset", quality.preset, "-crf", quality.crf, "-movflags", "+faststart"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .context("starting ffmpeg")?;
    let mut pipe = encoder.stdin.take().expect("piped");
    let drawn = draw_frames(plan, media_dir, quality.scale, threads, &frames, |i, frame| {
        for _ in 0..shown[i] {
            pipe.write_all(&frame.pixels).context("ffmpeg stopped reading frames")?;
        }
        Ok(())
    });
    drop(pipe);
    let status = encoder.wait()?;
    drawn?;
    if !status.success() {
        bail!("ffmpeg could not encode {}", out.display());
    }
    Ok(())
}

/// Render one frame to PNG (previews and stills).
pub fn render_still(plan: &Plan, media_dir: &Path, frame: usize, out_png: &Path) -> Result<()> {
    draw_frames(plan, media_dir, 1.0, 1, &[frame], |_, image| image.save_png(out_png).map_err(|e| anyhow!("{e:?}")))
}

/// `count` evenly spaced frames of `range` in one PNG, each labelled with its time.
pub fn render_sheet(plan: &Plan, media_dir: &Path, range: Range<usize>, count: usize, threads: usize, out_png: &Path) -> Result<()> {
    let count = count.clamp(1, range.len().max(1));
    let frames: Vec<usize> = (0..count).map(|i| range.start + (2 * i + 1) * range.len() / (2 * count)).collect();
    let mut cells = Vec::with_capacity(count);
    draw_frames(plan, media_dir, SHEET_SCALE, threads, &frames, |i, frame| {
        cells.push(SheetCell { frame, label: format!("{:.1}s", Plan::time_of(frames[i])) });
        Ok(())
    })?;
    let mut fonts = fframes::usvgr::fontdb::Database::new();
    for f in &plan.tokens.font.files {
        fonts.load_font_file(plan.tokens.dir.join(&f.file))?;
    }
    let sheet = contact_sheet(&cells, SHEET_COLUMNS.min(count), &fonts, &plan.fonts.family).map_err(|e| anyhow!("{e:?}"))?;
    sheet.save_png(out_png).map_err(|e| anyhow!("{e:?}"))
}

pub fn extract_cover(mp4: &Path, png: &Path) -> Result<()> {
    run(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(mp4).args(["-ss", &format!("{:.3}", COVER_MS as f32 / 1000.0), "-frames:v", "1"]).arg(png))
}

pub struct RenderOutcome {
    pub mp4: PathBuf,
    pub findings: Vec<Finding>,
    pub ledger_appended: bool,
}

fn log(msg: &str) {
    eprintln!("reel: {msg}");
}

/// The audio a reel is cut to: a licensed library track, or Maddisen's own file.
struct Soundtrack {
    path: PathBuf,
    start: f32,
    track_id: Option<String>,
}

fn pick_soundtrack(spec: &Spec, spec_dir: &Path, opts: &RenderOptions, brand_rows: &[LedgerRow]) -> Result<Soundtrack> {
    let own = opts.audio_file.clone().or_else(|| spec.audio_file.as_ref().map(|a| crate::media::resolve_relative(a, spec_dir)));
    if let Some(path) = own {
        return Ok(Soundtrack { path, start: 0.0, track_id: None });
    }
    let ldir = ledger_dir(opts);
    let all_rows: Vec<LedgerRow> = crate::brand::BrandId::ALL.iter().flat_map(|b| ledger::read(&ledger::path(&ldir, *b)).unwrap_or_default()).collect();
    let tracks = audio::list(&opts.kit_root.join("audio/royalty-free"))?;
    let requested = opts.track.clone().or(spec.track.clone());
    let track = audio::pick(&tracks, brand_rows, &all_rows, requested.as_deref())?;
    Ok(Soundtrack { path: track.path.clone(), start: spec.track_start.unwrap_or(0.0), track_id: Some(track.id.clone()) })
}

fn out_dir(spec: &Spec, spec_dir: &Path, opts: &RenderOptions) -> PathBuf {
    opts.out_dir.clone().unwrap_or_else(|| match &spec.out {
        Some(o) => crate::media::resolve_relative(o, spec_dir),
        None => opts.kit_root.join("out").join(&spec.slug),
    })
}

/// Cut `range` to `mp4`, preparing the audio while the frames are drawn.
fn cut(plan: &Plan, range: Range<usize>, quality: &Quality, sound: &Soundtrack, work: &Path, opts: &RenderOptions, mp4: &Path) -> Result<MuxReport> {
    let media_dir = work.join("media");
    if media_dir.exists() {
        std::fs::remove_dir_all(&media_dir)?;
    }
    let cache = opts.kit_root.join(".cache");
    plan.media.stage(&media_dir, &cache.join("media"))?;
    let (silent, aac) = (work.join("silent.mp4"), work.join("audio.m4a"));
    let (start, seconds) = (sound.start + Plan::time_of(range.start), Plan::time_of(range.len()));
    let (video, report) = std::thread::scope(|scope| {
        let audio = scope.spawn(|| audio::prepare(&sound.path, start, seconds, &aac, work, &cache.join("audio")));
        let video = encode_silent(plan, &media_dir, range, quality, opts.threads, &silent);
        (video, audio.join().expect("the audio thread panicked"))
    });
    video?;
    let report = report?;
    audio::mux(&silent, &aac, mp4)?;
    Ok(report)
}

/// A half-size cut with sound for watching a reel while it is being made. Findings are
/// printed but never stop it, and it writes no cover, sidecar or ledger row.
pub fn draft(loaded: LoadedSpec, range: impl FnOnce(&Plan) -> Result<Range<usize>>, opts: &RenderOptions) -> Result<PathBuf> {
    let started = Instant::now();
    let plan = Plan::from_loaded(&opts.kit_root, loaded)?;
    let range = range(&plan)?;
    let mut findings = plan.spec.validate(&plan.spec_dir);
    findings.extend(lint::lint_manifest(&Manifest::build(&plan), &plan.tokens));
    lint::dedupe(&mut findings);
    let rows = ledger::read(&ledger::path(&ledger_dir(opts), plan.brand))?;
    let sound = pick_soundtrack(&plan.spec, &plan.spec_dir, opts, &rows)?;
    let out = out_dir(&plan.spec, &plan.spec_dir, opts);
    let mp4 = out.join(format!("{}.draft.mp4", plan.spec.slug));
    cut(&plan, range, &DRAFT, &sound, &out.join(".work").join(format!("{}-draft", plan.spec.slug)), opts, &mp4)?;
    eprint!("{}", report(&format!("draft {} in {:.1}s -> {}", plan.spec.slug, started.elapsed().as_secs_f32(), mp4.display()), &findings));
    Ok(mp4)
}

pub fn render(loaded: LoadedSpec, opts: &RenderOptions) -> Result<RenderOutcome> {
    let started = Instant::now();
    let spec_dir = loaded.dir.clone();
    let spec = loaded.spec.clone();
    let mut pre = spec.validate(&spec_dir);
    let brand = spec.brand_id().context("unknown brand")?;
    let tokens = Tokens::load(&opts.kit_root, brand)?;
    let ldir = ledger_dir(opts);
    let lpath = ledger::path(&ldir, brand);
    let rows = ledger::read(&lpath)?;
    let deny = lint::read_deny_list(&opts.kit_root);
    pre.extend(lint::lint_reuse(&spec.centerpiece, &rows, opts.allow_repeat));
    pre.extend(lint::lint_copy(&spec.copy_lines(), brand));
    pre.extend(lint::lint_names(&spec.copy_lines(), &deny));
    if has_errors(&pre) {
        eprint!("{}", report(&format!("reel {}: spec refused before rendering", spec.slug), &pre));
        bail!("spec has errors");
    }

    let sound = pick_soundtrack(&spec, &spec_dir, opts, &rows)?;

    let plan = Plan::from_loaded(&opts.kit_root, loaded)?;
    let manifest = Manifest::build(&plan);
    let early = lint::lint_manifest(&manifest, &tokens);
    if has_errors(&early) {
        eprint!("{}", report(&format!("reel {}: manifest refused before rendering", spec.slug), &early));
        bail!("the plan breaks the guardrails; nothing was rendered");
    }

    if !early.is_empty() {
        eprint!("{}", report(&format!("reel {}: before rendering", spec.slug), &early));
    }

    let out_dir = out_dir(&spec, &spec_dir, opts);
    let work = out_dir.join(".work").join(&spec.slug);
    std::fs::create_dir_all(&work)?;
    let manifest_path = out_dir.join(format!("{}.manifest.json", spec.slug));
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest)?)?;

    log(&format!("rendering {} frames ({:.1}s) on {} threads", plan.frames, plan.duration, opts.threads));
    let mp4 = out_dir.join(format!("{}.mp4", spec.slug));
    let mux = cut(&plan, 0..plan.frames, &FINAL, &sound, &work, opts, &mp4)?;
    log(&format!("rendered and encoded in {:.0}s", started.elapsed().as_secs_f32()));
    let sound_name = sound.track_id.clone().unwrap_or_else(|| sound.path.display().to_string());
    log(&format!("audio: {sound_name} at {:.1} LUFS, true peak {:.1} dBTP", mux.loudness.integrated_lufs, mux.loudness.true_peak_dbtp));

    let cover = out_dir.join(format!("{}.cover.png", spec.slug));
    extract_cover(&mp4, &cover)?;

    let input = LintInput {
        video: Some(&mp4),
        manifest: Some(&manifest),
        spec: Some(&plan.spec),
        spec_dir: Some(&spec_dir),
        ledger: &rows,
        allow_repeat: opts.allow_repeat,
        deny_names: deny,
        track_id: sound.track_id.clone(),
    };
    let (findings, meas) = lint::lint(&input, &tokens);
    let pass = !has_errors(&findings);
    let sidecar = Sidecar {
        slug: spec.slug.clone(),
        brand: brand.to_string(),
        centerpiece: spec.centerpiece.clone(),
        duration: plan.duration,
        thumbnail_offset: COVER_MS,
        track: sound.track_id.clone(),
        audio_file: sound.track_id.is_none().then(|| sound.path.display().to_string()),
        spec_hash: plan.spec_hash.clone(),
        names: spec.names.clone(),
        demo_data: spec.demo_data,
        file: file_name(&mp4),
        cover: file_name(&cover),
        manifest: file_name(&manifest_path),
        lint: summary(&findings, meas),
        audio: Some(mux),
        rendered_at: ledger::today(),
        repeat_override: opts.allow_repeat && findings.iter().any(|f| f.code == "centerpiece-repeat-override"),
    };
    std::fs::write(out_dir.join(format!("{}.reel.json", spec.slug)), serde_json::to_string_pretty(&sidecar)?)?;
    eprint!("{}", report(&format!("reel {} ({}, {}, {:.1}s) -> {}", spec.slug, brand, spec.centerpiece, plan.duration, mp4.display()), &findings));

    let mut appended = false;
    if !opts.no_ledger && (pass || opts.force_ledger) {
        let row = LedgerRow {
            date: ledger::today(),
            slug: spec.slug.clone(),
            brand: brand.to_string(),
            centerpiece: spec.centerpiece.clone(),
            format: spec.format.clone().unwrap_or_else(|| crate::centerpieces::find(&spec.centerpiece).map(|c| c.summary.to_string()).unwrap_or_default()),
            track: sidecar.track.clone().or_else(|| Some("own-audio".to_string())),
            duration: Some(plan.duration),
            file: Some(kit_relative(&opts.kit_root, &mp4)),
            repeat_override: sidecar.repeat_override,
            note: match (pass, spec.demo_data) {
                (false, _) => Some("appended with --force-ledger despite lint errors".into()),
                (true, true) => Some("demo data; not a posted reel".into()),
                (true, false) => None,
            },
        };
        ledger::append(&lpath, &row)?;
        appended = true;
        log(&format!("ledger: appended to {}", lpath.display()));
    }
    log(&format!("done in {:.0}s", started.elapsed().as_secs_f32()));
    Ok(RenderOutcome { mp4, findings, ledger_appended: appended })
}

fn file_name(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string()
}

fn kit_relative(kit: &Path, p: &Path) -> String {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let kit = std::path::absolute(kit).unwrap_or_else(|_| kit.to_path_buf());
    abs.strip_prefix(&kit).map(|r| r.display().to_string()).unwrap_or_else(|_| abs.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_inside_a_still_group_match_fresh_frames() {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        // A capture fades in inside the clipped console panel from 4.6 to 4.9 s.
        let plan = Plan::load(&kit, &kit.join("specs/demo-tempo-rest-drop.json")).unwrap();
        let tmp = std::env::temp_dir().join(format!("reel-fade-test-{}", std::process::id()));
        plan.media.stage(&tmp, &kit.join(".cache/media")).unwrap();
        let draw = |frames: &[usize]| {
            let mut drawn = Vec::new();
            draw_frames(&plan, &tmp, 0.5, 1, frames, |_, frame| {
                drawn.push(frame.pixels);
                Ok(())
            })
            .unwrap();
            drawn
        };
        let frames: Vec<usize> = (136..150).collect();
        let in_sequence = draw(&frames);
        for (&frame, pixels) in frames.iter().zip(&in_sequence) {
            let fresh = draw(&[frame]).remove(0);
            let worst = pixels.iter().zip(&fresh).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 8, "frame {frame} is off by {worst} of 255 when drawn after the frames before it");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
