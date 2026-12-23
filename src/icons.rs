use macroquad::prelude::*;

const SIZE: usize = 12;

macro_rules! icons {
    ($($name:ident: $rows:expr),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum Icon { $($name),* }
        const DRAWINGS: &[[&str; SIZE]] = &[$($rows),*];
    };
}

icons! {
    Fire: [
        ".....r......", ".....rr.....", "....rrr..r..", "...rroor.r..", "..rroooorr..", ".rrooyooorr.",
        ".rooyyyooor.", ".rooyyyyoor.", ".rooywwyoor.", ".rroywwyorr.", "..rroyyorr..", "...rrrrrr...",
    ],
    Acid: [
        "....wwww....", ".....ww.....", ".....ww.....", "....w..w....", "....w..w....", "...w....w...",
        "...wg.ggw...", "..wggggggw..", "..wglggggw..", ".wggggglggw.", ".wggglggggw.", "..wwwwwwww..",
    ],
    Dynamite: [
        "........y...", ".......yoy..", "......w.y...", ".....w......", "...rwrrr....", "...rrrrr....",
        "...ddddd....", "...rrrrr....", "...rprrr....", "...ddddd....", "...rrrrr....", "...rrrrr....",
    ],
    Hole: [
        "............", "...vvvvv....", "..vppppvv...", ".vpp...ppv..", ".vp.....pvv.", "vvp.kkk.ppv.",
        "vpp.kkk.pvv.", ".vvp...ppv..", "..vpp.ppv...", "...vvvvv....", ".....vv.....", "............",
    ],
    Worm: [
        "............", "...ssss.....", "..ssssss....", ".skssssss...", ".ssss.sss...", "dddd...ss...",
        "ddd....ss.s.", "ssss..sss.ss", ".sss..ss..ss", "......sss.ss", "......ssssss", ".......ssss.",
    ],
    Undo: [
        "............", "....w.......", "...ww.......", "..wwwwww....", ".wwwwwwww...", "..wwwwwwww..",
        "...ww...www.", "....w....ww.", ".........ww.", "........www.", "...wwwwww...", "............",
    ],
    Shake: [
        "............", ".w..wwww..w.", "w...w..w...w", "w.w.w..w.w.w", "w.w.w..w.w.w", "w.w.w..w.w.w",
        "w.w.w..w.w.w", "w.w.w..w.w.w", "w.w.wyyw.w.w", "w...wyyw...w", ".w..wwww..w.", "............",
    ],
    Colours: [
        "............", "...wwwwww...", "..wwwwwwww..", ".wwrrwwggww.", ".wwrrwwggww.", ".wwwwwwwwww.",
        ".wyywwwwwww.", ".wyywwbbwww.", ".wwwwwbbw...", "..wwwwwww...", "...wwwww....", "............",
    ],
    Eye: [
        "............", "............", "....wwww....", "..wwwwwwww..", ".www.kk.www.", "www.kkkk.www",
        ".ww.kkkk.ww.", "..ww.kk.ww..", "....wwww....", "............", "............", "............",
    ],
    EyeShut: [
        "............", "............", "............", "............", ".w........w.", "www......www",
        ".wwww..wwww.", "..wwwwwwww..", ".w..wwww..w.", "....w..w....", "............", "............",
    ],
    Camera: [
        "............", "....wwww....", "....wwww....", ".wwwwwwwwww.", ".wwwwwwwwyw.", ".www.bb.www.",
        ".ww.bbbb.ww.", ".ww.bbbb.ww.", ".www.bb.www.", ".wwwwwwwwww.", "............", "............",
    ],
    Sound: [
        "............", ".....w...w..", "....ww....w.", "...www..w.w.", ".wwwww...w.w", ".wwwww...w.w",
        ".wwwww...w.w", "...www..w.w.", "....ww....w.", ".....w...w..", "............", "............",
    ],
    Muted: [
        "............", ".....w......", "....ww......", "...www.r..r.", ".wwwww.rrrr.", ".wwwww..rr..",
        ".wwwww.rrrr.", "...www.r..r.", "....ww......", ".....w......", "............", "............",
    ],
    Help: [
        "............", "...wwwww....", "..ww...ww...", "..ww...ww...", ".......ww...", "......ww....",
        ".....ww.....", ".....ww.....", "............", ".....ww.....", ".....ww.....", "............",
    ],
    Bin: [
        "............", "....www.....", ".wwwwwwwww..", "............", "..wwwwwww...", "..w.w.w.w...",
        "..w.w.w.w...", "..w.w.w.w...", "..w.w.w.w...", "..w.w.w.w...", "..wwwwwww...", "............",
    ],
    Back: [
        "............", ".....w......", "....ww......", "...www......", "..wwwwwwww..", ".wwwwwwwww..",
        "..wwwwwwww..", "...www......", "....ww......", ".....w......", "............", "............",
    ],
    Folder: [
        "............", "............", ".wwww.......", ".wwwwwwwww..", ".wwwwwwwww..", ".wyyyyyyyyy.",
        ".wyyyyyyyyy.", ".wyyyyyyyy..", ".wyyyyyyyy..", ".wwwwwwwww..", "............", "............",
    ],
}

pub struct Icons(Vec<Texture2D>);

impl Icons {
    pub fn load() -> Self {
        Icons(DRAWINGS.iter().map(|rows| Texture2D::from_image(&draw(rows))).inspect(|t| t.set_filter(FilterMode::Nearest)).collect())
    }

    pub fn draw(&self, icon: Icon, x: f32, y: f32, size: f32, tint: Color) {
        let params = DrawTextureParams { dest_size: Some(vec2(size, size)), ..Default::default() };
        draw_texture_ex(&self.0[icon as usize], x, y, tint, params);
    }
}

fn draw(rows: &[&str; SIZE]) -> Image {
    let mut image = Image::gen_image_color(SIZE as u16, SIZE as u16, BLANK);
    for (y, row) in rows.iter().enumerate() {
        for (x, letter) in row.chars().enumerate() {
            let hex = match letter {
                'r' => 0xe0432f,
                'o' => 0xff8a2f,
                'y' => 0xffd35c,
                'w' => 0xf4efe6,
                'g' => 0x59c24a,
                'l' => 0xc8f59a,
                'd' => 0x8a2c26,
                'p' => 0xf09ac0,
                'v' => 0x8f63d8,
                'k' => 0x2a2338,
                's' => 0xe8a07a,
                'b' => 0x5b86e5,
                _ => continue,
            };
            image.set_pixel(x as u32, y as u32, Color::from_hex(hex));
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_full_square() {
        for rows in DRAWINGS {
            assert!(rows.iter().all(|row| row.len() == SIZE), "{rows:?}");
        }
    }
}
