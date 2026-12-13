//! Platform safe zones for 1080x1920 reels: 250 px clear at the top, 400 px at
//! the bottom, nothing right of x=960. Moving elements fade through a 150 px
//! band instead of clipping.

use crate::color::Rgb;
use crate::display::{Node, RectNode, Role};
use crate::ease::smoothstep;

pub const WIDTH: f32 = 1080.0;
pub const HEIGHT: f32 = 1920.0;
pub const SAFE_TOP: f32 = 250.0;
pub const SAFE_BOTTOM: f32 = 1520.0;
pub const SAFE_RIGHT: f32 = 960.0;
pub const FADE_BAND: f32 = 150.0;

/// Opacity multiplier for an element with bounds [x0, y0, x1, y1] travelling
/// near the zones: 1 well inside, 0 by the time any edge reaches a zone.
pub fn band_alpha(b: [f32; 4], top: bool, bottom: bool, right: bool) -> f32 {
    let t = if top { smoothstep((b[1] - SAFE_TOP) / FADE_BAND) } else { 1.0 };
    let bt = if bottom { smoothstep((SAFE_BOTTOM - b[3]) / FADE_BAND) } else { 1.0 };
    let r = if right { smoothstep((SAFE_RIGHT - b[2]) / FADE_BAND) } else { 1.0 };
    t * bt * r
}

/// True when bounds reach into any zone (1 px tolerance).
pub fn violates(b: [f32; 4]) -> bool {
    b[1] < SAFE_TOP - 1.0 || b[3] > SAFE_BOTTOM + 1.0 || b[2] > SAFE_RIGHT + 1.0
}

/// Which zones the bounds touch, for messages.
pub fn zones_hit(b: [f32; 4]) -> Vec<&'static str> {
    let mut v = Vec::new();
    if b[1] < SAFE_TOP - 1.0 {
        v.push("top 250px");
    }
    if b[3] > SAFE_BOTTOM + 1.0 {
        v.push("bottom 400px");
    }
    if b[2] > SAFE_RIGHT + 1.0 {
        v.push("right of x=960");
    }
    v
}

/// Translucent red debug overlay (previews only; lint refuses it in a cut).
pub fn overlay() -> Vec<Node> {
    let red = Rgb(0xff, 0x30, 0x30);
    vec![
        RectNode::new("safe.top", Role::Debug, 0.0, 0.0, WIDTH, SAFE_TOP).fill(red).opacity(0.25).into(),
        RectNode::new("safe.bottom", Role::Debug, 0.0, SAFE_BOTTOM, WIDTH, HEIGHT - SAFE_BOTTOM).fill(red).opacity(0.25).into(),
        RectNode::new("safe.right", Role::Debug, SAFE_RIGHT, SAFE_TOP, WIDTH - SAFE_RIGHT, SAFE_BOTTOM - SAFE_TOP).fill(red).opacity(0.25).into(),
    ]
}
