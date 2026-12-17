//! `open "name"` on this PC: the rules are in [`crate::app::open`]; this
//! finds the folders it looks in and opens what it resolved with the shell's
//! "open" verb, with no arguments (never a command line).

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_Public, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{GUID, HSTRING, PCWSTR, w};

use crate::app::open::{self, OpenEnv, OpenTarget};

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the returned string is ours to free with CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

pub struct WinOpenEnv;

impl OpenEnv for WinOpenEnv {
    fn home(&self) -> PathBuf {
        known(&FOLDERID_Profile)
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_default()
    }

    fn known_folder(&self, name: &str) -> Option<PathBuf> {
        let id = match name {
            "home" | "home folder" => return Some(self.home()),
            "desktop" => FOLDERID_Desktop,
            "documents" => FOLDERID_Documents,
            "downloads" => FOLDERID_Downloads,
            "pictures" => FOLDERID_Pictures,
            "music" => FOLDERID_Music,
            "videos" | "movies" => FOLDERID_Videos,
            "public" => FOLDERID_Public,
            _ => return None,
        };
        known(&id)
    }

    fn is_dir(&self, p: &Path) -> bool {
        // A real folder: not a link or junction to somewhere else.
        std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
    }

    fn is_file(&self, p: &Path) -> bool {
        p.is_file()
    }

    fn list(&self, dir: &Path) -> Vec<(String, bool)> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|e| {
                let is_dir = e.file_type().ok()?.is_dir();
                Some((e.file_name().into_string().ok()?, is_dir))
            })
            .collect()
    }

    fn start_menus(&self) -> Vec<PathBuf> {
        let programs = |root: Option<std::ffi::OsString>| {
            root.map(|r| PathBuf::from(r).join(r"Microsoft\Windows\Start Menu\Programs"))
        };
        [
            programs(std::env::var_os("ProgramData")),
            programs(std::env::var_os("APPDATA")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn system32(&self) -> PathBuf {
        let windir = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        windir.join("System32")
    }
}

/// Open `name` (an `open "..."` line). Returns how, for the command result.
pub fn open(name: &str) -> Result<String, String> {
    let target = open::resolve(name, &WinOpenEnv)?;
    let what: HSTRING = match &target {
        OpenTarget::Folder(p) | OpenTarget::App(p) => HSTRING::from(p.as_os_str()),
        OpenTarget::Link(url) => HSTRING::from(url.as_str()),
    };
    // The app it starts may come to the front (Freefall got Ctrl+Space or
    // the user's request, so it may pass that on); without this it opens
    // behind the window the user works in.
    // SAFETY: a plain permission call.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    // SAFETY: plain strings; no parameters, so nothing from the model becomes
    // a command line.
    let done = unsafe { ShellExecuteW(None, w!("open"), &what, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if done.0 as isize <= 32 {
        return Err(format!(
            "open_failed: Windows could not open it (code {})",
            done.0 as isize
        ));
    }
    Ok(match target {
        OpenTarget::Folder(_) => "shell-open-folder",
        OpenTarget::App(_) => "shell-open-app",
        OpenTarget::Link(_) => "shell-open-link",
    }
    .into())
}
