//! `reel`: the one-command reel harness.

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use reelkit::brand::{BrandId, Tokens};
use reelkit::findings::{has_errors, report};
use reelkit::ledger;
use reelkit::lint::{self, LintInput};
use reelkit::manifest::Manifest;
use reelkit::pipeline::{self, RenderOptions};
use reelkit::plan::{FPS, Plan};
use reelkit::spec::{self, HookLine, LoadedSpec, Spec};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod scaffold;

#[derive(Parser)]
#[command(name = "reel", about = "Render, mux, export and lint Atlas and MeetCal reels")]
struct Cli {
    /// Kit root (defaults to $REEL_KIT, then the folder holding brands/).
    #[arg(long, global = true)]
    kit: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Render a reel end to end: validate, render, H.264, audio, cover, lint, ledger.
    Render(RenderArgs),
    /// Half-size cut with sound, for watching a reel while making it (seconds).
    Draft(DraftArgs),
    /// Evenly spaced frames of a reel in one PNG, labelled with their times (about a second).
    Sheet(SheetArgs),
    /// Validate a spec and lint its manifest without rendering (seconds).
    Check(SpecArg),
    /// Render one frame to PNG (add --safe-zones for the debug overlay).
    Still(StillArgs),
    /// Lint a finished cut (reads <name>.manifest.json next to it when present).
    Lint(LintArgs),
    /// List the centerpiece registry.
    Centerpieces,
    /// List tracks with license status and last use.
    Tracks(LedgerArg),
    /// Scaffold a new centerpiece file, its registry line and a demo spec.
    NewCenterpiece(NewArgs),
    /// Prove the lint catches each guardrail failure.
    Selftest,
}

#[derive(Args)]
struct LedgerArg {
    #[arg(long)]
    ledger_dir: Option<PathBuf>,
}

#[derive(Args)]
struct SpecArg {
    #[arg(long)]
    spec: PathBuf,
    #[arg(long)]
    ledger_dir: Option<PathBuf>,
}

#[derive(Args)]
struct RenderArgs {
    #[arg(long)]
    spec: Option<PathBuf>,
    #[arg(long)]
    brand: Option<String>,
    #[arg(long)]
    centerpiece: Option<String>,
    #[arg(long)]
    slug: Option<String>,
    /// Hook line (repeat; the last line takes the accent).
    #[arg(long)]
    hook: Vec<String>,
    /// Capture file (repeat); ids are capture1, capture2, ...
    #[arg(long)]
    capture: Vec<PathBuf>,
    /// Centerpiece params as JSON or @file.json.
    #[arg(long)]
    params: Option<String>,
    #[arg(long)]
    names: Option<String>,
    #[arg(long)]
    duration: Option<f32>,
    /// Track id from audio/royalty-free (must be in LICENSES.md).
    #[arg(long)]
    track: Option<String>,
    /// Maddisen's own track or voice instead of a library track.
    #[arg(long)]
    audio_file: Option<PathBuf>,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    ledger_dir: Option<PathBuf>,
    /// Append to the ledger even when lint fails.
    #[arg(long)]
    force_ledger: bool,
    /// Never touch the ledger (drafts, demos).
    #[arg(long)]
    no_ledger: bool,
    /// Allow a centerpiece used in the brand's last 2 reels (loud warning, recorded).
    #[arg(long)]
    allow_repeat_centerpiece: bool,
    /// Drawing threads (default: one per core).
    #[arg(long, default_value_t = cores())]
    threads: usize,
}

#[derive(Args)]
struct RangeArgs {
    /// Start here instead of at 0 s.
    #[arg(long, default_value_t = 0.0)]
    from: f32,
    /// Stop here instead of at the end (seconds).
    #[arg(long)]
    to: Option<f32>,
}

impl RangeArgs {
    fn frames(&self, plan: &Plan) -> Result<Range<usize>> {
        let frame = |t: f32| ((t.max(0.0) * FPS).round() as usize).min(plan.frames);
        let range = frame(self.from)..self.to.map_or(plan.frames, frame);
        if range.is_empty() {
            bail!("nothing to draw between --from and --to; the reel is {:.1}s long", plan.duration);
        }
        Ok(range)
    }
}

#[derive(Args)]
struct DraftArgs {
    #[arg(long)]
    spec: PathBuf,
    #[command(flatten)]
    range: RangeArgs,
    #[arg(long)]
    track: Option<String>,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    ledger_dir: Option<PathBuf>,
}

#[derive(Args)]
struct SheetArgs {
    #[arg(long)]
    spec: PathBuf,
    #[command(flatten)]
    range: RangeArgs,
    /// How many frames to show.
    #[arg(long, default_value_t = 24)]
    frames: usize,
    #[arg(long)]
    safe_zones: bool,
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct StillArgs {
    #[arg(long)]
    spec: PathBuf,
    /// Seconds.
    #[arg(long, default_value_t = 1.5)]
    at: f32,
    #[arg(long)]
    safe_zones: bool,
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct LintArgs {
    file: PathBuf,
    #[arg(long)]
    brand: String,
    #[arg(long)]
    spec: Option<PathBuf>,
    #[arg(long)]
    manifest: Option<PathBuf>,
    #[arg(long)]
    ledger_dir: Option<PathBuf>,
    /// Lint as a new reel: also apply the centerpiece-reuse rule against the ledger.
    #[arg(long)]
    new: bool,
}

#[derive(Args)]
struct NewArgs {
    id: String,
    #[arg(long, default_value = "atlas")]
    brand: String,
    /// Start from the shared screens, camera and pointer, with stand-in captures.
    #[arg(long)]
    screens: bool,
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Stage a plan's media in the still cache and return the folder. `tag` keeps commands apart.
fn stage(kit: &Path, plan: &Plan, tag: &str) -> Result<PathBuf> {
    let work = kit.join(".cache").join(tag).join(&plan.spec.slug);
    if work.exists() {
        std::fs::remove_dir_all(&work)?;
    }
    plan.media.stage(&work, &kit.join(".cache/media"))?;
    Ok(work)
}

fn kit_root(flag: Option<PathBuf>) -> Result<PathBuf> {
    let is_kit = |p: &Path| p.join("brands").is_dir() && p.join("crates/reelkit").is_dir();
    if let Some(p) = flag.or_else(|| std::env::var_os("REEL_KIT").map(PathBuf::from)) {
        if is_kit(&p) {
            return Ok(p);
        }
        bail!("{} is not a reel-kit folder", p.display());
    }
    let mut starts = vec![std::env::current_dir()?];
    if let Ok(exe) = std::env::current_exe() {
        starts.push(exe);
    }
    for s in starts {
        for a in s.ancestors() {
            if is_kit(a) {
                return Ok(a.to_path_buf());
            }
        }
    }
    bail!("cannot find the kit root; run inside ~/reel-kit or set REEL_KIT")
}

fn adhoc_spec(a: &RenderArgs, kit: &Path) -> Result<LoadedSpec> {
    let brand = a.brand.clone().context("--spec or --brand is required")?;
    let centerpiece = a.centerpiece.clone().context("--centerpiece is required without --spec")?;
    let slug = a.slug.clone().unwrap_or_else(|| format!("{brand}-{centerpiece}-{}", ledger::today()));
    let params = match &a.params {
        Some(p) if p.starts_with('@') => serde_json::from_str(&std::fs::read_to_string(&p[1..])?)?,
        Some(p) => serde_json::from_str(p)?,
        None => serde_json::Value::Null,
    };
    let n = a.hook.len();
    let spec = Spec {
        brand,
        slug: slug.clone(),
        centerpiece,
        params,
        data: None,
        hook: a.hook.iter().enumerate().map(|(i, t)| HookLine { text: t.clone(), accent: Some(n > 1 && i == n - 1) }).collect(),
        beats: vec![],
        captures: a
            .capture
            .iter()
            .enumerate()
            .map(|(i, p)| spec::Capture { id: format!("capture{}", i + 1), path: std::path::absolute(p).unwrap_or(p.clone()).display().to_string(), crop: None, role: "capture".into() })
            .collect(),
        names: a.names.clone(),
        duration: a.duration,
        track: a.track.clone(),
        track_start: None,
        audio_file: None,
        out: None,
        format: None,
        demo_data: false,
        end_card: true,
        notes: None,
    };
    let dir = kit.join("out").join(&slug);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{slug}.spec.json"));
    std::fs::write(&path, serde_json::to_string_pretty(&spec)?)?;
    spec::load(&path)
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let kit = kit_root(cli.kit)?;
    match cli.cmd {
        Cmd::Render(a) => {
            let loaded = match &a.spec {
                Some(p) => spec::load(p)?,
                None => adhoc_spec(&a, &kit)?,
            };
            let opts = RenderOptions {
                kit_root: kit.clone(),
                out_dir: a.out.clone(),
                ledger_dir: a.ledger_dir.clone(),
                track: a.track.clone(),
                audio_file: a.audio_file.clone(),
                force_ledger: a.force_ledger,
                no_ledger: a.no_ledger,
                allow_repeat: a.allow_repeat_centerpiece,
                threads: a.threads,
            };
            let out = pipeline::render(loaded, &opts)?;
            Ok(if has_errors(&out.findings) { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        Cmd::Draft(a) => {
            let opts = RenderOptions { kit_root: kit.clone(), out_dir: a.out, ledger_dir: a.ledger_dir, track: a.track, threads: cores(), ..Default::default() };
            let mp4 = pipeline::draft(spec::load(&a.spec)?, |plan| a.range.frames(plan), &opts)?;
            println!("{}", mp4.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Sheet(a) => {
            let mut plan = Plan::load(&kit, &a.spec)?;
            plan.safe_zone_overlay = a.safe_zones;
            let work = stage(&kit, &plan, "sheet")?;
            let out = a.out.unwrap_or_else(|| kit.join("out").join(format!("{}-sheet.png", plan.spec.slug)));
            if let Some(d) = out.parent() {
                std::fs::create_dir_all(d)?;
            }
            pipeline::render_sheet(&plan, &work, a.range.frames(&plan)?, a.frames, cores(), &out)?;
            println!("{}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Check(a) => {
            let loaded = spec::load(&a.spec)?;
            let spec_dir = loaded.dir.clone();
            let brand = loaded.spec.brand_id().context("unknown brand")?;
            let tokens = Tokens::load(&kit, brand)?;
            let ldir = a.ledger_dir.unwrap_or_else(|| kit.join("ledger"));
            let rows = ledger::read(&ledger::path(&ldir, brand))?;
            let plan = Plan::from_loaded(&kit, loaded)?;
            let manifest = Manifest::build(&plan);
            let input = LintInput {
                video: None,
                manifest: Some(&manifest),
                spec: Some(&plan.spec),
                spec_dir: Some(&spec_dir),
                ledger: &rows,
                deny_names: lint::read_deny_list(&kit),
                ..Default::default()
            };
            let (f, _) = lint::lint(&input, &tokens);
            print!("{}", report(&format!("check {} ({} frames, hook settled at {:?}s, end card from {:?}s)", plan.spec.slug, plan.frames, manifest.hook_settled, manifest.end_card_start), &f));
            Ok(if has_errors(&f) { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        Cmd::Still(a) => {
            let mut plan = Plan::load(&kit, &a.spec)?;
            plan.safe_zone_overlay = a.safe_zones;
            let frame = ((a.at * 30.0).round() as usize).min(plan.frames.saturating_sub(1));
            let work = stage(&kit, &plan, "still")?;
            let out = a.out.unwrap_or_else(|| kit.join("out").join(format!("{}-{:05}.png", plan.spec.slug, (a.at * 1000.0) as u32)));
            if let Some(d) = out.parent() {
                std::fs::create_dir_all(d)?;
            }
            pipeline::render_still(&plan, &work, frame, &out)?;
            println!("{}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Lint(a) => {
            let brand = BrandId::parse(&a.brand).context("--brand must be atlas or meetcal")?;
            let tokens = Tokens::load(&kit, brand)?;
            let manifest_path = a.manifest.clone().unwrap_or_else(|| {
                let stem = a.file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                a.file.with_file_name(format!("{stem}.manifest.json"))
            });
            let manifest: Option<Manifest> = std::fs::read(&manifest_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let loaded = a.spec.as_ref().map(|p| spec::load(p)).transpose()?;
            let ldir = a.ledger_dir.unwrap_or_else(|| kit.join("ledger"));
            let rows = ledger::read(&ledger::path(&ldir, brand))?;
            let sidecar: Option<serde_json::Value> = {
                let stem = a.file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                std::fs::read(a.file.with_file_name(format!("{stem}.reel.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok())
            };
            let reuse_rows: &[ledger::LedgerRow] = if a.new { &rows } else { &[] };
            let input = LintInput {
                video: Some(&a.file),
                manifest: manifest.as_ref(),
                spec: loaded.as_ref().map(|l| &l.spec),
                spec_dir: loaded.as_ref().map(|l| l.dir.as_path()),
                ledger: reuse_rows,
                deny_names: lint::read_deny_list(&kit),
                track_id: sidecar.as_ref().and_then(|s| s["track"].as_str().map(String::from)),
                ..Default::default()
            };
            let (f, meas) = lint::lint(&input, &tokens);
            print!("{}", report(&format!("lint {} ({brand}){}", a.file.display(), if manifest.is_some() { "" } else { ", no manifest" }), &f));
            println!("  measurements: {}", serde_json::to_string(&meas)?);
            Ok(if has_errors(&f) { ExitCode::from(1) } else { ExitCode::SUCCESS })
        }
        Cmd::Centerpieces => {
            for c in reelkit::centerpieces::REGISTRY {
                let brands: Vec<&str> = c.brands.iter().map(|b| b.as_str()).collect();
                println!("{:<18} {:<15} {:>5.1}s  {}", c.id, brands.join(","), c.default_duration, c.summary);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Tracks(a) => {
            let ldir = a.ledger_dir.unwrap_or_else(|| kit.join("ledger"));
            let tracks = reelkit::audio::list(&kit.join("audio/royalty-free"))?;
            let mut rows = Vec::new();
            for b in BrandId::ALL {
                rows.extend(ledger::read(&ledger::path(&ldir, b))?);
            }
            println!("{:<34} {:<11} {:<36} last use", "track", "license", "title");
            for t in &tracks {
                let last = rows.iter().filter(|r| r.track.as_deref() == Some(t.id.as_str())).max_by(|a, b| a.date.cmp(&b.date));
                let lic = if t.license.is_some() { "ok" } else { "MISSING" };
                let title = t.license.as_ref().map(|l| format!("{} ({})", l.title, l.artist)).unwrap_or_else(|| "(refused until LICENSES.md has an entry)".into());
                let used = last.map(|r| format!("{} {} {}", r.date, r.brand, r.slug)).unwrap_or_else(|| "never".into());
                println!("{:<34} {:<11} {:<36} {}", t.id, lic, title, used);
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::NewCenterpiece(a) => {
            scaffold::new_centerpiece(&kit, &a.id, &a.brand, a.screens)?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Selftest => {
            let ok = reelkit::selftest::run(&kit)?;
            Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("reel: error: {e:#}");
            ExitCode::from(2)
        }
    }
}
