use std::path::{Path, PathBuf};

#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
pub use other::*;

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::{c_void, OsStr, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::Mutex;

    pub const BIN: &str = "Recycle Bin";
    const WM_DROPFILES: u32 = 0x0233;
    const GWLP_WNDPROC: i32 = -4;
    const MB_ICONERROR: u32 = 0x10;

    type Window = *mut c_void;

    static MINIQUAD: AtomicIsize = AtomicIsize::new(0);
    static DROPPED: Mutex<Option<PathBuf>> = Mutex::new(None);

    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(thread: u32, visit: extern "system" fn(Window, isize) -> i32, data: isize) -> i32;
        fn IsWindowVisible(window: Window) -> i32;
        fn SetWindowLongPtrW(window: Window, index: i32, value: isize) -> isize;
        fn CallWindowProcW(previous: isize, window: Window, message: u32, w: usize, l: isize) -> isize;
        fn DefWindowProcW(window: Window, message: u32, w: usize, l: isize) -> isize;
        fn MessageBoxW(window: Window, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetDiskFreeSpaceExW(folder: *const u16, free: *mut u64, total: *mut u64, all_free: *mut u64) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn DragQueryFileW(drop: usize, index: u32, path: *mut u16, length: u32) -> u32;
        fn DragFinish(drop: usize);
    }

    fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }

    pub fn choose_folder(start: Option<&Path>) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title("Choose a folder to pour");
        if let Some(start) = start {
            dialog = dialog.set_directory(start);
        }
        dialog.pick_folder()
    }

    /// Takes over dropped files, because miniquad crashes when the drop is a folder.
    pub fn accept_drops() {
        extern "system" fn hook(window: Window, _: isize) -> i32 {
            unsafe {
                if IsWindowVisible(window) != 0 && MINIQUAD.load(Ordering::SeqCst) == 0 {
                    MINIQUAD.store(SetWindowLongPtrW(window, GWLP_WNDPROC, handle as *const () as isize), Ordering::SeqCst);
                }
            }
            1
        }
        extern "system" fn handle(window: Window, message: u32, w: usize, l: isize) -> isize {
            unsafe {
                if message == WM_DROPFILES {
                    let length = DragQueryFileW(w, 0, std::ptr::null_mut(), 0) as usize;
                    let mut path = vec![0u16; length + 1];
                    DragQueryFileW(w, 0, path.as_mut_ptr(), path.len() as u32);
                    DragFinish(w);
                    *DROPPED.lock().unwrap() = Some(OsString::from_wide(&path[..length]).into());
                    return 0;
                }
                match MINIQUAD.load(Ordering::SeqCst) {
                    0 => DefWindowProcW(window, message, w, l),
                    previous => CallWindowProcW(previous, window, message, w, l),
                }
            }
        }
        unsafe { EnumThreadWindows(GetCurrentThreadId(), hook, 0) };
    }

    pub fn dropped() -> Option<PathBuf> {
        DROPPED.lock().unwrap().take()
    }

    pub fn show_in_folder(path: &Path) {
        let mut select = OsString::from("/select,\"");
        select.push(path);
        select.push("\"");
        _ = Command::new("explorer.exe").raw_arg(select).spawn();
    }

    pub fn open_folder(path: &Path) {
        _ = Command::new("explorer.exe").arg(path).spawn();
    }

    pub fn open_bin() {
        _ = Command::new("explorer.exe").arg("shell:RecycleBinFolder").spawn();
    }

    pub fn free_space(path: &Path) -> Option<u64> {
        let mut free = 0;
        let none = std::ptr::null_mut();
        let worked = unsafe { GetDiskFreeSpaceExW(wide(path).as_ptr(), &mut free, none, none) };
        (worked != 0).then_some(free)
    }

    pub fn show_crash(text: &str) {
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Disk sand").as_ptr(), MB_ICONERROR) };
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[link(name = "user32")]
        extern "system" {
            #[rustfmt::skip]
            fn CreateWindowExW(
                extended: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                parent: Window, menu: isize, instance: isize, data: isize,
            ) -> Window;
            fn SendMessageW(window: Window, message: u32, w: usize, l: isize) -> isize;
            fn DestroyWindow(window: Window) -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalAlloc(flags: u32, size: usize) -> *mut u8;
        }

        #[test]
        fn a_dropped_folder_is_opened_instead_of_crashing() {
            const VISIBLE: u32 = 0x1000_0000;
            const WIDE_NAMES: u8 = 1;
            const HEADER: usize = 20;
            let name = wide("C:\\Users\\Söme folder ✨");
            unsafe {
                let none = std::ptr::null_mut();
                let window = CreateWindowExW(0, wide("STATIC").as_ptr(), none, VISIBLE, 0, 0, 90, 90, none, 0, 0, 0);
                assert!(!window.is_null());
                accept_drops();
                let drop = GlobalAlloc(0x40, HEADER + name.len() * 2 + 2);
                *drop = HEADER as u8;
                *drop.add(16) = WIDE_NAMES;
                std::ptr::copy_nonoverlapping(name.as_ptr() as *const u8, drop.add(HEADER), name.len() * 2);
                SendMessageW(window, WM_DROPFILES, drop as usize, 0);
                DestroyWindow(window);
            }
            assert_eq!(dropped(), Some(PathBuf::from("C:\\Users\\Söme folder ✨")));
            assert_eq!(dropped(), None);
        }

        #[test]
        fn finds_the_free_space() {
            assert!(free_space(Path::new("C:\\")).unwrap() > 0);
        }
    }

    pub fn settings_folder() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|path| PathBuf::from(path).join("Disk sand"))
    }
}

#[cfg(not(windows))]
mod other {
    use super::*;
    use std::process::Command;

    pub const BIN: &str = "Trash";

    pub fn choose_folder(_: Option<&Path>) -> Option<PathBuf> {
        let picked = Command::new("zenity").args(["--file-selection", "--directory"]).output().ok()?;
        let path = PathBuf::from(String::from_utf8(picked.stdout).ok()?.trim_end());
        path.is_dir().then_some(path)
    }

    pub fn accept_drops() {}

    pub fn dropped() -> Option<PathBuf> {
        None
    }

    pub fn show_in_folder(path: &Path) {
        open_folder(path.parent().unwrap_or(path));
    }

    pub fn open_folder(path: &Path) {
        _ = Command::new("xdg-open").arg(path).spawn();
    }

    pub fn open_bin() {
        _ = Command::new("xdg-open").arg("trash:///").spawn();
    }

    pub fn free_space(_: &Path) -> Option<u64> {
        None
    }

    pub fn show_crash(text: &str) {
        eprintln!("{text}");
    }

    pub fn settings_folder() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        base.or_else(|| crate::guard::home().map(|home| home.join(".config"))).map(|base| base.join("disksand"))
    }
}
