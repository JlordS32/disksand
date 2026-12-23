use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub unreadable: AtomicU64,
}

pub fn scan(folder: &Path, progress: &Progress) -> std::io::Result<Vec<Item>> {
    let entries: Vec<DirEntry> = fs::read_dir(folder)?.flatten().collect();
    let next = AtomicUsize::new(0);
    let items = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(4, |n| n.get()).min(8);

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(entry) = entries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let bytes = entry_size(entry, progress);
                    items.lock().unwrap().push(Item {
                        name: entry.file_name().to_string_lossy().into_owned(),
                        path: entry.path(),
                        bytes,
                    });
                }
            });
        }
    });

    let mut items = items.into_inner().unwrap();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    Ok(items)
}

// Links are never followed, so nothing outside the folder is counted.
fn entry_size(entry: &DirEntry, progress: &Progress) -> u64 {
    let Ok(meta) = entry.metadata() else {
        progress.unreadable.fetch_add(1, Ordering::Relaxed);
        return 0;
    };
    if !meta.is_dir() {
        progress.files.fetch_add(1, Ordering::Relaxed);
        return size_on_this_pc(&meta);
    }
    let mut total = 0;
    let mut pending = vec![entry.path()];
    while let Some(dir) = pending.pop() {
        let Ok(children) = fs::read_dir(&dir) else {
            progress.unreadable.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        for child in children.flatten() {
            match child.metadata() {
                Ok(meta) if meta.is_dir() => pending.push(child.path()),
                Ok(meta) => {
                    progress.files.fetch_add(1, Ordering::Relaxed);
                    total += size_on_this_pc(&meta);
                }
                Err(_) => {
                    progress.unreadable.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    total
}

// OneDrive files that are only in the cloud report a full size but take no space here.
#[cfg(windows)]
fn size_on_this_pc(meta: &Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    if meta.file_attributes() & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0 {
        0
    } else {
        meta.len()
    }
}

#[cfg(not(windows))]
fn size_on_this_pc(meta: &Metadata) -> u64 {
    if meta.is_symlink() {
        0
    } else {
        meta.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_nested_files_and_sorts_by_size() {
        let root = std::env::temp_dir().join(format!("disksand-scan-{}", std::process::id()));
        fs::create_dir_all(root.join("big/deep/deeper")).unwrap();
        fs::write(root.join("big/a"), vec![0; 1000]).unwrap();
        fs::write(root.join("big/deep/deeper/b"), vec![0; 500]).unwrap();
        fs::write(root.join("small"), vec![0; 300]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("big"), root.join("link")).unwrap();

        let progress = Progress::default();
        let items = scan(&root, &progress).unwrap();
        fs::remove_dir_all(&root).unwrap();

        assert_eq!((items[0].name.as_str(), items[0].bytes), ("big", 1500));
        assert_eq!((items[1].name.as_str(), items[1].bytes), ("small", 300));
        assert!(items[2..].iter().all(|item| item.bytes == 0));
    }
}
