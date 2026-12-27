//! Colours and pictures as plain data, so nothing below `ui` needs a toolkit.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const WHITE: Self = Self(255, 255, 255);

    /// Reads `#rrggbb`.
    pub fn from_hex(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let n = u32::from_str_radix(digits, 16).ok()?;
        Some(Self((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }

    pub fn channels(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    /// This colour moved `share` of the way towards another.
    pub fn mix(self, other: Self, share: f32) -> Self {
        let c = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share.clamp(0.0, 1.0)).round() as u8;
        Self(c(self.0, other.0), c(self.1, other.1), c(self.2, other.2))
    }

    /// How far apart two colours are in brightness, from 1 to 21, as WCAG
    /// measures it. Text needs about 4.5.
    pub fn contrast(self, other: Self) -> f32 {
        let light = |c: Self| {
            let [r, g, b] = c.channels().map(|v| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (light(self), light(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Near-black or near-white, whichever reads better on this colour.
    pub fn readable(self) -> Self {
        let (dark, light) = (Self(0x18, 0x18, 0x1b), Self(0xf4, 0xf4, 0xf5));
        if self.contrast(dark) >= self.contrast(light) { dark } else { light }
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Self::from_hex(&s).ok_or_else(|| serde::de::Error::custom(format!("{s} is not a #rrggbb colour")))
    }
}

/// Opaque pixels, four bytes each: red, green, blue, 255.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn pixel(&self, x: u32, y: u32) -> Rgb {
        let i = (y * self.width + x) as usize * 4;
        Rgb(self.rgba[i], self.rgba[i + 1], self.rgba[i + 2])
    }
}
