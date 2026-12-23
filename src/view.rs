use crate::guard::Guard;
use crate::tree::{extension, Mix, Node, Route};
use std::path::{Path, PathBuf};

pub const PILES: usize = 12;
const BIGGEST: usize = PILES * 5;
const OLD_INSTALLER_DAYS: u32 = 90;
const OLD_PARTIAL_DAYS: u32 = 7;
const LEFTOVERS: &str = "That's many small things together. Double-click to spread them out";
const CRUMBS: &str = "These are tiny files, too many to show one by one";

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Folder(Route),
    Biggest,
    Junk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub kind: Kind,
    pub skip: usize,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub route: Option<Route>,
    pub bytes: u64,
    pub files: u64,
    pub is_folder: bool,
    pub mix: Mix,
    pub locked: Option<&'static str>,
    pub note: Option<&'static str>,
    pub opens_more: bool,
}

pub fn full_path(root: &Path, route: &[Box<str>]) -> PathBuf {
    route.iter().fold(root.to_path_buf(), |path, name| path.join(&**name))
}

pub fn entries(tree: &Node, root: &Path, view: &View, guard: &Guard) -> Vec<Entry> {
    let mut found: Vec<(Route, &Node, Option<&'static str>)> = Vec::new();
    let mut leftovers = Entry {
        name: String::new(),
        route: None,
        bytes: 0,
        files: 0,
        is_folder: false,
        mix: Mix::default(),
        locked: Some(CRUMBS),
        note: None,
        opens_more: false,
    };
    match &view.kind {
        Kind::Folder(route) => {
            let Some(folder) = tree.find(route).and_then(|node| node.folder.as_ref()) else { return Vec::new() };
            for child in &folder.children {
                found.push((joined(route, &child.name), child, None));
            }
            leftovers.bytes = folder.crumbs.bytes;
            leftovers.files = folder.crumbs.files;
            leftovers.mix = folder.crumbs.mix;
        }
        Kind::Biggest => {
            collect_files(tree, &mut Vec::new(), &mut found);
            found.sort_by_key(|(_, node, _)| std::cmp::Reverse(node.bytes));
            found.truncate(BIGGEST);
        }
        Kind::Junk => {
            if !in_hidden_folder(root) {
                collect_junk(tree, root, &mut Vec::new(), &mut found);
            }
            found.retain(|(route, ..)| guard.refuses(&full_path(root, route)).is_none());
            found.sort_by_key(|(_, node, _)| std::cmp::Reverse(node.bytes));
        }
    }
    found.retain(|(_, node, _)| node.bytes > 0);

    let in_folder = matches!(view.kind, Kind::Folder(_));
    let mut piles: Vec<Entry> = found
        .iter()
        .skip(view.skip)
        .take(PILES)
        .map(|(route, node, note)| Entry {
            name: if in_folder || node.folder.is_none() { node.name.to_string() } else { with_parent(root, route) },
            locked: guard.refuses(&full_path(root, route)),
            route: Some(route.clone()),
            bytes: node.bytes,
            files: node.files,
            is_folder: node.folder.is_some(),
            mix: node.mix(),
            note: *note,
            opens_more: false,
        })
        .collect();

    let more = found.iter().skip(view.skip + PILES);
    for (_, node, _) in more {
        leftovers.bytes += node.bytes;
        leftovers.files += 1;
        let mix = node.mix();
        leftovers.mix.kinds.iter_mut().zip(mix.kinds).for_each(|(a, b)| *a += b);
        leftovers.mix.ages.iter_mut().zip(mix.ages).for_each(|(a, b)| *a += b);
        leftovers.opens_more = true;
        leftovers.locked = Some(LEFTOVERS);
    }
    if leftovers.bytes > 0 {
        leftovers.name = format!("{} smaller things", leftovers.files);
        piles.push(leftovers);
    }
    piles
}

fn joined(route: &[Box<str>], name: &str) -> Route {
    route.iter().cloned().chain([name.into()]).collect()
}

fn with_parent(root: &Path, route: &[Box<str>]) -> String {
    let path = full_path(root, route);
    let parent = path.parent().and_then(Path::file_name).map(|name| name.to_string_lossy());
    let name = route.last().map_or("", |name| &**name);
    parent.map_or(name.to_string(), |parent| format!("{parent}: {name}"))
}

fn collect_files<'a>(node: &'a Node, route: &mut Route, found: &mut Vec<(Route, &'a Node, Option<&'static str>)>) {
    let Some(folder) = &node.folder else { return };
    for child in &folder.children {
        // Children are sorted, so nothing after this one can make the list either.
        if found.len() >= BIGGEST && child.bytes <= found[BIGGEST - 1].1.bytes {
            break;
        }
        if child.folder.is_some() {
            route.push(child.name.clone());
            collect_files(child, route, found);
            route.pop();
        } else {
            let place = found.partition_point(|(_, other, _)| other.bytes >= child.bytes);
            found.insert(place, (joined(route, &child.name), child, None));
            found.truncate(BIGGEST);
        }
    }
}

fn collect_junk<'a>(
    node: &'a Node,
    root: &Path,
    route: &mut Route,
    found: &mut Vec<(Route, &'a Node, Option<&'static str>)>,
) {
    let Some(folder) = &node.folder else { return };
    let in_downloads = full_path(root, route)
        .components()
        .any(|part| part.as_os_str().to_string_lossy().eq_ignore_ascii_case("downloads"));
    for child in &folder.children {
        if let Some(note) = junk_note(child, &folder.children, in_downloads) {
            found.push((joined(route, &child.name), child, Some(note)));
        } else if child.folder.is_some() && !child.name.starts_with('.') {
            route.push(child.name.clone());
            collect_junk(child, root, route, found);
            route.pop();
        }
    }
}

// Apps keep their own node_modules, so a lock file beside it must show that this is someone's project.
fn junk_note(node: &Node, beside: &[Node], in_downloads: bool) -> Option<&'static str> {
    let has = |names: &[&str]| beside.iter().any(|other| names.contains(&&*other.name));
    if node.folder.is_some() {
        return match &*node.name {
            "node_modules" if has(&["package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "bun.lockb"]) => {
                Some("Your package manager can download this again")
            }
            "target" if has(&["Cargo.toml"]) => Some("Cargo can build this again"),
            ".next" | ".nuxt" | ".parcel-cache" | ".turbo" | ".svelte-kit" if has(&["package.json"]) => {
                Some("Your project can build this again")
            }
            "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => Some("Python makes this again by itself"),
            _ => None,
        };
    }
    match extension(&node.name).as_str() {
        "crdownload" | "part" | "partial" if node.days_old > OLD_PARTIAL_DAYS => Some("A download that never finished"),
        "exe" | "msi" | "msix" | "dmg" | "pkg" | "deb" if in_downloads && node.days_old > OLD_INSTALLER_DAYS => {
            Some("An old installer. You may be able to download it again")
        }
        "dmp" | "mdmp" => Some("A crash report"),
        _ => None,
    }
}

fn in_hidden_folder(path: &Path) -> bool {
    path.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        name.starts_with('.') && name.len() > 2
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::{file, folder, route};

    fn list(tree: &Node, kind: Kind, skip: usize) -> Vec<Entry> {
        entries(tree, Path::new("/data"), &View { kind, skip }, &Guard::new())
    }

    #[test]
    fn leftovers_can_be_spread_out_until_nothing_is_hidden() {
        let tree = folder("root", (1..=30).map(|n| file(&format!("f{n}"), n, 0)).collect());
        let mut seen = 0;
        for skip in [0, 12, 24] {
            let piles = list(&tree, Kind::Folder(vec![]), skip);
            seen += piles.iter().filter(|pile| pile.route.is_some()).count();
            assert_eq!(piles.iter().any(|pile| pile.opens_more), skip < 24);
        }
        assert_eq!(seen, 30);
        let first = list(&tree, Kind::Folder(vec![]), 0);
        assert_eq!(first.iter().map(|pile| pile.bytes).sum::<u64>(), tree.bytes);
        assert!(first.last().unwrap().locked.is_some());
    }

    #[test]
    fn finds_the_biggest_files_anywhere() {
        let deep = (0..80).map(|n| file(&format!("deep{n}"), 100 + n, 0)).collect();
        let tree = folder("root", vec![folder("a", vec![folder("b", deep)]), file("top", 150, 0), file("tiny", 1, 0)]);
        let piles = list(&tree, Kind::Biggest, 0);
        assert_eq!(piles[0].name, "deep79");
        assert_eq!(piles[0].route, Some(route("a/b/deep79")));
        assert!(piles.windows(2).take(PILES - 1).all(|pair| pair[0].bytes >= pair[1].bytes));
    }

    #[test]
    fn junk_is_only_what_can_be_made_again() {
        let modules = || folder("node_modules", vec![file("m", 50, 0)]);
        let tree = folder(
            "root",
            vec![
                folder("site", vec![modules(), file("package-lock.json", 1, 0)]),
                folder("some app", vec![modules(), file("package.json", 1, 0)]),
                folder(".vscode", vec![folder("ext", vec![modules(), file("package-lock.json", 1, 0)])]),
                folder("tool", vec![folder("target", vec![file("x", 40, 0)]), file("Cargo.toml", 1, 0)]),
                folder("game", vec![folder("target", vec![file("x", 40, 0)])]),
                folder("Downloads", vec![file("old.exe", 30, 200), file("new.exe", 30, 2), file("photo.jpg", 9, 900)]),
                file("portable.exe", 30, 900),
            ],
        );
        let names: Vec<String> = list(&tree, Kind::Junk, 0).into_iter().map(|pile| pile.name).collect();
        assert_eq!(names, ["site: node_modules", "tool: target", "old.exe"]);
    }
}
