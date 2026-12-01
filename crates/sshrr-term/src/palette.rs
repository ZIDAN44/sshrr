//! Terminal colours: the 16 ANSI colours, the 256-colour cube and the default fg/bg.

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Scale towards black, for faint (SGR 2) text.
    pub fn dim(self) -> Self {
        let f = |c: u8| (u16::from(c) * 2 / 3) as u8;
        Self::new(f(self.r), f(self.g), f(self.b))
    }
}

/// The colours a terminal draws with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection_bg: Rgb,
    pub selection_fg: Rgb,
    /// Black, red, green, yellow, blue, magenta, cyan, white, then the bright versions.
    pub ansi: [Rgb; 16],
}

impl Default for Palette {
    /// A dark palette tuned to sit on sshrr's navy theme.
    fn default() -> Self {
        Self {
            foreground: Rgb::new(0xd8, 0xdc, 0xe8),
            background: Rgb::new(0x1a, 0x1c, 0x28),
            cursor: Rgb::new(0x6e, 0xa8, 0xfe),
            selection_bg: Rgb::new(0x3a, 0x4a, 0x78),
            selection_fg: Rgb::new(0xff, 0xff, 0xff),
            ansi: [
                Rgb::new(0x2a, 0x2d, 0x3d),
                Rgb::new(0xf0, 0x6c, 0x75),
                Rgb::new(0x98, 0xd3, 0x79),
                Rgb::new(0xe5, 0xc0, 0x7b),
                Rgb::new(0x61, 0xaf, 0xef),
                Rgb::new(0xc6, 0x78, 0xdd),
                Rgb::new(0x56, 0xb6, 0xc2),
                Rgb::new(0xc8, 0xcc, 0xd4),
                Rgb::new(0x5c, 0x63, 0x70),
                Rgb::new(0xff, 0x86, 0x8e),
                Rgb::new(0xb5, 0xe8, 0x90),
                Rgb::new(0xff, 0xd6, 0x8f),
                Rgb::new(0x82, 0xc4, 0xff),
                Rgb::new(0xdd, 0x95, 0xf0),
                Rgb::new(0x74, 0xd0, 0xdc),
                Rgb::new(0xff, 0xff, 0xff),
            ],
        }
    }
}

impl Palette {
    /// Colour `index` of the 256-colour table: 16 ANSI colours, a 6x6x6 cube, 24 greys.
    pub fn indexed(&self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let i = index - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb::new(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            232..=255 => {
                let v = 8 + (index - 232) * 10;
                Rgb::new(v, v, v)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_256_colour_table_runs_from_dark_to_light_in_each_ramp() {
        let p = Palette::default();
        assert!(p.indexed(16).r < p.indexed(196).r, "cube red ramp increases");
        assert!(p.indexed(232).r < p.indexed(255).r, "grey ramp increases");
        assert_eq!(p.indexed(3), p.ansi[3]);
    }
}
