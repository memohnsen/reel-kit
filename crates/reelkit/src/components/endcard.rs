//! EndCard: the last ~1.95s of every reel, identical per brand every time.
//! Atlas: logo + "Atlas" wordmark + an "Open Atlas" pill in the accent.
//! MeetCal: a full-brightness white logo tile (spring pop, never dimmed) + a
//! coral "meetcal.app" pill. No slogan, no extra lines. The pill settles 1.35s
//! before the end; the stage behind it recedes and fades first.

use crate::affine::Affine;
use crate::brand::{EndCardKind, Tokens};
use crate::display::{Anchor, ImageNode, Node, RectNode, Role, TextNode, TextStyle, text};
use crate::ease::{ease_out_cubic, progress, spring_pop};
use crate::media::MediaIndex;
use crate::text::FontBook;
use anyhow::{Context, Result};

/// The end card owns the last this-many seconds.
pub const END_CARD_SECONDS: f32 = 1.95;
/// The stage starts leaving this long before the end ...
pub const STAGE_OUT_BEFORE_END: f32 = 2.3;
/// ... and is gone after this long (before the last 1.8s begin).
pub const STAGE_OUT_FOR: f32 = 0.45;
pub const MARK_IN_FOR: f32 = 0.4;
pub const PILL_DELAY: f32 = 0.3;
pub const PILL_IN_FOR: f32 = 0.3;

#[derive(Clone, Debug)]
pub struct EndCard {
    pub kind: EndCardKind,
    pub start: f32,
    logo: ImageNode,
    wordmark: Option<TextNode>,
    tile: Option<RectNode>,
    pill: RectNode,
    cta: TextNode,
}

impl EndCard {
    pub fn build(tokens: &Tokens, fonts: &FontBook, media: &MediaIndex, duration: f32) -> Result<EndCard> {
        let ec = &tokens.end_card;
        let logo_entry = media.logo().context("brand logo was not staged")?;
        let start = duration - END_CARD_SECONDS;
        let bold = tokens.font.display_weight;
        let ls = tokens.font.display_letter_spacing_em;
        let cta_style = TextStyle { size: ec.cta_size, weight: bold, letter_spacing_em: ls, fill: tokens.colors.ink };
        let cap = |size: f32| fonts.vmetrics(bold).cap * size;
        let aspect = logo_entry.w as f32 / logo_entry.h.max(1) as f32;
        match ec.kind {
            EndCardKind::AtlasWordmark => {
                let word = ec.wordmark.clone().unwrap_or_else(|| tokens.display_name.clone());
                let wm_style = TextStyle { size: ec.wordmark_size, weight: bold, letter_spacing_em: ls, fill: tokens.colors.ink };
                let wm_w = fonts.width(&word, ec.wordmark_size, bold, ls * ec.wordmark_size);
                let gap = ec.logo_size * 0.2;
                let row_w = ec.logo_size + gap + wm_w;
                let row_x = 540.0 - row_w / 2.0;
                let row_cy = ec.center_y - 80.0;
                let logo = ImageNode {
                    id: "endcard.logo".into(),
                    role: Role::EndCardLogo,
                    media: logo_entry.name.clone(),
                    x: row_x,
                    y: row_cy - ec.logo_size / 2.0,
                    w: ec.logo_size,
                    h: ec.logo_size / aspect,
                    opacity: 1.0,
                    mips: true,
                    video_start: None,
                };
                let wordmark = text(fonts, "endcard.wordmark", Role::EndCardText, row_x + ec.logo_size + gap, row_cy + cap(ec.wordmark_size) / 2.0, &word, wm_style, Anchor::Start);
                let (pill, cta) = pill(tokens, fonts, cta_style, ec.center_y + 50.0, None);
                Ok(EndCard { kind: ec.kind, start, logo, wordmark: Some(wordmark), tile: None, pill, cta })
            }
            EndCardKind::MeetcalTile => {
                let cy = ec.center_y - 100.0;
                let tile = RectNode::new("endcard.tile", Role::EndCard, 540.0 - ec.tile_size / 2.0, cy - ec.tile_size / 2.0, ec.tile_size, ec.tile_size)
                    .fill(crate::color::Rgb::WHITE)
                    .rx(ec.tile_radius);
                let (lw, lh) = if aspect >= 1.0 { (ec.logo_size, ec.logo_size / aspect) } else { (ec.logo_size * aspect, ec.logo_size) };
                let logo = ImageNode {
                    id: "endcard.logo".into(),
                    role: Role::EndCardLogo,
                    media: logo_entry.name.clone(),
                    x: 540.0 - lw / 2.0,
                    y: cy - lh / 2.0,
                    w: lw,
                    h: lh,
                    opacity: 1.0,
                    mips: true,
                    video_start: None,
                };
                let (pill, cta) = pill(tokens, fonts, cta_style, cy + ec.tile_size / 2.0 + 72.0, tokens.colors.cta_deep);
                Ok(EndCard { kind: ec.kind, start, logo, wordmark: None, tile: Some(tile), pill, cta })
            }
        }
    }

    pub fn pill_settled_at(&self) -> f32 {
        self.start + PILL_DELAY + PILL_IN_FOR
    }

    pub fn nodes(&self, t: f32) -> Vec<Node> {
        if t < self.start {
            return Vec::new();
        }
        let mut v = Vec::new();
        match self.kind {
            EndCardKind::AtlasWordmark => {
                let mark = ease_out_cubic(progress(t, self.start, MARK_IN_FOR));
                let rise = 14.0 * (1.0 - mark);
                let mut kids: Vec<Node> = vec![self.logo.clone().into()];
                if let Some(w) = &self.wordmark {
                    kids.push(w.clone().into());
                }
                v.push(Node::group(kids).opacity(mark).transform(Affine::translate(0.0, rise)).node());
            }
            EndCardKind::MeetcalTile => {
                let s = spring_pop(t - self.start, 15.0, 0.78).max(0.0);
                if let Some(tile) = &self.tile {
                    let cx = tile.x + tile.w / 2.0;
                    let cy = tile.y + tile.h / 2.0;
                    let kids: Vec<Node> = vec![tile.clone().into(), self.logo.clone().into()];
                    v.push(Node::group(kids).transform(Affine::scale_about(s, s, cx, cy)).node());
                }
            }
        }
        let p = ease_out_cubic(progress(t, self.start + PILL_DELAY, PILL_IN_FOR));
        if p > 0.0 {
            let kids: Vec<Node> = vec![self.pill.clone().into(), self.cta.clone().into()];
            v.push(Node::group(kids).opacity(p).transform(Affine::translate(0.0, 10.0 * (1.0 - p))).node());
        }
        v
    }

    /// The only strings an end card may show.
    pub fn expected_texts(tokens: &Tokens) -> Vec<String> {
        let mut v = vec![tokens.end_card.cta.clone()];
        if tokens.end_card.kind == EndCardKind::AtlasWordmark {
            v.push(tokens.end_card.wordmark.clone().unwrap_or_else(|| tokens.display_name.clone()));
        }
        v
    }
}

fn pill(tokens: &Tokens, fonts: &FontBook, style: TextStyle, top: f32, gradient_end: Option<crate::color::Rgb>) -> (RectNode, TextNode) {
    let ec = &tokens.end_card;
    let w = fonts.width(&ec.cta, style.size, style.weight, style.letter_spacing_em * style.size) + ec.pill_pad_x * 2.0;
    let mut pill = RectNode::new("endcard.pill", Role::EndCardPill, 540.0 - w / 2.0, top, w, ec.pill_height)
        .fill(tokens.colors.accent)
        .rx(ec.pill_height / 2.0);
    if let Some(end) = gradient_end {
        pill.gradient = Some((tokens.colors.accent, end));
    }
    let cap = fonts.vmetrics(style.weight).cap * style.size;
    let cta = text(fonts, "endcard.cta", Role::EndCardText, 540.0, top + ec.pill_height / 2.0 + cap / 2.0, &ec.cta, style, Anchor::Middle);
    (pill, cta)
}
