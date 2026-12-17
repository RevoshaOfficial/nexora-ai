//! Freefall.exe: one window with the page (WebView2), a tray icon, the global
//! Ctrl+Space, one instance per sign-in. Windows only.
//!
//! Everything runs on this (the UI) thread; workers report through a channel
//! and a window message. Input from the page, the workers and the window goes
//! through one queue, handled with the controller ([`host::Host`]) borrowed
//! and no window call in between: what the controller asks for
//! ([`host::Action`]) is done after, so a window message sent while it runs
//! (WM_SIZE, WM_ACTIVATE) never finds it borrowed.

pub mod host;
pub mod launch;
pub mod mic;
pub mod overlay;
pub mod owner;
pub mod proc;
pub mod voice;
pub mod web;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
    FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowTextW,
    HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IMAGE_ICON, IsIconic, IsWindowVisible, LR_DEFAULTCOLOR, LoadCursorW,
    LoadImageW, MB_ICONERROR, MB_OK, MF_STRING, MINMAXINFO, MSG, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SW_HIDE, SW_RESTORE,
    SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_GETMINMAXINFO, WM_HOTKEY, WM_LBUTTONUP, WM_MOVE, WM_RBUTTONUP, WM_SETICON, WM_SIZE,
    WNDCLASSEXW, WS_MAXIMIZEBOX, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::app::bridge::UiMsg;
use crate::app::instance;
use host::{Action, Event, Host, Target, Wake};
use overlay::Overlay;
use web::WebView;

const WM_APP_EVENT: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const HOTKEY_ID: i32 = 1;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;
/// The window's client size in logical pixels: default, smallest, largest.
const SIZE: (i32, i32) = (420, 640);
const MIN_SIZE: (i32, i32) = (360, 560);
const MAX_SIZE: (i32, i32) = (520, 800);

enum Input {
    Ui(UiMsg),
    /// From the floating drop's page.
    Overlay(UiMsg),
    Event(Event),
    Shown(Option<String>),
    Target(Option<Target>),
    /// Ctrl+Space.
    Hotkey,
    /// Debug builds: speak this WAV file into the live session.
    #[cfg(debug_assertions)]
    Wav(std::path::PathBuf),
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static PANEL: RefCell<Option<WebView>> = const { RefCell::new(None) };
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<Input>> = const { RefCell::new(VecDeque::new()) };
    static EVENTS: RefCell<Option<Receiver<Event>>> = const { RefCell::new(None) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
    static MAIN: Cell<isize> = const { Cell::new(0) };
    static SHOW_MESSAGE: Cell<u32> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static ICON_SMALL_H: Cell<isize> = const { Cell::new(0) };
}

fn main_hwnd() -> HWND {
    HWND(MAIN.with(Cell::get) as *mut _)
}

fn push(input: Input) {
    QUEUE.with(|q| q.borrow_mut().push_back(input));
    pump();
}

/// Handle what is queued, then do what the controller asked for.
fn pump() {
    if PUMPING.with(|p| p.replace(true)) {
        return; // the outer pump goes on until the queue is empty
    }
    loop {
        EVENTS.with(|rx| {
            if let Some(rx) = rx.borrow().as_ref() {
                for e in rx.try_iter() {
                    QUEUE.with(|q| q.borrow_mut().push_back(Input::Event(e)));
                }
            }
        });
        let actions = HOST.with(|h| {
            let mut h = h.borrow_mut();
            let Some(host) = h.as_mut() else { return Vec::new() };
            while let Some(input) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
                match input {
                    Input::Ui(m) => host.on_ui(m),
                    // The overlay window's own business: no controller call.
                    Input::Overlay(UiMsg::OverlayRects { rects, shown }) => with_overlay(|o| o.set_rects(rects, shown)),
                    Input::Overlay(UiMsg::OverlayInput { open }) => with_overlay(|o| o.set_input_open(open)),
                    Input::Overlay(m) => host.on_overlay(m),
                    Input::Event(e) => host.on_event(e),
                    Input::Shown(reason) => host.shown(reason),
                    Input::Target(t) => host.set_target(t),
                    Input::Hotkey => host.hotkey(),
                    #[cfg(debug_assertions)]
                    Input::Wav(path) => host.test_wav(&path),
                }
            }
            host.take_actions()
        });
        if actions.is_empty() && QUEUE.with(|q| q.borrow().is_empty()) {
            break;
        }
        for a in actions {
            act(a);
        }
    }
    PUMPING.with(|p| p.set(false));
}

fn with_overlay(f: impl FnOnce(&mut Overlay)) {
    OVERLAY.with(|o| {
        if let Ok(mut o) = o.try_borrow_mut()
            && let Some(o) = o.as_mut()
        {
            f(o)
        }
    });
}

fn act(a: Action) {
    let hwnd = main_hwnd();
    match a {
        Action::PostOverlay(json) => {
            #[cfg(debug_assertions)]
            test_hook::record_overlay(&json);
            with_overlay(|o| o.post(&json));
        }
        Action::OverlayShow => with_overlay(|o| {
            if !o.visible {
                o.show();
                #[cfg(debug_assertions)]
                test_hook::record_overlay(&test_hook::overlay_facts(o.hwnd));
            }
        }),
        Action::OverlayHide => with_overlay(Overlay::hide),
        Action::Post(json) => {
            #[cfg(debug_assertions)]
            test_hook::record(&json);
            PANEL.with(|p| {
                if let Some(p) = p.borrow().as_ref() {
                    p.post(&json)
                }
            });
        }
        Action::Show { focus } => {
            // SAFETY: our own window.
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
            PANEL.with(|p| {
                if let Some(p) = p.borrow().as_ref() {
                    p.focus();
                    if let Some(reason) = focus {
                        let json = crate::app::bridge::HostMsg::Focus { reason }.to_json();
                        #[cfg(debug_assertions)]
                        test_hook::record(&json);
                        p.post(&json);
                    }
                }
            });
        }
        Action::Hide => {
            // SAFETY: our own window.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_HIDE) };
        }
        Action::OpenLog(path) => {
            if path.exists() {
                // SAFETY: a file path we made; ShellExecute opens it with its default app.
                unsafe {
                    ShellExecuteW(
                        Some(hwnd),
                        w!("open"),
                        &HSTRING::from(path.as_os_str()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
        }
        Action::Quit => {
            tray(hwnd, false);
            PANEL.with(|p| {
                if let Some(p) = p.borrow_mut().take() {
                    p.close();
                }
            });
            OVERLAY.with(|o| {
                if let Some(o) = o.borrow_mut().take() {
                    o.close();
                }
            });
            // SAFETY: our own window; WM_DESTROY ends the message loop.
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn instance() -> HINSTANCE {
    // SAFETY: the module handle of this program.
    HINSTANCE(unsafe { GetModuleHandleW(None) }.map(|m| m.0).unwrap_or_default())
}

/// The drop icon from Freefall.exe's resources (build.rs), at a size.
fn icon(size: i32) -> HICON {
    // SAFETY: resource 1 is the icon group build.rs put into this binary.
    unsafe {
        LoadImageW(
            Some(instance()),
            PCWSTR(std::ptr::without_provenance(1)), // MAKEINTRESOURCEW(1)
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
    .map(|h| HICON(h.0))
    .unwrap_or_default()
}

fn tray(hwnd: HWND, add: bool) {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: HICON(ICON_SMALL_H.with(Cell::get) as *mut _),
        ..Default::default()
    };
    for (d, s) in data.szTip.iter_mut().zip("Freefall".encode_utf16()) {
        *d = s;
    }
    // SAFETY: the struct is complete and lives through the call.
    let _ = unsafe { Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &data) };
}

fn tray_menu(hwnd: HWND) {
    // SAFETY: a menu we create, show and destroy here.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Open Freefall"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit Freefall"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // The menu closes when clicked elsewhere only if our window is in front.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match chosen.0 as usize {
            MENU_OPEN => push(Input::Shown(None)),
            MENU_QUIT => push(Input::Ui(UiMsg::Quit)),
            _ => {}
        }
    }
}

/// The window size for a client size in logical pixels, at `dpi`.
fn window_size(client: (i32, i32), dpi: u32) -> (i32, i32) {
    let scale = |v: i32| v * dpi as i32 / 96;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: scale(client.0),
        bottom: scale(client.1),
    };
    // SAFETY: plain computation on a local RECT.
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, style(), false, Default::default(), dpi) };
    (r.right - r.left, r.bottom - r.top)
}

fn style() -> windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE {
    WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX
}

/// The app window that was in front, unless it is ours or the shell's.
fn target_of(h: HWND) -> Option<Target> {
    if h.0.is_null() || h == main_hwnd() {
        return None;
    }
    // SAFETY: read-only queries on a window handle (it may be gone: then empty).
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(h, &mut class);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if matches!(
            class.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Progman"
                | "WorkerW"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Windows.UI.Core.CoreWindow"
                | "XamlExplorerHostIslandWindow"
        ) {
            return None;
        }
        let pid = crate::win::probe::pid_of(h);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let path = crate::win::probe::image_path(pid)?;
        let exe = std::path::Path::new(&path).file_stem()?.to_string_lossy().into_owned();
        let mut title = [0u16; 256];
        let n = GetWindowTextW(h, &mut title);
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
        let shown = if title.trim().is_empty() {
            exe.clone()
        } else {
            format!("{exe} ({})", title.trim())
        };
        Some(Target { exe, shown })
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_EVENT => {
            pump();
            return LRESULT(0);
        }
        WM_TRAY => {
            match (lparam.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP => push(Input::Shown(None)),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            // SAFETY: read-only.
            let front = unsafe { GetForegroundWindow() };
            push(Input::Target(target_of(front)));
            push(Input::Hotkey);
            return LRESULT(0);
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE {
                push(Input::Target(target_of(HWND(lparam.0 as *mut _))));
                PANEL.with(|p| {
                    if let Ok(p) = p.try_borrow()
                        && let Some(p) = p.as_ref()
                    {
                        p.focus();
                    }
                });
            }
        }
        WM_SIZE => {
            PANEL.with(|p| {
                if let Ok(p) = p.try_borrow()
                    && let Some(p) = p.as_ref()
                {
                    p.fit(hwnd);
                }
            });
        }
        WM_MOVE => {
            PANEL.with(|p| {
                if let Ok(p) = p.try_borrow()
                    && let Some(p) = p.as_ref()
                {
                    p.moved();
                }
            });
        }
        WM_GETMINMAXINFO => {
            // SAFETY: lparam is the MINMAXINFO Windows passes with this message.
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            // SAFETY: read-only.
            let dpi = match unsafe { GetDpiForWindow(hwnd) } {
                0 => 96,
                d => d,
            };
            let (w, h) = window_size(MIN_SIZE, dpi);
            info.ptMinTrackSize = POINT { x: w, y: h };
            let (w, h) = window_size(MAX_SIZE, dpi);
            info.ptMaxTrackSize = POINT { x: w, y: h };
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            // SAFETY: lparam is the suggested RECT Windows passes with this message.
            let r = unsafe { &*(lparam.0 as *const RECT) };
            // SAFETY: our own window.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            return LRESULT(0);
        }
        WM_CLOSE => {
            // Closing hides to the tray; Quit (tray menu, settings) ends Freefall.
            push(Input::Ui(UiMsg::Hide));
            return LRESULT(0);
        }
        #[cfg(debug_assertions)]
        windows::Win32::UI::WindowsAndMessaging::WM_TIMER if wparam.0 == test_hook::TIMER => {
            test_hook::poll();
            return LRESULT(0);
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        m if m != 0 && m == SHOW_MESSAGE.with(Cell::get) => {
            push(Input::Shown(None));
            return LRESULT(0);
        }
        m if m != 0 && m == TASKBAR_CREATED.with(Cell::get) => tray(hwnd, true),
        _ => {}
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn fail(text: &str) -> i32 {
    // SAFETY: a modal message box with our own strings.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(format!("Freefall could not start.\n\n{text}")),
            w!("Freefall"),
            MB_OK | MB_ICONERROR,
        );
    }
    1
}

fn system_dark() -> bool {
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: reads one DWORD into a local.
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    ok.is_ok() && value == 0
}

/// The app. Returns the process exit code.
pub fn run() -> i32 {
    // SAFETY: process-wide settings before any window; COM for WebView2 on this thread.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let class = HSTRING::from(instance::WINDOW_CLASS);
    // One per sign-in: a second launch shows the first one's window.
    // SAFETY: a named mutex held (never closed) for the life of the process.
    let _mutex = unsafe { CreateMutexW(None, true, &HSTRING::from(instance::MUTEX)) };
    // SAFETY: reads this thread's last error, set by CreateMutexW.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: plain lookups and a posted message.
        unsafe {
            if let Ok(first) = FindWindowW(&class, PCWSTR::null()) {
                let show = RegisterWindowMessageW(&HSTRING::from(instance::SHOW_MESSAGE));
                let _ = PostMessageW(Some(first), show, WPARAM(0), LPARAM(0));
                let _ = SetForegroundWindow(first);
            }
        }
        return 0;
    }

    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let data_dir = local.join("Freefall");
    let install_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();

    // SAFETY: registering and creating our own window class and window.
    let hwnd = unsafe {
        SHOW_MESSAGE.with(|m| m.set(RegisterWindowMessageW(&HSTRING::from(instance::SHOW_MESSAGE))));
        TASKBAR_CREATED.with(|m| m.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
        let small = icon(GetSystemMetrics(SM_CXSMICON));
        let big = icon(GetSystemMetrics(SM_CXICON));
        ICON_SMALL_H.with(|c| c.set(small.0 as isize));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance(),
            hIcon: big,
            hIconSm: small,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return fail("could not register the window");
        }
        let dpi = GetDpiForSystem();
        let (w, h) = window_size(SIZE, dpi);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            &class,
            w!("Freefall"),
            style(),
            x.max(0),
            y.max(0),
            w,
            h,
            None,
            None,
            Some(instance()),
            None,
        ) else {
            return fail("could not create the window");
        };
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_BIG as usize)),
            Some(LPARAM(big.0 as isize)),
        );
        let _ = SendMessageW(
            hwnd,
            WM_SETICON,
            Some(WPARAM(ICON_SMALL as usize)),
            Some(LPARAM(small.0 as isize)),
        );
        // Windows 11: rounded corners, and a dark title bar in dark mode.
        let round: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const u32 as *const _,
            4,
        );
        let dark: u32 = system_dark().into();
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const u32 as *const _, 4);
        hwnd
    };
    MAIN.with(|m| m.set(hwnd.0 as isize));

    let env = match web::environment(&data_dir.join("WebView2")) {
        Ok(env) => env,
        Err(e) => return fail(&e),
    };
    let panel = WebView::new(&env, hwnd, "index.html", false, |json| {
        #[cfg(debug_assertions)]
        test_hook::record_page(&json);
        if let Some(m) = UiMsg::parse(&json) {
            push(Input::Ui(m));
        }
    });
    match panel {
        Ok(p) => PANEL.with(|c| *c.borrow_mut() = Some(p)),
        Err(e) => return fail(&e),
    }
    // The floating drop, hidden until a live session starts. Without it the
    // app still works; a session then says it cannot start.
    let overlay = Overlay::create(&env, instance(), |json| {
        #[cfg(debug_assertions)]
        test_hook::record_overlay_page(&json);
        if let Some(m) = UiMsg::parse(&json) {
            // Consent and the speech download count from the panel only.
            if !matches!(m, UiMsg::GiveConsent | UiMsg::InstallSpeech | UiMsg::StartSession) {
                push(Input::Overlay(m));
            }
        }
    });
    if let Ok(o) = overlay {
        OVERLAY.with(|c| *c.borrow_mut() = Some(o));
    }

    let (tx, rx) = mpsc::channel();
    EVENTS.with(|e| *e.borrow_mut() = Some(rx));
    let raw = hwnd.0 as isize;
    let wake = Wake {
        tx,
        post: Arc::new(move || {
            // SAFETY: posting to our window from any thread is allowed.
            let _ = unsafe { PostMessageW(Some(HWND(raw as *mut _)), WM_APP_EVENT, WPARAM(0), LPARAM(0)) };
        }),
    };
    HOST.with(|h| *h.borrow_mut() = Some(Host::new(install_dir, data_dir, wake)));

    // SAFETY: our own window.
    unsafe {
        tray(hwnd, true);
        if RegisterHotKey(Some(hwnd), HOTKEY_ID, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32).is_err() {
            // Another program holds Ctrl+Space: the tray and the Start menu still open Freefall.
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    #[cfg(debug_assertions)]
    test_hook::start(hwnd);

    let mut msg = MSG::default();
    // SAFETY: the standard message loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // The brain's job closes with the controller: the brain ends with us.
    HOST.with(|h| h.borrow_mut().take());
    0
}

/// Debug builds only: FREEFALL_APP_TEST_DIR lets the on-screen tests drive
/// the app. Every message to the page is appended to `host.jsonl`; lines
/// appended to `inject.jsonl` are handled as messages from the page. Not
/// compiled into release builds.
#[cfg(debug_assertions)]
mod test_hook {
    use std::cell::{Cell, RefCell};
    use std::io::Write;
    use std::path::PathBuf;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::SetTimer;

    use super::{Input, push};
    use crate::app::bridge::UiMsg;

    pub const TIMER: usize = 0x7E57;

    thread_local! {
        static DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
        static READ: Cell<usize> = const { Cell::new(0) };
    }

    pub fn start(hwnd: HWND) {
        let Some(dir) = std::env::var_os("FREEFALL_APP_TEST_DIR").map(PathBuf::from) else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        DIR.with(|d| *d.borrow_mut() = Some(dir));
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(hwnd), TIMER, 200, None) };
    }

    /// What the host posted to the panel page, one JSON line each.
    pub fn record(json: &str) {
        append("host.jsonl", json);
    }

    /// Only the type of what the page sent: a saveKey message carries a key.
    pub fn record_page(json: &str) {
        append("page.jsonl", &type_only(json));
    }

    /// What the host posted to the floating drop.
    pub fn record_overlay(json: &str) {
        append("overlay.jsonl", json);
    }

    /// The type of what the floating drop's page sent.
    pub fn record_overlay_page(json: &str) {
        append("overlay-page.jsonl", &type_only(json));
    }

    fn type_only(json: &str) -> String {
        let kind = serde_json::from_str::<serde_json::Value>(json)
            .ok()
            .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_owned))
            .unwrap_or_default();
        serde_json::json!({ "type": kind }).to_string()
    }

    /// The overlay window as the system sees it, for the tests.
    pub fn overlay_facts(hwnd: HWND) -> String {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowDisplayAffinity, GetWindowLongPtrW};
        let mut affinity = 0u32;
        // SAFETY: plain reads of our own window.
        let ex = unsafe {
            let _ = GetWindowDisplayAffinity(hwnd, &mut affinity);
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
        };
        serde_json::json!({ "type": "_overlay", "hwnd": hwnd.0 as isize, "affinity": affinity, "exstyle": ex })
            .to_string()
    }

    fn append(name: &str, line: &str) {
        DIR.with(|d| {
            if let Some(dir) = d.borrow().as_ref()
                && let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(name))
            {
                let _ = writeln!(f, "{line}");
            }
        });
    }

    pub fn poll() {
        let Some(path) = DIR.with(|d| d.borrow().as_ref().map(|d| d.join("inject.jsonl"))) else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let done = READ.with(Cell::get);
        if text.len() <= done || !text.ends_with('\n') {
            return;
        }
        READ.with(|r| r.set(text.len()));
        for line in text[done..].lines().filter(|l| !l.trim().is_empty()) {
            let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            match v.get("type").and_then(|t| t.as_str()) {
                // Ctrl+Space without pressing it.
                Some("_hotkey") => push(Input::Hotkey),
                // Speech without a microphone: a WAV file into the voice detector.
                Some("_wav") => {
                    if let Some(path) = v.get("path").and_then(|p| p.as_str()) {
                        push(Input::Wav(PathBuf::from(path)));
                    }
                }
                // Screenshots of the drop: capture exclusion off, then on.
                Some("_capturable") => {
                    let on = v.get("on").and_then(|o| o.as_bool()).unwrap_or(false);
                    super::with_overlay(|o| o.set_capturable(on));
                }
                _ => {
                    if let Some(m) = UiMsg::parse(line) {
                        if v.get("_from").and_then(|f| f.as_str()) == Some("overlay") {
                            push(Input::Overlay(m));
                        } else {
                            push(Input::Ui(m));
                        }
                    }
                }
            }
        }
    }
}
