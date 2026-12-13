//! # meet-cards-stack
//!
//! Real capture crops (meet cards, list rows) rise into a stack with depth,
//! each settling on a critically damped spring, then a rounded highlight
//! border sweeps down the stack and lands on the key row while the others
//! dim. Only real app frames: the cards are crops of a supplied capture.
//!
//! When to use: "this meet", "your next meet is right here", any list where
//! one row is the point.
//!
//! ## How to remix
//! - `cards`: which crops, in what order; fewer, taller cards vs many rows.
//! - `from`: `below` (rise), `above` (drop) or `side` (slide in from the left).
//! - `stagger`, `startAt`: a slow deal vs a quick riffle.
//! - `highlight` and `sweepAt`: which row lands the border and when.
//! - `dimOthers`: how far the other rows recede (0 keeps them bright).
//! - `push`: a tiny camera push toward the key row.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::{BrandId, EndCardKind};
use crate::components::capture::CaptureFrame;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT};
use crate::display::{Node, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, spring_critical};
use anyhow::{Result, bail};
use serde::Deserialize;

/// How far a card rises from below; capped so it never enters the bottom safe zone.
pub const RISE_PX: f32 = 220.0;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "meet-cards-stack",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "Real capture crops of meet cards stack in with depth, then a highlight sweep lands on the key row",
    default_duration: 10.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardParams {
    crop: [f32; 4],
}

fn d_start() -> f32 {
    0.8
}
fn d_stagger() -> f32 {
    0.16
}
fn d_gap() -> f32 {
    18.0
}
fn d_radius() -> f32 {
    22.0
}
fn d_dim() -> f32 {
    0.45
}
fn d_push() -> f32 {
    0.012
}
fn d_from() -> String {
    "below".into()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    capture: String,
    cards: Vec<CardParams>,
    #[serde(default)]
    highlight: Option<usize>,
    #[serde(default)]
    rect: Option<[f32; 3]>,
    #[serde(default = "d_gap")]
    gap: f32,
    #[serde(default = "d_start")]
    start_at: f32,
    #[serde(default = "d_stagger")]
    stagger: f32,
    #[serde(default)]
    sweep_at: Option<f32>,
    #[serde(default = "d_radius")]
    radius: f32,
    #[serde(default = "d_dim")]
    dim_others: f32,
    #[serde(default = "d_push")]
    push: f32,
    #[serde(default = "d_from")]
    from: String,
}

#[derive(Debug)]
pub struct MeetCardsStack {
    p: Params,
    frames: Vec<CaptureFrame>,
    sweep_at: f32,
    push_until: f32,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    if p.cards.is_empty() {
        bail!("meet-cards-stack needs at least one card crop");
    }
    let entry = cx.media(&p.capture)?.clone();
    let [x, mut y, w] = p.rect.unwrap_or([cx.stage[0], cx.stage[1] + 20.0, cx.stage[2] - 24.0]);
    if x + w > SAFE_RIGHT {
        bail!("cards reach x={} past the 960 safe edge", x + w);
    }
    let atlas = cx.tokens.end_card.kind == EndCardKind::AtlasWordmark;
    let mut frames = Vec::new();
    for c in &p.cards {
        let mut f = CaptureFrame::fit_width(&entry, Some(c.crop), x, y, w);
        f.radius = p.radius;
        if atlas {
            f.border = Some(Stroke::solid(cx.tokens.colors.border, cx.tokens.tile.stroke_width));
        }
        y += f.dest[3] + p.gap;
        frames.push(f);
    }
    if y - p.gap > SAFE_BOTTOM - 20.0 {
        bail!("the stack ends at y={:.0}, inside the bottom safe zone; use fewer or shorter cards", y - p.gap);
    }
    if let Some(h) = p.highlight {
        if h >= frames.len() {
            bail!("highlight {h} is past the last card");
        }
    }
    let sweep_at = p.sweep_at.unwrap_or(p.start_at + p.cards.len() as f32 * p.stagger + 0.7);
    Ok(Box::new(MeetCardsStack { p, frames, sweep_at, push_until: cx.stage_out_at }))
}

impl Centerpiece for MeetCardsStack {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let t = cx.t;
        let focus = p.highlight.map(|_| ease_in_out_cubic(progress(t, self.sweep_at + 0.7, 0.6))).unwrap_or(0.0);
        let mut v = Vec::new();
        for (i, f) in self.frames.iter().enumerate() {
            let at = p.start_at + i as f32 * p.stagger;
            let k = spring_critical(t - at, 9.0);
            let shown = ease_out_cubic(progress(t, at, 0.4));
            if shown <= 0.0 {
                continue;
            }
            let bottom_room = (SAFE_BOTTOM - 4.0 - (f.dest[1] + f.dest[3])).max(0.0);
            let (dx, dy) = match p.from.as_str() {
                "above" => (0.0, -160.0 * (1.0 - k)),
                "side" => (-180.0 * (1.0 - k), 0.0),
                _ => (0.0, RISE_PX.min(bottom_room + f.dest[3] * 0.05) * (1.0 - k)),
            };
            let s = lerp(0.9, 1.0, k);
            let cxp = f.dest[0] + f.dest[2] / 2.0;
            let cyp = f.dest[1] + f.dest[3] / 2.0;
            let is_key = p.highlight == Some(i);
            let dim = if is_key { 1.0 } else { 1.0 - p.dim_others * focus };
            let lift = if is_key { 1.0 + 0.012 * focus } else { 1.0 };
            let card = f.nodes(&format!("cards.card{i}"), t, Role::Capture);
            v.push(
                Node::group(vec![card])
                    .opacity(shown * dim)
                    .transform(Affine::translate(dx, dy).then(Affine::scale_about(s * lift, s * lift, cxp, cyp)))
                    .node(),
            );
        }
        if let Some(h) = p.highlight {
            let k = spring_critical(t - self.sweep_at, 7.0);
            let appear = ease_out_cubic(progress(t, self.sweep_at, 0.3));
            if appear > 0.0 {
                let a = self.frames[0].dest;
                let b = self.frames[h].dest;
                let y = lerp(a[1], b[1], k);
                let hh = lerp(a[3], b[3], k);
                let pad = 8.0;
                v.push(
                    RectNode::new("cards.sweep", Role::Centerpiece, b[0] - pad, y - pad, b[2] + pad * 2.0, hh + pad * 2.0)
                        .stroke(Stroke::solid(cx.tokens.colors.accent, 4.0))
                        .rx(p.radius + pad)
                        .opacity(appear)
                        .into(),
                );
            }
        }
        let push = 1.0 + p.push * ease_in_out_cubic(progress(t, p.start_at, (self.push_until - p.start_at).max(0.1)));
        let anchor = p.highlight.map(|h| self.frames[h].dest).unwrap_or(self.frames[0].dest);
        vec![Node::group(v).transform(Affine::scale_about(push, push, anchor[0] + anchor[2] / 2.0, anchor[1] + anchor[3] / 2.0)).node()]
    }
}
