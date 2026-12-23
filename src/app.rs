use crate::bin::{self, Outcome, Seen};
use crate::guard::{self, Guard};
use crate::icons::{Icon, Icons};
use crate::paint::{Colours, Painter, AGE_COLOURS, KIND_COLOURS, PALETTE, REST};
use crate::platform;
use crate::sand::{Sand, Tool, HEIGHT, TOOLS, WIDTH};
use crate::settings::{self, Settings, BADGES};
use crate::sound::{Loop, Once, Sounds};
use crate::tree::{self, Mix, Node, Progress, Route, AGE_NAMES, KIND_NAMES};
use crate::ui::*;
use crate::view::{entries, full_path, Entry, Kind, View};
use macroquad::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;

const HEADER: f32 = 72.0;
const FOOTER: f32 = 128.0;
const TOOLBAR: f32 = 76.0;
const BUTTON: f32 = 52.0;
const STEPS_PER_SECOND: f32 = 180.0;
const MAX_STEPS_PER_FRAME: f32 = 6.0;
const HOLD_SECONDS: f32 = 1.2;
const DOUBLE_CLICK: f64 = 0.4;
const ZOOM_SECONDS: f32 = 0.35;
const TOAST_SECONDS: f32 = 6.0;
const ASK_BYTES: u64 = 1 << 30;
const ASK_FILES: u64 = 200;
const DRAG_PIXELS: f32 = 6.0;

struct Pit {
    id: u32,
    entries: Vec<Entry>,
    sand: Sand,
    due_steps: f32,
}

struct Hold {
    pile: usize,
    seconds: f32,
}

struct Ask {
    pile: usize,
    cell: (usize, usize),
    tool: Tool,
}

enum Task {
    Destroy { pit: u32, pile: usize, cell: (usize, usize), tool: Tool, route: Route },
    Undo(Gone),
}

struct Job {
    task: Task,
    outcome: Outcome,
}

/// Something in the bin that undo can bring back.
struct Gone {
    root: PathBuf,
    route: Route,
    node: Node,
    pit: u32,
    pile: usize,
}

struct Toast {
    text: String,
    tint: Color,
    seconds: f32,
}

struct Menu {
    pile: usize,
    x: f32,
    y: f32,
}

struct Zoom {
    picture: Texture2D,
    spot: Vec2,
    inwards: bool,
    seconds: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Back,
    ChooseFolder,
    Show(Tab),
    Pick(Tool),
    Undo,
    Shake,
    Colours,
    Names,
    Picture,
    Mute,
    Bin,
    Help,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Folder,
    Biggest,
    Junk,
}

struct Button {
    area: Rect,
    action: Action,
    tip: &'static str,
}

pub struct App {
    fonts: Fonts,
    icons: Icons,
    sounds: Option<Sounds>,
    painter: Painter,
    settings: Settings,
    guard: Guard,
    root: Option<PathBuf>,
    progress: Arc<Progress>,
    scanning: Option<Receiver<std::io::Result<Node>>>,
    waiting: Sand,
    tree: Option<Node>,
    free: Option<u64>,
    view: View,
    history: Vec<View>,
    pit: Option<Pit>,
    next_pit: u32,
    tool: Option<Tool>,
    colours: Colours,
    names_hidden: bool,
    hold: Option<Hold>,
    ask: Option<Ask>,
    job: Option<Job>,
    undo: Vec<Gone>,
    menu: Option<Menu>,
    help: bool,
    toast: Option<Toast>,
    badge: Option<(usize, f32)>,
    zoom: Option<Zoom>,
    last_click: Option<(f64, usize)>,
    right_from: Option<Vec2>,
    pushing: bool,
    mouse: Vec2,
    window_at: Option<(u32, u32)>,
    shakes: u32,
    booms: u32,
    spotless: bool,
    take_picture: bool,
    quiet_seconds: f32,
}

fn top_view() -> View {
    View { kind: Kind::Folder(Vec::new()), skip: 0 }
}

impl App {
    pub async fn new() -> Self {
        let settings = Settings::load();
        App {
            fonts: Fonts::load(),
            icons: Icons::load(),
            sounds: Sounds::load().await,
            painter: Painter::new(),
            help: !settings.seen_help,
            settings,
            guard: Guard::new(),
            root: None,
            progress: Arc::default(),
            scanning: None,
            waiting: Sand::new(&[3, 5, 4, 6, 2, 4]),
            tree: None,
            free: None,
            view: top_view(),
            history: Vec::new(),
            pit: None,
            next_pit: 1,
            tool: None,
            colours: Colours::Piles,
            names_hidden: false,
            hold: None,
            ask: None,
            job: None,
            undo: Vec::new(),
            menu: None,
            toast: None,
            badge: None,
            zoom: None,
            last_click: None,
            right_from: None,
            pushing: false,
            mouse: Vec2::ZERO,
            window_at: None,
            shakes: 0,
            booms: 0,
            spotless: false,
            take_picture: false,
            quiet_seconds: 0.0,
        }
    }

    pub fn open(&mut self, folder: PathBuf) {
        if self.job.is_some() {
            return self.say("One moment, I'm still moving something", FLAME);
        }
        self.progress.cancelled.store(true, Ordering::Relaxed);
        let progress = Arc::new(Progress::default());
        let (send, receive) = channel();
        let (path, counter) = (folder.clone(), progress.clone());
        thread::spawn(move || send.send(tree::scan(&path, &counter)));
        self.free = platform::free_space(&folder);
        self.root = Some(folder);
        self.progress = progress;
        self.scanning = Some(receive);
        self.waiting = Sand::new(&[3, 5, 4, 6, 2, 4]);
        self.tree = None;
        self.pit = None;
        self.view = top_view();
        self.history.clear();
        self.tool = None;
        self.close_popups();
    }

    fn close_popups(&mut self) {
        self.hold = None;
        self.ask = None;
        self.menu = None;
        self.last_click = None;
    }

    pub fn update(&mut self) {
        let time = get_frame_time().min(0.1);
        self.read_scan();
        self.read_job();
        self.read_input(time);
        self.follow_window();
        self.run_sand(time);
        self.leave_empty_pit();
        self.play_sounds();
        if let Some(toast) = &mut self.toast {
            toast.seconds -= time;
        }
        self.toast.take_if(|toast| toast.seconds <= 0.0);
        if let Some((_, seconds)) = &mut self.badge {
            *seconds -= time;
        }
        self.badge.take_if(|(_, seconds)| *seconds <= 0.0);
        if let Some(zoom) = &mut self.zoom {
            zoom.seconds += time;
        }
        self.zoom.take_if(|zoom| zoom.seconds >= ZOOM_SECONDS);
        self.rest(time);
    }

    // Nothing moves and nobody touches it, so let the computer rest.
    fn rest(&mut self, time: f32) {
        let mouse = Vec2::from(mouse_position());
        let active = mouse != self.mouse
            || is_mouse_button_down(MouseButton::Left)
            || is_mouse_button_down(MouseButton::Right)
            || self.scanning.is_some()
            || self.job.is_some()
            || self.toast.is_some()
            || self.badge.is_some()
            || self.pit.as_ref().is_some_and(|pit| pit.sand.busy());
        self.mouse = mouse;
        self.quiet_seconds = if active { 0.0 } else { self.quiet_seconds + time };
        if self.quiet_seconds > 1.5 {
            thread::sleep(std::time::Duration::from_millis(45));
        }
    }

    fn read_scan(&mut self) {
        let Some(result) = self.scanning.as_ref().map(Receiver::try_recv) else { return };
        match result {
            Err(TryRecvError::Empty) => return,
            Ok(Ok(tree)) => {
                self.tree = Some(tree);
                self.pour();
            }
            Ok(Err(error)) => {
                self.root = None;
                self.say(&format!("I can't read that folder: {error}"), FLAME);
            }
            Err(TryRecvError::Disconnected) => {
                self.root = None;
                self.say("Something went wrong while counting that folder", FLAME);
            }
        }
        self.scanning = None;
    }

    fn pour(&mut self) {
        let (Some(tree), Some(root)) = (&self.tree, &self.root) else { return };
        let entries = entries(tree, root, &self.view, &self.guard);
        let sizes: Vec<u64> = entries.iter().map(|entry| entry.bytes).collect();
        self.pit = Some(Pit { id: self.next_pit, entries, sand: Sand::new(&sizes), due_steps: 0.0 });
        self.next_pit += 1;
        self.booms = 0;
        self.spotless = false;
        self.close_popups();
    }

    fn go_to(&mut self, view: View, spot: Option<Vec2>) {
        if self.job.is_some() || self.tree.is_none() {
            return;
        }
        let area = self.pit_area();
        let spot = spot.unwrap_or(area.center());
        self.zoom = Some(Zoom { picture: self.painter.copy(), spot, inwards: true, seconds: 0.0 });
        let before = std::mem::replace(&mut self.view, view);
        self.history.push(before);
        self.pour();
        if let Kind::Folder(route) = &self.view.kind {
            if route.len() >= 5 {
                self.earn(settings::DEEP);
            }
        }
    }

    fn go_back(&mut self) {
        if self.job.is_some() {
            return;
        }
        if let Some(view) = self.history.pop() {
            let spot = self.pit_area().center();
            self.zoom = Some(Zoom { picture: self.painter.copy(), spot, inwards: false, seconds: 0.0 });
            self.view = view;
            self.pour();
        }
    }

    fn look_inside(&mut self, pile: usize) {
        let Some(pit) = &self.pit else { return };
        let entry = &pit.entries[pile];
        let sand = &pit.sand.piles[pile];
        if sand.doom.is_some() || sand.gone {
            return;
        }
        let spot = Some(vec2(self.mouse.x, self.mouse.y));
        match &entry.route {
            Some(route) if entry.is_folder => {
                let view = View { kind: Kind::Folder(route.clone()), skip: 0 };
                self.go_to(view, spot);
                self.play(Once::Click);
            }
            Some(_) => self.say("That's a single file. Right-click it to see it in its folder", INK),
            None if entry.opens_more => {
                let view = View { kind: self.view.kind.clone(), skip: self.view.skip + crate::view::PILES };
                self.go_to(view, spot);
                self.play(Once::Click);
            }
            None => self.say(entry.locked.unwrap_or_default(), INK),
        }
    }

    fn read_input(&mut self, time: f32) {
        if let Some(folder) = platform::dropped() {
            let folder = if folder.is_dir() { Some(folder) } else { folder.parent().map(PathBuf::from) };
            if let Some(folder) = folder {
                self.open(folder);
            }
        }
        let mouse = Vec2::from(mouse_position());
        let clicked = is_mouse_button_pressed(MouseButton::Left);
        if self.help {
            if clicked || is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::F1) || is_key_pressed(KeyCode::Enter) {
                self.help = false;
                self.settings.seen_help = true;
                self.settings.save();
            }
            return;
        }
        if self.ask.is_some() {
            return self.answer(mouse, clicked);
        }
        if self.menu.is_some() {
            return self.use_menu(mouse, clicked);
        }
        self.read_keys();
        if clicked {
            if let Some(action) = self.buttons().iter().find(|button| button.area.contains(mouse)).map(|button| button.action) {
                self.hold = None;
                return self.act(action);
            }
        }
        self.read_right_button(mouse);
        self.track_hold(clicked, time);
    }

    fn read_keys(&mut self) {
        // A quick tap can press and release Control within one frame, so being down isn't enough.
        let control = [KeyCode::LeftControl, KeyCode::RightControl]
            .into_iter()
            .any(|key| is_key_down(key) || is_key_pressed(key) || is_key_released(key));
        let keys = [
            (KeyCode::Key1, Action::Pick(Tool::Fire)),
            (KeyCode::Key2, Action::Pick(Tool::Acid)),
            (KeyCode::Key3, Action::Pick(Tool::Dynamite)),
            (KeyCode::Key4, Action::Pick(Tool::Hole)),
            (KeyCode::Key5, Action::Pick(Tool::Worm)),
            (KeyCode::Backspace, Action::Back),
            (KeyCode::O, Action::ChooseFolder),
            (KeyCode::Space, Action::Shake),
            (KeyCode::C, Action::Colours),
            (KeyCode::H, Action::Names),
            (KeyCode::P, Action::Picture),
            (KeyCode::M, Action::Mute),
            (KeyCode::B, Action::Bin),
            (KeyCode::F1, Action::Help),
        ];
        if control {
            if is_key_pressed(KeyCode::Z) {
                self.act(Action::Undo);
            }
            return;
        }
        if let Some((_, action)) = keys.into_iter().find(|(key, _)| is_key_pressed(*key)) {
            self.act(action);
        }
        if is_key_pressed(KeyCode::Tab) {
            let next = match self.tab() {
                Tab::Folder => Tab::Biggest,
                Tab::Biggest => Tab::Junk,
                Tab::Junk => Tab::Folder,
            };
            self.act(Action::Show(next));
        }
        if is_key_pressed(KeyCode::Escape) {
            self.tool = None;
            self.hold = None;
        }
        if is_key_pressed(KeyCode::F5) {
            if let Some(root) = self.root.clone() {
                self.open(root);
            }
        }
    }

    fn act(&mut self, action: Action) {
        self.play(Once::Click);
        match action {
            Action::Back => self.go_back(),
            Action::ChooseFolder => {
                if let Some(folder) = platform::choose_folder(self.root.as_deref()) {
                    self.open(folder);
                }
            }
            Action::Show(tab) => {
                let kind = match tab {
                    Tab::Folder => Kind::Folder(Vec::new()),
                    Tab::Biggest => Kind::Biggest,
                    Tab::Junk => Kind::Junk,
                };
                self.go_to(View { kind, skip: 0 }, None);
                self.history.clear();
            }
            Action::Pick(tool) => {
                self.tool = if self.tool == Some(tool) { None } else { Some(tool) };
                self.hold = None;
            }
            Action::Undo => self.start_undo(),
            Action::Shake => {
                self.shakes += 1;
                if self.shakes == 10 {
                    self.earn(settings::QUAKE);
                }
                if let Some(pit) = &mut self.pit {
                    let side = if self.shakes.is_multiple_of(2) { 3.0 } else { -3.0 };
                    pit.sand.shake(side, 5.0);
                }
            }
            Action::Colours => {
                self.colours = match self.colours {
                    Colours::Piles => Colours::Kinds,
                    Colours::Kinds => Colours::Ages,
                    Colours::Ages => Colours::Piles,
                }
            }
            Action::Names => self.names_hidden = !self.names_hidden,
            Action::Picture => self.take_picture = true,
            Action::Mute => {
                self.settings.muted = !self.settings.muted;
                self.settings.save();
            }
            Action::Bin => platform::open_bin(),
            Action::Help => self.help = true,
        }
    }

    fn read_right_button(&mut self, mouse: Vec2) {
        if is_mouse_button_pressed(MouseButton::Right) && self.pit_area().contains(mouse) {
            self.right_from = Some(mouse);
            self.pushing = false;
        }
        let Some(from) = self.right_from else { return };
        if is_mouse_button_down(MouseButton::Right) {
            self.pushing |= (mouse - from).length() > DRAG_PIXELS;
            let area = self.pit_area();
            let scale = WIDTH as f32 / area.w;
            let (moved, place) = ((mouse - self.mouse) * scale, (mouse - area.point()) * scale);
            if let Some(pit) = self.pit.as_mut().filter(|_| self.pushing && moved.length() > 0.1) {
                pit.sand.push(place.x, place.y, moved.x.clamp(-12.0, 12.0), moved.y.clamp(-12.0, 12.0));
            }
            return;
        }
        self.right_from = None;
        if !self.pushing {
            let pile = self.hovered().map(|(pile, _)| pile);
            self.menu = pile
                .filter(|&pile| self.pit.as_ref().is_some_and(|pit| pit.entries[pile].route.is_some()))
                .map(|pile| Menu { pile, x: mouse.x, y: mouse.y });
        }
    }

    fn track_hold(&mut self, clicked: bool, time: f32) {
        let target = self.hovered().filter(|_| is_mouse_button_down(MouseButton::Left));
        let Some((pile, cell)) = target else {
            self.hold = None;
            return;
        };
        if clicked {
            let now = get_time();
            let twice = self.last_click.is_some_and(|(at, before)| before == pile && now - at < DOUBLE_CLICK);
            self.last_click = Some((now, pile));
            if twice {
                self.last_click = None;
                return self.look_inside(pile);
            }
            self.hold = Some(Hold { pile, seconds: 0.0 });
        }
        // The press must have started on this same pile, so sliding sand can't put another one under the mouse.
        let Some(hold) = self.hold.as_mut().filter(|hold| hold.pile == pile) else {
            self.hold = None;
            return;
        };
        hold.seconds += time.min(0.05);
        let held = hold.seconds;
        let Some(tool) = self.tool else {
            if held > 0.5 {
                self.hold = None;
                self.say("Nothing happens until you pick a tool below", INK);
            }
            return;
        };
        let Some(entry) = self.pit.as_ref().map(|pit| &pit.entries[pile]) else { return };
        if let Some(reason) = entry.locked.filter(|_| held > 0.25) {
            self.hold = None;
            self.play(Once::No);
            return self.say(reason, FLAME);
        }
        if held < HOLD_SECONDS {
            return;
        }
        let personal = entry.mix.kinds[1] + entry.mix.kinds[6] > 0;
        let careful = entry.bytes >= ASK_BYTES || entry.files >= ASK_FILES || personal;
        self.hold = None;
        if careful {
            self.ask = Some(Ask { pile, cell, tool });
        } else {
            self.start_destroying(pile, cell, tool);
        }
    }

    fn answer(&mut self, mouse: Vec2, clicked: bool) {
        let [keep, destroy] = self.ask_buttons();
        if is_key_pressed(KeyCode::Escape) || (clicked && keep.contains(mouse)) {
            self.ask = None;
            self.play(Once::Click);
        } else if clicked && destroy.contains(mouse) {
            if let Some(Ask { pile, cell, tool }) = self.ask.take() {
                self.start_destroying(pile, cell, tool);
            }
        }
    }

    fn start_destroying(&mut self, pile: usize, cell: (usize, usize), tool: Tool) {
        let (Some(pit), Some(root)) = (&self.pit, &self.root) else { return };
        let entry = &pit.entries[pile];
        let sand = &pit.sand.piles[pile];
        let Some(route) = entry.route.clone().filter(|_| self.job.is_none() && !sand.gone && sand.doom.is_none()) else {
            return;
        };
        let path = full_path(root, &route);
        if let Some(reason) = entry.locked.or_else(|| self.guard.refuses(&path)) {
            return self.say(reason, FLAME);
        }
        let seen = Seen { bytes: entry.bytes, files: entry.files, is_folder: entry.is_folder };
        let outcome = bin::throw_away(path, seen);
        self.job = Some(Job { task: Task::Destroy { pit: pit.id, pile, cell, tool, route }, outcome });
        self.say(&format!("Moving it to the {}...", platform::BIN), INK);
    }

    fn start_undo(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(gone) = self.undo.pop() else { return self.say("There's nothing to undo", INK) };
        let outcome = bin::put_back(full_path(&gone.root, &gone.route));
        self.job = Some(Job { task: Task::Undo(gone), outcome });
        self.say("Bringing it back...", INK);
    }

    // The show only starts once the file has really reached the bin.
    fn read_job(&mut self) {
        let Some(result) = self.job.as_ref().map(|job| job.outcome.try_recv()) else { return };
        let result = match result {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("something went wrong".to_string()),
            Ok(result) => result,
        };
        let Some(job) = self.job.take() else { return };
        match (job.task, result) {
            (Task::Destroy { pit, pile, cell, tool, route }, Ok(())) => self.destroyed(pit, pile, cell, tool, route),
            (Task::Destroy { route, .. }, Err(error)) => {
                let name = self.shown(route.last().map_or("It", |name| name), usize::MAX);
                self.play(Once::No);
                self.say(&format!("{name} is still there: {error}"), FLAME);
            }
            (Task::Undo(gone), Ok(())) => self.undone(gone),
            (Task::Undo(gone), Err(error)) => {
                let name = self.shown(&gone.node.name, usize::MAX);
                self.play(Once::No);
                self.say(&format!("I couldn't bring {name} back: {error}. Look for it in the {}", platform::BIN), FLAME);
                self.undo.push(gone);
            }
        }
    }

    fn destroyed(&mut self, pit_id: u32, pile: usize, cell: (usize, usize), tool: Tool, route: Route) {
        let (Some(tree), Some(root)) = (&mut self.tree, &self.root) else { return };
        let Some(node) = tree.remove(&route) else { return };
        let (name, bytes) = (node.name.to_string(), node.bytes);
        self.undo.push(Gone { root: root.clone(), route, node, pit: pit_id, pile });
        if let Some(pit) = self.pit.as_mut().filter(|pit| pit.id == pit_id) {
            pit.sand.destroy(pile, tool, cell.0, cell.1);
        }
        self.settings.binned_bytes += bytes;
        self.settings.binned_piles += 1;
        self.settings.tools_used |= 1 << tool as u64;
        let name = self.shown(&name, usize::MAX);
        self.say(&format!("{name} is in the {}. Empty it to get {} back", platform::BIN, readable(bytes)), INK);
        self.earn(settings::FIRST);
        if self.settings.tools_used == 0b11111 {
            self.earn(settings::TOOLBOX);
        }
        if self.settings.binned_bytes >= 10 << 30 {
            self.earn(settings::TEN);
        }
        if self.settings.binned_bytes >= 100 << 30 {
            self.earn(settings::HUNDRED);
        }
        self.settings.save();
    }

    fn undone(&mut self, gone: Gone) {
        let name = self.shown(&gone.node.name, usize::MAX);
        self.settings.binned_bytes = self.settings.binned_bytes.saturating_sub(gone.node.bytes);
        self.settings.binned_piles = self.settings.binned_piles.saturating_sub(1);
        self.earn(settings::UNDO);
        self.settings.save();
        self.play(Once::Undo);
        self.say(&format!("{name} is back where it was"), INK);
        if self.root.as_ref() != Some(&gone.root) {
            return;
        }
        let Some(tree) = &mut self.tree else { return };
        let parent = &gone.route[..gone.route.len() - 1];
        tree.insert(parent, gone.node);
        match self.pit.as_mut().filter(|pit| pit.id == gone.pit) {
            Some(pit) => {
                pit.sand.refill(gone.pile);
                self.spotless = false;
            }
            None => self.pour(),
        }
    }

    // Moving the window shakes the sand.
    fn follow_window(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        {
            let now = miniquad::window::get_window_position();
            let before = self.window_at.replace(now);
            let (Some(before), Some(pit)) = (before, &mut self.pit) else { return };
            let moved = |a: u32, b: u32| (a as i32).wrapping_sub(b as i32).clamp(-60, 60) as f32 * 0.12;
            let (dx, dy) = (moved(now.0, before.0), moved(now.1, before.1));
            if dx != 0.0 || dy != 0.0 {
                pit.sand.shake(-dx, -dy);
            }
        }
    }

    fn run_sand(&mut self, time: f32) {
        let steps = time * STEPS_PER_SECOND;
        if self.scanning.is_some() {
            for _ in 0..steps.min(MAX_STEPS_PER_FRAME) as usize {
                self.waiting.step();
            }
            if !self.waiting.busy() {
                self.waiting.shake(4.0, 6.0);
            }
        }
        let Some(pit) = &mut self.pit else { return };
        if !pit.sand.busy() {
            return;
        }
        pit.due_steps = (pit.due_steps + steps).min(MAX_STEPS_PER_FRAME);
        while pit.due_steps >= 1.0 {
            pit.sand.step();
            pit.due_steps -= 1.0;
        }
    }

    fn leave_empty_pit(&mut self) {
        let Some(pit) = &self.pit else { return };
        let done = pit.entries.iter().zip(&pit.sand.piles).all(|(entry, pile)| entry.route.is_none() || pile.gone);
        let any = pit.entries.iter().any(|entry| entry.route.is_some());
        if !any || !done || self.job.is_some() || self.spotless {
            return;
        }
        self.earn(settings::SPOTLESS);
        self.settings.save();
        if pit_has_leftovers(&self.pit) {
            self.view.skip = 0;
            let undo: Vec<Gone> = std::mem::take(&mut self.undo);
            self.pour();
            self.undo = undo;
        } else {
            self.spotless = true;
        }
    }

    fn play_sounds(&mut self) {
        let Some(sounds) = &mut self.sounds else { return };
        let on = if self.settings.muted { 0.0 } else { 1.0 };
        let sand = self.pit.as_ref().map(|pit| &pit.sand);
        let volume = |on_now: bool, volume: f32| if on_now { volume * on } else { 0.0 };
        let doomed = |tool| sand.is_some_and(|sand| sand.doomed(tool));
        let pouring = self.scanning.is_some() || sand.is_some_and(Sand::pouring) || self.pushing && self.right_from.is_some();
        sounds.set(Loop::Pour, volume(pouring, 0.22));
        sounds.set(Loop::Fire, volume(doomed(Tool::Fire), 0.5));
        sounds.set(Loop::Acid, volume(doomed(Tool::Acid), 0.45));
        sounds.set(Loop::Hole, volume(doomed(Tool::Hole), 0.5));
        sounds.set(Loop::Worm, volume(sand.is_some_and(|sand| !sand.worms.is_empty()), 0.6));
        let booms = sand.map_or(0, |sand| sand.booms);
        if booms > self.booms {
            self.booms = booms;
            self.play(Once::Boom);
        }
    }

    fn play(&self, sound: Once) {
        if let Some(sounds) = self.sounds.as_ref().filter(|_| !self.settings.muted) {
            sounds.play(sound);
        }
    }

    fn say(&mut self, text: &str, tint: Color) {
        self.toast = Some(Toast { text: text.to_string(), tint, seconds: TOAST_SECONDS });
    }

    fn earn(&mut self, badge: usize) {
        if self.settings.earn(badge) {
            self.badge = Some((badge, 4.5));
            self.play(Once::Badge);
            self.settings.save();
        } else if badge == settings::SPOTLESS {
            self.play(Once::Done);
        }
    }

    fn shown(&self, name: &str, pile: usize) -> String {
        match (self.names_hidden, pile) {
            (false, _) => name.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).collect(),
            (true, usize::MAX) => "That pile".to_string(),
            (true, _) => format!("Pile {}", pile + 1),
        }
    }

    fn tab(&self) -> Tab {
        match self.view.kind {
            Kind::Biggest => Tab::Biggest,
            Kind::Junk => Tab::Junk,
            Kind::Folder(_) => Tab::Folder,
        }
    }

    fn pit_area(&self) -> Rect {
        let room = Rect::new(0.0, HEADER, screen_width(), (screen_height() - HEADER - FOOTER).max(1.0));
        let scale = (room.w / WIDTH as f32).min(room.h / HEIGHT as f32);
        let (w, h) = (WIDTH as f32 * scale, HEIGHT as f32 * scale);
        Rect::new((room.w - w) / 2.0, room.y + room.h - h, w, h)
    }

    fn hovered(&self) -> Option<(usize, (usize, usize))> {
        let pit = self.pit.as_ref()?;
        let area = self.pit_area();
        let mouse = Vec2::from(mouse_position());
        if !area.contains(mouse) {
            return None;
        }
        let x = (((mouse.x - area.x) / area.w * WIDTH as f32) as usize).min(WIDTH - 1);
        let y = (((mouse.y - area.y) / area.h * HEIGHT as f32) as usize).min(HEIGHT - 1);
        let pile = pit.sand.pile_at(x, y)?;
        pit.sand.piles[pile].doom.is_none().then_some((pile, (x, y)))
    }

    fn buttons(&self) -> Vec<Button> {
        let mut buttons = Vec::new();
        let right = screen_width() - 16.0;
        let mut add = |x: f32, y: f32, w: f32, h: f32, action, tip| {
            buttons.push(Button { area: Rect::new(x, y, w, h), action, tip });
        };
        if !self.history.is_empty() {
            add(16.0, 14.0, 44.0, 44.0, Action::Back, "Go back (Backspace)");
        }
        add(right - 148.0, 16.0, 148.0, 40.0, Action::ChooseFolder, "Pour another folder (O)");
        if self.tree.is_some() {
            add(right - 468.0, 16.0, 92.0, 40.0, Action::Show(Tab::Folder), "Everything in this folder (Tab)");
            add(right - 372.0, 16.0, 124.0, 40.0, Action::Show(Tab::Biggest), "The biggest files, wherever they are (Tab)");
            add(right - 244.0, 16.0, 76.0, 40.0, Action::Show(Tab::Junk), "Old installers and things that can be made again (Tab)");
        }
        let y = screen_height() - TOOLBAR + (TOOLBAR - BUTTON) / 2.0;
        let tools = [
            "Fire (1)",
            "Acid (2)",
            "Dynamite (3)",
            "Black hole (4)",
            "Sandworm (5)",
        ];
        for (index, (tool, tip)) in TOOLS.into_iter().zip(tools).enumerate() {
            add(16.0 + index as f32 * (BUTTON + 8.0), y, BUTTON, BUTTON, Action::Pick(tool), tip);
        }
        let others = [
            (Action::Help, "Help and badges (F1)"),
            (Action::Mute, "Sound on or off (M)"),
            (Action::Picture, "Save a picture (P)"),
            (Action::Names, "Hide the names (H)"),
            (Action::Colours, "Colour by pile, kind or age (C)"),
            (Action::Shake, "Shake it (Space). Moving the window works too"),
            (Action::Bin, "Open the bin (B)"),
            (Action::Undo, "Undo (Ctrl+Z)"),
        ];
        for (index, (action, tip)) in others.into_iter().enumerate() {
            add(right - (index + 1) as f32 * (BUTTON + 8.0) + 8.0, y, BUTTON, BUTTON, action, tip);
        }
        buttons
    }

    pub fn draw(&mut self) {
        clear_background(NIGHT);
        let area = self.pit_area();
        draw_rectangle(0.0, HEADER, screen_width(), screen_height() - HEADER - FOOTER, PIT);
        let time = get_time() as f32;
        if self.scanning.is_some() {
            let piles: Vec<(Color, Mix)> = PALETTE.iter().take(6).map(|&color| (color, Mix::default())).collect();
            self.painter.paint(&self.waiting, &piles, Colours::Piles, time);
        } else if let Some(pit) = &self.pit {
            let piles: Vec<(Color, Mix)> =
                pit.entries.iter().enumerate().map(|(index, entry)| (pile_colour(entry, index), entry.mix)).collect();
            self.painter.paint(&pit.sand, &piles, self.colours, time);
        }
        if self.scanning.is_some() || self.pit.is_some() {
            let quake = self.pit.as_ref().map_or(0.0, |pit| pit.sand.quake) * 10.0;
            let (x, y) = (area.x + (time * 71.0).sin() * quake, area.y + (time * 83.0).cos() * quake);
            let params = DrawTextureParams { dest_size: Some(area.size()), ..Default::default() };
            draw_texture_ex(&self.painter.texture, x, y, WHITE, params);
        }
        self.draw_zoom(area);
        draw_rectangle(0.0, 0.0, screen_width(), HEADER, NIGHT);
        draw_rectangle(0.0, screen_height() - FOOTER, screen_width(), FOOTER, NIGHT);
        self.draw_header();
        self.draw_middle(area);
        self.draw_names(area);
        self.draw_buttons();
        self.draw_toast();
        self.draw_tag();
        self.draw_menu();
        self.draw_ask();
        self.draw_badge();
        if self.help {
            self.draw_help();
        }
        if std::mem::take(&mut self.take_picture) {
            self.save_picture();
        }
    }

    fn draw_zoom(&self, area: Rect) {
        let Some(zoom) = &self.zoom else { return };
        let part = (zoom.seconds / ZOOM_SECONDS).clamp(0.0, 1.0);
        let scale = if zoom.inwards { 1.0 + part * 2.5 } else { 1.0 - part * 0.7 };
        let corner = zoom.spot + (area.point() - zoom.spot) * scale;
        let params = DrawTextureParams { dest_size: Some(area.size() * scale), ..Default::default() };
        draw_texture_ex(&zoom.picture, corner.x, corner.y, Color::new(1.0, 1.0, 1.0, 1.0 - part), params);
    }

    fn draw_header(&self) {
        let x = if self.history.is_empty() { 20.0 } else { 76.0 };
        let room = screen_width() - x - if self.tree.is_some() { 510.0 } else { 190.0 };
        let title = match (&self.root, &self.view.kind) {
            (None, _) => "Disk sand".to_string(),
            _ if self.names_hidden => "Disk sand".to_string(),
            (Some(root), Kind::Folder(route)) => full_path(root, route).display().to_string(),
            (Some(root), _) => root.display().to_string(),
        };
        self.fonts.text(&self.fonts.fit_end(&title, 24, room), x, 34.0, 24, INK);
        let mut line = String::new();
        if let (Some(pit), Some(tree)) = (&self.pit, &self.tree) {
            let bytes: u64 = match &self.view.kind {
                Kind::Folder(route) => tree.find(route).map_or(0, |node| node.bytes),
                _ => pit.entries.iter().zip(&pit.sand.piles).filter(|(_, pile)| pile.doom.is_none() && !pile.gone).map(|(entry, _)| entry.bytes).sum(),
            };
            line = match self.tab() {
                Tab::Folder => format!("{} in here", readable(bytes)),
                Tab::Biggest => format!("{} in the biggest files", readable(bytes)),
                Tab::Junk => format!("{} of likely junk", readable(bytes)),
            };
            if let Some(free) = self.free {
                line += &format!(", {} free on this drive", readable(free));
            }
            let unreadable = self.progress.unreadable.load(Ordering::Relaxed);
            if unreadable > 0 {
                line += &format!(", {} folders I couldn't read", grouped(unreadable));
            }
        }
        self.fonts.text(&self.fonts.fit(&line, 16, room), x, 57.0, 16, QUIET);
    }

    fn draw_middle(&self, area: Rect) {
        let middle = area.x + area.w / 2.0;
        let y = HEADER + (screen_height() - HEADER - FOOTER) * 0.4;
        let (big, small) = if self.scanning.is_some() {
            let files = self.progress.files.load(Ordering::Relaxed);
            let bytes = self.progress.bytes.load(Ordering::Relaxed);
            ("Counting...".to_string(), format!("{}, {} so far", self::files(files), readable(bytes)))
        } else if self.root.is_none() {
            ("Choose a folder to pour".to_string(), "Or drop one on this window".to_string())
        } else if self.spotless {
            ("Spotless!".to_string(), "There's nothing left here".to_string())
        } else if self.pit.as_ref().is_some_and(|pit| pit.entries.is_empty()) {
            match self.tab() {
                Tab::Junk => ("No junk found".to_string(), "I only list things that are very likely safe to lose".to_string()),
                _ => ("Nothing in here".to_string(), "This folder takes up no space".to_string()),
            }
        } else {
            return;
        };
        let width = self.fonts.width(&big, 40).max(self.fonts.width(&small, 20)) + 60.0;
        panel(Rect::new(middle - width / 2.0, y - 52.0, width, 104.0), NIGHT);
        self.fonts.centered(&big, middle, y - 4.0, 40, INK);
        self.fonts.centered(&small, middle, y + 30.0, 20, QUIET);
    }

    fn draw_names(&self, area: Rect) {
        let Some(pit) = &self.pit else { return };
        let y = screen_height() - FOOTER;
        if self.colours != Colours::Piles {
            return self.draw_legend(y);
        }
        for (index, (entry, pile)) in pit.entries.iter().zip(&pit.sand.piles).enumerate() {
            let left = area.x + pile.left as f32 / WIDTH as f32 * area.w + 6.0;
            let room = pile.width as f32 / WIDTH as f32 * area.w - 12.0;
            if room < 40.0 || pile.doom.is_some() || pile.gone {
                continue;
            }
            let name = self.fonts.fit(&self.shown(&entry.name, index), 16, room);
            self.fonts.text(&name, left, y + 21.0, 16, pile_colour(entry, index));
            self.fonts.text(&self.fonts.fit(&readable(entry.bytes), 14, room), left, y + 40.0, 14, QUIET);
        }
    }

    fn draw_legend(&self, y: f32) {
        let items: Vec<(&str, Color)> = match self.colours {
            Colours::Kinds => KIND_NAMES.into_iter().zip(KIND_COLOURS).collect(),
            _ => AGE_NAMES.into_iter().zip(AGE_COLOURS).collect(),
        };
        let mut x = 20.0;
        if self.colours == Colours::Ages {
            self.fonts.text("Last changed:", x, y + 31.0, 16, QUIET);
            x += self.fonts.width("Last changed:", 16) + 20.0;
        }
        for (name, color) in items {
            panel(Rect::new(x, y + 17.0, 16.0, 16.0), color);
            self.fonts.text(name, x + 24.0, y + 31.0, 16, INK);
            x += self.fonts.width(name, 16) + 48.0;
        }
    }

    fn draw_buttons(&self) {
        let mouse = Vec2::from(mouse_position());
        let free = !self.help && self.ask.is_none() && self.menu.is_none();
        let mut tip = None;
        for button in self.buttons() {
            let hot = free && button.area.contains(mouse);
            let picked = match button.action {
                Action::Pick(tool) => self.tool == Some(tool),
                Action::Show(tab) => self.tab() == tab,
                Action::Names => self.names_hidden,
                Action::Colours => self.colours != Colours::Piles,
                _ => false,
            };
            let back = match (picked, hot) {
                (true, _) => SAND,
                (_, true) => PANEL_HOT,
                _ => PANEL,
            };
            panel(button.area, back);
            self.draw_button(&button, picked);
            if hot {
                tip = Some((button.tip, button.area));
            }
        }
        if let Some((text, area)) = tip {
            let width = self.fonts.width(text, 16) + 20.0;
            let x = (area.x + area.w / 2.0 - width / 2.0).clamp(8.0, (screen_width() - width - 8.0).max(8.0));
            let y = if area.y > screen_height() / 2.0 { area.y - 40.0 } else { area.y + area.h + 8.0 };
            panel(Rect::new(x, y, width, 30.0), INK);
            self.fonts.text(text, x + 10.0, y + 20.0, 16, NIGHT);
        }
        if let Some(tool) = self.tool.filter(|_| screen_width() > 1000.0) {
            let text = match tool {
                Tool::Fire => "Hold on a pile to burn it",
                Tool::Acid => "Hold on a pile to melt it",
                Tool::Dynamite => "Hold on a pile to blow it up",
                Tool::Hole => "Hold on a pile to swallow it",
                Tool::Worm => "Hold on a pile to feed the worm",
            };
            self.fonts.text(text, 328.0, screen_height() - TOOLBAR / 2.0 + 6.0, 18, INK);
        }
    }

    fn draw_button(&self, button: &Button, picked: bool) {
        let area = button.area;
        let label = match button.action {
            Action::ChooseFolder => "Choose folder",
            Action::Show(Tab::Folder) => "Folder",
            Action::Show(Tab::Biggest) => "Biggest files",
            Action::Show(Tab::Junk) => "Junk",
            _ => "",
        };
        if !label.is_empty() {
            let tint = if picked { NIGHT } else { INK };
            return self.fonts.centered(label, area.x + area.w / 2.0, area.y + area.h / 2.0 + 6.0, 18, tint);
        }
        let icon = match button.action {
            Action::Back => Icon::Back,
            Action::Pick(Tool::Fire) => Icon::Fire,
            Action::Pick(Tool::Acid) => Icon::Acid,
            Action::Pick(Tool::Dynamite) => Icon::Dynamite,
            Action::Pick(Tool::Hole) => Icon::Hole,
            Action::Pick(Tool::Worm) => Icon::Worm,
            Action::Undo => Icon::Undo,
            Action::Shake => Icon::Shake,
            Action::Colours => Icon::Colours,
            Action::Names if self.names_hidden => Icon::EyeShut,
            Action::Names => Icon::Eye,
            Action::Picture => Icon::Camera,
            Action::Mute if self.settings.muted => Icon::Muted,
            Action::Mute => Icon::Sound,
            Action::Bin => Icon::Bin,
            _ => Icon::Help,
        };
        let dim = button.action == Action::Undo && self.undo.is_empty();
        let tint = match (picked, button.action) {
            (true, Action::Names) => NIGHT,
            _ if dim => Color::new(1.0, 1.0, 1.0, 0.3),
            _ => WHITE,
        };
        let size = 36.0;
        self.icons.draw(icon, area.x + (area.w - size) / 2.0, area.y + (area.h - size) / 2.0, size, tint);
    }

    fn draw_toast(&self) {
        let Some(toast) = &self.toast else { return };
        let lines = self.fonts.lines(&toast.text, 18, (screen_width() - 120.0).min(760.0));
        let width = lines.iter().map(|line| self.fonts.width(line, 18)).fold(0.0, f32::max) + 40.0;
        let x = (screen_width() - width) / 2.0;
        panel(Rect::new(x, HEADER + 14.0, width, lines.len() as f32 * 24.0 + 18.0), NIGHT);
        for (index, line) in lines.iter().enumerate() {
            self.fonts.centered(line, screen_width() / 2.0, HEADER + 39.0 + index as f32 * 24.0, 18, toast.tint);
        }
    }

    fn draw_tag(&self) {
        if self.help || self.ask.is_some() || self.menu.is_some() || self.pushing && self.right_from.is_some() {
            return;
        }
        let (Some((index, _)), Some(pit)) = (self.hovered(), &self.pit) else { return };
        let entry = &pit.entries[index];
        let name = self.fonts.fit(&self.shown(&entry.name, index), 20, 380.0);
        let mut details = readable(entry.bytes);
        if entry.route.is_none() || entry.is_folder {
            details += &format!(", {}", files(entry.files));
        }
        let hint = match (entry.locked, entry.note) {
            _ if entry.opens_more => "Double-click to spread them out",
            (Some(guard::PERSONAL), _) => "Main folder. Double-click to look inside",
            (Some(guard::SYSTEM), _) => "Protected",
            (Some(_), _) => "Too small to show one by one",
            (_, Some(note)) => note,
            _ if entry.is_folder => "Double-click to look inside",
            _ => "",
        };
        let widest = [(&*name, 20), (&*details, 16), (hint, 16)].map(|(line, size)| self.fonts.width(line, size));
        let width = widest.into_iter().fold(0.0, f32::max) + 28.0;
        let height = if hint.is_empty() { 60.0 } else { 82.0 };
        let mouse = Vec2::from(mouse_position());
        let x = (mouse.x + 18.0).min(screen_width() - width - 8.0).max(8.0);
        let y = (mouse.y - height - 12.0).max(HEADER + 4.0);
        let tint = pile_colour(entry, index);
        panel(Rect::new(x - 3.0, y - 3.0, width + 6.0, height + 6.0), tint);
        panel(Rect::new(x, y, width, height), NIGHT);
        if let (Some(hold), Some(_)) = (&self.hold, self.tool) {
            let part = (hold.seconds / HOLD_SECONDS).min(1.0);
            draw_rectangle(x + 4.0, y + height - 8.0, (width - 8.0) * part, 6.0, FLAME);
        }
        self.fonts.text(&name, x + 14.0, y + 27.0, 20, INK);
        self.fonts.text(&details, x + 14.0, y + 48.0, 16, tint);
        self.fonts.text(hint, x + 14.0, y + 69.0, 16, QUIET);
    }

    fn menu_rows(&self) -> Vec<(Rect, &'static str)> {
        let (Some(menu), Some(pit)) = (&self.menu, &self.pit) else { return Vec::new() };
        let mut names = vec!["Show in its folder", "Copy the path"];
        if pit.entries[menu.pile].is_folder {
            names.insert(0, "Look inside");
        }
        let (width, height) = (190.0, names.len() as f32 * 36.0);
        let x = menu.x.min(screen_width() - width - 8.0);
        let y = menu.y.min(screen_height() - height - 8.0);
        names.into_iter().enumerate().map(|(row, name)| (Rect::new(x, y + row as f32 * 36.0, width, 36.0), name)).collect()
    }

    fn use_menu(&mut self, mouse: Vec2, clicked: bool) {
        if is_key_pressed(KeyCode::Escape) || is_mouse_button_pressed(MouseButton::Right) {
            self.menu = None;
        }
        if !clicked {
            return;
        }
        let choice = self.menu_rows().into_iter().find(|(area, _)| area.contains(mouse)).map(|(_, name)| name);
        let (Some(menu), Some(choice)) = (self.menu.take(), choice) else { return };
        if choice == "Look inside" {
            return self.look_inside(menu.pile);
        }
        let (Some(pit), Some(root)) = (&self.pit, &self.root) else { return };
        let Some(route) = &pit.entries[menu.pile].route else { return };
        let path = full_path(root, route);
        if choice == "Copy the path" {
            miniquad::window::clipboard_set(&path.to_string_lossy());
            self.say("Copied", INK);
        } else {
            platform::show_in_folder(&path);
        }
    }

    fn draw_menu(&self) {
        let rows = self.menu_rows();
        let Some((first, _)) = rows.first() else { return };
        panel(Rect::new(first.x - 4.0, first.y - 4.0, first.w + 8.0, rows.len() as f32 * 36.0 + 8.0), NIGHT);
        for (area, name) in rows {
            if area.contains(mouse_position().into()) {
                panel(area, PANEL_HOT);
            }
            self.fonts.text(name, area.x + 14.0, area.y + 24.0, 18, INK);
        }
    }

    fn ask_area(&self) -> Rect {
        let (width, height) = (560.0f32.min(screen_width() - 40.0), 236.0);
        Rect::new((screen_width() - width) / 2.0, (screen_height() - height) / 2.0 - 20.0, width, height)
    }

    fn ask_buttons(&self) -> [Rect; 2] {
        let area = self.ask_area();
        let y = area.y + area.h - 64.0;
        [Rect::new(area.x + 28.0, y, 180.0, 44.0), Rect::new(area.x + area.w - 208.0, y, 180.0, 44.0)]
    }

    fn draw_ask(&self) {
        let (Some(ask), Some(pit)) = (&self.ask, &self.pit) else { return };
        let entry = &pit.entries[ask.pile];
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.55));
        let area = self.ask_area();
        panel(area, PANEL);
        let (x, room) = (area.x + 28.0, area.w - 56.0);
        let name = self.shown(&entry.name, ask.pile);
        self.fonts.text(&self.fonts.fit(&format!("Destroy {name}?"), 26, room), x, area.y + 46.0, 26, INK);
        let mut details = format!("{}, {}", readable(entry.bytes), files(entry.files));
        for (kind, what) in [(1, "pictures"), (6, "documents")] {
            if entry.mix.kinds[kind] > 0 {
                details += &format!(", {} of {what}", readable(entry.mix.kinds[kind]));
            }
        }
        self.fonts.text(&self.fonts.fit(&details, 18, room), x, area.y + 76.0, 18, SAND);
        if let (Some(root), Some(route), false) = (&self.root, &entry.route, self.names_hidden) {
            let path = full_path(root, route).display().to_string();
            self.fonts.text(&self.fonts.fit_end(&path, 16, room), x, area.y + 104.0, 16, QUIET);
        }
        let promise = format!("It goes to the {}, so you can still get it back.", platform::BIN);
        self.fonts.text(&self.fonts.fit(&promise, 18, room), x, area.y + 136.0, 18, INK);
        let mouse = Vec2::from(mouse_position());
        let [keep, destroy] = self.ask_buttons();
        panel(keep, if keep.contains(mouse) { INK } else { SAND });
        panel(destroy, if destroy.contains(mouse) { FLAME } else { PANEL_HOT });
        self.fonts.centered("Keep it", keep.x + keep.w / 2.0, keep.y + 29.0, 20, NIGHT);
        self.fonts.centered("Destroy it", destroy.x + destroy.w / 2.0, destroy.y + 29.0, 20, INK);
    }

    fn draw_badge(&self) {
        let Some((badge, seconds)) = self.badge else { return };
        let slide = (4.5 - seconds).min(seconds).min(0.3) / 0.3;
        let (name, how) = BADGES[badge];
        let width = self.fonts.width(name, 24).max(self.fonts.width(how, 16)) + 96.0;
        let area = Rect::new(screen_width() - (width + 16.0) * slide, HEADER + 16.0, width, 68.0);
        panel(area, SAND);
        self.icons.draw(Icon::Worm, area.x + 14.0, area.y + 14.0, 40.0, WHITE);
        self.fonts.text(name, area.x + 68.0, area.y + 32.0, 24, NIGHT);
        self.fonts.text(how, area.x + 68.0, area.y + 54.0, 16, NIGHT);
    }

    fn draw_help(&self) {
        draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.0, 0.0, 0.0, 0.6));
        let (width, height) = (820.0f32.min(screen_width() - 24.0), 560.0f32.min(screen_height() - 16.0));
        let area = Rect::new((screen_width() - width) / 2.0, (screen_height() - height) / 2.0, width, height);
        panel(area, NIGHT);
        let x = area.x + 36.0;
        self.fonts.text("Your files are sand", x, area.y + 54.0, 34, SAND);
        self.fonts.text("Bigger piles take up more space.", x, area.y + 82.0, 18, QUIET);
        let rows = [
            (Icon::Folder, "Double-click a pile to look inside it.".to_string()),
            (Icon::Fire, "Pick a tool, then hold the mouse on a pile to destroy it.".to_string()),
            (Icon::Bin, format!("Destroyed piles go to the {}. Nothing is deleted for good.", platform::BIN)),
            (Icon::Undo, "Changed your mind? Undo brings the last pile back.".to_string()),
            (Icon::Shake, "Push the sand with the right mouse button, or shake the window.".to_string()),
        ];
        for (index, (icon, text)) in rows.iter().enumerate() {
            let y = area.y + 106.0 + index as f32 * 42.0;
            self.icons.draw(*icon, x, y, 36.0, WHITE);
            self.fonts.text(&self.fonts.fit(text, 20, width - 130.0), x + 52.0, y + 25.0, 20, INK);
        }
        let y = area.y + 348.0;
        let binned = self.settings.binned_bytes;
        let so_far = if self.settings.binned_piles == 0 {
            "Badges".to_string()
        } else {
            let photos = binned / 4_000_000;
            let like = if photos > 1 { format!(", about {} photos", grouped(photos)) } else { String::new() };
            format!("You've destroyed {} so far{like}", readable(binned))
        };
        self.fonts.text(&so_far, x, y, 20, SAND);
        for (index, (name, how)) in BADGES.into_iter().enumerate() {
            let column = (width - 72.0) / 4.0;
            let place = Rect::new(
                x + (index % 4) as f32 * column,
                y + 16.0 + (index / 4) as f32 * 66.0,
                column - 10.0,
                58.0,
            );
            let has = self.settings.has(index);
            panel(place, if has { SAND } else { PANEL });
            let (title, line) = if has { (NIGHT, NIGHT) } else { (QUIET, QUIET) };
            self.fonts.text(&self.fonts.fit(name, 18, place.w - 20.0), place.x + 10.0, place.y + 25.0, 18, title);
            self.fonts.text(&self.fonts.fit(how, 13, place.w - 20.0), place.x + 10.0, place.y + 44.0, 13, line);
        }
        self.fonts.centered("Click anywhere to start", area.x + width / 2.0, area.y + height - 26.0, 18, QUIET);
    }

    fn save_picture(&mut self) {
        let folder = guard::home().map(|home| home.join("Pictures").join("Disk sand"));
        let Some(folder) = folder.filter(|folder| std::fs::create_dir_all(folder).is_ok()) else {
            return self.say("I couldn't make a folder for the picture", FLAME);
        };
        let path = folder.join(format!("disk-sand-{}.png", miniquad::date::now() as u64));
        get_screen_data().export_png(&path.to_string_lossy());
        if path.is_file() {
            self.say(&format!("Saved to {}", path.display()), INK);
        } else {
            self.say("I couldn't save the picture", FLAME);
        }
    }
}

fn pit_has_leftovers(pit: &Option<Pit>) -> bool {
    pit.as_ref().is_some_and(|pit| pit.entries.iter().any(|entry| entry.opens_more))
}

fn pile_colour(entry: &Entry, index: usize) -> Color {
    if entry.route.is_none() {
        REST
    } else {
        PALETTE[index % PALETTE.len()]
    }
}
