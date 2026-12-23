#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod bin;
mod guard;
mod icons;
mod paint;
mod platform;
mod sand;
mod settings;
mod sound;
mod tree;
mod ui;
mod view;

use macroquad::prelude::*;
use std::path::PathBuf;

fn starting_folder() -> Option<PathBuf> {
    let given = std::env::args_os().nth(1).map(PathBuf::from);
    let folder = given.or_else(|| guard::home().map(|home| home.join("Downloads")))?;
    let folder = std::path::absolute(folder).ok()?;
    folder.is_dir().then_some(folder)
}

// Sound and scanning run on their own threads, and the app can go on without them.
fn report_crashes() {
    let main = std::thread::current().id();
    std::panic::set_hook(Box::new(move |crash| {
        let log = platform::settings_folder().map(|folder| folder.join("crash.txt"));
        if let Some(log) = &log {
            _ = std::fs::create_dir_all(log.parent().unwrap_or(log));
            _ = std::fs::write(log, format!("Disk sand {}\n{crash}\n", env!("CARGO_PKG_VERSION")));
        }
        if std::thread::current().id() == main {
            let place = log.map_or(String::new(), |log| format!("\n\nThe details are in {}", log.display()));
            platform::show_crash(&format!("Disk sand crashed, sorry. Your files are fine.{place}"));
        }
    }));
}

fn window() -> Conf {
    Conf {
        window_title: "Disk sand".to_string(),
        window_width: 1200,
        window_height: 800,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window)]
async fn main() {
    report_crashes();
    platform::prepare_window();
    let mut app = app::App::new().await;
    if let Some(folder) = starting_folder() {
        app.open(folder);
    }
    loop {
        app.update();
        app.draw();
        next_frame().await;
    }
}
