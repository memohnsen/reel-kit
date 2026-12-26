//! Reel specs (JSON). One spec is one reel.

use crate::brand::BrandId;
use crate::data::Data;
use crate::findings::Finding;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookLine {
    pub text: String,
    #[serde(default)]
    pub accent: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Beat {
    #[serde(default)]
    pub at: Option<f32>,
    pub lines: Vec<HookLine>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub id: String,
    pub path: String,
    /// Source pixels [x, y, w, h] to show.
    #[serde(default)]
    pub crop: Option<[f32; 4]>,
    pub role: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    pub brand: String,
    pub slug: String,
    pub centerpiece: String,
    #[serde(default)]
    pub params: serde_json::Value,
    /// The numbers a `data-story` reel draws and quotes.
    #[serde(default)]
    pub data: Option<Data>,
    pub hook: Vec<HookLine>,
    #[serde(default)]
    pub beats: Vec<Beat>,
    #[serde(default)]
    pub captures: Vec<Capture>,
    /// "none" | "demo" | "blurred". Required.
    #[serde(default)]
    pub names: Option<String>,
    #[serde(default)]
    pub duration: Option<f32>,
    #[serde(default)]
    pub track: Option<String>,
    #[serde(default)]
    pub track_start: Option<f32>,
    #[serde(default)]
    pub audio_file: Option<String>,
    #[serde(default)]
    pub out: Option<String>,
    /// Free text for the ledger's `format` column.
    #[serde(default)]
    pub format: Option<String>,
    /// True when any number on screen is invented demo data.
    #[serde(default)]
    pub demo_data: bool,
    /// Drafts only: `false` drops the end card, which lint then refuses.
    #[serde(default = "yes")]
    pub end_card: bool,
    #[serde(default)]
    pub notes: Option<String>,
}

fn yes() -> bool {
    true
}

pub struct LoadedSpec {
    pub spec: Spec,
    pub path: PathBuf,
    pub dir: PathBuf,
    pub hash: String,
}

pub fn load(path: &Path) -> Result<LoadedSpec> {
    let bytes = std::fs::read(path).with_context(|| format!("reading spec {}", path.display()))?;
    let mut spec: Spec = serde_json::from_slice(&bytes).with_context(|| format!("parsing spec {}", path.display()))?;
    spec.fill().with_context(|| format!("filling in the headlines of {}", path.display()))?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    Ok(LoadedSpec { spec, path: path.to_path_buf(), dir, hash: crate::media::hex_digest(&bytes)[..16].to_string() })
}

fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

pub const NAMES_ALLOWED: [&str; 3] = ["none", "demo", "blurred"];

impl Spec {
    pub fn brand_id(&self) -> Option<BrandId> {
        BrandId::parse(&self.brand)
    }

    /// Write the data's numbers into the headlines that quote them.
    pub fn fill(&mut self) -> Result<()> {
        let Some(data) = &self.data else { return Ok(()) };
        for line in self.hook.iter_mut().chain(self.beats.iter_mut().flat_map(|b| &mut b.lines)) {
            line.text = data.fill(&line.text)?;
        }
        Ok(())
    }

    /// What the no-repeat rule compares and the ledger records: the centerpiece, and for a
    /// data story also the chart it opens on, since that is what makes two of them look alike.
    pub fn look(&self) -> String {
        match self.params["charts"][0]["kind"].as_str() {
            Some(kind) if self.centerpiece == "data-story" => format!("data-story:{kind}"),
            _ => self.centerpiece.clone(),
        }
    }

    /// Every line of copy the spec puts on screen through the hook and beats.
    pub fn copy_lines(&self) -> Vec<String> {
        let mut v: Vec<String> = self.hook.iter().map(|l| l.text.clone()).collect();
        for b in &self.beats {
            v.extend(b.lines.iter().map(|l| l.text.clone()));
        }
        v
    }

    /// Structural checks that need no rendering.
    pub fn validate(&self, spec_dir: &Path) -> Vec<Finding> {
        let mut f = Vec::new();
        let brand = self.brand_id();
        if brand.is_none() {
            f.push(Finding::error("brand", format!("brand must be atlas or meetcal, got {:?}", self.brand)));
        }
        if self.slug.is_empty() || !self.slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            f.push(Finding::error("slug", format!("slug must be lowercase letters, digits and dashes, got {:?}", self.slug)));
        }
        match crate::centerpieces::find(&self.centerpiece) {
            None => f.push(Finding::error(
                "centerpiece-unknown",
                format!("unknown centerpiece {:?}; `reel centerpieces` lists the registry", self.centerpiece),
            )),
            Some(info) => {
                if let Some(b) = brand {
                    if !info.brands.contains(&b) {
                        f.push(Finding::error("centerpiece-brand", format!("centerpiece {} is not registered for {}", info.id, b)));
                    }
                }
            }
        }
        if self.hook.is_empty() || self.hook.iter().any(|l| l.text.trim().is_empty()) {
            f.push(Finding::error("hook", "the hook needs at least one non-empty line"));
        }
        for (i, beat) in std::iter::once(&self.hook).chain(self.beats.iter().map(|b| &b.lines)).enumerate() {
            if beat.len() > 3 {
                f.push(Finding::warn("hook-lines", format!("beat {i} has {} lines; keep it to 3 or fewer", beat.len())));
            }
        }
        match self.names.as_deref() {
            None => f.push(Finding::error("names-undeclared", "the spec must declare `names`: \"none\", \"demo\" or \"blurred\"")),
            Some("real") => f.push(Finding::error("names-real", "names: \"real\" is not allowed; blur or swap real athlete names first")),
            Some(n) if !NAMES_ALLOWED.contains(&n) => f.push(Finding::error("names-undeclared", format!("names must be none, demo or blurred, got {n:?}"))),
            _ => {}
        }
        if let Some(data) = &self.data {
            if self.centerpiece != "data-story" {
                f.push(Finding::error("data-unused", format!("{} does not draw `data`; use the data-story centerpiece", self.centerpiece)));
            }
            let mut copy = self.copy_lines();
            strings(&self.params, &mut copy);
            let rules: Vec<f64> = self.params["charts"].as_array().into_iter().flatten().filter_map(|c| c["rule"]["value"].as_f64()).collect();
            for (text, number) in copy.iter().flat_map(|t| data.unsupported(t, &rules).into_iter().map(move |n| (t, n))) {
                f.push(Finding::error("data-mismatch", format!("{text:?} says {number}, which no row of the data gives; quote the row as {{series.row}} or correct it")));
            }
        }
        for cap in &self.captures {
            let p = crate::media::resolve_relative(&cap.path, spec_dir);
            if !p.is_file() {
                f.push(Finding::error("capture-missing", format!("capture {} not found at {}", cap.id, p.display())));
            }
            if cap.role.trim().is_empty() {
                f.push(Finding::error("capture-role", format!("capture {} needs a role", cap.id)));
            }
        }
        if let Some(d) = self.duration {
            f.extend(crate::lint::lint_length(d));
            if d < 4.0 {
                f.push(Finding::error("length", format!("duration {d:.1}s is too short for a hook and an end card")));
            }
        }
        if let Some(a) = &self.audio_file {
            if !crate::media::resolve_relative(a, spec_dir).is_file() {
                f.push(Finding::error("audio-file", format!("audioFile not found: {a}")));
            }
        }
        f
    }
}
