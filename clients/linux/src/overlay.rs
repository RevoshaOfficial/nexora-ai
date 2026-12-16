//! Safe Rust wrapper around the native Wayland `zwlr_layer_shell_v1` Companion & Draw Overlay.
//!
//! Built with `--features kde` on Linux; degrades cleanly to a no-op stub on headless
//! or non-Linux builds so every unit test continues to pass everywhere.

use std::sync::mpsc::{Receiver, Sender, channel};

use crate::draw::{DrawItem, DrawShape};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayAction {
    Confirm { id: String, approved: bool },
    DismissAnswer,
}

#[cfg(all(target_os = "linux", feature = "kde"))]
mod imp {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};

    #[repr(C)]
    struct FfDrawItem {
        shape: c_int,
        pts: *const c_double,
        n_pts: c_int,
        w: c_double,
        h: c_double,
        step: c_int,
        text: *const c_char,
        r: c_double,
        g: c_double,
        b: c_double,
        a: c_double,
        width: c_double,
        straight: bool,
    }

    type ClickCb = extern "C" fn(c_int, *const c_char, *mut c_void);

    unsafe extern "C" {
        fn ff_overlay_start(cb: ClickCb, userdata: *mut c_void) -> *mut c_void;
        fn ff_overlay_stop(ptr: *mut c_void);
        fn ff_overlay_set_companion(
            ptr: *mut c_void,
            visible: c_int,
            tx: c_double,
            ty: c_double,
            listening: c_int,
            audio_level: c_double,
            status: *const c_char,
            detail: *const c_char,
        );
        fn ff_overlay_set_confirm(
            ptr: *mut c_void,
            active: c_int,
            id: *const c_char,
            summary: *const c_char,
            fraction: c_double,
        );
        fn ff_overlay_set_answer(ptr: *mut c_void, active: c_int, text: *const c_char);
        fn ff_overlay_set_drawings(ptr: *mut c_void, items: *const FfDrawItem, n_items: c_int);
    }

    extern "C" fn on_click_trampoline(action: c_int, id: *const c_char, userdata: *mut c_void) {
        if userdata.is_null() {
            return;
        }
        let tx = unsafe { &*(userdata as *const Sender<OverlayAction>) };
        let id_str = if id.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned()
        };
        let ev = match action {
            1 => OverlayAction::Confirm {
                id: id_str,
                approved: true,
            },
            2 => OverlayAction::Confirm {
                id: id_str,
                approved: false,
            },
            3 => OverlayAction::DismissAnswer,
            _ => return,
        };
        let _ = tx.send(ev);
    }

    fn shape_code(s: DrawShape) -> c_int {
        match s {
            DrawShape::Point => 0,
            DrawShape::Box => 1,
            DrawShape::Highlight => 2,
            DrawShape::Circle => 3,
            DrawShape::Ellipse => 4,
            DrawShape::Line => 5,
            DrawShape::Arrow => 6,
            DrawShape::Stroke | DrawShape::Pen => 7,
            DrawShape::Marker => 8,
            DrawShape::Step => 9,
            DrawShape::Label => 10,
            DrawShape::Card => 11,
            DrawShape::Text => 12,
            DrawShape::Answer => 13,
            DrawShape::Erase | DrawShape::Clear => -1,
        }
    }

    pub struct Overlay {
        ptr: *mut c_void,
        cb_box: *mut Sender<OverlayAction>,
        rx: Receiver<OverlayAction>,
    }

    unsafe impl Send for Overlay {}

    impl Overlay {
        pub fn start() -> Result<Self, String> {
            let (tx, rx) = channel();
            let cb_box = Box::into_raw(Box::new(tx));
            let ptr = unsafe { ff_overlay_start(on_click_trampoline, cb_box as *mut c_void) };
            if ptr.is_null() {
                unsafe {
                    drop(Box::from_raw(cb_box));
                }
                return Err("Wayland layer-shell overlay unavailable (not Wayland or compositor lacks zwlr_layer_shell_v1)".into());
            }
            Ok(Self { ptr, cb_box, rx })
        }

        pub fn poll_actions(&self) -> Vec<OverlayAction> {
            let mut out = Vec::new();
            while let Ok(a) = self.rx.try_recv() {
                out.push(a);
            }
            out
        }

        pub fn set_companion(
            &self,
            visible: bool,
            target: Option<[f64; 2]>,
            listening: bool,
            audio_level: f64,
            status: &str,
            detail: &str,
        ) {
            let (tx, ty) = target.map(|p| (p[0], p[1])).unwrap_or((-1.0, -1.0));
            let c_status = CString::new(status.replace('\0', "")).unwrap_or_default();
            let c_detail = CString::new(detail.replace('\0', "")).unwrap_or_default();
            unsafe {
                ff_overlay_set_companion(
                    self.ptr,
                    visible as c_int,
                    tx,
                    ty,
                    listening as c_int,
                    audio_level,
                    c_status.as_ptr(),
                    c_detail.as_ptr(),
                );
            }
        }

        pub fn set_confirm(&self, active: bool, id: &str, summary: &str, fraction: f64) {
            let c_id = CString::new(id.replace('\0', "")).unwrap_or_default();
            let c_sum = CString::new(summary.replace('\0', "")).unwrap_or_default();
            unsafe {
                ff_overlay_set_confirm(self.ptr, active as c_int, c_id.as_ptr(), c_sum.as_ptr(), fraction);
            }
        }

        pub fn set_answer(&self, active: bool, text: &str) {
            let c_text = CString::new(text.replace('\0', "")).unwrap_or_default();
            unsafe {
                ff_overlay_set_answer(self.ptr, active as c_int, c_text.as_ptr());
            }
        }

        pub fn set_drawings(&self, items: &[DrawItem]) {
            let mut flat_pts: Vec<Vec<c_double>> = Vec::with_capacity(items.len());
            let mut c_texts: Vec<Option<CString>> = Vec::with_capacity(items.len());
            for it in items {
                let mut pts = Vec::with_capacity(it.points.len() * 2);
                for p in &it.points {
                    pts.push(p[0]);
                    pts.push(p[1]);
                }
                flat_pts.push(pts);
                c_texts.push(it.text.as_ref().and_then(|s| CString::new(s.replace('\0', "")).ok()));
            }
            let mut ffi_items: Vec<FfDrawItem> = Vec::with_capacity(items.len());
            for (i, it) in items.iter().enumerate() {
                let sc = shape_code(it.shape);
                if sc < 0 {
                    continue;
                }
                ffi_items.push(FfDrawItem {
                    shape: sc,
                    pts: if flat_pts[i].is_empty() {
                        std::ptr::null()
                    } else {
                        flat_pts[i].as_ptr()
                    },
                    n_pts: it.points.len() as c_int,
                    w: it.size[0],
                    h: it.size[1],
                    step: it.step.unwrap_or(0) as c_int,
                    text: c_texts[i].as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                    r: it.color[0],
                    g: it.color[1],
                    b: it.color[2],
                    a: it.color[3] * it.alpha,
                    width: it.width,
                    straight: it.straight,
                });
            }
            unsafe {
                ff_overlay_set_drawings(
                    self.ptr,
                    if ffi_items.is_empty() {
                        std::ptr::null()
                    } else {
                        ffi_items.as_ptr()
                    },
                    ffi_items.len() as c_int,
                );
            }
        }
    }

    impl Drop for Overlay {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                unsafe {
                    ff_overlay_stop(self.ptr);
                }
                self.ptr = std::ptr::null_mut();
            }
            if !self.cb_box.is_null() {
                unsafe {
                    drop(Box::from_raw(self.cb_box));
                }
                self.cb_box = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(not(all(target_os = "linux", feature = "kde")))]
mod imp {
    use super::*;

    pub struct Overlay {
        _rx: Receiver<OverlayAction>,
        _tx: Sender<OverlayAction>,
    }

    impl Overlay {
        pub fn start() -> Result<Self, String> {
            let (tx, rx) = channel();
            Ok(Self { _rx: rx, _tx: tx })
        }
        pub fn poll_actions(&self) -> Vec<OverlayAction> {
            Vec::new()
        }
        pub fn set_companion(&self, _: bool, _: Option<[f64; 2]>, _: bool, _: f64, _: &str, _: &str) {}
        pub fn set_confirm(&self, _: bool, _: &str, _: &str, _: f64) {}
        pub fn set_answer(&self, _: bool, _: &str) {}
        pub fn set_drawings(&self, _: &[DrawItem]) {}
    }
}

pub use imp::Overlay;
