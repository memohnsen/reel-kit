//! Bars, columns and blocks: values as lengths.

use super::*;
use crate::ease::{lerp, spring_pop};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Bars {
    series: String,
    #[serde(default)]
    only: Vec<String>,
    accent: Option<String>,
    sort: Option<Sort>,
    #[serde(default)]
    label_suffix: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Sort {
    Down,
    Up,
}

impl Chart for Bars {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let mut s = source.rows(&self.series, &self.only)?;
        sized(&s, 2, 8)?;
        match self.sort {
            Some(Sort::Down) => s.rows.sort_by(|a, b| b.value.total_cmp(&a.value)),
            Some(Sort::Up) => s.rows.sort_by(|a, b| a.value.total_cmp(&b.value)),
            None => {}
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let names: Vec<String> = s.rows.iter().map(|r| format!("{}{}", r.label, self.label_suffix)).collect();
        let values: Vec<String> = s.rows.iter().map(|r| s.format(r.value)).collect();
        let size = d.fit(names.iter().map(String::as_str), 42.0, 330.0);
        let x = X0 + names.iter().map(|n| d.width(n, size)).fold(0.0, f32::max) + 30.0;
        let value_w = values.iter().map(|v| d.number_width(v, 52.0)).fold(0.0, f32::max) + 24.0;
        let row = ((BOTTOM - d.top) / s.rows.len() as f32).min(150.0);
        let h = row * 0.6;
        let mut out = Vec::new();
        for (i, r) in s.rows.iter().enumerate() {
            // Quicker for a long list, so the last row still gets time.
            let after = 0.2 + i as f32 * (1.8 / s.rows.len() as f32).min(0.35);
            let k = d.go(after, 0.8);
            let y = d.top + row * i as f32;
            let w = ((X1 - x - value_w) * (r.value / largest(s)) as f32 * k).max(6.0);
            let mid = y + h / 2.0;
            let (bar, ink) = if i == hot { (c.accent, c.accent) } else { (c.border_strong, c.ink) };
            out.push(fade(
                vec![
                    d.label(format!("{i}.name"), X0, mid + size * 0.36, &names[i], size, c.ink, Anchor::Start).into(),
                    d.rect(format!("{i}.bar"), x, y, w, h, 8.0, bar).into(),
                    d.number(format!("{i}.value"), x + w + 20.0, mid + 18.0, &s.format(r.value * k as f64), 52.0, ink, Anchor::Start).into(),
                ],
                d.go(after, 0.3),
            ));
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Columns {
    series: String,
    accent: Option<String>,
    #[serde(default)]
    hop: bool,
}

impl Chart for Columns {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, if self.hop { 3 } else { 2 }, 9)?;
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let n = s.rows.len();
        let slot = W / n as f32;
        let w = slot - if n > 4 { 14.0 } else { 34.0 };
        let mid = |i: usize| X0 + slot * (i as f32 + 0.5);
        // The ball needs room above the first column.
        let tall = BASE - d.top - if self.hop { 150.0 } else { 96.0 };
        let height = |i: usize| tall * (s.rows[i].value / largest(s)) as f32;
        let values: Vec<String> = s.rows.iter().map(|r| s.format(r.value)).collect();
        let value_size = d.fit(values.iter().map(String::as_str), if self.hop { 38.0 } else { 88.0 }, w * 0.94);
        let hop_at = d.step(1, 2.4) + 0.4;
        let every = ((d.leave - 1.5 - hop_at) / (n - 1) as f32).clamp(0.2, 0.6);
        let mut out = d.names(s, BASE, slot, mid);
        for (i, r) in s.rows.iter().enumerate() {
            let k = d.go(0.15 + i as f32 * (1.0 / n as f32).min(0.3), 0.8);
            let h = height(i) * k;
            // With the ball, only the two ends show their values until it lands.
            let lit = if !self.hop || i == 0 || i == n - 1 { 1.0 } else { d.to(hop_at + every * i as f32 - 0.05, 0.3) };
            let fill = match (i == hot, self.hop) {
                (true, _) => c.accent,
                (false, true) => c.border_strong.mix(c.ink, lit),
                (false, false) => c.border_strong,
            };
            if h > 1.0 {
                out.push(d.rect(format!("{i}.column"), mid(i) - w / 2.0, BASE - h, w, h, 8.0, fill).into());
            }
            // Under the ball, values sit in the column's foot so it never covers them.
            let inside = self.hop && height(i) > 70.0;
            let (y, ink) = match (inside, i == hot) {
                (true, _) => (BASE - 22.0, c.canvas),
                (false, true) => (BASE - h - 20.0, c.accent),
                (false, false) => (BASE - h - 20.0, c.ink),
            };
            let shown = lit * if inside { ((h - 60.0) / 30.0).clamp(0.0, 1.0) } else { k };
            out.push(fade(vec![d.number(format!("{i}.value"), mid(i), y, &s.format(r.value * k as f64), value_size, ink, Anchor::Middle).into()], shown));
        }
        if self.hop {
            // Rest, then one parabolic hop per column.
            let r = 24.0;
            let f = ((d.cx.t - hop_at) / every).clamp(0.0, (n - 1) as f32);
            let i = (f.floor() as usize).min(n - 2);
            let u = progress(f - i as f32, 0.0, 0.72);
            let land = |i: usize| BASE - height(i) - if height(i) > 70.0 { 0.0 } else { value_size + 24.0 };
            let drop = d.go(0.7, 0.5);
            let y = lerp(land(i), land(i + 1), u * u) - 250.0 * u * (1.0 - u) - r - 4.0 - 60.0 * (1.0 - drop);
            out.push(d.dot("ball", lerp(mid(i), mid(i + 1), u), y, r, c.ink).opacity(drop).into());
        }
        out
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stacks {
    series: String,
    accent: Option<String>,
}

impl Chart for Stacks {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, 2, 6)?;
        if s.rows.iter().any(|r| r.value.fract() != 0.0 || r.value < 1.0 || r.value > 15.0) {
            bail!("stacks draws one block per unit, so its values are whole numbers from 1 to 15");
        }
        accent(&s, &self.accent)?;
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let hot = accent(s, &self.accent).unwrap_or(0);
        let slot = W / s.rows.len() as f32;
        let w = slot - 50.0;
        let pitch = ((BASE - d.top - 90.0) / largest(s) as f32).min(62.0);
        let values: Vec<String> = s.rows.iter().map(|r| s.format(r.value)).collect();
        let value_size = d.fit(values.iter().map(String::as_str), 62.0, slot - 12.0);
        let at = |i: usize| X0 + slot * (i as f32 + 0.5);
        let mut out = d.names(s, BASE, slot, at);
        for (i, r) in s.rows.iter().enumerate() {
            let mid = at(i);
            let after = 0.2 + i as f32 * 0.4;
            for j in 0..r.value as usize {
                let k = d.go(after + j as f32 * 0.06, 0.35);
                if k > 0.0 {
                    let y = BASE - (j + 1) as f32 * pitch - 60.0 * (1.0 - k);
                    out.push(d.rect(format!("{i}.{j}"), mid - w / 2.0, y, w, pitch * 0.85, 8.0, if i == hot { c.accent } else { c.ink }).opacity(k).into());
                }
            }
            let y = BASE - r.value as f32 * pitch - 24.0;
            let ink = if i == hot { c.accent } else { c.ink };
            out.push(d.number(format!("{i}.value"), mid, y, &values[i], value_size, ink, Anchor::Middle).opacity(d.go(after + r.value as f32 * 0.06, 0.4)).into());
        }
        out
    }
}

/// Two almost level columns stand for a close finish; the number beside them is the data.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NearTie {
    series: String,
    pair: [String; 2],
    row: String,
    label: String,
}

impl Chart for NearTie {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        Ok(vec![source.rows(&self.series, std::slice::from_ref(&self.row))?])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let (tall, gap, w) = (BASE - d.top - 20.0, 22.0, 190.0);
        let k = d.go(0.1, 0.7);
        let mut out: Vec<Node> = Vec::new();
        for (i, name) in self.pair.iter().enumerate() {
            let x = X0 + i as f32 * 210.0;
            let h = (tall - gap * i as f32) * k;
            if h > 1.0 {
                out.push(d.rect(format!("{i}.column"), x, BASE - h, w, h, 6.0, if i == 0 { c.ink } else { c.border_strong }).into());
            }
            out.push(d.label(format!("{i}.name"), x + w / 2.0, BASE + 42.0, name, d.fit([name.as_str()], 40.0, 200.0), c.ink, Anchor::Middle).into());
        }
        let sliver = spring_pop(d.cx.t - d.beats[0] - 0.8, 12.0, 0.75).min(1.0);
        if sliver > 0.0 {
            out.push(d.rect("gap", X0 + 210.0, BASE - tall, w * sliver, gap - 4.0, 5.0, c.accent).into());
        }
        let x = X0 + 450.0;
        let count = d.go(0.3, 0.9);
        let value = s.format(s.rows[0].value);
        out.push(fade(
            vec![
                d.number("value", x, 960.0, &s.format(s.rows[0].value * count as f64), d.fit([value.as_str()], 180.0, X1 - x - 10.0), c.accent, Anchor::Start).into(),
                d.label("label", x + 4.0, 1024.0, &self.label, d.fit([self.label.as_str()], 42.0, X1 - x - 4.0), c.ink, Anchor::Start).into(),
                d.label("row", x + 4.0, 1076.0, &self.row, d.fit([self.row.as_str()], 34.0, X1 - x - 4.0), c.secondary, Anchor::Start).into(),
            ],
            d.go(0.3, 0.4),
        ));
        out
    }
}
