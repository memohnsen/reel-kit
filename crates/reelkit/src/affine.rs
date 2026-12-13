//! 2D affine transforms in SVG `matrix(a b c d e f)` order.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Default for Affine {
    fn default() -> Self {
        Affine::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn translate(x: f32, y: f32) -> Affine {
        Affine { e: x, f: y, ..Affine::IDENTITY }
    }

    pub fn scale(sx: f32, sy: f32) -> Affine {
        Affine { a: sx, d: sy, ..Affine::IDENTITY }
    }

    pub fn rotate_deg(deg: f32) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        Affine { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }

    /// Scale about a fixed point.
    pub fn scale_about(sx: f32, sy: f32, px: f32, py: f32) -> Affine {
        Affine::translate(px, py).then(Affine::scale(sx, sy)).then(Affine::translate(-px, -py))
    }

    /// `self.then(inner)` applies `inner` first, then `self` (matrix product self * inner).
    pub fn then(self, inner: Affine) -> Affine {
        let m = self;
        let n = inner;
        Affine {
            a: m.a * n.a + m.c * n.b,
            b: m.b * n.a + m.d * n.b,
            c: m.a * n.c + m.c * n.d,
            d: m.b * n.c + m.d * n.d,
            e: m.a * n.e + m.c * n.f + m.e,
            f: m.b * n.e + m.d * n.f + m.f,
        }
    }

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    /// Axis-aligned bounds of a transformed rect given as [x0, y0, x1, y1].
    pub fn map_bounds(&self, r: [f32; 4]) -> [f32; 4] {
        let pts = [self.apply(r[0], r[1]), self.apply(r[2], r[1]), self.apply(r[0], r[3]), self.apply(r[2], r[3])];
        let mut out = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        for (x, y) in pts {
            out[0] = out[0].min(x);
            out[1] = out[1].min(y);
            out[2] = out[2].max(x);
            out[3] = out[3].max(y);
        }
        out
    }

    pub fn is_rotated(&self) -> bool {
        self.b.abs() > 1e-4 || self.c.abs() > 1e-4
    }

    /// Mean linear scale factor (used to pick image mip levels).
    pub fn mean_scale(&self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn is_identity(&self) -> bool {
        *self == Affine::IDENTITY
    }

    pub fn svg(&self) -> String {
        format!("matrix({} {} {} {} {} {})", self.a, self.b, self.c, self.d, self.e, self.f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_bounds_grow() {
        let m = Affine::translate(100.0, 100.0).then(Affine::rotate_deg(45.0));
        let b = m.map_bounds([-50.0, -50.0, 50.0, 50.0]);
        assert!((b[2] - b[0] - 141.42).abs() < 0.1);
    }

    #[test]
    fn order_applies_inner_first() {
        let m = Affine::translate(10.0, 0.0).then(Affine::scale(2.0, 2.0));
        assert_eq!(m.apply(1.0, 1.0), (12.0, 2.0));
    }
}
