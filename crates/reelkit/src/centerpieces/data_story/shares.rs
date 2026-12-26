//! Shares of a whole, and values on a scale.

use super::*;
use crate::display::{Clip, PathBuilder, PathNode, Stroke};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareBars {
    series: String,
    accent: Option<String>,
    scale: Option<f64>,
}

impl ShareBars {
    /// The value a full bar stands for.
    fn full(&self, s: &Series) -> f64 {
        self.scale.unwrap_or(if s.unit == "%" { 100.0 } else { largest(s) })
    }
}

impl Chart for ShareBars {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, 1, 3)?;
        if largest(&s) > self.full(&s) {
            bail!("`scale` is smaller than the largest value");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let block = ((BOTTOM - d.top) / s.rows.len() as f32).min(320.0);
        let top = d.top + (BOTTOM - d.top - block * s.rows.len() as f32) / 2.0;
        let mut out = Vec::new();
        for (i, r) in s.rows.iter().enumerate() {
            let y = top + block * i as f32;
            let after = 0.2 + i as f32 * 0.5;
            let k = d.go(after, 1.0);
            let col = if i == hot { c.accent } else { c.ink };
            let value = s.format(r.value);
            let room = W - d.width(&value, 118.0) * 1.06 - 24.0;
            let mut kids: Vec<Node> = vec![
                d.label(format!("{i}.name"), X0, y + 92.0, &r.label, d.fit([r.label.as_str()], 46.0, room), c.ink, Anchor::Start).into(),
                d.number(format!("{i}.value"), X1, y + 92.0, &s.format(r.value * k as f64), 118.0, col, Anchor::End).into(),
                d.rect(format!("{i}.track"), X0, y + 118.0, W, 56.0, 10.0, c.border).into(),
            ];
            let w = W * (r.value / self.full(s)) as f32 * k;
            if w > 1.0 {
                kids.push(d.rect(format!("{i}.bar"), X0, y + 118.0, w, 56.0, 10.0, col).into());
            }
            let counted = r.count.map(|n| format!("{} of {} {}", crate::components::numbers::format_number(n as f64, 0), crate::components::numbers::format_number(r.n as f64, 0), s.counted));
            if let Some(note) = r.note.as_ref().or(counted.as_ref()) {
                kids.push(d.label(format!("{i}.note"), X0, y + 216.0, note, d.fit([note.as_str()], 32.0, W), c.secondary, Anchor::Start).into());
            }
            out.push(fade(kids, d.go(after - 0.15, 0.4)));
        }
        out
    }
}

/// `share` of a circle, clockwise from `from` (both 0 to 1, starting at the top).
fn arc(x: f32, y: f32, r: f32, from: f32, share: f32) -> PathBuilder {
    let mut path = PathBuilder::new();
    let steps = ((share * 120.0).ceil() as usize).max(1);
    for i in 0..=steps {
        let a = (from + share * i as f32 / steps as f32) * std::f32::consts::TAU;
        let (px, py) = (x + r * a.sin(), y - r * a.cos());
        if i == 0 { path.move_to(px, py) } else { path.line_to(px, py) };
    }
    path
}

fn stroked(path: PathBuilder, id: String, stroke: Stroke) -> PathNode {
    PathNode { stroke: Some(stroke), ..path.build(id, Role::Centerpiece) }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    series: String,
    accent: Option<String>,
    label: Option<String>,
}

impl Chart for Ring {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.shares(&self.series, &[], 1, 4)?;
        let sum: f64 = s.rows.iter().map(|r| r.value).sum();
        if s.rows.len() > 1 && (sum - 100.0).abs() > 1.0 {
            bail!("the parts of a ring add up to 100%, and these make {sum:.1}%");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let one = s.rows.len() == 1;
        let width = 58.0;
        // A key under the ring, or one note.
        let under = if one { 80.0 } else { s.rows.len() as f32 * 62.0 + 30.0 };
        let r = ((BOTTOM - d.top - under - width) / 2.0).min(270.0);
        let (x, y) = (X0 + W / 2.0, d.top + r + width / 2.0);
        let k = d.go(0.2, 1.2);
        let mut out: Vec<Node> = vec![stroked(arc(x, y, r, 0.0, 1.0), format!("{}.track", d.id), Stroke::solid(c.border, width)).into()];
        let mut quiet = [c.ink, c.secondary, c.border_strong].into_iter();
        let mut from = 0.0;
        for (i, row) in s.rows.iter().enumerate() {
            let col = if i == hot { c.accent } else { quiet.next().unwrap_or(c.ink) };
            let share = (row.value / 100.0) as f32 * k;
            if share > 0.0 {
                out.push(stroked(arc(x, y, r, from, share), format!("{}.{i}.arc", d.id), Stroke::solid(col, width)).into());
            }
            from += share;
            if !one {
                let ky = y + r + width / 2.0 + 70.0 + i as f32 * 62.0;
                out.push(fade(
                    vec![
                        d.dot(format!("{i}.key"), X0 + 16.0, ky - 14.0, 16.0, col).into(),
                        d.label(format!("{i}.name"), X0 + 50.0, ky, &row.label, d.fit([row.label.as_str()], 42.0, W - 230.0), c.ink, Anchor::Start).into(),
                        d.number(format!("{i}.value"), X1, ky, &s.format(row.value), 48.0, if i == hot { c.accent } else { c.ink }, Anchor::End).into(),
                    ],
                    d.go(0.4 + i as f32 * 0.35, 0.4),
                ));
            }
        }
        let row = &s.rows[hot];
        let label = self.label.as_ref().unwrap_or(&row.label);
        out.push(d.number("value", x, y + 34.0, &s.format(row.value * k as f64), r * 0.6, c.accent, Anchor::Middle).into());
        out.push(d.label("label", x, y + 90.0, label, d.fit([label.as_str()], 38.0, r * 1.35), c.ink, Anchor::Middle).into());
        if let (true, Some(note)) = (one, &row.note) {
            out.push(d.label("note", x, y + r + width / 2.0 + 64.0, note, d.fit([note.as_str()], 36.0, W), c.secondary, Anchor::Middle).opacity(d.go(0.9, 0.4)).into());
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    value: f64,
    label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scale {
    series: String,
    accent: Option<String>,
    min: f64,
    max: f64,
    rule: Option<Rule>,
}

impl Chart for Scale {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, 1, 3)?;
        let on = |v: f64| v >= self.min && v <= self.max;
        if self.min >= self.max || !s.rows.iter().all(|r| on(r.value)) || !self.rule.as_ref().is_none_or(|r| on(r.value)) {
            bail!("every value and the rule sit between `min` and `max`");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let r = 26.0;
        let at = |v: f64| X0 + r + (W - 2.0 * r) * ((v - self.min) / (self.max - self.min)) as f32;
        let lane = ((BOTTOM - d.top - 80.0) / s.rows.len() as f32).min(300.0);
        let top = d.top + (BOTTOM - d.top - 80.0 - lane * s.rows.len() as f32) / 2.0;
        let line = |i: usize| top + lane * i as f32 + lane.min(230.0) - 40.0;
        let foot = line(s.rows.len() - 1) + 84.0;
        let mut out: Vec<Node> = vec![
            d.label("min", X0, foot, &s.format(self.min), 34.0, c.secondary, Anchor::Start).into(),
            d.label("max", X1, foot, &s.format(self.max), 34.0, c.secondary, Anchor::End).into(),
        ];
        if let Some(rule) = &self.rule {
            // One dash per lane, so the rule never runs through the text above a line.
            for i in 0..s.rows.len() {
                let mut path = PathBuilder::new();
                path.move_to(at(rule.value), line(i) - 38.0).line_to(at(rule.value), line(i) + 42.0);
                out.push(stroked(path, format!("{}.rule{i}", d.id), Stroke { color: c.ink, width: 4.0, dash: Some((10.0, 8.0)) }).into());
            }
            out.push(d.label("rule", at(rule.value), foot, &rule.label, d.fit([rule.label.as_str()], 36.0, 300.0), c.ink, Anchor::Middle).into());
        }
        for (i, row) in s.rows.iter().enumerate() {
            let start = if i == 0 { d.beats[0] + 0.2 } else { d.step(1, 1.4) + (i - 1) as f32 * 0.5 };
            let k = d.to(start, 1.3);
            let (y, col) = (line(i), if i == hot { c.accent } else { c.ink });
            let x = at(self.min + (row.value - self.min) * k as f64);
            let size = lane.min(230.0) * 0.52;
            let shown = s.format(self.min + (row.value - self.min) * k as f64);
            let room = W - d.width(&s.format(self.max), size) * 1.06 - 24.0;
            out.push(fade(
                vec![
                    d.label(format!("{i}.name"), X0, y - 66.0, &row.label, d.fit([row.label.as_str()], 46.0, room), c.ink, Anchor::Start).into(),
                    d.number(format!("{i}.value"), X1, y - 66.0, &shown, size, col, Anchor::End).into(),
                    d.rect(format!("{i}.line"), X0, y - 6.0, W, 12.0, 6.0, c.border_strong).into(),
                    d.rect(format!("{i}.run"), X0, y - 6.0, x - X0, 12.0, 6.0, col).into(),
                    d.dot(format!("{i}.marker"), x, y, r, col).into(),
                ],
                d.to(start - 0.1, 0.4),
            ));
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    series: String,
    from: String,
    accent: Option<String>,
}

impl Chart for Flow {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.shares(&self.series, &[], 2, 5)?;
        let sum: f64 = s.rows.iter().map(|r| r.value).sum();
        if (sum - 100.0).abs() > 1.0 {
            bail!("the outcomes of a flow add up to 100%, and these make {sum:.1}%");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let gaps = (s.rows.len() - 1) as f32;
        let gap = 56.0;
        let top = d.top + 20.0;
        let total = BOTTOM - top - gap * gaps - 20.0;
        let (lx, lw, rx) = (X0, 34.0, 540.0);
        let left = top + gap * gaps / 2.0;
        let mut out: Vec<Node> = Vec::new();
        let words: Vec<&str> = self.from.split(' ').collect();
        for (i, w) in words.iter().enumerate() {
            out.push(d.label(format!("from{i}"), lx + lw + 18.0, BOTTOM - 4.0 - (words.len() - 1 - i) as f32 * 42.0, w, 38.0, c.ink, Anchor::Start).into());
        }
        let (mut ly, mut ry) = (left, top);
        let mut bands: Vec<Node> = Vec::new();
        for (i, r) in s.rows.iter().enumerate() {
            let h = total * (r.value / 100.0) as f32;
            let mid = (lx + lw + rx) / 2.0;
            let mut path = PathBuilder::new();
            path.move_to(lx + lw, ly).cubic_to((mid, ly), (mid, ry), rx, ry).line_to(rx, ry + h).cubic_to((mid, ry + h), (mid, ly + h), lx + lw, ly + h).close();
            let col = if i == hot { c.accent } else { c.ink };
            let mut band = path.build(format!("{}.{i}.band", d.id), Role::Centerpiece);
            (band.fill, band.opacity) = if i == hot { (Some(c.accent), 0.55) } else { (Some(c.border_strong), 1.0) };
            bands.push(band.into());
            bands.push(d.rect(format!("{i}.end"), rx, ry, 14.0, h.max(4.0), 0.0, col).into());
            let y = ry + h / 2.0;
            let k = d.go(0.35 + i as f32 * 0.12, 0.9);
            let x = rx + 40.0;
            // A thick band has room for a big number over its label.
            let texts: Vec<Node> = if h > 170.0 {
                vec![
                    d.number(format!("{i}.value"), x, y + 26.0, &s.format(r.value * k as f64), 130.0, col, Anchor::Start).into(),
                    d.label(format!("{i}.name"), x + 4.0, y + 84.0, &r.label, d.fit([r.label.as_str()], 42.0, X1 - x), c.ink, Anchor::Start).into(),
                ]
            } else {
                let value = s.format(r.value);
                let nx = x + d.width("100%", 46.0) + 8.0;
                vec![
                    d.number(format!("{i}.value"), x, y + 16.0, &value, 46.0, col, Anchor::Start).into(),
                    d.label(format!("{i}.name"), nx, y + 14.0, &r.label, d.fit([r.label.as_str()], 36.0, X1 - nx), c.secondary, Anchor::Start).into(),
                ]
            };
            out.push(fade(texts, d.go(0.35 + i as f32 * 0.12, 0.4)));
            ly += h;
            ry += h + gap;
        }
        let reveal = ease_in_out_cubic(progress(d.cx.t, d.beats[0] + 0.1, 0.9));
        out.push(Node::group(bands).clip(Clip { x: lx, y: d.top, w: (rx + 20.0 - lx) * reveal, h: BOTTOM - d.top + 10.0, rx: 0.0 }).node());
        out.push(d.rect("from", lx, left, lw, total, 6.0, c.ink).into());
        out
    }
}
