//! # cell-breakdown
//!
//! The real cell is the hero. A capture layer steps through real frames while
//! the camera dives from the whole card into one cell (geometric zoom, so the
//! dive feels even), a pointer clicks into it and the real typing and the
//! app's own rewrite play large. Below the capture, never on it, the kit draws
//! editorial maths: thin brackets under the real glyphs naming what each part
//! of the notation means, and equation lines that read the notation out. When
//! the real cell changes, the bracket under the changed part turns blue and the
//! equation's operand and result swap (old slides up and out, new springs in),
//! with the old result kept small beside it. Lines that do not change stay put.
//!
//! Every pixel of the app is a capture. The kit draws only the pointers,
//! brackets and type, all in token colours.
//!
//! When to use: "the app reads this notation for you", where the reading is
//! plain arithmetic, shown as editorial maths and not as app UI.
//!
//! ## How to remix
//! - `layers`, `pointers`: the capture and the pointer, see `components/scene.rs`.
//! - `marks`: `{at, y, dim: [from, to], items: [{x0, x1, label, accentAt?}]}`:
//!   brackets on baseline `y` under canvas spans `x0..x1`, drawn on one after
//!   another from `at`, dimmed while the cell is being retyped.
//! - `rows`: `[{at, x, y, label, lhs, rest, result, lhsAfter?, resultAfter?,
//!   swapAt?, resultAt?, was?}]`: an equation line `lhs rest result` on
//!   baseline `y`, its label above; `lhsAfter` and `resultAfter` swap in blue
//!   at `swapAt` and `resultAt`, and `was` appears beside the new result.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::pointer::Pointer;
use crate::components::scene::{Scene, SceneP};
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Clip, Node, PathBuilder, Role, Stroke, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, progress, smoothstep, spring_pop};
use crate::text::FontBook;
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "cell-breakdown",
    brands: &[BrandId::Atlas],
    summary: "cell-breakdown: the camera dives from a real card into one real cell, the edit and the app's own rewrite play large, and editorial brackets and equation lines below read the notation out; the changed operand and result swap in blue",
    default_duration: 13.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mark {
    x0: f32,
    x1: f32,
    label: String,
    accent_at: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarksP {
    at: f32,
    y: f32,
    #[serde(default)]
    dim: Option<[f32; 2]>,
    items: Vec<Mark>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RowP {
    at: f32,
    x: f32,
    y: f32,
    label: String,
    lhs: String,
    rest: String,
    result: String,
    lhs_after: Option<String>,
    result_after: Option<String>,
    swap_at: Option<f32>,
    result_at: Option<f32>,
    was: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    #[serde(flatten)]
    scene: SceneP,
    marks: Option<MarksP>,
    #[serde(default)]
    rows: Vec<RowP>,
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    ink: Rgb,
    accent: Rgb,
    secondary: Rgb,
}

#[derive(Debug)]
pub struct CellBreakdown {
    p: Params,
    scene: Scene,
    c: Colors,
    display_weight: u16,
    label_weight: u16,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let mut scene = Scene::build(p.scene.clone(), None, cx)?;
    scene.pointer = Pointer { size: 1.5, edge: Stroke::solid(cx.tokens.colors.canvas, 2.5), ..scene.pointer };
    for l in &mut scene.layers {
        l.radius = 12.0;
        l.border = None;
    }
    for r in &p.rows {
        if r.lhs_after.is_some() != r.swap_at.is_some() || r.result_after.is_some() != r.result_at.is_some() {
            bail!("row {}: lhsAfter needs swapAt and resultAfter needs resultAt", r.label);
        }
        if r.x < 0.0 || r.y - 140.0 < SAFE_TOP || r.y + 30.0 > SAFE_BOTTOM {
            bail!("row {} leaves the safe area", r.label);
        }
    }
    if let Some(m) = &p.marks {
        if m.items.iter().any(|i| i.x1 + 60.0 > SAFE_RIGHT || i.x0 < 40.0) || m.y + 60.0 > SAFE_BOTTOM {
            bail!("marks leave the safe area");
        }
    }
    let c = &cx.tokens.colors;
    let me = CellBreakdown {
        scene,
        c: Colors { ink: c.ink, accent: c.accent, secondary: c.secondary },
        display_weight: cx.fonts.resolve_weight(cx.tokens.font.display_weight),
        label_weight: cx.fonts.resolve_weight(cx.tokens.font.label_weight),
        p,
    };
    Ok(Box::new(me))
}

impl CellBreakdown {
    // ---- editorial maths ------------------------------------------------------

    fn marks_nodes(&self, fonts: &FontBook, t: f32) -> Vec<Node> {
        let Some(m) = &self.p.marks else { return vec![] };
        let dim = m.dim.map(|[a, b]| 1.0 - 0.72 * smoothstep(progress(t, a, 0.2)) * (1.0 - smoothstep(progress(t, b, 0.25)))).unwrap_or(1.0);
        let cap = fonts.vmetrics(self.label_weight).cap;
        let mut v = Vec::new();
        for (i, it) in m.items.iter().enumerate() {
            let at = m.at + i as f32 * 0.12;
            let d = ease_out_cubic(progress(t, at, 0.34));
            if d <= 0.002 {
                continue;
            }
            let acc = it.accent_at.map(|a| smoothstep(progress(t, a, 0.2))).unwrap_or(0.0);
            let col = if acc > 0.5 { self.c.accent } else { self.c.ink };
            let lab_col = if acc > 0.5 { self.c.accent } else { self.c.secondary };
            let (x0, x1) = (it.x0 - 4.0, it.x1 + 4.0);
            let mid = (x0 + x1) / 2.0;
            let half = (x1 - x0) / 2.0 * d;
            let tick = 16.0 * d;
            let mut pb = PathBuilder::new();
            pb.move_to(mid - half, m.y - tick);
            pb.line_to(mid - half, m.y);
            pb.line_to(mid + half, m.y);
            pb.line_to(mid + half, m.y - tick);
            let mut path = pb.build(format!("marks.{i}.bracket"), Role::Centerpiece);
            path.stroke = Some(Stroke::solid(col, 3.0));
            path.fill = None;
            path.opacity = 1.0;
            let pop = 1.0 + 0.12 * (1.0 - smoothstep(progress(t, it.accent_at.unwrap_or(-9.0), 0.3))) * (acc > 0.0) as u8 as f32;
            let mut lab = text(fonts, format!("marks.{i}.label"), Role::Centerpiece, mid, m.y + 18.0 + 30.0 * cap, &it.label,
                TextStyle { size: 30.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: lab_col }, Anchor::Middle);
            lab.y += 14.0 * (1.0 - d);
            let g = Node::group(vec![path.into(), lab.into()]).transform(Affine::scale_about(pop, pop, mid, m.y)).opacity(d * dim);
            v.push(g.node());
        }
        v
    }

    fn rows_nodes(&self, fonts: &FontBook, t: f32) -> Vec<Node> {
        let mut v = Vec::new();
        let cap_l = fonts.vmetrics(self.label_weight).cap;
        let size = 116.0;
        let big = |id: String, x: f32, y: f32, s: &str, fill: Rgb| tabular_text(fonts, id, Role::Centerpiece, x, y, s, TextStyle { size, weight: self.display_weight, letter_spacing_em: -0.012, fill }, Anchor::Start);
        for (ri, r) in self.p.rows.iter().enumerate() {
            let a = ease_out_cubic(progress(t, r.at, 0.42));
            if a <= 0.002 {
                continue;
            }
            let rise = 30.0 * (1.0 - a);
            let y = r.y + rise;
            let lab = text(fonts, format!("rows.{ri}.label"), Role::Centerpiece, r.x, y - size * 0.78 - 18.0, &r.label,
                TextStyle { size: 32.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: self.c.secondary }, Anchor::Start);
            let _ = cap_l;
            v.push(lab.opacity(a).into());
            // operand
            let lhs_w = big(String::new(), 0.0, 0.0, &r.lhs, self.c.ink).width;
            v.extend(self.swap(format!("rows.{ri}.lhs"), r.x, y, &r.lhs, r.lhs_after.as_deref(), r.swap_at, a, t, &big));
            let rest = big(format!("rows.{ri}.rest"), r.x + lhs_w, y, &r.rest, self.c.ink);
            let rx = rest.x + rest.width;
            v.push(rest.opacity(a).into());
            v.extend(self.swap(format!("rows.{ri}.result"), rx, y, &r.result, r.result_after.as_deref(), r.result_at, a, t, &big));
            if let (Some(was), Some(at)) = (&r.was, r.result_at) {
                let wa = smoothstep(progress(t, at + 0.22, 0.3));
                if wa > 0.002 {
                    let res_w = big(String::new(), 0.0, 0.0, r.result_after.as_deref().unwrap_or(&r.result), self.c.ink).width;
                    let mut n = text(fonts, format!("rows.{ri}.was"), Role::Centerpiece, rx + res_w + 28.0, y, was,
                        TextStyle { size: 38.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: self.c.secondary }, Anchor::Start);
                    n.x -= 16.0 * (1.0 - wa);
                    v.push(n.opacity(wa * a).into());
                }
            }
        }
        v
    }

    /// `old` until `at`, then old slides up and out while `new` springs up into place, in blue.
    #[allow(clippy::too_many_arguments)]
    fn swap(&self, id: String, x: f32, y: f32, old: &str, new: Option<&str>, at: Option<f32>, a: f32, t: f32, big: &dyn Fn(String, f32, f32, &str, Rgb) -> crate::display::TextNode) -> Vec<Node> {
        let (Some(new), Some(at)) = (new, at) else {
            return vec![big(id, x, y, old, self.c.ink).opacity(a).into()];
        };
        let mut v = Vec::new();
        let out = ease_in_out_cubic(progress(t, at, 0.2));
        if out < 1.0 {
            let mut o = big(format!("{id}.old"), x, y, old, self.c.ink);
            let clip = Clip { x: x - 10.0, y: y - 100.0, w: o.width + 20.0, h: 124.0, rx: 0.0 };
            o.y -= 60.0 * out;
            v.push(Node::group(vec![o.into()]).clip(clip).opacity(a * (1.0 - out)).node());
        }
        if t >= at {
            let k = spring_pop(t - at - 0.06, 16.0, 0.7);
            let mut n = big(format!("{id}.new"), x, y, new, self.c.accent);
            n.y += 80.0 * (1.0 - k);
            let na = smoothstep(progress(t, at + 0.06, 0.12));
            let clip = Clip { x: x - 10.0, y: y - 100.0, w: n.width + 20.0, h: 124.0, rx: 0.0 };
            v.push(Node::group(vec![n.into()]).clip(clip).opacity(a * na).node());
        }
        v
    }
}

impl Centerpiece for CellBreakdown {
    fn clicks(&self) -> Vec<f32> {
        self.scene.clicks()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = self.scene.layer_nodes(t);
        v.extend(self.marks_nodes(cx.fonts, t));
        v.extend(self.rows_nodes(cx.fonts, t));
        v.extend(self.scene.pointer_nodes(t));
        v
    }
}
