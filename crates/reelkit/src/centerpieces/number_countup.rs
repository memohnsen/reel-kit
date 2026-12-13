//! # number-countup
//!
//! The MeetCal data-highlight look (the Masters 2026 reel): big white numbers
//! count up (ease-out, tabular figures so nothing jitters) with coral labels
//! that say what they count, 1 to 3 per beat, and a progress line that fills
//! beat by beat. Beats roll up and out; the last one holds to the end card.
//!
//! When to use: a stat or three is the story. Labels count things
//! ("athletes", "meets in MeetCal"), never "lifters".
//!
//! ## How to remix
//! - `beats[].at` / `hold`: rhythm; one long beat reads as a reveal, three
//!   quick ones as a list.
//! - `beats[].stats`: 1 to 3 stacked stats; size steps down automatically.
//! - `size`, `x`, `y`: a huge single number high in the frame vs a compact
//!   stack lower down.
//! - `progress`: show or hide the line; `rollPx`: how far beats travel.
//! - `countFor`: how long each number takes to land.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::brand::BrandId;
use crate::components::numbers::format_number;
use crate::display::{Anchor, Node, RectNode, Role, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress};
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "number-countup",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "Big stat numbers count up with labels and a beat-by-beat progress line (MeetCal data-highlight style)",
    default_duration: 10.5,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stat {
    pub value: f64,
    pub label: String,
    #[serde(default)]
    pub decimals: usize,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub suffix: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatBeat {
    #[serde(default)]
    pub at: Option<f32>,
    pub stats: Vec<Stat>,
}

fn d_size() -> f32 {
    210.0
}
fn d_label() -> f32 {
    46.0
}
fn d_x() -> f32 {
    100.0
}
fn d_y() -> f32 {
    860.0
}
fn d_roll() -> f32 {
    90.0
}
fn d_count() -> f32 {
    1.15
}
fn d_first() -> f32 {
    0.9
}
fn d_gap() -> f32 {
    2.6
}
fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Params {
    pub beats: Vec<StatBeat>,
    #[serde(default = "d_size")]
    pub size: f32,
    #[serde(default = "d_label")]
    pub label_size: f32,
    #[serde(default = "d_x")]
    pub x: f32,
    #[serde(default = "d_y")]
    pub y: f32,
    #[serde(default = "d_roll")]
    pub roll_px: f32,
    #[serde(default = "d_count")]
    pub count_for: f32,
    #[serde(default = "d_first")]
    pub first_at: f32,
    #[serde(default = "d_gap")]
    pub beat_gap: f32,
    #[serde(default = "yes")]
    pub progress: bool,
    #[serde(default)]
    pub width: Option<f32>,
}

#[derive(Debug)]
pub struct NumberCountup {
    p: Params,
    starts: Vec<f32>,
    sizes: Vec<f32>,
    line_y: f32,
    width: f32,
}

pub fn build_countup(p: Params, cx: &BuildCx) -> Result<NumberCountup> {
    if p.beats.is_empty() || p.beats.iter().any(|b| b.stats.is_empty() || b.stats.len() > 3) {
        bail!("number-countup needs beats with 1 to 3 stats each");
    }
    let mut starts = Vec::new();
    let mut at = p.first_at;
    for (i, b) in p.beats.iter().enumerate() {
        at = b.at.unwrap_or(if i == 0 { p.first_at } else { at + p.beat_gap });
        starts.push(at);
    }
    let width = p.width.unwrap_or(930.0 - p.x);
    let weight = cx.tokens.font.display_weight;
    let ls = cx.tokens.font.display_letter_spacing_em;
    let mut sizes = Vec::new();
    let mut deepest: f32 = 0.0;
    for b in &p.beats {
        let step: f32 = [1.0, 0.7, 0.54][b.stats.len() - 1];
        let mut size = p.size * step;
        for s in &b.stats {
            let full = format!("{}{}{}", s.prefix.clone().unwrap_or_default(), format_number(s.value, s.decimals), s.suffix.clone().unwrap_or_default());
            while size > 60.0 && cx.fonts.width(&full, size, weight, ls * size) * 1.04 > width {
                size -= 4.0;
            }
        }
        let label = p.label_size * step.max(0.8);
        deepest = deepest.max(stack_height(b.stats.len(), size, label));
        sizes.push(size);
    }
    let line_y = p.y + deepest - p.size * 0.0 + 40.0;
    Ok(NumberCountup { p, starts, sizes, line_y, width })
}

fn stack_height(n: usize, size: f32, label: f32) -> f32 {
    let one = label * 1.55;
    one + (n as f32 - 1.0) * (size * 0.9 + one)
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    Ok(Box::new(build_countup(params(v)?, cx)?))
}

impl NumberCountup {
    /// Value currently shown for beat `b`, stat `i` (used by composites).
    pub fn shown_value(&self, t: f32, b: usize, i: usize) -> f64 {
        let s = &self.p.beats[b].stats[i];
        s.value * ease_out_cubic(progress(t, self.starts[b] + 0.15 + i as f32 * 0.12, self.p.count_for)) as f64
    }

    pub fn line_y(&self) -> f32 {
        self.line_y
    }
}

/// One stat in the number-countup look: a big tabular number and a label under it.
pub fn stat_nodes(cx: &FrameCx, id: &str, x: f32, y: f32, value_text: &str, label: &str, size: f32, label_size: f32) -> Vec<Node> {
    let tokens = cx.tokens;
    let weight = tokens.font.display_weight;
    let ls = tokens.font.display_letter_spacing_em;
    let ns = TextStyle { size, weight, letter_spacing_em: ls, fill: tokens.colors.ink };
    let lstyle = TextStyle { size: label_size, weight, letter_spacing_em: ls, fill: tokens.colors.accent };
    vec![
        tabular_text(cx.fonts, format!("{id}.value"), Role::Centerpiece, x, y, value_text, ns, Anchor::Start).into(),
        text(cx.fonts, format!("{id}.label"), Role::Centerpiece, x, y + label_size * 1.55, label, lstyle, Anchor::Start).into(),
    ]
}

impl Centerpiece for NumberCountup {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let t = cx.t;
        let tokens = cx.tokens;
        let n = p.beats.len();
        let mut v = Vec::new();
        for (b, beat) in p.beats.iter().enumerate() {
            let start = self.starts[b];
            let shown = ease_out_cubic(progress(t, start, 0.5));
            let leave = match self.starts.get(b + 1) {
                Some(next) => ease_in_out_cubic(progress(t, next - 0.4, 0.38)),
                None => 0.0,
            };
            if shown <= 0.0 || leave >= 1.0 {
                continue;
            }
            let size = self.sizes[b];
            let label_size = p.label_size * [1.0f32, 0.7, 0.54][beat.stats.len() - 1].max(0.8);
            let dy = p.roll_px * (1.0 - shown) - p.roll_px * 0.7 * leave;
            let mut kids = Vec::new();
            let mut y = p.y;
            for (i, s) in beat.stats.iter().enumerate() {
                let value = self.shown_value(t, b, i);
                let s_text = format!("{}{}{}", s.prefix.clone().unwrap_or_default(), format_number(value, s.decimals), s.suffix.clone().unwrap_or_default());
                kids.extend(stat_nodes(cx, &format!("countup.b{b}.s{i}"), p.x, y + dy, &s_text, &s.label, size, label_size));
                y += size * 0.9 + label_size * 1.55;
            }
            v.push(Node::group(kids).opacity(shown * (1.0 - leave)).node());
        }
        if p.progress {
            let appear = ease_out_cubic(progress(t, self.starts[0] - 0.3, 0.5));
            let mut fill = 0.0;
            for (b, s) in self.starts.iter().enumerate() {
                fill = lerp(fill, (b + 1) as f32 / n as f32, ease_in_out_cubic(progress(t, *s + 0.1, 1.0)));
            }
            v.push(RectNode::new("countup.progress.track", Role::Centerpiece, p.x, self.line_y, self.width, 6.0).fill(tokens.colors.border).rx(3.0).opacity(appear).into());
            if fill > 0.0 {
                v.push(RectNode::new("countup.progress.fill", Role::Centerpiece, p.x, self.line_y, self.width * fill, 6.0).fill(tokens.colors.accent).rx(3.0).opacity(appear).into());
            }
        }
        v
    }
}
