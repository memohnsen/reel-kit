//! # clean-tiles-snap
//!
//! A count that changes when a complex changes, told as two stacks of tiles.
//! Real capture layers (a spreadsheet, then the app) step through real frames
//! under an eased camera while pointers click into the cells they edit. Below
//! the app capture, never on it, the kit draws an editorial tally: one stack
//! of flat, plate-like tiles per lift (cleans, jerks), each stack split into
//! its rounds by a gap, its total riding on top. When the real cell shows the
//! new prescription, one blue tile per round leaves the edited cell, comes
//! toward the viewer and presses into a gap that opens in its round (the tiles
//! above lift on a spring and settle), squashing as it lands. The other stack
//! never moves. The total then snaps from the old value to the new one in blue.
//!
//! Every pixel of the app is a capture. The kit draws only the pointers, the
//! tiles and the tally text, all in token colours.
//!
//! When to use: "one edit changes a per-lift count", where the count is plain
//! arithmetic on the prescription, shown as editorial maths and not as app UI.
//!
//! ## How to remix
//! - `layers`: capture layers, drawn in order. Each has `frames: [{at, media,
//!   fade?}]`, `keys: [{at, dur, x, y, w, crop}]` (the first key sets every
//!   field; later keys ease the fields they name; `crop` is the camera in
//!   capture pixels and the height follows its aspect), `show: [inAt, inFor,
//!   outAt, outFor]`, `rise` and `pops: [{at, media, rect}]`.
//! - `pointers`: `[{at, out, from, stops: [{x, y, at, move, click}]}]`: each
//!   fades in at `at` at `from`, travels to each stop over `move` seconds,
//!   arriving at `at` (and presses there when `click`), and fades out at `out`.
//! - `tally`: `{at, bottom, stacks: [{x, label, perRound, total}], grows,
//!   rounds, tileW, tileH, gap, roundGap, snaps: [{at, from, flight}], after,
//!   resultAt}`: stack `grows` gains one tile per round, in order, one per
//!   `snaps` entry; `total` is each stack's starting total and `after` the
//!   growing stack's new total.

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
    id: "clean-tiles-snap",
    brands: &[BrandId::Atlas],
    summary: "clean-tiles-snap: a real cell edit, then one blue tile per round leaves the edited cell and presses into a gap that opens in its round of an editorial per-lift stack; that total steps up, the other stack never moves",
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
fn d_flight() -> f32 {
    0.46
}
fn d_tile_w() -> f32 {
    300.0
}
fn d_tile_h() -> f32 {
    72.0
}
fn d_gap() -> f32 {
    10.0
}
fn d_round_gap() -> f32 {
    34.0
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
struct Snap {
    at: f32,
    from: [f32; 2],
    #[serde(default = "d_flight")]
    flight: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StackP {
    x: f32,
    label: String,
    per_round: usize,
    total: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TallyP {
    at: f32,
    bottom: f32,
    stacks: Vec<StackP>,
    grows: usize,
    rounds: usize,
    #[serde(default = "d_tile_w")]
    tile_w: f32,
    #[serde(default = "d_tile_h")]
    tile_h: f32,
    #[serde(default = "d_gap")]
    gap: f32,
    #[serde(default = "d_round_gap")]
    round_gap: f32,
    snaps: Vec<Snap>,
    after: u32,
    result_at: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    layers: Vec<LayerP>,
    #[serde(default)]
    pointers: Vec<PointerP>,
    tally: TallyP,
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
    border_strong: Rgb,
    canvas: Rgb,
}

#[derive(Debug)]
pub struct CleanTilesSnap {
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
    let t = &p.tally;
    if t.grows >= t.stacks.len() || t.snaps.len() != t.rounds {
        bail!("tally: `grows` must name a stack, and there must be one snap per round");
    }
    for st in &t.stacks {
        if st.total as usize != st.per_round * t.rounds {
            bail!("tally: stack {} total {} is not {} rounds x {}", st.label, st.total, t.rounds, st.per_round);
        }
    }
    if t.after as usize != (t.stacks[t.grows].per_round + 1) * t.rounds {
        bail!("tally: after must be rounds x (perRound + 1)");
    }
    let c = &cx.tokens.colors;
    let me = CleanTilesSnap {
        media,
        c: Colors { ink: c.ink, accent: c.accent, secondary: c.secondary, border_strong: c.border_strong, canvas: c.canvas },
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
    let tp = &me.p.tally;
    let late = tp.result_at + 5.0;
    for (s, st) in tp.stacks.iter().enumerate() {
        let top = me.stack_top(s, late) - 30.0 - 100.0;
        if st.x < 0.0 || st.x + tp.tile_w.max(330.0) > SAFE_RIGHT || top < SAFE_TOP || tp.bottom + 70.0 > SAFE_BOTTOM {
            bail!("tally stack {} leaves the safe area (top {top:.0})", st.label);
        }
    }
    Ok(Box::new(me))
}

impl CleanTilesSnap {
    fn pose(&self, l: &LayerP, t: f32) -> Pose {
        let k0 = &l.keys[0];
        let mut cur = Pose { x: k0.x.unwrap_or(0.0), y: k0.y.unwrap_or(0.0), w: k0.w.unwrap_or(1.0), crop: k0.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]) };
        for k in &l.keys[1..] {
            let e = ease_in_out_cubic(progress(t, k.at, k.dur));
            if e <= 0.0 {
                break;
            }
            let crop = k.crop.unwrap_or(cur.crop);
            cur = Pose {
                x: lerp(cur.x, k.x.unwrap_or(cur.x), e),
                y: lerp(cur.y, k.y.unwrap_or(cur.y), e),
                w: lerp(cur.w, k.w.unwrap_or(cur.w), e),
                crop: [lerp(cur.crop[0], crop[0], e), lerp(cur.crop[1], crop[1], e), lerp(cur.crop[2], crop[2], e), lerp(cur.crop[3], crop[3], e)],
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

    // ---- tally ----------------------------------------------------------------

    /// How far the inserted tile of round `r` has opened its gap (0..1, springy).
    fn opened(&self, r: usize, t: f32) -> f32 {
        let sn = &self.p.tally.snaps[r];
        spring_pop(t - (sn.at + sn.flight * 0.45), 13.0, 0.72)
    }

    /// Bottom y of tile `i` of round `r` in stack `s` at time t.
    fn tile_y(&self, s: usize, r: usize, i: usize, t: f32) -> f32 {
        let tp = &self.p.tally;
        let step = tp.tile_h + tp.gap;
        let mut y = tp.bottom;
        for rr in 0..r {
            let n = tp.stacks[s].per_round as f32 + if s == tp.grows { self.opened(rr, t) } else { 0.0 };
            y -= n * step - tp.gap + tp.round_gap;
        }
        y - i as f32 * step
    }

    fn stack_top(&self, s: usize, t: f32) -> f32 {
        let tp = &self.p.tally;
        let step = tp.tile_h + tp.gap;
        let last = tp.rounds - 1;
        let n = tp.stacks[s].per_round as f32 + if s == tp.grows { self.opened(last, t) } else { 0.0 };
        self.tile_y(s, last, 0, t) - (n * step - tp.gap)
    }

    fn slab(&self, id: &str, x: f32, y_bottom: f32, kind: u8, xf: Affine, a: f32) -> Node {
        let tp = &self.p.tally;
        let (fill, stroke): (Rgb, Option<(Rgb, f32)>) = match kind {
            0 => (self.c.ink, None),
            1 => (self.c.accent, None),
            _ => (self.c.border_strong, None),
        };
        let mut r = RectNode::new(format!("{id}.slab"), Role::Centerpiece, x, y_bottom - tp.tile_h, tp.tile_w, tp.tile_h).fill(fill).rx(tp.tile_h * 0.22);
        if let Some((c, w)) = stroke {
            r = r.stroke(Stroke::solid(c, w));
        }
        Node::group(vec![r.into()]).transform(xf).opacity(a).node()
    }

    fn tally_nodes(&self, fonts: &FontBook, t: f32) -> Vec<Node> {
        let tp = &self.p.tally;
        let mut v = Vec::new();
        for (s, st) in tp.stacks.iter().enumerate() {
            let a = ease_out_cubic(progress(t, tp.at + s as f32 * 0.12, 0.5));
            if a <= 0.002 {
                continue;
            }
            let rise = 40.0 * (1.0 - a);
            for r in 0..tp.rounds {
                for i in 0..st.per_round {
                    let y = self.tile_y(s, r, i, t) + rise;
                    let kind = if s == tp.grows { 0 } else { 2 };
                    v.push(self.slab(&format!("tally.s{s}.r{r}.t{i}"), st.x, y, kind, Affine::IDENTITY, a));
                }
            }
            v.extend(self.stack_text(fonts, s, t, a, rise));
        }
        for r in 0..tp.rounds {
            if let Some(n) = self.flying(r, t) {
                v.push(n);
            }
        }
        v
    }

    /// Round `r`'s new tile: leaves the edited cell small, swells toward the
    /// viewer on the way down, then presses into its opened gap and squashes.
    fn flying(&self, r: usize, t: f32) -> Option<Node> {
        let tp = &self.p.tally;
        let sn = &tp.snaps[r];
        if t < sn.at {
            return None;
        }
        let s = tp.grows;
        let st = &tp.stacks[s];
        let (w, h) = (tp.tile_w, tp.tile_h);
        // its slot: the top of round r's tiles once the gap is open
        let slot_bottom = self.tile_y(s, r, st.per_round, t);
        let (tx, ty) = (st.x + w / 2.0, slot_bottom - h / 2.0);
        let m = ease_in_out_cubic(progress(t, sn.at, sn.flight));
        let (fx, fy) = (sn.from[0], sn.from[1]);
        let (qx, qy) = ((fx + tx) / 2.0 + 120.0, fy + (ty - fy) * 0.35);
        let u = 1.0 - m;
        let x = u * u * fx + 2.0 * u * m * qx + m * m * tx;
        let y = u * u * fy + 2.0 * u * m * qy + m * m * ty;
        // small at the cell, larger than life mid-flight (closer to the viewer), then 1
        let scale = lerp(0.18, 1.0, ease_out_cubic(m)) + 0.22 * (m * std::f32::consts::PI).sin();
        let q = t - (sn.at + sn.flight);
        let (sx, sy) = if q > 0.0 {
            let k = 0.18 * (-q * 11.0).exp() * (q * 32.0).cos();
            (1.0 + k * 0.5, 1.0 - k)
        } else {
            (1.0, 1.0)
        };
        let a = smoothstep(progress(t, sn.at, 0.08));
        let xf = Affine::translate(x, y).then(Affine::scale(scale * sx, scale * sy)).then(Affine::translate(-tx, -ty));
        Some(self.slab(&format!("tally.r{r}.new"), st.x, ty + h / 2.0, 1, xf, a))
    }

    /// The stack's label below it and its total riding on top.
    fn stack_text(&self, fonts: &FontBook, s: usize, t: f32, a: f32, rise: f32) -> Vec<Node> {
        let tp = &self.p.tally;
        let st = &tp.stacks[s];
        let cap_l = fonts.vmetrics(self.label_weight).cap;
        let mut v: Vec<Node> = Vec::new();
        let lab = text(fonts, format!("tally.s{s}.label"), Role::Centerpiece, st.x, tp.bottom + 26.0 + 32.0 * cap_l, &st.label,
            TextStyle { size: 32.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: self.c.secondary }, Anchor::Start);
        v.push(lab.opacity(a).into());
        let base = self.stack_top(s, t) - 30.0 + rise;
        let big = |id: String, x: f32, s_: &str, fill: Rgb, size: f32| tabular_text(fonts, id, Role::Centerpiece, x, base, s_, TextStyle { size, weight: self.display_weight, letter_spacing_em: -0.012, fill }, Anchor::Start);
        if s != tp.grows || t < tp.result_at {
            v.push(big(format!("tally.s{s}.total"), st.x, &st.total.to_string(), self.c.ink, 120.0).opacity(a).into());
            return v;
        }
        // the result: the old total steps back in grey, an arrow and the new total snap in
        let k = spring_pop(t - tp.result_at, 15.0, 0.78);
        let ra = smoothstep(progress(t, tp.result_at, 0.12));
        let old = big(format!("tally.s{s}.before"), st.x, &st.total.to_string(), self.c.secondary, lerp(120.0, 84.0, k.min(1.0)));
        let ow = old.width;
        v.push(old.opacity(a).into());
        let x_arrow = st.x + ow + 18.0;
        let mut arrow = text(fonts, format!("tally.s{s}.arrow"), Role::Centerpiece, x_arrow, base, "\u{2192}", TextStyle { size: 64.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: self.c.secondary }, Anchor::Start);
        let aw = arrow.width;
        arrow.x -= 24.0 * (1.0 - k);
        v.push(arrow.opacity(ra * a).into());
        let after = big(format!("tally.s{s}.after"), x_arrow + aw + 18.0, &tp.after.to_string(), self.c.accent, 120.0);
        let b = after.bounds();
        let sc = lerp(0.55, 1.0, k);
        v.push(Node::group(vec![after.into()]).transform(Affine::scale_about(sc, sc, b[0], b[3])).opacity(ra * a).node());
        v
    }
}

impl Centerpiece for CleanTilesSnap {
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
        v.extend(self.tally_nodes(cx.fonts, t));
        v.extend(self.pointer_nodes(t));
        v
    }
}
