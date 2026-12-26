//! Display list to fframes SVG tree. This is the only place that writes SVG.

use crate::affine::Affine;
use crate::display::{GroupNode, ImageNode, Node, PathNode, RectNode, TextNode};
use crate::media::MediaIndex;
use fframes::{FFramesContext, FFramesSyncedVideoFrame, Frame, Svgr, SyncVideoFrameInput};

pub const MIP_LEVELS: [u32; 4] = [64, 128, 256, 512];

pub struct SvgWriter<'r> {
    pub family: &'r str,
    pub media: &'r MediaIndex,
    next_id: usize,
}

impl<'r> SvgWriter<'r> {
    pub fn new(family: &'r str, media: &'r MediaIndex) -> Self {
        SvgWriter { family, media, next_id: 0 }
    }

    fn id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}{}", self.next_id)
    }

    pub fn nodes<'a>(&mut self, nodes: &[Node], world: Affine, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Vec<Svgr<'a>> {
        nodes.iter().map(|n| self.node(n, world, frame, ctx)).collect()
    }

    fn node<'a>(&mut self, node: &Node, world: Affine, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        match node {
            Node::Rect(r) => self.rect(r),
            Node::Text(t) => self.text(t),
            Node::Image(i) => self.image(i, world, frame, ctx),
            Node::Path(p) => path(p),
            Node::Glow(g) => {
                if g.opacity <= 0.002 {
                    return Svgr::empty();
                }
                let id = self.id("glow");
                let url = format!("url(#{id})");
                let c = g.color.hex();
                let mid = g.opacity * 0.42;
                fframes::svgr!(<g>
                    <defs><radialGradient id={id} cx="0.5" cy="0.5" r="0.5">
                        <stop offset="0" stop-color={c.clone()} stop-opacity={g.opacity} />
                        <stop offset="0.5" stop-color={c.clone()} stop-opacity={mid} />
                        <stop offset="1" stop-color={c} stop-opacity="0" />
                    </radialGradient></defs>
                    <ellipse cx={g.cx} cy={g.cy} rx={g.rx} ry={g.ry} fill={url} />
                </g>)
            }
            Node::Group(g) => self.group(g, world, frame, ctx),
        }
    }

    fn group<'a>(&mut self, g: &GroupNode, world: Affine, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        if g.opacity <= 0.002 || g.children.is_empty() {
            return Svgr::empty();
        }
        let inner_world = world.then(g.transform);
        let children = self.nodes(&g.children, inner_world, frame, ctx);
        let transform = g.transform.svg();
        let key = opacity_key(&g.children);
        match g.clip {
            Some(c) => {
                let id = self.id("clip");
                let url = format!("url(#{id})");
                fframes::svgr!(<g id={key.clone()} transform={transform} opacity={g.opacity}>
                    <defs><clipPath id={id}><rect x={c.x} y={c.y} width={c.w.max(0.0)} height={c.h.max(0.0)} rx={c.rx} /></clipPath></defs>
                    <g id={key} clip-path={url}>{children}</g>
                </g>)
            }
            None => fframes::svgr!(<g id={key} transform={transform} opacity={g.opacity}>{children}</g>),
        }
    }

    fn text<'a>(&mut self, t: &TextNode) -> Svgr<'a> {
        if t.opacity <= 0.002 || t.text.is_empty() {
            return Svgr::empty();
        }
        let family = self.family.to_string();
        let fill = t.fill.hex();
        let weight = t.weight.to_string();
        match &t.glyph_x {
            Some(xs) => {
                let spans: Vec<Svgr> = t
                    .text
                    .chars()
                    .zip(xs)
                    .map(|(c, x)| {
                        let s = c.to_string();
                        fframes::svgr!(<tspan x={*x}>{s}</tspan>)
                    })
                    .collect();
                fframes::svgr!(<text x={t.x} y={t.y} font-family={family} font-size={t.size} font-weight={weight} fill={fill} opacity={t.opacity}>{spans}</text>)
            }
            None => {
                let content = t.text.clone();
                let anchor = t.anchor.svg();
                fframes::svgr!(<text x={t.x} y={t.y} font-family={family} font-size={t.size} font-weight={weight} letter-spacing={t.letter_spacing} fill={fill} text-anchor={anchor} opacity={t.opacity}>{content}</text>)
            }
        }
    }

    fn image<'a>(&mut self, i: &ImageNode, world: Affine, frame: &Frame, ctx: &FFramesContext<'a, '_>) -> Svgr<'a> {
        if i.opacity <= 0.002 || i.w <= 0.0 || i.h <= 0.0 {
            return Svgr::empty();
        }
        let Some(entry) = self.media.by_name(&i.media) else {
            return Svgr::empty();
        };
        let href = if entry.is_video {
            let input = SyncVideoFrameInput { start_from: i.video_start.unwrap_or(0.0), looping: true, editor_fallback_image: None };
            match frame.get_synced_video_frame(ctx, &entry.name, &input) {
                Some(f) => f.into_image().href(),
                None => return Svgr::empty(),
            }
        } else {
            let mut name = entry.name.clone();
            if i.mips && entry.mips {
                let needed = i.w.max(i.h) * world.mean_scale();
                if let Some(level) = MIP_LEVELS.iter().find(|&&l| l as f32 >= needed && l < entry.w.max(entry.h)) {
                    name = mip_name(&entry.name, *level);
                }
            }
            match ctx.get_image(&name) {
                Some(found) => found.href(),
                None => return Svgr::empty(),
            }
        };
        fframes::svgr!(<image href={href} x={i.x} y={i.y} width={i.w} height={i.h} preserveAspectRatio="none" opacity={i.opacity} />)
    }
}

/// The renderer reuses the pixels of a clipped or translucent group while its hash holds, and that
/// hash leaves out every opacity inside it. It does include the id, so the opacities go there;
/// without them a fade inside a still group freezes on its first frame or flickers.
fn opacity_key(nodes: &[Node]) -> String {
    fn add(nodes: &[Node], key: &mut String) {
        for n in nodes {
            let o = match n {
                Node::Rect(r) => r.opacity,
                Node::Text(t) => t.opacity,
                Node::Image(i) => i.opacity,
                Node::Path(p) => p.opacity,
                Node::Glow(g) => g.opacity,
                Node::Group(g) => {
                    add(&g.children, key);
                    g.opacity
                }
            };
            key.push_str(&format!("-{:x}", (o * 1000.0).round() as u32));
        }
    }
    let mut key = String::from("o");
    add(nodes, &mut key);
    key
}

pub fn mip_name(name: &str, level: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}@{level}.png"),
        None => format!("{name}@{level}.png"),
    }
}

impl SvgWriter<'_> {
    fn rect<'a>(&mut self, r: &RectNode) -> Svgr<'a> {
        if r.opacity <= 0.002 || r.w <= 0.0 || r.h <= 0.0 {
            return Svgr::empty();
        }
        let (stroke, sw, dash) = match r.stroke {
            Some(s) => (s.color.hex(), s.width, s.dash.map(|(a, b)| format!("{a} {b}")).unwrap_or_else(|| "none".into())),
            None => ("none".to_string(), 0.0, "none".to_string()),
        };
        let rx = r.rx.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
        match r.gradient {
            Some((from, to)) => {
                let id = self.id("grad");
                let url = format!("url(#{id})");
                fframes::svgr!(<g>
                    <defs><linearGradient id={id} x1="0" y1="0" x2="1" y2="0">
                        <stop offset="0" stop-color={from.hex()} />
                        <stop offset="1" stop-color={to.hex()} />
                    </linearGradient></defs>
                    <rect x={r.x} y={r.y} width={r.w} height={r.h} rx={rx} fill={url} stroke={stroke} stroke-width={sw} stroke-dasharray={dash} opacity={r.opacity} />
                </g>)
            }
            None => {
                let fill = r.fill.map(|c| c.hex()).unwrap_or_else(|| "none".into());
                fframes::svgr!(<rect x={r.x} y={r.y} width={r.w} height={r.h} rx={rx} fill={fill} stroke={stroke} stroke-width={sw} stroke-dasharray={dash} opacity={r.opacity} />)
            }
        }
    }
}

fn path<'a>(p: &PathNode) -> Svgr<'a> {
    if p.opacity <= 0.002 || p.d.is_empty() {
        return Svgr::empty();
    }
    let fill = p.fill.map(|c| c.hex()).unwrap_or_else(|| "none".into());
    let (stroke, sw, dash) = match p.stroke {
        Some(s) => (s.color.hex(), s.width, s.dash.map(|(a, b)| format!("{a} {b}")).unwrap_or_else(|| "none".into())),
        None => ("none".to_string(), 0.0, "none".to_string()),
    };
    let d = p.d.clone();
    fframes::svgr!(<path d={d} fill={fill} stroke={stroke} stroke-width={sw} stroke-dasharray={dash} stroke-linecap="round" stroke-linejoin="round" opacity={p.opacity} />)
}
