use crate::sand::{Sand, Tool, HEIGHT, WIDTH};
use crate::tree::{Mix, AGES, KINDS};
use crate::ui::{color, PIT};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Colours {
    Piles,
    Kinds,
    Ages,
}

pub const REST: Color = color(0x6f, 0x6a, 0x7c);
pub const PALETTE: [Color; 12] = [
    color(0xf2, 0xc1, 0x4e),
    color(0x4f, 0xb0, 0xc6),
    color(0xe8, 0x6a, 0x5c),
    color(0x7c, 0xc4, 0x7f),
    color(0xb3, 0x8c, 0xe0),
    color(0xf0, 0x9a, 0xc0),
    color(0x5b, 0x86, 0xe5),
    color(0xd9, 0xe0, 0x6b),
    color(0xc8, 0x8a, 0x5a),
    color(0x58, 0xd0, 0xb0),
    color(0xf5, 0xe3, 0xc0),
    color(0xa9, 0x5c, 0x7e),
];
pub const KIND_COLOURS: [Color; KINDS] = [
    color(0xe8, 0x6a, 0x5c),
    color(0xf2, 0xc1, 0x4e),
    color(0xf0, 0x9a, 0xc0),
    color(0x5b, 0x86, 0xe5),
    color(0xb3, 0x8c, 0xe0),
    color(0x7c, 0xc4, 0x7f),
    color(0xf5, 0xe3, 0xc0),
    color(0x8a, 0x84, 0x99),
];
pub const AGE_COLOURS: [Color; AGES] =
    [color(0x7c, 0xe0, 0xa0), color(0xf2, 0xc1, 0x4e), color(0xd0, 0x7a, 0x4a), color(0x7d, 0x6a, 0x72)];

const SHADES: usize = 16;

pub struct Painter {
    shade: Vec<u8>,
    share: Vec<u8>,
    image: Image,
    pub texture: Texture2D,
}

impl Painter {
    pub fn new() -> Self {
        let image = Image::gen_image_color(WIDTH as u16, HEIGHT as u16, PIT);
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        let noise = |salt: u32| move |at: usize| {
            let mixed = (at as u32 ^ salt).wrapping_mul(0x9E37_79B1);
            ((mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D) >> 24) as u8
        };
        Painter {
            shade: (0..WIDTH * HEIGHT).map(noise(1)).map(|value| value / (256 / SHADES) as u8).collect(),
            share: (0..WIDTH * HEIGHT).map(noise(0x5bd1_e995)).collect(),
            image,
            texture,
        }
    }

    /// Keeps the picture as it is now, for the zoom when the view changes.
    pub fn copy(&self) -> Texture2D {
        let texture = Texture2D::from_image(&self.image);
        texture.set_filter(FilterMode::Nearest);
        texture
    }

    pub fn paint(&mut self, sand: &Sand, piles: &[(Color, Mix)], colours: Colours, time: f32) {
        let tables: Vec<Vec<[u8; 4]>> = piles.iter().map(|(color, mix)| table(*color, mix, colours)).collect();
        let acid: Vec<bool> =
            sand.piles.iter().map(|pile| pile.doom.is_some_and(|doom| doom.tool == Tool::Acid)).collect();
        let empty: [u8; 4] = PIT.into();
        let pixels = self.image.get_image_data_mut();
        for (at, &cell) in sand.cells().iter().enumerate() {
            pixels[at] = if cell == 0 {
                empty
            } else if sand.heat()[at] > 0 {
                let heat = sand.heat()[at] as f32 / 120.0;
                let tint = if acid[cell as usize - 1] {
                    Color::new(0.25 + heat * 0.5, 0.55 + heat * 0.42, 0.2 + heat * 0.25, 1.0)
                } else {
                    Color::new(1.0, 0.25 + heat * 0.62, heat * 0.35, 1.0)
                };
                tint.into()
            } else {
                tables[cell as usize - 1][self.share[at] as usize / 4 * SHADES + self.shade[at] as usize]
            };
        }
        self.paint_extras(sand, &tables, time);
        self.texture.update(&self.image);
    }

    fn paint_extras(&mut self, sand: &Sand, tables: &[Vec<[u8; 4]>], time: f32) {
        for pile in &sand.piles {
            let Some(doom) = pile.doom else { continue };
            match doom.tool {
                Tool::Hole => {
                    let size = (doom.age as f32 * 0.15).min(9.0);
                    self.disc(doom.x, doom.y, size + 3.0, color(0x8f, 0x63, 0xd8));
                    self.disc(doom.x, doom.y, size + 1.5, color(0xf0, 0x9a, 0xc0));
                    self.disc(doom.x, doom.y, size, color(0x05, 0x03, 0x0a));
                }
                Tool::Dynamite if doom.age < 110 => {
                    let blink = doom.age / 8 % 2 == 0;
                    for side in [-5.0, 0.0, 5.0] {
                        for part in 0..9 {
                            let tint = if part == 4 { color(0x4a, 0x1a, 0x18) } else { color(0xe0, 0x43, 0x2f) };
                            self.disc(doom.x + side, doom.y - 4.0 + part as f32, 1.8, tint);
                        }
                    }
                    let fuse = 10.0 * (1.0 - doom.age as f32 / 110.0);
                    for part in 0..fuse as usize {
                        self.disc(doom.x + part as f32 * 0.4, doom.y - 6.0 - part as f32, 0.6, WHITE);
                    }
                    let glow = if blink { color(0xff, 0xf0, 0xa0) } else { color(0xff, 0x8a, 0x2f) };
                    self.disc(doom.x + fuse * 0.4, doom.y - 7.0 - fuse, 2.2, glow);
                }
                _ => {}
            }
        }
        for grain in &sand.flying {
            let id = grain.pile as usize - 1;
            let tint = match sand.piles[id].doom.map(|doom| doom.tool) {
                Some(Tool::Acid) => color(0xa6, 0xf0, 0x6a).into(),
                Some(Tool::Fire) => color(0xff, 0xc0, 0x50).into(),
                Some(Tool::Dynamite) if grain.life % 3 == 0 => color(0xff, 0xa0, 0x40).into(),
                _ => tables[id][(grain.life as usize * 7 % 64) * SHADES + 12],
            };
            self.dot(grain.x, grain.y, tint);
        }
        for worm in &sand.worms {
            let count = worm.body.len();
            for (index, &(x, y)) in worm.body.iter().enumerate().rev().step_by(2) {
                let tail = 1.0 - index as f32 / count as f32;
                let ring = (index / 4) % 2 == 0;
                let tint = if ring { color(0xe8, 0xa0, 0x7a) } else { color(0xc9, 0x7c, 0x5c) };
                self.disc(x, y, worm.radius * (0.35 + 0.6 * tail.sqrt()), tint);
            }
            self.paint_face(&worm.body, worm.radius, time);
        }
    }

    fn paint_face(&mut self, body: &[(f32, f32)], radius: f32, time: f32) {
        let (x, y) = body[0];
        let (back_x, back_y) = body.get(4).copied().unwrap_or((x - 1.0, y));
        let length = (x - back_x).hypot(y - back_y).max(0.1);
        let (dx, dy) = ((x - back_x) / length, (y - back_y) / length);
        let bite = 0.35 + 0.25 * (time * 14.0).sin().abs();
        self.disc(x + dx * radius * 0.5, y + dy * radius * 0.5, radius * bite, color(0x5a, 0x1c, 0x24));
        for side in [-1.0, 1.0] {
            let (eye_x, eye_y) = (x - dy * radius * 0.5 * side - dx * radius * 0.2, y + dx * radius * 0.5 * side - dy * radius * 0.2);
            self.disc(eye_x, eye_y, (radius * 0.2).max(1.2), WHITE);
            self.disc(eye_x + dx * radius * 0.07, eye_y + dy * radius * 0.07, (radius * 0.1).max(0.7), BLACK);
        }
    }

    fn disc(&mut self, x: f32, y: f32, radius: f32, tint: Color) {
        let tint: [u8; 4] = tint.into();
        for py in (y - radius).floor() as i32..=(y + radius).ceil() as i32 {
            for px in (x - radius).floor() as i32..=(x + radius).ceil() as i32 {
                if (px as f32 - x).hypot(py as f32 - y) <= radius {
                    self.dot(px as f32, py as f32, tint);
                }
            }
        }
    }

    fn dot(&mut self, x: f32, y: f32, tint: [u8; 4]) {
        if x >= 0.0 && y >= 0.0 && x < WIDTH as f32 && y < HEIGHT as f32 {
            self.image.get_image_data_mut()[y as usize * WIDTH + x as usize] = tint;
        }
    }
}

// 64 slots split by share, with every slot in 16 shades.
fn table(color: Color, mix: &Mix, colours: Colours) -> Vec<[u8; 4]> {
    let slots: Vec<Color> = match colours {
        Colours::Piles => vec![color; 64],
        Colours::Kinds => split(&mix.kinds, &KIND_COLOURS),
        Colours::Ages => split(&mix.ages, &AGE_COLOURS),
    };
    let shade = |color: Color, step: usize| {
        let light = 0.84 + step as f32 / SHADES as f32 * 0.16;
        Color::new(color.r * light, color.g * light, color.b * light, 1.0).into()
    };
    slots.into_iter().flat_map(|color| (0..SHADES).map(move |step| shade(color, step))).collect()
}

fn split(amounts: &[u64], colours: &[Color]) -> Vec<Color> {
    let total = amounts.iter().map(|&amount| amount as f64).sum::<f64>().max(1.0);
    (0..64)
        .map(|slot| {
            let mut left = (slot as f64 + 0.5) / 64.0 * total;
            for (amount, color) in amounts.iter().zip(colours) {
                left -= *amount as f64;
                if left <= 0.0 {
                    return *color;
                }
            }
            REST
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_piles_are_coloured_by_share() {
        let slots = split(&[750, 0, 250, 0], &AGE_COLOURS);
        assert_eq!(slots.iter().filter(|&&slot| slot == AGE_COLOURS[0]).count(), 48);
        assert_eq!(slots.iter().filter(|&&slot| slot == AGE_COLOURS[2]).count(), 16);
        assert_eq!(split(&[0, 0, 0, 0], &AGE_COLOURS).len(), 64);
    }
}
