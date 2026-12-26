//! # tempo-rest-drop
//!
//! Coach above, athlete below. A real console capture sits in a panel: the
//! camera first frames the whole exercise card, then glides to the item chips
//! and set table while a real iPhone capture (in an unaltered product bezel)
//! rises into the lower half. An on-screen pointer clicks through the real
//! frames (crossfaded in place at one scroll position, so nothing jumps), with
//! a click pulse on every press and a held squeeze while it drags. A real popup
//! that hangs below the card (a menu) is drawn past the panel's edge.
//!
//! Then the drop: crops of the values the coach just set (the Tempo digits,
//! the Rest times) lift off the panel toward the viewer, fall on an arc into
//! the phone, grow to the phone's type size and land with a small squash and
//! an accent ring, while the phone cross-fades to its real after-frame, so the
//! value it lands on is the app's own. Values land in waves; each wave can
//! switch the phone to its own real frame.
//!
//! Only real app frames: every image is a crop of a supplied capture. The kit
//! draws the panel border, the pointer, the click pulses and the landing rings,
//! in token colours.
//!
//! When to use: "what you set here shows up there", one coach-side edit
//! arriving on an athlete's device.
//!
//! ## How to remix
//! - `console.frames`: `[{media, at, fade?}]`, real frames at one scroll
//!   position, cross-faded in place; the first is on from the start.
//! - `console.views`: `[{at, dur, src: [x, y, w], dest: [x, y, w, h]}]`: what
//!   part of the capture (capture pixels, top-left and width) fills which canvas
//!   rect; each later view eases in over `dur` from `at`. The panel's corner
//!   radius is `console.radius`.
//! - `console.overflow`: `[{from, until, src: [x, y, w, h]}]`: capture regions
//!   (popups) drawn past the panel's edge while they are open; give them the
//!   same short `fade` as the popup's frames so they open and close as one.
//! - `console.enterAt`: when the panel settles in.
//! - `cursor`: `{keys: [{at, pos, moveFor?, straight?}], presses, holds, inAt,
//!   outAt}`: the pointer reaches `pos` (capture pixels) at `at` after moving
//!   for `moveFor` s; `presses` are click times (pulse), `holds` are
//!   `[from, to]` drags with the button held.
//! - `phone`: `{bezel, screen, radius, frames, crop?, rect: [x, y, w], clip?,
//!   enterAt, fade?}`: the bezel image and its screen opening (bezel pixels),
//!   real frames cross-faded like the console's, where the bezel sits (canvas),
//!   the canvas window it shows through, when it rises, and the soft cut at
//!   the window's bottom edge.
//! - `phone.moves`: `[{at, dur, rect, clip, border}]`: eased camera moves on
//!   the phone (a push-in on the rows that changed); `border` 1 turns the
//!   window into a bordered panel.
//! - `console.exitAt`: when the console panel fades, making room for a push-in.
//! - `flyers`: `[{from, src, to, lift, land, arc?}]`: a crop `src` of console
//!   frame `from` (capture pixels) lifts at `lift` and lands on `to` (phone
//!   capture pixels) at `land`.
//! - `depth`, `squash`: how far a value comes toward the viewer mid-flight and
//!   how hard it squashes on landing.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Clip, ImageNode, Node, PathBuilder, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep, spring_critical};
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "tempo-rest-drop",
    brands: &[BrandId::Atlas],
    summary: "tempo-rest-drop: coach console above, athlete iPhone below; a pointer clicks through the real console edit, then the values it set lift off the panel and drop into the phone with depth and a squash as the phone shows them",
    default_duration: 14.0,
    build,
};

/// How long a landing ring lasts; with the 0.32 s crop fade, a wave is gone
/// this long after it lands, so the next frame can move the rows.
const RING_FOR: f32 = 0.42;

fn d_fade() -> f32 {
    0.12
}
fn d_radius() -> f32 {
    16.0
}
fn d_move() -> f32 {
    0.5
}
fn d_band() -> f32 {
    140.0
}
fn d_arc() -> f32 {
    60.0
}
fn d_depth() -> f32 {
    0.35
}
fn d_squash() -> f32 {
    0.2
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrameP {
    media: String,
    #[serde(default)]
    at: f32,
    #[serde(default = "d_fade")]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewP {
    #[serde(default)]
    at: f32,
    #[serde(default)]
    dur: f32,
    src: [f32; 3],
    dest: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverflowP {
    from: f32,
    until: f32,
    src: [f32; 4],
    #[serde(default = "d_fade")]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleP {
    frames: Vec<FrameP>,
    views: Vec<ViewP>,
    #[serde(default)]
    overflow: Vec<OverflowP>,
    #[serde(default)]
    enter_at: f32,
    #[serde(default)]
    exit_at: Option<f32>,
    #[serde(default = "d_radius")]
    radius: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveP {
    at: f32,
    dur: f32,
    rect: [f32; 3],
    clip: [f32; 4],
    #[serde(default)]
    border: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyP {
    at: f32,
    pos: [f32; 2],
    #[serde(default = "d_move")]
    move_for: f32,
    #[serde(default)]
    straight: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorP {
    keys: Vec<KeyP>,
    #[serde(default)]
    presses: Vec<f32>,
    #[serde(default)]
    holds: Vec<[f32; 2]>,
    in_at: f32,
    out_at: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneP {
    bezel: String,
    screen: [f32; 4],
    #[serde(default)]
    radius: f32,
    frames: Vec<FrameP>,
    #[serde(default)]
    crop: Option<[f32; 4]>,
    rect: [f32; 3],
    #[serde(default = "d_clip")]
    clip: [f32; 4],
    #[serde(default)]
    moves: Vec<MoveP>,
    enter_at: f32,
    #[serde(default = "d_band")]
    fade: f32,
}

fn d_clip() -> [f32; 4] {
    [0.0, SAFE_TOP, SAFE_RIGHT, SAFE_BOTTOM - SAFE_TOP]
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FlyerP {
    from: String,
    src: [f32; 4],
    to: [f32; 4],
    lift: f32,
    land: f32,
    #[serde(default = "d_arc")]
    arc: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    console: ConsoleP,
    cursor: CursorP,
    phone: PhoneP,
    #[serde(default)]
    flyers: Vec<FlyerP>,
    #[serde(default = "d_depth")]
    depth: f32,
    #[serde(default = "d_squash")]
    squash: f32,
}

#[derive(Clone, Debug)]
struct Media {
    name: String,
    w: f32,
    h: f32,
}

/// canvas = o + capture * k
#[derive(Clone, Copy, Debug)]
struct Map {
    k: f32,
    ox: f32,
    oy: f32,
}

impl Map {
    fn pt(&self, p: [f32; 2]) -> [f32; 2] {
        [self.ox + p[0] * self.k, self.oy + p[1] * self.k]
    }
    fn rect(&self, r: [f32; 4]) -> [f32; 4] {
        [self.ox + r[0] * self.k, self.oy + r[1] * self.k, r[2] * self.k, r[3] * self.k]
    }
}

#[derive(Debug)]
pub struct TempoRestDrop {
    p: Params,
    console: Vec<Media>,
    phone: Vec<Media>,
    bezel: Media,
    flyers: Vec<Media>,
    ink: Rgb,
    canvas: Rgb,
    accent: Rgb,
    border: Rgb,
    stroke_w: f32,
}

fn media(cx: &BuildCx, reference: &str) -> Result<Media> {
    let e = cx.media(reference)?;
    Ok(Media { name: e.name.clone(), w: e.w as f32, h: e.h as f32 })
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    if p.console.frames.is_empty() || p.console.views.is_empty() || p.phone.frames.is_empty() {
        bail!("tempo-rest-drop needs console frames, at least one console view and phone frames");
    }
    for v in &p.console.views {
        let [x, y, w, h] = v.dest;
        if x < 0.0 || x + w > SAFE_RIGHT || y < SAFE_TOP || y + h > SAFE_BOTTOM {
            bail!("console view dest {:?} leaves the safe band", v.dest);
        }
    }
    let [px, _, pw] = p.phone.rect;
    if px < 0.0 || px + pw > SAFE_RIGHT {
        bail!("the phone spans x {px:.0}..{:.0}, past the 960 safe edge", px + pw);
    }
    if p.cursor.keys.is_empty() {
        bail!("the cursor needs at least one key");
    }
    let console = p.console.frames.iter().map(|f| media(cx, &f.media)).collect::<Result<Vec<_>>>()?;
    let phone = p.phone.frames.iter().map(|f| media(cx, &f.media)).collect::<Result<Vec<_>>>()?;
    let bezel = media(cx, &p.phone.bezel)?;
    let flyers = p.flyers.iter().map(|f| media(cx, &f.from)).collect::<Result<Vec<_>>>()?;
    let c = &cx.tokens.colors;
    Ok(Box::new(TempoRestDrop {
        console,
        phone,
        bezel,
        flyers,
        ink: c.ink,
        canvas: c.canvas,
        accent: c.accent,
        border: c.border,
        stroke_w: cx.tokens.tile.stroke_width,
        p,
    }))
}

fn image(id: String, m: &Media, map: Map, opacity: f32) -> Node {
    ImageNode { id, role: Role::Capture, media: m.name.clone(), x: map.ox, y: map.oy, w: m.w * map.k, h: m.h * map.k, opacity, mips: false, video_start: None }.into()
}

/// Real frames cross-faded in place: only the frames still showing are drawn.
fn stack(id: &str, frames: &[FrameP], media: &[Media], t: f32, map: Map) -> Vec<Node> {
    let alpha = |i: usize| if i == 0 { 1.0 } else { smoothstep(progress(t, frames[i].at, frames[i].fade)) };
    let mut first = 0;
    for i in 0..frames.len() {
        if alpha(i) >= 1.0 {
            first = i;
        }
    }
    (first..frames.len())
        .filter(|&i| alpha(i) > 0.0)
        .map(|i| image(format!("{id}.f{i}"), &media[i], map, alpha(i)))
        .collect()
}

impl TempoRestDrop {
    /// The console mapping and the panel rect at `t`.
    fn console_view(&self, t: f32) -> (Map, [f32; 4]) {
        let views = &self.p.console.views;
        let at = |v: &ViewP| -> (Map, [f32; 4]) {
            let k = v.dest[2] / v.src[2];
            (Map { k, ox: v.dest[0] - v.src[0] * k, oy: v.dest[1] - v.src[1] * k }, v.dest)
        };
        let mut i = 0;
        for (j, v) in views.iter().enumerate() {
            if j > 0 && t >= v.at {
                i = j;
            }
        }
        let v = &views[i];
        if i == 0 || t >= v.at + v.dur {
            return at(v);
        }
        let u = ease_in_out_cubic(progress(t, v.at, v.dur));
        let a = &views[i - 1];
        let src = [lerp(a.src[0], v.src[0], u), lerp(a.src[1], v.src[1], u), lerp(a.src[2], v.src[2], u)];
        let dest = [lerp(a.dest[0], v.dest[0], u), lerp(a.dest[1], v.dest[1], u), lerp(a.dest[2], v.dest[2], u), lerp(a.dest[3], v.dest[3], u)];
        at(&ViewP { at: 0.0, dur: 0.0, src, dest })
    }

    /// The phone's bezel rect [x, y, w], clip window and border alpha at `t`.
    fn phone_pose(&self, t: f32) -> ([f32; 3], [f32; 4], f32) {
        let ph = &self.p.phone;
        let (mut rect, mut clip, mut border) = (ph.rect, ph.clip, 0.0);
        for m in &ph.moves {
            if t <= m.at {
                break;
            }
            let u = ease_in_out_cubic(progress(t, m.at, m.dur));
            rect = [lerp(rect[0], m.rect[0], u), lerp(rect[1], m.rect[1], u), lerp(rect[2], m.rect[2], u)];
            clip = [lerp(clip[0], m.clip[0], u), lerp(clip[1], m.clip[1], u), lerp(clip[2], m.clip[2], u), lerp(clip[3], m.clip[3], u)];
            border = lerp(border, m.border, u);
        }
        (rect, clip, border)
    }

    /// The phone's offset (rise) and its capture mapping at `t`.
    fn phone_map(&self, t: f32) -> (f32, Map) {
        let ph = &self.p.phone;
        let (rect, _, _) = self.phone_pose(t);
        let rise = if t < ph.enter_at { 560.0 } else { 560.0 * (1.0 - spring_critical(t - ph.enter_at, 7.0).clamp(0.0, 1.0)) };
        let b = rect[2] / self.bezel.w;
        let first = &self.phone[0];
        let crop = ph.crop.unwrap_or([0.0, 0.0, first.w, first.h]);
        let kk = ph.screen[2] / crop[2] * b;
        let ox = rect[0] + ph.screen[0] * b - crop[0] * kk;
        let oy = rect[1] + rise + ph.screen[1] * b - crop[1] * kk;
        (rise, Map { k: kk, ox, oy })
    }

    fn cursor_pos(&self, t: f32) -> [f32; 2] {
        let keys = &self.p.cursor.keys;
        let mut pos = keys[0].pos;
        for i in 1..keys.len() {
            let k = &keys[i];
            let start = (k.at - k.move_for).max(keys[i - 1].at);
            if t <= start {
                break;
            }
            let m = ease_in_out_cubic(progress(t, start, k.at - start));
            let from = keys[i - 1].pos;
            let d = ((k.pos[0] - from[0]).powi(2) + (k.pos[1] - from[1]).powi(2)).sqrt();
            let arc = if k.straight { 0.0 } else { (d * 0.12).min(40.0) * (m * std::f32::consts::PI).sin() };
            pos = [lerp(from[0], k.pos[0], m), lerp(from[1], k.pos[1], m) - arc];
            if t < k.at {
                break;
            }
        }
        pos
    }

    /// The pointer with its tip at (x, y).
    fn pointer(&self, x: f32, y: f32, t: f32, a: f32) -> Vec<Node> {
        if a <= 0.002 {
            return vec![];
        }
        let c = &self.p.cursor;
        let mut squeeze: f32 = 0.0;
        let mut v = Vec::new();
        for (i, &pt) in c.presses.iter().enumerate() {
            let q = t - pt;
            if (0.0..0.24).contains(&q) {
                squeeze = squeeze.max((q / 0.24 * std::f32::consts::PI).sin());
            }
            if (0.0..0.5).contains(&q) {
                let reach = (SAFE_RIGHT - 3.0 - x).clamp(14.0, 56.0);
                let r = 12.0 + (reach - 12.0) * ease_out_cubic(q / 0.5);
                v.push(RectNode::new(format!("trd.cursor.pulse{i}"), Role::Centerpiece, x - r, y - r, 2.0 * r, 2.0 * r).stroke(Stroke::solid(self.accent, 4.0)).rx(r).opacity(0.85 * (1.0 - q / 0.5)).into());
            }
        }
        for h in &c.holds {
            if t >= h[0] && t <= h[1] {
                squeeze = squeeze.max(smoothstep(progress(t, h[0], 0.12)) * (1.0 - smoothstep(progress(t, h[1] - 0.12, 0.12))));
            }
        }
        let s = 1.0 - 0.16 * squeeze;
        let mut pb = PathBuilder::new();
        let k = 1.7;
        let pts = [(0.0, 0.0), (0.0, 25.0), (6.0, 19.5), (10.0, 28.5), (14.0, 26.8), (10.2, 18.0), (18.0, 18.0)];
        pb.move_to(pts[0].0 * k, pts[0].1 * k);
        for (px, py) in &pts[1..] {
            pb.line_to(px * k, py * k);
        }
        pb.close();
        let mut path = pb.build("trd.cursor.arrow", Role::Centerpiece);
        path.fill = Some(self.ink);
        path.stroke = Some(Stroke::solid(self.canvas, 2.5));
        path.opacity = 1.0;
        v.push(Node::group(vec![path.into()]).transform(Affine::translate(x, y).then(Affine::scale(s, s))).node());
        vec![Node::group(v).opacity(a).node()]
    }

    fn console_nodes(&self, t: f32) -> Vec<Node> {
        let cp = &self.p.console;
        let (map, d) = self.console_view(t);
        let exit = cp.exit_at.map_or(1.0, |e| 1.0 - smoothstep(progress(t, e, 0.4)));
        let enter = smoothstep(progress(t, cp.enter_at, 0.35)) * exit;
        if enter <= 0.0 {
            return vec![];
        }
        let s = lerp(0.97, 1.0, ease_out_cubic(progress(t, cp.enter_at, 0.5)));
        let mut panel = vec![RectNode::new("trd.console.bg", Role::Centerpiece, d[0], d[1], d[2], d[3]).fill(self.canvas).rx(cp.radius).into()];
        panel.push(Node::group(stack("trd.console", &cp.frames, &self.console, t, map)).clip(Clip { x: d[0], y: d[1], w: d[2], h: d[3], rx: cp.radius }).node());
        panel.push(RectNode::new("trd.console.border", Role::Centerpiece, d[0], d[1], d[2], d[3]).stroke(Stroke::solid(self.border, self.stroke_w)).rx(cp.radius).into());
        let tf = Affine::scale_about(s, s, d[0] + d[2] / 2.0, d[1] + d[3] / 2.0);
        let mut v = vec![Node::group(panel).opacity(enter).transform(tf).node()];
        for (i, o) in cp.overflow.iter().enumerate() {
            let a = smoothstep(progress(t, o.from, o.fade)) * (1.0 - smoothstep(progress(t, o.until, o.fade))) * exit;
            if a <= 0.0 {
                continue;
            }
            let r = map.rect(o.src);
            v.push(Node::group(stack(&format!("trd.overflow{i}"), &cp.frames, &self.console, t, map)).clip(Clip { x: r[0], y: r[1], w: r[2], h: r[3], rx: 6.0 }).opacity(a).node());
        }
        v
    }

    fn phone_nodes(&self, t: f32) -> Vec<Node> {
        let ph = &self.p.phone;
        let a = smoothstep(progress(t, ph.enter_at, 0.35));
        if a <= 0.0 {
            return vec![];
        }
        let (rise, map) = self.phone_map(t);
        let (rect, clip, border) = self.phone_pose(t);
        let b = rect[2] / self.bezel.w;
        let (bx, by) = (rect[0], rect[1] + rise);
        let (sx, sy, sw, sh) = (bx + ph.screen[0] * b, by + ph.screen[1] * b, ph.screen[2] * b, ph.screen[3] * b);
        let mut kids = vec![RectNode::new("trd.phone.under", Role::Centerpiece, sx, sy, sw, sh).fill(self.canvas).rx(ph.radius * b).into()];
        kids.push(Node::group(stack("trd.phone", &ph.frames, &self.phone, t, map)).clip(Clip { x: sx, y: sy, w: sw, h: sh, rx: ph.radius * b }).node());
        kids.push(image("trd.phone.bezel".into(), &self.bezel, Map { k: b, ox: bx, oy: by }, 1.0));
        // a soft cut at the clip window's bottom edge (gone once it is a bordered window)
        let n = 28;
        let band = ph.fade;
        let [cx0, cy0, cw, ch] = clip;
        for i in 0..n {
            let o = smoothstep((i as f32 + 0.5) / n as f32);
            let step = band / n as f32;
            let yb = cy0 + ch - band + band * i as f32 / n as f32;
            kids.push(RectNode::new(format!("trd.phone.cut{i}"), Role::Centerpiece, cx0, yb, cw, step + 0.6).fill(self.canvas).opacity(o * (1.0 - border)).into());
        }
        let r = 18.0 * border;
        let mut v = vec![Node::group(kids).clip(Clip { x: cx0, y: cy0, w: cw, h: ch, rx: r }).opacity(a).node()];
        if border > 0.0 {
            v.push(RectNode::new("trd.phone.window", Role::Centerpiece, cx0, cy0, cw, ch).stroke(Stroke::solid(self.border, self.stroke_w)).rx(r).opacity(a * border).into());
        }
        v
    }

    fn flyer_nodes(&self, t: f32) -> Vec<Node> {
        let mut back = Vec::new();
        let mut front = Vec::new();
        for (i, (f, m)) in self.p.flyers.iter().zip(&self.flyers).enumerate() {
            if t < f.lift {
                continue;
            }
            let (cmap, _) = self.console_view(f.lift);
            let (_, pmap) = self.phone_map(f.land);
            let a0 = cmap.rect(f.src);
            let b0 = pmap.rect(f.to);
            let (acx, acy) = (a0[0] + a0[2] / 2.0, a0[1] + a0[3] / 2.0);
            let (bcx, bcy) = (b0[0] + b0[2] / 2.0, b0[1] + b0[3] / 2.0);
            let fly_from = f.lift + 0.14;
            let m_ = ease_in_out_cubic(progress(t, fly_from, f.land - fly_from));
            let pop = ease_out_cubic(progress(t, f.lift, 0.18)) * (1.0 - m_);
            let bow = (m_ * std::f32::consts::PI).sin();
            let s_end = b0[2] / a0[2];
            let depth = 1.0 + self.p.depth * bow + 0.15 * pop;
            let s = lerp(1.0, s_end, m_) * depth;
            let (cx, cy) = (lerp(acx, bcx, m_), lerp(acy, bcy, m_) - f.arc * bow - 18.0 * pop);
            // landing squash, anchored at the bottom edge
            let q = t - f.land;
            let (qx, qy) = if q >= 0.0 {
                let e = (-q * 9.0).exp() * (q * 26.0).cos();
                (1.0 + self.p.squash * e, 1.0 - self.p.squash * e)
            } else {
                (1.0, 1.0)
            };
            let fade = 1.0 - smoothstep(progress(t, f.land + 0.12, 0.2));
            if fade > 0.0 {
                let bottom = cy + a0[3] * s / 2.0;
                let tf = Affine::translate(cx, bottom).then(Affine::scale(s * qx, s * qy)).then(Affine::translate(-acx, -(a0[1] + a0[3])));
                let k = cmap.k;
                let img = ImageNode {
                    id: format!("trd.flyer{i}"),
                    role: Role::Capture,
                    media: m.name.clone(),
                    x: a0[0] - f.src[0] * k,
                    y: a0[1] - f.src[1] * k,
                    w: m.w * k,
                    h: m.h * k,
                    opacity: 1.0,
                    mips: false,
                    video_start: None,
                };
                let crop = Node::group(vec![img.into()]).clip(Clip { x: a0[0], y: a0[1], w: a0[2], h: a0[3], rx: 4.0 }).node();
                let ring_a = smoothstep(progress(t, f.lift, 0.15)) * (1.0 - smoothstep(progress(t, f.land - 0.05, 0.12)));
                let ring = RectNode::new(format!("trd.flyer{i}.edge"), Role::Centerpiece, a0[0] - 4.0, a0[1] - 3.0, a0[2] + 8.0, a0[3] + 6.0)
                    .stroke(Stroke::solid(self.accent, 2.0 / s.max(0.5)))
                    .rx(6.0)
                    .opacity(ring_a);
                front.push(Node::group(vec![crop, ring.into()]).transform(tf).opacity(fade).node());
            }
            // the landing ring on the phone
            if q >= 0.0 && q < RING_FOR {
                let g = 6.0 + 16.0 * ease_out_cubic(q / RING_FOR);
                let ra = 0.9 * (1.0 - q / RING_FOR);
                back.push(RectNode::new(format!("trd.land{i}"), Role::Centerpiece, b0[0] - g, b0[1] - g * 0.7, b0[2] + 2.0 * g, b0[3] + 1.4 * g).stroke(Stroke::solid(self.accent, 3.0)).rx(8.0 + g * 0.5).opacity(ra).into());
            }
        }
        back.extend(front);
        back
    }
}

impl Centerpiece for TempoRestDrop {
    fn clicks(&self) -> Vec<f32> {
        self.p.cursor.presses.clone()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = Vec::new();
        v.extend(self.phone_nodes(t));
        v.extend(self.console_nodes(t));
        v.extend(self.flyer_nodes(t));
        let c = &self.p.cursor;
        let ca = smoothstep(progress(t, c.in_at, 0.25)) * (1.0 - smoothstep(progress(t, c.out_at, 0.3)));
        if ca > 0.0 {
            let (map, _) = self.console_view(t);
            let [x, y] = map.pt(self.cursor_pos(t));
            v.extend(self.pointer(x, y, t, ca));
        }
        v
    }
}
