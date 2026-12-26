//! The on-screen pointer: one arrow, its press and its click ring. Scenes draw it
//! from their `pointers`; a centerpiece with its own cursor path calls [`Pointer::node`].

use crate::affine::Affine;
use crate::brand::Tokens;
use crate::color::Rgb;
use crate::components::safezones::SAFE_RIGHT;
use crate::display::{Node, PathBuilder, RectNode, Role, Stroke};
use crate::ease::{ease_out_cubic, lerp, progress, smoothstep};
use std::f32::consts::PI;

/// The arrow at size 1, its tip at the origin.
const ARROW: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 25.0), (6.0, 19.5), (10.0, 28.5), (14.0, 26.8), (10.2, 18.0), (18.0, 18.0)];
const PRESS_FOR: f32 = 0.24;
const PRESS_DEPTH: f32 = 0.16;

/// How the pointer looks. New centerpieces use [`Pointer::new`] as it is.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub size: f32,
    pub fill: Rgb,
    pub edge: Stroke,
    pub ring: Ring,
}

/// The ring that opens from the tip on a press and fades.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub stroke: Stroke,
    /// Radius at the press and when it is gone.
    pub radius: [f32; 2],
    pub dur: f32,
    pub opacity: f32,
}

impl Pointer {
    pub fn new(tokens: &Tokens) -> Pointer {
        let c = &tokens.colors;
        Pointer {
            size: 1.9,
            fill: c.ink,
            edge: Stroke::solid(c.canvas, 3.42),
            ring: Ring { stroke: Stroke::solid(c.ink, 3.0), radius: [14.0, 60.0], dur: 0.45, opacity: 0.6 },
        }
    }

    /// The pointer with its tip at `tip`: it dips and rings at each of `presses`, and
    /// stays down through `holds` (`[from, to]`, a drag).
    pub fn node(&self, id: &str, tip: (f32, f32), t: f32, presses: &[f32], holds: &[[f32; 2]], opacity: f32) -> Option<Node> {
        if opacity <= 0.002 {
            return None;
        }
        let (x, y) = tip;
        let mut v = Vec::new();
        let mut down: f32 = 0.0;
        for (i, at) in presses.iter().enumerate() {
            let q = t - at;
            if (0.0..PRESS_FOR).contains(&q) {
                down = down.max((q / PRESS_FOR * PI).sin());
            }
            if (0.0..self.ring.dur).contains(&q) {
                let [r0, r1] = self.ring.radius;
                // the ring stops at the safe edge instead of crossing it
                let r = lerp(r0, r1.min(SAFE_RIGHT - self.ring.stroke.width - x).max(r0), ease_out_cubic(q / self.ring.dur));
                v.push(RectNode::new(format!("{id}.ring{i}"), Role::Centerpiece, x - r, y - r, 2.0 * r, 2.0 * r).stroke(self.ring.stroke).rx(r).opacity(self.ring.opacity * (1.0 - q / self.ring.dur)).into());
            }
        }
        for [from, to] in holds {
            if (*from..=*to).contains(&t) {
                down = down.max(smoothstep(progress(t, *from, 0.12)) * (1.0 - smoothstep(progress(t, to - 0.12, 0.12))));
            }
        }
        let mut pb = PathBuilder::new();
        pb.move_to(ARROW[0].0, ARROW[0].1);
        for (px, py) in &ARROW[1..] {
            pb.line_to(*px, *py);
        }
        pb.close();
        let mut arrow = pb.build(format!("{id}.arrow"), Role::Centerpiece);
        arrow.fill = Some(self.fill);
        arrow.stroke = Some(Stroke::solid(self.edge.color, self.edge.width / self.size));
        let s = self.size * (1.0 - PRESS_DEPTH * down);
        v.push(Node::group(vec![arrow.into()]).transform(Affine::translate(x, y).then(Affine::scale(s, s))).node());
        Some(Node::group(v).opacity(opacity).node())
    }
}

/// `m` (0..1) of the way from `from` to `to`, bowing up by `bow` px at the middle.
pub fn glide(from: (f32, f32), to: (f32, f32), m: f32, bow: f32) -> (f32, f32) {
    (lerp(from.0, to.0, m), lerp(from.1, to.1, m) - (m * PI).sin() * bow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brand::BrandId;
    use std::path::Path;

    #[test]
    fn a_click_near_the_safe_edge_keeps_its_ring_inside() {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let pointer = Pointer::new(&Tokens::load(&kit, BrandId::Atlas).unwrap());
        let widest = |x: f32| {
            (0..45)
                .filter_map(|i| pointer.node("p", (x, 900.0), 1.0 + i as f32 / 100.0, &[1.0], &[], 1.0))
                .flat_map(|n| if let Node::Group(g) = n { g.children } else { vec![] })
                .filter_map(|n| if let Node::Rect(r) = n { Some(r.x + r.w) } else { None })
                .fold(0.0, f32::max)
        };
        assert!(widest(930.0) <= SAFE_RIGHT, "{}", widest(930.0));
        assert!((widest(500.0) - 560.0).abs() < 1.0, "away from the edge the ring opens fully");
    }
}
