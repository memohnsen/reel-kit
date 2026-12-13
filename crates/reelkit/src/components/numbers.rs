//! Number formatting for stats and ticks.

/// `12345.6` with 0 decimals -> `12,346`.
pub fn format_number(v: f64, decimals: usize) -> String {
    let neg = v < 0.0;
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s.clone(), None),
    };
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let mut out = if neg { format!("-{grouped}") } else { grouped };
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    out
}

/// A "nice" axis step (1, 2, 2.5 or 5 times a power of ten) for about `count` intervals.
pub fn nice_step(max: f32, count: usize) -> f32 {
    if max <= 0.0 {
        return 1.0;
    }
    let raw = max / count.max(1) as f32;
    let mag = 10f32.powf(raw.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if raw <= m * mag {
            return m * mag;
        }
    }
    10.0 * mag
}

pub fn ticks(max: f32, count: usize) -> Vec<f32> {
    let step = nice_step(max, count);
    let top = (max / step).ceil() * step;
    let n = (top / step).round() as usize;
    (0..=n).map(|i| i as f32 * step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_thousands() {
        assert_eq!(format_number(3200.0, 0), "3,200");
        assert_eq!(format_number(1234567.0, 0), "1,234,567");
        assert_eq!(format_number(7.25, 1), "7.2");
        assert_eq!(format_number(73.0, 0), "73");
    }

    #[test]
    fn nice_ticks() {
        assert_eq!(ticks(13800.0, 4), vec![0.0, 5000.0, 10000.0, 15000.0]);
        assert_eq!(ticks(8.0, 4), vec![0.0, 2.0, 4.0, 6.0, 8.0]);
    }
}
