//! # device-handoff
//!
//! A real watch capture sits in a plain watch case. Its screen then lifts out
//! of the case in 3D: it tilts up from lying back to facing the viewer, grows,
//! and gains a slab of depth while the case it left stays behind, dimmed. The
//! screen steps through real watch frames in place (crossfades), a log pulse
//! marks a set being saved, then the watch glides aside, a real phone capture
//! rises in beside it, and crops of the logged set fly from the watch to the
//! matching phone row on an arc, swell toward the viewer mid flight and land
//! with a small bounce, revealing the phone's after-capture row by row.
//!
//! When to use: one device hands something to another (watch to phone, phone
//! to console); "logged here, lands there".
//!
//! ## How to remix
//! - `watch.home`, `watch.width`, `watch.radius`, `watch.rim`: where the watch
//!   starts, how big, how round, how thick the case.
//! - `keys`: the watch's glides `{at, dur, cx, cy, scale, tilt, lift}`; `tilt` in
//!   degrees (top away from the viewer), `lift` 0 (in the case) to 1 (out, with depth).
//! - `startTilt`: the tilt before the first key (default 0).
//! - `show`: which watch frame is on screen from when `{at, screen, fade}`.
//! - `pulses`: times of the log pulse (a press and an accent outline).
//! - `caseOutAt`: when the empty case fades away.
//! - `phone`: `{before, after, crop, rect: [x, y, w], enterAt, exitAt, revealAllAt}`.
//! - `flights`: `{at, dur, from, fromCrop, toCrop, arc}`; crops in source pixels.
//! - `depth`: slab layers behind the lifted screen; `focal`: perspective strength.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Clip, ImageNode, Node, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, spring_critical};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const CORNER_STRIPS: usize = 20;
pub const BODY_STRIPS: usize = 16;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "device-handoff",
    brands: &[BrandId::Atlas],
    summary: "device-handoff: a real watch screen lifts out of its case in 3D, then logged-set crops fly on an arc to the phone and land with a bounce",
    default_duration: 13.0,
    build,
};

fn d_fade() -> f32 {
    0.3
}
fn d_flight() -> f32 {
    0.7
}
fn d_arc() -> f32 {
    170.0
}
fn d_depth() -> usize {
    10
}
fn d_focal() -> f32 {
    1000.0
}
fn d_rim() -> f32 {
    20.0
}
fn d_radius() -> f32 {
    58.0
}
fn d_phone_radius() -> f32 {
    28.0
}
fn d_never() -> f32 {
    f32::INFINITY
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchP {
    home: [f32; 2],
    width: f32,
    #[serde(default = "d_radius")]
    radius: f32,
    #[serde(default = "d_rim")]
    rim: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Key {
    at: f32,
    dur: f32,
    cx: f32,
    cy: f32,
    scale: f32,
    #[serde(default)]
    tilt: f32,
    #[serde(default)]
    lift: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Show {
    at: f32,
    screen: String,
    #[serde(default = "d_fade")]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneP {
    before: String,
    after: String,
    #[serde(default)]
    crop: Option<[f32; 4]>,
    rect: [f32; 3],
    enter_at: f32,
    #[serde(default = "d_never")]
    exit_at: f32,
    #[serde(default)]
    reveal_all_at: Option<f32>,
    #[serde(default)]
    reveals: Vec<Reveal>,
    #[serde(default = "d_phone_radius")]
    radius: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reveal {
    at: f32,
    crop: [f32; 4],
    #[serde(default)]
    offset: [f32; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum ScreenRef {
    Plain(String),
    Cropped { media: String, crop: [f32; 4] },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Flight {
    at: f32,
    #[serde(default = "d_flight")]
    dur: f32,
    from: String,
    from_crop: [f32; 4],
    to_crop: [f32; 4],
    #[serde(default)]
    reveal_offset: [f32; 2],
    #[serde(default = "d_arc")]
    arc: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    screens: BTreeMap<String, ScreenRef>,
    watch: WatchP,
    keys: Vec<Key>,
    #[serde(default)]
    start_tilt: f32,
    show: Vec<Show>,
    #[serde(default)]
    pulses: Vec<f32>,
    #[serde(default = "d_never")]
    case_out_at: f32,
    #[serde(default)]
    phone: Option<PhoneP>,
    #[serde(default)]
    flights: Vec<Flight>,
    #[serde(default = "d_depth")]
    depth: usize,
    #[serde(default = "d_focal")]
    focal: f32,
}

#[derive(Clone, Debug)]
struct Media {
    name: String,
    w: f32,
    h: f32,
    crop: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    cx: f32,
    cy: f32,
    scale: f32,
    tilt: f32,
    lift: f32,
}

#[derive(Debug)]
pub struct DeviceHandoff {
    p: Params,
    screens: BTreeMap<String, Media>,
    src_w: f32,
    src_h: f32,
    phone_before: Option<Media>,
    phone_after: Option<Media>,
    phone_crop: [f32; 4],
    phone_dest: [f32; 4],
    flight_media: Vec<Media>,
    border: crate::color::Rgb,
    card: crate::color::Rgb,
    border_strong: crate::color::Rgb,
    accent: crate::color::Rgb,
    stroke_w: f32,
}

fn media(cx: &BuildCx, reference: &str) -> Result<Media> {
    let e = cx.media(reference)?;
    let (w, h) = (e.w as f32, e.h as f32);
    Ok(Media { name: e.name.clone(), w, h, crop: [0.0, 0.0, w, h] })
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    if p.keys.is_empty() || p.show.is_empty() || p.screens.is_empty() {
        bail!("device-handoff needs screens, keys and show");
    }
    let mut screens = BTreeMap::new();
    for (id, r) in &p.screens {
        let m = match r {
            ScreenRef::Plain(r) => media(cx, r)?,
            ScreenRef::Cropped { media: r, crop } => Media { crop: *crop, ..media(cx, r)? },
        };
        screens.insert(id.clone(), m);
    }
    for s in &p.show {
        if !screens.contains_key(&s.screen) {
            bail!("show names unknown screen {}", s.screen);
        }
    }
    let first = screens.values().next().cloned().expect("screens is not empty");
    let (src_w, src_h) = (first.crop[2], first.crop[3]);
    for (id, m) in &screens {
        if (m.crop[2] / m.crop[3] - src_w / src_h).abs() > 0.01 {
            bail!("watch screen {id} has a different aspect ratio from the others");
        }
    }
    let (phone_before, phone_after, phone_crop, phone_dest) = match &p.phone {
        Some(ph) => {
            let b = media(cx, &ph.before)?;
            let a = media(cx, &ph.after)?;
            let crop = ph.crop.unwrap_or([0.0, 0.0, b.w, b.h]);
            let [x, y, w] = ph.rect;
            let h = w * crop[3] / crop[2];
            if x + w > SAFE_RIGHT || y + h > SAFE_BOTTOM || y < SAFE_TOP {
                bail!("phone rect [{x}, {y}, {w}, {h:.0}] leaves the safe area");
            }
            (Some(b), Some(a), crop, [x, y, w, h])
        }
        None => (None, None, [0.0; 4], [0.0; 4]),
    };
    let mut flight_media = Vec::new();
    for f in &p.flights {
        let id = f.from.strip_prefix("screen:").unwrap_or(&f.from);
        match screens.get(id) {
            Some(m) => flight_media.push(m.clone()),
            None => bail!("flight from unknown screen {id}"),
        }
        if p.phone.is_none() {
            bail!("flights need a phone");
        }
    }
    let c = &cx.tokens.colors;
    Ok(Box::new(DeviceHandoff {
        screens,
        src_w,
        src_h,
        phone_before,
        phone_after,
        phone_crop,
        phone_dest,
        flight_media,
        border: c.border,
        card: c.card,
        border_strong: c.border_strong,
        accent: c.accent,
        stroke_w: cx.tokens.tile.stroke_width,
        p,
    }))
}

impl DeviceHandoff {
    fn pose(&self, t: f32) -> Pose {
        let k0 = self.p.keys[0];
        let mut pose = Pose { cx: self.p.watch.home[0], cy: self.p.watch.home[1], scale: 1.0, tilt: self.p.start_tilt, lift: 0.0 };
        if t < k0.at {
            return pose;
        }
        for k in &self.p.keys {
            let e = ease_in_out_cubic(progress(t, k.at, k.dur));
            if e <= 0.0 {
                break;
            }
            pose = Pose {
                cx: lerp(pose.cx, k.cx, e),
                cy: lerp(pose.cy, k.cy, e),
                scale: lerp(pose.scale, k.scale, e),
                tilt: lerp(pose.tilt, k.tilt, e),
                lift: lerp(pose.lift, k.lift, e),
            };
        }
        pose
    }

    fn screen_size(&self) -> (f32, f32) {
        let w = self.p.watch.width;
        (w, w * self.src_h / self.src_w)
    }

    /// Screen pixels per source pixel at scale 1.
    fn unit(&self) -> f32 {
        self.p.watch.width / self.src_w
    }

    /// The screen's content: crossfaded real frames, in local source pixels centred on 0.
    fn content(&self, t: f32) -> Vec<Node> {
        let mut layers: Vec<(String, f32)> = Vec::new();
        for s in &self.p.show {
            if t < s.at {
                break;
            }
            let a = ease_in_out_cubic(progress(t, s.at, s.fade));
            layers.push((s.screen.clone(), a));
        }
        if layers.is_empty() {
            layers.push((self.p.show[0].screen.clone(), 1.0));
        }
        let first_full = layers.iter().rposition(|(_, a)| *a >= 1.0).unwrap_or(0);
        let (w, h) = (self.src_w, self.src_h);
        layers[first_full..]
            .iter()
            .enumerate()
            .map(|(i, (id, a))| {
                let m = &self.screens[id];
                let k = w / m.crop[2];
                let image = ImageNode {
                    id: format!("handoff.watch.screen{i}"),
                    role: Role::Capture,
                    media: m.name.clone(),
                    x: -w / 2.0 - m.crop[0] * k,
                    y: -h / 2.0 - m.crop[1] * k,
                    w: m.w * k,
                    h: m.h * k,
                    opacity: 1.0,
                    mips: false,
                    video_start: None,
                };
                let backing = RectNode::new(format!("handoff.watch.black{i}"), Role::Centerpiece, -w / 2.0, -h / 2.0, w, h).fill(crate::color::Rgb(0, 0, 0));
                Node::group(vec![backing.into(), image.into()]).opacity(if i == 0 { 1.0 } else { *a }).node()
            })
            .collect()
    }

    /// Projected y of a local row `y` (source px, centred) and its horizontal scale.
    fn project(&self, y: f32, tilt_deg: f32) -> (f32, f32) {
        let (s, c) = tilt_deg.to_radians().sin_cos();
        let f = self.p.focal;
        let unit = self.unit();
        let ys = y * unit;
        let p = f / (f - ys * s);
        (ys * c * p, p)
    }

    /// Nodes of something drawn in local source coordinates, placed by `pose`.
    /// Flat poses use one transform; tilted ones are cut into perspective strips.
    fn placed(&self, id: &str, pose: Pose, press: f32, local: Vec<Node>, clip_rx: f32) -> Node {
        let (w, h) = (self.src_w, self.src_h);
        let s = pose.scale * press;
        if pose.tilt.abs() < 0.05 {
            let unit = self.unit();
            let t = Affine::translate(pose.cx, pose.cy).then(Affine::scale(s * unit, s * unit));
            return Node::group(local).clip(Clip { x: -w / 2.0, y: -h / 2.0, w, h, rx: clip_rx / unit }).transform(t).node();
        }
        let r = (clip_rx / self.unit()).min(h / 2.0);
        let edges = strip_edges(h, r);
        let mut strips = Vec::with_capacity(edges.len());
        for pair in edges.windows(2) {
            let (y0, y1) = (pair[0] - h / 2.0, pair[1] - h / 2.0);
            let (py0, _) = self.project(y0, pose.tilt);
            let (py1, _) = self.project(y1, pose.tilt);
            let (_, pm) = self.project((y0 + y1) / 2.0, pose.tilt);
            let sy = s * (py1 - py0) / (y1 - y0);
            let sx = s * pm * self.unit();
            let t = Affine::translate(pose.cx, pose.cy + s * py0).then(Affine::scale(sx, sy)).then(Affine::translate(0.0, -y0));
            let pad = 0.8 / sy.max(0.01);
            let inset = corner_inset((y0 + y1) / 2.0 + h / 2.0, h, clip_rx / self.unit());
            let strip_index = strips.len();
            strips.push(
                Node::group(local.iter().map(|n| with_suffix(n, &format!(".s{strip_index}"))).collect())
                    .clip(Clip { x: -w / 2.0 + inset, y: y0 - pad, w: w - 2.0 * inset, h: (y1 - y0) + pad * 2.0, rx: 0.0 })
                    .transform(t)
                    .node(),
            );
        }
        let _ = id;
        Node::group(strips).node()
    }

    fn slab_rect(&self, id: &str, fill: Option<crate::color::Rgb>, stroke: Option<Stroke>, grow: f32, rx: f32) -> Node {
        let (w, h) = (self.src_w, self.src_h);
        let g = grow / self.unit();
        let mut r = RectNode::new(id, Role::Centerpiece, -w / 2.0 - g, -h / 2.0 - g, w + 2.0 * g, h + 2.0 * g).rx((rx + grow) / self.unit());
        r.fill = fill;
        r.stroke = stroke.map(|s| Stroke { width: s.width / self.unit(), ..s });
        r.into()
    }

    fn watch_nodes(&self, t: f32) -> Vec<Node> {
        let pose = self.pose(t);
        let wp = &self.p.watch;
        let mut v = Vec::new();
        let case_alpha = (1.0 - 0.6 * pose.lift) * (1.0 - ease_in_out_cubic(progress(t, self.p.case_out_at, 0.45)));
        if case_alpha > 0.0 {
            let home = Pose { cx: wp.home[0], cy: wp.home[1], scale: 1.0, tilt: self.p.start_tilt, lift: 0.0 };
            let case = self.slab_rect("handoff.case", Some(self.card), Some(Stroke::solid(self.border_strong, self.stroke_w)), wp.rim, wp.radius);
            let (_, sh) = self.screen_size();
            let unit = self.unit();
            let crown = RectNode::new(
                "handoff.crown",
                Role::Centerpiece,
                self.src_w / 2.0 + wp.rim / unit - 2.0 / unit,
                -sh * 0.16 / unit,
                14.0 / unit,
                sh * 0.2 / unit,
            )
            .fill(self.card)
            .stroke(Stroke::solid(self.border_strong, self.stroke_w / unit))
            .rx(6.0 / unit);
            let well = self.slab_rect("handoff.well", Some(crate::color::Rgb(0, 0, 0)), None, 0.0, wp.radius);
            let mut case_nodes = vec![crown.into(), case];
            if pose.lift > 0.01 {
                case_nodes.push(Node::group(vec![well]).opacity(ease_out_cubic(pose.lift * 2.0)).node());
            }
            let unclipped = self.placed_unclipped(home, case_nodes);
            v.push(Node::group(vec![unclipped]).opacity(case_alpha).node());
        }
        let press = self.press(t);
        if pose.lift > 0.01 {
            let layers = (self.p.depth as f32 * pose.lift).round() as usize;
            for i in (1..=layers).rev() {
                let off = i as f32 * 2.2 * pose.scale;
                let edge = if i == layers { Some(Stroke::solid(self.border, self.stroke_w)) } else { None };
                let slab = self.slab_rect(&format!("handoff.slab{i}"), Some(self.card), edge, 2.0, wp.radius);
                let mut sp = pose;
                sp.cy += off;
                sp.scale *= 1.0 - i as f32 * 0.0025;
                v.push(self.placed_unclipped_press(sp, press, vec![slab]));
            }
        }
        let content = self.content(t);
        v.push(self.placed("handoff.screen", pose, press, content, wp.radius));
        let pulse = self.pulse(t);
        if pulse > 0.0 && pose.tilt.abs() < 0.05 {
            let ring = self.slab_rect("handoff.pulse", None, Some(Stroke::solid(self.accent, 5.0)), 6.0 + 10.0 * (1.0 - pulse), wp.radius);
            v.push(Node::group(vec![self.placed_unclipped_press(pose, press, vec![ring])]).opacity(pulse).node());
        }
        v
    }

    fn placed_unclipped(&self, pose: Pose, local: Vec<Node>) -> Node {
        self.placed_unclipped_press(pose, 1.0, local)
    }

    fn placed_unclipped_press(&self, pose: Pose, press: f32, local: Vec<Node>) -> Node {
        let s = pose.scale * press * self.unit();
        let (_, pm) = self.project(0.0, pose.tilt);
        let (top, _) = self.project(-self.src_h / 2.0, pose.tilt);
        let (bot, _) = self.project(self.src_h / 2.0, pose.tilt);
        let sy = (bot - top) / (self.src_h * self.unit());
        let t = Affine::translate(pose.cx, pose.cy + pose.scale * press * (top + bot) / 2.0).then(Affine::scale(s * pm, s * sy));
        Node::group(local).transform(t).node()
    }

    fn press(&self, t: f32) -> f32 {
        let mut s = 1.0;
        for &at in &self.p.pulses {
            let d = t - at;
            if (0.0..0.6).contains(&d) {
                let down = ease_out_cubic(progress(d, 0.0, 0.1));
                let up = spring_critical(d - 0.1, 14.0);
                s *= 1.0 - 0.035 * (down - up).max(0.0);
            }
        }
        s
    }

    fn pulse(&self, t: f32) -> f32 {
        self.p
            .pulses
            .iter()
            .map(|&at| ease_out_cubic(progress(t, at + 0.05, 0.15)) * (1.0 - ease_in_out_cubic(progress(t, at + 0.45, 0.5))))
            .fold(0.0, f32::max)
    }

    fn phone_map(&self, crop: [f32; 4]) -> [f32; 4] {
        let [px, py, pw, _] = self.phone_crop;
        let [dx, dy, dw, _] = self.phone_dest;
        let k = dw / pw;
        [dx + (crop[0] - px) * k, dy + (crop[1] - py) * k, crop[2] * k, crop[3] * k]
    }

    fn phone_image(&self, id: &str, m: &Media, opacity: f32) -> Node {
        self.phone_image_shifted(id, m, opacity, [0.0, 0.0])
    }

    fn phone_reveal(&self, id: &str, m: &Media, opacity: f32, crop: [f32; 4], offset: [f32; 2]) -> Node {
        let r = self.phone_map(crop);
        Node::group(vec![self.phone_image_shifted(id, m, 1.0, offset)]).clip(Clip { x: r[0], y: r[1], w: r[2], h: r[3], rx: 0.0 }).opacity(opacity).node()
    }

    fn phone_image_shifted(&self, id: &str, m: &Media, opacity: f32, offset: [f32; 2]) -> Node {
        let [px, py, pw, _] = self.phone_crop;
        let [dx, dy, dw, _] = self.phone_dest;
        let k = dw / pw;
        ImageNode {
            id: id.to_string(),
            role: Role::Capture,
            media: m.name.clone(),
            x: dx - (px + offset[0]) * k,
            y: dy - (py + offset[1]) * k,
            w: m.w * k,
            h: m.h * k,
            opacity,
            mips: false,
            video_start: None,
        }
        .into()
    }

    fn phone_nodes(&self, t: f32) -> Vec<Node> {
        let (Some(ph), Some(before), Some(after)) = (&self.p.phone, &self.phone_before, &self.phone_after) else {
            return Vec::new();
        };
        let shown = ease_out_cubic(progress(t, ph.enter_at, 0.55)) * (1.0 - ease_in_out_cubic(progress(t, ph.exit_at, 0.45)));
        if shown <= 0.0 {
            return Vec::new();
        }
        let grow = lerp(0.92, 1.0, spring_critical(t - ph.enter_at, 8.0));
        let [dx, dy, dw, dh] = self.phone_dest;
        let mut kids = vec![self.phone_image("handoff.phone.before", before, 1.0)];
        for (i, f) in self.p.flights.iter().enumerate() {
            let a = ease_out_cubic(progress(t, f.at + f.dur, 0.22));
            if a > 0.0 {
                kids.push(self.phone_reveal(&format!("handoff.phone.row{i}"), after, a, f.to_crop, f.reveal_offset));
            }
        }
        for (i, r) in ph.reveals.iter().enumerate() {
            let a = ease_out_cubic(progress(t, r.at, 0.3));
            if a > 0.0 {
                kids.push(self.phone_reveal(&format!("handoff.phone.reveal{i}"), after, a, r.crop, r.offset));
            }
        }
        if let Some(all) = ph.reveal_all_at {
            let a = ease_in_out_cubic(progress(t, all, 0.4));
            if a > 0.0 {
                kids.push(self.phone_image("handoff.phone.after", after, a));
            }
        }
        let body = Node::group(kids).clip(Clip { x: dx, y: dy, w: dw, h: dh, rx: ph.radius }).node();
        let frame = RectNode::new("handoff.phone.border", Role::Centerpiece, dx, dy, dw, dh).stroke(Stroke::solid(self.border_strong, self.stroke_w)).rx(ph.radius);
        vec![Node::group(vec![body, frame.into()]).opacity(shown).transform(Affine::scale_about(grow, grow, dx + dw / 2.0, dy + dh / 2.0)).node()]
    }

    fn flight_nodes(&self, t: f32) -> Vec<Node> {
        let mut v = Vec::new();
        for (i, f) in self.p.flights.iter().enumerate() {
            let d = t - f.at;
            if d < 0.0 || d > f.dur + 0.7 {
                continue;
            }
            let pose = self.pose(f.at);
            let s = pose.scale * self.unit();
            let m = &self.flight_media[i];
            let k = self.src_w / m.crop[2];
            let src = [
                pose.cx + ((f.from_crop[0] - m.crop[0]) * k - self.src_w / 2.0) * s,
                pose.cy + ((f.from_crop[1] - m.crop[1]) * k - self.src_h / 2.0) * s,
                f.from_crop[2] * k * s,
                f.from_crop[3] * k * s,
            ];
            let dst_row = self.phone_map(f.to_crop);
            let dst_h = dst_row[3].min(dst_row[2] * f.from_crop[3] / f.from_crop[2]);
            let dst_w = dst_h * f.from_crop[2] / f.from_crop[3];
            let dst = [dst_row[0] + (dst_row[2] - dst_w) / 2.0, dst_row[1] + (dst_row[3] - dst_h) / 2.0, dst_w, dst_h];
            let k = ease_in_out_cubic(progress(d, 0.0, f.dur));
            let (sx, sy) = (src[0] + src[2] / 2.0, src[1] + src[3] / 2.0);
            let (ex, ey) = (dst[0] + dst[2] / 2.0, dst[1] + dst[3] / 2.0);
            let (mx, my) = ((sx + ex) / 2.0, (sy + ey) / 2.0 - f.arc);
            let u = 1.0 - k;
            let cxp = u * u * sx + 2.0 * u * k * mx + k * k * ex;
            let cyp = u * u * sy + 2.0 * u * k * my + k * k * ey;
            let w = lerp(src[2], dst[2], k);
            let h = lerp(src[3], dst[3], k);
            let swell = 1.0 + 0.16 * (std::f32::consts::PI * k).sin();
            let land = d - f.dur;
            let bounce = if land > 0.0 { 1.0 + 0.09 * (-7.0 * land).exp() * (17.0 * land).sin() } else { 1.0 };
            let lift_off = ease_out_cubic(progress(d, 0.0, 0.12));
            let gone = ease_in_out_cubic(progress(land, 0.3, 0.3));
            let alpha = lift_off * (1.0 - gone);
            if alpha <= 0.0 {
                continue;
            }
            let scale = swell * bounce;
            let px = w / f.from_crop[2];
            let img = ImageNode {
                id: format!("handoff.chip{i}.image"),
                role: Role::Capture,
                media: m.name.clone(),
                x: -w / 2.0 - f.from_crop[0] * px,
                y: -h / 2.0 - f.from_crop[1] * px,
                w: m.w * px,
                h: m.h * px,
                opacity: 1.0,
                mips: false,
                video_start: None,
            };
            let rx = 14.0;
            let body = Node::group(vec![img.into()]).clip(Clip { x: -w / 2.0, y: -h / 2.0, w, h, rx }).node();
            let edge = RectNode::new(format!("handoff.chip{i}.edge"), Role::Centerpiece, -w / 2.0, -h / 2.0, w, h).stroke(Stroke::solid(self.accent, 3.0)).rx(rx);
            let tr = Affine::translate(cxp, cyp).then(Affine::scale(scale, scale));
            v.push(Node::group(vec![body, edge.into()]).opacity(alpha).transform(tr).node());
        }
        v
    }
}

/// A copy of `node` whose ids all end in `suffix`, so each strip is tracked on its own.
fn with_suffix(node: &Node, suffix: &str) -> Node {
    match node {
        Node::Rect(r) => Node::Rect(RectNode { id: format!("{}{suffix}", r.id), ..r.clone() }),
        Node::Image(i) => Node::Image(ImageNode { id: format!("{}{suffix}", i.id), ..i.clone() }),
        Node::Group(g) => Node::Group(crate::display::GroupNode { children: g.children.iter().map(|c| with_suffix(c, suffix)).collect(), ..g.clone() }),
        other => other.clone(),
    }
}

/// Strip edges from 0 to `h`: fine inside the rounded corners, coarse between them.
fn strip_edges(h: f32, r: f32) -> Vec<f32> {
    let mut v = Vec::new();
    for i in 0..CORNER_STRIPS {
        v.push(r * i as f32 / CORNER_STRIPS as f32);
    }
    for i in 0..BODY_STRIPS {
        v.push(r + (h - 2.0 * r) * i as f32 / BODY_STRIPS as f32);
    }
    for i in 0..=CORNER_STRIPS {
        v.push(h - r + r * i as f32 / CORNER_STRIPS as f32);
    }
    v
}

/// How far a rounded rect of height `h` and corner radius `r` is inset at `y` from its top.
fn corner_inset(y: f32, h: f32, r: f32) -> f32 {
    let d = y.min(h - y);
    if d >= r || r <= 0.0 {
        return 0.0;
    }
    let dy = r - d.max(0.0);
    r - (r * r - dy * dy).max(0.0).sqrt()
}

impl Centerpiece for DeviceHandoff {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = self.phone_nodes(t);
        v.extend(self.watch_nodes(t));
        v.extend(self.flight_nodes(t));
        v
    }
}
