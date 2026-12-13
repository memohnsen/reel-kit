//! Text measurement with the brand's real font files, shaped by rustybuzz
//! (kerning included), so hook lines and labels wrap where the renderer will.

use crate::brand::Tokens;
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::sync::Mutex;

struct LoadedFace {
    weight: u16,
    face: rustybuzz::Face<'static>,
    upem: f32,
    ascender: f32,
    descender: f32,
    cap: f32,
}

pub struct FontBook {
    pub family: String,
    faces: Vec<LoadedFace>,
    cache: Mutex<HashMap<(String, u32, u16, i32), f32>>,
}

impl std::fmt::Debug for FontBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontBook").field("family", &self.family).finish()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VMetrics {
    pub ascender: f32,
    pub descender: f32,
    pub cap: f32,
}

impl FontBook {
    pub fn load(tokens: &Tokens) -> Result<FontBook> {
        let mut faces = Vec::new();
        for file in &tokens.font.files {
            let path = tokens.dir.join(&file.file);
            let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            let data: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            let face = rustybuzz::Face::from_slice(data, 0).with_context(|| format!("parsing {}", path.display()))?;
            let upem = face.units_per_em() as f32;
            let ascender = face.ascender() as f32 / upem;
            let descender = -(face.descender() as f32) / upem;
            let cap = face.capital_height().map(|c| c as f32 / upem).unwrap_or(0.7);
            faces.push(LoadedFace { weight: file.weight, face, upem, ascender, descender, cap });
        }
        if faces.is_empty() {
            bail!("brand {} declares no font files", tokens.brand);
        }
        Ok(FontBook { family: tokens.font.family.clone(), faces, cache: Mutex::new(HashMap::new()) })
    }

    fn face(&self, weight: u16) -> &LoadedFace {
        self.faces
            .iter()
            .min_by_key(|f| (f.weight as i32 - weight as i32).abs())
            .expect("at least one face")
    }

    /// Nearest available weight (the renderer resolves the same way).
    pub fn resolve_weight(&self, weight: u16) -> u16 {
        self.face(weight).weight
    }

    /// Advance width in px of `text` at `size`, with `letter_spacing` px added between characters.
    pub fn width(&self, text: &str, size: f32, weight: u16, letter_spacing: f32) -> f32 {
        let key = (text.to_string(), (size * 100.0) as u32, weight, (letter_spacing * 100.0) as i32);
        if let Some(w) = self.cache.lock().ok().and_then(|c| c.get(&key).copied()) {
            return w;
        }
        let f = self.face(weight);
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        let shaped = rustybuzz::shape(&f.face, &[], buffer);
        let advance: i32 = shaped.glyph_positions().iter().map(|p| p.x_advance).sum();
        let chars = text.chars().count();
        let w = advance as f32 / f.upem * size + letter_spacing * chars.saturating_sub(1) as f32;
        if let Ok(mut c) = self.cache.lock() {
            c.insert(key, w);
        }
        w
    }

    /// Per-character advances (for tabular figure layout).
    pub fn char_width(&self, ch: char, size: f32, weight: u16) -> f32 {
        let mut s = [0u8; 4];
        self.width(ch.encode_utf8(&mut s), size, weight, 0.0)
    }

    pub fn vmetrics(&self, weight: u16) -> VMetrics {
        let f = self.face(weight);
        VMetrics { ascender: f.ascender, descender: f.descender, cap: f.cap }
    }

    /// Greedy word wrap measured with the real font.
    pub fn wrap(&self, text: &str, size: f32, weight: u16, letter_spacing: f32, max_width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut current = String::new();
        for word in text.split_whitespace() {
            let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
            if !current.is_empty() && self.width(&candidate, size, weight, letter_spacing) > max_width {
                lines.push(std::mem::take(&mut current));
                current = word.to_string();
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
        lines
    }
}
