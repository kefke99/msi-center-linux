//! Verlichtingseffecten: rekent uit welke kleur elke zone op tijdstip `t` heeft.
//! Dezelfde functie voedt de koptelefoon én het voorbeeld op het scherm.

pub const LAMPS: usize = 6;
pub type Rgb = [u8; 3];
pub const RAZER_GREEN: Rgb = [0x44, 0xD6, 0x2C];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Effect {
    /// De koptelefoon regelt zijn verlichting zelf (zoals zonder deze app).
    Device,
    Static,
    Breathe,
    Spectrum,
    Wheel,
    Off,
}

const NAMES: [(Effect, &str); 6] = [
    (Effect::Device, "device"),
    (Effect::Static, "static"),
    (Effect::Breathe, "breathe"),
    (Effect::Spectrum, "spectrum"),
    (Effect::Wheel, "wheel"),
    (Effect::Off, "off"),
];

impl Effect {
    pub fn name(self) -> &'static str {
        NAMES.iter().find(|(e, _)| *e == self).map(|(_, n)| *n).unwrap_or("device")
    }
    pub fn parse(s: &str) -> Option<Self> {
        NAMES.iter().find(|(_, n)| *n == s).map(|(e, _)| *e)
    }
    pub fn animated(self) -> bool {
        matches!(self, Effect::Breathe | Effect::Spectrum | Effect::Wheel)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Light {
    pub effect: Effect,
    pub color: Rgb,
    pub brightness: u8,
}

impl Default for Light {
    fn default() -> Self {
        Light { effect: Effect::Device, color: RAZER_GREEN, brightness: 100 }
    }
}

impl Light {
    /// Formaat in het instellingenbestand: `static,#44D62C,100`
    pub fn parse(s: &str) -> Option<Self> {
        let mut p = s.split(',');
        let effect = Effect::parse(p.next()?)?;
        let hex = p.next()?.strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        let brightness = p.next()?.parse::<u8>().ok()?.min(100);
        Some(Light { effect, color: [(n >> 16) as u8, (n >> 8) as u8, n as u8], brightness })
    }

    pub fn to_text(self) -> String {
        let [r, g, b] = self.color;
        format!("{},#{r:02X}{g:02X}{b:02X},{}", self.effect.name(), self.brightness)
    }

    pub fn frame(&self, t: f32) -> [Rgb; LAMPS] {
        let level = self.brightness as f32 / 100.0;
        let mut out = [[0; 3]; LAMPS];
        for (i, lamp) in out.iter_mut().enumerate() {
            *lamp = match self.effect {
                Effect::Device | Effect::Off => [0; 3],
                Effect::Static => scale(self.color, level),
                // Eén ademhaling duurt 4 seconden.
                Effect::Breathe => {
                    scale(self.color, level * (1.0 - (t * std::f32::consts::FRAC_PI_2).cos()) / 2.0)
                }
                Effect::Spectrum => scale(hue(t / 8.0), level),
                Effect::Wheel => scale(hue(t / 8.0 + i as f32 / LAMPS as f32), level),
            };
        }
        out
    }
}

fn scale(c: Rgb, f: f32) -> Rgb {
    c.map(|v| (v as f32 * f).round().clamp(0.0, 255.0) as u8)
}

/// Kleur op de kleurencirkel; `h` telt door en 1.0 is een heel rondje.
fn hue(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + h).rem_euclid(6.0);
        ((1.0 - k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_roundtrip() {
        let l = Light { effect: Effect::Breathe, color: [1, 171, 255], brightness: 40 };
        assert_eq!(Light::parse(&l.to_text()), Some(l));
        assert_eq!(Light::parse("static,#zzzzzz,100"), None);
        assert_eq!(Light::parse("static,#44D62"), None);
    }

    #[test]
    fn frames() {
        let l = Light { effect: Effect::Static, color: [200, 100, 0], brightness: 50 };
        assert_eq!(l.frame(3.0), [[100, 50, 0]; 6]);
        assert_eq!(Light { effect: Effect::Off, ..l }.frame(1.0), [[0; 3]; 6]);
        let breathe = Light { effect: Effect::Breathe, ..l };
        assert_eq!(breathe.frame(0.0), [[0; 3]; 6]);
        assert_eq!(breathe.frame(2.0), [[100, 50, 0]; 6]);
        assert_eq!(hue(0.0), [255, 0, 0]);
        assert_eq!(hue(1.0 / 3.0), [0, 255, 0]);
        assert_eq!(hue(2.0 / 3.0), [0, 0, 255]);
    }
}
