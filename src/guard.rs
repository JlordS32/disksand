use std::env;
use std::path::{Path, PathBuf};

const SYSTEM_VARS: [&str; 6] =
    ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"];
const DRIVE_NAMES: [&str; 11] = [
    "$recycle.bin",
    "$winreagent",
    "system volume information",
    "recovery",
    "boot",
    "bootmgr",
    "config.msi",
    "pagefile.sys",
    "swapfile.sys",
    "hiberfil.sys",
    "efi",
];
const HOME_NAMES: [&str; 13] = [
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "videos",
    "onedrive",
    "contacts",
    "favorites",
    "saved games",
    "searches",
    "links",
    "ntuser.dat",
];

pub const SYSTEM: &str = "Your computer needs that one, so it can't be destroyed";
pub const PERSONAL: &str = "That's one of your main folders. Look inside and pick something smaller";

pub struct Guard {
    system: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Guard {
    pub fn new() -> Self {
        let mut system: Vec<PathBuf> = SYSTEM_VARS.iter().filter_map(env::var_os).map(PathBuf::from).collect();
        if cfg!(unix) {
            let folders = ["/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/opt", "/proc", "/sbin", "/sys", "/usr", "/var"];
            system.extend(folders.map(PathBuf::from));
        }
        system.extend(env::current_exe());
        Guard::with(system, home())
    }

    fn with(system: Vec<PathBuf>, home: Option<PathBuf>) -> Self {
        Guard { system: system.iter().map(|path| lower(path)).collect(), home: home.map(|path| lower(&path)) }
    }

    /// Why this path must stay, or None when it may go to the bin.
    pub fn refuses(&self, path: &Path) -> Option<&'static str> {
        let path = lower(path);
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let on_drive_root = path.parent().is_none_or(|parent| parent.parent().is_none());
        if path.parent().is_none()
            || (on_drive_root && DRIVE_NAMES.contains(&name.as_str()))
            || self.system.iter().any(|system| path.starts_with(system) || system.starts_with(&path))
            || path.to_string_lossy().contains('\u{fffd}')
        {
            return Some(SYSTEM);
        }
        let home = self.home.as_ref()?;
        let in_home = path.parent() == Some(home);
        let main_folder = in_home
            && (HOME_NAMES.contains(&name.as_str())
                || name.starts_with('.')
                || name.starts_with("onedrive")
                || name.starts_with("ntuser"));
        (home.starts_with(&path) || main_folder).then_some(PERSONAL)
    }
}

pub fn home() -> Option<PathBuf> {
    env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")).map(PathBuf::from)
}

fn lower(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_important_folders_safe() {
        let guard = Guard::with(
            vec!["/Windows".into(), "/Users/me/AppData/Local".into(), "/Apps/disksand.exe".into()],
            Some("/Users/me".into()),
        );
        let refuses = |path: &str| guard.refuses(Path::new(path)).is_some();
        for path in [
            "/",
            "/windows",
            "/Windows/System32/x.dll",
            "/pagefile.sys",
            "/$Recycle.Bin",
            "/Users",
            "/Users/me",
            "/Users/me/AppData",
            "/Users/me/AppData/Local/Temp/a",
            "/Users/me/Documents",
            "/Users/me/OneDrive - Work",
            "/Users/me/.ssh",
            "/Apps",
        ] {
            assert!(refuses(path), "{path} should stay");
        }
        for path in ["/Users/me/Downloads/old.zip", "/Users/me/Documents/2019", "/Games", "/Windows.old", "/Users/me/code"] {
            assert!(!refuses(path), "{path} may go");
        }
    }
}
