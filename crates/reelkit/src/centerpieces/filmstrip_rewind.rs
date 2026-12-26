//! # filmstrip-rewind
//!
//! A history told as film. A blur of sheet tabs (kit-drawn, neutral) flicks
//! past and gives way to a real editor capture, which steps through real
//! frames (typing, hover) while an eased camera moves over it. A cursor clicks,
//! the editor steps aside and a real panel capture slides in beside it. Then
//! the panel's entries come loose as film: each entry is a real crop of one
//! session (one frame per session), the frames spread apart onto a film band
//! with moving sprocket rails, and the strip rewinds through them with motion
//! blur, holding on chosen frames. It winds back, stops on one frame, which
//! docks above the editor while real "after" frames settle row by row.
//!
//! Every pixel of the app is a capture; the kit draws only the tabs, the film
//! band, the rails, the cursor and borders, all in token colours.
//!
//! When to use: "look back through past X, then act on the last one".
//!
//! ## How to remix
//! - `tabs`: `{y, until, labels, headers, open, clicks: [{at, tab}], cursorFrom}`:
//!   a sheet (column `headers`, cells as neutral bars, never data) above a row
//!   of tabs on baseline `y`; the pointer starts at `cursorFrom` and clicks
//!   each tab in turn, which opens it; all gone by `until`. `gridTop` is the
//!   sheet's top edge.
//! - `editor`: a capture layer. `frames: [{at, media, fade?}]` (which real frame
//!   shows from when, optional crossfade), `keys: [{at, dur, x, y, w, crop,
//!   opacity}]` (the first key sets every field; later keys ease the fields they
//!   name over `dur`; `crop` is the camera in capture pixels, the height follows
//!   the crop's aspect), `pops: [{at, media, rect}]` (a region of a real frame
//!   settles in with a small scale pop).
//! - `cursor`: `{from, to, at, arrive, press, out}` in canvas pixels and seconds.
//! - `panel`: a capture layer like `editor` that is clipped at x=960 (so it can
//!   slide in from the right edge), plus `entryOrigin` (where the first entry's
//!   top-left sits in the panel capture) and `listTop` (capture y where its list
//!   starts).
//! - `strip`: `frames` (one capture per session, newest first), `at` and
//!   `formFor` (the panel becomes film), `x`, `w`, `rail`, `gap`, `view` [top,
//!   bottom], `focusY`, `moves: [{at, dur, to}]` (rewind to frame index `to`),
//!   `dock: {at, dur, x, y, w}` (the focused frame docks there), `blur`
//!   (shutter, 0 to 1), `falloff` (how much frames away from focus dim).

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Clip, GroupNode, ImageNode, Node, PathBuilder, RectNode, Role, Stroke, TextNode, TextStyle, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep};
use crate::text::FontBook;
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "filmstrip-rewind",
    brands: &[BrandId::Atlas],
    summary: "filmstrip-rewind: real history entries come loose from their panel as film frames, one per session, rewind with motion blur and stop on one, which docks above the editor as the next one is written",
    default_duration: 13.0,
    build,
};

const FPS: f32 = 30.0;
const TAB_H: f32 = 70.0;
const TAB_PAD: f32 = 30.0;
const TAB_GAP: f32 = 8.0;
const TAB_SIZE: f32 = 30.0;
const POP_FOR: f32 = 0.38;
/// Inner padding of a film frame, as a share of its width.
const PAD: f32 = 0.028;

fn d_zero() -> f32 {
    0.0
}
fn d_form() -> f32 {
    0.6
}
fn d_rail() -> f32 {
    52.0
}
fn d_gap() -> f32 {
    34.0
}
fn d_blur() -> f32 {
    0.85
}
fn d_falloff() -> f32 {
    0.55
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Move {
    at: f32,
    dur: f32,
    #[serde(default)]
    to: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TabsP {
    y: f32,
    until: f32,
    labels: Vec<String>,
    #[serde(default)]
    headers: Vec<String>,
    #[serde(default)]
    clicks: Vec<Click>,
    #[serde(default)]
    open: usize,
    cursor_from: [f32; 2],
    grid_top: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Click {
    at: f32,
    tab: usize,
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
    opacity: Option<f32>,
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
    #[serde(default)]
    pops: Vec<Pop>,
    entry_origin: Option<[f32; 2]>,
    list_top: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorP {
    from: [f32; 2],
    to: [f32; 2],
    at: f32,
    arrive: f32,
    press: f32,
    out: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DockP {
    at: f32,
    dur: f32,
    x: f32,
    y: f32,
    w: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StripP {
    frames: Vec<String>,
    at: f32,
    #[serde(default = "d_form")]
    form_for: f32,
    x: f32,
    w: f32,
    #[serde(default = "d_rail")]
    rail: f32,
    #[serde(default = "d_gap")]
    gap: f32,
    view: [f32; 2],
    focus_y: f32,
    #[serde(default)]
    moves: Vec<Move>,
    dock: Option<DockP>,
    #[serde(default = "d_blur")]
    blur: f32,
    #[serde(default = "d_falloff")]
    falloff: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    tabs: Option<TabsP>,
    editor: LayerP,
    cursor: Option<CursorP>,
    panel: LayerP,
    strip: StripP,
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
    opacity: f32,
}

impl Pose {
    fn k(&self) -> f32 {
        self.w / self.crop[2]
    }
    fn h(&self) -> f32 {
        self.crop[3] * self.k()
    }
    /// Capture pixels to canvas.
    fn map(&self, r: [f32; 4]) -> [f32; 4] {
        let k = self.k();
        [self.x + (r[0] - self.crop[0]) * k, self.y + (r[1] - self.crop[1]) * k, r[2] * k, r[3] * k]
    }
}

/// Where the film frames sit: left edge, width, gap, the top of frame `s` and the clip.
#[derive(Clone, Copy, Debug)]
struct StripPose {
    fx: f32,
    fw: f32,
    gap: f32,
    anchor: f32,
    clip: [f32; 4],
    film: f32,
    pad: f32,
}

#[derive(Debug)]
pub struct FilmstripRewind {
    p: Params,
    media: BTreeMap<String, Src>,
    tab_widths: Vec<f32>,
    label_weight: u16,
    c: Colors,
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    ink: Rgb,
    secondary: Rgb,
    card: Rgb,
    border_strong: Rgb,
    canvas: Rgb,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let mut media = BTreeMap::new();
    let mut need = |r: &str| -> Result<()> {
        if !media.contains_key(r) {
            let e = cx.media(r)?;
            media.insert(r.to_string(), Src { name: e.name.clone(), w: e.w as f32, h: e.h as f32 });
        }
        Ok(())
    };
    for (name, l) in [("editor", &p.editor), ("panel", &p.panel)] {
        if l.frames.is_empty() || l.keys.is_empty() {
            bail!("{name} needs frames and keys");
        }
        let k0 = &l.keys[0];
        if k0.x.is_none() || k0.y.is_none() || k0.w.is_none() || k0.crop.is_none() {
            bail!("{name}: the first key must set x, y, w and crop");
        }
        if l.keys.windows(2).any(|w| w[1].at < w[0].at + w[0].dur - 1e-3) || l.frames.windows(2).any(|w| w[1].at < w[0].at) {
            bail!("{name}: keys and frames must be in time order and must not overlap");
        }
        for f in &l.frames {
            need(&f.media)?;
        }
        for pop in &l.pops {
            need(&pop.media)?;
        }
    }
    if p.panel.entry_origin.is_none() || p.panel.list_top.is_none() {
        bail!("panel needs entryOrigin and listTop");
    }
    if let Some(tb) = &p.tabs {
        if tb.clicks.iter().any(|c| c.tab >= tb.labels.len()) || tb.open >= tb.labels.len().max(1) {
            bail!("tabs: a click names a tab that is not in labels");
        }
    }
    if p.strip.frames.is_empty() {
        bail!("strip needs frames");
    }
    for f in &p.strip.frames {
        need(f)?;
    }
    for m in &p.strip.moves {
        if m.to < 0.0 || m.to > (p.strip.frames.len() - 1) as f32 {
            bail!("strip move to {} is outside 0..{}", m.to, p.strip.frames.len() - 1);
        }
    }
    let s = &p.strip;
    if s.x < 0.0 || s.x + s.w > SAFE_RIGHT || s.view[0] < SAFE_TOP || s.view[1] > SAFE_BOTTOM {
        bail!("strip [{}, {}, {}, {}] leaves the safe area", s.x, s.view[0], s.x + s.w, s.view[1]);
    }
    let label_weight = cx.fonts.resolve_weight(cx.tokens.font.label_weight);
    let tab_widths = p
        .tabs
        .as_ref()
        .map(|t| t.labels.iter().map(|l| cx.fonts.width(l, TAB_SIZE, label_weight, 0.0) + 2.0 * TAB_PAD).collect::<Vec<f32>>())
        .unwrap_or_default();
    let tabs_w: f32 = tab_widths.iter().map(|w| w + TAB_GAP).sum();
    if tabs_w > SAFE_RIGHT - 20.0 - 100.0 + TAB_GAP {
        bail!("tabs: the labels need {tabs_w:.0} px; at most {:.0} fit", SAFE_RIGHT - 120.0);
    }
    let c = &cx.tokens.colors;
    let me = FilmstripRewind {
        media,
        tab_widths,
        label_weight,
        c: Colors { ink: c.ink, secondary: c.secondary, card: c.card, border_strong: c.border_strong, canvas: c.canvas },
        p,
    };
    // Every resting pose of the editor must stay inside the safe area.
    for key in &me.p.editor.keys {
        let pose = me.pose(&me.p.editor, key.at + key.dur);
        if pose.opacity > 0.01 && (pose.y < SAFE_TOP || pose.y + pose.h() > SAFE_BOTTOM || pose.x + pose.w > SAFE_RIGHT + 0.5) {
            bail!("editor at {:.2}s [{:.0}, {:.0}, {:.0}, {:.0}] leaves the safe area", key.at + key.dur, pose.x, pose.y, pose.x + pose.w, pose.y + pose.h());
        }
    }
    Ok(Box::new(me))
}

fn ease_key(t: f32, at: f32, dur: f32) -> f32 {
    ease_in_out_cubic(progress(t, at, dur))
}

fn image(id: &str, s: &Src, x: f32, y: f32, k: f32, opacity: f32) -> Node {
    ImageNode { id: id.to_string(), role: Role::Capture, media: s.name.clone(), x, y, w: s.w * k, h: s.h * k, opacity, mips: false, video_start: None }.into()
}

fn suffixed(node: Node, suffix: &str) -> Node {
    match node {
        Node::Rect(r) => Node::Rect(RectNode { id: format!("{}{suffix}", r.id), ..r }),
        Node::Image(i) => Node::Image(ImageNode { id: format!("{}{suffix}", i.id), ..i }),
        Node::Text(t) => Node::Text(TextNode { id: format!("{}{suffix}", t.id), ..t }),
        Node::Path(mut p) => {
            p.id = format!("{}{suffix}", p.id);
            Node::Path(p)
        }
        Node::Group(g) => Node::Group(GroupNode { children: g.children.into_iter().map(|c| suffixed(c, suffix)).collect(), ..g }),
        other => other,
    }
}

/// Draw `samples` (oldest first) so they average: sample i at opacity 1/(i+1).
fn averaged(samples: Vec<Vec<Node>>) -> Vec<Node> {
    let n = samples.len();
    if n == 1 {
        return samples.into_iter().next().unwrap_or_default();
    }
    samples
        .into_iter()
        .enumerate()
        .map(|(i, kids)| suffixed(Node::group(kids).opacity(1.0 / (i as f32 + 1.0)).node(), &format!("~{i}")))
        .collect()
}

impl FilmstripRewind {
    fn src(&self, r: &str) -> &Src {
        &self.media[r]
    }

    fn pose(&self, l: &LayerP, t: f32) -> Pose {
        let k0 = &l.keys[0];
        let mut cur = Pose { x: k0.x.unwrap_or(0.0), y: k0.y.unwrap_or(0.0), w: k0.w.unwrap_or(1.0), crop: k0.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]), opacity: k0.opacity.unwrap_or(1.0) };
        for k in &l.keys[1..] {
            let e = ease_key(t, k.at, k.dur);
            if e <= 0.0 {
                break;
            }
            let crop = k.crop.unwrap_or(cur.crop);
            cur = Pose {
                x: lerp(cur.x, k.x.unwrap_or(cur.x), e),
                y: lerp(cur.y, k.y.unwrap_or(cur.y), e),
                w: lerp(cur.w, k.w.unwrap_or(cur.w), e),
                crop: [lerp(cur.crop[0], crop[0], e), lerp(cur.crop[1], crop[1], e), lerp(cur.crop[2], crop[2], e), lerp(cur.crop[3], crop[3], e)],
                opacity: lerp(cur.opacity, k.opacity.unwrap_or(cur.opacity), e),
            };
        }
        cur
    }

    /// A capture layer at time t: the current real frame (crossfading from the
    /// previous one if asked), any pops, clipped to its pose.
    fn layer(&self, id: &str, l: &LayerP, t: f32, clip_right: bool) -> Option<Node> {
        let pose = self.pose(l, t);
        if pose.opacity <= 0.002 {
            return None;
        }
        let idx = l.frames.iter().rposition(|f| f.at <= t).unwrap_or(0);
        let k = pose.k();
        let ox = pose.x - pose.crop[0] * k;
        let oy = pose.y - pose.crop[1] * k;
        let mut kids = Vec::new();
        let f = &l.frames[idx];
        let fade = if idx > 0 && f.fade > 0.0 { ease_out_cubic(progress(t, f.at, f.fade)) } else { 1.0 };
        if fade < 1.0 {
            kids.push(image(&format!("{id}.prev"), self.src(&l.frames[idx - 1].media), ox, oy, k, 1.0));
        }
        kids.push(image(&format!("{id}.frame"), self.src(&f.media), ox, oy, k, fade));
        for (i, pop) in l.pops.iter().enumerate() {
            let q = t - pop.at;
            if !(0.0..POP_FOR).contains(&q) {
                continue;
            }
            let r = pose.map(pop.rect);
            let e = ease_out_cubic(q / POP_FOR);
            let s = 1.0 + 0.07 * (1.0 - e);
            let a = smoothstep(q / 0.07);
            let (cxr, cyr) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            let img = image(&format!("{id}.pop{i}"), self.src(&pop.media), ox, oy, k, 1.0);
            let clipped = Node::group(vec![img]).clip(Clip { x: r[0], y: r[1], w: r[2], h: r[3], rx: 4.0 });
            kids.push(clipped.transform(Affine::scale_about(s, s, cxr, cyr)).opacity(a).node());
        }
        let mut g = Node::group(kids).clip(Clip { x: pose.x, y: pose.y, w: pose.w, h: pose.h(), rx: 10.0 }).opacity(pose.opacity).node();
        if clip_right {
            g = Node::group(vec![g]).clip(Clip { x: 0.0, y: SAFE_TOP, w: SAFE_RIGHT, h: SAFE_BOTTOM - SAFE_TOP, rx: 0.0 }).node();
        }
        Some(g)
    }

    // ---- tabs ---------------------------------------------------------------

    /// Left edge and width of every tab, laid out from x=100.
    fn tab_slots(&self) -> Vec<(f32, f32)> {
        let mut x = 100.0;
        self.tab_widths
            .iter()
            .map(|w| {
                let slot = (x, *w);
                x += w + TAB_GAP;
                slot
            })
            .collect()
    }

    fn open_tab(&self, tabs: &TabsP, t: f32) -> usize {
        tabs.clicks.iter().rev().find(|c| c.at <= t).map(|c| c.tab).unwrap_or(tabs.open)
    }

    fn tabs_nodes(&self, fonts: &FontBook, t: f32) -> Option<Node> {
        let tabs = self.p.tabs.as_ref()?;
        let a = 1.0 - ease_in_out_cubic(progress(t, tabs.until - 0.3, 0.3));
        if a <= 0.002 {
            return None;
        }
        let mut kids = Vec::new();
        let (gx0, gx1) = (100.0, SAFE_RIGHT - 20.0);
        let row_h = 58.0;
        let rows = ((tabs.y - TAB_H - 14.0 - tabs.grid_top) / row_h).floor().max(2.0) as usize;
        let cols = [gx0, gx0 + 200.0, gx0 + 400.0, gx0 + 620.0, gx1];
        let bottom = tabs.grid_top + rows as f32 * row_h;
        kids.push(RectNode::new("tabs.sheet", Role::Centerpiece, gx0, tabs.grid_top, gx1 - gx0, bottom - tabs.grid_top).fill(self.c.card).into());
        for r in 0..=rows {
            let y = tabs.grid_top + r as f32 * row_h;
            kids.push(RectNode::new(format!("tabs.row{r}"), Role::Centerpiece, gx0, y, gx1 - gx0, 1.5).fill(self.c.border_strong).into());
        }
        for (ci, x) in cols.iter().enumerate() {
            kids.push(RectNode::new(format!("tabs.col{ci}"), Role::Centerpiece, *x, tabs.grid_top, 1.5, bottom - tabs.grid_top).fill(self.c.border_strong).into());
        }
        let head = TextStyle { size: 24.0, weight: self.label_weight, letter_spacing_em: 0.0, fill: self.c.secondary };
        for (ci, h) in tabs.headers.iter().enumerate().take(cols.len() - 1) {
            kids.push(text(fonts, format!("tabs.head{ci}"), Role::Centerpiece, cols[ci] + 18.0, tabs.grid_top + row_h / 2.0 + 8.5, h, head, Anchor::Start).into());
        }
        // each tab holds different (blurred-out) cells: bars, so no data is invented
        let open = self.open_tab(tabs, t);
        let mut seed = 0x9e37_79b9u32 ^ (open as u32).wrapping_mul(0x85eb_ca6b);
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 1000) as f32 / 1000.0
        };
        for r in 1..rows {
            for ci in 0..cols.len() - 1 {
                let cw = cols[ci + 1] - cols[ci] - 36.0;
                let w = cw * (0.35 + 0.55 * rnd());
                let y = tabs.grid_top + r as f32 * row_h + row_h / 2.0 - 6.0;
                kids.push(RectNode::new(format!("tabs.cell{r}.{ci}"), Role::Centerpiece, cols[ci] + 18.0, y, w, 12.0).fill(self.c.border_strong).rx(6.0).into());
            }
        }
        kids.push(RectNode::new("tabs.bar", Role::Centerpiece, gx0, tabs.y, gx1 - gx0, 2.0).fill(self.c.border_strong).into());
        let pressed = tabs.clicks.iter().rev().find(|c| c.at <= t);
        for (i, (x, w)) in self.tab_slots().into_iter().enumerate() {
            let is_open = i == open;
            let bump = match pressed {
                Some(c) if c.tab == i => {
                    let q = (t - c.at) / 0.25;
                    if q < 1.0 { (q * std::f32::consts::PI).sin() * 6.0 } else { 0.0 }
                }
                _ => 0.0,
            };
            let y = tabs.y - TAB_H - bump;
            kids.push(
                RectNode::new(format!("tabs.tab{i}"), Role::Centerpiece, x, y, w, TAB_H + bump)
                    .fill(if is_open { self.c.border_strong } else { self.c.card })
                    .stroke(Stroke::solid(self.c.border_strong, 1.5))
                    .rx(10.0)
                    .into(),
            );
            let style = TextStyle { size: TAB_SIZE, weight: self.label_weight, letter_spacing_em: 0.0, fill: if is_open { self.c.ink } else { self.c.secondary } };
            kids.push(text(fonts, format!("tabs.label{i}"), Role::Centerpiece, x + w / 2.0, tabs.y - TAB_H / 2.0 + TAB_SIZE * 0.36 - bump / 2.0, &tabs.labels[i], style, Anchor::Middle).into());
        }
        // the pointer hops from tab to tab
        if !tabs.clicks.is_empty() {
            let slots = self.tab_slots();
            let target = |i: usize| (slots[i].0 + slots[i].1 * 0.72, tabs.y - TAB_H * 0.22);
            let mut pos = (tabs.cursor_from[0], tabs.cursor_from[1]);
            let mut prev_at = 0.0;
            let mut prev = pos;
            for c in &tabs.clicks {
                let to = target(c.tab);
                let lead = (c.at - prev_at).min(0.5) * 0.75;
                let m = ease_in_out_cubic(progress(t, c.at - lead, lead - 0.04));
                if t < c.at {
                    pos = (lerp(prev.0, to.0, m), lerp(prev.1, to.1, m) - (m * std::f32::consts::PI).sin() * 24.0);
                    break;
                }
                pos = to;
                prev = to;
                prev_at = c.at;
            }
            let ca = smoothstep(progress(t, 0.1, 0.2));
            let press = pressed.map(|c| t - c.at).unwrap_or(-1.0);
            kids.extend(self.pointer("tabs.cursor", pos.0, pos.1, press, ca));
        }
        Some(Node::group(kids).opacity(a).node())
    }

    // ---- cursor -------------------------------------------------------------

    /// The pointer at (x, y) (its tip), `q` seconds after its last press.
    fn pointer(&self, id: &str, x: f32, y: f32, q: f32, a: f32) -> Vec<Node> {
        if a <= 0.002 {
            return vec![];
        }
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

    fn cursor_nodes(&self, t: f32) -> Vec<Node> {
        let Some(c) = &self.p.cursor else { return vec![] };
        let a = smoothstep(progress(t, c.at, 0.2)) * (1.0 - smoothstep(progress(t, c.out, 0.25)));
        let m = ease_in_out_cubic(progress(t, c.at, c.arrive - c.at));
        // a gentle arc on the way in
        let arc = (m * std::f32::consts::PI).sin() * 60.0;
        let x = lerp(c.from[0], c.to[0], m);
        let y = lerp(c.from[1], c.to[1], m) - arc;
        self.pointer("cursor", x, y, t - c.press, a)
    }

    // ---- strip --------------------------------------------------------------

    fn scroll(&self, t: f32) -> f32 {
        let mut s = 0.0;
        for m in &self.p.strip.moves {
            let e = ease_key(t, m.at, m.dur);
            if e <= 0.0 {
                break;
            }
            s = lerp(s, m.to, e);
        }
        s
    }

    fn frame_h(&self, i: usize, fw: f32, pad: f32) -> f32 {
        let s = self.src(&self.p.strip.frames[i]);
        s.h * (fw - 2.0 * pad) / s.w + 2.0 * pad
    }

    /// Distance from the top of frame 0 to the top of (fractional) frame `s`.
    fn cum(&self, s: f32, fw: f32, gap: f32, pad: f32) -> f32 {
        let n = self.p.strip.frames.len();
        let whole = (s.floor() as usize).min(n - 1);
        let mut y = 0.0;
        for i in 0..whole {
            y += self.frame_h(i, fw, pad) + gap;
        }
        y + (s - whole as f32) * (self.frame_h(whole, fw, pad) + gap)
    }

    fn strip_pose(&self, t: f32, s: f32) -> StripPose {
        let sp = &self.p.strip;
        let panel = self.pose(&self.p.panel, t.min(sp.at + sp.form_for));
        let origin = self.p.panel.entry_origin.unwrap_or([0.0, 0.0]);
        let first = self.src(&sp.frames[0]);
        let pk = panel.k();
        let list_top = panel.y + (self.p.panel.list_top.unwrap_or(0.0) - panel.crop[1]) * pk;
        let from = StripPose {
            fx: panel.x + (origin[0] - panel.crop[0]) * pk,
            fw: first.w * pk,
            gap: 0.0,
            anchor: panel.y + (origin[1] - panel.crop[1]) * pk,
            clip: [panel.x, list_top, panel.w, panel.y + panel.h() - list_top],
            film: 0.0,
            pad: 0.0,
        };
        let fw = sp.w - 2.0 * sp.rail;
        let hs = {
            let n = sp.frames.len();
            let i = (s.floor() as usize).min(n - 1);
            let j = (i + 1).min(n - 1);
            lerp(self.frame_h(i, fw, fw * PAD), self.frame_h(j, fw, fw * PAD), s - i as f32)
        };
        let to = StripPose { fx: sp.x + sp.rail, fw, gap: sp.gap, anchor: sp.focus_y - hs / 2.0, clip: [sp.x, sp.view[0], sp.w, sp.view[1] - sp.view[0]], film: 1.0, pad: fw * PAD };
        let e = ease_in_out_cubic(progress(t, sp.at, sp.form_for));
        StripPose {
            fx: lerp(from.fx, to.fx, e),
            fw: lerp(from.fw, to.fw, e),
            gap: lerp(from.gap, to.gap, e),
            anchor: lerp(from.anchor, to.anchor, e),
            clip: [lerp(from.clip[0], to.clip[0], e), lerp(from.clip[1], to.clip[1], e), lerp(from.clip[2], to.clip[2], e), lerp(from.clip[3], to.clip[3], e)],
            film: e,
            pad: lerp(from.pad, to.pad, e),
        }
    }

    /// The film at one instant: band, rails with holes, every visible frame.
    fn film_at(&self, t: f32, s: f32, dock_fade: f32, skip: Option<usize>) -> Vec<Node> {
        let sp = &self.p.strip;
        let pose = self.strip_pose(t, s);
        let [cx0, cy0, cw, ch] = pose.clip;
        let mut v = Vec::new();
        let band_a = pose.film * dock_fade;
        if band_a > 0.002 {
            v.push(RectNode::new("film.band", Role::Centerpiece, sp.x, cy0, sp.w, ch).fill(self.c.card).opacity(band_a).into());
            // sprocket holes travel with the frames
            let pitch = 40.0;
            let hole = (sp.rail * 0.36).max(10.0);
            let off = (self.cum(s, pose.fw, pose.gap, pose.pad)).rem_euclid(pitch);
            let mut y = cy0 - pitch - off;
            let mut i = 0;
            while y < cy0 + ch + pitch {
                for (side, hx) in [("l", sp.x + (sp.rail - hole) / 2.0), ("r", sp.x + sp.w - (sp.rail + hole) / 2.0)] {
                    v.push(RectNode::new(format!("film.hole{side}{i}"), Role::Centerpiece, hx, y, hole, hole * 1.25).fill(self.c.canvas).rx(3.0).opacity(band_a).into());
                }
                y += pitch;
                i += 1;
            }
        }
        let top_s = pose.anchor - self.cum(s, pose.fw, pose.gap, pose.pad);
        let mut y = top_s;
        for (i, m) in sp.frames.iter().enumerate() {
            let h = self.frame_h(i, pose.fw, pose.pad);
            if y > cy0 + ch {
                break;
            }
            if y + h >= cy0 && Some(i) != skip {
                let src = self.src(m);
                let k = (pose.fw - 2.0 * pose.pad) / src.w;
                let center = y + h / 2.0;
                let d = ((center - sp.focus_y).abs() / (h + pose.gap)).min(1.5);
                let a = (1.0 - sp.falloff * pose.film * smoothstep(d / 1.1)) * if i == 0 { 1.0 } else { dock_fade.max(0.0) };
                if a > 0.002 {
                    if pose.film > 0.0 {
                        v.push(RectNode::new(format!("film.bg{i}"), Role::Centerpiece, pose.fx, y, pose.fw, h).fill(self.c.canvas).opacity(a).into());
                    }
                    v.push(image(&format!("film.f{i}"), src, pose.fx + pose.pad, y + pose.pad, k, a));
                    if pose.film > 0.0 {
                        v.push(RectNode::new(format!("film.edge{i}"), Role::Centerpiece, pose.fx, y, pose.fw, h).stroke(Stroke::solid(self.c.border_strong, 2.0)).opacity(pose.film * a).into());
                    }
                }
            }
            y += h + pose.gap;
        }
        vec![Node::group(v).clip(Clip { x: cx0, y: cy0, w: cw, h: ch, rx: 0.0 }).node()]
    }

    fn strip_nodes(&self, t: f32) -> Vec<Node> {
        let sp = &self.p.strip;
        if t < sp.at {
            return vec![];
        }
        let appear = smoothstep(progress(t, sp.at, 0.12));
        let (dock_e, dock_fade) = match &sp.dock {
            Some(d) => (ease_in_out_cubic(progress(t, d.at, d.dur)), 1.0 - ease_in_out_cubic(progress(t, d.at, d.dur * 0.6))),
            None => (0.0, 1.0),
        };
        let s = self.scroll(t);
        let focus = s.round() as usize;
        let mut out = Vec::new();
        if dock_fade > 0.002 {
            let speed = (self.cum(s, sp.w, sp.gap, 0.0) - self.cum(self.scroll(t - 1.0 / FPS), sp.w, sp.gap, 0.0)).abs();
            let n = ((speed * sp.blur / 26.0).ceil() as usize).clamp(1, 10);
            let shutter = sp.blur / FPS;
            let docking = sp.dock.is_some() && dock_e > 0.0;
            let samples: Vec<Vec<Node>> = (0..n)
                .rev()
                .map(|j| {
                    let tj = t - shutter * j as f32 / n as f32;
                    self.film_at(tj.max(sp.at), self.scroll(tj), dock_fade, if docking { Some(focus) } else { None })
                })
                .collect();
            out.push(Node::group(averaged(samples)).opacity(appear).node());
        }
        if let (Some(d), true) = (&sp.dock, dock_e > 0.0) {
            // the focused frame leaves the film and docks
            let pose = self.strip_pose(d.at, s);
            let src = self.src(&sp.frames[focus]);
            let h0 = self.frame_h(focus, pose.fw, pose.pad);
            let from = [pose.fx, sp.focus_y - h0 / 2.0, pose.fw];
            let x = lerp(from[0], d.x, dock_e);
            let y = lerp(from[1], d.y, dock_e);
            let w = lerp(from[2], d.w, dock_e);
            let pad = w * PAD;
            let k = (w - 2.0 * pad) / src.w;
            let h = src.h * k + 2.0 * pad;
            let lift = (dock_e * std::f32::consts::PI).sin();
            let sc = 1.0 + 0.04 * lift;
            let g = Node::group(vec![
                RectNode::new("film.dock.bg", Role::Centerpiece, x, y, w, h).fill(self.c.canvas).rx(8.0).into(),
                image("film.dock", src, x + pad, y + pad, k, 1.0),
                RectNode::new("film.dock.edge", Role::Centerpiece, x, y, w, h).stroke(Stroke::solid(self.c.border_strong, 2.0)).rx(8.0).into(),
            ])
            .clip(Clip { x: x - 2.0, y: y - 2.0, w: w + 4.0, h: h + 4.0, rx: 8.0 })
            .transform(Affine::scale_about(sc, sc, x + w / 2.0, y + h / 2.0));
            out.push(g.node());
        }
        out
    }
}

impl Centerpiece for FilmstripRewind {
    fn clicks(&self) -> Vec<f32> {
        self.p.tabs.iter().flat_map(|t| t.clicks.iter().map(|c| c.at)).chain(self.p.cursor.iter().map(|c| c.press)).collect()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
                let t = cx.t;
        let mut v = Vec::new();
        if let Some(n) = self.tabs_nodes(cx.fonts, t) {
            v.push(n);
        }
        // the panel sits under the editor until the editor steps aside, then over it
        let sp = &self.p.strip;
        let panel_a = 1.0 - smoothstep(progress(t, sp.at + 0.08, 0.22));
        if let Some(e) = self.layer("editor", &self.p.editor, t, false) {
            v.push(e);
        }
        if panel_a > 0.002 {
            if let Some(p) = self.layer("panel", &self.p.panel, t, true) {
                v.push(Node::group(vec![p]).opacity(panel_a).node());
            }
        }
        v.extend(self.strip_nodes(t));
        v.extend(self.cursor_nodes(t));
        v
    }
}
