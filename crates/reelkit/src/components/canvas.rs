//! Canvas. Atlas: solid #080808, nothing else. MeetCal: ink with exactly one
//! faint, static coral glow near the top. Both come from tokens.

use crate::brand::Tokens;
use crate::display::{GlowNode, Node, RectNode, Role};
use crate::components::safezones::{HEIGHT, WIDTH};

pub fn nodes(tokens: &Tokens) -> Vec<Node> {
    let mut v: Vec<Node> = vec![RectNode::new("canvas", Role::Background, 0.0, 0.0, WIDTH, HEIGHT).fill(tokens.colors.canvas).into()];
    if let Some(g) = &tokens.glow {
        v.push(Node::Glow(GlowNode { id: "canvas.glow".into(), cx: g.cx, cy: g.cy, rx: g.rx, ry: g.ry, color: tokens.colors.accent, opacity: g.opacity }));
    }
    v
}
