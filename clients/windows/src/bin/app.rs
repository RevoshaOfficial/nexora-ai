//! Freefall.exe: the app window (WebView2), the tray icon and the hidden
//! brain. No console window: the Windows GUI subsystem.
#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    std::process::exit(freefall_windows::gui::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Freefall.exe is the Windows app; it runs on Windows only");
    std::process::exit(2);
}
