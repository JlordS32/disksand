use crate::tree::scan_one;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use trash::os_limited::{list, restore_all};

pub type Outcome = Receiver<Result<(), String>>;

/// What a pile looked like when it was counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub bytes: u64,
    pub files: u64,
    pub is_folder: bool,
}

/// Moves something to the bin, unless it is no longer what the person saw on screen.
pub fn throw_away(path: PathBuf, seen: Seen) -> Outcome {
    in_background(move || {
        let now = scan_one(&path)?;
        let now = Seen { bytes: now.bytes, files: now.files, is_folder: now.folder.is_some() };
        if now != seen {
            return Err("it changed since I counted it. Press F5 to count again".to_string());
        }
        trash::delete(&path).map_err(reason)?;
        if path.symlink_metadata().is_ok() {
            return Err("some of it stayed behind".to_string());
        }
        Ok(())
    })
}

pub fn put_back(path: PathBuf) -> Outcome {
    in_background(move || {
        let newest = list()
            .map_err(reason)?
            .into_iter()
            .filter(|item| same(&item.original_path(), &path))
            .max_by_key(|item| item.time_deleted)
            .ok_or("it's no longer in the bin")?;
        restore_all([newest]).map_err(reason)
    })
}

fn in_background(work: impl FnOnce() -> Result<(), String> + Send + 'static) -> Outcome {
    let (send, receive) = channel();
    thread::spawn(move || send.send(work()));
    receive
}

fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn reason(error: trash::Error) -> String {
    match error {
        trash::Error::Os { description, .. } => {
            let text = description.trim_start_matches("windows error: ");
            let text = text.rsplit_once(": ").map_or(text, |(_, last)| last).trim();
            // Some codes come without words, which leaves only "(0x...)".
            if text.is_empty() || text.starts_with('(') {
                format!("the system refused {text}").trim_end().to_string()
            } else {
                text.to_string()
            }
        }
        trash::Error::RestoreCollision { .. } => "something with the same name is already there".to_string(),
        trash::Error::CouldNotAccess { .. } => "it's in use, or you aren't allowed to move it".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_folder_survives_the_bin_and_comes_back_whole() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("target/bin-test-{}", std::process::id()));
        let folder = base.join("Söme földer ✨");
        fs::create_dir_all(folder.join("inside")).unwrap();
        fs::write(folder.join("inside/note.txt"), "keep me").unwrap();

        let seen = Seen { bytes: 7, files: 1, is_folder: true };
        for wrong in [Seen { bytes: 6, ..seen }, Seen { files: 2, ..seen }, Seen { is_folder: false, ..seen }] {
            assert!(throw_away(folder.clone(), wrong).recv().unwrap().is_err());
            assert!(folder.exists(), "a changed folder must stay");
        }
        throw_away(folder.clone(), seen).recv().unwrap().unwrap();
        assert!(!folder.exists());
        let binned = list().unwrap().into_iter().filter(|item| same(&item.original_path(), &folder)).count();
        assert_eq!(binned, 1, "it must be in the bin, not deleted");

        put_back(folder.clone()).recv().unwrap().unwrap();
        assert_eq!(fs::read_to_string(folder.join("inside/note.txt")).unwrap(), "keep me");
        assert!(put_back(folder.clone()).recv().unwrap().is_err());
        assert!(throw_away(base.join("missing"), seen).recv().unwrap().is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
