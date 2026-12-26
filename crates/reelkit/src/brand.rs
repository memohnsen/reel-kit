//! Brand tokens. `brands/<brand>/tokens.json` is the single source of every
//! colour, font, size and end-card value; components read these, never literals.

use crate::color::Rgb;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrandId {
    Atlas,
    Meetcal,
}

impl BrandId {
    pub const ALL: [BrandId; 2] = [BrandId::Atlas, BrandId::Meetcal];

    pub fn as_str(&self) -> &'static str {
        match self {
            BrandId::Atlas => "atlas",
            BrandId::Meetcal => "meetcal",
        }
    }

    pub fn parse(s: &str) -> Option<BrandId> {
        match s.trim().to_ascii_lowercase().as_str() {
            "atlas" => Some(BrandId::Atlas),
            "meetcal" => Some(BrandId::Meetcal),
            _ => None,
        }
    }
}

impl std::fmt::Display for BrandId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Colors {
    pub canvas: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    pub secondary: Rgb,
    pub tertiary: Rgb,
    pub card: Rgb,
    pub border: Rgb,
    pub border_strong: Rgb,
    pub cta_deep: Option<Rgb>,
}

impl Colors {
    pub fn named(&self, name: &str) -> Option<Rgb> {
        Some(match name {
            "canvas" => self.canvas,
            "ink" => self.ink,
            "accent" => self.accent,
            "secondary" => self.secondary,
            "tertiary" => self.tertiary,
            "card" => self.card,
            "border" => self.border,
            "borderStrong" => self.border_strong,
            "ctaDeep" => self.cta_deep?,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontFile {
    pub weight: u16,
    pub file: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontTokens {
    pub family: String,
    pub files: Vec<FontFile>,
    pub display_weight: u16,
    pub label_weight: u16,
    pub body_weight: u16,
    pub display_letter_spacing_em: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookTokens {
    pub size: f32,
    pub min_size: f32,
    pub letter_spacing_em: f32,
    pub line_height: f32,
    pub x: f32,
    pub top: f32,
    pub max_right: f32,
    pub slide_px: f32,
    pub in_seconds: f32,
    pub out_seconds: f32,
    pub beat_gap_seconds: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlowTokens {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RectTokens {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileTokens {
    pub radius: f32,
    pub stroke_width: f32,
    pub title_size: f32,
    pub unit_size: f32,
    pub tick_size: f32,
    pub pad: f32,
    pub fill: String,
    pub stroke: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndCardKind {
    AtlasWordmark,
    MeetcalTile,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndCardTokens {
    /// The end card owns the last this-many seconds.
    pub seconds: f32,
    pub kind: EndCardKind,
    pub logo: String,
    pub wordmark: Option<String>,
    pub cta: String,
    pub logo_size: f32,
    pub wordmark_size: f32,
    pub cta_size: f32,
    pub pill_height: f32,
    pub pill_pad_x: f32,
    pub center_y: f32,
    pub tile_size: f32,
    pub tile_radius: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LintTokens {
    pub allowed: Vec<Rgb>,
    pub cta_only: Vec<Rgb>,
    pub neutral_chroma_max: u8,
    pub safe_zone_luma: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub brand: BrandId,
    pub display_name: String,
    pub colors: Colors,
    pub font: FontTokens,
    pub hook: HookTokens,
    pub glow: Option<GlowTokens>,
    pub stage: RectTokens,
    pub tile: TileTokens,
    pub end_card: EndCardTokens,
    pub lint: LintTokens,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Tokens {
    pub fn load(kit_root: &Path, brand: BrandId) -> Result<Tokens> {
        let dir = kit_root.join("brands").join(brand.as_str());
        let path = dir.join("tokens.json");
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let mut tokens: Tokens = serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        if tokens.brand != brand {
            bail!("{} declares brand {} but lives under {}", path.display(), tokens.brand, brand);
        }
        tokens.dir = dir;
        for f in &tokens.font.files {
            let p = tokens.dir.join(&f.file);
            if !p.is_file() {
                bail!("font file missing: {}", p.display());
            }
        }
        Ok(tokens)
    }

    pub fn color(&self, name: &str) -> Rgb {
        self.colors.named(name).unwrap_or(self.colors.ink)
    }

    pub fn logo_path(&self) -> PathBuf {
        self.dir.join(&self.end_card.logo)
    }

    /// Every colour a text or shape may use: the allowed palette plus neutrals.
    pub fn is_allowed_color(&self, c: Rgb, cta_pill: bool) -> bool {
        if c.chroma() <= self.lint.neutral_chroma_max {
            return true;
        }
        if self.lint.allowed.contains(&c) {
            return true;
        }
        cta_pill && self.lint.cta_only.contains(&c)
    }

    /// Hues of the chromatic palette entries (for pixel sampling).
    pub fn accent_hues(&self, include_cta: bool) -> Vec<f32> {
        let mut v: Vec<f32> = self
            .lint
            .allowed
            .iter()
            .filter(|c| c.chroma() > self.lint.neutral_chroma_max)
            .map(|c| c.hue())
            .collect();
        if include_cta {
            v.extend(self.lint.cta_only.iter().map(|c| c.hue()));
        }
        v
    }
}
