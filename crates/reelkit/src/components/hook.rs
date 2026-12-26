//! HookBlock: the headline. Atlas: IBM Plex Sans Bold, left at x=100, white
//! setup line plus a #7ea6f5 punch line, plain text with nothing behind it.
//! MeetCal: Inter 800 at -0.025em, white setup plus coral punch.
//! Lines slide up and fade in one at a time (ease-out cubic); the first line is
//! visible on frame 0 and the whole hook is settled before 1.0s. Later beats
//! replace it every `beatGapSeconds` unless the spec says when. Wrapping is measured with the real font files.

use crate::brand::Tokens;
use crate::display::{Anchor, Node, Role, TextNode, TextStyle, text};
use crate::ease::{ease_in_out_cubic, ease_out_cubic, progress};
use crate::spec::{HookLine, Spec};
use crate::text::FontBook;

pub const FIRST_LINE_LEAD: f32 = 0.12;
pub const HOOK_SETTLED_BY: f32 = 0.92;
pub const BEAT_STAGGER: f32 = 0.18;
pub const OUT_RISE_PX: f32 = 24.0;
/// Later beats (not the opening hook) may shrink this far below `minSize` before wrapping.
pub const LATER_BEAT_FLOOR: f32 = 0.875;

#[derive(Clone, Debug)]
pub struct HookLineLayout {
    pub beat: usize,
    pub index: usize,
    pub node: TextNode,
    pub in_at: f32,
    /// When this line starts leaving (None: it stays until the stage exits).
    pub out_at: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct HookBlock {
    pub lines: Vec<HookLineLayout>,
    pub beat_starts: Vec<f32>,
    pub slide: f32,
    pub in_seconds: f32,
    pub out_seconds: f32,
}

fn accent_flags(lines: &[HookLine]) -> Vec<bool> {
    let any = lines.iter().any(|l| l.accent.is_some());
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| match l.accent {
            Some(a) => a,
            None => !any && lines.len() > 1 && i == lines.len() - 1,
        })
        .collect()
}

impl HookBlock {
    pub fn build(spec: &Spec, tokens: &Tokens, fonts: &FontBook) -> HookBlock {
        let h = &tokens.hook;
        let weight = tokens.font.display_weight;
        let max_w = h.max_right - h.x;
        let mut beats: Vec<(f32, Vec<HookLine>)> = vec![(0.0, spec.hook.clone())];
        let mut at = 0.0;
        for b in &spec.beats {
            at = b.at.unwrap_or(at + h.beat_gap_seconds);
            beats.push((at, b.lines.clone()));
        }
        let mut lines = Vec::new();
        let beat_starts: Vec<f32> = beats.iter().map(|(a, _)| *a).collect();
        for (bi, (beat_at, input)) in beats.iter().enumerate() {
            let flags = accent_flags(input);
            let mut size = h.size;
            let ls_of = |size: f32| h.letter_spacing_em * size;
            let floor = if bi == 0 { h.min_size } else { h.min_size * LATER_BEAT_FLOOR };
            while size > floor && input.iter().any(|l| fonts.width(&l.text, size, weight, ls_of(size)) > max_w) {
                size -= 2.0;
            }
            let mut visual: Vec<(String, bool)> = Vec::new();
            for (l, accent) in input.iter().zip(&flags) {
                for part in fonts.wrap(&l.text, size, weight, ls_of(size), max_w) {
                    visual.push((part, *accent));
                }
            }
            let n = visual.len();
            let stagger = if bi == 0 {
                if n > 1 { ((HOOK_SETTLED_BY - h.in_seconds + FIRST_LINE_LEAD) / (n - 1) as f32).min(0.22) } else { 0.0 }
            } else {
                BEAT_STAGGER
            };
            let start = if bi == 0 { -FIRST_LINE_LEAD } else { *beat_at };
            let next_at = beat_starts.get(bi + 1).copied();
            let cap = fonts.vmetrics(weight).cap * size;
            for (li, (s, accent)) in visual.into_iter().enumerate() {
                let baseline = h.top + cap + li as f32 * size * h.line_height;
                let style = TextStyle {
                    size,
                    weight,
                    letter_spacing_em: h.letter_spacing_em,
                    fill: if accent { tokens.colors.accent } else { tokens.colors.ink },
                };
                let node = text(fonts, format!("hook.b{bi}.l{li}"), Role::Hook, h.x, baseline, &s, style, Anchor::Start);
                lines.push(HookLineLayout {
                    beat: bi,
                    index: li,
                    node,
                    in_at: start + li as f32 * stagger,
                    out_at: next_at.map(|n| n - 0.3),
                });
            }
        }
        HookBlock { lines, beat_starts, slide: h.slide_px, in_seconds: h.in_seconds, out_seconds: h.out_seconds }
    }

    pub fn nodes(&self, t: f32) -> Vec<Node> {
        let mut v = Vec::new();
        for l in &self.lines {
            let shown = ease_out_cubic(progress(t, l.in_at, self.in_seconds));
            if shown <= 0.0 {
                continue;
            }
            let gone = l.out_at.map(|o| ease_in_out_cubic(progress(t, o, self.out_seconds))).unwrap_or(0.0);
            if gone >= 1.0 {
                continue;
            }
            let mut node = l.node.clone();
            node.y += self.slide * (1.0 - shown) - OUT_RISE_PX * gone;
            node.opacity = shown * (1.0 - gone);
            v.push(node.into());
        }
        v
    }

    /// Union of every line's settled bounds [x0, y0, x1, y1].
    pub fn bbox(&self) -> [f32; 4] {
        let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
        for l in &self.lines {
            let r = l.node.bounds();
            b = [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])];
        }
        b
    }

    /// When the first beat is fully settled.
    pub fn settled_at(&self) -> f32 {
        self.lines.iter().filter(|l| l.beat == 0).map(|l| l.in_at + self.in_seconds).fold(0.0, f32::max)
    }
}
