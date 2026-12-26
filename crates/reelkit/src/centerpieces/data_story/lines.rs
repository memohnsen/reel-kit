//! Values over ordered rows: one line, or two with the gap between them.

use super::*;
use crate::display::{Clip, PathBuilder, Stroke};
use crate::ease::{lerp, smoothstep};

/// Higher than the columns' base: the axis title goes under the names.
const LINE_BASE: f32 = BOTTOM - 116.0;
const INSET: f32 = 60.0;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lines {
    series: String,
    compare: Option<String>,
    #[serde(default)]
    ride: bool,
    #[serde(default)]
    highlight: Vec<String>,
    axis: String,
}

impl Chart for Lines {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let mut all = vec![source.series(&self.series)?];
        sized(&all[0], 3, 7)?;
        for label in &self.highlight {
            all[0].position(label)?;
        }
        if self.highlight.len() > 2 {
            bail!("`highlight` takes 1 or 2 rows");
        }
        if let Some(id) = &self.compare {
            let other = source.series(id)?;
            if !other.rows.iter().map(|r| &r.label).eq(all[0].rows.iter().map(|r| &r.label)) || other.unit != all[0].unit {
                bail!("{id} needs the same rows and unit as {}", self.series);
            }
            all.push(other);
            if all.iter().any(|s| s.name.is_none()) {
                bail!("give both series a `name`, so the two lines can be told apart");
            }
        }
        Ok(all)
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let c = d.colors();
        let (main, other) = (&data[0], data.get(1));
        let n = main.rows.len();
        let top = d.top + if self.ride { 190.0 } else if other.is_some() { 130.0 } else { 90.0 };
        let max = data.iter().map(largest).fold(0.0, f64::max);
        let x = |i: usize| X0 + INSET + (W - 2.0 * INSET) * i as f32 / (n - 1) as f32;
        let y = |v: f64| LINE_BASE - (LINE_BASE - top) * (v / max) as f32;
        // The baseline of a value `gap` under its point, or over it when the axis is in the way.
        let under = |v: f64, gap: f32, size: f32| {
            let below = y(v) + gap + size * 0.73;
            if below > LINE_BASE - 8.0 { y(v) - gap } else { below }
        };
        // A point `f` rows along a line, level at each row.
        let along = |s: &Series, f: f32| {
            let i = (f.floor() as usize).min(n - 2);
            let u = f - i as f32;
            (lerp(x(i), x(i + 1), u), lerp(y(s.rows[i].value), y(s.rows[i + 1].value), smoothstep(u)))
        };
        let trace = |s: &Series| (0..=(n - 1) * 16).map(|k| along(s, k as f32 / 16.0)).collect::<Vec<_>>();

        // Without a ride the two lines draw together; with one, the second waits its turn.
        let ride_at = d.step(1, 2.4);
        let ride_end = if other.is_some() { d.step(2, 7.0) } else { d.leave };
        let first = ease_in_out_cubic(progress(d.cx.t, d.beats[0] + 0.15, 1.2));
        let second = if self.ride { ease_in_out_cubic(progress(d.cx.t, ride_end + 0.2, 1.4)) } else { first };
        let reveal = |k: f32| Clip { x: X0, y: d.top, w: INSET + (W - 2.0 * INSET) * k + 6.0, h: BOTTOM - d.top, rx: 0.0 };

        let mut out: Vec<Node> = vec![d.rect("base", X0, LINE_BASE, W, 3.0, 0.0, c.border_strong).into()];
        out.extend(d.names(main, LINE_BASE, ((W - 2.0 * INSET) / (n - 1) as f32).min(2.0 * INSET + 40.0), x));
        out.push(d.label("axis", X0 + W / 2.0, BOTTOM, &self.axis, d.fit([self.axis.as_str()], 32.0, W), c.secondary, Anchor::Middle).into());
        if let (Some(other), true) = (other, second > 0.0) {
            let mut gap = PathBuilder::new();
            for (i, (px, py)) in trace(main).into_iter().chain(trace(other).into_iter().rev()).enumerate() {
                if i == 0 { gap.move_to(px, py) } else { gap.line_to(px, py) };
            }
            gap.close();
            let mut gap = gap.build(format!("{}.gap", d.id), Role::Centerpiece);
            gap.fill = Some(c.border);
            out.push(Node::group(vec![gap.into()]).clip(reveal(second)).node());
        }
        for (j, (s, k)) in data.iter().zip([first, second]).enumerate().filter(|(_, (_, k))| *k > 0.0) {
            let mut path = PathBuilder::new();
            for (i, (px, py)) in trace(s).into_iter().enumerate() {
                if i == 0 { path.move_to(px, py) } else { path.line_to(px, py) };
            }
            let mut path = path.build(format!("{}.line{j}", d.id), Role::Centerpiece);
            path.stroke = Some(Stroke::solid(if j == 0 { c.ink } else { c.accent }, 9.0));
            out.push(Node::group(vec![path.into()]).clip(reveal(k)).node());
        }

        // The rows the headline is about stand out until the ride or the second line.
        let hot = |i: usize| self.highlight.iter().position(|l| *l == main.rows[i].label);
        let quiet = if self.ride { 1.0 - d.to(ride_at - 0.3, 0.3) } else { 1.0 };
        let everything = if self.ride { if other.is_some() { d.to(ride_end + 0.2, 0.5) } else { 0.0 } } else { 1.0 };
        for (j, s) in data.iter().enumerate() {
            let col = if j == 0 { c.ink } else { c.accent };
            let size = d.fit(["100%"], 46.0, (W - 2.0 * INSET) / (n - 1) as f32 - 14.0);
            for (i, r) in s.rows.iter().enumerate() {
                let reach = i as f32 / (n - 1) as f32;
                let arrived = ((if j == 0 { first } else { second } - reach) / 0.06 + 1.0).clamp(0.0, 1.0);
                // The upper line's values go above it and the lower line's below. On its own, a
                // line has room below only where it dips.
                let lower = match data.get(1 - j) {
                    Some(o) => r.value < o.rows[i].value || (j == 1 && r.value == o.rows[i].value),
                    _ => i > 0 && i < n - 1 && r.value < s.rows[i - 1].value && r.value < s.rows[i + 1].value,
                };
                let vy = if lower { under(r.value, 34.0, size) } else { y(r.value) - 32.0 };
                let picked = j == 0 && other.is_none() && hot(i).is_some();
                let shown = arrived * if picked { 0.0 } else if self.highlight.is_empty() && !self.ride { 1.0 } else { everything };
                if shown > 0.0 {
                    out.push(d.dot(format!("{j}.{i}.dot"), x(i), y(r.value), 13.0 * shown, col).into());
                    out.push(d.number(format!("{j}.{i}.value"), x(i), vy, &s.format(r.value), size, col, Anchor::Middle).opacity(shown).into());
                }
            }
        }
        for (i, r) in main.rows.iter().enumerate() {
            let Some(k) = hot(i) else { continue };
            let arrived = ((first - i as f32 / (n - 1) as f32) / 0.06 + 1.0).clamp(0.0, 1.0) * if other.is_some() || self.ride { quiet } else { 1.0 };
            if arrived > 0.0 && (self.ride || other.is_none()) {
                let col = if k + 1 == self.highlight.len() { c.accent } else { c.ink };
                let size = 92.0;
                let half = d.number_width(&main.format(r.value), size) / 2.0;
                // Next to a rising line the value goes underneath.
                let rising = main.rows.get(i + 1).is_some_and(|next| next.value > r.value);
                let vy = if rising { under(r.value, 44.0, size) } else { y(r.value) - 44.0 };
                out.push(d.dot(format!("{i}.pick"), x(i), y(r.value), 20.0 * arrived, col).into());
                out.push(d.number(format!("{i}.picked"), x(i).clamp(X0 + half, X1 - half), vy, &main.format(r.value), size, col, Anchor::Middle).opacity(arrived).into());
            }
        }
        if self.ride {
            let shown = d.to(ride_at, 0.4) * if other.is_some() { 1.0 - d.to(ride_end - 0.3, 0.3) } else { 1.0 };
            if shown > 0.0 {
                let every = ((ride_end - 1.2 - ride_at) / n as f32).clamp(0.4, 1.1);
                let f = ((d.cx.t - ride_at - 0.2) / every).clamp(0.0, (n - 1) as f32);
                let pos = (f.floor() + ease_in_out_cubic(progress(f.fract(), 0.55, 0.45))).min((n - 1) as f32);
                let row = &main.rows[pos.round() as usize];
                let (px, py) = along(main, pos);
                let size = 160.0;
                let name = X0 + d.number_width("100%", size) + 24.0;
                let label = row.note.as_ref().unwrap_or(&row.label);
                out.push(fade(
                    vec![
                        d.dot("rider", px, py, 22.0, c.accent).into(),
                        d.number("readout", X0 - 4.0, d.top + 110.0, &main.format(row.value), size, c.accent, Anchor::Start).into(),
                        d.label("readout.name", name, d.top + 110.0, label, d.fit([label.as_str()], 46.0, X1 - name), c.ink, Anchor::Start).into(),
                    ],
                    shown,
                ));
            }
        }
        if other.is_some() {
            let shown = if self.ride { everything } else { 1.0 };
            let mut kx = X0;
            for (j, s) in data.iter().enumerate() {
                let name = s.name.as_deref().unwrap_or_default();
                let size = d.fit([name], 38.0, W / 2.0 - 70.0);
                out.push(d.dot(format!("key{j}"), kx + 14.0, d.top + 22.0, 14.0, if j == 0 { c.ink } else { c.accent }).opacity(shown).into());
                out.push(d.label(format!("key{j}.name"), kx + 42.0, d.top + 35.0, name, size, c.ink, Anchor::Start).opacity(shown).into());
                kx += 42.0 + d.width(name, size) + 46.0;
            }
        }
        out
    }
}
