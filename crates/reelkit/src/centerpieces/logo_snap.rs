//! # logo-snap: "depth fall into the board"
//!
//! Ported from the Atlas health-connector reel (v3 code, v5 icon set), the reel
//! Maddisen calls the bar to hit. Brand or app icons fall from far to near
//! through two dim parallax layers of their own copies, grow and tumble to a
//! settle, land on target tiles with a squash anchored at the bottom edge,
//! hold, then shrink and fade. Each landing grows its tile out of the icon's
//! square and spills the chart outward from the landing x.
//!
//! When to use: "whatever X they use, it lands in Atlas"; integrations,
//! imports, sources feeding a board.
//!
//! ## How to remix (so it never looks templated)
//! - `icons`, `heroes`: any icon set and any targets. Change start points,
//!   `startAt`/`landAt` rhythm, `tumble` sign and size, and `phase` (drift and
//!   tumble wave speed) per hero; a slower, wider rhythm reads calm, a tight
//!   stagger reads busy.
//! - `layers`: count, size, opacity and fall speed of the depth layers
//!   (fewer, larger, slower copies give more depth; `seed` reshuffles them).
//! - `tiles`: rects and chart kinds (line, bars, stacked, hbars); tiles with no
//!   hero grow from `origin` at `growAt`.
//! - `heroSizeFrom/To`, `sizeCurve`, `driftPx`, `squashX/Y`, `hold`, `leave`.
//! - `iconsGoneBy`: hard cap; no icon pixel is drawn at or after it.
//! Real store icons only, unedited: opacity is the only treatment.

use super::{BuildCx, Centerpiece, CenterpieceInfo, FrameCx, params};
use crate::affine::Affine;
use crate::brand::BrandId;
use crate::components::chart::{ChartAnim, TileContent, tile_nodes};
use crate::components::safezones::{FADE_BAND, SAFE_BOTTOM, SAFE_RIGHT, SAFE_TOP};
use crate::display::{ImageNode, Node, Role};
use crate::ease::{clamp01, ease_in_out_cubic, ease_out_cubic, lerp, smoothstep};
use crate::rng::Mulberry;
use anyhow::{Result, bail};
use serde::Deserialize;

pub const INFO: CenterpieceInfo = CenterpieceInfo {
    id: "logo-snap",
    brands: &[BrandId::Atlas, BrandId::Meetcal],
    summary: "Icons fall far to near through dim parallax copies, squash-land on tiles, and each landing grows its tile and spills the chart",
    default_duration: 12.0,
    build,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IconRef {
    id: String,
    image: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeroParams {
    icon: String,
    start: [f32; 2],
    start_at: f32,
    #[serde(default)]
    land: Option<[f32; 2]>,
    #[serde(default)]
    tile: Option<String>,
    land_at: f32,
    tumble: f32,
    #[serde(default = "one")]
    phase: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TileParams {
    id: String,
    rect: [f32; 4],
    #[serde(flatten)]
    content: TileContent,
    #[serde(default)]
    grow_at: Option<f32>,
    #[serde(default)]
    origin: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayerParams {
    count: usize,
    size: f32,
    opacity: f32,
    speed: f32,
}

fn one() -> f32 {
    1.0
}

macro_rules! defaults {
    ($($name:ident: $v:expr),* $(,)?) => { $( fn $name() -> f32 { $v } )* };
}
defaults! {
    d_sway_px: 14.0, d_sway_period: 7.0, d_spin_max: 30.0, d_layer_fade_in: 0.5, d_layer_fade_out_at: 3.3,
    d_layer_gone_at: 4.2, d_left_limit: 40.0, d_size_from: 84.0, d_size_to: 170.0, d_size_curve: 1.4,
    d_drift_px: 40.0, d_drift_waves: 5.0, d_tumble_waves: 4.0, d_hero_fade_in: 0.4, d_dim_opacity: 0.35,
    d_full_by_y: 860.0, d_squash_x: 0.10, d_squash_y: 0.12, d_squash_decay: 9.0, d_squash_rate: 22.0,
    d_hold: 0.35, d_leave: 0.35, d_leave_scale: 0.7, d_grow_delay: 0.05, d_grow_for: 0.45,
    d_draw_delay: 0.45, d_draw_for: 1.4, d_gone_by: 4.7, d_headline_max: 0.40,
}
fn d_seed() -> u32 {
    20_261_206
}
fn d_y_range() -> [f32; 2] {
    [-400.0, 1500.0]
}
fn d_candidates() -> usize {
    14
}
fn d_layers() -> Vec<LayerParams> {
    vec![LayerParams { count: 6, size: 46.0, opacity: 0.22, speed: 45.0 }, LayerParams { count: 6, size: 80.0, opacity: 0.40, speed: 85.0 }]
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    icons: Vec<IconRef>,
    heroes: Vec<HeroParams>,
    #[serde(default)]
    tiles: Vec<TileParams>,
    #[serde(default = "d_layers")]
    layers: Vec<LayerParams>,
    #[serde(default = "d_seed")]
    seed: u32,
    #[serde(default = "d_y_range")]
    layer_y_range: [f32; 2],
    #[serde(default = "d_sway_px")]
    sway_px: f32,
    #[serde(default = "d_sway_period")]
    sway_period: f32,
    #[serde(default = "d_spin_max")]
    spin_max: f32,
    #[serde(default = "d_layer_fade_in")]
    layer_fade_in: f32,
    #[serde(default = "d_layer_fade_out_at")]
    layer_fade_out_at: f32,
    #[serde(default = "d_layer_gone_at")]
    layer_gone_at: f32,
    #[serde(default = "d_left_limit")]
    left_limit: f32,
    #[serde(default = "d_candidates")]
    candidates: usize,
    #[serde(default = "d_size_from")]
    hero_size_from: f32,
    #[serde(default = "d_size_to")]
    hero_size_to: f32,
    #[serde(default = "d_size_curve")]
    size_curve: f32,
    #[serde(default = "d_drift_px")]
    drift_px: f32,
    #[serde(default = "d_drift_waves")]
    drift_waves: f32,
    #[serde(default = "d_tumble_waves")]
    tumble_waves: f32,
    #[serde(default = "d_hero_fade_in")]
    hero_fade_in: f32,
    #[serde(default = "d_dim_opacity")]
    dim_opacity: f32,
    #[serde(default = "d_full_by_y")]
    full_by_y: f32,
    #[serde(default = "d_squash_x")]
    squash_x: f32,
    #[serde(default = "d_squash_y")]
    squash_y: f32,
    #[serde(default = "d_squash_decay")]
    squash_decay: f32,
    #[serde(default = "d_squash_rate")]
    squash_rate: f32,
    #[serde(default = "d_hold")]
    hold: f32,
    #[serde(default = "d_leave")]
    leave: f32,
    #[serde(default = "d_leave_scale")]
    leave_scale: f32,
    #[serde(default = "d_grow_delay")]
    grow_delay: f32,
    #[serde(default = "d_grow_for")]
    grow_for: f32,
    #[serde(default = "d_draw_delay")]
    draw_delay: f32,
    #[serde(default = "d_draw_for")]
    draw_for: f32,
    #[serde(default = "d_gone_by")]
    icons_gone_by: f32,
    #[serde(default = "d_headline_max")]
    headline_max_opacity: f32,
    #[serde(default)]
    headline_box: Option<[f32; 4]>,
}

#[derive(Clone, Debug)]
struct Hero {
    icon: usize,
    start: (f32, f32),
    start_at: f32,
    land: (f32, f32),
    land_at: f32,
    tumble_deg: f32,
    phase: f32,
}

#[derive(Clone, Copy, Debug)]
struct DepthIcon {
    icon: usize,
    layer: usize,
    x: f32,
    y0: f32,
    spin: f32,
    angle0: f32,
    sway_phase: f32,
}

#[derive(Clone, Copy, Debug)]
struct Sprite {
    icon: usize,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    rotation: f32,
    opacity: f32,
    hero: bool,
}

impl Sprite {
    fn bounds(&self) -> [f32; 4] {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let hw = (self.w * cos.abs() + self.h * sin.abs()) / 2.0;
        let hh = (self.w * sin.abs() + self.h * cos.abs()) / 2.0;
        [self.cx - hw, self.cy - hh, self.cx + hw, self.cy + hh]
    }
}

#[derive(Clone, Debug)]
struct Tile {
    id: String,
    rect: [f32; 4],
    content: TileContent,
    grow_at: f32,
    origin: (f32, f32),
}

#[derive(Debug)]
pub struct LogoSnap {
    p: Params,
    images: Vec<(String, f32)>,
    heroes: Vec<Hero>,
    depth: Vec<DepthIcon>,
    tiles: Vec<Tile>,
    headline_box: [f32; 4],
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn edge_band(b: [f32; 4], fade_bottom: bool) -> f32 {
    let top = clamp01((b[1] - SAFE_TOP) / FADE_BAND);
    let bottom = if fade_bottom { clamp01((SAFE_BOTTOM - b[3]) / FADE_BAND) } else { 1.0 };
    smoothstep(top) * smoothstep(bottom)
}

fn build(v: &serde_json::Value, cx: &BuildCx) -> Result<Box<dyn Centerpiece>> {
    let p: Params = params(v)?;
    if p.icons.is_empty() || p.heroes.is_empty() {
        bail!("logo-snap needs at least one icon and one hero");
    }
    let mut images = Vec::new();
    for i in &p.icons {
        let e = cx.media(&i.image)?;
        images.push((e.name.clone(), e.w as f32 / e.h.max(1) as f32));
    }
    let icon_index = |id: &str| p.icons.iter().position(|i| i.id == id);
    let tile_center = |id: &str| p.tiles.iter().find(|t| t.id == id).map(|t| (t.rect[0] + t.rect[2] / 2.0, t.rect[1] + t.rect[3] / 2.0));
    let mut heroes = Vec::new();
    for h in &p.heroes {
        let Some(icon) = icon_index(&h.icon) else { bail!("hero names unknown icon {:?}", h.icon) };
        let land = match (h.land, &h.tile) {
            (Some(l), _) => (l[0], l[1]),
            (None, Some(t)) => match tile_center(t) {
                Some(c) => c,
                None => bail!("hero {} targets unknown tile {t:?}", h.icon),
            },
            (None, None) => bail!("hero {} needs `land` or `tile`", h.icon),
        };
        if h.land_at <= h.start_at {
            bail!("hero {} lands before it starts", h.icon);
        }
        heroes.push(Hero { icon, start: (h.start[0], h.start[1]), start_at: h.start_at, land, land_at: h.land_at, tumble_deg: h.tumble, phase: h.phase });
    }
    let mut tiles = Vec::new();
    for t in &p.tiles {
        let hero = p.heroes.iter().zip(&heroes).find(|(hp, _)| hp.tile.as_deref() == Some(t.id.as_str()));
        let (grow_at, origin) = match hero {
            Some((_, h)) => (h.land_at, h.land),
            None => {
                let c = (t.rect[0] + t.rect[2] / 2.0, t.rect[1] + t.rect[3] / 2.0);
                let Some(at) = t.grow_at else { bail!("tile {} has no hero, so it needs `growAt`", t.id) };
                (at, t.origin.map(|o| (o[0], o[1])).unwrap_or(c))
            }
        };
        tiles.push(Tile { id: t.id.clone(), rect: t.rect, content: t.content.clone(), grow_at, origin });
    }
    let depth = depth_icons(&p, images.len());
    let headline_box = p.headline_box.unwrap_or(cx.hook_box);
    let me = LogoSnap { p, images, heroes, depth, tiles, headline_box };
    me.check_geometry()?;
    Ok(Box::new(me))
}

fn depth_icons(p: &Params, icon_count: usize) -> Vec<DepthIcon> {
    let mut random = Mulberry(p.seed);
    let mut placed: Vec<DepthIcon> = Vec::new();
    let mut index = 0usize;
    for (layer_index, layer) in p.layers.iter().enumerate() {
        let reach = layer.size * std::f32::consts::FRAC_1_SQRT_2 + p.sway_px + 2.0;
        let (x_low, x_high) = (p.left_limit + reach, SAFE_RIGHT - reach);
        for _ in 0..layer.count {
            let icon = (index + 2 * layer_index) % icon_count.max(1);
            let mut best = (0.0f32, 0.0f32, -1.0f32);
            for _ in 0..p.candidates.max(1) {
                let x = random.between(x_low, x_high);
                let y = random.between(p.layer_y_range[0], p.layer_y_range[1]);
                let nearest = placed.iter().map(|o| ((o.x - x).powi(2) + (o.y0 - y).powi(2)).sqrt()).fold(f32::INFINITY, f32::min);
                if nearest > best.2 {
                    best = (x, y, nearest);
                }
            }
            let spin = random.between(-p.spin_max, p.spin_max);
            let angle0 = random.between(-25.0, 25.0);
            let sway_phase = random.between(0.0, std::f32::consts::TAU);
            placed.push(DepthIcon { icon, layer: layer_index, x: best.0, y0: best.1, spin, angle0, sway_phase });
            index += 1;
        }
    }
    placed
}

impl LogoSnap {
    fn depth_sprites(&self, t: f32) -> Vec<Sprite> {
        let p = &self.p;
        if t >= p.layer_gone_at {
            return Vec::new();
        }
        let fade = ease_out_cubic(t / p.layer_fade_in) * (1.0 - ease_in_out_cubic((t - p.layer_fade_out_at) / (p.layer_gone_at - p.layer_fade_out_at)));
        self.depth
            .iter()
            .filter_map(|d| {
                let layer = p.layers[d.layer];
                let sway = p.sway_px * (std::f32::consts::TAU * t / p.sway_period + d.sway_phase).sin();
                let mut s = Sprite {
                    icon: d.icon,
                    cx: d.x + sway,
                    cy: d.y0 + layer.speed * t,
                    w: layer.size,
                    h: layer.size / self.images[d.icon].1,
                    rotation: d.angle0 + d.spin * t,
                    opacity: 0.0,
                    hero: false,
                };
                s.opacity = layer.opacity * fade * edge_band(s.bounds(), true);
                (s.opacity > 0.002).then_some(s)
            })
            .collect()
    }

    fn hero_flight(&self, h: &Hero, t: f32) -> Sprite {
        let p = &self.p;
        let k = clamp01((t - h.start_at) / (h.land_at - h.start_at));
        let size = lerp(p.hero_size_from, p.hero_size_to, k.powf(p.size_curve));
        let drift = p.drift_px * (p.drift_waves * k * h.phase).sin() * (1.0 - k);
        let cx = lerp(h.start.0, h.land.0, smoothstep(k)) + drift;
        let cy = lerp(h.start.1, h.land.1, 1.0 - (1.0 - k).powi(2));
        let rotation = h.tumble_deg * (1.0 - ease_out_cubic(k)) * (p.tumble_waves * k * h.phase).cos();
        Sprite { icon: h.icon, cx, cy, w: size, h: size / self.images[h.icon].1, rotation, opacity: 1.0, hero: true }
    }

    /// Dim while the icon's top edge is inside the headline box, then ramp to full.
    fn hero_depth_opacity(&self, s: &Sprite, h: &Hero) -> f32 {
        let p = &self.p;
        let top = s.bounds()[1];
        let box_bottom = self.headline_box[3];
        if top < box_bottom {
            return p.dim_opacity;
        }
        let full_at = p.full_by_y.min(h.land.1);
        let span = (full_at - s.cy).max(0.0) + (top - box_bottom);
        let k = if span <= 0.0 { 1.0 } else { (top - box_bottom) / span };
        lerp(p.dim_opacity, 1.0, smoothstep(k))
    }

    fn hero_sprite(&self, h: &Hero, t: f32) -> Option<Sprite> {
        let p = &self.p;
        let since = t - h.land_at;
        if since < 0.0 {
            let mut s = self.hero_flight(h, t);
            s.opacity = ease_out_cubic(t / p.hero_fade_in) * self.hero_depth_opacity(&s, h) * edge_band(s.bounds(), false);
            return (s.opacity > 0.002).then_some(s);
        }
        let leave = ease_in_out_cubic((since - p.hold) / p.leave);
        if leave >= 1.0 {
            return None;
        }
        let spring = (-p.squash_decay * since).exp() * (p.squash_rate * since).sin();
        let size = p.hero_size_to * lerp(1.0, p.leave_scale, leave);
        let w = size * (1.0 + p.squash_x * spring);
        let hh = size / self.images[h.icon].1 * (1.0 - p.squash_y * spring);
        let bottom = h.land.1 + size / self.images[h.icon].1 / 2.0;
        Some(Sprite { icon: h.icon, cx: h.land.0, cy: bottom - hh / 2.0, w, h: hh, rotation: 0.0, opacity: 1.0 - leave, hero: true })
    }

    fn sprites(&self, t: f32) -> Vec<Sprite> {
        if t >= self.p.icons_gone_by {
            return Vec::new();
        }
        let mut v = self.depth_sprites(t);
        v.extend(self.heroes.iter().filter_map(|h| self.hero_sprite(h, t)));
        for s in &mut v {
            if overlaps(s.bounds(), self.headline_box) {
                s.opacity = s.opacity.min(self.p.headline_max_opacity);
            }
        }
        v
    }

    fn sprite_node(&self, i: usize, s: &Sprite) -> Node {
        let image = ImageNode {
            id: format!("logo-snap.{}.{}", if s.hero { "hero" } else { "depth" }, i),
            role: Role::Icon,
            media: self.images[s.icon].0.clone(),
            x: -s.w / 2.0,
            y: -s.h / 2.0,
            w: s.w,
            h: s.h,
            opacity: s.opacity,
            mips: true,
            video_start: None,
        };
        Node::group(vec![image.into()]).transform(Affine::translate(s.cx, s.cy).then(Affine::rotate_deg(s.rotation))).node()
    }

    /// Every hero and depth icon, every frame: inside x<=960 (rotated bounds),
    /// and nothing drawn at or after `iconsGoneBy`.
    fn check_geometry(&self) -> Result<()> {
        let p = &self.p;
        for h in &self.heroes {
            if h.land_at + p.hold + p.leave > p.icons_gone_by + 1e-3 {
                bail!("a hero lands at {:.2}s and leaves at {:.2}s, after iconsGoneBy {:.2}s", h.land_at, h.land_at + p.hold + p.leave, p.icons_gone_by);
            }
        }
        if p.layer_gone_at > p.icons_gone_by {
            bail!("layerGoneAt {:.2}s is after iconsGoneBy {:.2}s", p.layer_gone_at, p.icons_gone_by);
        }
        let frames = (p.icons_gone_by * 30.0).ceil() as usize;
        for f in 0..frames {
            let t = f as f32 / 30.0;
            for s in self.sprites(t) {
                let b = s.bounds();
                if s.opacity > 0.002 && b[2] > SAFE_RIGHT {
                    bail!("icon {} crosses x=960 at {t:.2}s (right edge {:.1}); move its start left", self.p.icons[s.icon].id, b[2]);
                }
            }
        }
        Ok(())
    }
}

impl Centerpiece for LogoSnap {
    fn nodes(&self, cx: &FrameCx) -> Vec<Node> {
        let sprites = self.sprites(cx.t);
        let mut v: Vec<Node> = sprites.iter().enumerate().filter(|(_, s)| !s.hero).map(|(i, s)| self.sprite_node(i, s)).collect();
        v.extend(self.tiles_at(cx));
        v.extend(sprites.iter().enumerate().filter(|(_, s)| s.hero).map(|(i, s)| self.sprite_node(i, s)));
        v
    }
}

impl LogoSnap {
    fn tiles_at(&self, cx: &FrameCx) -> Vec<Node> {
        let p = &self.p;
        let half = p.hero_size_to / 2.0;
        let t = cx.t;
        let mut v = Vec::new();
        for tile in &self.tiles {
            let grow = ease_out_cubic((t - tile.grow_at - p.grow_delay) / p.grow_for);
            if grow <= 0.0 {
                continue;
            }
            let (ox, oy) = tile.origin;
            let r = tile.rect;
            let x0 = lerp(ox - half, r[0], grow);
            let y0 = lerp(oy - half, r[1], grow);
            let x1 = lerp(ox + half, r[0] + r[2], grow);
            let y1 = lerp(oy + half, r[1] + r[3], grow);
            let draw = ease_in_out_cubic((t - tile.grow_at - p.draw_delay) / p.draw_for);
            let highlight = ease_out_cubic((t - tile.grow_at - p.draw_delay - p.draw_for) / 0.5);
            let anim = ChartAnim { draw, reveal_from_x: Some(ox), highlight };
            v.extend(tile_nodes(&format!("logo-snap.tile.{}", tile.id), r, [x0, y0, x1 - x0, y1 - y0], grow, &tile.content, anim, cx.tokens, cx.fonts));
        }
        v
    }
}
