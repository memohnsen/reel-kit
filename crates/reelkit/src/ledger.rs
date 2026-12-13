//! `ledger/<brand>.jsonl`: one JSON object per finished reel, newest last.

use crate::brand::BrandId;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerRow {
    pub date: String,
    pub slug: String,
    pub brand: String,
    pub centerpiece: String,
    pub format: String,
    pub track: Option<String>,
    pub duration: Option<f32>,
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat_override: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

pub fn path(ledger_dir: &Path, brand: BrandId) -> PathBuf {
    ledger_dir.join(format!("{}.jsonl", brand.as_str()))
}

pub fn read(path: &Path) -> Result<Vec<LedgerRow>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| serde_json::from_str(l).with_context(|| format!("{} line {}", path.display(), i + 1)))
        .collect()
}

pub fn append(path: &Path, row: &LedgerRow) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{}", serde_json::to_string(row)?)?;
    Ok(())
}

/// Centerpiece ids of the last `n` rows, newest first.
pub fn last_centerpieces(rows: &[LedgerRow], n: usize) -> Vec<String> {
    rows.iter().rev().take(n).map(|r| r.centerpiece.clone()).collect()
}

/// Track ids of the last `n` rows, newest first (rows with no recorded track count as unknown).
pub fn last_tracks(rows: &[LedgerRow], n: usize) -> Vec<String> {
    rows.iter().rev().take(n).filter_map(|r| r.track.clone()).collect()
}

/// Today's local date as YYYY-MM-DD.
pub fn today() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() == 10)
        .unwrap_or_else(|| "unknown".into())
}
