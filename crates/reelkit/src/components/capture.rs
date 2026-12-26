//! CaptureFrame: places a real app capture (image or video) on the stage.
//! Crop, scale, rounded corners and an eased camera push/pan inside the frame.
//! MeetCal: full content width, no bezel, no status bar (crop it). Atlas: a UI
//! tile with the card border. The kit never draws app screens itself.
//! `Shot` is the bare picture, for parts and centerpieces that do their own placing.

use crate::centerpieces::BuildCx;
use crate::display::{Clip, ImageNode, Node, RectNode, Role, Stroke};
use crate::ease::{ease_in_out_cubic, lerp, progress};
use crate::media::MediaEntry;
use anyhow::Result;
use serde::Deserialize;

/// A still capture and its size in pixels.
#[derive(Clone, Debug)]
pub struct Shot {
    pub name: String,
    pub w: f32,
    pub h: f32,
}

impl Shot {
    pub fn load(cx: &BuildCx, reference: &str) -> Result<Shot> {
        let e = cx.media(reference)?;
        Ok(Shot { name: e.name.clone(), w: e.w as f32, h: e.h as f32 })
    }

    fn image(&self, id: &str, x: f32, y: f32, kx: f32, ky: f32, opacity: f32) -> Node {
        ImageNode { id: id.to_string(), role: Role::Capture, media: self.name.clone(), x, y, w: self.w * kx, h: self.h * ky, opacity, mips: false, video_start: None }.into()
    }

    /// The whole capture with its top-left corner at (x, y), scaled by `k`.
    pub fn at(&self, id: &str, x: f32, y: f32, k: f32, opacity: f32) -> Node {
        self.image(id, x, y, k, k, opacity)
    }

    /// `src` (capture pixels) drawn into `dest` and clipped to it, stretched if their shapes differ.
    pub fn crop(&self, id: &str, src: [f32; 4], dest: [f32; 4], opacity: f32) -> Node {
        let (kx, ky) = (dest[2] / src[2], dest[3] / src[3]);
        let image = self.image(id, dest[0] - src[0] * kx, dest[1] - src[1] * ky, kx, ky, 1.0);
        Node::group(vec![image]).clip(Clip { x: dest[0], y: dest[1], w: dest[2], h: dest[3], rx: 0.0 }).opacity(opacity).node()
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    #[serde(default = "one")]
    pub from_zoom: f32,
    #[serde(default = "one")]
    pub to_zoom: f32,
    /// Focus point in crop-normalised coordinates (0..1).
    #[serde(default = "center")]
    pub from_focus: [f32; 2],
    #[serde(default = "center")]
    pub to_focus: [f32; 2],
    pub start: f32,
    pub dur: f32,
}

fn one() -> f32 {
    1.0
}
fn center() -> [f32; 2] {
    [0.5, 0.5]
}

#[derive(Clone, Debug)]
pub struct CaptureFrame {
    pub media: String,
    pub src_w: f32,
    pub src_h: f32,
    pub is_video: bool,
    /// Source pixels [x, y, w, h].
    pub crop: [f32; 4],
    /// Destination [x, y, w, h] on the 1080x1920 canvas.
    pub dest: [f32; 4],
    pub radius: f32,
    pub border: Option<Stroke>,
    pub camera: Option<Camera>,
    pub video_start: f32,
}

impl CaptureFrame {
    /// Fit `crop` to `dest_w` wide at (x, y); height follows the crop's aspect.
    pub fn fit_width(entry: &MediaEntry, crop: Option<[f32; 4]>, x: f32, y: f32, dest_w: f32) -> CaptureFrame {
        let crop = crop.unwrap_or([0.0, 0.0, entry.w as f32, entry.h as f32]);
        let h = dest_w * crop[3] / crop[2].max(1.0);
        CaptureFrame {
            media: entry.name.clone(),
            src_w: entry.w as f32,
            src_h: entry.h as f32,
            is_video: entry.is_video,
            crop,
            dest: [x, y, dest_w, h],
            radius: 0.0,
            border: None,
            camera: None,
            video_start: 0.0,
        }
    }

    pub fn nodes(&self, id: &str, t: f32, role: Role) -> Node {
        let (zoom, focus) = match self.camera {
            Some(c) => {
                let k = ease_in_out_cubic(progress(t, c.start, c.dur));
                (lerp(c.from_zoom, c.to_zoom, k), [lerp(c.from_focus[0], c.to_focus[0], k), lerp(c.from_focus[1], c.to_focus[1], k)])
            }
            None => (1.0, [0.5, 0.5]),
        };
        let zoom = zoom.max(1.0);
        let [cx, cy, cw, ch] = self.crop;
        let vw = cw / zoom;
        let vh = ch / zoom;
        let vx = (cx + focus[0] * cw - vw / 2.0).clamp(cx, cx + cw - vw);
        let vy = (cy + focus[1] * ch - vh / 2.0).clamp(cy, cy + ch - vh);
        let [dx, dy, dw, dh] = self.dest;
        let scale = dw / vw;
        let image = ImageNode {
            id: format!("{id}.image"),
            role,
            media: self.media.clone(),
            x: dx - vx * scale,
            y: dy - vy * scale,
            w: self.src_w * scale,
            h: self.src_h * scale,
            opacity: 1.0,
            mips: false,
            video_start: self.is_video.then_some(self.video_start),
        };
        let clipped = Node::group(vec![image.into()]).clip(Clip { x: dx, y: dy, w: dw, h: dh.min(vh * scale), rx: self.radius }).node();
        let mut kids = vec![clipped];
        if let Some(b) = self.border {
            kids.push(RectNode::new(format!("{id}.border"), Role::Centerpiece, dx, dy, dw, dh).stroke(b).rx(self.radius).into());
        }
        Node::group(kids).node()
    }
}
