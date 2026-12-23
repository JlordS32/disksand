use std::path::PathBuf;

#[cfg(windows)]
pub const BIN: &str = "Recycle Bin";
#[cfg(not(windows))]
pub const BIN: &str = "Trash";

#[cfg(windows)]
pub fn choose_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().set_title("Choose a folder to pour").pick_folder()
}

#[cfg(not(windows))]
pub fn choose_folder() -> Option<PathBuf> {
    None
}

// miniquad accepts dropped files and crashes when the drop is a folder.
#[cfg(windows)]
pub fn refuse_dropped_files() {
    type Window = *mut std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(thread: u32, visit: extern "system" fn(Window, isize) -> i32, data: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn DragAcceptFiles(window: Window, accept: i32);
    }

    extern "system" fn refuse(window: Window, _: isize) -> i32 {
        unsafe { DragAcceptFiles(window, 0) };
        1
    }

    unsafe { EnumThreadWindows(GetCurrentThreadId(), refuse, 0) };
}

#[cfg(not(windows))]
pub fn refuse_dropped_files() {}
