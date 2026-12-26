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
//! - `layers`: capture layers, drawn in order. Each has `frames: [{at, media,
//!   fade?}]`, `keys: [{at, dur, x, y, w, crop}]` (the first key sets every
//!   field; later keys ease the fields they name, the crop zooming
//!   geometrically), `show: [inAt, inFor, outAt, outFor]`, `rise` and `pops:
//!   [{at, media, rect}]`.
//! - `pointers`: `[{at, out, from, stops: [{x, y, at, move, click}]}]`.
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
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Clip, ImageNode, Node, PathBuilder, RectNode, Role, Stroke, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep, spring_pop};
use crate::text::FontBook;
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "cell-breakdown",
    brands: &[BrandId::Atlas],
    summary: "cell-breakdown: the camera dives from a real card into one real cell, the edit and the app's own rewrite play large, and editorial brackets and equation lines below read the notation out; the changed operand and result swap in blue",
    default_duration: 13.0,
    build,
};

const POP_FOR: f32 = 0.38;

fn d_zero() -> f32 {
    0.0
}
fn d_rise() -> f32 {
    36.0
}
fn d_move() -> f32 {
    0.5
}


#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrameP {
    at: f32,
    media: String,
    #[serde(default = "d_zero")]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    at: f32,
    #[serde(default = "d_zero")]
    dur: f32,
    x: Option<f32>,
    y: Option<f32>,
    w: Option<f32>,
    crop: Option<[f32; 4]>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pop {
    at: f32,
    media: String,
    rect: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayerP {
    frames: Vec<FrameP>,
    keys: Vec<Key>,
    show: [f32; 4],
    #[serde(default = "d_rise")]
    rise: f32,
    #[serde(default)]
    pops: Vec<Pop>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stop {
    x: f32,
    y: f32,
    at: f32,
    #[serde(default = "d_move")]
    r#move: f32,
    #[serde(default)]
    click: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PointerP {
    at: f32,
    out: f32,
    from: [f32; 2],
    stops: Vec<Stop>,
}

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
    layers: Vec<LayerP>,
    #[serde(default)]
    pointers: Vec<PointerP>,
    marks: Option<MarksP>,
    #[serde(default)]
    rows: Vec<RowP>,
}

#[derive(Clone, Debug)]
struct Src {
    name: String,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    x: f32,
    y: f32,
    w: f32,
    crop: [f32; 4],
}

impl Pose {
    fn k(&self) -> f32 {
        self.w / self.crop[2]
    }
    fn h(&self) -> f32 {
        self.crop[3] * self.k()
    }
    fn map(&self, r: [f32; 4]) -> [f32; 4] {
        let k = self.k();
        [self.x + (r[0] - self.crop[0]) * k, self.y + (r[1] - self.crop[1]) * k, r[2] * k, r[3] * k]
    }
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    ink: Rgb,
    accent: Rgb,
    secondary: Rgb,
    canvas: Rgb,
}

#[derive(Debug)]
pub struct CellBreakdown {
    p: Params,
    media: BTreeMap<String, Src>,
    c: Colors,
    display_weight: u16,
    label_weight: u16,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let mut media = BTreeMap::new();
    for (i, l) in p.layers.iter().enumerate() {
        if l.frames.is_empty() || l.keys.is_empty() {
            bail!("layer {i} needs frames and keys");
        }
        let k0 = &l.keys[0];
        if k0.x.is_none() || k0.y.is_none() || k0.w.is_none() || k0.crop.is_none() {
            bail!("layer {i}: the first key must set x, y, w and crop");
        }
        if l.keys.windows(2).any(|w| w[1].at < w[0].at + w[0].dur - 1e-3) || l.frames.windows(2).any(|w| w[1].at < w[0].at) {
            bail!("layer {i}: keys and frames must be in time order and must not overlap");
        }
        for r in l.frames.iter().map(|f| &f.media).chain(l.pops.iter().map(|p| &p.media)) {
            if !media.contains_key(r) {
                let e = cx.media(r)?;
                media.insert(r.clone(), Src { name: e.name.clone(), w: e.w as f32, h: e.h as f32 });
            }
        }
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
        media,
        c: Colors { ink: c.ink, accent: c.accent, secondary: c.secondary, canvas: c.canvas },
        display_weight: cx.fonts.resolve_weight(cx.tokens.font.display_weight),
        label_weight: cx.fonts.resolve_weight(cx.tokens.font.label_weight),
        p,
    };
    for (i, l) in me.p.layers.iter().enumerate() {
        for key in &l.keys {
            let pose = me.pose(l, key.at + key.dur);
            if pose.y < SAFE_TOP || pose.y + pose.h() > SAFE_BOTTOM || pose.x + pose.w > SAFE_RIGHT + 0.5 {
                bail!("layer {i} at {:.2}s [{:.0}, {:.0}, {:.0}, {:.0}] leaves the safe area", key.at + key.dur, pose.x, pose.y, pose.x + pose.w, pose.y + pose.h());
            }
        }
    }
    Ok(Box::new(me))
}

impl CellBreakdown {
    fn pose(&self, l: &LayerP, t: f32) -> Pose {
        let k0 = &l.keys[0];
        let mut cur = Pose { x: k0.x.unwrap_or(0.0), y: k0.y.unwrap_or(0.0), w: k0.w.unwrap_or(1.0), crop: k0.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]) };
        for k in &l.keys[1..] {
            let e = ease_in_out_cubic(progress(t, k.at, k.dur));
            if e <= 0.0 {
                break;
            }
            let crop = k.crop.unwrap_or(cur.crop);
            // geometric zoom: the crop width moves in log space, and the centre
            // follows the zoom's progress so the dive feels even
            let (w0, w1) = (cur.crop[2], crop[2]);
            let w = (w0.ln() + (w1.ln() - w0.ln()) * e).exp();
            let z = if (w1 - w0).abs() > 1e-3 { (w - w0) / (w1 - w0) } else { e };
            let h = w * crop[3] / crop[2] * (1.0 - z) + w * cur.crop[3] / cur.crop[2] * z;
            let h = if (w1 - w0).abs() > 1e-3 { w * lerp(cur.crop[3] / cur.crop[2], crop[3] / crop[2], z) } else { h };
            let c0 = (cur.crop[0] + cur.crop[2] / 2.0, cur.crop[1] + cur.crop[3] / 2.0);
            let c1 = (crop[0] + crop[2] / 2.0, crop[1] + crop[3] / 2.0);
            let (mx, my) = (lerp(c0.0, c1.0, z), lerp(c0.1, c1.1, z));
            cur = Pose {
                x: lerp(cur.x, k.x.unwrap_or(cur.x), e),
                y: lerp(cur.y, k.y.unwrap_or(cur.y), e),
                w: lerp(cur.w, k.w.unwrap_or(cur.w), e),
                crop: [mx - w / 2.0, my - h / 2.0, w, h],
            };
        }
        cur
    }

    fn image(&self, id: &str, media: &str, x: f32, y: f32, k: f32, opacity: f32) -> Node {
        let s = &self.media[media];
        ImageNode { id: id.to_string(), role: Role::Capture, media: s.name.clone(), x, y, w: s.w * k, h: s.h * k, opacity, mips: false, video_start: None }.into()
    }

    fn layer(&self, i: usize, l: &LayerP, t: f32) -> Option<Node> {
        let [in_at, in_for, out_at, out_for] = l.show;
        let a_in = ease_out_cubic(progress(t, in_at, in_for));
        let a_out = ease_in_out_cubic(progress(t, out_at, out_for));
        let a = a_in * (1.0 - a_out);
        if a <= 0.002 {
            return None;
        }
        let id = format!("layer{i}");
        let mut pose = self.pose(l, t);
        pose.y += l.rise * (1.0 - a_in) - l.rise * a_out;
        let idx = l.frames.iter().rposition(|f| f.at <= t).unwrap_or(0);
        let k = pose.k();
        let ox = pose.x - pose.crop[0] * k;
        let oy = pose.y - pose.crop[1] * k;
        let f = &l.frames[idx];
        let fade = if idx > 0 && f.fade > 0.0 { ease_out_cubic(progress(t, f.at, f.fade)) } else { 1.0 };
        let mut kids = Vec::new();
        if fade < 1.0 {
            kids.push(self.image(&format!("{id}.prev"), &l.frames[idx - 1].media, ox, oy, k, 1.0));
        }
        kids.push(self.image(&format!("{id}.frame"), &f.media, ox, oy, k, fade));
        for (j, pop) in l.pops.iter().enumerate() {
            let q = t - pop.at;
            if !(0.0..POP_FOR).contains(&q) {
                continue;
            }
            let r = pose.map(pop.rect);
            let e = ease_out_cubic(q / POP_FOR);
            let s = 1.0 + 0.07 * (1.0 - e);
            let pa = smoothstep(q / 0.07);
            let (cxr, cyr) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            let img = self.image(&format!("{id}.pop{j}"), &pop.media, ox, oy, k, 1.0);
            let clipped = Node::group(vec![img]).clip(Clip { x: r[0], y: r[1], w: r[2], h: r[3], rx: 4.0 });
            kids.push(clipped.transform(Affine::scale_about(s, s, cxr, cyr)).opacity(pa).node());
        }
        Some(Node::group(kids).clip(Clip { x: pose.x, y: pose.y, w: pose.w, h: pose.h(), rx: 12.0 }).opacity(a).node())
    }

    // ---- pointer --------------------------------------------------------------

    fn pointer_nodes(&self, t: f32) -> Vec<Node> {
        self.p.pointers.iter().enumerate().flat_map(|(i, pp)| self.pointer_at(i, pp, t)).collect()
    }

    fn pointer_at(&self, idx: usize, pp: &PointerP, t: f32) -> Vec<Node> {
        let a = smoothstep(progress(t, pp.at, 0.2)) * (1.0 - smoothstep(progress(t, pp.out, 0.25)));
        if a <= 0.002 {
            return vec![];
        }
        let mut pos = (pp.from[0], pp.from[1]);
        let mut last_press = f32::NEG_INFINITY;
        for s in &pp.stops {
            let m = ease_in_out_cubic(progress(t, s.at - s.r#move, s.r#move));
            if m <= 0.0 {
                break;
            }
            let arc = (m * std::f32::consts::PI).sin() * 0.12 * ((s.x - pos.0).abs() + (s.y - pos.1).abs()).min(400.0);
            pos = (lerp(pos.0, s.x, m), lerp(pos.1, s.y, m) - arc);
            if s.click && t >= s.at {
                last_press = s.at;
            }
        }
        self.pointer(&format!("pointer{idx}"), pos.0, pos.1, t - last_press, a)
    }

    /// The pointer at (x, y) (its tip), `q` seconds after its last press: it
    /// dips, and a thin ring opens from the tip and fades (the click pulse).
    fn pointer(&self, id: &str, x: f32, y: f32, q: f32, a: f32) -> Vec<Node> {
        let press = if (0.0..0.24).contains(&q) { (q / 0.24 * std::f32::consts::PI).sin() } else { 0.0 };
        let s = 1.0 - 0.16 * press;
        let mut v = Vec::new();
        if (0.0..0.45).contains(&q) {
            let r = 14.0 + 46.0 * ease_out_cubic(q / 0.45);
            let ra = 0.6 * (1.0 - q / 0.45);
            v.push(RectNode::new(format!("{id}.ring"), Role::Centerpiece, x - r, y - r, 2.0 * r, 2.0 * r).stroke(Stroke::solid(self.c.ink, 3.0)).rx(r).opacity(ra).into());
        }
        let mut pb = PathBuilder::new();
        let k = 1.5;
        let pts = [(0.0, 0.0), (0.0, 25.0), (6.0, 19.5), (10.0, 28.5), (14.0, 26.8), (10.2, 18.0), (18.0, 18.0)];
        pb.move_to(pts[0].0 * k, pts[0].1 * k);
        for (px, py) in &pts[1..] {
            pb.line_to(px * k, py * k);
        }
        pb.close();
        let mut path = pb.build(format!("{id}.arrow"), Role::Centerpiece);
        path.fill = Some(self.c.ink);
        path.stroke = Some(Stroke::solid(self.c.canvas, 2.5));
        path.opacity = 1.0;
        v.push(Node::group(vec![path.into()]).transform(Affine::translate(x, y).then(Affine::scale(s, s))).node());
        vec![Node::group(v).opacity(a).node()]
    }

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
        self.p.pointers.iter().flat_map(|p| &p.stops).filter(|s| s.click).map(|s| s.at).collect()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = Vec::new();
        for (i, l) in self.p.layers.iter().enumerate() {
            if let Some(n) = self.layer(i, l, t) {
                v.push(n);
            }
        }
        v.extend(self.marks_nodes(cx.fonts, t));
        v.extend(self.rows_nodes(cx.fonts, t));
        v.extend(self.pointer_nodes(t));
        v
    }
}
