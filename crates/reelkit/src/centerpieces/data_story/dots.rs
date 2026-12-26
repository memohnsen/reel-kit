//! Dots and lights: shares and counts a viewer can count.

use super::*;
use crate::ease::{lerp, spring_pop};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crowd {
    series: String,
    #[serde(default = "of_100")]
    caption: String,
}

fn of_100() -> String {
    "of 100".into()
}

impl Chart for Crowd {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.shares(&self.series, &[], 1, 5)?;
        if s.rows.windows(2).any(|w| w[1].value > w[0].value) {
            bail!("crowd only switches dots off, so each row is no larger than the one before");
        }
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let left = |i: usize| s.rows[i].value.round() as usize;
        let rows = s.rows.len();
        // The first row belongs to the first headline, the others share the next one.
        let second = d.step(1, 2.6);
        let every = ((d.leave - 1.6 - second) / (rows.max(3) - 2) as f32).clamp(0.6, 1.8);
        let at = |i: usize| if i == 0 { d.beats[0] + 0.6 } else { second + (i - 1) as f32 * every };
        let step = 58.0;
        let top = d.top + ((BOTTOM - d.top) - step * 10.0) / 2.0;
        let mut out = Vec::new();
        for i in 0..100 {
            // Dot i stays on while i is under the count; the last ones go first.
            let off = (0..rows).find(|r| i >= left(*r)).map_or(0.0, |r| d.to(at(r) + (99 - i) as f32 * 0.004, 0.4));
            let r = lerp(25.0, 13.0, off) * d.go(i as f32 * 0.002, 0.3);
            if r > 0.2 {
                let (x, y) = (X0 + step * ((i % 10) as f32 + 0.5), top + step * ((i / 10) as f32 + 0.5));
                out.push(d.dot(i, x, y, r, c.ink.mix(c.border_strong, off)).into());
                let end = d.to(at(rows - 1) + 0.4, 0.4);
                if i < left(rows - 1) && end > 0.0 {
                    out.push(d.dot(format!("{i}.end"), x, y, r, c.accent).opacity(end).into());
                }
            }
        }
        let (x, room) = (X0 + 610.0, W - 614.0);
        for (i, r) in s.rows.iter().enumerate() {
            let gone = if i + 1 < rows { d.to(at(i + 1) - 0.1, 0.25) } else { 0.0 };
            let shown = d.to(at(i) - if i == 0 { 0.4 } else { 0.0 }, 0.4) * (1.0 - gone);
            if shown <= 0.0 {
                continue;
            }
            let from = if i == 0 { 100.0 } else { s.rows[i - 1].value };
            let value = lerp(from as f32, r.value as f32, d.to(at(i), 0.7));
            let mid = top + step * 5.0;
            let (size, lines) = d.wrap(&[r.label.as_str()], 42.0, room);
            let mut kids: Vec<Node> = vec![
                d.number(format!("{i}.left"), x, mid, &format!("{value:.0}"), d.fit(["100"], 170.0, room * 0.94), c.accent, Anchor::Start).into(),
                d.label(format!("{i}.of"), x + 6.0, mid + 62.0, &self.caption, d.fit([self.caption.as_str()], 38.0, room), c.ink, Anchor::Start).into(),
            ];
            for (j, l) in lines[0].iter().enumerate() {
                kids.push(d.label(format!("{i}.name{j}"), x + 6.0, mid + 112.0 + j as f32 * 38.0, l, size, c.ink, Anchor::Start).into());
            }
            out.push(fade(kids, shown));
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountDots {
    series: String,
    accent: Option<String>,
}

impl Chart for CountDots {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, 1, 3)?;
        if !s.unit.is_empty() || s.rows.iter().any(|r| r.value.fract() != 0.0) || s.rows.iter().map(|r| r.value).sum::<f64>() > 150.0 {
            bail!("count-dots draws one dot each, so its values are whole numbers without a unit, 150 at most");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let head = 124.0;
        let lines = |r: &crate::data::Row, per: usize| (r.value as usize).div_ceil(per) as f32;
        let pitch = |per: usize| W / per as f32;
        let tall = |per: usize| s.rows.iter().map(|r| head + lines(r, per) * pitch(per) + 24.0).sum::<f32>();
        let per = (9..40).find(|per| tall(*per) <= BOTTOM - d.top).unwrap_or(40);
        let step = pitch(per);
        let mut y = d.top;
        let mut out = Vec::new();
        for (g, r) in s.rows.iter().enumerate() {
            let after = 0.2 + g as f32 * 1.1;
            let (col, value) = (if g == hot { c.accent } else { c.ink }, s.format(r.value));
            let x = X0 + d.number_width(&value, 100.0) + 26.0;
            out.push(fade(
                vec![
                    d.number(format!("{g}.count"), X0, y + 74.0, &value, 100.0, col, Anchor::Start).into(),
                    d.label(format!("{g}.name"), x, y + 72.0, &r.label, d.fit([r.label.as_str()], 44.0, X1 - x), c.ink, Anchor::Start).into(),
                ],
                d.go(after, 0.4),
            ));
            let count = r.value as usize;
            for i in 0..count {
                let k = d.go(after + 0.15 + i as f32 * (1.0 / count as f32).min(0.05), 0.35);
                if k > 0.0 {
                    let (dx, dy) = (step * ((i % per) as f32 + 0.5), step * ((i / per) as f32 + 0.5));
                    out.push(d.dot(format!("{g}.{i}"), X0 + dx, y + head - 14.0 + dy, step * 0.38 * k, col).into());
                }
            }
            y += head + lines(r, per) * step + 24.0;
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneInN {
    series: String,
    #[serde(default)]
    only: Vec<String>,
}

/// Columns and pitch at which `n` dots fill `w` by `h` as large as possible. Ten or fewer
/// stay in one row, so they can be counted at a glance.
fn grid(n: usize, w: f32, h: f32) -> (usize, f32) {
    let cap = 277.0;
    if n <= 10 {
        return (n, (w / n as f32).min(h).min(cap));
    }
    (1..=n)
        .map(|cols| (cols, (w / cols as f32).min(h / n.div_ceil(cols) as f32).min(cap)))
        .fold((1, 0.0), |best, g| if g.1 > best.1 + 0.01 { g } else { best })
}

impl Chart for OneInN {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.shares(&self.series, &self.only, 1, 3)?;
        if s.rows.iter().any(|r| r.value < 1.0 || r.value > 50.0) {
            bail!("one-in-n draws shares from 1% (1 in 100) to 50% (1 in 2)");
        }
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let one = s.rows.len() == 1;
        let row = (BOTTOM - d.top) / s.rows.len() as f32;
        let mut out = Vec::new();
        for (i, r) in s.rows.iter().enumerate() {
            let n = (100.0 / r.value).round() as usize;
            let after = 0.15 + i as f32 * 0.9;
            let y = d.top + row * i as f32 + if one { 60.0 } else { 0.0 };
            let size = if one { 150.0 } else { 80.0 };
            let base = y + size * 0.74;
            let odds = format!("1 in {n}");
            let room = W - d.number_width(&odds, size) - 24.0;
            out.push(fade(
                vec![
                    d.label(format!("{i}.name"), X0, base, &r.label, d.fit([r.label.as_str()], if one { 48.0 } else { 42.0 }, room), c.ink, Anchor::Start).into(),
                    d.number(format!("{i}.odds"), X1, base, &odds, size, c.accent, Anchor::End).into(),
                ],
                d.go(after, 0.45),
            ));
            let (cols, step) = grid(n, W, row - (base - d.top - row * i as f32) - 60.0);
            for j in 0..n {
                let k = d.go(after + 0.1 + j as f32 / n as f32 * 0.6, 0.35);
                let (x, y) = (X0 + step * ((j % cols) as f32 + 0.5), base + 30.0 + step * ((j / cols) as f32 + 0.5));
                if k > 0.0 {
                    out.push(d.dot(format!("{i}.{j}"), x, y, step * 0.42 * k, c.border_strong).into());
                }
                let lit = spring_pop(d.cx.t - d.beats[0] - after - 0.75, 12.0, 0.75);
                if j == 0 && lit > 0.0 {
                    out.push(d.dot(format!("{i}.lit"), x, y, step * 0.42 * lit, c.accent).into());
                }
            }
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Attempt {
    Make,
    Miss,
}

/// White lights are makes and coral lights are misses, as on the platform's boards.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttemptLights {
    series: String,
    results: Vec<Attempt>,
}

impl AttemptLights {
    /// With a row for each light, the lights ride up on their own column.
    fn rise(&self, s: &Series) -> bool {
        s.rows.len() == self.results.len() && s.rows.len() > 2
    }

    fn light(&self, d: &Draw, i: usize, x: f32, y: f32, r: f32) -> Vec<Node> {
        let c = d.colors();
        let k = spring_pop(d.cx.t - d.beats[0] - 0.05 - i as f32 * 0.14, 14.0, 0.75);
        if k <= 0.0 {
            return Vec::new();
        }
        let (fill, word) = match self.results[i] {
            Attempt::Make => (c.ink, "Make"),
            Attempt::Miss => (c.accent, "Miss"),
        };
        let mut out = vec![d.dot(format!("light{i}"), x, y, r * k, fill).into()];
        if r > 50.0 {
            out.push(d.label(format!("light{i}.word"), x, y + 12.0, word, 36.0, c.canvas, Anchor::Middle).opacity(k.min(1.0)).into());
        }
        out
    }
}

impl Chart for AttemptLights {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.shares(&self.series, &[], 1, 6)?;
        if self.results.is_empty() || self.results.len() > 6 {
            bail!("attempt-lights shows 1 to 6 `results`");
        }
        if !self.rise(&s) && s.rows.len() > 2 {
            bail!("attempt-lights takes 1 or 2 rows, or one row for each of its {} lights", self.results.len());
        }
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let lights = self.results.len();
        let mut out = Vec::new();
        if self.rise(s) {
            let slot = W / lights as f32;
            let r = (slot * 0.36).min(56.0);
            let tall = BASE - d.top - 2.0 * r - 76.0;
            let size = d.fit(["100%"], 72.0, slot - 16.0);
            let at = |i: usize| X0 + slot * (i as f32 + 0.5);
            out.extend(d.names(s, BASE, slot, at));
            for (i, row) in s.rows.iter().enumerate() {
                let x = at(i);
                let k = d.go(0.35 + i as f32 * 0.28, 0.9);
                let h = tall * (row.value / largest(s)) as f32 * k;
                let light = BASE - h - r;
                if h > 1.0 {
                    out.push(d.rect(format!("{i}.column"), x - r, light, 2.0 * r, h + r, 8.0, c.border_strong).into());
                }
                out.extend(self.light(d, i, x, light, r));
                out.push(d.number(format!("{i}.value"), x, light - r - 18.0, &s.format(row.value * k as f64), size, c.ink, Anchor::Middle).opacity(k).into());
            }
            return out;
        }
        let r = 62.0;
        let pitch = (W - 2.0 * r) / (lights.max(6) - 1) as f32;
        for i in 0..lights {
            out.extend(self.light(d, i, X0 + r + i as f32 * pitch, d.top + r, r));
        }
        let (top, one) = (d.top + 2.0 * r + 40.0, s.rows.len() == 1);
        let block = (BOTTOM - top) / s.rows.len() as f32;
        for (i, row) in s.rows.iter().enumerate() {
            let y = top + block * i as f32;
            let after = 0.4 + i as f32 * 0.6;
            let k = d.go(after, 0.9);
            let size = if one { 220.0 } else { 130.0 };
            let base = y + size * 0.78;
            let col = if one || i == 1 { c.ink } else { c.accent };
            let x = if one { X0 } else { X0 + d.number_width("100%", size) + 14.0 };
            let name_y = if one { base + 72.0 } else { base };
            let dots = name_y + 80.0;
            let mut kids: Vec<Node> = vec![
                d.number(format!("{i}.value"), X0 - 4.0, base, &s.format(row.value * k as f64), size, col, Anchor::Start).into(),
                d.label(format!("{i}.name"), x, name_y, &row.label, d.fit([row.label.as_str()], 48.0, X1 - x), c.ink, Anchor::Start).into(),
            ];
            for j in 0..10 {
                let x = X0 + 34.0 + j as f32 * 84.6;
                kids.push(d.dot(format!("{i}.{j}.off"), x, dots, 32.0, c.border_strong).into());
                let on = d.go(after + 0.15 + j as f32 * 0.06, 0.3);
                if j < (row.value / 10.0).round() as usize && on > 0.0 {
                    kids.push(d.dot(format!("{i}.{j}.on"), x, dots, 32.0 * on, col).into());
                }
            }
            if let Some(note) = &row.note {
                kids.push(d.label(format!("{i}.note"), X0, dots + 84.0, note, d.fit([note.as_str()], 34.0, W), c.secondary, Anchor::Start).into());
            }
            out.push(fade(kids, d.go(after - 0.1, 0.4)));
        }
        out
    }
}
