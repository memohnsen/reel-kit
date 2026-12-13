//! Easing curves and springs. Every curve maps 0..1 to 0..1 unless noted.

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Progress of `t` through `[start, start + dur]`, clamped.
pub fn progress(t: f32, start: f32, dur: f32) -> f32 {
    if dur <= 0.0 {
        return if t >= start { 1.0 } else { 0.0 };
    }
    clamp01((t - start) / dur)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - clamp01(t)).powi(3)
}

pub fn ease_out_quad(t: f32) -> f32 {
    1.0 - (1.0 - clamp01(t)).powi(2)
}

pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

pub fn smoothstep(t: f32) -> f32 {
    let t = clamp01(t);
    t * t * (3.0 - 2.0 * t)
}

/// Critically damped spring from 0 to 1: no overshoot. `omega` in rad/s.
pub fn spring_critical(t: f32, omega: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    1.0 - (1.0 + omega * t) * (-omega * t).exp()
}

/// Under-damped spring from 0 to 1. With `zeta` >= 0.75 the overshoot stays under 3%.
pub fn spring_pop(t: f32, omega: f32, zeta: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let zeta = zeta.clamp(0.05, 0.999);
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let k = zeta / (1.0 - zeta * zeta).sqrt();
    1.0 - (-zeta * omega * t).exp() * ((wd * t).cos() + k * (wd * t).sin())
}

/// Fade in over `[in_at, in_at + in_for]` and out over `[out_at, out_at + out_for]`.
pub fn envelope(t: f32, in_at: f32, in_for: f32, out_at: f32, out_for: f32) -> f32 {
    ease_out_cubic(progress(t, in_at, in_for)) * (1.0 - ease_in_out_cubic(progress(t, out_at, out_for)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pop_overshoot_under_three_percent() {
        let mut peak: f32 = 0.0;
        for i in 0..400 {
            peak = peak.max(spring_pop(i as f32 / 100.0, 14.0, 0.75));
        }
        assert!(peak < 1.03, "peak {peak}");
        assert!(peak > 1.0);
    }

    #[test]
    fn critical_never_overshoots() {
        for i in 0..400 {
            assert!(spring_critical(i as f32 / 100.0, 12.0) <= 1.0);
        }
    }
}
