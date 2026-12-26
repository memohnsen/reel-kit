//! The render manifest: computed from the same display list the renderer
//! draws, so lint checks text, colours, timing and bounds exactly instead of
//! guessing from pixels. Written next to every render as `<slug>.manifest.json`.

use crate::affine::Affine;
use crate::color::Rgb;
use crate::display::{Node, Role};
use crate::plan::{FPS, Plan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const VISIBLE: f32 = 0.02;
/// How long a text stays the same before it counts as landed (0.3 s).
pub const HOLD_FRAMES: usize = 9;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Flat {
    pub id: String,
    pub role: String,
    pub kind: String,
    /// [x0, y0, x1, y1] in canvas pixels (rotations included, clips applied).
    pub bbox: [f32; 4],
    pub opacity: f32,
    pub colors: Vec<Rgb>,
    pub text: Option<String>,
    pub media: Option<String>,
    pub rotated: bool,
}

fn role_name(r: Role) -> String {
    serde_json::to_value(r).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn intersect(a: [f32; 4], b: Option<[f32; 4]>) -> [f32; 4] {
    match b {
        Some(c) => [a[0].max(c[0]), a[1].max(c[1]), a[2].min(c[2]), a[3].min(c[3])],
        None => a,
    }
}

fn empty(b: [f32; 4]) -> bool {
    b[2] <= b[0] || b[3] <= b[1]
}

/// Flatten one frame's display list into world-space elements.
pub fn flatten(nodes: &[Node]) -> Vec<Flat> {
    let mut out = Vec::new();
    walk(nodes, Affine::IDENTITY, 1.0, None, &mut out);
    out
}

fn walk(nodes: &[Node], world: Affine, opacity: f32, clip: Option<[f32; 4]>, out: &mut Vec<Flat>) {
    for n in nodes {
        let mut push = |id: &str, role: Role, kind: &str, local: [f32; 4], op: f32, colors: Vec<Rgb>, text: Option<String>, media: Option<String>| {
            let o = opacity * op;
            if o <= 0.002 {
                return;
            }
            let bbox = intersect(world.map_bounds(local), clip);
            if empty(bbox) {
                return;
            }
            out.push(Flat { id: id.to_string(), role: role_name(role), kind: kind.into(), bbox, opacity: o, colors, text, media, rotated: world.is_rotated() });
        };
        match n {
            Node::Rect(r) => {
                let pad = r.stroke.map(|s| s.width / 2.0).unwrap_or(0.0);
                let mut colors: Vec<Rgb> = r.fill.into_iter().collect();
                if let Some((a, b)) = r.gradient {
                    colors = vec![a, b];
                }
                colors.extend(r.stroke.map(|s| s.color));
                push(&r.id, r.role, "rect", [r.x - pad, r.y - pad, r.x + r.w + pad, r.y + r.h + pad], r.opacity, colors, None, None);
            }
            Node::Text(t) => push(&t.id, t.role, "text", t.bounds(), t.opacity, vec![t.fill], Some(t.text.clone()), None),
            Node::Image(i) => push(&i.id, i.role, "image", [i.x, i.y, i.x + i.w, i.y + i.h], i.opacity, vec![], None, Some(i.media.clone())),
            Node::Path(p) => {
                let pad = p.stroke.map(|s| s.width / 2.0).unwrap_or(0.0);
                let mut colors: Vec<Rgb> = p.fill.into_iter().collect();
                colors.extend(p.stroke.map(|s| s.color));
                push(&p.id, p.role, "path", [p.bounds[0] - pad, p.bounds[1] - pad, p.bounds[2] + pad, p.bounds[3] + pad], p.opacity, colors, None, None);
            }
            Node::Glow(g) => push(&g.id, Role::Background, "glow", [g.cx - g.rx, g.cy - g.ry, g.cx + g.rx, g.cy + g.ry], g.opacity.min(1.0) / g.opacity.max(1e-6), vec![g.color], None, None),
            Node::Group(g) => {
                if g.opacity <= 0.002 {
                    continue;
                }
                let inner = world.then(g.transform);
                let clip = match g.clip {
                    Some(c) => Some(intersect(inner.map_bounds([c.x, c.y, c.x + c.w, c.y + c.h]), clip)),
                    None => clip,
                };
                walk(&g.children, inner, opacity * g.opacity, clip, out);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEntry {
    pub id: String,
    pub role: String,
    pub text: String,
    pub color: Rgb,
    pub start: f32,
    pub end: f32,
    /// First time it is fully opaque and no longer moving (None: never).
    pub settled_at: Option<f32>,
    /// The first reading it kept for [`HOLD_FRAMES`] at full strength, and since when. For a
    /// counting number that is where the count stops, not the zero it waits at.
    #[serde(default)]
    pub landed: Option<(f32, String)>,
    /// Its text changes while it is up, as a counting number's does.
    #[serde(default)]
    pub counts: bool,
    pub bbox: [f32; 4],
    pub max_opacity: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorUse {
    pub color: Rgb,
    pub kinds: Vec<String>,
    pub roles: Vec<String>,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub role: String,
    pub kind: String,
    #[serde(default)]
    pub media: Option<String>,
    /// [frame, x0, y0, x1, y1, opacity] for every frame the element is drawn.
    pub samples: Vec<[f32; 6]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: u32,
    pub brand: String,
    pub slug: String,
    pub centerpiece: String,
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub frames: usize,
    pub duration: f32,
    pub names: Option<String>,
    pub demo_data: bool,
    pub spec_hash: String,
    pub end_card_start: Option<f32>,
    pub end_card_pill_settled: Option<f32>,
    pub hook_settled: Option<f32>,
    pub texts: Vec<TextEntry>,
    pub colors: Vec<ColorUse>,
    pub tracks: Vec<Track>,
    pub captures: Vec<String>,
    /// When something on screen is pressed, in seconds.
    #[serde(default)]
    pub clicks: Vec<f32>,
}

impl Manifest {
    pub fn build(plan: &Plan) -> Manifest {
        let mut tracks: BTreeMap<String, Track> = BTreeMap::new();
        let mut texts: BTreeMap<String, TextEntry> = BTreeMap::new();
        let mut colors: BTreeMap<Rgb, ColorUse> = BTreeMap::new();
        let mut last_text: BTreeMap<String, ([f32; 4], f32, usize)> = BTreeMap::new();
        // Each text as it reads now, and since which frame.
        let mut reads: BTreeMap<String, (String, usize)> = BTreeMap::new();
        let mut end_start: Option<f32> = None;
        let mut pill_last_change: Option<usize> = None;
        let mut pill_prev: Option<([f32; 4], f32)> = None;
        for frame in 0..plan.frames {
            let t = frame as f32 / FPS;
            let flat = flatten(&plan.nodes_at(frame));
            for f in &flat {
                let tr = tracks.entry(f.id.clone()).or_insert_with(|| Track { id: f.id.clone(), role: f.role.clone(), kind: f.kind.clone(), media: f.media.clone(), samples: Vec::new() });
                tr.samples.push([frame as f32, r1(f.bbox[0]), r1(f.bbox[1]), r1(f.bbox[2]), r1(f.bbox[3]), (f.opacity * 1000.0).round() / 1000.0]);
                if f.kind != "image" && f.kind != "glow" {
                    for c in &f.colors {
                        let u = colors.entry(*c).or_insert_with(|| ColorUse { color: *c, kinds: vec![], roles: vec![], ids: vec![] });
                        push_unique(&mut u.kinds, &f.kind);
                        push_unique(&mut u.roles, &f.role);
                        if u.ids.len() < 12 {
                            push_unique(&mut u.ids, &f.id);
                        }
                    }
                }
                if f.opacity >= VISIBLE && f.role.starts_with("end-card") && end_start.is_none() {
                    end_start = Some(t);
                }
                if let Some(text) = &f.text {
                    let e = texts.entry(f.id.clone()).or_insert_with(|| TextEntry {
                        id: f.id.clone(),
                        role: f.role.clone(),
                        text: text.clone(),
                        color: f.colors[0],
                        start: t,
                        end: t,
                        settled_at: None,
                        landed: None,
                        counts: false,
                        bbox: f.bbox,
                        max_opacity: 0.0,
                    });
                    if text != &e.text && !e.text.contains(text.as_str()) {
                        e.text = if text.len() > e.text.len() { text.clone() } else { e.text.clone() };
                    }
                    if f.opacity >= VISIBLE {
                        if e.max_opacity < VISIBLE {
                            e.start = t;
                        }
                        e.end = t + 1.0 / FPS;
                        e.bbox = [e.bbox[0].min(f.bbox[0]), e.bbox[1].min(f.bbox[1]), e.bbox[2].max(f.bbox[2]), e.bbox[3].max(f.bbox[3])];
                    }
                    e.max_opacity = e.max_opacity.max(f.opacity);
                    if let Some((prev_b, prev_o, prev_f)) = last_text.get(&f.id) {
                        let still = (0..4).all(|i| (prev_b[i] - f.bbox[i]).abs() < 0.3);
                        if e.settled_at.is_none() && still && *prev_o >= 0.995 && f.opacity >= 0.995 && *prev_f + 1 == frame {
                            e.settled_at = Some(*prev_f as f32 / FPS);
                        }
                    }
                    let (reading, since) = reads.entry(f.id.clone()).or_insert_with(|| (text.clone(), frame));
                    e.counts |= reading != text;
                    if reading != text || f.opacity < 0.95 {
                        (*reading, *since) = (text.clone(), frame + usize::from(f.opacity < 0.95));
                    }
                    let zero = |t: &str| t.contains('0') && !t.contains(|c: char| ('1'..='9').contains(&c));
                    if e.landed.as_ref().is_some_and(|(_, held)| held != text && zero(held)) {
                        e.landed = None;
                    }
                    if e.landed.is_none() && frame >= *since + HOLD_FRAMES {
                        e.landed = Some((*since as f32 / FPS, text.clone()));
                    }
                    last_text.insert(f.id.clone(), (f.bbox, f.opacity, frame));
                }
            }
            let pill = flat.iter().find(|f| f.role == "end-card-pill");
            let now = pill.map(|p| (p.bbox, p.opacity));
            let same = match (now, pill_prev) {
                (Some((b, o)), Some((pb, po))) => (0..4).all(|i| (b[i] - pb[i]).abs() < 0.25) && (o - po).abs() < 0.002 && o >= 0.999,
                _ => false,
            };
            if !same {
                pill_last_change = Some(frame);
            }
            pill_prev = now;
        }
        let pill_settled = match (pill_prev, pill_last_change) {
            (Some((_, o)), Some(f)) if o >= 0.999 => Some(f as f32 / FPS),
            _ => None,
        };
        let hook_settled = texts
            .values()
            .filter(|e| e.id.starts_with("hook.b0."))
            .map(|e| e.settled_at.unwrap_or(f32::INFINITY))
            .fold(None, |acc: Option<f32>, v| Some(acc.map_or(v, |a| a.max(v))));
        Manifest {
            version: 1,
            brand: plan.brand.to_string(),
            slug: plan.spec.slug.clone(),
            centerpiece: plan.spec.look(),
            fps: FPS,
            width: 1080,
            height: 1920,
            frames: plan.frames,
            duration: plan.duration,
            names: plan.spec.names.clone(),
            demo_data: plan.spec.demo_data,
            spec_hash: plan.spec_hash.clone(),
            end_card_start: end_start,
            end_card_pill_settled: pill_settled,
            hook_settled,
            texts: texts.into_values().collect(),
            colors: colors.into_values().collect(),
            tracks: tracks.into_values().collect(),
            captures: plan.spec.captures.iter().map(|c| c.id.clone()).collect(),
            clicks: plan.centerpiece.clicks(),
        }
    }

    /// Image elements visible at `frame` (captures, icons, logos), padded, for pixel checks.
    pub fn media_rects(&self, frame: usize, pad: f32) -> Vec<[f32; 4]> {
        self.tracks
            .iter()
            .filter(|t| t.kind == "image")
            .filter_map(|t| t.samples.iter().find(|s| s[0] as usize == frame))
            .filter(|s| s[5] > 0.002)
            .map(|s| [s[1] - pad, s[2] - pad, s[3] + pad, s[4] + pad])
            .collect()
    }

    pub fn visible_texts_between(&self, from: f32, to: f32) -> Vec<&TextEntry> {
        self.texts.iter().filter(|e| e.max_opacity >= VISIBLE && e.start < to && e.end > from).collect()
    }
}

fn r1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn push_unique(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}
