//! # bar-race
//!
//! A vertical bar chart on a true zero baseline races up against a standing
//! reference line (e.g. 50%). Every bar starts at the same moment with the
//! same initial speed, so lower values stop first, each on an ease-out stop,
//! with its value counting up inside the bar base. A beat later chosen bars
//! take the accent (e.g. the ones that stopped short of the line). Then every
//! bar that carries `groups` splits in two (e.g. men and women), left to right
//! on a short stagger: the halves slide apart, take their group colours (ink
//! and accent, keyed by a legend above the plot) and climb or settle to their
//! own true values while their labels count. Bars without `groups` dim. An
//! optional small note fades in under
//! the chart for the closing context. Bars are always drawn at the values in
//! the spec, on a linear axis from 0 to `scaleMax`; labels are formatted from
//! those same values (`decimals`), never typed separately.
//!
//! When to use: "how does X change across a few bands, and where does it cross
//! a threshold", then the same bands split into two groups.
//!
//! ## How to remix
//! - `bars`: 2 to 6 `{label, sub?, value, groups?: [a, b]}`; `sub` is a second
//!   label line, `groups` the two group values the bar splits into.
//! - `line`, `lineLabel`: the standing reference value and its text
//!   (`line: null` drops it). `scaleMax` sets the axis top (0 is always the base).
//! - `decimals`, `suffix`: how values are printed (bars and counting labels).
//! - `appearAt`, `raceAt`, `raceFor`: when the empty plot and the line arrive,
//!   when the race starts and how long the tallest bar takes. Shorter bars
//!   take proportionally less time (same start speed: a real race).
//! - `highlight`: `{bars: [i...], at}` turns those bars to the accent.
//! - `morph`: `{at, for, stagger}` with `then: [a, b]` on each split bar: the
//!   split bars glide to a second pair of values (e.g. after a made vs a missed
//!   attempt) while their labels count. Set `split.at` before `raceAt` to race
//!   the group bars directly, with no pooled phase.
//! - `split`: `{at, for, stagger, decimals, labels: [a, b], legend, dim}`: when
//!   and how fast the bars split, the per-bar delay, how group values print,
//!   the legend names (group a = ink, group b = accent), and how far bars
//!   without `groups` recede.
//! - `note`: `{text, at, size}` small closing line under the chart.
//! - `plot`: `[x, y, w, h]` from the top of `scaleMax` to the baseline;
//!   `barRatio`, `valueSize`, `labelSize`, `subSize`: proportions and type.
//!
//! Colours come only from tokens: bars `secondary`, accent bars `accent`,
//! split groups `ink` and `accent`,
//! labels inside bars `canvas`, text and the line `ink`, baseline `borderStrong`.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::components::numbers::format_number;
use crate::display::{Anchor, Node, PathBuilder, RectNode, Role, Stroke, TextStyle, tabular_text, text};
use crate::brand::BrandId;
use crate::ease::{ease_in_out_cubic, ease_out_cubic, lerp, progress, smoothstep};
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "bar-race",
    brands: &[BrandId::Meetcal, BrandId::Atlas],
    summary: "Bars race up on a zero baseline against a standing reference line, stop at their true values, then every bar splits into two groups",
    default_duration: 13.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bar {
    label: String,
    #[serde(default)]
    sub: Option<String>,
    value: f64,
    #[serde(default)]
    groups: Option<[f64; 2]>,
    /// Group values the split bars morph to at `morph.at` (e.g. a second condition).
    #[serde(default)]
    then: Option<[f64; 2]>,
}

fn d_morph_for() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Morph {
    at: f32,
    #[serde(default = "d_morph_for", rename = "for")]
    dur: f32,
    #[serde(default = "d_stagger")]
    stagger: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Highlight {
    bars: Vec<usize>,
    at: f32,
}

fn d_split_for() -> f32 {
    0.9
}
fn d_dim() -> f32 {
    0.3
}
fn d_stagger() -> f32 {
    0.12
}
fn d_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Split {
    at: f32,
    #[serde(default = "d_split_for", rename = "for")]
    dur: f32,
    #[serde(default = "d_stagger")]
    stagger: f32,
    #[serde(default)]
    decimals: usize,
    labels: [String; 2],
    #[serde(default = "d_true")]
    legend: bool,
    #[serde(default = "d_dim")]
    dim: f32,
}

fn d_note_size() -> f32 {
    38.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    text: String,
    at: f32,
    #[serde(default = "d_note_size")]
    size: f32,
}

fn d_scale() -> f64 {
    100.0
}
fn d_line() -> Option<f64> {
    Some(50.0)
}
fn d_suffix() -> String {
    "%".into()
}
fn d_decimals() -> usize {
    1
}
fn d_appear() -> f32 {
    0.45
}
fn d_race_at() -> f32 {
    2.5
}
fn d_race_for() -> f32 {
    1.7
}
fn d_ratio() -> f32 {
    0.7
}
fn d_value_size() -> f32 {
    40.0
}
fn d_label_size() -> f32 {
    32.0
}
fn d_sub_size() -> f32 {
    28.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    bars: Vec<Bar>,
    #[serde(default = "d_scale")]
    scale_max: f64,
    #[serde(default = "d_line")]
    line: Option<f64>,
    #[serde(default)]
    line_label: Option<String>,
    #[serde(default = "d_decimals")]
    decimals: usize,
    #[serde(default = "d_suffix")]
    suffix: String,
    #[serde(default = "d_appear")]
    appear_at: f32,
    #[serde(default = "d_race_at")]
    race_at: f32,
    #[serde(default = "d_race_for")]
    race_for: f32,
    #[serde(default)]
    highlight: Option<Highlight>,
    #[serde(default)]
    morph: Option<Morph>,
    #[serde(default)]
    split: Option<Split>,
    #[serde(default)]
    note: Option<Note>,
    #[serde(default)]
    plot: Option<[f32; 4]>,
    #[serde(default = "d_ratio")]
    bar_ratio: f32,
    #[serde(default = "d_value_size")]
    value_size: f32,
    #[serde(default = "d_label_size")]
    label_size: f32,
    #[serde(default = "d_sub_size")]
    sub_size: f32,
}

#[derive(Debug)]
pub struct BarRace {
    p: Params,
    /// [x, y_top, w, h]: y_top is where `scale_max` sits, y_top + h the baseline.
    plot: [f32; 4],
    max_value: f64,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    if p.bars.len() < 2 || p.bars.len() > 6 {
        bail!("bar-race: 2 to 6 bars, got {}", p.bars.len());
    }
    let all: Vec<f64> = p.bars.iter().flat_map(|b| std::iter::once(b.value).chain(b.groups.iter().flatten().copied()).chain(b.then.iter().flatten().copied())).collect();
    // Race speed: the tallest value that races (pooled bars, or group bars split before the race).
    let max_value = p.bars.iter().flat_map(|b| std::iter::once(b.value).chain(b.groups.iter().flatten().copied())).fold(0.0, f64::max);
    if all.iter().any(|v| *v < 0.0 || *v > p.scale_max) {
        bail!("bar-race: values must be within 0..scaleMax ({})", p.scale_max);
    }
    if p.morph.is_some() && p.bars.iter().any(|b| b.groups.is_some() != b.then.is_some()) {
        bail!("bar-race: with `morph`, every bar that has `groups` needs `then` (and vice versa)");
    }
    if p.split.is_some() && p.bars.iter().all(|b| b.groups.is_none()) {
        bail!("bar-race: `split` needs `groups` on at least one bar");
    }
    let s = cx.stage;
    let plot = p.plot.unwrap_or([s[0], s[1] + 40.0, s[2] - 20.0, 640.0]);
    Ok(Box::new(BarRace { p, plot, max_value }))
}

impl BarRace {
    fn y_of(&self, v: f64) -> f32 {
        let [_, y, _, h] = self.plot;
        y + h - h * (v / self.p.scale_max) as f32
    }

    /// Height of bar `i` at time t during the race (same start speed for every bar).
    fn raced(&self, i: usize, t: f32) -> f64 {
        let v = self.p.bars[i].value;
        let dur = (self.p.race_for * (v / self.max_value) as f32).max(0.25);
        v * ease_out_cubic(progress(t, self.p.race_at, dur)) as f64
    }

    fn style(&self, cx: &FrameCx, size: f32, fill: crate::color::Rgb) -> TextStyle {
        TextStyle { size, weight: cx.tokens.font.display_weight, letter_spacing_em: cx.tokens.font.display_letter_spacing_em, fill }
    }

    /// One bar: neutral body, a colour overlay at its opacity, value label inside its base.
    #[allow(clippy::too_many_arguments)]
    fn bar(&self, cx: &FrameCx, id: &str, x: f32, w: f32, v: f64, label: &str, overlay: (crate::color::Rgb, f32), opacity: f32, label_k: f32, label_size: f32) -> Node {
        let c = &cx.tokens.colors;
        let base = self.y_of(0.0);
        let top = self.y_of(v);
        let h = (base - top).max(0.0);
        let mut kids: Vec<Node> = Vec::new();
        if h > 0.5 {
            let rx = 8.0_f32.min(h / 2.0).min(w / 2.0);
            kids.push(RectNode::new(format!("{id}.body"), Role::Centerpiece, x, top, w, h).fill(c.secondary).rx(rx).into());
            if overlay.1 > 0.001 {
                kids.push(RectNode::new(format!("{id}.fill"), Role::Centerpiece, x, top, w, h).fill(overlay.0).rx(rx).opacity(overlay.1).into());
            }
            let vs = self.style(cx, label_size, c.canvas);
            let cap = cx.fonts.vmetrics(vs.weight).cap * vs.size;
            let shown = smoothstep(progress(h, cap + 36.0, 36.0)) * label_k;
            if shown > 0.0 {
                // Labels sit at the bar's base so the reference line never crosses them.
                kids.push(tabular_text(cx.fonts, format!("{id}.value"), Role::Centerpiece, x + w / 2.0, base - 18.0, label, vs, Anchor::Middle).opacity(shown).into());
            }
        }
        Node::group(kids).opacity(opacity).node()
    }
}

impl Centerpiece for BarRace {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let c = &cx.tokens.colors;
        let t = cx.t;
        let [px, py, pw, _] = self.plot;
        let base = self.y_of(0.0);
        let appear = ease_out_cubic(progress(t, p.appear_at, 0.5));
        if appear <= 0.0 {
            return vec![];
        }
        let n = p.bars.len();
        let slot_w = pw / n as f32;
        let bw = slot_w * p.bar_ratio;
        let hl_k = p.highlight.as_ref().map(|h| ease_in_out_cubic(progress(t, h.at, 0.45))).unwrap_or(0.0);
        // Overall split progress (for dimming bars without groups and the legend).
        let split_all = p.split.as_ref().map(|s| ease_in_out_cubic(progress(t, s.at, s.dur))).unwrap_or(0.0);
        let group_colors = [c.ink, c.accent];

        let mut v: Vec<Node> = Vec::new();
        v.push(RectNode::new("bar-race.baseline", Role::Centerpiece, px, base, pw * appear, 2.0).fill(c.border_strong).into());

        let ls = self.style(cx, p.label_size, c.ink);
        let ss = self.style(cx, p.sub_size, c.ink);
        let lcap = cx.fonts.vmetrics(ls.weight).cap * ls.size;
        let row1 = base + 22.0 + lcap;
        let row2 = row1 + p.sub_size * 1.25;
        let rise = 24.0 * (1.0 - appear);

        for (i, b) in p.bars.iter().enumerate() {
            let cxs = px + slot_w * (i as f32 + 0.5);
            let hl = p.highlight.as_ref().map(|h| h.bars.contains(&i)).unwrap_or(false);
            let id = format!("bar-race.bar{i}");
            let h = self.raced(i, t);
            let (k, kv) = match (&p.split, &b.groups) {
                (Some(s), Some(_)) => {
                    let at = s.at + i as f32 * s.stagger;
                    (ease_in_out_cubic(progress(t, at, s.dur)), ease_out_cubic(progress(t, at + s.dur * 0.35, s.dur)))
                }
                _ => (0.0, 0.0),
            };
            let accent = if hl { hl_k * (1.0 - k) } else { 0.0 };
            let dim = if b.groups.is_none() { lerp(1.0, p.split.as_ref().map(|s| s.dim).unwrap_or(1.0), split_all) } else { 1.0 };
            if let (Some(s), Some(groups), true) = (&p.split, &b.groups, k > 0.0) {
                let gap = 8.0;
                let sub_w = lerp(bw, (slot_w * 0.94 - gap) / 2.0, k);
                let off = k * (sub_w / 2.0 + gap / 2.0);
                let label_k = smoothstep(progress(k, 0.6, 0.4));
                let size = p.value_size.min(sub_w * 0.36);
                for (j, g) in groups.iter().enumerate() {
                    let sign = if j == 0 { -1.0 } else { 1.0 };
                    // A group bar races too when the split happens before the race.
                    let g_dur = (p.race_for * (*g / self.max_value) as f32).max(0.25);
                    let g_raced = *g as f32 * ease_out_cubic(progress(t, p.race_at, g_dur));
                    let mut val = lerp(h as f32, g_raced, kv) as f64;
                    if let (Some(m), Some(then)) = (&p.morph, &b.then) {
                        let mk = ease_in_out_cubic(progress(t, m.at + i as f32 * m.stagger, m.dur));
                        val = lerp(val as f32, then[j] as f32, mk) as f64;
                    }
                    let label = format!("{}{}", format_number(val, s.decimals), p.suffix);
                    // Keep the coral fading out underneath while the group colour comes in.
                    let mut node = self.bar(cx, &format!("{id}.g{j}"), cxs + sign * off - sub_w / 2.0, sub_w, val, &label, (group_colors[j], k), 1.0, label_k, size);
                    if accent > 0.001 {
                        node = Node::group(vec![
                            self.bar(cx, &format!("{id}.g{j}.hl"), cxs + sign * off - sub_w / 2.0, sub_w, val, "", (c.accent, accent), 1.0, 0.0, size),
                            node,
                        ])
                        .node();
                    }
                    v.push(node);
                }
            } else {
                let label = format!("{}{}", format_number(h, p.decimals), p.suffix);
                v.push(self.bar(cx, &id, cxs - bw / 2.0, bw, h, &label, (c.accent, accent), dim, 1.0, p.value_size));
            }
            let mut labels = vec![Node::from(text(cx.fonts, format!("{id}.label"), Role::Centerpiece, cxs, row1 + rise, &b.label, ls, Anchor::Middle).opacity(appear))];
            if let Some(sub) = &b.sub {
                labels.push(text(cx.fonts, format!("{id}.sub"), Role::Centerpiece, cxs, row2 + rise, sub, ss, Anchor::Middle).opacity(appear).into());
            }
            v.push(Node::group(labels).opacity(dim).node());
        }

        // Legend: group a (ink) and group b (accent) swatches above the plot.
        if let Some(s) = p.split.as_ref().filter(|s| s.legend) {
            let k = ease_out_cubic(progress(t, s.at, 0.5));
            if k > 0.0 {
                let st = self.style(cx, p.sub_size + 4.0, c.ink);
                let cap = cx.fonts.vmetrics(st.weight).cap * st.size;
                let y = py - 56.0 + 16.0 * (1.0 - k);
                let sw = cap;
                let mut x = px;
                let mut kids: Vec<Node> = Vec::new();
                for (j, name) in s.labels.iter().enumerate() {
                    kids.push(RectNode::new(format!("bar-race.legend{j}.swatch"), Role::Centerpiece, x, y - cap, sw, sw).fill(group_colors[j]).rx(5.0).into());
                    let node = text(cx.fonts, format!("bar-race.legend{j}"), Role::Centerpiece, x + sw + 12.0, y, name, st, Anchor::Start);
                    x += sw + 12.0 + node.width + 36.0;
                    kids.push(node.into());
                }
                v.push(Node::group(kids).opacity(k).node());
            }
        }

        // The standing reference line: drawn over the bars, dashed, with its label.
        if let Some(lv) = p.line {
            let y = self.y_of(lv);
            let draw = ease_in_out_cubic(progress(t, p.appear_at + 0.15, 0.7));
            if draw > 0.0 {
                let mut pb = PathBuilder::new();
                pb.move_to(px, y).line_to(px + pw * draw, y);
                let mut path = pb.build("bar-race.line", Role::Centerpiece);
                path.stroke = Some(Stroke { color: c.ink, width: 3.0, dash: Some((14.0, 10.0)) });
                v.push(path.into());
            }
            if let Some(lt) = &p.line_label {
                let st = self.style(cx, p.sub_size, c.ink);
                let k = ease_out_cubic(progress(t, p.appear_at + 0.6, 0.4));
                v.push(text(cx.fonts, "bar-race.line.label", Role::Centerpiece, px + pw, y - 14.0, lt, st, Anchor::End).opacity(k).into());
            }
        }

        if let Some(note) = &p.note {
            let k = ease_out_cubic(progress(t, note.at, 0.45));
            if k > 0.0 {
                let st = self.style(cx, note.size, c.ink);
                let lsp = st.letter_spacing_em * st.size;
                // Balanced wrap: the narrowest width that keeps the same line count (no orphan word).
                let mut lines = cx.fonts.wrap(&note.text, st.size, st.weight, lsp, pw);
                let count = lines.len();
                let mut width = pw;
                while width > pw * 0.4 {
                    let tryl = cx.fonts.wrap(&note.text, st.size, st.weight, lsp, width - 10.0);
                    if tryl.len() != count {
                        break;
                    }
                    width -= 10.0;
                    lines = tryl;
                }
                let cap = cx.fonts.vmetrics(st.weight).cap * st.size;
                let top = row2 + 30.0 + cap + 20.0 * (1.0 - k);
                for (li, l) in lines.iter().enumerate() {
                    v.push(text(cx.fonts, format!("bar-race.note.l{li}"), Role::Centerpiece, px, top + li as f32 * st.size * 1.22, l, st, Anchor::Start).opacity(k).into());
                }
            }
        }
        v
    }
}
