#![windows_subsystem = "windows"]

mod guard;
mod platform;
mod sand;
mod scan;

use macroquad::prelude::*;
use sand::{Sand, HEIGHT, WIDTH};
use scan::{Item, Progress};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{atomic::Ordering, Arc};
use std::thread;

const HEADER: f32 = 84.0;
const FOOTER: f32 = 56.0;
const NAMED_PILES: usize = 12;
const STEPS_PER_SECOND: f32 = 180.0;
const MAX_STEPS_PER_FRAME: f32 = 6.0;
const HOLD_SECONDS: f32 = 1.5;

const NIGHT: Color = color(0x17, 0x15, 0x1f);
const PIT: Color = color(0x20, 0x1d, 0x2b);
const INK: Color = color(0xf4, 0xef, 0xe6);
const QUIET: Color = color(0x9d, 0x96, 0xa8);
const FLAME: Color = color(0xff, 0x7a, 0x2f);
const REST: Color = color(0x6f, 0x6a, 0x7c);
const PALETTE: [Color; NAMED_PILES] = [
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

const fn color(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

struct Pile {
    item: Item,
    color: Color,
    locked: Option<&'static str>,
}

struct Pit {
    piles: Vec<Pile>,
    sand: Sand,
    bytes: u64,
    due_steps: f32,
}

struct Hold {
    pile: usize,
    seconds: f32,
}

struct Burn {
    pile: usize,
    cell: (usize, usize),
    result: Receiver<Result<(), String>>,
}

enum Stage {
    Empty,
    Scanning(Receiver<std::io::Result<Vec<Item>>>),
    Pouring(Pit),
}

struct App {
    folder: Option<PathBuf>,
    progress: Arc<Progress>,
    stage: Stage,
    hold: Option<Hold>,
    burn: Option<Burn>,
    message: Option<(String, Color)>,
    font: Font,
    image: Image,
    texture: Texture2D,
}

impl App {
    fn new() -> Self {
        let image = Image::gen_image_color(WIDTH as u16, HEIGHT as u16, PIT);
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        App {
            folder: None,
            progress: Arc::default(),
            stage: Stage::Empty,
            hold: None,
            burn: None,
            message: None,
            font: load_ttf_font_from_bytes(include_bytes!("../assets/font.ttf")).unwrap(),
            image,
            texture,
        }
    }

    fn open(&mut self, folder: PathBuf) {
        let progress = Arc::new(Progress::default());
        let (send, receive) = channel();
        let (path, counter) = (folder.clone(), progress.clone());
        thread::spawn(move || send.send(scan::scan(&path, &counter)));
        self.folder = Some(folder);
        self.progress = progress;
        self.stage = Stage::Scanning(receive);
        self.hold = None;
        self.message = None;
    }

    fn update(&mut self) {
        if let Stage::Scanning(receive) = &self.stage {
            match receive.try_recv() {
                Ok(Ok(items)) => self.stage = Stage::Pouring(build_pit(items)),
                Ok(Err(error)) => {
                    self.stage = Stage::Empty;
                    self.message = Some((format!("Could not read that folder: {error}"), FLAME));
                }
                Err(_) => {}
            }
        }
        self.finish_burn();
        let Stage::Pouring(pit) = &mut self.stage else { return };
        pit.due_steps = (pit.due_steps + get_frame_time() * STEPS_PER_SECOND).min(MAX_STEPS_PER_FRAME);
        while pit.due_steps >= 1.0 {
            pit.sand.step();
            pit.due_steps -= 1.0;
        }
        self.track_hold();
    }

    fn track_hold(&mut self) {
        let Stage::Pouring(pit) = &self.stage else { return };
        let target = hovered(pit).filter(|_| is_mouse_button_down(MouseButton::Left) && self.burn.is_none());
        let Some((index, cell)) = target else {
            self.hold = None;
            return;
        };
        if is_mouse_button_pressed(MouseButton::Left) {
            self.message = pit.piles[index].locked.map(|reason| (reason.to_string(), FLAME));
            self.hold = Some(Hold { pile: index, seconds: 0.0 });
        }
        if pit.piles[index].locked.is_some() {
            self.hold = None;
        }
        let Some(hold) = self.hold.as_mut().filter(|hold| hold.pile == index) else {
            self.hold = None;
            return;
        };
        hold.seconds += get_frame_time().min(0.05);
        if hold.seconds < HOLD_SECONDS {
            return;
        }
        let item = &pit.piles[index].item;
        let (send, result) = channel();
        let path = item.path.clone();
        thread::spawn(move || send.send(trash::delete(path).map_err(reason)));
        self.message = Some((format!("Moving {} to the {}...", short(&item.name, 40), platform::BIN), INK));
        self.burn = Some(Burn { pile: index, cell, result });
        self.hold = None;
    }

    // The sand only burns once the file has really reached the bin.
    fn finish_burn(&mut self) {
        let Some(burn) = &self.burn else { return };
        let Ok(result) = burn.result.try_recv() else { return };
        if let Stage::Pouring(pit) = &mut self.stage {
            let item = &pit.piles[burn.pile].item;
            let name = short(&item.name, 40);
            self.message = Some(match result {
                Ok(()) => {
                    pit.sand.ignite(burn.pile, burn.cell.0, burn.cell.1);
                    pit.bytes -= item.bytes;
                    let size = readable(item.bytes);
                    (format!("{name} is in the {}. Empty the bin to get {size} back.", platform::BIN), INK)
                }
                Err(error) => (format!("{name} was not moved: {error}"), FLAME),
            });
        }
        self.burn = None;
    }

    fn draw(&mut self) {
        clear_background(NIGHT);
        self.draw_header();
        let area = pit_area();
        draw_rectangle(area.x, area.y, area.w, area.h, PIT);
        match &self.stage {
            Stage::Empty => self.centered("Choose a folder to pour it as sand"),
            Stage::Scanning(_) => {
                let files = self.progress.files.load(Ordering::Relaxed);
                self.centered(&format!("Counting... {files} files"));
            }
            Stage::Pouring(pit) if pit.piles.is_empty() => self.centered("This folder is empty"),
            Stage::Pouring(pit) => {
                paint(&mut self.image, pit);
                self.texture.update(&self.image);
                let params = DrawTextureParams { dest_size: Some(area.size()), ..Default::default() };
                draw_texture_ex(&self.texture, area.x, area.y, WHITE, params);
                self.draw_names(pit, area);
                self.draw_tag(pit);
            }
        }
    }

    fn draw_header(&self) {
        let folder = self.folder.as_ref().map_or("Disk sand".to_string(), |path| path.display().to_string());
        let room = ((button_area().x - 40.0) / self.width("m", 24)) as usize;
        self.text(&short_start(&folder, room), 20.0, 36.0, 24, INK);
        let (line, tint) = match (&self.message, &self.stage) {
            (Some((message, tint)), _) => (message.clone(), *tint),
            (None, Stage::Pouring(pit)) => (self.summary(pit), QUIET),
            _ => (String::new(), QUIET),
        };
        self.text(&short(&line, ((screen_width() - 40.0) / self.width("m", 16)) as usize), 20.0, 66.0, 16, tint);

        if cfg!(windows) {
            let button = button_area();
            let hot = button.contains(mouse_position().into());
            draw_rectangle(button.x, button.y, button.w, button.h, if hot { INK } else { PALETTE[0] });
            let label = "Choose folder";
            let x = button.x + (button.w - self.width(label, 16)) / 2.0;
            self.text(label, x, button.y + 22.0, 16, NIGHT);
        }
    }

    fn summary(&self, pit: &Pit) -> String {
        let mut line = format!("{}  -  hold the mouse on a pile to burn it", readable(pit.bytes));
        let unreadable = self.progress.unreadable.load(Ordering::Relaxed);
        if unreadable > 0 {
            line += &format!("  -  {unreadable} places could not be read");
        }
        line
    }

    fn draw_names(&self, pit: &Pit, area: Rect) {
        let letter = self.width("m", 14);
        for (pile, sand) in pit.piles.iter().zip(&pit.sand.piles) {
            let left = area.x + sand.left as f32 / WIDTH as f32 * area.w;
            let letters = (sand.width as f32 / WIDTH as f32 * area.w / letter) as usize;
            if letters < 7 || sand.burning() {
                continue;
            }
            let y = area.y + area.h;
            self.text(&short(&pile.item.name, letters - 1), left + 4.0, y + 22.0, 14, pile.color);
            self.text(&readable(pile.item.bytes), left + 4.0, y + 42.0, 14, QUIET);
        }
    }

    fn draw_tag(&self, pit: &Pit) {
        let Some((index, _)) = hovered(pit) else { return };
        let pile = &pit.piles[index];
        let label = format!("{}  {}", short(&pile.item.name, 48), readable(pile.item.bytes));
        let width = self.width(&label, 16) + 24.0;
        let (mouse_x, mouse_y) = mouse_position();
        let x = (mouse_x + 16.0).min(screen_width() - width - 8.0).max(8.0);
        let y = (mouse_y - 44.0).max(HEADER);
        draw_rectangle(x, y, width, 32.0, NIGHT);
        if let Some(hold) = &self.hold {
            draw_rectangle(x, y, width * (hold.seconds / HOLD_SECONDS).min(1.0), 32.0, FLAME);
        }
        draw_rectangle_lines(x, y, width, 32.0, 3.0, pile.color);
        self.text(&label, x + 12.0, y + 21.0, 16, INK);
    }

    fn centered(&self, line: &str) {
        self.text(line, (screen_width() - self.width(line, 24)) / 2.0, screen_height() / 2.0, 24, INK);
    }

    fn text(&self, line: &str, x: f32, y: f32, size: u16, color: Color) {
        let params = TextParams { font: Some(&self.font), font_size: size, color, ..Default::default() };
        draw_text_ex(line, x, y, params);
    }

    fn width(&self, line: &str, size: u16) -> f32 {
        measure_text(line, Some(&self.font), size, 1.0).width
    }
}

fn reason(error: trash::Error) -> String {
    match error {
        trash::Error::Os { description, .. } => {
            let text = description.trim_start_matches("windows error: ");
            text.rsplit_once(": ").map_or(text, |(_, last)| last).to_string()
        }
        other => other.to_string(),
    }
}

fn build_pit(items: Vec<Item>) -> Pit {
    let system = guard::system_folders();
    let home = guard::home();
    let bytes = items.iter().map(|item| item.bytes).sum();
    let mut items = items.into_iter().filter(|item| item.bytes > 0);

    let mut piles: Vec<Pile> = items
        .by_ref()
        .take(NAMED_PILES)
        .zip(PALETTE)
        .map(|(item, color)| {
            let locked = guard::is_protected(&item.path, &system, home.as_deref())
                .then_some("That one keeps your computer running, so it will not burn");
            Pile { item, color, locked }
        })
        .collect();

    let rest: Vec<Item> = items.collect();
    if !rest.is_empty() {
        let item = Item {
            name: format!("{} smaller things", rest.len()),
            path: PathBuf::new(),
            bytes: rest.iter().map(|item| item.bytes).sum(),
        };
        piles.push(Pile { item, color: REST, locked: Some("That is many small things together, so it will not burn") });
    }

    let sizes: Vec<u64> = piles.iter().map(|pile| pile.item.bytes).collect();
    Pit { sand: Sand::new(&sizes), piles, bytes, due_steps: 0.0 }
}

fn paint(image: &mut Image, pit: &Pit) {
    let cells = image.get_image_data_mut();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let tint = match pit.sand.pile_at(x, y) {
                None => PIT,
                Some(pile) => match pit.sand.fire_at(x, y) {
                    heat if heat > 0.0 => Color::new(1.0, 0.25 + heat * 0.65, heat * 0.35, 1.0),
                    _ => grain(pit.piles[pile].color, x, y),
                },
            };
            cells[y * WIDTH + x] = tint.into();
        }
    }
}

fn grain(color: Color, x: usize, y: usize) -> Color {
    let mixed = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    let noise = (mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D) >> 24;
    let shade = 0.84 + noise as f32 / 255.0 * 0.16;
    Color::new(color.r * shade, color.g * shade, color.b * shade, 1.0)
}

fn hovered(pit: &Pit) -> Option<(usize, (usize, usize))> {
    let area = pit_area();
    let mouse = Vec2::from(mouse_position());
    if !area.contains(mouse) {
        return None;
    }
    let x = ((mouse.x - area.x) / area.w * WIDTH as f32) as usize;
    let y = ((mouse.y - area.y) / area.h * HEIGHT as f32) as usize;
    let cell = (x.min(WIDTH - 1), y.min(HEIGHT - 1));
    pit.sand.pile_at(cell.0, cell.1).map(|pile| (pile, cell))
}

fn pit_area() -> Rect {
    let height = (screen_height() - HEADER - FOOTER).max(1.0);
    Rect::new(0.0, HEADER, screen_width(), height)
}

fn button_area() -> Rect {
    Rect::new(screen_width() - 170.0, 12.0, 150.0, 34.0)
}

fn readable(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 || size >= 100.0 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

fn short(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit.saturating_sub(2)).chain("..".chars()).collect()
}

fn short_start(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    "..".chars().chain(text.chars().skip(count + 2 - limit.max(2))).collect()
}

fn starting_folder() -> Option<PathBuf> {
    let given = std::env::args_os().nth(1).map(PathBuf::from);
    let folder = given.or_else(|| guard::home().map(|home| home.join("Downloads")))?;
    let folder = std::path::absolute(folder).ok()?;
    folder.is_dir().then_some(folder)
}

fn window() -> Conf {
    Conf {
        window_title: "Disk sand".to_string(),
        window_width: 1200,
        window_height: 740,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window)]
async fn main() {
    platform::refuse_dropped_files();
    let mut app = App::new();
    if let Some(folder) = starting_folder() {
        app.open(folder);
    }
    loop {
        let clicked = is_mouse_button_released(MouseButton::Left);
        if cfg!(windows) && clicked && app.burn.is_none() && button_area().contains(mouse_position().into()) {
            if let Some(folder) = platform::choose_folder() {
                app.open(folder);
            }
        }
        app.update();
        app.draw();
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn sizes_read_like_a_person_would_say_them() {
        assert_eq!(readable(512), "512 B");
        assert_eq!(readable(1536), "1.5 KB");
        assert_eq!(readable(250 * 1024 * 1024 * 1024), "250 GB");
    }

    #[test]
    fn the_leftover_pile_can_never_burn() {
        let items = (1..=20)
            .rev()
            .map(|n| Item { name: n.to_string(), path: Path::new("/x").join(n.to_string()), bytes: n * 1000 })
            .collect();
        let pit = build_pit(items);
        assert_eq!(pit.piles.len(), NAMED_PILES + 1);
        assert!(pit.piles[NAMED_PILES].locked.is_some());
        assert_eq!(pit.piles.iter().map(|pile| pile.item.bytes).sum::<u64>(), pit.bytes);
    }
}
