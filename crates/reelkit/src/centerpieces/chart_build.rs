//! # chart-build
//!
//! A data tile grows out of an anchor point, its chart (line, bars, stacked
//! bars or horizontal bars) draws outward from that x with eased staggered
//! marks, ticks and labels settle, and the key value gets a highlight. Optional
//! stat tiles stagger in under the chart with count-ups. The whole board takes
//! a very slow push so the camera never sits dead still.
//!
//! When to use: one chart is the point ("weekly reps vs goal", "meets per
//! month"). Data comes from the spec's `chart.values`; colours from the brand.
//!
//! ## How to remix
//! - `chart.kind` (line, bars, stacked, hbars) and `anchor` (0..1 across the
//!   plot): a centre anchor spills both ways, an edge anchor sweeps.
//! - `startAt`, `growFor`, `drawFor`: a slow draw feels deliberate, a quick
//!   one punchy.
//! - `rect`: tall and narrow vs wide and short changes the read entirely.
//! - `stats`: 0 to 3 count-up tiles; `push`: camera push amount (0 disables).
//! - `chart.highlight`: which value lands the ring and label.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::components::chart::{ChartAnim, TileContent, tile_nodes};
use crate::components::numbers::format_number;
use crate::display::{Anchor, Node, RectNode, Role, Stroke, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress};
use anyhow::Result;
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "chart-build",
    brands: &[BrandId::Atlas, BrandId::Meetcal],
    summary: "A chart tile grows from an anchor, draws outward with staggered marks and lands a highlight on the key value",
    default_duration: 10.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatTile {
    pub label: String,
    pub value: f64,
    #[serde(default)]
    pub decimals: usize,
    #[serde(default)]
    pub suffix: Option<String>,
}

fn d_start() -> f32 {
    0.6
}
fn d_grow() -> f32 {
    0.55
}
fn d_draw() -> f32 {
    1.6
}
fn d_anchor() -> f32 {
    0.5
}
fn d_push() -> f32 {
    0.02
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    #[serde(default)]
    rect: Option<[f32; 4]>,
    #[serde(flatten)]
    content: TileContent,
    #[serde(default = "d_start")]
    start_at: f32,
    #[serde(default = "d_grow")]
    grow_for: f32,
    #[serde(default = "d_draw")]
    draw_for: f32,
    #[serde(default = "d_anchor")]
    anchor: f32,
    #[serde(default)]
    stats: Vec<StatTile>,
    #[serde(default = "d_push")]
    push: f32,
}

#[derive(Debug)]
pub struct ChartBuild {
    p: Params,
    rect: [f32; 4],
    stats_rect: Option<[f32; 4]>,
    push_until: f32,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let mut p: Params = params(v)?;
    p.content.text_scale.get_or_insert(1.3);
    let stage = cx.stage;
    let stats_h = if p.stats.is_empty() { 0.0 } else { 210.0 };
    let rect = p.rect.unwrap_or([stage[0], stage[1] + 20.0, stage[2], (stage[3] - 40.0 - stats_h - if stats_h > 0.0 { 28.0 } else { 0.0 }).min(640.0)]);
    let stats_rect = (!p.stats.is_empty()).then(|| [rect[0], rect[1] + rect[3] + 28.0, rect[2], stats_h]);
    Ok(Box::new(ChartBuild { p, rect, stats_rect, push_until: cx.stage_out_at }))
}

impl ChartBuild {
    fn stat_nodes(&self, cx: &FrameCx, area: [f32; 4]) -> Vec<Node> {
        let tokens = cx.tokens;
        let n = self.p.stats.len().min(3);
        let gap = 20.0;
        let w = (area[2] - gap * (n as f32 - 1.0)) / n as f32;
        let begin = self.p.start_at + self.p.grow_for + self.p.draw_for * 0.6;
        let mut v = Vec::new();
        for (i, s) in self.p.stats.iter().take(3).enumerate() {
            let at = begin + i as f32 * 0.14;
            let k = ease_out_cubic(progress(cx.t, at, 0.5));
            if k <= 0.0 {
                continue;
            }
            let count = ease_out_cubic(progress(cx.t, at + 0.1, 1.1));
            let x = area[0] + i as f32 * (w + gap);
            let y = area[1] + 40.0 * (1.0 - k);
            let value = format!("{}{}", format_number(s.value * count as f64, s.decimals), s.suffix.clone().unwrap_or_default());
            let vs = TextStyle { size: 64.0, weight: tokens.font.display_weight, letter_spacing_em: tokens.font.display_letter_spacing_em, fill: tokens.colors.ink };
            let ls = TextStyle { size: 22.0, weight: tokens.font.label_weight, letter_spacing_em: 0.0, fill: tokens.colors.accent };
            let kids: Vec<Node> = vec![
                RectNode::new(format!("chart-build.stat{i}.card"), Role::Centerpiece, x, y, w, area[3])
                    .fill(tokens.color(&tokens.tile.fill))
                    .stroke(Stroke::solid(tokens.color(&tokens.tile.stroke), tokens.tile.stroke_width))
                    .rx(tokens.tile.radius)
                    .into(),
                tabular_text(cx.fonts, format!("chart-build.stat{i}.value"), Role::Centerpiece, x + 24.0, y + 104.0, &value, vs, Anchor::Start).into(),
                text(cx.fonts, format!("chart-build.stat{i}.label"), Role::Centerpiece, x + 24.0, y + 156.0, &s.label, ls, Anchor::Start).into(),
            ];
            v.push(Node::group(kids).opacity(k).node());
        }
        v
    }
}

impl Centerpiece for ChartBuild {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let r = self.rect;
        let ax = r[0] + r[2] * p.anchor.clamp(0.0, 1.0);
        let ay = r[1] + r[3] * 0.62;
        let grow = ease_out_cubic(progress(cx.t, p.start_at, p.grow_for));
        let mut v = Vec::new();
        if grow > 0.0 {
            let half = 60.0;
            let x0 = lerp(ax - half, r[0], grow);
            let y0 = lerp(ay - half, r[1], grow);
            let x1 = lerp(ax + half, r[0] + r[2], grow);
            let y1 = lerp(ay + half, r[1] + r[3], grow);
            let draw_at = p.start_at + p.grow_for * 0.8;
            let anim = ChartAnim {
                draw: ease_in_out_cubic(progress(cx.t, draw_at, p.draw_for)),
                reveal_from_x: Some(ax),
                highlight: ease_out_cubic(progress(cx.t, draw_at + p.draw_for, 0.6)),
            };
            v.extend(tile_nodes("chart-build.tile", r, [x0, y0, x1 - x0, y1 - y0], grow, &p.content, anim, cx.tokens, cx.fonts));
        }
        if let Some(area) = self.stats_rect {
            v.extend(self.stat_nodes(cx, area));
        }
        let push = 1.0 + p.push * ease_in_out_cubic(progress(cx.t, p.start_at, (self.push_until - p.start_at).max(0.1)));
        let cxp = r[0] + r[2] / 2.0;
        let cyp = r[1] + r[3] / 2.0;
        vec![Node::group(v).transform(Affine::scale_about(push, push, cxp, cyp)).node()]
    }
}
