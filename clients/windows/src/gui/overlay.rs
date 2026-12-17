//! The floating drop: `ui/overlay.html` in a second WebView2 window at the top
//! centre of the monitor in use. Topmost, never in the taskbar or Alt+Tab,
//! never activated by a click (WS_EX_NOACTIVATE) except while its text field
//! is open, and left out of screen capture (WDA_EXCLUDEFROMCAPTURE), so the
//! agent never sees it. Only what the page draws is shown and clickable: the
//! window's region is the page's drawn areas, so everywhere else clicks go to
//! the app below.

use std::cell::Cell;

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, HRGN, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, HWND_TOPMOST,
    MA_NOACTIVATE, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetForegroundWindow,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WM_MOUSEACTIVATE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::web::WebView;
use crate::app::bridge::Rect;
use crate::app::instance;

/// The overlay's size in CSS pixels (the contract asks for 460 x 260 at least).
pub const CSS_SIZE: (i32, i32) = (480, 300);
/// Room around each drawn area for its shadow, in CSS pixels.
const SHADOW: f64 = 10.0;
const CORNER: f64 = 24.0;

thread_local! {
    /// The text field is open: a click may activate the overlay.
    static INPUT_OPEN: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE && !INPUT_OPEN.with(Cell::get) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    // SAFETY: the default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub struct Overlay {
    pub hwnd: HWND,
    view: WebView,
    /// The page's drawn areas and buttons, in CSS pixels.
    shown: Vec<Rect>,
    clickable: Vec<Rect>,
    pub visible: bool,
}

impl Overlay {
    /// The window and its page, hidden. `on_message` gets the page's messages.
    pub fn create(
        env: &ICoreWebView2Environment,
        instance: HINSTANCE,
        on_message: impl FnMut(String) + 'static,
    ) -> Result<Overlay, String> {
        let class = HSTRING::from(instance::OVERLAY_CLASS);
        // SAFETY: registering our own class (a second time fails harmlessly)
        // and creating a window of it.
        let hwnd = unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                &class,
                w!("Freefall"),
                WS_POPUP,
                0,
                0,
                CSS_SIZE.0,
                CSS_SIZE.1,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|e| format!("overlay window: {e}"))?
        };
        exclude_from_capture(hwnd, true);
        let view = match WebView::new(env, hwnd, "overlay.html", true, on_message) {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: the window we just made, unused.
                let _ = unsafe { DestroyWindow(hwnd) };
                return Err(e);
            }
        };
        let mut o = Overlay {
            hwnd,
            view,
            shown: Vec::new(),
            clickable: Vec::new(),
            visible: false,
        };
        o.apply_region();
        Ok(o)
    }

    pub fn post(&self, json: &str) {
        self.view.post(json);
    }

    /// At the top centre of the monitor the pointer is on, then shown without
    /// taking focus.
    pub fn show(&mut self) {
        let mut cursor = POINT::default();
        // SAFETY: plain queries and placing our own window.
        unsafe {
            let _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut dpi_y) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let scale = f64::from(dpi.max(96)) / 96.0;
            let (w, h) = (
                (f64::from(CSS_SIZE.0) * scale).round() as i32,
                (f64::from(CSS_SIZE.1) * scale).round() as i32,
            );
            let work = info.rcWork;
            let x = work.left + (work.right - work.left - w) / 2;
            let y = work.top + (8.0 * scale) as i32;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.view.fit(self.hwnd);
        self.view.moved();
        self.visible = true;
        self.apply_region();
    }

    pub fn hide(&mut self) {
        self.set_input_open(false);
        // SAFETY: our own window.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.visible = false;
    }

    /// The page's areas changed (overlayRects).
    pub fn set_rects(&mut self, clickable: Vec<Rect>, shown: Vec<Rect>) {
        self.clickable = clickable;
        self.shown = shown;
        self.apply_region();
    }

    /// The text field opened or closed: only then may the overlay take focus.
    pub fn set_input_open(&mut self, open: bool) {
        INPUT_OPEN.with(|c| c.set(open));
        // SAFETY: our own window's extended style.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let no_activate = WS_EX_NOACTIVATE.0 as isize;
            let style = if open {
                style & !no_activate
            } else {
                style | no_activate
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style);
            if open && self.visible {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        if open {
            self.view.focus();
        }
    }

    /// Show and accept clicks only where the page draws: the window region is
    /// the drawn areas (with room for their shadows) and the buttons.
    fn apply_region(&self) {
        // SAFETY: our own window; the region goes to the system on success,
        // and the parts are deleted after combining.
        unsafe {
            let scale = f64::from(GetDpiForWindow(self.hwnd).max(96)) / 96.0;
            let all = CreateRectRgn(0, 0, 0, 0);
            let px = |v: f64| (v * scale).round() as i32;
            let shown = self.shown.iter().map(|r| (r, SHADOW));
            let clickable = self.clickable.iter().map(|r| (r, 0.0));
            for (r, pad) in shown.chain(clickable) {
                let part: HRGN = CreateRoundRectRgn(
                    px(r.x - pad),
                    px(r.y - pad),
                    px(r.x + r.w + pad) + 1,
                    px(r.y + r.h + pad) + 1,
                    px(CORNER + pad),
                    px(CORNER + pad),
                );
                CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            if SetWindowRgn(self.hwnd, Some(all), true) == 0 {
                let _ = DeleteObject(all.into());
            }
        }
    }

    /// Debug builds' screenshot tests only: capture exclusion off and on again.
    #[cfg(debug_assertions)]
    pub fn set_capturable(&self, on: bool) {
        exclude_from_capture(self.hwnd, !on);
    }

    pub fn close(&self) {
        self.view.close();
        // SAFETY: our own window, not used after this.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

fn exclude_from_capture(hwnd: HWND, exclude: bool) {
    // SAFETY: our own window. On Windows before 10 2004 this fails; the
    // overlay is then visible to capture, which the brain's frames show.
    let _ = unsafe { SetWindowDisplayAffinity(hwnd, if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
}
