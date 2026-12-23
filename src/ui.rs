use macroquad::prelude::*;
use std::cell::OnceCell;

pub const NIGHT: Color = color(0x17, 0x15, 0x1f);
pub const PIT: Color = color(0x20, 0x1d, 0x2b);
pub const PANEL: Color = color(0x2e, 0x2a, 0x3d);
pub const PANEL_HOT: Color = color(0x44, 0x3e, 0x58);
pub const INK: Color = color(0xf4, 0xef, 0xe6);
pub const QUIET: Color = color(0xa9, 0xa2, 0xb5);
pub const FLAME: Color = color(0xff, 0x8a, 0x3f);
pub const SAND: Color = color(0xf2, 0xc1, 0x4e);

const MAIN_FONT: &[u8] = include_bytes!("../assets/font.ttf");
const OTHER_FONTS: [&str; 8] = [
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "C:\\Windows\\Fonts\\seguisym.ttf",
    "C:\\Windows\\Fonts\\msyh.ttc",
    "C:\\Windows\\Fonts\\YuGothM.ttc",
    "C:\\Windows\\Fonts\\malgun.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
];

pub const fn color(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

struct Face {
    font: OnceCell<Option<Font>>,
    bytes: Vec<u8>,
}

impl Face {
    fn covers(&self, letter: char) -> bool {
        ttf_parser::Face::parse(&self.bytes, 0).is_ok_and(|face| face.glyph_index(letter).is_some())
    }

    // Reading a big font takes a moment, so it only happens once a name needs it.
    fn font(&self) -> Option<&Font> {
        self.font.get_or_init(|| load_ttf_font_from_bytes(&self.bytes).ok()).as_ref()
    }
}

/// The game font, plus the computer's own fonts for names it has no letters for.
pub struct Fonts {
    main: Face,
    others: OnceCell<Vec<Face>>,
}

impl Fonts {
    pub fn load() -> Self {
        Fonts { main: Face { font: OnceCell::new(), bytes: MAIN_FONT.to_vec() }, others: OnceCell::new() }
    }

    fn with<T>(&self, line: &str, work: impl FnOnce(&str, Option<&Font>) -> T) -> T {
        if line.is_ascii() || line.chars().all(|letter| self.main.covers(letter)) {
            return work(line, self.main.font());
        }
        let others = self.others.get_or_init(|| {
            let files = OTHER_FONTS.iter().filter_map(|path| std::fs::read(path).ok());
            files.map(|bytes| Face { font: OnceCell::new(), bytes }).collect()
        });
        let covered = |face: &Face| line.chars().filter(|&letter| face.covers(letter)).count();
        let best = others.iter().fold(&self.main, |best, face| if covered(face) > covered(best) { face } else { best });
        let best = if best.font().is_some() { best } else { &self.main };
        let line: String = line.chars().map(|letter| if best.covers(letter) { letter } else { '?' }).collect();
        work(&line, best.font())
    }

    pub fn width(&self, line: &str, size: u16) -> f32 {
        self.with(line, |line, font| measure_text(line, font, size, 1.0).width)
    }

    pub fn text(&self, line: &str, x: f32, y: f32, size: u16, color: Color) {
        self.with(line, |line, font| {
            draw_text_ex(line, x, y, TextParams { font, font_size: size, color, ..Default::default() });
        });
    }

    pub fn centered(&self, line: &str, x: f32, y: f32, size: u16, color: Color) {
        self.text(line, x - self.width(line, size) / 2.0, y, size, color);
    }

    /// Cuts the end off a line until it fits.
    pub fn fit(&self, line: &str, size: u16, room: f32) -> String {
        if self.width(line, size) <= room {
            return line.to_string();
        }
        let mut letters: Vec<char> = line.chars().collect();
        while !letters.is_empty() {
            letters.pop();
            let shorter = letters.iter().collect::<String>() + "..";
            if self.width(&shorter, size) <= room {
                return shorter;
            }
        }
        String::new()
    }

    /// Cuts the start off, because the end of a path matters most.
    pub fn fit_end(&self, line: &str, size: u16, room: f32) -> String {
        let mut start = line;
        while !start.is_empty() {
            let shown = if start.len() == line.len() { line.to_string() } else { format!("..{start}") };
            if self.width(&shown, size) <= room {
                return shown;
            }
            start = start.char_indices().nth(1).map_or("", |(at, _)| &start[at..]);
        }
        String::new()
    }

    pub fn lines(&self, text: &str, size: u16, room: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in text.split(' ') {
            let last = lines.last_mut().unwrap();
            let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
            if self.width(&longer, size) <= room || last.is_empty() {
                *last = longer;
            } else {
                lines.push(word.to_string());
            }
        }
        lines.iter().map(|line| self.fit(line, size, room)).collect()
    }
}

/// A box with the corners notched out, to match the grains.
pub fn panel(area: Rect, color: Color) {
    const NOTCH: f32 = 4.0;
    draw_rectangle(area.x + NOTCH, area.y, area.w - NOTCH * 2.0, area.h, color);
    draw_rectangle(area.x, area.y + NOTCH, NOTCH, area.h - NOTCH * 2.0, color);
    draw_rectangle(area.x + area.w - NOTCH, area.y + NOTCH, NOTCH, area.h - NOTCH * 2.0, color);
}

pub fn readable(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 999.5 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 || size >= 99.95 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

pub fn files(count: u64) -> String {
    if count == 1 {
        "1 file".to_string()
    } else {
        format!("{} files", grouped(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_like_a_person_would_say_them() {
        assert_eq!(readable(512), "512 B");
        assert_eq!(readable(1000), "1.0 KB");
        assert_eq!(readable(1536), "1.5 KB");
        assert_eq!(readable(250 * 1024 * 1024 * 1024), "250 GB");
        assert_eq!(readable(u64::MAX), "16777216 TB");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(grouped(999), "999");
        assert_eq!(files(1), "1 file");
    }
}
