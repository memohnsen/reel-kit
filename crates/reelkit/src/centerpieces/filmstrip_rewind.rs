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
//! - `editor`: a capture layer, with the params of any scene layer (see
//!   `components/scene.rs`).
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
use crate::components::capture::Shot;
use crate::components::pointer::{Pointer, glide};
use crate::components::scene::{Layer, LayerP};
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Clip, Node, RectNode, Role, Stroke, TextStyle, text};
use crate::ease::{ease_in_out_cubic, lerp, progress, smoothstep};
use crate::text::FontBook;
use anyhow::{Result, bail};
use serde::Deserialize;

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
/// Inner padding of a film frame, as a share of its width.
const PAD: f32 = 0.028;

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
struct PanelP {
    #[serde(flatten)]
    layer: LayerP,
    entry_origin: [f32; 2],
    list_top: f32,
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
    panel: PanelP,
    strip: StripP,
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
    editor: Layer,
    panel: Layer,
    strip: Vec<Shot>,
    pointer: Pointer,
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
    let screen = |name: &str, p: &LayerP| -> Result<Layer> {
        let mut l = Layer::build(name, p.clone(), cx)?;
        l.radius = 10.0;
        l.border = None;
        Ok(l)
    };
    let editor = screen("editor", &p.editor)?;
    editor.check_safe()?;
    let panel = screen("panel", &p.panel.layer)?;
    if let Some(tb) = &p.tabs {
        if tb.clicks.iter().any(|c| c.tab >= tb.labels.len()) || tb.open >= tb.labels.len().max(1) {
            bail!("tabs: a click names a tab that is not in labels");
        }
    }
    if p.strip.frames.is_empty() {
        bail!("strip needs frames");
    }
    let strip = p.strip.frames.iter().map(|f| Shot::load(cx, f)).collect::<Result<Vec<_>>>()?;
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
    Ok(Box::new(FilmstripRewind {
        editor,
        panel,
        strip,
        pointer: Pointer { size: 1.5, edge: Stroke::solid(c.canvas, 2.5), ..Pointer::new(cx.tokens) },
        tab_widths,
        label_weight,
        c: Colors { ink: c.ink, secondary: c.secondary, card: c.card, border_strong: c.border_strong, canvas: c.canvas },
        p,
    }))
}

fn ease_key(t: f32, at: f32, dur: f32) -> f32 {
    ease_in_out_cubic(progress(t, at, dur))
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
        .map(|(i, kids)| Node::group(kids).opacity(1.0 / (i as f32 + 1.0)).node().with_suffix(&format!("~{i}")))
        .collect()
}

impl FilmstripRewind {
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
                    pos = glide(prev, to, m, 24.0);
                    break;
                }
                pos = to;
                prev = to;
                prev_at = c.at;
            }
            let ca = smoothstep(progress(t, 0.1, 0.2));
            let presses: Vec<f32> = tabs.clicks.iter().map(|c| c.at).collect();
            kids.extend(self.pointer.node("tabs.cursor", pos, t, &presses, &[], ca));
        }
        Some(Node::group(kids).opacity(a).node())
    }

    // ---- cursor -------------------------------------------------------------

    fn cursor_node(&self, t: f32) -> Option<Node> {
        let c = self.p.cursor.as_ref()?;
        let a = smoothstep(progress(t, c.at, 0.2)) * (1.0 - smoothstep(progress(t, c.out, 0.25)));
        let m = ease_in_out_cubic(progress(t, c.at, c.arrive - c.at));
        self.pointer.node("cursor", glide(c.from.into(), c.to.into(), m, 60.0), t, &[c.press], &[], a)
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
        let s = &self.strip[i];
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
        let panel = self.panel.pose(t.min(sp.at + sp.form_for));
        let origin = self.p.panel.entry_origin;
        let first = &self.strip[0];
        let pk = panel.k();
        let list_top = panel.y + (self.p.panel.list_top - panel.crop[1]) * pk;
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
        for (i, src) in self.strip.iter().enumerate() {
            let h = self.frame_h(i, pose.fw, pose.pad);
            if y > cy0 + ch {
                break;
            }
            if y + h >= cy0 && Some(i) != skip {
                let k = (pose.fw - 2.0 * pose.pad) / src.w;
                let center = y + h / 2.0;
                let d = ((center - sp.focus_y).abs() / (h + pose.gap)).min(1.5);
                let a = (1.0 - sp.falloff * pose.film * smoothstep(d / 1.1)) * if i == 0 { 1.0 } else { dock_fade.max(0.0) };
                if a > 0.002 {
                    if pose.film > 0.0 {
                        v.push(RectNode::new(format!("film.bg{i}"), Role::Centerpiece, pose.fx, y, pose.fw, h).fill(self.c.canvas).opacity(a).into());
                    }
                    v.push(src.at(&format!("film.f{i}"), pose.fx + pose.pad, y + pose.pad, k, a));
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
            let src = &self.strip[focus];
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
                src.at("film.dock", x + pad, y + pad, k, 1.0),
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
        v.extend(self.editor.node(t));
        if panel_a > 0.002 {
            if let Some(p) = self.panel.node(t) {
                // it slides in from the right edge of the safe area
                let clip = Clip { x: 0.0, y: SAFE_TOP, w: SAFE_RIGHT, h: SAFE_BOTTOM - SAFE_TOP, rx: 0.0 };
                v.push(Node::group(vec![p]).clip(clip).opacity(panel_a).node());
            }
        }
        v.extend(self.strip_nodes(t));
        v.extend(self.cursor_node(t));
        v
    }
}
