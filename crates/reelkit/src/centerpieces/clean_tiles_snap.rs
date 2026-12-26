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
//! - `layers`, `pointers`: the capture and the pointer, see `components/scene.rs`.
//! - `tally`: `{at, bottom, stacks: [{x, label, perRound, total}], grows,
//!   rounds, tileW, tileH, gap, roundGap, snaps: [{at, from, flight}], after,
//!   resultAt}`: stack `grows` gains one tile per round, in order, one per
//!   `snaps` entry; `total` is each stack's starting total and `after` the
//!   growing stack's new total.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::color::Rgb;
use crate::components::pointer::Pointer;
use crate::components::scene::{Scene, SceneP};
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Anchor, Node, RectNode, Role, Stroke, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep, spring_pop};
use crate::text::FontBook;
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "clean-tiles-snap",
    brands: &[BrandId::Atlas],
    summary: "clean-tiles-snap: a real cell edit, then one blue tile per round leaves the edited cell and presses into a gap that opens in its round of an editorial per-lift stack; that total steps up, the other stack never moves",
    default_duration: 13.0,
    build,
};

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
    #[serde(flatten)]
    scene: SceneP,
    tally: TallyP,
}

#[derive(Debug, Clone, Copy)]
struct Colors {
    ink: Rgb,
    accent: Rgb,
    secondary: Rgb,
    border_strong: Rgb,
}

#[derive(Debug)]
pub struct CleanTilesSnap {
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
        scene,
        c: Colors { ink: c.ink, accent: c.accent, secondary: c.secondary, border_strong: c.border_strong },
        display_weight: cx.fonts.resolve_weight(cx.tokens.font.display_weight),
        label_weight: cx.fonts.resolve_weight(cx.tokens.font.label_weight),
        p,
    };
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
        self.scene.clicks()
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let t = cx.t;
        let mut v = self.scene.layer_nodes(t);
        v.extend(self.tally_nodes(cx.fonts, t));
        v.extend(self.scene.pointer_nodes(t));
        v
    }
}
