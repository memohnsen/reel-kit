//! Colours as 8-bit sRGB triples, serialised as `#rrggbb`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        Some(Rgb(v(0)?, v(2)?, v(4)?))
    }

    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(ch(self.0, other.0), ch(self.1, other.1), ch(self.2, other.2))
    }

    pub fn luma(&self) -> f32 {
        0.2126 * self.0 as f32 + 0.7152 * self.1 as f32 + 0.0722 * self.2 as f32
    }

    pub fn chroma(&self) -> u8 {
        let mx = self.0.max(self.1).max(self.2);
        let mn = self.0.min(self.1).min(self.2);
        mx - mn
    }

    pub fn max_channel(&self) -> u8 {
        self.0.max(self.1).max(self.2)
    }

    /// Hue in degrees (0..360). Neutral colours return 0.
    pub fn hue(&self) -> f32 {
        hue_of(self.0, self.1, self.2)
    }
}

pub fn hue_of(r: u8, g: u8, b: u8) -> f32 {
    let (r, g, b) = (r as f32, g as f32, b as f32);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    if d <= 0.0 {
        return 0.0;
    }
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h * 60.0
}

pub fn hue_distance(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("not a #rrggbb colour: {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        let c = Rgb::parse("#7ea6f5").unwrap();
        assert_eq!(c, Rgb(0x7e, 0xa6, 0xf5));
        assert_eq!(c.hex(), "#7ea6f5");
        assert!(Rgb::parse("7ea6f").is_none());
    }

    #[test]
    fn hues() {
        assert!((Rgb::parse("#7ea6f5").unwrap().hue() - 220.0).abs() < 2.0);
        assert!(hue_distance(Rgb::parse("#FA7275").unwrap().hue(), 359.0) < 3.0);
        assert!((Rgb::parse("#3cb776").unwrap().hue() - 148.0).abs() < 3.0);
    }
}
