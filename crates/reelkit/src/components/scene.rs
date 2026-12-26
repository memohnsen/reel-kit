//! A scene of real screens: capture layers under a camera, in a phone or watch frame if
//! asked, pieces that arrive one by one, dims, rings and a pointer that clicks. A
//! centerpiece takes [`SceneP`] in its params, draws [`Scene::nodes`] and adds its own
//! hero move. `reel new-centerpiece <id> --screens` writes one.
//!
//! ## Params (every centerpiece with a scene takes these)
//! - `layers`: drawn in order. Each has:
//!   - `frames: [{at, media, fade?}]`: which real frame shows from when, cut or crossfaded.
//!   - `keys: [{at, dur, x, y, w, crop, opacity?}]`: the camera. The first key sets where
//!     the layer sits (`x`, `y`, `w`) and what it shows (`crop`, capture pixels); later
//!     keys ease the fields they name. The height follows the crop.
//!   - `show?: [inAt, inFor, outAt, outFor]` (default: always on) and `rise?`.
//!   - `device?: {bezel, screen, radius}`: draw the layer in this phone or watch. `x`, `y`,
//!     `w` then place the whole device, and `crop` must have the shape of `screen` (the
//!     opening `[x, y, w, h]` in bezel pixels; `radius` rounds its corners). Moving the
//!     crop scrolls the screen inside the frame.
//!   - `pieces: [{media, rect, at, dur?, enter, until?}]`: a region of another real frame
//!     that lands over the layer (`pop`, `grow` from its bottom edge, `drop`, `slide` from
//!     the right, `wipe` left to right, `fade`). Photograph the screen with those elements
//!     hidden for the layer's frame, so nothing is painted over.
//!   - `pops: [{at, media, rect}]`: a region that settles with a small bump as the layer
//!     switches to the frame that holds it.
//!   - `dims: [{at, until, amount?, keep: [rect]}]`: everything but `keep` falls back.
//!   - `rings: [{at, until, rect, pad?}]`: an accent outline around a region.
//! - `pointers`: `[{at, out, layer?, from, stops: [{x, y, at, move?, click?}]}]`: fades in at
//!   `from`, reaches each stop at its `at` after moving for `move` seconds, and presses
//!   there when `click`. With `layer`, positions are that layer's capture pixels, so the
//!   pointer stays on its target while the camera moves; without, canvas pixels.
//!
//! Every pixel of the app is a capture. The kit draws only the pointer, the rings, the
//! border and the dimming, in token colours.

use crate::affine::Affine;
use crate::centerpieces::BuildCx;
use crate::color::Rgb;
use crate::components::capture::Shot;
use crate::components::device::Device;
use crate::components::pointer::{Pointer, glide};
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Clip, GroupNode, Node, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep, spring_pop};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

const FOREVER: f32 = 1e6;
const POP_FOR: f32 = 0.38;

fn d_show() -> [f32; 4] {
    [0.0, 0.0, FOREVER, 0.0]
}
fn d_rise() -> f32 {
    36.0
}
fn d_move() -> f32 {
    0.5
}
fn d_piece() -> f32 {
    0.42
}
fn d_dim() -> f32 {
    0.72
}
fn d_pad() -> f32 {
    8.0
}
fn d_forever() -> f32 {
    FOREVER
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FrameP {
    #[serde(default)]
    at: f32,
    media: String,
    #[serde(default)]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Key {
    #[serde(default)]
    at: f32,
    #[serde(default)]
    dur: f32,
    x: Option<f32>,
    y: Option<f32>,
    w: Option<f32>,
    crop: Option<[f32; 4]>,
    opacity: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeviceP {
    bezel: String,
    screen: [f32; 4],
    radius: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Enter {
    Pop,
    Grow,
    Drop,
    Slide,
    Wipe,
    Fade,
    /// What `pops` do: a small bump down onto a frame that already shows the region.
    #[serde(skip)]
    Settle,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PieceP {
    media: String,
    rect: [f32; 4],
    at: f32,
    #[serde(default = "d_piece")]
    dur: f32,
    enter: Enter,
    #[serde(default = "d_forever")]
    until: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PopP {
    at: f32,
    media: String,
    rect: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DimP {
    at: f32,
    until: f32,
    #[serde(default = "d_dim")]
    amount: f32,
    keep: Vec<[f32; 4]>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RingP {
    at: f32,
    until: f32,
    rect: [f32; 4],
    #[serde(default = "d_pad")]
    pad: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerP {
    frames: Vec<FrameP>,
    keys: Vec<Key>,
    #[serde(default = "d_show")]
    show: [f32; 4],
    #[serde(default = "d_rise")]
    rise: f32,
    device: Option<DeviceP>,
    #[serde(default)]
    pieces: Vec<PieceP>,
    #[serde(default)]
    pops: Vec<PopP>,
    #[serde(default)]
    dims: Vec<DimP>,
    #[serde(default)]
    rings: Vec<RingP>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PointerP {
    at: f32,
    out: f32,
    layer: Option<usize>,
    from: [f32; 2],
    stops: Vec<Stop>,
}

/// A hero move: `rects` of `media` land on `layer` one after another.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeroP {
    layer: usize,
    media: String,
    at: f32,
    stagger: f32,
    #[serde(default = "d_piece")]
    dur: f32,
    rects: Vec<[f32; 4]>,
    #[serde(default = "d_forever")]
    until: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneP {
    layers: Vec<LayerP>,
    #[serde(default)]
    pointers: Vec<PointerP>,
}

/// Where a layer's capture sits on the canvas and which part of it shows.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Capture pixels [x, y, w, h].
    pub crop: [f32; 4],
    pub opacity: f32,
}

impl Pose {
    /// Canvas px per capture px.
    pub fn k(&self) -> f32 {
        self.w / self.crop[2]
    }
    pub fn h(&self) -> f32 {
        self.crop[3] * self.k()
    }
    /// Capture pixels to canvas.
    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + (x - self.crop[0]) * self.k(), self.y + (y - self.crop[1]) * self.k())
    }
    pub fn map(&self, r: [f32; 4]) -> [f32; 4] {
        let (x, y) = self.point(r[0], r[1]);
        [x, y, r[2] * self.k(), r[3] * self.k()]
    }
}

/// One capture layer, usable on its own by a centerpiece that stacks layers itself.
#[derive(Debug)]
pub struct Layer {
    id: String,
    p: LayerP,
    shots: BTreeMap<String, Shot>,
    device: Option<Device>,
    canvas: Rgb,
    accent: Rgb,
    /// Corner radius and hairline of a layer without a device.
    pub radius: f32,
    pub border: Option<Rgb>,
}

impl Layer {
    pub fn build(id: impl Into<String>, mut p: LayerP, cx: &BuildCx) -> Result<Layer> {
        let id = id.into();
        let Some(first) = p.keys.first() else { bail!("{id} needs keys") };
        if p.frames.is_empty() {
            bail!("{id} needs frames");
        }
        if first.x.is_none() || first.y.is_none() || first.w.is_none() || first.crop.is_none() {
            bail!("{id}: the first key must set x, y, w and crop");
        }
        if p.keys.windows(2).any(|w| w[1].at < w[0].at + w[0].dur - 1e-3) || p.frames.windows(2).any(|w| w[1].at < w[0].at) {
            bail!("{id}: keys and frames must be in time order and must not overlap");
        }
        let pops = std::mem::take(&mut p.pops);
        p.pieces.extend(pops.into_iter().map(|o| PieceP { media: o.media, rect: o.rect, at: o.at, dur: POP_FOR, enter: Enter::Settle, until: o.at + POP_FOR }));
        let device = match &p.device {
            Some(d) => {
                let shape = d.screen[3] / d.screen[2];
                if let Some(c) = p.keys.iter().filter_map(|k| k.crop).find(|c| (c[3] / c[2] / shape - 1.0).abs() > 0.01) {
                    bail!("{id}: crop {c:?} does not have the shape of the device's screen; {:.0} px wide needs {:.0} px high", c[2], c[2] * shape);
                }
                Some(Device::framed(cx, &d.bezel, d.screen, d.radius)?)
            }
            None => None,
        };
        let mut shots = BTreeMap::new();
        for r in p.frames.iter().map(|f| &f.media).chain(p.pieces.iter().map(|p| &p.media)) {
            if !shots.contains_key(r) {
                shots.insert(r.clone(), Shot::load(cx, r)?);
            }
        }
        let c = &cx.tokens.colors;
        Ok(Layer { id, p, shots, device, canvas: c.canvas, accent: c.accent, radius: 14.0, border: Some(c.border) })
    }

    /// Refuse a layer that comes to rest outside the safe area.
    pub fn check_safe(&self) -> Result<()> {
        for key in &self.p.keys {
            let t = key.at + key.dur;
            let pose = self.pose(t);
            let [x, y, w, h] = self.outline(&pose);
            if pose.opacity > 0.01 && (y < SAFE_TOP || y + h > SAFE_BOTTOM + 0.5 || x < 0.0 || x + w > SAFE_RIGHT + 0.5) {
                bail!("{} at {t:.2}s [{x:.0}, {y:.0}, {:.0}, {:.0}] leaves the safe area", self.id, x + w, y + h);
            }
        }
        Ok(())
    }

    /// The camera at `t`. The crop's width moves in log space and its centre follows, so a zoom feels even.
    pub fn pose(&self, t: f32) -> Pose {
        let k0 = &self.p.keys[0];
        let mut cur = Pose { x: k0.x.unwrap_or(0.0), y: k0.y.unwrap_or(0.0), w: k0.w.unwrap_or(1.0), crop: k0.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]), opacity: k0.opacity.unwrap_or(1.0) };
        for k in &self.p.keys[1..] {
            let e = ease_in_out_cubic(progress(t, k.at, k.dur));
            if e <= 0.0 {
                break;
            }
            let to = k.crop.unwrap_or(cur.crop);
            let (w0, w1) = (cur.crop[2], to[2]);
            let w = (w0.ln() + (w1.ln() - w0.ln()) * e).exp();
            let z = if (w1 - w0).abs() > 1e-3 { (w - w0) / (w1 - w0) } else { e };
            let h = w * lerp(cur.crop[3] / w0, to[3] / w1, z);
            let mid = |i: usize| lerp(cur.crop[i] + cur.crop[i + 2] / 2.0, to[i] + to[i + 2] / 2.0, z);
            cur = Pose {
                x: lerp(cur.x, k.x.unwrap_or(cur.x), e),
                y: lerp(cur.y, k.y.unwrap_or(cur.y), e),
                w: lerp(cur.w, k.w.unwrap_or(cur.w), e),
                crop: [mid(0) - w / 2.0, mid(1) - h / 2.0, w, h],
                opacity: lerp(cur.opacity, k.opacity.unwrap_or(cur.opacity), e),
            };
        }
        // the keys place the whole device; the capture sits in its opening
        if let Some(d) = &self.device {
            [cur.x, cur.y, cur.w, _] = d.screen_at(cur.x, cur.y, cur.w / d.frame[0]);
        }
        cur
    }

    /// Everything the layer covers, bezel included.
    fn outline(&self, pose: &Pose) -> [f32; 4] {
        match &self.device {
            Some(d) => {
                let b = pose.w / d.screen[2];
                [pose.x - d.screen[0] * b, pose.y - d.screen[1] * b, d.frame[0] * b, d.frame[1] * b]
            }
            None => [pose.x, pose.y, pose.w, pose.h()],
        }
    }

    pub fn node(&self, t: f32) -> Option<Node> {
        let l = &self.p;
        let id = &self.id;
        let [in_at, in_for, out_at, out_for] = l.show;
        let a_in = ease_out_cubic(progress(t, in_at, in_for));
        let a_out = ease_in_out_cubic(progress(t, out_at, out_for));
        let mut pose = self.pose(t);
        let a = a_in * (1.0 - a_out) * pose.opacity;
        if a <= 0.002 {
            return None;
        }
        let [_, y, _, h] = self.outline(&pose);
        // it rises into place, but never from inside the bottom safe zone
        pose.y += l.rise.min(SAFE_BOTTOM - y - h).max(0.0) * (1.0 - a_in) - l.rise * a_out;
        let (ox, oy) = pose.point(0.0, 0.0);
        let now = l.frames.iter().rposition(|f| f.at <= t).unwrap_or(0);
        let frame = &l.frames[now];
        let fade = if now > 0 && frame.fade > 0.0 { ease_out_cubic(progress(t, frame.at, frame.fade)) } else { 1.0 };
        let mut kids = Vec::new();
        if fade < 1.0 {
            kids.push(self.shots[&l.frames[now - 1].media].at(&format!("{id}.prev"), ox, oy, pose.k(), 1.0));
        }
        kids.push(self.shots[&frame.media].at(&format!("{id}.frame"), ox, oy, pose.k(), fade));
        kids.extend(l.pieces.iter().enumerate().filter(|(_, p)| t >= p.at && t < p.until).map(|(j, p)| self.piece(format!("{id}.piece{j}"), p, &pose, t)));
        let lit = kids.clone();
        for (j, d) in l.dims.iter().enumerate() {
            let e = smoothstep(progress(t, d.at, 0.35)) * (1.0 - smoothstep(progress(t, d.until, 0.3)));
            if e <= 0.002 {
                continue;
            }
            kids.push(RectNode::new(format!("{id}.dim{j}"), Role::Centerpiece, pose.x, pose.y, pose.w, pose.h()).fill(self.canvas).opacity(d.amount * e).into());
            // the kept regions are the layer again, pieces included, on top of the dim
            kids.extend(d.keep.iter().enumerate().map(|(k, r)| {
                let [x, y, w, h] = pose.map(*r);
                Node::group(lit.clone()).clip(Clip { x, y, w, h, rx: 0.0 }).node().with_suffix(&format!(".keep{j}.{k}"))
            }));
        }
        let clip = |rx: f32| Clip { x: pose.x, y: pose.y, w: pose.w, h: pose.h(), rx };
        let mut panel = Vec::new();
        match &self.device {
            Some(d) => {
                let b = pose.w / d.screen[2];
                let [x, y, ..] = self.outline(&pose);
                panel.push(Node::group(kids).clip(clip(d.radius * b)).node());
                panel.extend(d.bezel_node(&format!("{id}.bezel"), x, y, b));
            }
            None => {
                panel.push(Node::group(kids).clip(clip(self.radius)).node());
                if let Some(c) = self.border {
                    panel.push(RectNode::new(format!("{id}.border"), Role::Centerpiece, pose.x, pose.y, pose.w, pose.h()).stroke(Stroke::solid(c, 2.0)).rx(self.radius).into());
                }
            }
        }
        for (j, r) in l.rings.iter().enumerate() {
            let e = ease_out_cubic(progress(t, r.at, 0.3)) * (1.0 - smoothstep(progress(t, r.until, 0.25)));
            if e <= 0.002 {
                continue;
            }
            let m = pose.map(r.rect);
            let pad = r.pad + 14.0 * (1.0 - e);
            panel.push(RectNode::new(format!("{id}.ring{j}"), Role::Centerpiece, m[0] - pad, m[1] - pad, m[2] + 2.0 * pad, m[3] + 2.0 * pad).stroke(Stroke::solid(self.accent, 5.0)).rx(10.0).opacity(e).into());
        }
        Some(Node::group(panel).opacity(a).node())
    }

    fn piece(&self, id: String, p: &PieceP, pose: &Pose, t: f32) -> Node {
        let r = pose.map(p.rect);
        let (ox, oy) = pose.point(0.0, 0.0);
        let cut = |[x, y, w, h]: [f32; 4], rx: f32| -> GroupNode { Node::group(vec![self.shots[&p.media].at(&id, ox, oy, pose.k(), 1.0)]).clip(Clip { x, y, w, h, rx }) };
        let about = |s: f32| Affine::scale_about(s, s, r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let e = ease_out_cubic(progress(t, p.at, p.dur));
        let seen = smoothstep(progress(t, p.at, p.dur * 0.4));
        // the springs are tuned at the default duration and stretch with it
        let speed = d_piece() / p.dur;
        match p.enter {
            Enter::Pop => cut(r, 0.0).transform(about(0.72 + 0.28 * spring_pop(t - p.at, 15.0 * speed, 0.62))).opacity(seen),
            Enter::Grow => cut([r[0], r[1] + r[3] * (1.0 - e), r[2], r[3] * e], 0.0),
            Enter::Drop => cut(r, 0.0).transform(Affine::translate(0.0, -(r[3] * 0.3).min(90.0) * (1.0 - spring_pop(t - p.at, 13.0 * speed, 0.7)))).opacity(seen),
            Enter::Slide => cut(r, 0.0).transform(Affine::translate(120.0 * (1.0 - e), 0.0)).opacity(seen),
            Enter::Wipe => cut([r[0], r[1], r[2] * e, r[3]], 0.0),
            Enter::Fade => cut(r, 0.0).opacity(e),
            Enter::Settle => cut(r, 4.0).transform(about(1.0 + 0.07 * (1.0 - e))).opacity(smoothstep(progress(t, p.at, 0.07))),
        }
        .node()
    }
}

#[derive(Debug)]
pub struct Scene {
    pub layers: Vec<Layer>,
    pointers: Vec<PointerP>,
    pub pointer: Pointer,
}

impl Scene {
    /// `hero` adds the centerpiece's own move: its regions land on one layer in turn.
    pub fn build(mut p: SceneP, hero: Option<(HeroP, Enter)>, cx: &BuildCx) -> Result<Scene> {
        if let Some((h, enter)) = hero {
            let Some(layer) = p.layers.get_mut(h.layer) else { bail!("the hero names layer {}, which does not exist", h.layer) };
            layer.pieces.extend(h.rects.iter().enumerate().map(|(i, rect)| PieceP { media: h.media.clone(), rect: *rect, at: h.at + i as f32 * h.stagger, dur: h.dur, enter, until: h.until }));
        }
        let layers = p.layers.into_iter().enumerate().map(|(i, l)| Layer::build(format!("layer{i}"), l, cx)).collect::<Result<Vec<_>>>()?;
        for l in &layers {
            l.check_safe()?;
        }
        if let Some(i) = p.pointers.iter().filter_map(|pt| pt.layer).find(|i| *i >= layers.len()) {
            bail!("a pointer names layer {i}, which does not exist");
        }
        Ok(Scene { layers, pointers: p.pointers, pointer: Pointer::new(cx.tokens) })
    }

    /// When the pointers press, for `Centerpiece::clicks`.
    pub fn clicks(&self) -> Vec<f32> {
        self.pointers.iter().flat_map(|p| &p.stops).filter(|s| s.click).map(|s| s.at).collect()
    }

    pub fn nodes(&self, t: f32) -> Vec<Node> {
        let mut v = self.layer_nodes(t);
        v.extend(self.pointer_nodes(t));
        v
    }

    /// The layers alone, for a centerpiece that draws between them and the pointer.
    pub fn layer_nodes(&self, t: f32) -> Vec<Node> {
        self.layers.iter().filter_map(|l| l.node(t)).collect()
    }

    pub fn pointer_nodes(&self, t: f32) -> Vec<Node> {
        self.pointers.iter().enumerate().filter_map(|(i, pt)| self.pointer_node(i, pt, t)).collect()
    }

    fn pointer_node(&self, i: usize, pt: &PointerP, t: f32) -> Option<Node> {
        let a = smoothstep(progress(t, pt.at, 0.2)) * (1.0 - smoothstep(progress(t, pt.out, 0.25)));
        let pose = pt.layer.map(|l| self.layers[l].pose(t));
        let place = |x: f32, y: f32| pose.map_or((x, y), |p| p.point(x, y));
        let mut tip = place(pt.from[0], pt.from[1]);
        for s in &pt.stops {
            let m = ease_in_out_cubic(progress(t, s.at - s.r#move, s.r#move));
            if m <= 0.0 {
                break;
            }
            let to = place(s.x, s.y);
            tip = glide(tip, to, m, 0.12 * ((to.0 - tip.0).abs() + (to.1 - tip.1).abs()).min(400.0));
        }
        let presses: Vec<f32> = pt.stops.iter().filter(|s| s.click).map(|s| s.at).collect();
        self.pointer.node(&format!("pointer{i}"), tip, t, &presses, &[], a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brand::{BrandId, Tokens};
    use crate::display::ImageNode;
    use crate::media::MediaIndex;
    use crate::text::FontBook;
    use serde_json::{Value, json};
    use std::path::Path;

    const CONSOLE: &str = "captures/tempo-rest-drop/console-before.png";
    const AFTER: &str = "captures/tempo-rest-drop/console-after.png";
    const PHONE: &str = "captures/tempo-rest-drop/phone-before.png";
    const BEZEL: &str = "captures/tempo-rest-drop/bezel-standin.png";

    fn scene(params: Value) -> Result<Scene> {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let tokens = Tokens::load(&kit, BrandId::Atlas)?;
        let spec = serde_json::from_value(json!({ "brand": "atlas", "slug": "t", "centerpiece": "cell-breakdown", "params": params, "hook": [] }))?;
        let media = MediaIndex::resolve(&kit, &kit.join("specs"), &spec, &tokens)?;
        let fonts = FontBook::load(&tokens)?;
        let cx = BuildCx { tokens: &tokens, fonts: &fonts, media: &media, stage: [0.0; 4], hook_box: [0.0; 4], beats: &[], data: None, duration: 10.0, stage_out_at: 8.0 };
        Scene::build(serde_json::from_value(params)?, None, &cx)
    }

    /// Every drawn node in paint order as (id, canvas bounds of its origin and size).
    fn walk(nodes: &[Node], at: Affine, out: &mut Vec<(String, [f32; 4])>) {
        for n in nodes {
            match n {
                Node::Group(g) => walk(&g.children, at.then(g.transform), out),
                Node::Image(ImageNode { id, x, y, w, h, .. }) | Node::Rect(RectNode { id, x, y, w, h, .. }) => out.push((id.clone(), at.map_bounds([*x, *y, x + w, y + h]))),
                Node::Path(p) => out.push((p.id.clone(), at.map_bounds(p.bounds))),
                _ => {}
            }
        }
    }

    fn drawn(s: &Scene, t: f32) -> Vec<(String, [f32; 4])> {
        let mut v = Vec::new();
        walk(&s.nodes(t), Affine::IDENTITY, &mut v);
        v
    }

    fn bounds(v: &[(String, [f32; 4])], id: &str) -> [f32; 4] {
        v.iter().find(|(i, _)| i == id).unwrap_or_else(|| panic!("{id} is not drawn")).1
    }

    #[test]
    fn the_pointer_stays_on_its_target_while_the_camera_moves() {
        let s = scene(json!({
            "layers": [{ "frames": [{ "media": CONSOLE }], "keys": [{ "x": 100, "y": 640, "w": 850, "crop": [320, 350, 1500, 440] }, { "at": 2, "dur": 2, "x": 200, "w": 700, "crop": [1100, 500, 750, 290] }] }],
            "pointers": [{ "at": 0, "out": 9, "layer": 0, "from": [500, 700], "stops": [{ "x": 1690, "y": 566, "at": 1.5, "click": true }] }]
        }))
        .unwrap();
        assert_eq!(s.clicks(), [1.5]);
        for t in [1.99, 2.6, 3.0, 3.7, 5.0] {
            let v = drawn(&s, t);
            // the console capture is 2560 px wide, so its drawn image says where any capture pixel is
            let img = bounds(&v, "layer0.frame");
            let k = (img[2] - img[0]) / 2560.0;
            let tip = bounds(&v, "pointer0.arrow");
            assert!((tip[0] - (img[0] + 1690.0 * k)).abs() < 0.1 && (tip[1] - (img[1] + 566.0 * k)).abs() < 0.1, "{t}s: the tip is at {tip:?}, off its target");
        }
    }

    #[test]
    fn a_piece_that_has_landed_stays_lit_inside_a_kept_region() {
        let s = scene(json!({
            "layers": [{ "frames": [{ "media": CONSOLE }], "keys": [{ "x": 100, "y": 640, "w": 850, "crop": [320, 350, 1500, 440] }],
                "pieces": [{ "media": AFTER, "rect": [1640, 540, 120, 54], "at": 1, "enter": "pop" }],
                "dims": [{ "at": 3, "until": 6, "keep": [[1600, 500, 200, 100]] }] }]
        }))
        .unwrap();
        let v = drawn(&s, 4.0);
        let dim = v.iter().position(|(id, _)| id == "layer0.dim0").expect("the layer is dimmed");
        assert!(v[dim..].iter().any(|(id, _)| id.starts_with("layer0.piece0")), "the piece is only under the dim: {v:?}");
    }

    #[test]
    fn a_device_layer_places_the_whole_device_with_the_capture_in_its_screen() {
        let phone = |x: f32, crop: [f32; 4]| {
            scene(json!({ "layers": [{ "frames": [{ "media": PHONE }], "keys": [{ "x": x, "y": 800, "w": 294, "crop": crop }],
                "device": { "bezel": BEZEL, "screen": [75, 66, 1320, 2868], "radius": 195 } }] }))
        };
        // the 1470 px bezel is drawn 294 px wide, a fifth of its size
        let v = drawn(&phone(300.0, [0.0, 0.0, 1320.0, 2868.0]).unwrap(), 1.0);
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
        assert!(near(bounds(&v, "layer0.bezel"), [300.0, 800.0, 594.0, 1400.0]), "{v:?}");
        assert!(near(bounds(&v, "layer0.frame"), [315.0, 813.2, 579.0, 1386.8]), "{v:?}");
        assert!(v.iter().position(|(id, _)| id == "layer0.bezel") > v.iter().position(|(id, _)| id == "layer0.frame"), "the bezel goes on top");
        // at 670 the screen ends at 949, inside the safe area, but the bezel ends at 964
        assert!(phone(670.0, [0.0, 0.0, 1320.0, 2868.0]).unwrap_err().to_string().contains("safe area"));
        assert!(phone(300.0, [0.0, 0.0, 1320.0, 1000.0]).unwrap_err().to_string().contains("shape"));
    }
}
