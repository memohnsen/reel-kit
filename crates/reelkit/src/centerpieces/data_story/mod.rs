//! # data-story
//!
//! A data reel without new code: one chart per headline, drawn from the spec's `data`
//! block (see `data.rs`). Each chart shows its sample size and the reel's filter
//! underneath, and starts with a number on screen.
//!
//! ## How to remix
//! - `charts`: one entry per headline, the hook first. `null` keeps the chart before it up
//!   for another headline; several charts use that to move on to a second step.
//! - Every chart takes `kind` and `series`, and `accent`: the label of the coral row
//!   (default: the first).
//!
//! | `kind` | Shows | Also takes |
//! | --- | --- | --- |
//! | `share-bars` | 1 to 3 full-width bars with big numbers | `scale`: value at full width |
//! | `bars` | a list of bars, one per row | `only`: some rows; `sort`: `down` or `up`; `labelSuffix` |
//! | `columns` | upright columns | `hop`: a ball steps down them, lighting each (step 2) |
//! | `stacks` | one block per unit, e.g. kilos | |
//! | `near-tie` | two almost level columns and the share they stand for | `pair`, `row`, `label` |
//! | `crowd` | 100 dots switching off row by row (the first in step 1) | `caption` |
//! | `count-dots` | one dot per athlete, attempt or class | |
//! | `one-in-n` | each share as N dots with one lit | `only`: some rows |
//! | `ring` | a share ring: one row, or 2 to 4 that add up to 100 | `label` |
//! | `attempt-lights` | made and missed lights over 1 or 2 shares, or rising to a share each | `results`: `make`, `miss` |
//! | `scale` | markers sweeping along a line, past a dashed rule | `min`, `max`, `rule`: `{value, label}` |
//! | `lines` | a line over ordered rows | `compare`: a second series; `ride`: a marker reads out each row (step 2); `highlight`; `axis` |
//! | `flow` | one column pouring into outcomes that add up to 100 | `from` |
//! | `histogram` | one thin bar per row | `mark`: coral rows; `zoom`: `[from, to]` (step 2); `versus` |

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::brand::{BrandId, Colors};
use crate::color::Rgb;
use crate::data::{Data, Series};
use crate::display::{Anchor, Node, RectNode, Role, TextNode, TextStyle, tabular_text, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, progress};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::BTreeSet;

mod columns;
mod dots;
mod histogram;
mod lines;
mod shares;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "data-story",
    brands: &[BrandId::Meetcal],
    summary: "One chart per headline from the spec's data block, with the sample size and filter shown under each",
    default_duration: 20.0,
    build,
};

/// The content's left and right edges, and its width.
const X0: f32 = 100.0;
const X1: f32 = 930.0;
const W: f32 = X1 - X0;
/// Charts end here; the sample size and the filter sit below.
const BOTTOM: f32 = 1400.0;
/// Where upright columns stand, with room for two lines of names underneath.
const BASE: f32 = BOTTOM - 64.0;
const SAMPLE_Y: f32 = 1456.0;
const FILTER_Y: f32 = 1494.0;
/// Nothing a viewer should read is drawn smaller.
const MIN_TEXT: f32 = 24.0;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Params {
    charts: Vec<Option<ChartSpec>>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum ChartSpec {
    ShareBars(shares::ShareBars),
    Bars(columns::Bars),
    Columns(columns::Columns),
    Stacks(columns::Stacks),
    NearTie(columns::NearTie),
    Crowd(dots::Crowd),
    CountDots(dots::CountDots),
    OneInN(dots::OneInN),
    Ring(shares::Ring),
    AttemptLights(dots::AttemptLights),
    Scale(shares::Scale),
    Lines(lines::Lines),
    Flow(shares::Flow),
    Histogram(histogram::Histogram),
}

trait Chart: Send + Sync + std::fmt::Debug {
    /// The series it draws, refused when they do not suit the chart.
    fn load(&self, source: &mut Source) -> Result<Vec<Series>>;

    /// Pure: the chart at one moment, from what `load` returned.
    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node>;
}

impl ChartSpec {
    fn chart(self) -> Box<dyn Chart> {
        match self {
            ChartSpec::ShareBars(c) => Box::new(c),
            ChartSpec::Bars(c) => Box::new(c),
            ChartSpec::Columns(c) => Box::new(c),
            ChartSpec::Stacks(c) => Box::new(c),
            ChartSpec::NearTie(c) => Box::new(c),
            ChartSpec::Crowd(c) => Box::new(c),
            ChartSpec::CountDots(c) => Box::new(c),
            ChartSpec::OneInN(c) => Box::new(c),
            ChartSpec::Ring(c) => Box::new(c),
            ChartSpec::AttemptLights(c) => Box::new(c),
            ChartSpec::Scale(c) => Box::new(c),
            ChartSpec::Lines(c) => Box::new(c),
            ChartSpec::Flow(c) => Box::new(c),
            ChartSpec::Histogram(c) => Box::new(c),
        }
    }
}

/// The spec's data while one chart is built, noting which series it draws.
struct Source<'a> {
    data: &'a Data,
    used: BTreeSet<String>,
}

impl Source<'_> {
    fn series(&mut self, id: &str) -> Result<Series> {
        self.used.insert(id.to_string());
        self.data.series(id).cloned()
    }

    /// A series cut down to the rows labelled `only`, in that order.
    fn rows(&mut self, id: &str, only: &[String]) -> Result<Series> {
        let mut s = self.series(id)?;
        if !only.is_empty() {
            s.rows = only.iter().map(|l| Ok(s.rows[s.position(l)?].clone())).collect::<Result<_>>()?;
        }
        Ok(s)
    }

    /// A series of percentages between `min` and `max` rows long.
    fn shares(&mut self, id: &str, only: &[String], min: usize, max: usize) -> Result<Series> {
        let s = self.rows(id, only)?;
        if s.unit != "%" {
            bail!("{id} is in {:?}, and this chart draws percentages", s.unit);
        }
        sized(&s, min, max)?;
        Ok(s)
    }
}

fn sized(s: &Series, min: usize, max: usize) -> Result<()> {
    if s.rows.len() < min || s.rows.len() > max {
        bail!("this chart takes {min} to {max} rows, not {}", s.rows.len());
    }
    Ok(())
}

/// The index of the coral row. `load` calls it too, to refuse a label no row has.
fn accent(s: &Series, label: &Option<String>) -> Result<usize> {
    label.as_ref().map_or(Ok(0), |l| s.position(l))
}

fn largest(s: &Series) -> f64 {
    s.rows.iter().map(|r| r.value).fold(f64::MIN_POSITIVE, f64::max)
}

/// What a chart draws with on one frame.
struct Draw<'a> {
    cx: &'a FrameCx<'a>,
    id: &'a str,
    /// When the chart arrives, then each further headline it stays up for.
    beats: &'a [f32],
    /// When it makes way for the next chart or the end card.
    leave: f32,
    /// The top of the space under the headline; it ends at [`BOTTOM`].
    top: f32,
}

impl Draw<'_> {
    fn colors(&self) -> &Colors {
        &self.cx.tokens.colors
    }

    /// Ease-out progress of a move starting `after` seconds into the chart.
    fn go(&self, after: f32, dur: f32) -> f32 {
        self.to(self.beats[0] + after, dur)
    }

    /// Ease-out progress of a move starting at `at`.
    fn to(&self, at: f32, dur: f32) -> f32 {
        ease_out_cubic(progress(self.cx.t, at, dur))
    }

    /// When a chart's step 2 or 3 starts: with its next headline, or else `after` seconds in.
    fn step(&self, i: usize, after: f32) -> f32 {
        self.beats.get(i).map_or(self.beats[0] + after, |b| b + 0.3)
    }

    fn style(&self, size: f32, fill: Rgb) -> TextStyle {
        let f = &self.cx.tokens.font;
        TextStyle { size, weight: f.display_weight, letter_spacing_em: f.display_letter_spacing_em, fill }
    }

    #[allow(clippy::too_many_arguments)]
    fn label(&self, id: impl std::fmt::Display, x: f32, y: f32, s: &str, size: f32, fill: Rgb, anchor: Anchor) -> TextNode {
        text(self.cx.fonts, format!("{}.{id}", self.id), Role::Centerpiece, x, y, s, self.style(size, fill), anchor)
    }

    /// Text whose digits keep their places while it counts.
    #[allow(clippy::too_many_arguments)]
    fn number(&self, id: impl std::fmt::Display, x: f32, y: f32, s: &str, size: f32, fill: Rgb, anchor: Anchor) -> TextNode {
        tabular_text(self.cx.fonts, format!("{}.{id}", self.id), Role::Centerpiece, x, y, s, self.style(size, fill), anchor)
    }

    fn width(&self, s: &str, size: f32) -> f32 {
        let f = &self.cx.tokens.font;
        self.cx.fonts.width(s, size, f.display_weight, f.display_letter_spacing_em * size)
    }

    /// The width of [`number`](Self::number), whose digits all take the widest one's room.
    fn number_width(&self, s: &str, size: f32) -> f32 {
        self.number("", 0.0, 0.0, s, size, Rgb::WHITE, Anchor::Start).width
    }

    /// The largest size up to `size` at which every one of `texts` fits in `max`.
    fn fit<'s>(&self, texts: impl IntoIterator<Item = &'s str>, size: f32, max: f32) -> f32 {
        let widest = texts.into_iter().map(|s| self.width(s, size).max(self.number_width(s, size))).fold(0.0, f32::max);
        if widest > max { size * max / widest } else { size }
    }

    /// `texts` at one size up to `size`, each on one line of `max`, or on two when one line
    /// would be too small.
    fn wrap(&self, texts: &[&str], size: f32, max: f32) -> (f32, Vec<Vec<String>>) {
        let f = &self.cx.tokens.font;
        let one = self.fit(texts.iter().copied(), size, max);
        if one < 30.0 {
            for px in (MIN_TEXT.max(one.ceil()) as u32..=34).rev().map(|px| px as f32) {
                let lines: Vec<Vec<String>> = texts.iter().map(|t| self.cx.fonts.wrap(t, px, f.display_weight, f.display_letter_spacing_em * px, max)).collect();
                if lines.iter().all(|l| l.len() <= 2 && l.iter().all(|l| self.width(l, px) <= max)) {
                    return (px, lines);
                }
            }
        }
        (one, texts.iter().map(|t| vec![t.to_string()]).collect())
    }

    /// A name under each column, all at one size, on two lines when one would be too small.
    fn names(&self, s: &Series, base: f32, slot: f32, mid: impl Fn(usize) -> f32) -> Vec<Node> {
        let labels: Vec<&str> = s.rows.iter().map(|r| r.label.as_str()).collect();
        let (size, lines) = self.wrap(&labels, 38.0, slot - 10.0);
        let mut out = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            for (j, l) in line.iter().enumerate() {
                out.push(self.label(format!("{i}.name{j}"), mid(i), base + 42.0 + j as f32 * 34.0, l, size, self.colors().secondary, Anchor::Middle).into());
            }
        }
        out
    }

    fn rect(&self, id: impl std::fmt::Display, x: f32, y: f32, w: f32, h: f32, rx: f32, fill: Rgb) -> RectNode {
        RectNode::new(format!("{}.{id}", self.id), Role::Centerpiece, x, y, w, h).fill(fill).rx(rx.min(w / 2.0).min(h / 2.0))
    }

    fn dot(&self, id: impl std::fmt::Display, x: f32, y: f32, r: f32, fill: Rgb) -> RectNode {
        self.rect(id, x - r, y - r, r * 2.0, r * 2.0, r, fill)
    }
}

fn fade(kids: Vec<Node>, opacity: f32) -> Node {
    Node::group(kids).opacity(opacity).node()
}

#[derive(Debug)]
struct Scene {
    id: String,
    beats: Vec<f32>,
    leave: f32,
    chart: Box<dyn Chart>,
    series: Vec<Series>,
    sample: String,
}

#[derive(Debug)]
struct DataStory {
    scenes: Vec<Scene>,
    filter: String,
    top: f32,
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    let data = cx.data.context("data-story draws the spec's `data` block, and this spec has none")?;
    if p.charts.len() != cx.beats.len() {
        bail!("{} headlines need {0} entries in `charts`, not {}; use null to keep a chart up", cx.beats.len(), p.charts.len());
    }
    let mut scenes: Vec<Scene> = Vec::new();
    let mut drawn = BTreeSet::new();
    for (i, (spec, &at)) in p.charts.into_iter().zip(cx.beats).enumerate() {
        let Some(spec) = spec else {
            scenes.last_mut().context("the first entry in `charts` cannot be null")?.beats.push(at);
            continue;
        };
        if let Some(before) = scenes.last_mut() {
            before.leave = at;
        }
        let mut source = Source { data, used: BTreeSet::new() };
        let chart = spec.chart();
        let series = chart.load(&mut source).with_context(|| format!("chart {}", i + 1))?;
        let mut samples: Vec<String> = Vec::new();
        for id in &source.used {
            let s = data.series(id)?.sample();
            if !samples.contains(&s) {
                samples.push(s);
            }
        }
        drawn.extend(source.used);
        scenes.push(Scene { id: format!("chart{i}"), beats: vec![at], leave: cx.stage_out_at, chart, series, sample: samples.join(", ") });
    }
    if let Some(id) = data.series.keys().find(|id| !drawn.contains(*id)) {
        bail!("no chart draws the series {id:?}, so a headline could quote numbers the reel never shows; draw it or remove it");
    }
    let story = DataStory { scenes, filter: data.filter.clone(), top: (cx.stage[1] + 40.0).max(cx.hook_box[3] + 60.0) };
    story.check(cx)?;
    Ok(Box::new(story))
}

impl DataStory {
    fn draw(&self, s: &Scene, cx: &FrameCx) -> Vec<Node> {
        s.chart.nodes(&s.series, &Draw { cx, id: &s.id, beats: &s.beats, leave: s.leave, top: self.top })
    }

    /// Any data has to stay readable, so refuse labels that shrink too far, run off the
    /// content or land on each other once they have arrived.
    fn check(&self, cx: &BuildCx) -> Result<()> {
        for (i, s) in self.scenes.iter().enumerate() {
            let mut t = s.beats[0];
            while t < s.leave {
                let frame = FrameCx { t, frame: (t * 30.0) as usize, tokens: cx.tokens, fonts: cx.fonts };
                let mut texts = Vec::new();
                visible_texts(&self.draw(s, &frame), 1.0, &mut texts);
                texts.extend([(SAMPLE_Y, &s.sample), (FILTER_Y, &self.filter)].map(|(y, line)| footer(&frame, "", y, line)));
                let place = format!("chart {} at {t:.1}s", i + 1);
                // One size serves all the names under a chart, so the longest is the one to shorten.
                if let Some(a) = texts.iter().filter(|a| a.size < MIN_TEXT).max_by(|a, b| a.width.total_cmp(&b.width)) {
                    bail!("{place}: {:?} only fits at {:.0} px, too small to read; shorten it or use fewer rows", a.text, a.size);
                }
                for (j, a) in texts.iter().enumerate() {
                    let [x0, y0, x1, y1] = ink_box(a);
                    if x0 < X0 - 20.0 || x1 > X1 + 20.0 || y0 < cx.hook_box[3] {
                        bail!("{place}: {:?} runs outside the chart's space; shorten it", a.text);
                    }
                    for b in &texts[j + 1..] {
                        let [bx0, by0, bx1, by1] = ink_box(b);
                        if x0 < bx1 && bx0 < x1 && y0 < by1 && by0 < y1 {
                            bail!("{place}: {:?} and {:?} land on each other; shorten them or pick another chart", a.text, b.text);
                        }
                    }
                }
                t += 0.2;
            }
        }
        Ok(())
    }
}

/// Texts that have fully arrived.
fn visible_texts(nodes: &[Node], opacity: f32, out: &mut Vec<TextNode>) {
    for n in nodes {
        match n {
            Node::Text(t) if opacity * t.opacity > 0.95 => out.push(t.clone()),
            Node::Group(g) => visible_texts(&g.children, opacity * g.opacity, out),
            _ => {}
        }
    }
}

/// Where a text's letters are: its cap height, without the line's spacing.
fn ink_box(t: &TextNode) -> [f32; 4] {
    let [x0, _, x1, _] = t.bounds();
    [x0, t.y - t.size * 0.73, x1, t.y]
}

fn footer(cx: &FrameCx, id: &str, y: f32, s: &str) -> TextNode {
    let d = Draw { cx, id: "story", beats: &[0.0], leave: 0.0, top: 0.0 };
    d.label(id, X0, y, s, d.fit([s], 28.0, W), cx.tokens.colors.secondary, Anchor::Start)
}

impl Centerpiece for DataStory {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let arrive = |at: f32| ease_out_cubic(progress(cx.t, at, 0.4));
        let mut out = vec![fade(vec![footer(cx, "filter", FILTER_Y, &self.filter).into()], arrive(0.2))];
        for (i, s) in self.scenes.iter().enumerate() {
            let last = i == self.scenes.len() - 1;
            // The last chart leaves with the whole stage.
            let gone = if last { 0.0 } else { ease_in_out_cubic(progress(cx.t, s.leave - 0.35, 0.35)) };
            let shown = arrive(s.beats[0]) * (1.0 - gone);
            if shown <= 0.0 {
                continue;
            }
            let mut kids = self.draw(s, cx);
            kids.push(footer(cx, &format!("sample{i}"), SAMPLE_Y, &s.sample).into());
            out.push(fade(kids, shown));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::manifest::Manifest;
    use crate::plan::Plan;
    use std::path::Path;

    fn plan(demo: &str, edit: impl Fn(&mut crate::spec::Spec)) -> anyhow::Result<Plan> {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut loaded = crate::spec::load(&kit.join(format!("specs/demo-data-{demo}.json")))?;
        edit(&mut loaded.spec);
        Plan::from_loaded(&kit, loaded)
    }

    #[test]
    fn a_reel_opens_with_a_number_and_keeps_its_sample_and_filter_up() {
        for demo in ["columns", "crowd", "lights", "lines", "scale"] {
            let m = Manifest::build(&plan(demo, |_| {}).unwrap());
            let number = |t: &&crate::manifest::TextEntry| t.id.starts_with("chart0.") && t.text.chars().all(|c| c.is_ascii_digit() || c == '%');
            assert!(m.texts.iter().filter(number).any(|t| t.settled_at.is_some_and(|s| s <= 2.0)), "{demo} shows no number by 2 s");
            let end = m.end_card_start.unwrap() - 0.5;
            let up = |prefix: &str, at: f32| m.texts.iter().any(|t| t.id.starts_with(prefix) && t.start <= at && t.end > at && t.max_opacity > 0.9);
            assert!(up("story.filter", 1.0) && up("story.filter", end), "{demo} loses its filter");
            assert!(up("story.sample", 1.0) && up("story.sample", end), "{demo} loses its sample size");
        }
    }

    #[test]
    fn data_that_would_mislead_or_not_fit_is_refused() {
        let error = |demo: &str, path: &str, value: serde_json::Value| {
            let edit = |s: &mut crate::spec::Spec| *s.params.pointer_mut(path).unwrap() = value.clone();
            format!("{:#}", plan(demo, edit).unwrap_err())
        };
        let relabel = |demo: &str, series: &str, label: &str| format!("{:#}", plan(demo, |s| s.data.as_mut().unwrap().series.get_mut(series).unwrap().rows[1].label = label.into()).unwrap_err());
        assert!(error("lights", "/charts/2", serde_json::json!(null)).contains("no chart draws the series \"level\""));
        assert!(error("lights", "/charts/1/accent", serde_json::json!("Six for 6")).contains("no row is labelled"));
        assert!(error("lights", "/charts/1/series", serde_json::json!("perfect")).contains("4 rows"));
        assert!(error("scale", "/charts/0/max", serde_json::json!(79)).contains("between `min` and `max`"));
        assert!(relabel("columns", "odds", "Their third competition").contains("too small to read"));
    }
}
