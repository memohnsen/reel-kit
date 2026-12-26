//! One thin bar per row, with marked rows and a zoom into a few of them.

use super::*;
use crate::display::Clip;
use crate::ease::lerp;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Histogram {
    series: String,
    mark: Vec<String>,
    zoom: Option<[String; 2]>,
    versus: Option<String>,
}

impl Chart for Histogram {
    fn load(&self, source: &mut Source) -> Result<Vec<Series>> {
        let s = source.series(&self.series)?;
        sized(&s, 10, 120)?;
        if self.mark.is_empty() || self.mark.len() > 8 {
            bail!("`mark` takes 1 to 8 rows");
        }
        for label in self.mark.iter().chain(&self.versus) {
            s.position(label)?;
        }
        if let Some([from, to]) = &self.zoom {
            let (a, b) = (s.position(from)?, s.position(to)?);
            if b < a + 2 || b > a + 9 {
                bail!("`zoom` runs from one row to a later one, 3 to 10 rows in all");
            }
        }
        Ok(vec![s])
    }

    fn nodes(&self, data: &[Series], d: &Draw) -> Vec<Node> {
        let (s, c) = (&data[0], d.colors());
        let n = s.rows.len();
        let marked = |l: &String| self.mark.contains(l);
        let versus = |l: &String| self.versus.as_ref() == Some(l);
        let find = |l: &String| s.position(l).unwrap_or(0);
        let zoom = self.zoom.as_ref().map(|[a, b]| (find(a), find(b)));
        let zoom_at = d.step(1, 3.0);
        let z = zoom.map_or(0.0, |_| ease_in_out_cubic(progress(d.cx.t, zoom_at, 1.3)));
        let (from, to) = zoom.unwrap_or((0, n - 1));
        let lo = lerp(0.0, from as f32, z);
        let unit = W / (lerp(n as f32, (to + 1) as f32, z) - lo);
        let tall = BASE - d.top - 90.0;
        let mark = d.go(0.6, 0.45);
        // The marked rows' values sit under the axis, clear of their taller neighbours, until
        // the zoom gives every row in view its own.
        let values: Vec<String> = s.rows.iter().map(|r| s.format(r.value)).collect();
        let text = |i: usize| values[i].as_str();
        let spacing = (1..n).filter(|i| marked(&s.rows[*i].label)).filter_map(|i| (0..i).rev().find(|j| marked(&s.rows[*j].label)).map(|j| i - j)).min().unwrap_or(n);
        let small = d.fit((0..n).filter(|i| marked(&s.rows[*i].label)).map(text), 34.0, W / n as f32 * spacing as f32 - 10.0);
        let large = d.fit((from..=to).map(text), 50.0, W / (to - from + 1) as f32 - 12.0);
        let (mut out, mut bars) = (Vec::new(), Vec::new());
        for (i, r) in s.rows.iter().enumerate() {
            let inside = (from..=to).contains(&i);
            let seen = if inside { 1.0 } else { 1.0 - ease_in_out_cubic(progress(d.cx.t, zoom_at, 0.45)) };
            if seen <= 0.0 {
                continue;
            }
            let (x, w) = (X0 + (i as f32 - lo) * unit, unit * 0.76);
            let h = tall * (r.value / largest(s)) as f32 * d.go(0.1 + i as f32 / n as f32 * 0.5, 0.6);
            let hot = marked(&r.label);
            if h > 0.5 {
                let fill = c.border_strong.mix(c.ink, if versus(&r.label) { z } else { 0.0 });
                let bar = |id: String, fill| d.rect(id, x, BASE - h, w, h, (w / 4.0).min(6.0), fill).opacity(seen);
                bars.push(bar(format!("{i}.bar"), fill).into());
                if hot && mark > 0.0 {
                    bars.push(bar(format!("{i}.mark"), c.accent).opacity(mark).into());
                }
            }
            let mid = x + w / 2.0;
            let name = |size: f32, ink: Rgb| d.label(format!("{i}.name"), mid, BASE + 40.0, &r.label, size, ink, Anchor::Middle);
            let ink = if hot { c.accent } else if versus(&r.label) { c.ink } else { c.secondary };
            if hot {
                // Labels leave before the zoom pushes them past the content's edge.
                let half = d.number_width(&values[i], small).max(d.number_width(&r.label, lerp(32.0, 42.0, z))) / 2.0;
                let edge = if mid + half > X1 + 20.0 { 0.0 } else { 1.0 };
                out.push(name(lerp(32.0, 42.0, z), c.accent).opacity(seen * mark * edge).into());
                let value = d.number(format!("{i}.value"), mid, BASE + 74.0, &values[i], small, c.accent, Anchor::Middle);
                out.push(value.opacity(seen * mark * edge * (1.0 - z * 4.0).clamp(0.0, 1.0)).into());
            } else if inside && z > 0.85 {
                // Once the zoom has made room for a name under each bar.
                out.push(name(38.0, ink).opacity((z - 0.85) / 0.15).into());
            }
            if inside && zoom.is_some() {
                let k = d.to(zoom_at + 1.1, 0.45);
                if k > 0.0 {
                    out.push(d.number(format!("{i}.zoomed"), mid, BASE - h - 20.0, &values[i], large, ink, Anchor::Middle).opacity(k).into());
                }
            }
        }
        // The zoom pushes the outer bars past the content's edges.
        out.insert(0, Node::group(bars).clip(Clip { x: X0, y: d.top, w: W, h: BASE - d.top, rx: 0.0 }).node());
        out
    }
}
