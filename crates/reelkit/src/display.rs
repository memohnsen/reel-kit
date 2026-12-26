//! The per-frame display list. Every component and centerpiece emits these
//! nodes; `svg` turns them into the fframes SVG tree and `manifest` reads the
//! very same nodes for exact text, colour and bounding-box checks.

use crate::affine::Affine;
use crate::color::Rgb;
use crate::text::FontBook;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Background,
    Hook,
    #[default]
    Centerpiece,
    Capture,
    Icon,
    EndCard,
    EndCardLogo,
    EndCardPill,
    EndCardText,
    Debug,
}

impl Role {
    pub fn is_end_card(&self) -> bool {
        matches!(self, Role::EndCard | Role::EndCardLogo | Role::EndCardPill | Role::EndCardText)
    }

    /// Roles whose pixels are real media (captures, icons, logos) and bring their own colours.
    pub fn is_media(&self) -> bool {
        matches!(self, Role::Capture | Role::Icon | Role::EndCardLogo)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Start,
    Middle,
    End,
}

impl Anchor {
    pub fn svg(&self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub color: Rgb,
    pub width: f32,
    pub dash: Option<(f32, f32)>,
}

impl Stroke {
    pub fn solid(color: Rgb, width: f32) -> Stroke {
        Stroke { color, width, dash: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RectNode {
    pub id: String,
    pub role: Role,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rx: f32,
    pub fill: Option<Rgb>,
    /// Left-to-right linear gradient; overrides `fill` when set.
    pub gradient: Option<(Rgb, Rgb)>,
    pub stroke: Option<Stroke>,
    pub opacity: f32,
}

#[derive(Clone, Debug, Default)]
pub struct TextNode {
    pub id: String,
    pub role: Role,
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub weight: u16,
    pub letter_spacing: f32,
    pub fill: Rgb,
    pub anchor: Anchor,
    pub opacity: f32,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    /// Absolute x of each character when laid out as tabular figures.
    pub glyph_x: Option<Vec<f32>>,
}

#[derive(Clone, Debug, Default)]
pub struct ImageNode {
    pub id: String,
    pub role: Role,
    pub media: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub opacity: f32,
    /// Pick a pre-scaled mip copy (`name@64.png` ...) close to the drawn size.
    pub mips: bool,
    /// Seconds into a video capture at which this frame starts (video media only).
    pub video_start: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct PathNode {
    pub id: String,
    pub role: Role,
    pub d: String,
    pub fill: Option<Rgb>,
    pub stroke: Option<Stroke>,
    pub opacity: f32,
    /// Geometric bounds [x0, y0, x1, y1] in local space (stroke not included).
    pub bounds: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct GlowNode {
    pub id: String,
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub color: Rgb,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub rx: f32,
}

#[derive(Clone, Debug, Default)]
pub struct GroupNode {
    pub transform: Affine,
    pub opacity: f32,
    pub clip: Option<Clip>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Rect(RectNode),
    Text(TextNode),
    Image(ImageNode),
    Path(PathNode),
    Glow(GlowNode),
    Group(GroupNode),
}

impl Node {
    pub fn group(children: Vec<Node>) -> GroupNode {
        GroupNode { transform: Affine::IDENTITY, opacity: 1.0, clip: None, children }
    }

    /// The same node with `suffix` on every id, for drawing it more than once in a frame.
    pub fn with_suffix(self, suffix: &str) -> Node {
        let named = |id: String| format!("{id}{suffix}");
        match self {
            Node::Rect(n) => Node::Rect(RectNode { id: named(n.id), ..n }),
            Node::Text(n) => Node::Text(TextNode { id: named(n.id), ..n }),
            Node::Image(n) => Node::Image(ImageNode { id: named(n.id), ..n }),
            Node::Path(n) => Node::Path(PathNode { id: named(n.id), ..n }),
            Node::Glow(n) => Node::Glow(GlowNode { id: named(n.id), ..n }),
            Node::Group(g) => Node::Group(GroupNode { children: g.children.into_iter().map(|c| c.with_suffix(suffix)).collect(), ..g }),
        }
    }
}

impl GroupNode {
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity *= o;
        self
    }

    pub fn transform(mut self, t: Affine) -> Self {
        self.transform = t.then(self.transform);
        self
    }

    pub fn clip(mut self, c: Clip) -> Self {
        self.clip = Some(c);
        self
    }

    pub fn node(self) -> Node {
        Node::Group(self)
    }
}

impl From<RectNode> for Node {
    fn from(v: RectNode) -> Self {
        Node::Rect(v)
    }
}
impl From<TextNode> for Node {
    fn from(v: TextNode) -> Self {
        Node::Text(v)
    }
}
impl From<ImageNode> for Node {
    fn from(v: ImageNode) -> Self {
        Node::Image(v)
    }
}
impl From<PathNode> for Node {
    fn from(v: PathNode) -> Self {
        Node::Path(v)
    }
}
impl From<GroupNode> for Node {
    fn from(v: GroupNode) -> Self {
        Node::Group(v)
    }
}

/// A text style: size, weight, tracking and colour.
#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub letter_spacing_em: f32,
    pub fill: Rgb,
}

/// Measure and build a text node with the real font.
pub fn text(fonts: &FontBook, id: impl Into<String>, role: Role, x: f32, y: f32, s: &str, style: TextStyle, anchor: Anchor) -> TextNode {
    let ls = style.letter_spacing_em * style.size;
    let weight = fonts.resolve_weight(style.weight);
    let vm = fonts.vmetrics(weight);
    TextNode {
        id: id.into(),
        role,
        x,
        y,
        text: s.to_string(),
        size: style.size,
        weight,
        letter_spacing: ls,
        fill: style.fill,
        anchor,
        opacity: 1.0,
        width: fonts.width(s, style.size, weight, ls),
        ascent: vm.ascender * style.size,
        descent: vm.descender * style.size,
        glyph_x: None,
    }
}

/// Text laid out as tabular figures: every digit gets the widest digit's advance,
/// so a counting number never jitters. Anchored like `text`.
pub fn tabular_text(fonts: &FontBook, id: impl Into<String>, role: Role, x: f32, y: f32, s: &str, style: TextStyle, anchor: Anchor) -> TextNode {
    let weight = fonts.resolve_weight(style.weight);
    let ls = style.letter_spacing_em * style.size;
    let digit_w = ('0'..='9').map(|c| fonts.char_width(c, style.size, weight)).fold(0.0, f32::max);
    let advances: Vec<f32> = s
        .chars()
        .map(|c| if c.is_ascii_digit() { digit_w } else { fonts.char_width(c, style.size, weight) } + ls)
        .collect();
    let total: f32 = advances.iter().sum::<f32>() - if advances.is_empty() { 0.0 } else { ls };
    let start = match anchor {
        Anchor::Start => x,
        Anchor::Middle => x - total / 2.0,
        Anchor::End => x - total,
    };
    let mut xs = Vec::with_capacity(advances.len());
    let mut cursor = start;
    for (c, adv) in s.chars().zip(&advances) {
        let own = if c.is_ascii_digit() { fonts.char_width(c, style.size, weight) } else { adv - ls };
        let slot = adv - ls;
        xs.push(cursor + (slot - own) / 2.0);
        cursor += adv;
    }
    let mut node = text(fonts, id, role, start, y, s, style, Anchor::Start);
    node.width = total;
    node.glyph_x = Some(xs);
    node
}

impl TextNode {
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity *= o;
        self
    }

    /// Local bounds [x0, y0, x1, y1] (cap height above the baseline, part of the descender below).
    pub fn bounds(&self) -> [f32; 4] {
        let x0 = match self.anchor {
            Anchor::Start => self.x,
            Anchor::Middle => self.x - self.width / 2.0,
            Anchor::End => self.x - self.width,
        };
        [x0, self.y - self.ascent, x0 + self.width, self.y + self.descent]
    }
}

impl RectNode {
    pub fn new(id: impl Into<String>, role: Role, x: f32, y: f32, w: f32, h: f32) -> RectNode {
        RectNode { id: id.into(), role, x, y, w, h, opacity: 1.0, ..Default::default() }
    }

    pub fn fill(mut self, c: Rgb) -> Self {
        self.fill = Some(c);
        self
    }

    pub fn stroke(mut self, s: Stroke) -> Self {
        self.stroke = Some(s);
        self
    }

    pub fn rx(mut self, rx: f32) -> Self {
        self.rx = rx;
        self
    }

    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity *= o;
        self
    }
}

/// A polyline/curve path helper that tracks its own bounds.
#[derive(Default)]
pub struct PathBuilder {
    d: String,
    bounds: [f32; 4],
    empty: bool,
}

impl PathBuilder {
    pub fn new() -> Self {
        PathBuilder { d: String::new(), bounds: [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY], empty: true }
    }

    fn grow(&mut self, x: f32, y: f32) {
        self.bounds[0] = self.bounds[0].min(x);
        self.bounds[1] = self.bounds[1].min(y);
        self.bounds[2] = self.bounds[2].max(x);
        self.bounds[3] = self.bounds[3].max(y);
        self.empty = false;
    }

    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.d.push_str(&format!("M{x:.2} {y:.2}"));
        self.grow(x, y);
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.d.push_str(&format!("L{x:.2} {y:.2}"));
        self.grow(x, y);
        self
    }

    pub fn cubic_to(&mut self, c1: (f32, f32), c2: (f32, f32), x: f32, y: f32) -> &mut Self {
        self.d.push_str(&format!("C{:.2} {:.2} {:.2} {:.2} {x:.2} {y:.2}", c1.0, c1.1, c2.0, c2.1));
        self.grow(c1.0, c1.1);
        self.grow(c2.0, c2.1);
        self.grow(x, y);
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.d.push('Z');
        self
    }

    pub fn is_empty(&self) -> bool {
        self.empty
    }

    pub fn build(&self, id: impl Into<String>, role: Role) -> PathNode {
        PathNode { id: id.into(), role, d: self.d.clone(), opacity: 1.0, bounds: self.bounds, ..Default::default() }
    }
}
