//! # kg-odometer
//!
//! A real app card (one capture per state) sits on the stage. Its kg value is
//! the hero: drawn large as an odometer, every digit on its own wheel, rolling
//! from the old value to the new one each time the state flips (the ones wheel
//! spins an extra turn and lands last), then re-landing with a small squash.
//! The kg cells inside the card roll with it, made from the real pixels of the
//! old and new captures (old text slides out, new text slides in), and squash
//! too. A single UI control (a chip cropped from the capture) lifts out of the
//! card with depth (perspective strips, the card dims and recedes behind it)
//! and a real popup list (a screen grab of the open control) opens under it;
//! the highlight steps through real frames before the chip settles back in.
//!
//! Every landing value comes from the spec (`states.*.kg`) and must equal what
//! the capture of that state shows; digits in between are only motion.
//!
//! When to use: one control changes one number ("pick X, the value follows").
//!
//! ## How to remix
//! - `states`: `{id: {card, kg, chip}}`: the card capture of each state, the kg it
//!   shows, and the chip crop `[x, y, w, h]` in that capture.
//! - `initial`: the state on screen at the start.
//! - `card`: `crop` (capture pixels), `x`, `y`, `w` (canvas), `chipRow` (capture
//!   region the hero chip covers, painted with `rowBlank`, a blank region of the
//!   same capture), `cells` (the kg text regions that roll) and `cellBlank`.
//! - `odometer`: `x`, `baseline`, `size`, `unit`, `unitSize`, `gap`, `introAt`,
//!   `introDur`; `squash` scales every landing's squash.
//! - `flips`: `{at, to, dur}`: the kg rolls from the current state to `to`.
//! - `chips`: `{at, media, crop}`: which real frame the hero chip shows from when.
//! - `lifts`: `{at, until}`: the chip lifts out (to `hero.x`, `hero.y` at
//!   `hero.scale`, tilting through `hero.tilt` degrees) and settles back.
//! - `lists`: `{open, close, anchor, rows, frames: [{at, media, crop}]}`: a real
//!   popup grab under the lifted chip; `anchor` is the list's offset from the
//!   chip crop's corner in grab pixels, `fade` the faded bottom edge.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Clip, GroupNode, ImageNode, Node, RectNode, Role, TextStyle, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress};
use anyhow::{Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "kg-odometer",
    brands: &[BrandId::Atlas],
    summary: "kg-odometer: a real control lifts out of the card and opens; the kg value rolls on digit wheels to each new value and squash-lands",
    default_duration: 13.5,
    build,
};

const CHIP_STRIPS: usize = 18;
const CHIP_FADE: f32 = 0.12;
const LIFT_FOR: f32 = 0.42;
const LIST_IN: f32 = 0.16;
const LIST_OUT: f32 = 0.14;
const BASE_FADE: f32 = 0.22;
const SQUASH_FOR: f32 = 0.6;

fn d_flip() -> f32 {
    0.8
}
fn d_scale() -> f32 {
    1.45
}
fn d_tilt() -> f32 {
    16.0
}
fn d_focal() -> f32 {
    900.0
}
fn d_one() -> f32 {
    1.0
}
fn d_unit() -> String {
    "kg".to_string()
}
fn d_rows_fade() -> f32 {
    40.0
}
fn d_intro_at() -> f32 {
    0.3
}
fn d_intro_dur() -> f32 {
    0.7
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StateP {
    card: String,
    kg: u32,
    chip: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardP {
    crop: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    chip_row: [f32; 4],
    row_blank: [f32; 4],
    cells: Vec<[f32; 4]>,
    cell_blank: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OdoP {
    x: f32,
    baseline: f32,
    size: f32,
    #[serde(default = "d_unit")]
    unit: String,
    unit_size: f32,
    gap: f32,
    #[serde(default = "d_intro_at")]
    intro_at: f32,
    #[serde(default = "d_intro_dur")]
    intro_dur: f32,
    #[serde(default = "d_one")]
    squash: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeroP {
    x: f32,
    y: f32,
    #[serde(default = "d_scale")]
    scale: f32,
    #[serde(default = "d_tilt")]
    tilt: f32,
    #[serde(default = "d_focal")]
    focal: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Flip {
    at: f32,
    to: String,
    #[serde(default = "d_flip")]
    dur: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    at: f32,
    media: String,
    crop: [f32; 4],
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lift {
    at: f32,
    until: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListP {
    open: f32,
    close: f32,
    anchor: [f32; 2],
    frames: Vec<Frame>,
    #[serde(default = "d_rows_fade")]
    fade: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    states: BTreeMap<String, StateP>,
    initial: String,
    card: CardP,
    odometer: OdoP,
    hero: HeroP,
    #[serde(default)]
    flips: Vec<Flip>,
    #[serde(default)]
    chips: Vec<Frame>,
    #[serde(default)]
    lifts: Vec<Lift>,
    #[serde(default)]
    lists: Vec<ListP>,
}

/// A resolved media file: its name and pixel size.
#[derive(Clone, Debug)]
struct Src {
    name: String,
    w: f32,
    h: f32,
}

/// One roll of the kg value: from `from` (None: blank) to `to`, landing at `start + dur`.
#[derive(Clone, Debug)]
struct Roll {
    start: f32,
    dur: f32,
    from: Option<u32>,
    to: u32,
    from_state: Option<String>,
    to_state: String,
}

impl Roll {
    fn lands(&self) -> f32 {
        self.start + self.dur
    }
}

#[derive(Debug)]
pub struct KgOdometer {
    p: Params,
    media: BTreeMap<String, Src>,
    rolls: Vec<Roll>,
    chips: Vec<Frame>,
    ink: Rgb,
    unit_fill: Rgb,
    digit_w: f32,
    cap: f32,
    weight: u16,
    unit_weight: u16,
    unit_w: f32,
    letter_spacing_em: f32,
}

fn src(cx: &BuildCx, reference: &str) -> Result<Src> {
    let e = cx.media(reference)?;
    Ok(Src { name: e.name.clone(), w: e.w as f32, h: e.h as f32 })
}

fn inside(crop: [f32; 4], s: &Src) -> bool {
    crop[0] >= 0.0 && crop[1] >= 0.0 && crop[0] + crop[2] <= s.w + 0.5 && crop[1] + crop[3] <= s.h + 0.5 && crop[2] > 0.0 && crop[3] > 0.0
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let mut media = BTreeMap::new();
    let mut need = |r: &str, crop: Option<[f32; 4]>, what: &str| -> Result<()> {
        if !media.contains_key(r) {
            media.insert(r.to_string(), src(cx, r)?);
        }
        if let Some(c) = crop {
            if !inside(c, &media[r]) {
                bail!("{what}: crop {c:?} is outside {r}");
            }
        }
        Ok(())
    };
    if !p.states.contains_key(&p.initial) {
        bail!("initial state {} is not in states", p.initial);
    }
    for (id, s) in &p.states {
        need(&s.card, Some(s.chip), &format!("state {id} chip"))?;
        need(&s.card, Some(p.card.crop), &format!("state {id} card crop"))?;
        need(&s.card, Some(p.card.chip_row), "card chipRow")?;
        need(&s.card, Some(p.card.row_blank), "card rowBlank")?;
        need(&s.card, Some(p.card.cell_blank), "card cellBlank")?;
        for c in &p.card.cells {
            need(&s.card, Some(*c), "card cell")?;
        }
    }
    for c in &p.chips {
        need(&c.media, Some(c.crop), "chip frame")?;
    }
    for l in &p.lists {
        if l.frames.is_empty() || l.close <= l.open {
            bail!("each list needs frames and close after open");
        }
        for f in &l.frames {
            need(&f.media, Some(f.crop), "list frame")?;
        }
    }
    if p.chips.windows(2).any(|w| w[1].at < w[0].at) {
        bail!("chips must be in time order");
    }
    // The odometer's rolls: an intro from blank, then one per flip.
    let o = &p.odometer;
    let mut rolls = vec![Roll { start: o.intro_at, dur: o.intro_dur, from: None, to: p.states[&p.initial].kg, from_state: None, to_state: p.initial.clone() }];
    for f in &p.flips {
        let Some(st) = p.states.get(&f.to) else { bail!("flip to unknown state {}", f.to) };
        let prev = rolls.last().expect("intro roll");
        if f.at < prev.lands() {
            bail!("flip at {} starts before the previous roll lands ({:.2})", f.at, prev.lands());
        }
        rolls.push(Roll { start: f.at, dur: f.dur, from: Some(prev.to), to: st.kg, from_state: Some(prev.to_state.clone()), to_state: f.to.clone() });
    }
    // The hero chip: the initial state's chip first, then the listed frames.
    let mut chips = vec![Frame { at: f32::NEG_INFINITY, media: p.states[&p.initial].card.clone(), crop: p.states[&p.initial].chip }];
    chips.extend(p.chips.iter().cloned());

    let tokens = cx.tokens;
    let weight = cx.fonts.resolve_weight(tokens.font.display_weight);
    let unit_weight = cx.fonts.resolve_weight(tokens.font.label_weight);
    let digit_w = ('0'..='9').map(|c| cx.fonts.char_width(c, o.size, weight)).fold(0.0, f32::max);
    let cap = cx.fonts.vmetrics(weight).cap * o.size;
    let ls = tokens.font.display_letter_spacing_em;
    let unit_w = cx.fonts.width(&o.unit, o.unit_size, unit_weight, ls * o.unit_size);

    // Safe area: the card, the odometer and the lifted hero must stay clear of the zones.
    let k = p.card.w / p.card.crop[2];
    let card_box = [p.card.x, p.card.y, p.card.x + p.card.w, p.card.y + p.card.crop[3] * k];
    let widest = rolls.iter().map(|r| r.to.to_string().len()).max().unwrap_or(1) as f32;
    let odo_box = [o.x, o.baseline - cap * 1.15, o.x + widest * digit_w + o.gap + unit_w, o.baseline + o.size * 0.1];
    let mut hero_box = [p.hero.x, p.hero.y, p.hero.x, p.hero.y];
    for c in &chips {
        hero_box[2] = hero_box[2].max(p.hero.x + c.crop[2] * p.hero.scale * 1.05);
        hero_box[3] = hero_box[3].max(p.hero.y + c.crop[3] * p.hero.scale);
    }
    for l in &p.lists {
        for f in &l.frames {
            hero_box[2] = hero_box[2].max(p.hero.x + (l.anchor[0] + f.crop[2]) * p.hero.scale);
            hero_box[3] = hero_box[3].max(p.hero.y + (l.anchor[1] + f.crop[3]) * p.hero.scale);
        }
    }
    for (name, b) in [("card", card_box), ("odometer", odo_box), ("lifted hero", hero_box)] {
        if b[1] < SAFE_TOP || b[3] > SAFE_BOTTOM || b[2] > SAFE_RIGHT {
            bail!("{name} box [{:.0}, {:.0}, {:.0}, {:.0}] leaves the safe area", b[0], b[1], b[2], b[3]);
        }
    }

    Ok(Box::new(KgOdometer {
        ink: tokens.colors.ink,
        unit_fill: tokens.colors.secondary,
        digit_w,
        cap,
        weight,
        unit_weight,
        unit_w,
        letter_spacing_em: ls,
        media,
        rolls,
        chips,
        p,
    }))
}

/// `crop` of `s` drawn into `dest` (canvas or local), clipped to it. Non-uniform
/// scale is allowed (blank patches are stretched).
fn crop_node(id: &str, s: &Src, crop: [f32; 4], dest: [f32; 4], opacity: f32) -> Node {
    let kx = dest[2] / crop[2];
    let ky = dest[3] / crop[3];
    let img = ImageNode {
        id: id.to_string(),
        role: Role::Capture,
        media: s.name.clone(),
        x: dest[0] - crop[0] * kx,
        y: dest[1] - crop[1] * ky,
        w: s.w * kx,
        h: s.h * ky,
        opacity: 1.0,
        mips: false,
        video_start: None,
    };
    Node::group(vec![img.into()]).clip(Clip { x: dest[0], y: dest[1], w: dest[2], h: dest[3], rx: 0.0 }).opacity(opacity).node()
}

/// A copy of `node` whose ids all end in `suffix`, so each strip is tracked on its own.
fn with_suffix(node: &Node, suffix: &str) -> Node {
    match node {
        Node::Rect(r) => Node::Rect(RectNode { id: format!("{}{suffix}", r.id), ..r.clone() }),
        Node::Image(i) => Node::Image(ImageNode { id: format!("{}{suffix}", i.id), ..i.clone() }),
        Node::Text(t) => Node::Text(crate::display::TextNode { id: format!("{}{suffix}", t.id), ..t.clone() }),
        Node::Group(g) => Node::Group(GroupNode { children: g.children.iter().map(|c| with_suffix(c, suffix)).collect(), ..g.clone() }),
        other => other.clone(),
    }
}

/// Damped landing bump: 0 before `land`, a first positive lobe, then it dies out.
fn squash(t: f32, land: f32) -> f32 {
    let q = t - land;
    if !(0.0..SQUASH_FOR).contains(&q) {
        return 0.0;
    }
    (-8.0 * q).exp() * (q * std::f32::consts::PI / 0.16).sin()
}

impl KgOdometer {
    fn src(&self, r: &str) -> &Src {
        &self.media[r]
    }

    fn card_k(&self) -> f32 {
        self.p.card.w / self.p.card.crop[2]
    }

    /// Capture pixels of the card to canvas.
    fn card_map(&self, r: [f32; 4]) -> [f32; 4] {
        let c = &self.p.card;
        let k = self.card_k();
        [c.x + (r[0] - c.crop[0]) * k, c.y + (r[1] - c.crop[1]) * k, r[2] * k, r[3] * k]
    }

    /// How far the chip is lifted out (0 at rest in the card, 1 at the hero spot).
    fn lift(&self, t: f32) -> f32 {
        self.p
            .lifts
            .iter()
            .map(|l| ease_in_out_cubic(progress(t, l.at, LIFT_FOR)) * (1.0 - ease_in_out_cubic(progress(t, l.until, LIFT_FOR))))
            .fold(0.0, f32::max)
    }

    /// Tilt in degrees: only while travelling, so the chip visibly swings out of the card plane.
    fn tilt(&self, t: f32) -> f32 {
        let mut tilt: f32 = 0.0;
        for l in &self.p.lifts {
            let up = progress(t, l.at, LIFT_FOR);
            let down = progress(t, l.until, LIFT_FOR);
            if up > 0.0 && up < 1.0 {
                tilt = tilt.max((up * std::f32::consts::PI).sin());
            }
            if down > 0.0 && down < 1.0 {
                tilt = tilt.max((down * std::f32::consts::PI).sin());
            }
        }
        tilt * self.p.hero.tilt
    }

    fn roll_at(&self, t: f32) -> &Roll {
        self.rolls.iter().rev().find(|r| t >= r.start).unwrap_or(&self.rolls[0])
    }

    /// The state the card base shows, with the incoming state and its fade.
    fn base(&self, t: f32) -> (String, Option<(String, f32)>) {
        let r = self.roll_at(t);
        match &r.from_state {
            Some(from) if t < r.start + BASE_FADE => (from.clone(), Some((r.to_state.clone(), ease_in_out_cubic(progress(t, r.start, BASE_FADE))))),
            _ => {
                if t < r.start {
                    (self.p.initial.clone(), None)
                } else {
                    (r.to_state.clone(), None)
                }
            }
        }
    }

    fn card_nodes(&self, t: f32) -> Vec<Node> {
        let c = &self.p.card;
        let dest = self.card_map(c.crop);
        let (base, incoming) = self.base(t);
        let mut kids = vec![crop_node("odo.card.base", self.src(&self.p.states[&base].card), c.crop, dest, 1.0)];
        if let Some((st, a)) = &incoming {
            kids.push(crop_node("odo.card.next", self.src(&self.p.states[st].card), c.crop, dest, *a));
        }
        // The chip's own spot is painted blank: the hero chip is drawn on top (or is lifted out).
        let blank_src = self.src(&self.p.states[&base].card);
        kids.push(crop_node("odo.card.chiprow", blank_src, c.row_blank, self.card_map(c.chip_row), 1.0));
        kids.extend(self.cell_nodes(t));
        let l = self.lift(t);
        let dim = 1.0 - 0.68 * l;
        let s = 1.0 - 0.035 * l;
        let cxm = dest[0] + dest[2] / 2.0;
        let cym = dest[1] + dest[3] / 2.0;
        vec![Node::group(kids).opacity(dim).transform(Affine::scale_about(s, s, cxm, cym)).node()]
    }

    /// The kg cells: real crops of the old and new captures rolling past each other.
    fn cell_nodes(&self, t: f32) -> Vec<Node> {
        let r = self.roll_at(t);
        let Some(from) = &r.from_state else { return Vec::new() };
        let land = r.lands();
        if t < r.start || t > land + SQUASH_FOR {
            return Vec::new();
        }
        let old = self.src(&self.p.states[from].card);
        let new = self.src(&self.p.states[&r.to_state].card);
        let up = r.to >= r.from.unwrap_or(0);
        let k = ease_out_cubic(progress(t, r.start + 0.05, r.dur - 0.12));
        let q = squash(t, land) * 0.07 * self.p.odometer.squash;
        let mut v = Vec::new();
        for (i, cell) in self.p.card.cells.iter().enumerate() {
            let d = self.card_map(*cell);
            let h = d[3];
            let dir = if up { -1.0 } else { 1.0 };
            let mut kids = vec![crop_node(&format!("odo.cell{i}.blank"), new, self.p.card.cell_blank, d, 1.0)];
            if k < 1.0 {
                kids.push(crop_node(&format!("odo.cell{i}.old"), old, *cell, [d[0], d[1] + dir * k * h, d[2], h], 1.0));
            }
            let moving = Node::group(vec![crop_node(&format!("odo.cell{i}.new"), new, *cell, [d[0], d[1] - dir * (1.0 - k) * h, d[2], h], 1.0)])
                .transform(Affine::scale_about(1.0 + 0.5 * q, 1.0 - q, d[0], d[1] + h * 0.8))
                .node();
            kids.push(moving);
            v.push(Node::group(kids).clip(Clip { x: d[0], y: d[1], w: d[2], h: d[3], rx: 0.0 }).node());
        }
        v
    }

    /// The hero chip's frames at `t` as (frame, opacity), the older ones under the newer.
    fn chip_layers(&self, t: f32) -> Vec<(&Frame, f32)> {
        let mut layers: Vec<(&Frame, f32)> = Vec::new();
        for f in &self.chips {
            if t < f.at {
                break;
            }
            let a = if f.at.is_finite() { ease_in_out_cubic(progress(t, f.at, CHIP_FADE)) } else { 1.0 };
            layers.push((f, a));
        }
        let first_full = layers.iter().rposition(|(_, a)| *a >= 1.0).unwrap_or(0);
        layers.split_off(first_full)
    }

    /// The hero: the chip (in perspective strips while tilting) and any open list, placed by the lift.
    fn hero_nodes(&self, t: f32) -> Vec<Node> {
        let rest = self.card_map(self.p.states[&self.p.initial].chip);
        let l = self.lift(t);
        let s = lerp(self.card_k(), self.p.hero.scale, l);
        let x = lerp(rest[0], self.p.hero.x, l);
        let y = lerp(rest[1], self.p.hero.y, l);
        let layers = self.chip_layers(t);
        let (w, h) = (layers[0].0.crop[2].max(1.0), layers[0].0.crop[3]);
        let local: Vec<Node> = layers
            .iter()
            .enumerate()
            .map(|(i, (f, a))| crop_node(&format!("odo.chip{i}"), self.src(&f.media), f.crop, [0.0, 0.0, f.crop[2], f.crop[3]], if i == 0 { 1.0 } else { *a }))
            .collect();
        let tilt = self.tilt(t);
        let mut v = Vec::new();
        if tilt.abs() < 0.05 {
            v.push(Node::group(local).transform(Affine::translate(x, y).then(Affine::scale(s, s))).node());
        } else {
            let (sn, cs) = tilt.to_radians().sin_cos();
            let f = self.p.hero.focal;
            let project = |yc: f32| {
                let ys = yc * s;
                let pp = f / (f - ys * sn);
                (ys * cs * pp, pp)
            };
            let (cxp, cyp) = (x + w * s / 2.0, y + h * s / 2.0);
            for i in 0..CHIP_STRIPS {
                let v0 = h * i as f32 / CHIP_STRIPS as f32;
                let v1 = h * (i + 1) as f32 / CHIP_STRIPS as f32;
                let (py0, _) = project(v0 - h / 2.0);
                let (py1, _) = project(v1 - h / 2.0);
                let (_, pm) = project((v0 + v1) / 2.0 - h / 2.0);
                let sy = (py1 - py0) / (v1 - v0);
                let tr = Affine::translate(cxp, cyp + py0).then(Affine::scale(s * pm, sy)).then(Affine::translate(-w / 2.0, -v0));
                let pad = 0.8 / sy.max(0.01);
                v.push(
                    Node::group(local.iter().map(|n| with_suffix(n, &format!(".s{i}"))).collect())
                        .clip(Clip { x: -w, y: v0 - pad, w: w * 3.0, h: (v1 - v0) + pad * 2.0, rx: 0.0 })
                        .transform(tr)
                        .node(),
                );
            }
        }
        v.extend(self.list_nodes(t, x, y, s));
        v
    }

    fn list_nodes(&self, t: f32, x: f32, y: f32, s: f32) -> Vec<Node> {
        let mut v = Vec::new();
        for (li, l) in self.p.lists.iter().enumerate() {
            if t < l.open || t > l.close + LIST_OUT {
                continue;
            }
            let shown = ease_out_cubic(progress(t, l.open, LIST_IN)) * (1.0 - ease_in_out_cubic(progress(t, l.close, LIST_OUT)));
            if shown <= 0.0 {
                continue;
            }
            let mut layers: Vec<(&Frame, f32)> = Vec::new();
            for f in &l.frames {
                if t < f.at && !layers.is_empty() {
                    break;
                }
                let a = if layers.is_empty() { 1.0 } else { ease_in_out_cubic(progress(t, f.at, CHIP_FADE)) };
                layers.push((f, a));
            }
            let first_full = layers.iter().rposition(|(_, a)| *a >= 1.0).unwrap_or(0);
            let mut kids = Vec::new();
            for (i, (f, a)) in layers[first_full..].iter().enumerate() {
                let src = self.src(&f.media);
                let [cx0, cy0, cw, ch] = f.crop;
                let solid = (ch - l.fade).max(0.0);
                let mut parts = vec![crop_node(&format!("odo.list{li}.f{i}"), src, [cx0, cy0, cw, solid], [0.0, 0.0, cw, solid], 1.0)];
                // The cut bottom edge fades out in bands of the real pixels.
                let bands = 8;
                for b in 0..bands {
                    let b0 = solid + (ch - solid) * b as f32 / bands as f32;
                    let bh = (ch - solid) / bands as f32;
                    let a = 1.0 - (b as f32 + 0.5) / bands as f32;
                    parts.push(crop_node(&format!("odo.list{li}.f{i}.fade{b}"), src, [cx0, cy0 + b0, cw, bh], [0.0, b0, cw, bh], a));
                }
                kids.push(Node::group(parts).opacity(if i == 0 { 1.0 } else { *a }).node());
            }
            let full_h = l.frames[0].crop[3];
            let reveal = full_h * shown;
            let tr = Affine::translate(x + l.anchor[0] * s, y + l.anchor[1] * s).then(Affine::scale(s, s));
            v.push(Node::group(kids).clip(Clip { x: -2.0, y: 0.0, w: l.frames.iter().map(|f| f.crop[2]).fold(0.0, f32::max) + 4.0, h: reveal, rx: 0.0 }).opacity(shown).transform(tr).node());
        }
        v
    }

    fn odometer_nodes(&self, t: f32, fonts: &crate::text::FontBook) -> Vec<Node> {
        let o = &self.p.odometer;
        let r = self.roll_at(t);
        let (from, to, start, dur) = if t < r.start { (None, r.to, r.start, r.dur) } else { (r.from, r.to, r.start, r.dur) };
        let fs = from.map(|v| v.to_string());
        let ts = to.to_string();
        let n = fs.as_ref().map(|s| s.len()).unwrap_or(0).max(ts.len());
        let pad = |s: &str| -> Vec<Option<u8>> {
            let mut d: Vec<Option<u8>> = vec![None; n - s.len()];
            d.extend(s.bytes().map(|b| Some(b - b'0')));
            d
        };
        let fd = fs.as_deref().map(pad).unwrap_or_else(|| vec![None; n]);
        let td = pad(&ts);
        let up = to >= from.unwrap_or(0);
        let style = TextStyle { size: o.size, weight: self.weight, letter_spacing_em: 0.0, fill: self.ink };
        let pitch = self.cap + o.size * 0.2;
        let win_top = o.baseline - self.cap - o.size * 0.07;
        let win_h = self.cap + o.size * 0.14;
        let mut x = o.x;
        let mut kids: Vec<Node> = Vec::new();
        for j in 0..n {
            let from_right = n - 1 - j;
            let span = (dur - 0.12 * from_right as f32).max(dur * 0.4);
            let k = if t < start { 0.0 } else { ease_out_cubic(progress(t, start, span)) };
            let (a, b) = (fd[j], td[j]);
            // Glyph sequence for this wheel and how far along it the wheel is.
            let seq: Vec<Option<u8>> = match (a, b) {
                (Some(a), Some(b)) => {
                    let base = if up { (b as i32 - a as i32).rem_euclid(10) } else { (a as i32 - b as i32).rem_euclid(10) };
                    let extra = if from_right == 0 { 10 } else { 0 };
                    let steps = base + extra;
                    (0..=steps).map(|m| Some((a as i32 + if up { m } else { -m }).rem_euclid(10) as u8)).collect()
                }
                (a, b) => vec![a, b],
            };
            let presence = match (a, b) {
                (None, None) => 0.0,
                (None, Some(_)) => k,
                (Some(_), None) => 1.0 - k,
                _ => 1.0,
            };
            let slot = self.digit_w * presence;
            if slot > 0.5 {
                let pos = k * (seq.len() - 1) as f32;
                let m = (pos.floor() as usize).min(seq.len() - 1);
                let f = pos - m as f32;
                let dir = if up { -1.0 } else { 1.0 };
                let mut wheel = Vec::new();
                let cx = x + slot / 2.0;
                for (g, dy) in [(seq[m], dir * f * pitch), (seq.get(m + 1).copied().flatten(), -dir * (1.0 - f) * pitch)] {
                    if let Some(d) = g {
                        if dy.abs() < pitch {
                            let ch = char::from(b'0' + d).to_string();
                            wheel.push(text(fonts, format!("odo.w{j}.{}", if dy == dir * f * pitch { "a" } else { "b" }), Role::Centerpiece, cx, o.baseline + dy, &ch, style, Anchor::Middle).into());
                        }
                    }
                }
                kids.push(Node::group(wheel).clip(Clip { x, y: win_top, w: slot.max(1.0), h: win_h, rx: 0.0 }).node());
            }
            x += slot;
        }
        let unit_style = TextStyle { size: o.unit_size, weight: self.unit_weight, letter_spacing_em: self.letter_spacing_em, fill: self.unit_fill };
        kids.push(text(fonts, "odo.unit", Role::Centerpiece, x + o.gap, o.baseline, &o.unit, unit_style, Anchor::Start).into());
        let _ = self.unit_w;
        // Squash on landing, anchored on the baseline at the number's left edge.
        let q = squash(t, r.lands()) * 0.1 * o.squash;
        let tr = Affine::scale_about(1.0 + 0.55 * q, 1.0 - q, o.x, o.baseline);
        vec![Node::group(kids).transform(tr).node()]
    }
}

impl Centerpiece for KgOdometer {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let intro = ease_out_cubic(progress(t, 0.0, 0.45));
        let rise = Affine::translate(0.0, 28.0 * (1.0 - intro));
        let mut v = self.card_nodes(t);
        v.extend(self.hero_nodes(t));
        v.extend(self.odometer_nodes(t, cx.fonts));
        vec![Node::group(v).opacity(lerp(0.0, 1.0, intro)).transform(rise).node()]
    }
}
