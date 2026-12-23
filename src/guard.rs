use std::env;
use std::path::{Path, PathBuf};

const SYSTEM_VARS: [&str; 6] = [
    "SystemRoot",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramData",
    "APPDATA",
    "LOCALAPPDATA",
];

pub fn home() -> Option<PathBuf> {
    env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")).map(PathBuf::from)
}

pub fn system_folders() -> Vec<PathBuf> {
    SYSTEM_VARS.iter().filter_map(env::var_os).map(PathBuf::from).collect()
}

/// True for anything inside a system folder, and for anything that contains
/// a system folder or the home folder.
pub fn is_protected(path: &Path, system: &[PathBuf], home: Option<&Path>) -> bool {
    let path = lower(path);
    system.iter().map(|folder| lower(folder)).any(|s| path.starts_with(&s) || s.starts_with(&path))
        || home.is_some_and(|home| lower(home).starts_with(&path))
}

fn lower(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_system_and_home_folders_safe() {
        let system = [PathBuf::from("/Windows"), PathBuf::from("/Users/me/AppData/Local")];
        let home = PathBuf::from("/Users/me");
        let protected = |path: &str| is_protected(Path::new(path), &system, Some(&home));

        for path in ["/windows", "/Windows/System32", "/Users", "/Users/me", "/Users/me/AppData", "/"] {
            assert!(protected(path), "{path} should be protected");
        }
        for path in ["/Users/me/Downloads", "/Users/me/Downloads/old.zip", "/Games", "/Windows.old"] {
            assert!(!protected(path), "{path} should be burnable");
        }
    }
}
