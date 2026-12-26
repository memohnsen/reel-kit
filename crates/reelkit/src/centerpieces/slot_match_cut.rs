//! # slot-match-cut
//!
//! One real card, one real slot. Real document crops (the PDFs the app
//! replaces) drop onto the stage overlapping at an angle, then step back as a
//! real app screen settles. A coral ring finds one card on it, a pointer clicks a real button, and the
//! app's own after-frame (its confirmation) cross-fades in. Then the card lifts
//! out of that after-frame and match-cuts into its exact slot on a second real
//! capture (another app), shrinking on a critically damped spring until it sits
//! on the slot, where it dissolves to reveal the real slot under the ring.
//!
//! Only real app frames: every image is a crop of a supplied capture. The kit
//! draws the ring, the pointer and its click pulse, all in token colours.
//!
//! When to use: "it lands right where it belongs": a session into a calendar,
//! a row into a list, a total into a board. One card only; it never fills a
//! whole grid.
//!
//! ## How to remix
//! - `rect`: `[x, y, w]` where every capture is placed (full content width on
//!   MeetCal); each capture's height follows its aspect.
//! - `papers`: `[{capture, center: [x, y], w, rot, at}]`: document crops placed
//!   by centre, width and angle (degrees), back to front; each settles in at
//!   `at` on a critically damped spring with a short drop and fade.
//! - `detail`, `detailAt`: the app screen that takes over as the papers step back.
//! - `card`, `highlightAt`: the source rect `[x, y, w, h]` (capture pixels) of
//!   the one card, and when the ring finds it.
//! - `cursor`: `{from, to, at, arrive, press, out}` (canvas pixels, seconds).
//! - `saved`, `savedAt`: the real after-frame that proves the action happened.
//! - `slot`: `{capture, rect}`: the second capture and the slot's source rect.
//! - `liftAt`, `flyAt`, `landAt`: lift, flight and landing of the match cut.
//! - `ringPad`, `radius`: the ring's breathing room and corner radius.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::components::capture::CaptureFrame;
use crate::components::safezones::{SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{Node, PathBuilder, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep, spring_critical};
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "slot-match-cut",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "Real document crops overlap at an angle, a pointer clicks a real action and its real confirmation shows, then one real card match-cuts into its exact slot on a second real capture",
    default_duration: 12.0,
    build,
};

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
struct SlotP {
    capture: String,
    rect: [f32; 4],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaperP {
    capture: String,
    center: [f32; 2],
    w: f32,
    #[serde(default)]
    rot: f32,
    at: f32,
}
fn d_pad() -> f32 {
    10.0
}
fn d_radius() -> f32 {
    20.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    #[serde(default)]
    rect: Option<[f32; 3]>,
    papers: Vec<PaperP>,
    detail: String,
    detail_at: f32,
    card: [f32; 4],
    highlight_at: f32,
    cursor: CursorP,
    saved: String,
    saved_at: f32,
    slot: SlotP,
    lift_at: f32,
    fly_at: f32,
    land_at: f32,
    #[serde(default = "d_pad")]
    ring_pad: f32,
    #[serde(default = "d_radius")]
    radius: f32,
}

#[derive(Debug)]
pub struct SlotMatchCut {
    p: Params,
    papers: Vec<CaptureFrame>,
    detail: CaptureFrame,
    saved: CaptureFrame,
    card: CaptureFrame,
    calendar: CaptureFrame,
    /// Canvas rects [x, y, w, h].
    card_rect: [f32; 4],
    slot_rect: [f32; 4],
    stage_out: f32,
    ink: crate::color::Rgb,
    canvas: crate::color::Rgb,
    accent: crate::color::Rgb,
}

/// Rotate `deg` degrees about (px, py).
fn rot_about(deg: f32, px: f32, py: f32) -> Affine {
    Affine::translate(px, py).then(Affine::rotate_deg(deg)).then(Affine::translate(-px, -py))
}

/// Map a source-pixel rect inside `f`'s crop to canvas pixels.
fn to_canvas(f: &CaptureFrame, r: [f32; 4]) -> [f32; 4] {
    let s = f.dest[2] / f.crop[2];
    [f.dest[0] + (r[0] - f.crop[0]) * s, f.dest[1] + (r[1] - f.crop[1]) * s, r[2] * s, r[3] * s]
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let [x, y, w] = p.rect.unwrap_or([cx.stage[0], cx.stage[1] + 40.0, cx.stage[2] - 20.0]);
    if x + w > SAFE_RIGHT {
        bail!("captures reach x={} past the 960 safe edge", x + w);
    }
    let place = |r: &str| -> Result<CaptureFrame> {
        let e = cx.media(r)?.clone();
        let mut f = CaptureFrame::fit_width(&e, None, x, y, w);
        f.radius = p.radius;
        if f.dest[1] < SAFE_TOP || f.dest[1] + f.dest[3] > SAFE_BOTTOM {
            bail!("{r} spans y {:.0}..{:.0}, outside the safe band; crop it shorter", f.dest[1], f.dest[1] + f.dest[3]);
        }
        Ok(f)
    };
    let mut papers = Vec::new();
    for pp in &p.papers {
        let e = cx.media(&pp.capture)?.clone();
        let mut f = CaptureFrame::fit_width(&e, None, 0.0, 0.0, pp.w);
        f.dest[0] = pp.center[0] - pp.w / 2.0;
        f.dest[1] = pp.center[1] - f.dest[3] / 2.0;
        f.radius = 6.0;
        let r = rot_about(pp.rot, pp.center[0], pp.center[1]).map_bounds([f.dest[0], f.dest[1], f.dest[0] + f.dest[2], f.dest[1] + f.dest[3]]);
        if r[2] > SAFE_RIGHT || r[1] < SAFE_TOP || r[3] > SAFE_BOTTOM - 40.0 || r[0] < 0.0 {
            bail!("paper {} spans {:?} once rotated, outside the safe band", pp.capture, r);
        }
        papers.push(f);
    }
    let detail = place(&p.detail)?;
    let saved = place(&p.saved)?;
    let calendar = place(&p.slot.capture)?;
    let card_rect = to_canvas(&saved, p.card);
    let slot_rect = to_canvas(&calendar, p.slot.rect);
    let saved_entry = cx.media(&p.saved)?.clone();
    let mut card = CaptureFrame::fit_width(&saved_entry, Some(p.card), card_rect[0], card_rect[1], card_rect[2]);
    card.radius = p.radius * 0.8;
    let c = &cx.tokens.colors;
    Ok(Box::new(SlotMatchCut {
        papers,
        detail,
        saved,
        card,
        calendar,
        card_rect,
        slot_rect,
        stage_out: cx.stage_out_at,
        ink: c.ink,
        canvas: c.canvas,
        accent: c.accent,
        p,
    }))
}

impl SlotMatchCut {
    fn ring(&self, id: &str, r: [f32; 4], a: f32, grow: f32) -> Node {
        let pad = self.p.ring_pad + grow;
        RectNode::new(id, Role::Centerpiece, r[0] - pad, r[1] - pad, r[2] + pad * 2.0, r[3] + pad * 2.0)
            .stroke(Stroke::solid(self.accent, 5.0))
            .rx(self.p.radius * 0.8 + pad)
            .opacity(a)
            .into()
    }

    /// The pointer with its tip at (x, y), `q` seconds after the press.
    fn pointer(&self, x: f32, y: f32, q: f32, a: f32) -> Vec<Node> {
        if a <= 0.002 {
            return vec![];
        }
        let press = if (0.0..0.24).contains(&q) { (q / 0.24 * std::f32::consts::PI).sin() } else { 0.0 };
        let s = 1.0 - 0.16 * press;
        let mut v = Vec::new();
        if (0.0..0.5).contains(&q) {
            let r = 14.0 + 50.0 * ease_out_cubic(q / 0.5);
            let ra = 0.8 * (1.0 - q / 0.5);
            v.push(RectNode::new("match.cursor.pulse", Role::Centerpiece, x - r, y - r, 2.0 * r, 2.0 * r).stroke(Stroke::solid(self.accent, 4.0)).rx(r).opacity(ra).into());
        }
        let mut pb = PathBuilder::new();
        let k = 1.7;
        let pts = [(0.0, 0.0), (0.0, 25.0), (6.0, 19.5), (10.0, 28.5), (14.0, 26.8), (10.2, 18.0), (18.0, 18.0)];
        pb.move_to(pts[0].0 * k, pts[0].1 * k);
        for (px, py) in &pts[1..] {
            pb.line_to(px * k, py * k);
        }
        pb.close();
        let mut path = pb.build("match.cursor.arrow", Role::Centerpiece);
        path.fill = Some(self.ink);
        path.stroke = Some(Stroke::solid(self.canvas, 2.5));
        path.opacity = 1.0;
        v.push(Node::group(vec![path.into()]).transform(Affine::translate(x, y).then(Affine::scale(s, s))).node());
        vec![Node::group(v).opacity(a).node()]
    }
}

impl Centerpiece for SlotMatchCut {
    fn clicks(&self) -> Vec<f32> {
        vec![self.p.cursor.press]
    }

    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let t = cx.t;
        let mut v = Vec::new();

        // ---- beat 1: the papers land overlapping at an angle, then step back ----
        let detail_in = smoothstep(progress(t, p.detail_at, 0.35));
        let back = smoothstep(progress(t, p.detail_at - 0.6, 0.65));
        if back < 1.0 {
            let mut stack = Vec::new();
            for (i, (f, pp)) in self.papers.iter().zip(&p.papers).enumerate() {
                if t < pp.at {
                    continue;
                }
                let k = spring_critical(t - pp.at, 9.0).clamp(0.0, 1.0);
                let a = smoothstep(progress(t, pp.at, 0.3));
                let (cx0, cy0) = (pp.center[0], pp.center[1]);
                let s = lerp(1.06, 1.0, k) * lerp(1.0, 0.94, back);
                let rot = pp.rot * lerp(1.6, 1.0, k);
                let tf = Affine::translate(0.0, lerp(-70.0, 0.0, k) + 60.0 * back)
                    .then(rot_about(rot, cx0, cy0))
                    .then(Affine::scale_about(s, s, cx0, cy0));
                stack.push(Node::group(vec![f.nodes(&format!("match.paper{i}"), t, Role::Capture)]).opacity(a).transform(tf).node());
            }
            v.push(Node::group(stack).opacity(1.0 - back).node());
        }

        // ---- beat 2: the real screen, ring, click, real confirmation ------------
        let calendar_in = smoothstep(progress(t, p.lift_at + 0.2, 0.45));
        let screen_out = 1.0 - smoothstep(progress(t, p.lift_at + 0.05, 0.4));
        let saved_in = smoothstep(progress(t, p.saved_at, 0.22));
        if detail_in > 0.0 && screen_out > 0.0 {
            v.push(Node::group(vec![self.detail.nodes("match.detail", t, Role::Capture)]).opacity(detail_in * (1.0 - saved_in) * screen_out).node());
            if saved_in > 0.0 {
                v.push(Node::group(vec![self.saved.nodes("match.saved", t, Role::Capture)]).opacity(saved_in * screen_out).node());
            }
        }
        // ---- beat 3: the slot capture under the flight -------------------------
        if calendar_in > 0.0 {
            v.push(Node::group(vec![self.calendar.nodes("match.calendar", t, Role::Capture)]).opacity(calendar_in).node());
        }

        // ---- the card: lifts out of the after-frame and flies to its slot ----
        let lifted = smoothstep(progress(t, p.lift_at, 0.3));
        let fly = spring_critical(t - p.fly_at, 7.5).clamp(0.0, 1.0) * if t >= p.fly_at { 1.0 } else { 0.0 };
        let land_fade = smoothstep(progress(t, p.land_at, 0.35));
        let a = self.card_rect;
        let b = self.slot_rect;
        // uniform scale: match the slot's width, centre on the slot
        let s_end = b[2] / a[2];
        let s = lerp(1.0 + 0.04 * lifted, s_end, fly);
        let (acx, acy) = (a[0] + a[2] / 2.0, a[1] + a[3] / 2.0);
        let (bcx, bcy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        let arc = (fly * std::f32::consts::PI).sin() * 40.0;
        let (ccx, ccy) = (lerp(acx, bcx, fly), lerp(acy, bcy, fly) - arc);
        let card_tf = Affine::translate(ccx - acx, ccy - acy).then(Affine::scale_about(s, s, acx, acy));
        if lifted > 0.0 && land_fade < 1.0 {
            v.push(Node::group(vec![self.card.nodes("match.card", t, Role::Capture)]).opacity(1.0 - land_fade).transform(card_tf).node());
        }

        // ---- the coral ring: finds the card, rides with it, stays on the slot ----
        let ring_a = smoothstep(progress(t, p.highlight_at, 0.3)) * (1.0 - smoothstep(progress(t, self.stage_out - 0.1, 0.3)));
        if ring_a > 0.0 {
            let find = spring_critical(t - p.highlight_at, 8.0);
            let grow = 22.0 * (1.0 - find.clamp(0.0, 1.0));
            let r = if t < p.lift_at {
                a
            } else {
                // follow the card's transformed rect, then snap to the slot rect
                let m = card_tf.map_bounds([a[0], a[1], a[0] + a[2], a[1] + a[3]]);
                let k = smoothstep(progress(t, p.land_at - 0.1, 0.3));
                [lerp(m[0], b[0], k), lerp(m[1], b[1], k), lerp(m[2] - m[0], b[2], k), lerp(m[3] - m[1], b[3], k)]
            };
            let pulse = if t >= p.land_at { 10.0 * (1.0 - ease_out_cubic(progress(t, p.land_at, 0.45))) * progress(t, p.land_at, 0.08) } else { 0.0 };
            v.push(self.ring("match.ring", r, ring_a, grow + pulse));
        }

        // ---- the pointer ---------------------------------------------------------
        let c = &p.cursor;
        let ca = smoothstep(progress(t, c.at, 0.2)) * (1.0 - smoothstep(progress(t, c.out, 0.25)));
        let m = ease_in_out_cubic(progress(t, c.at, c.arrive - c.at));
        let arc = (m * std::f32::consts::PI).sin() * 50.0;
        v.extend(self.pointer(lerp(c.from[0], c.to[0], m), lerp(c.from[1], c.to[1], m) - arc, t - c.press, ca));
        v
    }
}
