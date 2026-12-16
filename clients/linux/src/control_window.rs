//! Safe Rust wrapper around the native GTK3 + WebKit2GTK Control Center window.

use std::sync::mpsc::{Receiver, Sender, channel};

#[cfg(all(target_os = "linux", feature = "kde"))]
mod imp {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};

    type MsgCb = extern "C" fn(*const c_char, *mut c_void);

    unsafe extern "C" {
        fn ff_window_start(html: *const c_char, cb: MsgCb, userdata: *mut c_void) -> *mut c_void;
        fn ff_window_toggle(ptr: *mut c_void);
        fn ff_window_show(ptr: *mut c_void);
        fn ff_window_hide(ptr: *mut c_void);
        fn ff_window_eval_js(ptr: *mut c_void, script: *const c_char);
        fn ff_window_stop(ptr: *mut c_void);
    }

    extern "C" fn on_msg_trampoline(json: *const c_char, userdata: *mut c_void) {
        if json.is_null() || userdata.is_null() {
            return;
        }
        let tx = unsafe { &*(userdata as *const Sender<String>) };
        let s = unsafe { CStr::from_ptr(json) }.to_string_lossy().into_owned();
        let _ = tx.send(s);
    }

    pub struct ControlWindow {
        ptr: *mut c_void,
        cb_box: *mut Sender<String>,
        rx: Receiver<String>,
    }

    unsafe impl Send for ControlWindow {}

    impl ControlWindow {
        pub fn start(html: &str) -> Result<Self, String> {
            let (tx, rx) = channel();
            let cb_box = Box::into_raw(Box::new(tx));
            let c_html = CString::new(html.replace('\0', "")).map_err(|_| "bad html")?;
            let ptr = unsafe { ff_window_start(c_html.as_ptr(), on_msg_trampoline, cb_box as *mut c_void) };
            if ptr.is_null() {
                unsafe {
                    drop(Box::from_raw(cb_box));
                }
                return Err("failed to start GTK3/WebKit2GTK control window".into());
            }
            Ok(Self { ptr, cb_box, rx })
        }

        pub fn toggle(&self) {
            unsafe {
                ff_window_toggle(self.ptr);
            }
        }

        pub fn show(&self) {
            unsafe {
                ff_window_show(self.ptr);
            }
        }

        pub fn hide(&self) {
            unsafe {
                ff_window_hide(self.ptr);
            }
        }

        pub fn push_state_json(&self, state_json: &str) {
            let js = format!("window.__ffState && window.__ffState({state_json});");
            if let Ok(c_js) = CString::new(js) {
                unsafe {
                    ff_window_eval_js(self.ptr, c_js.as_ptr());
                }
            }
        }

        pub fn poll_messages(&self) -> Vec<String> {
            let mut out = Vec::new();
            while let Ok(m) = self.rx.try_recv() {
                out.push(m);
            }
            out
        }
    }

    impl Drop for ControlWindow {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                unsafe {
                    ff_window_stop(self.ptr);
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

    pub struct ControlWindow {
        _tx: Sender<String>,
        rx: Receiver<String>,
    }

    impl ControlWindow {
        pub fn start(_html: &str) -> Result<Self, String> {
            let (tx, rx) = channel();
            Ok(Self { _tx: tx, rx })
        }
        pub fn toggle(&self) {}
        pub fn show(&self) {}
        pub fn hide(&self) {}
        pub fn push_state_json(&self, _: &str) {}
        pub fn poll_messages(&self) -> Vec<String> {
            let mut out = Vec::new();
            while let Ok(m) = self.rx.try_recv() {
                out.push(m);
            }
            out
        }
    }
}

pub use imp::ControlWindow;
