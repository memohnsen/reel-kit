//! Lint self-test: deliberately bad specs and videos, each expected to fail
//! for one named reason. `reel selftest` runs everything (about a minute: it
//! renders one demo twice against a scratch ledger to prove the reuse rule end
//! to end); `cargo test` runs the spec-level cases.

use crate::brand::{BrandId, Tokens};
use crate::findings::{Finding, Level};
use crate::ledger::{self, LedgerRow};
use crate::lint::{self, LintInput, Measurements};
use crate::manifest::Manifest;
use crate::media::run as run_cmd;
use crate::plan::Plan;
use crate::spec::{LoadedSpec, Spec};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Outcome {
    pub name: String,
    pub expect: String,
    pub errors: Vec<String>,
    pub pass: bool,
}

fn base(kit: &Path, file: &str) -> Result<Value> {
    Ok(serde_json::from_str(&std::fs::read_to_string(kit.join("specs").join(file))?)?)
}

fn row(brand: &str, centerpiece: &str) -> LedgerRow {
    LedgerRow {
        date: "2026-12-12".into(),
        slug: format!("selftest-{centerpiece}"),
        brand: brand.into(),
        centerpiece: centerpiece.into(),
        format: "selftest".into(),
        track: Some("mixkit-1024".into()),
        duration: Some(10.0),
        file: None,
        repeat_override: false,
        note: None,
    }
}

/// Lint a spec the way `reel render` does before rendering, plus the manifest lint.
pub fn lint_spec_value(kit: &Path, v: &Value, ledger_rows: &[LedgerRow], deny: &[String]) -> Result<Vec<Finding>> {
    let mut spec: Spec = serde_json::from_value(v.clone()).context("selftest spec does not parse")?;
    spec.fill()?;
    let dir = kit.join("specs");
    let brand = spec.brand_id().unwrap_or(BrandId::Atlas);
    let tokens = Tokens::load(kit, brand)?;
    let mut f = Vec::new();
    let manifest = if crate::centerpieces::find(&spec.centerpiece).is_some() {
        let loaded = LoadedSpec { spec: spec.clone(), path: dir.join("selftest.json"), dir: dir.clone(), hash: "selftest".into() };
        match Plan::from_loaded(kit, loaded) {
            Ok(plan) => Some(Manifest::build(&plan)),
            Err(e) => {
                f.push(Finding::error("plan", format!("{e:#}")));
                None
            }
        }
    } else {
        None
    };
    let input = LintInput { manifest: manifest.as_ref(), spec: Some(&spec), spec_dir: Some(&dir), ledger: ledger_rows, deny_names: deny.to_vec(), ..Default::default() };
    let (lf, _) = lint::lint(&input, &tokens);
    f.extend(lf);
    if manifest.is_none() {
        f.extend(lint::lint_names(&spec.copy_lines(), deny));
    }
    Ok(f)
}

fn set(mut v: Value, path: &[&str], val: Value) -> Value {
    let mut cur = &mut v;
    for (i, k) in path.iter().enumerate() {
        let last = i == path.len() - 1;
        let next = match k.parse::<usize>() {
            Ok(n) if cur.is_array() => &mut cur[n],
            _ => &mut cur[*k],
        };
        if last {
            *next = val.clone();
            break;
        }
        cur = next;
    }
    v
}

pub fn spec_cases(kit: &Path) -> Result<Vec<Outcome>> {
    let atlas = base(kit, "demo-chart-build.json")?;
    let meetcal = base(kit, "demo-number-countup.json")?;
    // names: "demo" skips the slow OCR of its captures.
    let clicks = set(base(kit, "demo-tempo-rest-drop.json")?, &["names"], json!("demo"));
    let data = base(kit, "demo-data-lights.json")?;
    let beats = |at: &[f32]| json!(at.iter().map(|at| json!({"at": at, "lines": [{"text": "Next line"}]})).collect::<Vec<_>>());
    let atlas_rows = vec![row("atlas", "logo-snap"), row("atlas", "chart-build")];
    let mut no_names = atlas.clone();
    no_names.as_object_mut().unwrap().remove("names");
    let cases: Vec<(&str, &str, Value, Vec<LedgerRow>, Vec<String>)> = vec![
        ("baseline (good spec)", "none", atlas.clone(), vec![], vec![]),
        ("too long (31s)", "length", set(atlas.clone(), &["duration"], json!(31)), vec![], vec![]),
        ("wrong accent (green chart)", "accent", set(atlas.clone(), &["params", "chart", "color"], json!("#3cb776")), vec![], vec![]),
        ("missing end card", "end-card-missing", set(atlas.clone(), &["endCard"], json!(false)), vec![], vec![]),
        ("element in the bottom 400px", "safe-zone", set(atlas.clone(), &["params", "rect"], json!([100, 1300, 850, 450])), vec![], vec![]),
        ("element right of x=960", "safe-zone", set(atlas.clone(), &["params", "rect"], json!([160, 700, 850, 500])), vec![], vec![]),
        ("repeated centerpiece (last 2 rows)", "centerpiece-repeat", atlas.clone(), atlas_rows, vec![]),
        ("undeclared names", "names-undeclared", no_names, vec![], vec![]),
        ("names: real", "names-real", set(atlas.clone(), &["names"], json!("real")), vec![], vec![]),
        ("denied athlete name", "names-deny", set(atlas.clone(), &["hook", "0", "text"], json!("Jane Example lifts")), vec![], vec!["jane example".into()]),
        ("em dash in copy", "copy-em-dash", set(atlas.clone(), &["hook", "0", "text"], json!("Reps \u{2014} done")), vec![], vec![]),
        ("hashtag in copy", "copy-hashtag", set(atlas.clone(), &["hook", "0", "text"], json!("Weekly reps #atlas")), vec![], vec![]),
        ("slogan line", "copy-slogan", set(atlas.clone(), &["hook", "1", "text"], json!("Try it free today")), vec![], vec![]),
        ("the word official", "copy-official", set(atlas.clone(), &["hook", "0", "text"], json!("Official weekly reps")), vec![], vec![]),
        ("MeetCal says lifters", "copy-lifters", set(meetcal.clone(), &["hook", "0", "text"], json!("Lifters in numbers")), vec![], vec![]),
        ("stage empty until 3s", "warn:opening-picture", set(atlas.clone(), &["params", "startAt"], json!(3)), vec![], vec![]),
        ("first number at 3.4s", "warn:opening-number", set(base(kit, "demo-number-countup.json")?, &["params", "firstAt"], json!(2.4)), vec![], vec![]),
        ("headline number the chart does not show", "data-mismatch", set(data.clone(), &["hook", "0", "text"], json!("41% of athletes")), vec![], vec![]),
        ("data no chart draws", "data-unused", set(data.clone(), &["centerpiece"], json!("number-countup")), vec![], vec![]),
        ("data story opening on the last one's chart", "centerpiece-repeat", data.clone(), vec![row("meetcal", "data-story:attempt-lights")], vec![]),
        ("data story opening on another chart", "none", data, vec![row("meetcal", "data-story:columns")], vec![]),
        ("unknown centerpiece", "centerpiece-unknown", set(atlas.clone(), &["centerpiece"], json!("spin-wheel")), vec![], vec![]),
        ("superlative is only a warning", "warn:copy-superlative", set(atlas.clone(), &["hook", "0", "text"], json!("Every week of reps")), vec![], vec![]),
        ("headline up for 3.5s", "warn:pacing-beat", set(set(atlas.clone(), &["duration"], json!(20)), &["beats"], beats(&[3.5, 9.0])), vec![], vec![]),
        ("three headlines in 15s", "warn:pacing-length", set(set(atlas.clone(), &["duration"], json!(15)), &["beats"], beats(&[4.0, 8.0])), vec![], vec![]),
        ("headline 0.6s after a press", "warn:pacing-hold", set(clicks, &["beats"], beats(&[5.9])), vec![], vec![]),
    ];
    let mut out = Vec::new();
    for (name, expect, v, rows, deny) in cases {
        let f = lint_spec_value(kit, &v, &rows, &deny)?;
        out.push(judge(name, expect, &f));
    }
    Ok(out)
}

fn judge(name: &str, expect: &str, f: &[Finding]) -> Outcome {
    let errors: Vec<String> = f.iter().filter(|x| x.level == Level::Error).map(|x| x.code.clone()).collect();
    let warns: Vec<String> = f.iter().filter(|x| x.level == Level::Warn).map(|x| x.code.clone()).collect();
    let pass = match expect {
        "none" => errors.is_empty(),
        e if e.starts_with("warn:") => errors.is_empty() && warns.iter().any(|w| w == &e[5..]),
        e => errors.iter().any(|x| x == e),
    };
    let mut shown = errors.clone();
    shown.extend(warns.into_iter().map(|w| format!("warn:{w}")));
    shown.sort();
    shown.dedup();
    Outcome { name: name.into(), expect: expect.into(), errors: shown, pass }
}

fn lavfi(out: &Path, args: &[&str]) -> Result<()> {
    run_cmd(Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).arg(out))
}

const ENC: [&str; 10] = ["-c:v", "libx264", "-preset", "ultrafast", "-profile:v", "high", "-pix_fmt", "yuv420p", "-r", "30"];

pub fn video_cases(kit: &Path, tmp: &Path) -> Result<Vec<Outcome>> {
    std::fs::create_dir_all(tmp)?;
    let tokens = Tokens::load(kit, BrandId::Atlas)?;
    let silence = ["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"];
    let mut out = Vec::new();
    let bg = "color=c=0x080808:s=1080x1920:r=30";
    let cases: Vec<(&str, &str, Vec<String>)> = vec![
        ("video 31s long", "length", [vec!["-f".into(), "lavfi".into(), "-i".into(), format!("{bg}:d=31")], silence.iter().map(|s| s.to_string()).collect(), vec!["-t".into(), "31".into(), "-c:a".into(), "aac".into()]].concat()),
        ("video without audio", "audio-missing", vec!["-f".into(), "lavfi".into(), "-i".into(), format!("{bg}:d=2")]),
        (
            "hard cut",
            "frame-diff",
            vec!["-f".into(), "lavfi".into(), "-i".into(), "color=c=black:s=1080x1920:r=30:d=1".into(), "-f".into(), "lavfi".into(), "-i".into(), "color=c=white:s=1080x1920:r=30:d=1".into(), "-filter_complex".into(), "[0][1]concat=n=2:v=1:a=0".into()],
        ),
        ("pixels in the bottom 400px", "safe-zone-pixels", vec!["-f".into(), "lavfi".into(), "-i".into(), format!("{bg}:d=2"), "-vf".into(), "drawbox=x=200:y=1650:w=600:h=120:color=white:t=fill".into()]),
        ("green (off-accent) pixels", "accent-pixels", vec!["-f".into(), "lavfi".into(), "-i".into(), format!("{bg}:d=2"), "-vf".into(), "drawbox=x=300:y=800:w=400:h=300:color=0x3cb776:t=fill".into()]),
        ("wrong size (1080x1080)", "format", vec!["-f".into(), "lavfi".into(), "-i".into(), "color=c=0x080808:s=1080x1080:r=30:d=2".into()]),
    ];
    for (i, (name, expect, args)) in cases.into_iter().enumerate() {
        let file = tmp.join(format!("bad-{i}.mp4"));
        let mut all: Vec<String> = args;
        all.extend(ENC.iter().map(|s| s.to_string()));
        let refs: Vec<&str> = all.iter().map(String::as_str).collect();
        lavfi(&file, &refs)?;
        let mut meas = Measurements::default();
        let mut f = lint::lint_format(&file, &mut meas);
        f.extend(lint::lint_pixels(&file, &tokens, None, &mut meas));
        out.push(judge(name, expect, &f));
    }
    Ok(out)
}

/// Render a demo into a scratch ledger, then render it again: the second run
/// must be refused because its centerpiece is among the last two rows.
pub fn ledger_round_trip(kit: &Path, tmp: &Path) -> Result<Vec<Outcome>> {
    let ledger_dir = tmp.join("ledger");
    std::fs::create_dir_all(&ledger_dir)?;
    let spec_path = kit.join("specs/demo-calendar-fill.json");
    let opts = crate::pipeline::RenderOptions {
        kit_root: kit.to_path_buf(),
        out_dir: Some(tmp.join("out")),
        ledger_dir: Some(ledger_dir.clone()),
        threads: 5,
        ..Default::default()
    };
    let first = crate::pipeline::render(crate::spec::load(&spec_path)?, &opts)?;
    let rows = ledger::read(&ledger::path(&ledger_dir, BrandId::Atlas))?;
    let mut out = vec![Outcome {
        name: "first render appends a ledger row".into(),
        expect: "appended".into(),
        errors: vec![format!("{} row(s)", rows.len())],
        pass: first.ledger_appended && rows.len() == 1 && rows[0].centerpiece == "calendar-fill",
    }];
    let second = crate::pipeline::render(crate::spec::load(&spec_path)?, &opts);
    let rows_after = ledger::read(&ledger::path(&ledger_dir, BrandId::Atlas))?;
    let refused = second.is_err();
    let f = lint::lint_reuse("calendar-fill", &rows_after, false);
    out.push(Outcome {
        name: "second render of the same centerpiece is refused".into(),
        expect: "centerpiece-repeat".into(),
        errors: f.iter().map(|x| x.code.clone()).collect(),
        pass: refused && rows_after.len() == 1 && f.iter().any(|x| x.code == "centerpiece-repeat"),
    });
    Ok(out)
}

fn print(title: &str, outcomes: &[Outcome]) -> bool {
    println!("{title}");
    let mut ok = true;
    for o in outcomes {
        ok &= o.pass;
        println!("  {}  {:<40} expect {:<22} got [{}]", if o.pass { "PASS" } else { "FAIL" }, o.name, o.expect, o.errors.join(", "));
    }
    ok
}

pub fn run(kit: &Path) -> Result<bool> {
    let tmp: PathBuf = std::env::temp_dir().join(format!("reel-selftest-{}", std::process::id()));
    let a = print("spec and manifest cases (no rendering)", &spec_cases(kit)?);
    let b = print("video cases (synthetic bad files)", &video_cases(kit, &tmp)?);
    eprintln!("ledger round trip: rendering demo-calendar-fill twice against a scratch ledger ...");
    let c = print("ledger round trip", &ledger_round_trip(kit, &tmp)?);
    let _ = std::fs::remove_dir_all(&tmp);
    let ok = a && b && c;
    println!("selftest: {}", if ok { "ALL PASS" } else { "FAILURES" });
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kit() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn every_spec_case_fails_for_its_reason() {
        let outcomes = spec_cases(&kit()).unwrap();
        for o in &outcomes {
            assert!(o.pass, "{}: expected {}, got {:?}", o.name, o.expect, o.errors);
        }
    }

    #[test]
    fn pacing_warns_only_below_its_limits() {
        let pacing = |spec: Value| -> Vec<String> {
            let f = lint_spec_value(&kit(), &spec, &[], &[]).unwrap();
            f.into_iter().filter(|x| x.code.starts_with("pacing") || x.code == "length").map(|x| format!("{:?} {}", x.level, x.message)).collect()
        };
        let reel = |file: &str, duration: f32, beats: &[f32]| {
            let beats: Vec<Value> = beats.iter().map(|at| json!({"at": at, "lines": [{"text": "Next line"}]})).collect();
            set(set(set(base(&kit(), file).unwrap(), &["names"], json!("demo")), &["duration"], json!(duration)), &["beats"], json!(beats))
        };
        // Four headlines of 4s or more in 20s, and one headline in 10s, are both fine.
        assert_eq!(pacing(reel("demo-chart-build.json", 20.0, &[4.0, 8.0, 12.0])), Vec::<String>::new());
        assert_eq!(pacing(reel("demo-chart-build.json", 10.0, &[])), Vec::<String>::new());
        assert_eq!(pacing(reel("demo-chart-build.json", 30.0, &[])), Vec::<String>::new());
        // The last headline ends when the stage leaves, not when the reel does.
        let last = pacing(reel("demo-chart-build.json", 20.0, &[4.0, 8.0, 13.5]));
        assert!(last.len() == 1 && last[0].contains("headline 4 is up for 3.2s"), "{last:?}");
        // A beat without lines clears the headline; the headlines around it still count.
        let mut blank = reel("demo-chart-build.json", 24.0, &[3.0, 6.0, 9.0]);
        blank["beats"][0]["lines"] = json!([]);
        let blank = pacing(blank);
        assert!(blank.len() == 2 && blank[0].contains("headline 1 is up for 3.0s") && blank[1].contains("headline 2 is up for 3.0s"), "{blank:?}");
        // This demo presses at 3.7 and 5.3: 6s is enough for a headline over presses, 5.5s is not.
        assert_eq!(pacing(reel("demo-tempo-rest-drop.json", 18.0, &[6.4])), Vec::<String>::new());
        let pressed = pacing(reel("demo-tempo-rest-drop.json", 18.0, &[5.5]));
        assert!(pressed.len() == 2 && pressed[0].contains("give it 6s") && pressed[1].contains("the next headline 0.2s later"), "{pressed:?}");
    }

    #[test]
    fn the_opening_shows_a_picture_and_its_first_number() {
        let opening = |file: &str, path: &[&str], value: Value| -> Vec<String> {
            let spec = set(set(base(&kit(), file).unwrap(), &["names"], json!("demo")), path, value);
            lint_spec_value(&kit(), &spec, &[], &[]).unwrap().into_iter().filter(|x| x.code.starts_with("opening")).map(|x| x.message).collect()
        };
        // A count is only there to read where it stops, not while it runs: 1.15s after it starts.
        assert_eq!(opening("demo-number-countup.json", &["params", "firstAt"], json!(0.6)), Vec::<String>::new());
        let late = opening("demo-number-countup.json", &["params", "firstAt"], json!(1.5));
        assert!(late.len() == 1 && late[0].contains("\"3,200+\""), "{late:?}");
        // Zero is where a count waits, but it can also be the number.
        assert_eq!(opening("demo-number-countup.json", &["params", "beats", "0", "stats", "0", "value"], json!(0)), Vec::<String>::new());
        // A headline with the number in it answers for a chart that builds up to its own. A
        // year does not.
        let hooked = |text: &str| {
            let late = set(base(&kit(), "demo-number-countup.json").unwrap(), &["params", "firstAt"], json!(1.2));
            let f = lint_spec_value(&kit(), &set(late, &["hook", "0", "text"], json!(text)), &[], &[]).unwrap();
            f.iter().filter(|x| x.code.starts_with("opening")).count()
        };
        assert_eq!((hooked("3,200 athletes on start lists"), hooked("1 in 4 athletes"), hooked("The 2026 season"), hooked("Your 2nd meet")), (0, 0, 1, 1));
        // Before the race this chart is an axis, names and a 50% line: no picture and no answer.
        let waiting = opening("demo-bar-race.json", &["params", "raceAt"], json!(2.6));
        assert!(waiting.len() == 2 && waiting[0].contains("no picture until 2.") && !waiting[1].contains("\"50%\""), "{waiting:?}");
        // App screens are the picture themselves, so a number may come later in the story.
        assert_eq!(opening("demo-cell-breakdown.json", &["names"], json!("demo")), Vec::<String>::new());
    }

    #[test]
    fn reuse_rule_tracks_the_last_two_rows() {
        let mut rows = vec![row("atlas", "chart-build")];
        assert!(!lint::lint_reuse("chart-build", &rows, false).is_empty());
        rows.push(row("atlas", "calendar-fill"));
        assert!(!lint::lint_reuse("chart-build", &rows, false).is_empty());
        rows.push(row("atlas", "number-countup"));
        assert!(lint::lint_reuse("chart-build", &rows, false).is_empty());
        let over = lint::lint_reuse("number-countup", &rows, true);
        assert_eq!(over[0].code, "centerpiece-repeat-override");
        assert_eq!(over[0].level, Level::Warn);
    }
}
