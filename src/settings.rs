use crate::platform::settings_folder;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const BADGES: [(&str, &str); 8] = [
    ("Off you go", "Destroy one pile"),
    ("Full toolbox", "Use all five tools"),
    ("Ten down", "Send 10 GB to the bin"),
    ("Sandstorm", "Send 100 GB to the bin"),
    ("Second thoughts", "Undo something"),
    ("Archaeologist", "Look five folders deep"),
    ("Spotless", "Clear a whole view"),
    ("Earthquake", "Shake the sand ten times"),
];

pub const FIRST: usize = 0;
pub const TOOLBOX: usize = 1;
pub const TEN: usize = 2;
pub const HUNDRED: usize = 3;
pub const UNDO: usize = 4;
pub const DEEP: usize = 5;
pub const SPOTLESS: usize = 6;
pub const QUAKE: usize = 7;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Settings {
    pub muted: bool,
    pub seen_help: bool,
    pub binned_bytes: u64,
    pub binned_piles: u64,
    pub tools_used: u64,
    pub badges: u64,
}

impl Settings {
    pub fn load() -> Self {
        file().map_or_else(Settings::default, |path| Settings::read(&path))
    }

    pub fn save(&self) {
        if let Some(path) = file() {
            self.write(&path);
        }
    }

    pub fn has(&self, badge: usize) -> bool {
        self.badges & (1 << badge) != 0
    }

    pub fn earn(&mut self, badge: usize) -> bool {
        let new = !self.has(badge);
        self.badges |= 1 << badge;
        new
    }

    fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let values: HashMap<&str, u64> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter_map(|(name, value)| Some((name.trim(), value.trim().parse().ok()?)))
            .collect();
        let get = |name: &str| values.get(name).copied().unwrap_or(0);
        Settings {
            muted: get("muted") == 1,
            seen_help: get("seen_help") == 1,
            binned_bytes: get("binned_bytes"),
            binned_piles: get("binned_piles"),
            tools_used: get("tools_used"),
            badges: get("badges"),
        }
    }

    fn write(&self, path: &Path) {
        let text = format!(
            "muted={}\nseen_help={}\nbinned_bytes={}\nbinned_piles={}\ntools_used={}\nbadges={}\n",
            self.muted as u8, self.seen_help as u8, self.binned_bytes, self.binned_piles, self.tools_used, self.badges
        );
        if let Some(folder) = path.parent() {
            _ = fs::create_dir_all(folder);
        }
        _ = fs::write(path, text);
    }
}

fn file() -> Option<PathBuf> {
    settings_folder().map(|folder| folder.join("settings.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_a_damaged_file() {
        let path = std::env::temp_dir().join(format!("disksand-settings-{}/settings.txt", std::process::id()));
        let mut settings = Settings { muted: true, binned_bytes: 12, ..Default::default() };
        assert!(settings.earn(UNDO));
        assert!(!settings.earn(UNDO));
        settings.write(&path);
        assert_eq!(Settings::read(&path), settings);
        fs::write(&path, "muted=1\nbadges=lots\n=\n\u{0}garbage").unwrap();
        assert_eq!(Settings::read(&path), Settings { muted: true, ..Default::default() });
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(Settings::read(&path), Settings::default());
    }
}
