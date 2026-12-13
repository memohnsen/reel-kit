//! Charts and data tiles shared by centerpieces. Data always comes from the
//! spec; colours always come from the brand accent (Atlas charts are blue,
//! MeetCal charts are coral), never from a chart's own palette.

use crate::brand::Tokens;
use crate::color::Rgb;
use crate::components::numbers::{format_number, ticks};
use crate::display::{Anchor, Clip, Node, PathBuilder, RectNode, Role, Stroke, TextStyle, text};
use crate::ease::{clamp01, ease_out_cubic, lerp, smoothstep};
use crate::text::FontBook;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChartKind {
    #[default]
    Line,
    Bars,
    Stacked,
    Hbars,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightSpec {
    pub index: usize,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HBarRow {
    pub label: String,
    /// Fill fraction 0..1.
    pub value: f32,
    #[serde(default)]
    pub right: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartData {
    #[serde(default)]
    pub kind: ChartKind,
    #[serde(default)]
    pub values: Vec<f32>,
    /// Stacked bars: one inner vector per stack layer.
    #[serde(default)]
    pub series: Vec<Vec<f32>>,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub y_max: Option<f32>,
    #[serde(default)]
    pub y_ticks: Option<Vec<f32>>,
    #[serde(default)]
    pub tick_decimals: Option<usize>,
    #[serde(default)]
    pub highlight: Option<HighlightSpec>,
    #[serde(default)]
    pub rows: Vec<HBarRow>,
    /// Overrides the accent. Lint refuses anything off the brand palette.
    #[serde(default)]
    pub color: Option<Rgb>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileContent {
    pub title: String,
    /// Multiplies the tile's title, unit and tick sizes (1.0 = brand tokens).
    #[serde(default)]
    pub text_scale: Option<f32>,
    #[serde(default)]
    pub unit: Option<String>,
    pub chart: ChartData,
}

/// Animation state for one chart.
#[derive(Clone, Copy, Debug)]
pub struct ChartAnim {
    /// 0..1 draw-in progress.
    pub draw: f32,
    /// Absolute x the reveal opens from (None: from the left edge).
    pub reveal_from_x: Option<f32>,
    /// 0..1 highlight progress.
    pub highlight: f32,
}

impl ChartData {
    fn stack_totals(&self) -> Vec<f32> {
        let n = self.series.iter().map(Vec::len).max().unwrap_or(0);
        (0..n).map(|i| self.series.iter().map(|s| s.get(i).copied().unwrap_or(0.0)).sum()).collect()
    }

    pub fn count(&self) -> usize {
        match self.kind {
            ChartKind::Stacked => self.stack_totals().len(),
            ChartKind::Hbars => self.rows.len(),
            _ => self.values.len(),
        }
    }

    fn max(&self) -> f32 {
        let m = match self.kind {
            ChartKind::Stacked => self.stack_totals().into_iter().fold(0.0, f32::max),
            _ => self.values.iter().copied().fold(0.0, f32::max),
        };
        self.y_max.unwrap_or(m)
    }

    pub fn ticks(&self) -> Vec<f32> {
        self.y_ticks.clone().unwrap_or_else(|| ticks(self.max(), 4))
    }
}

fn monotone_path(pts: &[(f32, f32)]) -> PathBuilder {
    let mut pb = PathBuilder::new();
    let n = pts.len();
    if n == 0 {
        return pb;
    }
    pb.move_to(pts[0].0, pts[0].1);
    if n == 1 {
        return pb;
    }
    let slope = |i: usize| (pts[i + 1].1 - pts[i].1) / (pts[i + 1].0 - pts[i].0).max(1e-3);
    let mut tangents = vec![0.0; n];
    tangents[0] = slope(0);
    tangents[n - 1] = slope(n - 2);
    for i in 1..n - 1 {
        let (a, b) = (slope(i - 1), slope(i));
        let h0 = pts[i].0 - pts[i - 1].0;
        let h1 = pts[i + 1].0 - pts[i].0;
        let p = (a * h1 + b * h0) / (h0 + h1).max(1e-3);
        tangents[i] = if a * b <= 0.0 { 0.0 } else { (a.signum() + b.signum()) * a.abs().min(b.abs()).min(0.5 * p.abs()) };
    }
    for i in 0..n - 1 {
        let h = (pts[i + 1].0 - pts[i].0) / 3.0;
        pb.cubic_to((pts[i].0 + h, pts[i].1 + h * tangents[i]), (pts[i + 1].0 - h, pts[i + 1].1 - h * tangents[i + 1]), pts[i + 1].0, pts[i + 1].1);
    }
    pb
}

/// The chart marks for `data` inside `plot` = [left, top, right, bottom].
pub fn chart_nodes(id: &str, plot: [f32; 4], data: &ChartData, anim: ChartAnim, tokens: &Tokens, fonts: &FontBook, tick_size: f32) -> Vec<Node> {
    let [left, top, right, bottom] = plot;
    let color = data.color.unwrap_or(tokens.colors.accent);
    let label_style = TextStyle { size: tick_size, weight: tokens.font.body_weight, letter_spacing_em: 0.0, fill: tokens.colors.secondary };
    let mut v: Vec<Node> = Vec::new();
    let anchor_x = anim.reveal_from_x.unwrap_or(left).clamp(left, right);
    let decimals = data.tick_decimals.unwrap_or(0);

    if data.kind == ChartKind::Hbars {
        let n = data.rows.len().max(1);
        let row_h = (bottom - top) / n as f32;
        let label_w = data.rows.iter().map(|r| fonts.width(&r.label, tick_size, label_style.weight, 0.0)).fold(0.0, f32::max) + 16.0;
        let right_w = data.rows.iter().filter_map(|r| r.right.as_ref()).map(|s| fonts.width(s, tick_size, label_style.weight, 0.0)).fold(0.0, f32::max);
        let track_x = left + label_w;
        let track_w = (right - track_x - if right_w > 0.0 { right_w + 16.0 } else { 0.0 }).max(10.0);
        for (i, r) in data.rows.iter().enumerate() {
            let cy = top + row_h * (i as f32 + 0.5);
            let bar_h = (row_h * 0.42).min(18.0);
            let base = cy + tick_size * 0.35;
            v.push(text(fonts, format!("{id}.row{i}.label"), Role::Centerpiece, left, base, &r.label, label_style, Anchor::Start).into());
            v.push(RectNode::new(format!("{id}.row{i}.track"), Role::Centerpiece, track_x, cy - bar_h / 2.0, track_w, bar_h).fill(tokens.colors.border_strong).rx(2.0).into());
            let dist = ((track_x - anchor_x).abs() / (right - left).max(1.0)).min(1.0);
            let p = ease_out_cubic(clamp01(anim.draw * 1.4 - dist * 0.4 - i as f32 * 0.05));
            if p > 0.0 && r.value > 0.0 {
                v.push(RectNode::new(format!("{id}.row{i}.fill"), Role::Centerpiece, track_x, cy - bar_h / 2.0, track_w * r.value.clamp(0.0, 1.0) * p, bar_h).fill(color).rx(2.0).into());
            }
            if let Some(s) = &r.right {
                let style = TextStyle { fill: tokens.colors.ink, ..label_style };
                v.push(text(fonts, format!("{id}.row{i}.right"), Role::Centerpiece, right, base, s, style, Anchor::End).opacity(smoothstep(anim.draw * 2.0 - 0.6)).into());
            }
        }
        return v;
    }

    let tick_values = data.ticks();
    let y_top = tick_values.last().copied().unwrap_or(1.0).max(1e-3);
    let y_of = |val: f32| bottom - (val / y_top) * (bottom - top);
    for (i, tv) in tick_values.iter().enumerate() {
        let y = y_of(*tv);
        v.push(
            RectNode::new(format!("{id}.grid{i}"), Role::Centerpiece, left, y - 0.75, right - left, 1.5)
                .fill(tokens.colors.border)
                .into(),
        );
        v.push(text(fonts, format!("{id}.tick{i}"), Role::Centerpiece, left - 10.0, y + tick_size * 0.35, &format_number(*tv as f64, decimals), label_style, Anchor::End).into());
    }
    let n = data.count();
    if !data.labels.is_empty() && n > 0 {
        let show: Vec<usize> = if data.labels.len() <= 7 { (0..data.labels.len()).collect() } else { vec![0, data.labels.len() / 2, data.labels.len() - 1] };
        for i in show {
            let x = if n == 1 { (left + right) / 2.0 } else { lerp(left, right, i as f32 / (data.labels.len() - 1).max(1) as f32) };
            let x = if data.kind == ChartKind::Line { x } else { left + (right - left) * (i as f32 + 0.5) / data.labels.len() as f32 };
            let anchor = if data.kind == ChartKind::Line && i == 0 { Anchor::Start } else if data.kind == ChartKind::Line && i + 1 == data.labels.len() { Anchor::End } else { Anchor::Middle };
            v.push(text(fonts, format!("{id}.x{i}"), Role::Centerpiece, x, bottom + tick_size * 1.5, &data.labels[i], label_style, anchor).into());
        }
    }
    let mut key_point: Option<(f32, f32, f32)> = None;
    match data.kind {
        ChartKind::Line => {
            let pts: Vec<(f32, f32)> = data
                .values
                .iter()
                .enumerate()
                .map(|(i, val)| (lerp(left, right, i as f32 / (n - 1).max(1) as f32), y_of(*val)))
                .collect();
            let pb = monotone_path(&pts);
            if !pb.is_empty() && anim.draw > 0.0 {
                let mut path = pb.build(format!("{id}.line"), Role::Centerpiece);
                path.stroke = Some(Stroke::solid(color, 3.5));
                let x0 = lerp(anchor_x, left, anim.draw) - 4.0;
                let x1 = lerp(anchor_x, right, anim.draw) + 4.0;
                v.push(Node::group(vec![path.into()]).clip(Clip { x: x0, y: top - 12.0, w: x1 - x0, h: bottom - top + 24.0, rx: 0.0 }).node());
            }
            if let Some(h) = &data.highlight {
                if let Some(p) = pts.get(h.index) {
                    key_point = Some((p.0, p.1, data.values[h.index]));
                }
            }
        }
        ChartKind::Bars | ChartKind::Stacked => {
            let slot = (right - left) / n.max(1) as f32;
            let bar_w = (slot * 0.62).max(2.0);
            let layers: Vec<Vec<f32>> = if data.kind == ChartKind::Stacked { data.series.clone() } else { vec![data.values.clone()] };
            let layer_opacity = [1.0, 0.6, 0.34, 0.2];
            for i in 0..n {
                let cx = left + slot * (i as f32 + 0.5);
                let dist = ((cx - anchor_x).abs() / (right - left).max(1.0)).min(1.0);
                let p = ease_out_cubic(clamp01(anim.draw * 1.6 - dist * 0.6));
                let mut base = 0.0;
                for (li, layer) in layers.iter().enumerate() {
                    let val = layer.get(i).copied().unwrap_or(0.0);
                    if val <= 0.0 {
                        continue;
                    }
                    let y0 = y_of(base + val * p);
                    let y1 = y_of(base * p);
                    v.push(
                        RectNode::new(format!("{id}.bar{i}.{li}"), Role::Centerpiece, cx - bar_w / 2.0, y0, bar_w, (y1 - y0).max(0.0))
                            .fill(color)
                            .rx((bar_w * 0.18).min(4.0))
                            .opacity(layer_opacity[li.min(3)])
                            .into(),
                    );
                    base += val;
                }
                if let Some(h) = &data.highlight {
                    if h.index == i {
                        let total = layers.iter().map(|l| l.get(i).copied().unwrap_or(0.0)).sum::<f32>();
                        key_point = Some((cx, y_of(total), total));
                    }
                }
            }
        }
        ChartKind::Hbars => {}
    }
    if let (Some((x, y, value)), Some(h)) = (key_point, &data.highlight) {
        let k = ease_out_cubic(anim.highlight);
        if k > 0.0 {
            v.push(RectNode::new(format!("{id}.key.ring"), Role::Centerpiece, x - 16.0, y - 16.0, 32.0, 32.0).rx(16.0).stroke(Stroke::solid(color, 2.5)).opacity(0.55 * k).into());
            v.push(RectNode::new(format!("{id}.key.dot"), Role::Centerpiece, x - 7.0, y - 7.0, 14.0, 14.0).rx(7.0).fill(color).opacity(k).into());
            let label = h.label.clone().unwrap_or_else(|| format_number(value as f64, decimals));
            let style = TextStyle { size: tick_size * 1.35, weight: tokens.font.display_weight, letter_spacing_em: 0.0, fill: color };
            let w = fonts.width(&label, style.size, style.weight, 0.0);
            let lx = (x - w / 2.0).clamp(left, right - w);
            v.push(text(fonts, format!("{id}.key.label"), Role::Centerpiece, lx, y - 28.0 + 8.0 * (1.0 - k), &label, style, Anchor::Start).opacity(k).into());
        }
    }
    v
}

/// Plot rect [left, top, right, bottom] for a tile laid out at `rect` = [x, y, w, h].
pub fn tile_plot(rect: [f32; 4], content: &TileContent, tokens: &Tokens, fonts: &FontBook) -> [f32; 4] {
    let t = &scaled(tokens, content);
    let [x, y, w, h] = rect;
    let head = t.pad + t.title_size + if content.unit.is_some() { t.unit_size * 1.5 } else { 0.0 } + 16.0;
    let tick_w = if content.chart.kind == ChartKind::Hbars {
        0.0
    } else {
        content
            .chart
            .ticks()
            .iter()
            .map(|v| fonts.width(&format_number(*v as f64, content.chart.tick_decimals.unwrap_or(0)), t.tick_size, tokens.font.body_weight, 0.0))
            .fold(0.0, f32::max)
            + 12.0
    };
    let foot = if content.chart.labels.is_empty() || content.chart.kind == ChartKind::Hbars { t.pad } else { t.pad + t.tick_size * 1.6 };
    [x + t.pad + tick_w, y + head, x + w - t.pad, y + h - foot]
}

/// A full data tile: card frame grown to `grown` = [x, y, w, h] (grow 0..1),
/// title, unit and chart. Contents fade in once the frame is mostly grown.
pub fn tile_nodes(id: &str, rect: [f32; 4], grown: [f32; 4], grow: f32, content: &TileContent, anim: ChartAnim, tokens: &Tokens, fonts: &FontBook) -> Vec<Node> {
    let t = &scaled(tokens, content);
    let frame_opacity = clamp01(grow * 3.0);
    let contents_opacity = ease_out_cubic((grow - 0.55) / 0.45);
    let mut v: Vec<Node> = vec![
        RectNode::new(format!("{id}.frame"), Role::Centerpiece, grown[0], grown[1], grown[2], grown[3])
            .fill(tokens.color(&t.fill))
            .stroke(Stroke::solid(tokens.color(&t.stroke), t.stroke_width))
            .rx(t.radius)
            .opacity(frame_opacity)
            .into(),
    ];
    let [x, y, _, _] = rect;
    let title_style = TextStyle { size: t.title_size, weight: tokens.font.label_weight, letter_spacing_em: 0.0, fill: tokens.colors.ink };
    let unit_style = TextStyle { size: t.unit_size, weight: tokens.font.body_weight, letter_spacing_em: 0.0, fill: tokens.colors.secondary };
    let cap = fonts.vmetrics(title_style.weight).cap;
    let mut head: Vec<Node> = vec![text(fonts, format!("{id}.title"), Role::Centerpiece, x + t.pad, y + t.pad + cap * t.title_size, &content.title, title_style, Anchor::Start).into()];
    if let Some(u) = &content.unit {
        head.push(text(fonts, format!("{id}.unit"), Role::Centerpiece, x + t.pad, y + t.pad + t.title_size + t.unit_size * 1.2, u, unit_style, Anchor::Start).into());
    }
    let plot = tile_plot(rect, content, tokens, fonts);
    let marks = chart_nodes(id, plot, &content.chart, anim, tokens, fonts, t.tick_size);
    let clip = Clip { x: grown[0], y: grown[1], w: grown[2], h: grown[3], rx: t.radius };
    let mut inner = head;
    inner.extend(marks);
    v.push(Node::group(inner).opacity(contents_opacity).clip(clip).node());
    v
}

fn scaled(tokens: &Tokens, content: &TileContent) -> crate::brand::TileTokens {
    let k = content.text_scale.unwrap_or(1.0);
    let mut t = tokens.tile.clone();
    t.title_size *= k;
    t.unit_size *= k;
    t.tick_size *= k;
    t.pad *= k.sqrt();
    t
}
