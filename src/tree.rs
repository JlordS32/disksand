use rayon::prelude::*;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const KINDS: usize = 8;
pub const AGES: usize = 4;
pub const KIND_NAMES: [&str; KINDS] =
    ["Videos", "Pictures", "Sound", "Apps", "Archives", "Code", "Documents", "Other"];
pub const AGE_NAMES: [&str; AGES] = ["This month", "This year", "1 to 3 years", "Older"];
const NAMED_FILES: usize = 300;
const DAY: u64 = 86_400;

pub type Route = Vec<Box<str>>;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Mix {
    pub kinds: [u64; KINDS],
    pub ages: [u64; AGES],
}

impl Mix {
    fn add(&mut self, other: &Mix) {
        self.kinds.iter_mut().zip(other.kinds).for_each(|(a, b)| *a += b);
        self.ages.iter_mut().zip(other.ages).for_each(|(a, b)| *a += b);
    }

    fn subtract(&mut self, other: &Mix) {
        self.kinds.iter_mut().zip(other.kinds).for_each(|(a, b)| *a = a.saturating_sub(b));
        self.ages.iter_mut().zip(other.ages).for_each(|(a, b)| *a = a.saturating_sub(b));
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: Box<str>,
    pub bytes: u64,
    pub files: u64,
    pub days_old: u32,
    pub folder: Option<Box<Folder>>,
}

#[derive(Clone, Default, Debug)]
pub struct Folder {
    pub children: Vec<Node>,
    pub crumbs: Crumbs,
    mix: Mix,
}

/// The smallest files of a very full folder, kept as one number to save memory.
#[derive(Clone, Copy, Default, Debug)]
pub struct Crumbs {
    pub files: u64,
    pub bytes: u64,
    pub mix: Mix,
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub unreadable: AtomicU64,
    pub cancelled: AtomicBool,
}

impl Node {
    pub fn mix(&self) -> Mix {
        if let Some(folder) = &self.folder {
            return folder.mix;
        }
        let mut mix = Mix::default();
        mix.kinds[kind_of(&self.name)] = self.bytes;
        mix.ages[age_group(self.days_old)] = self.bytes;
        mix
    }

    pub fn find(&self, route: &[Box<str>]) -> Option<&Node> {
        let Some((first, rest)) = route.split_first() else { return Some(self) };
        self.folder.as_ref()?.children.iter().find(|child| child.name == *first)?.find(rest)
    }

    pub fn remove(&mut self, route: &[Box<str>]) -> Option<Node> {
        let (first, rest) = route.split_first()?;
        let folder = self.folder.as_mut()?;
        let index = folder.children.iter().position(|child| child.name == *first)?;
        let gone =
            if rest.is_empty() { folder.children.remove(index) } else { folder.children[index].remove(rest)? };
        folder.mix.subtract(&gone.mix());
        sort(&mut folder.children);
        self.bytes -= gone.bytes;
        self.files -= gone.files;
        Some(gone)
    }

    pub fn insert(&mut self, parent: &[Box<str>], node: Node) -> bool {
        let Some(folder) = self.folder.as_mut() else { return false };
        let (bytes, files, mix) = (node.bytes, node.files, node.mix());
        if let Some((first, rest)) = parent.split_first() {
            let Some(child) = folder.children.iter_mut().find(|child| child.name == *first) else { return false };
            if !child.insert(rest, node) {
                return false;
            }
        } else {
            folder.children.retain(|child| child.name != node.name);
            folder.children.push(node);
        }
        folder.mix.add(&mix);
        sort(&mut folder.children);
        self.bytes += bytes;
        self.files += files;
        true
    }
}

pub fn scan(root: &Path, progress: &Progress) -> std::io::Result<Node> {
    fs::read_dir(root)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    Ok(scan_folder(root.to_path_buf(), root.to_string_lossy().into(), now, progress))
}

/// Counts a single file or folder again, or says why it can't be trusted.
pub fn scan_one(path: &Path) -> Result<Node, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "it's not there any more")?;
    let name: Box<str> = path.file_name().map(|name| name.to_string_lossy().into()).unwrap_or_default();
    if !meta.is_dir() {
        return Ok(Node { name, bytes: size_on_this_pc(&meta), files: 1, days_old: 0, folder: None });
    }
    let progress = Progress::default();
    let node = scan_folder(path.to_path_buf(), name, 0, &progress);
    if progress.unreadable.load(Ordering::Relaxed) > 0 {
        return Err("I can't read everything in it, so I left it alone");
    }
    Ok(node)
}

fn scan_folder(path: PathBuf, name: Box<str>, now: u64, progress: &Progress) -> Node {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    match fs::read_dir(&path) {
        Err(_) => _ = progress.unreadable.fetch_add(1, Ordering::Relaxed),
        Ok(entries) if !progress.cancelled.load(Ordering::Relaxed) => {
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else {
                    progress.unreadable.fetch_add(1, Ordering::Relaxed);
                    continue;
                };
                let name: Box<str> = entry.file_name().to_string_lossy().into();
                if meta.is_dir() {
                    folders.push((entry.path(), name));
                } else {
                    let bytes = size_on_this_pc(&meta);
                    files.push(Node { name, bytes, files: 1, days_old: days_old(&meta, now), folder: None });
                }
            }
        }
        Ok(_) => {}
    }
    progress.files.fetch_add(files.len() as u64, Ordering::Relaxed);
    progress.bytes.fetch_add(files.iter().map(|file| file.bytes).sum(), Ordering::Relaxed);

    let mut folder = Folder::default();
    sort(&mut files);
    for crumb in files.drain(files.len().min(NAMED_FILES)..) {
        folder.crumbs.files += 1;
        folder.crumbs.bytes += crumb.bytes;
        folder.crumbs.mix.add(&crumb.mix());
    }
    folder.children = folders
        .into_par_iter()
        .map(|(path, name)| scan_folder(path, name, now, progress))
        .chain(files.into_par_iter())
        .collect();
    sort(&mut folder.children);
    folder.mix = folder.crumbs.mix;
    for child in &folder.children {
        folder.mix.add(&child.mix());
    }
    Node {
        name,
        bytes: folder.crumbs.bytes + folder.children.iter().map(|child| child.bytes).sum::<u64>(),
        files: folder.crumbs.files + folder.children.iter().map(|child| child.files).sum::<u64>(),
        days_old: folder.children.iter().map(|child| child.days_old).min().unwrap_or(0),
        folder: Some(Box::new(folder)),
    }
}

fn sort(nodes: &mut [Node]) {
    nodes.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
}

fn days_old(meta: &Metadata, now: u64) -> u32 {
    let modified = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    modified.map_or(0, |time| (now.saturating_sub(time.as_secs()) / DAY) as u32)
}

fn age_group(days: u32) -> usize {
    match days {
        0..=30 => 0,
        31..=365 => 1,
        366..=1095 => 2,
        _ => 3,
    }
}

pub fn extension(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, end)| end.to_ascii_lowercase())
}

fn kind_of(name: &str) -> usize {
    match extension(name).as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "flv" => 0,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "bmp" | "tif" | "tiff" | "raw" | "cr2" | "nef"
        | "arw" | "dng" | "psd" | "svg" | "blend" => 1,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "aiff" => 2,
        "exe" | "msi" | "dll" | "sys" | "msix" | "appx" | "apk" | "dmg" | "pkg" | "deb" | "so" | "pak" => 3,
        "zip" | "rar" | "7z" | "gz" | "tar" | "xz" | "bz2" | "zst" | "iso" | "cab" | "img" | "vhdx" | "bak" => 4,
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "java" | "c" | "h" | "cpp" | "cs" | "go" | "html" | "css"
        | "json" | "lua" | "php" | "rb" | "sql" | "map" | "pdb" | "rlib" | "o" | "obj" | "wasm" | "pack" => 5,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" | "epub" | "odt" => 6,
        _ => 7,
    }
}

// OneDrive files that are only in the cloud report a full size but take no space here.
#[cfg(windows)]
fn size_on_this_pc(meta: &Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    if meta.is_symlink() || meta.file_attributes() & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0 {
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
pub mod tests {
    use super::*;

    pub fn file(name: &str, bytes: u64, days_old: u32) -> Node {
        Node { name: name.into(), bytes, files: 1, days_old, folder: None }
    }

    pub fn folder(name: &str, children: Vec<Node>) -> Node {
        let mut node =
            Node { name: name.into(), bytes: 0, files: 0, days_old: 0, folder: Some(Box::default()) };
        for child in children {
            assert!(node.insert(&[], child));
        }
        node
    }

    pub fn route(names: &str) -> Route {
        names.split('/').map(Into::into).collect()
    }

    #[test]
    fn scans_nested_folders_and_ignores_links() {
        let root = std::env::temp_dir().join(format!("disksand-scan-{}", std::process::id()));
        fs::create_dir_all(root.join("big/deep/deeper")).unwrap();
        fs::write(root.join("big/a.mp4"), vec![0; 1000]).unwrap();
        fs::write(root.join("big/deep/deeper/b.zip"), vec![0; 500]).unwrap();
        fs::write(root.join("small.txt"), vec![0; 300]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("big"), root.join("link")).unwrap();
        let tree = scan(&root, &Progress::default()).unwrap();
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(tree.bytes, 1800);
        assert_eq!(tree.find(&route("big/deep")).unwrap().bytes, 500);
        let mix = tree.mix();
        assert_eq!((mix.kinds[0], mix.kinds[4], mix.kinds[6]), (1000, 500, 300));
        assert_eq!(mix.ages[0], 1800);
    }

    #[test]
    fn crowded_folders_keep_the_total_right() {
        let root = std::env::temp_dir().join(format!("disksand-crowd-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        for index in 0..NAMED_FILES + 50 {
            fs::write(root.join(index.to_string()), [0; 10]).unwrap();
        }
        let tree = scan(&root, &Progress::default()).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(tree.bytes, 3500);
        assert_eq!(tree.files, 350);
        assert_eq!(tree.folder.unwrap().crumbs.files, 50);
    }

    #[test]
    fn removing_and_putting_back_changes_every_total() {
        let mut tree = folder("root", vec![folder("a", vec![folder("b", vec![file("x.mp4", 70, 0)])]), file("y", 5, 0)]);
        let before = tree.mix();
        let gone = tree.remove(&route("a/b")).unwrap();
        assert_eq!((tree.bytes, tree.files), (5, 1));
        assert_eq!(tree.mix().kinds[0], 0);
        assert!(tree.insert(&route("a"), gone));
        assert_eq!((tree.bytes, tree.files), (75, 2));
        assert_eq!(tree.mix(), before);
        assert!(tree.remove(&route("a/nope")).is_none());
        assert_eq!(tree.bytes, 75);
    }
}
