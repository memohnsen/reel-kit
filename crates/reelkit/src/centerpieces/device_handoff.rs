//! # device-handoff
//!
//! A real watch capture sits inside a device frame (an official product bezel
//! image, or a plain rounded screen when none is given). The whole device lifts
//! toward the viewer in 3D: it tilts up from lying back to facing the camera and
//! grows, drawn in perspective strips so the far edge really narrows. The screen
//! steps through real watch frames in place (crossfades), a short press marks a
//! set being saved, then the watch glides aside, a real phone capture (in its own
//! bezel) rises in beside it, and crops of each logged set fly from the watch to
//! the matching phone row on an arc, swell toward the viewer mid flight and land
//! with a small bounce, revealing the phone's after-capture row by row.
//!
//! Bezels are composited, never altered: captures go under the bezel's screen
//! opening and the bezel image is drawn whole on top.
//!
//! When to use: one device hands something to another (watch to phone, phone
//! to console); "logged here, lands there".
//!
//! ## How to remix
//! - `watch.home`, `watch.width`: where the watch starts and how wide its frame is.
//! - `watch.bezel`, `watch.screen`: a device image and the screen opening in it
//!   (`[x, y, w, h]` in bezel pixels); without them the screen is drawn bare.
//!   `watch.radius` / `phone.radius` round the capture to the opening's corners.
//! - `screens`: watch frames by id, each a media ref or `{media, crop?, mask?}`;
//!   `masks` are `[x, y, w, h]` capture regions painted black (a stray status icon).
//! - `keys`: the watch's glides `{at, dur, cx, cy, scale, tilt}`; `tilt` in degrees
//!   (top away from the viewer). `startTilt` is the tilt before the first key.
//! - `show`: which watch frame is on screen from when `{at, screen, fade}`.
//! - `pulses`: times of the log press.
//! - `phone`: `{before, after, bezel?, screen?, crop?, rect: [x, y, w], enterAt,
//!   exitAt, reveals: [{at, crop, offset}]}`; `rect` places the whole device.
//! - `flights`: `{at, dur, from, fromCrop, toCrop, revealOffset, arc}`; crops in
//!   capture pixels.
//! - `focal`: perspective strength (smaller is stronger).

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Clip, GroupNode, ImageNode, Node, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, spring_critical};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const STRIPS: usize = 72;
pub const BLACK: Rgb = Rgb(0, 0, 0);

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "device-handoff",
    brands: &[BrandId::Atlas],
    summary: "device-handoff: a real watch in its bezel lifts toward the viewer in 3D, then logged-set crops fly on an arc to the phone and land with a bounce",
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
fn d_focal() -> f32 {
    1000.0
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
    #[serde(default)]
    bezel: Option<String>,
    #[serde(default)]
    screen: Option<[f32; 4]>,
    #[serde(default = "d_radius")]
    radius: f32,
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
struct Reveal {
    at: f32,
    crop: [f32; 4],
    #[serde(default)]
    offset: [f32; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneP {
    before: String,
    after: String,
    #[serde(default)]
    bezel: Option<String>,
    #[serde(default)]
    screen: Option<[f32; 4]>,
    #[serde(default)]
    crop: Option<[f32; 4]>,
    rect: [f32; 3],
    enter_at: f32,
    #[serde(default = "d_never")]
    exit_at: f32,
    #[serde(default)]
    reveals: Vec<Reveal>,
    #[serde(default = "d_phone_radius")]
    radius: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum ScreenRef {
    Plain(String),
    Cropped {
        media: String,
        #[serde(default)]
        crop: Option<[f32; 4]>,
        #[serde(default)]
        masks: Vec<[f32; 4]>,
    },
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
    #[serde(default)]
    phone: Option<PhoneP>,
    #[serde(default)]
    flights: Vec<Flight>,
    #[serde(default = "d_focal")]
    focal: f32,
}

#[derive(Clone, Debug)]
struct Media {
    name: String,
    w: f32,
    h: f32,
    crop: [f32; 4],
    masks: Vec<[f32; 4]>,
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    cx: f32,
    cy: f32,
    scale: f32,
    tilt: f32,
}

/// A device: an optional bezel image of `frame` size with a screen opening.
#[derive(Clone, Debug)]
struct Device {
    bezel: Option<Media>,
    frame: [f32; 2],
    screen: [f32; 4],
    radius: f32,
}

impl Device {
    /// A capture placed so its `crop` fills the screen opening, in frame pixels.
    fn capture(&self, id: &str, m: &Media, opacity: f32, offset: [f32; 2]) -> Node {
        let [sx, sy, sw, _] = self.screen;
        let k = sw / m.crop[2];
        let mut kids: Vec<Node> = vec![RectNode::new(format!("{id}.black"), Role::Centerpiece, sx, sy, sw, self.screen[3]).fill(BLACK).into()];
        kids.push(
            ImageNode {
                id: id.to_string(),
                role: Role::Capture,
                media: m.name.clone(),
                x: sx - (m.crop[0] + offset[0]) * k,
                y: sy - (m.crop[1] + offset[1]) * k,
                w: m.w * k,
                h: m.h * k,
                opacity: 1.0,
                mips: false,
                video_start: None,
            }
            .into(),
        );
        for (i, r) in m.masks.iter().enumerate() {
            let x = sx + (r[0] - m.crop[0] - offset[0]) * k;
            let y = sy + (r[1] - m.crop[1] - offset[1]) * k;
            kids.push(RectNode::new(format!("{id}.mask{i}"), Role::Centerpiece, x, y, r[2] * k, r[3] * k).fill(BLACK).into());
        }
        Node::group(kids).clip(Clip { x: sx, y: sy, w: sw, h: self.screen[3], rx: self.radius }).opacity(opacity).node()
    }

    /// A capture region (capture pixels) mapped into frame pixels.
    fn map(&self, m: &Media, crop: [f32; 4]) -> [f32; 4] {
        let k = self.screen[2] / m.crop[2];
        [self.screen[0] + (crop[0] - m.crop[0]) * k, self.screen[1] + (crop[1] - m.crop[1]) * k, crop[2] * k, crop[3] * k]
    }

    fn bezel_node(&self, id: &str) -> Option<Node> {
        self.bezel.as_ref().map(|b| {
            ImageNode {
                id: id.to_string(),
                role: Role::Capture,
                media: b.name.clone(),
                x: 0.0,
                y: 0.0,
                w: self.frame[0],
                h: self.frame[1],
                opacity: 1.0,
                mips: false,
                video_start: None,
            }
            .into()
        })
    }
}

#[derive(Debug)]
pub struct DeviceHandoff {
    p: Params,
    screens: BTreeMap<String, Media>,
    watch: Device,
    phone: Option<(Device, Media, Media, [f32; 4])>,
    flight_media: Vec<Media>,
    accent: Rgb,
    border_strong: Rgb,
    stroke_w: f32,
}

fn media(cx: &BuildCx, reference: &str) -> Result<Media> {
    let e = cx.media(reference)?;
    let (w, h) = (e.w as f32, e.h as f32);
    Ok(Media { name: e.name.clone(), w, h, crop: [0.0, 0.0, w, h], masks: Vec::new() })
}

fn device(cx: &BuildCx, bezel: &Option<String>, screen: Option<[f32; 4]>, first: &Media, radius: f32) -> Result<Device> {
    match (bezel, screen) {
        (Some(b), Some(s)) => {
            let m = media(cx, b)?;
            Ok(Device { frame: [m.w, m.h], bezel: Some(m), screen: s, radius })
        }
        (Some(_), None) => bail!("a bezel needs its screen opening [x, y, w, h]"),
        (None, _) => Ok(Device { bezel: None, frame: [first.crop[2], first.crop[3]], screen: [0.0, 0.0, first.crop[2], first.crop[3]], radius }),
    }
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
            ScreenRef::Cropped { media: r, crop, masks } => {
                let m = media(cx, r)?;
                Media { crop: crop.unwrap_or(m.crop), masks: masks.clone(), ..m }
            }
        };
        screens.insert(id.clone(), m);
    }
    for s in &p.show {
        if !screens.contains_key(&s.screen) {
            bail!("show names unknown screen {}", s.screen);
        }
    }
    let first = screens.values().next().cloned().expect("screens is not empty");
    let watch = device(cx, &p.watch.bezel, p.watch.screen, &first, p.watch.radius)?;
    let aspect = watch.screen[2] / watch.screen[3];
    for (id, m) in &screens {
        if (m.crop[2] / m.crop[3] - aspect).abs() > 0.01 {
            bail!("watch screen {id} does not match the screen opening's aspect ratio");
        }
    }
    let phone = match &p.phone {
        Some(ph) => {
            let before = media(cx, &ph.before)?;
            let before = Media { crop: ph.crop.unwrap_or(before.crop), ..before };
            let after = Media { crop: before.crop, ..media(cx, &ph.after)? };
            let dev = device(cx, &ph.bezel, ph.screen, &before, ph.radius)?;
            let [x, y, w] = ph.rect;
            let h = w * dev.frame[1] / dev.frame[0];
            if x + w > SAFE_RIGHT || y + h > SAFE_BOTTOM || y < SAFE_TOP {
                bail!("phone rect [{x}, {y}, {w}, {h:.0}] leaves the safe area");
            }
            Some((dev, before, after, [x, y, w, h]))
        }
        None => None,
    };
    let mut flight_media = Vec::new();
    for f in &p.flights {
        match screens.get(&f.from) {
            Some(m) => flight_media.push(m.clone()),
            None => bail!("flight from unknown screen {}", f.from),
        }
        if phone.is_none() {
            bail!("flights need a phone");
        }
    }
    let c = &cx.tokens.colors;
    Ok(Box::new(DeviceHandoff {
        screens,
        watch,
        phone,
        flight_media,
        accent: c.accent,
        border_strong: c.border_strong,
        stroke_w: cx.tokens.tile.stroke_width,
        p,
    }))
}

/// A copy of `node` whose ids all end in `suffix`, so each strip is tracked on its own.
fn with_suffix(node: &Node, suffix: &str) -> Node {
    match node {
        Node::Rect(r) => Node::Rect(RectNode { id: format!("{}{suffix}", r.id), ..r.clone() }),
        Node::Image(i) => Node::Image(ImageNode { id: format!("{}{suffix}", i.id), ..i.clone() }),
        Node::Group(g) => Node::Group(GroupNode { children: g.children.iter().map(|c| with_suffix(c, suffix)).collect(), ..g.clone() }),
        other => other.clone(),
    }
}

impl DeviceHandoff {
    fn pose(&self, t: f32) -> Pose {
        let mut pose = Pose { cx: self.p.watch.home[0], cy: self.p.watch.home[1], scale: 1.0, tilt: self.p.start_tilt };
        for k in &self.p.keys {
            let e = ease_in_out_cubic(progress(t, k.at, k.dur));
            if e <= 0.0 {
                break;
            }
            pose = Pose { cx: lerp(pose.cx, k.cx, e), cy: lerp(pose.cy, k.cy, e), scale: lerp(pose.scale, k.scale, e), tilt: lerp(pose.tilt, k.tilt, e) };
        }
        pose
    }

    /// Canvas pixels per frame pixel at scale 1.
    fn unit(&self) -> f32 {
        self.p.watch.width / self.watch.frame[0]
    }

    /// The watch's local nodes in frame pixels: crossfaded real frames, then the bezel.
    fn watch_local(&self, t: f32) -> Vec<Node> {
        let mut layers: Vec<(&str, f32)> = Vec::new();
        for s in &self.p.show {
            if t < s.at {
                break;
            }
            layers.push((&s.screen, ease_in_out_cubic(progress(t, s.at, s.fade))));
        }
        if layers.is_empty() {
            layers.push((&self.p.show[0].screen, 1.0));
        }
        let first_full = layers.iter().rposition(|(_, a)| *a >= 1.0).unwrap_or(0);
        let mut v: Vec<Node> = layers[first_full..]
            .iter()
            .enumerate()
            .map(|(i, (id, a))| self.watch.capture(&format!("handoff.watch.screen{i}"), &self.screens[*id], if i == 0 { 1.0 } else { *a }, [0.0, 0.0]))
            .collect();
        v.extend(self.watch.bezel_node("handoff.watch.bezel"));
        v
    }

    /// Projected y (canvas px at scale 1, relative to centre) and horizontal scale of local row `y`.
    fn project(&self, y: f32, tilt_deg: f32) -> (f32, f32) {
        let (s, c) = tilt_deg.to_radians().sin_cos();
        let f = self.p.focal;
        let ys = y * self.unit();
        let p = f / (f - ys * s);
        (ys * c * p, p)
    }

    /// Place frame-pixel nodes by `pose`; tilted poses are cut into perspective strips.
    fn placed(&self, pose: Pose, press: f32, local: Vec<Node>) -> Node {
        let [fw, fh] = self.watch.frame;
        let s = pose.scale * press;
        let unit = self.unit();
        let centred = Affine::translate(-fw / 2.0, -fh / 2.0);
        if pose.tilt.abs() < 0.05 {
            let t = Affine::translate(pose.cx, pose.cy).then(Affine::scale(s * unit, s * unit)).then(centred);
            return Node::group(local).transform(t).node();
        }
        let mut strips = Vec::with_capacity(STRIPS);
        for i in 0..STRIPS {
            let y0 = -fh / 2.0 + fh * i as f32 / STRIPS as f32;
            let y1 = -fh / 2.0 + fh * (i + 1) as f32 / STRIPS as f32;
            let (py0, _) = self.project(y0, pose.tilt);
            let (py1, _) = self.project(y1, pose.tilt);
            let (_, pm) = self.project((y0 + y1) / 2.0, pose.tilt);
            let sy = s * (py1 - py0) / (y1 - y0);
            let sx = s * pm * unit;
            let t = Affine::translate(pose.cx, pose.cy + s * py0).then(Affine::scale(sx, sy)).then(Affine::translate(0.0, -y0)).then(centred);
            let pad = 0.8 / sy.max(0.01);
            strips.push(
                Node::group(local.iter().map(|n| with_suffix(n, &format!(".s{i}"))).collect())
                    .clip(Clip { x: 0.0, y: y0 + fh / 2.0 - pad, w: fw, h: (y1 - y0) + pad * 2.0, rx: 0.0 })
                    .transform(t)
                    .node(),
            );
        }
        Node::group(strips).node()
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

    fn watch_nodes(&self, t: f32) -> Vec<Node> {
        vec![self.placed(self.pose(t), self.press(t), self.watch_local(t))]
    }

    fn phone_nodes(&self, t: f32) -> Vec<Node> {
        let (Some(ph), Some((dev, before, after, dest))) = (&self.p.phone, &self.phone) else {
            return Vec::new();
        };
        let shown = ease_out_cubic(progress(t, ph.enter_at, 0.55)) * (1.0 - ease_in_out_cubic(progress(t, ph.exit_at, 0.45)));
        if shown <= 0.0 {
            return Vec::new();
        }
        let mut kids = vec![dev.capture("handoff.phone.before", before, 1.0, [0.0, 0.0])];
        let mut reveal = |id: String, a: f32, crop: [f32; 4], offset: [f32; 2]| {
            if a > 0.0 {
                let r = dev.map(before, crop);
                kids.push(Node::group(vec![dev.capture(&id, after, 1.0, offset)]).clip(Clip { x: r[0], y: r[1], w: r[2], h: r[3], rx: 0.0 }).opacity(a).node());
            }
        };
        for (i, f) in self.p.flights.iter().enumerate() {
            reveal(format!("handoff.phone.row{i}"), ease_out_cubic(progress(t, f.at + f.dur, 0.22)), f.to_crop, f.reveal_offset);
        }
        for (i, r) in ph.reveals.iter().enumerate() {
            reveal(format!("handoff.phone.reveal{i}"), ease_out_cubic(progress(t, r.at, 0.3)), r.crop, r.offset);
        }
        match dev.bezel_node("handoff.phone.bezel") {
            Some(b) => kids.push(b),
            None => {
                let [_, _, w, h] = dev.screen;
                kids.push(RectNode::new("handoff.phone.border", Role::Centerpiece, 0.0, 0.0, w, h).stroke(Stroke::solid(self.border_strong, self.stroke_w)).rx(ph.radius).into());
            }
        }
        let k = dest[2] / dev.frame[0];
        let grow = lerp(0.92, 1.0, spring_critical(t - ph.enter_at, 8.0));
        let place = Affine::scale_about(grow, grow, dest[0] + dest[2] / 2.0, dest[1] + dest[3] / 2.0).then(Affine::translate(dest[0], dest[1])).then(Affine::scale(k, k));
        vec![Node::group(kids).opacity(shown).transform(place).node()]
    }

    fn phone_canvas(&self, crop: [f32; 4]) -> [f32; 4] {
        let (dev, before, _, dest) = self.phone.as_ref().expect("flights need a phone");
        let r = dev.map(before, crop);
        let k = dest[2] / dev.frame[0];
        [dest[0] + r[0] * k, dest[1] + r[1] * k, r[2] * k, r[3] * k]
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
            let local = self.watch.map(m, f.from_crop);
            let [fw, fh] = self.watch.frame;
            let src = [pose.cx + (local[0] - fw / 2.0) * s, pose.cy + (local[1] - fh / 2.0) * s, local[2] * s, local[3] * s];
            let row = self.phone_canvas(f.to_crop);
            let dst_h = row[3].min(row[2] * f.from_crop[3] / f.from_crop[2]);
            let dst_w = dst_h * f.from_crop[2] / f.from_crop[3];
            let dst = [row[0] + (row[2] - dst_w) / 2.0, row[1] + (row[3] - dst_h) / 2.0, dst_w, dst_h];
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
            let alpha = ease_out_cubic(progress(d, 0.0, 0.12)) * (1.0 - ease_in_out_cubic(progress(land, 0.3, 0.3)));
            if alpha <= 0.0 {
                continue;
            }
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
            let tr = Affine::translate(cxp, cyp).then(Affine::scale(swell * bounce, swell * bounce));
            v.push(Node::group(vec![body, edge.into()]).opacity(alpha).transform(tr).node());
        }
        v
    }
}

impl Centerpiece for DeviceHandoff {
    fn clicks(&self) -> Vec<f32> {
        self.p.pulses.clone()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = self.phone_nodes(t);
        v.extend(self.watch_nodes(t));
        v.extend(self.flight_nodes(t));
        v
    }
}
