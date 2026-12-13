//! One command: validate, render, encode, mux, cover, lint, ledger.

use crate::audio;
use crate::brand::Tokens;
use crate::findings::{Finding, Level, has_errors, report};
use crate::ledger::{self, LedgerRow};
use crate::lint::{self, LintInput, Measurements};
use crate::manifest::Manifest;
use crate::media::run;
use crate::plan::Plan;
use crate::spec::LoadedSpec;
use crate::video::ReelVideo;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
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
    pub keep_work: bool,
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
    pub audio: Option<audio::MuxReport>,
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

/// Render the silent cut with fframes (CPU backend) into an FFV1 intermediate.
pub fn render_silent(plan: &Plan, media_dir: &Path, out_mkv: &Path, threads: usize) -> Result<()> {
    for f in &plan.tokens.font.files {
        let src = plan.tokens.dir.join(&f.file);
        std::fs::copy(&src, media_dir.join(src.file_name().context("font file name")?))?;
    }
    let dir = fframes::MediaDirectory::read_folder(media_dir).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let provider = dir.process_media_source().map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let video = ReelVideo::new(plan);
    let options = fframes::RenderOptions {
        media: Some(&provider),
        video_encoder_options: fframes::EncoderOptions { preferred_encoder: Some("ffv1"), codec_params: None, ..Default::default() },
        ..Default::default()
    };
    let backend = fframes::cpu::CpuRenderingBackend { cache_capacity: 32, text_cache_capacity: 16, concurrency: threads.max(1) };
    fframes::render(out_mkv, &video, backend, &options).map_err(|e| anyhow::anyhow!("fframes render failed: {e:?}"))?;
    Ok(())
}

/// Render one frame to PNG (previews and stills).
pub fn render_still(plan: &Plan, media_dir: &Path, frame: usize, out_png: &Path) -> Result<()> {
    for f in &plan.tokens.font.files {
        let src = plan.tokens.dir.join(&f.file);
        std::fs::copy(&src, media_dir.join(src.file_name().context("font file name")?))?;
    }
    let dir = fframes::MediaDirectory::read_folder(media_dir).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let provider = dir.process_media_source().map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let video = ReelVideo::new(plan);
    let options = fframes::RenderOptions { media: Some(&provider), ..Default::default() };
    let backend = fframes::cpu::CpuRenderingBackend { cache_capacity: 8, text_cache_capacity: 8, concurrency: 1 };
    let rgba = fframes::render_frame(frame, &video, backend, &options).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let raw = out_png.with_extension("rgba");
    std::fs::write(&raw, &rgba)?;
    run(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", "1080x1920", "-i"]).arg(&raw).arg(out_png))?;
    std::fs::remove_file(&raw)?;
    Ok(())
}

pub fn encode_h264(mkv: &Path, mp4: &Path, frames: usize) -> Result<()> {
    run(Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(mkv)
        .args([
            "-map", "0:v:0", "-vf", "setpts=N/30/TB", "-r", "30", "-frames:v", &frames.to_string(), "-c:v", "libx264", "-profile:v", "high", "-preset", "slow", "-crf", "16",
            "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an",
        ])
        .arg(mp4))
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

    let tracks_dir = opts.kit_root.join("audio/royalty-free");
    let audio_file = opts.audio_file.clone().or_else(|| spec.audio_file.as_ref().map(|a| crate::media::resolve_relative(a, &spec_dir)));
    let all_rows: Vec<LedgerRow> = crate::brand::BrandId::ALL.iter().flat_map(|b| ledger::read(&ledger::path(&ldir, *b)).unwrap_or_default()).collect();
    let track = if audio_file.is_some() {
        None
    } else {
        let tracks = audio::list(&tracks_dir)?;
        let requested = opts.track.clone().or(spec.track.clone());
        Some(audio::pick(&tracks, &rows, &all_rows, requested.as_deref())?.clone())
    };

    let plan = Plan::from_loaded(&opts.kit_root, loaded)?;
    let manifest = Manifest::build(&plan);
    let early = lint::lint_manifest(&manifest, &tokens);
    if has_errors(&early) {
        eprint!("{}", report(&format!("reel {}: manifest refused before rendering", spec.slug), &early));
        bail!("the plan breaks the guardrails; nothing was rendered");
    }

    let out_dir = opts.out_dir.clone().unwrap_or_else(|| match &spec.out {
        Some(o) => crate::media::resolve_relative(o, &spec_dir),
        None => opts.kit_root.join("out").join(&spec.slug),
    });
    let work = out_dir.join(".work").join(&spec.slug);
    let media_dir = work.join("media");
    if media_dir.exists() {
        std::fs::remove_dir_all(&media_dir)?;
    }
    std::fs::create_dir_all(&media_dir)?;
    plan.media.stage(&media_dir, &opts.kit_root.join(".cache/media"))?;
    let manifest_path = out_dir.join(format!("{}.manifest.json", spec.slug));
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest)?)?;

    log(&format!("rendering {} frames ({:.1}s) on {} threads", plan.frames, plan.duration, opts.threads));
    let mkv = work.join(format!("{}.mkv", spec.slug));
    render_silent(&plan, &media_dir, &mkv, opts.threads)?;
    let silent = work.join(format!("{}.silent.mp4", spec.slug));
    encode_h264(&mkv, &silent, plan.frames)?;
    log(&format!("rendered and encoded in {:.0}s", started.elapsed().as_secs_f32()));

    let mp4 = out_dir.join(format!("{}.mp4", spec.slug));
    let (track_path, track_start) = match (&audio_file, &track) {
        (Some(a), _) => (a.clone(), 0.0),
        (None, Some(t)) => (t.path.clone(), spec.track_start.unwrap_or(0.0)),
        _ => unreachable!(),
    };
    let mux = audio::mux(&silent, &track_path, track_start, &mp4, &work, true)?;
    log(&format!("audio: {} at {:.1} LUFS, true peak {:.1} dBTP", track.as_ref().map(|t| t.id.clone()).unwrap_or_else(|| track_path.display().to_string()), mux.loudness.integrated_lufs, mux.loudness.true_peak_dbtp));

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
        track_id: track.as_ref().map(|t| t.id.clone()),
    };
    let (findings, meas) = lint::lint(&input, &tokens);
    let pass = !has_errors(&findings);
    let sidecar = Sidecar {
        slug: spec.slug.clone(),
        brand: brand.to_string(),
        centerpiece: spec.centerpiece.clone(),
        duration: plan.duration,
        thumbnail_offset: COVER_MS,
        track: track.as_ref().map(|t| t.id.clone()),
        audio_file: audio_file.as_ref().map(|a| a.display().to_string()),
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
            track: sidecar.track.clone().or_else(|| audio_file.as_ref().map(|_| "own-audio".to_string())),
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
    if !opts.keep_work {
        let _ = std::fs::remove_file(&mkv);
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
