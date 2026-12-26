//! Phone and watch frames. The capture goes under the bezel's screen opening and the
//! bezel image is drawn whole on top, never altered. A scene layer takes a `device`;
//! centerpieces that move a device themselves use [`Device`] and [`tilted`].

use crate::affine::Affine;
use crate::centerpieces::BuildCx;
use crate::components::capture::Shot;
use crate::display::{Clip, Node};
use anyhow::Result;

/// A device: an optional bezel image and the screen opening in it, in frame pixels.
#[derive(Clone, Debug)]
pub struct Device {
    pub bezel: Option<Shot>,
    /// Size of the whole device.
    pub frame: [f32; 2],
    /// The opening [x, y, w, h].
    pub screen: [f32; 4],
    /// Corner radius of the opening.
    pub radius: f32,
}

impl Device {
    pub fn framed(cx: &BuildCx, bezel: &str, screen: [f32; 4], radius: f32) -> Result<Device> {
        let b = Shot::load(cx, bezel)?;
        Ok(Device { frame: [b.w, b.h], bezel: Some(b), screen, radius })
    }

    /// A plain rounded screen of `size`, for a capture shown without its bezel.
    pub fn bare(size: [f32; 2], radius: f32) -> Device {
        Device { bezel: None, frame: size, screen: [0.0, 0.0, size[0], size[1]], radius }
    }

    /// The opening on the canvas when the device sits at (x, y), `k` canvas px per frame px.
    pub fn screen_at(&self, x: f32, y: f32, k: f32) -> [f32; 4] {
        let [sx, sy, sw, sh] = self.screen;
        [x + sx * k, y + sy * k, sw * k, sh * k]
    }

    pub fn bezel_node(&self, id: &str, x: f32, y: f32, k: f32) -> Option<Node> {
        self.bezel.as_ref().map(|b| b.at(id, x, y, k, 1.0))
    }
}

/// `local` nodes (a flat object of `size`, top-left at the origin) centred on the origin at
/// scale `k` and tilted `tilt` degrees, its top away from the viewer. SVG has no
/// perspective, so the object is cut into `strips` that narrow towards the far edge.
/// A smaller `focal` (canvas px) is a stronger perspective.
pub fn tilted(local: Vec<Node>, size: [f32; 2], k: f32, tilt: f32, focal: f32, strips: usize) -> Node {
    let [w, h] = size;
    let centred = Affine::translate(-w / 2.0, -h / 2.0);
    if tilt.abs() < 0.05 {
        return Node::group(local).transform(Affine::scale(k, k).then(centred)).node();
    }
    let (sn, cs) = tilt.to_radians().sin_cos();
    let project = |y: f32| {
        let p = focal / (focal - y * k * sn);
        (y * k * cs * p, p)
    };
    let slices = (0..strips)
        .map(|i| {
            let y0 = -h / 2.0 + h * i as f32 / strips as f32;
            let y1 = -h / 2.0 + h * (i + 1) as f32 / strips as f32;
            let (top, bottom, mid) = (project(y0).0, project(y1).0, project((y0 + y1) / 2.0).1);
            let sy = (bottom - top) / (y1 - y0);
            let pad = 0.8 / sy.max(0.01);
            Node::group(local.iter().map(|n| n.clone().with_suffix(&format!(".s{i}"))).collect())
                .clip(Clip { x: -w, y: y0 + h / 2.0 - pad, w: w * 3.0, h: (y1 - y0) + pad * 2.0, rx: 0.0 })
                .transform(Affine::translate(0.0, top).then(Affine::scale(k * mid, sy)).then(Affine::translate(0.0, -y0)).then(centred))
                .node()
        })
        .collect();
    Node::group(slices).node()
}
