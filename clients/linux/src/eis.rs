//! Direct Emulated Input Server (`libei.so.1`) backend for Wayland / KWin 6.
//!
//! Connected via `org.freedesktop.portal.RemoteDesktop.ConnectToEIS`, this injects
//! pointer motion, clicks, scrolls, and keyboard events over a direct Unix socket to KWin
//! in <0.2 ms (vs 15-50 ms per D-Bus `Notify*` roundtrip).
//!
//! Uses `libei.so.1` and `libxkbcommon.so.0` loaded dynamically at runtime so there is
//! no build-time C-header requirement and it falls back transparently to D-Bus `Notify*`
//! if EIS is unavailable.

#![allow(non_camel_case_types)]

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::time::{Duration, Instant};

const EI_EVENT_CONNECT: c_int = 1;
const EI_EVENT_DISCONNECT: c_int = 2;
const EI_EVENT_SEAT_ADDED: c_int = 3;
const EI_EVENT_DEVICE_ADDED: c_int = 5;
const EI_EVENT_DEVICE_RESUMED: c_int = 8;

const EI_DEVICE_CAP_POINTER_ABSOLUTE: c_int = 2;
const EI_DEVICE_CAP_KEYBOARD: c_int = 3;
const EI_DEVICE_CAP_SCROLL: c_int = 5;
const EI_DEVICE_CAP_BUTTON: c_int = 6;

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
    fn mmap(
        addr: *mut c_void,
        length: usize,
        prot: c_int,
        flags: c_int,
        fd: c_int,
        offset: isize,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, length: usize) -> c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const POLLIN: i16 = 0x0001;
const PROT_READ: c_int = 1;
const MAP_PRIVATE: c_int = 2;
const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

// Evdev keycodes for Shift and Right Alt (AltGr)
const KEY_LEFTSHIFT: u32 = 42;
const KEY_RIGHTALT: u32 = 100;

struct LibEi {
    handle: *mut c_void,
    ei_new_sender: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_unref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_configure_name: unsafe extern "C" fn(*mut c_void, *const c_char),
    ei_setup_backend_fd: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    ei_get_fd: unsafe extern "C" fn(*mut c_void) -> c_int,
    ei_dispatch: unsafe extern "C" fn(*mut c_void),
    ei_get_event: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_event_unref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_event_get_type: unsafe extern "C" fn(*mut c_void) -> c_int,
    ei_event_get_seat: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_event_get_device: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_seat_has_capability: unsafe extern "C" fn(*mut c_void, c_int) -> bool,
    ei_seat_bind_capabilities: unsafe extern "C" fn(*mut c_void, ...),
    ei_device_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_device_unref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_device_has_capability: unsafe extern "C" fn(*mut c_void, c_int) -> bool,
    ei_device_keyboard_get_keymap: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    ei_keymap_get_fd: unsafe extern "C" fn(*mut c_void) -> c_int,
    ei_keymap_get_size: unsafe extern "C" fn(*mut c_void) -> usize,
    ei_device_start_emulating: unsafe extern "C" fn(*mut c_void, u32),
    ei_device_stop_emulating: unsafe extern "C" fn(*mut c_void),
    ei_device_frame: unsafe extern "C" fn(*mut c_void, u64),
    ei_device_pointer_motion_absolute: unsafe extern "C" fn(*mut c_void, f64, f64),
    ei_device_button_button: unsafe extern "C" fn(*mut c_void, u32, bool),
    ei_device_scroll_discrete: unsafe extern "C" fn(*mut c_void, i32, i32),
    ei_device_keyboard_key: unsafe extern "C" fn(*mut c_void, u32, bool),
    ei_now: unsafe extern "C" fn(*mut c_void) -> u64,
}

unsafe fn load_sym<T>(handle: *mut c_void, name: &[u8]) -> Result<T, String> {
    let cstr = CStr::from_bytes_with_nul(name).map_err(|_| "bad sym name")?;
    let ptr = unsafe { dlsym(handle, cstr.as_ptr()) };
    if ptr.is_null() {
        return Err(format!("missing symbol {}", cstr.to_string_lossy()));
    }
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

impl LibEi {
    fn load() -> Result<Self, String> {
        let name = CString::new("libei.so.1").unwrap();
        let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
        if handle.is_null() {
            return Err("libei.so.1 not available".into());
        }
        unsafe {
            let res = (|| -> Result<Self, String> {
                Ok(Self {
                    handle,
                    ei_new_sender: load_sym(handle, b"ei_new_sender\0")?,
                    ei_unref: load_sym(handle, b"ei_unref\0")?,
                    ei_configure_name: load_sym(handle, b"ei_configure_name\0")?,
                    ei_setup_backend_fd: load_sym(handle, b"ei_setup_backend_fd\0")?,
                    ei_get_fd: load_sym(handle, b"ei_get_fd\0")?,
                    ei_dispatch: load_sym(handle, b"ei_dispatch\0")?,
                    ei_get_event: load_sym(handle, b"ei_get_event\0")?,
                    ei_event_unref: load_sym(handle, b"ei_event_unref\0")?,
                    ei_event_get_type: load_sym(handle, b"ei_event_get_type\0")?,
                    ei_event_get_seat: load_sym(handle, b"ei_event_get_seat\0")?,
                    ei_event_get_device: load_sym(handle, b"ei_event_get_device\0")?,
                    ei_seat_has_capability: load_sym(handle, b"ei_seat_has_capability\0")?,
                    ei_seat_bind_capabilities: load_sym(handle, b"ei_seat_bind_capabilities\0")?,
                    ei_device_ref: load_sym(handle, b"ei_device_ref\0")?,
                    ei_device_unref: load_sym(handle, b"ei_device_unref\0")?,
                    ei_device_has_capability: load_sym(handle, b"ei_device_has_capability\0")?,
                    ei_device_keyboard_get_keymap: load_sym(handle, b"ei_device_keyboard_get_keymap\0")?,
                    ei_keymap_get_fd: load_sym(handle, b"ei_keymap_get_fd\0")?,
                    ei_keymap_get_size: load_sym(handle, b"ei_keymap_get_size\0")?,
                    ei_device_start_emulating: load_sym(handle, b"ei_device_start_emulating\0")?,
                    ei_device_stop_emulating: load_sym(handle, b"ei_device_stop_emulating\0")?,
                    ei_device_frame: load_sym(handle, b"ei_device_frame\0")?,
                    ei_device_pointer_motion_absolute: load_sym(handle, b"ei_device_pointer_motion_absolute\0")?,
                    ei_device_button_button: load_sym(handle, b"ei_device_button_button\0")?,
                    ei_device_scroll_discrete: load_sym(handle, b"ei_device_scroll_discrete\0")?,
                    ei_device_keyboard_key: load_sym(handle, b"ei_device_keyboard_key\0")?,
                    ei_now: load_sym(handle, b"ei_now\0")?,
                })
            })();
            if res.is_err() {
                dlclose(handle);
            }
            res
        }
    }
}

impl Drop for LibEi {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                dlclose(self.handle);
            }
        }
    }
}

/// Maps X11 keysyms -> `(evdev_keycode, shift_level)` from the compositor's XKB keymap.
fn build_keysym_table_from_xkb(keymap_fd: c_int, size: usize) -> HashMap<u32, (u32, u8)> {
    let mut table = HashMap::new();
    if keymap_fd < 0 || size == 0 {
        return table;
    }
    let name = CString::new("libxkbcommon.so.0").unwrap();
    let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
    if handle.is_null() {
        return table;
    }

    unsafe {
        let map_ptr = mmap(std::ptr::null_mut(), size, PROT_READ, MAP_PRIVATE, keymap_fd, 0);
        if map_ptr == MAP_FAILED {
            dlclose(handle);
            return table;
        }
        let res = (|| -> Result<(), String> {
            let xkb_context_new: unsafe extern "C" fn(c_int) -> *mut c_void = load_sym(handle, b"xkb_context_new\0")?;
            let xkb_context_unref: unsafe extern "C" fn(*mut c_void) = load_sym(handle, b"xkb_context_unref\0")?;
            let xkb_keymap_new_from_buffer: unsafe extern "C" fn(
                *mut c_void,
                *const c_char,
                usize,
                c_int,
                c_int,
            ) -> *mut c_void = load_sym(handle, b"xkb_keymap_new_from_buffer\0")?;
            let xkb_keymap_unref: unsafe extern "C" fn(*mut c_void) = load_sym(handle, b"xkb_keymap_unref\0")?;
            let xkb_keymap_min_keycode: unsafe extern "C" fn(*mut c_void) -> u32 =
                load_sym(handle, b"xkb_keymap_min_keycode\0")?;
            let xkb_keymap_max_keycode: unsafe extern "C" fn(*mut c_void) -> u32 =
                load_sym(handle, b"xkb_keymap_max_keycode\0")?;
            let xkb_keymap_num_levels_for_key: unsafe extern "C" fn(*mut c_void, u32, u32) -> u32 =
                load_sym(handle, b"xkb_keymap_num_levels_for_key\0")?;
            let xkb_keymap_key_get_syms_by_level: unsafe extern "C" fn(
                *mut c_void,
                u32,
                u32,
                u32,
                *mut *const u32,
            ) -> c_int = load_sym(handle, b"xkb_keymap_key_get_syms_by_level\0")?;

            let ctx = xkb_context_new(0);
            if ctx.is_null() {
                return Err("xkb_context_new failed".into());
            }
            // Trim trailing NUL if present in the keymap buffer
            let slice = std::slice::from_raw_parts(map_ptr as *const u8, size);
            let len = slice.iter().position(|&b| b == 0).unwrap_or(size);
            // XKB_KEYMAP_FORMAT_TEXT_V1 = 1
            let keymap = xkb_keymap_new_from_buffer(ctx, map_ptr as *const c_char, len, 1, 0);
            if !keymap.is_null() {
                let min_kc = xkb_keymap_min_keycode(keymap);
                let max_kc = xkb_keymap_max_keycode(keymap);
                for level in 0u32..3 {
                    for kc in min_kc..=max_kc {
                        if kc < 8 {
                            continue;
                        }
                        let levels = xkb_keymap_num_levels_for_key(keymap, kc, 0);
                        if level >= levels {
                            continue;
                        }
                        let mut syms: *const u32 = std::ptr::null();
                        let count = xkb_keymap_key_get_syms_by_level(keymap, kc, 0, level, &mut syms);
                        if count == 1 && !syms.is_null() {
                            let sym = *syms;
                            let evdev = kc - 8;
                            table.entry(sym).or_insert((evdev, level as u8));
                        }
                    }
                }
                xkb_keymap_unref(keymap);
            }
            xkb_context_unref(ctx);
            Ok(())
        })();
        let _ = res;
        munmap(map_ptr, size);
        dlclose(handle);
    }
    table
}

/// Active EIS sender session connected directly to KWin / mutter.
pub struct EisClient {
    lib: LibEi,
    ei: *mut c_void,
    pointer_dev: *mut c_void,
    button_dev: *mut c_void,
    scroll_dev: *mut c_void,
    keyboard_dev: *mut c_void,
    keysyms: HashMap<u32, (u32, u8)>,
    sequence: u32,
    emulating: bool,
}

impl EisClient {
    /// Connect to the EIS fd returned by `RemoteDesktop.ConnectToEIS` and wait
    /// up to 2 s for the compositor to announce pointer + keyboard devices.
    pub fn connect(fd: OwnedFd) -> Result<Self, String> {
        let lib = LibEi::load()?;
        let ei = unsafe { (lib.ei_new_sender)(std::ptr::null_mut()) };
        if ei.is_null() {
            return Err("ei_new_sender failed".into());
        }
        let app_name = CString::new("freefall-linux").unwrap();
        unsafe {
            (lib.ei_configure_name)(ei, app_name.as_ptr());
        }
        let raw_fd = fd.into_raw_fd();
        let rc = unsafe { (lib.ei_setup_backend_fd)(ei, raw_fd) };
        if rc != 0 {
            unsafe {
                (lib.ei_unref)(ei);
            }
            return Err(format!("ei_setup_backend_fd failed ({rc})"));
        }

        let mut client = Self {
            lib,
            ei,
            pointer_dev: std::ptr::null_mut(),
            button_dev: std::ptr::null_mut(),
            scroll_dev: std::ptr::null_mut(),
            keyboard_dev: std::ptr::null_mut(),
            keysyms: HashMap::new(),
            sequence: 1,
            emulating: false,
        };

        let deadline = Instant::now() + Duration::from_secs(2);
        let ei_fd = unsafe { (client.lib.ei_get_fd)(client.ei) };
        let mut connected = false;
        let mut ready_devices = 0u32;

        while Instant::now() < deadline {
            client.pump_events(&mut connected, &mut ready_devices)?;
            if connected && !client.pointer_dev.is_null() && !client.keyboard_dev.is_null() && ready_devices > 0 {
                break;
            }
            let wait_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(50) as c_int;
            let mut pfd = PollFd {
                fd: ei_fd,
                events: POLLIN,
                revents: 0,
            };
            unsafe {
                poll(&mut pfd, 1, wait_ms);
            }
        }

        if client.pointer_dev.is_null() && client.keyboard_dev.is_null() {
            return Err("EIS connected but compositor offered no pointer or keyboard device".into());
        }

        client.start_emulating();
        Ok(client)
    }

    fn pump_events(&mut self, connected: &mut bool, ready_devices: &mut u32) -> Result<(), String> {
        unsafe {
            (self.lib.ei_dispatch)(self.ei);
            loop {
                let ev = (self.lib.ei_get_event)(self.ei);
                if ev.is_null() {
                    break;
                }
                let kind = (self.lib.ei_event_get_type)(ev);
                match kind {
                    EI_EVENT_CONNECT => {
                        *connected = true;
                    }
                    EI_EVENT_DISCONNECT => {
                        (self.lib.ei_event_unref)(ev);
                        return Err("EIS disconnected by compositor".into());
                    }
                    EI_EVENT_SEAT_ADDED => {
                        let seat = (self.lib.ei_event_get_seat)(ev);
                        if !seat.is_null() {
                            if (self.lib.ei_seat_has_capability)(seat, EI_DEVICE_CAP_POINTER_ABSOLUTE) {
                                (self.lib.ei_seat_bind_capabilities)(
                                    seat,
                                    EI_DEVICE_CAP_POINTER_ABSOLUTE,
                                    0 as c_uint,
                                );
                            }
                            if (self.lib.ei_seat_has_capability)(seat, EI_DEVICE_CAP_BUTTON) {
                                (self.lib.ei_seat_bind_capabilities)(seat, EI_DEVICE_CAP_BUTTON, 0 as c_uint);
                            }
                            if (self.lib.ei_seat_has_capability)(seat, EI_DEVICE_CAP_SCROLL) {
                                (self.lib.ei_seat_bind_capabilities)(seat, EI_DEVICE_CAP_SCROLL, 0 as c_uint);
                            }
                            if (self.lib.ei_seat_has_capability)(seat, EI_DEVICE_CAP_KEYBOARD) {
                                (self.lib.ei_seat_bind_capabilities)(seat, EI_DEVICE_CAP_KEYBOARD, 0 as c_uint);
                            }
                        }
                    }
                    EI_EVENT_DEVICE_ADDED => {
                        let dev = (self.lib.ei_event_get_device)(ev);
                        if !dev.is_null() {
                            if self.pointer_dev.is_null()
                                && (self.lib.ei_device_has_capability)(dev, EI_DEVICE_CAP_POINTER_ABSOLUTE)
                            {
                                self.pointer_dev = (self.lib.ei_device_ref)(dev);
                            }
                            if self.button_dev.is_null()
                                && (self.lib.ei_device_has_capability)(dev, EI_DEVICE_CAP_BUTTON)
                            {
                                self.button_dev = (self.lib.ei_device_ref)(dev);
                            }
                            if self.scroll_dev.is_null()
                                && (self.lib.ei_device_has_capability)(dev, EI_DEVICE_CAP_SCROLL)
                            {
                                self.scroll_dev = (self.lib.ei_device_ref)(dev);
                            }
                            if self.keyboard_dev.is_null()
                                && (self.lib.ei_device_has_capability)(dev, EI_DEVICE_CAP_KEYBOARD)
                            {
                                self.keyboard_dev = (self.lib.ei_device_ref)(dev);
                                let km = (self.lib.ei_device_keyboard_get_keymap)(dev);
                                if !km.is_null() {
                                    let km_fd = (self.lib.ei_keymap_get_fd)(km);
                                    let km_sz = (self.lib.ei_keymap_get_size)(km);
                                    self.keysyms = build_keysym_table_from_xkb(km_fd, km_sz);
                                }
                            }
                        }
                    }
                    EI_EVENT_DEVICE_RESUMED => {
                        *ready_devices += 1;
                    }
                    _ => {}
                }
                (self.lib.ei_event_unref)(ev);
            }
        }
        Ok(())
    }

    fn start_emulating(&mut self) {
        if self.emulating {
            return;
        }
        self.sequence += 1;
        let seq = self.sequence;
        let mut started = Vec::new();
        for dev in [self.pointer_dev, self.button_dev, self.scroll_dev, self.keyboard_dev] {
            if !dev.is_null() && !started.contains(&dev) {
                unsafe {
                    (self.lib.ei_device_start_emulating)(dev, seq);
                }
                started.push(dev);
            }
        }
        self.emulating = true;
    }

    fn frame(&self, dev: *mut c_void) {
        if !dev.is_null() {
            unsafe {
                let now = (self.lib.ei_now)(self.ei);
                (self.lib.ei_device_frame)(dev, now);
            }
        }
    }

    pub fn motion_absolute(&mut self, x: f64, y: f64) -> bool {
        if self.pointer_dev.is_null() {
            return false;
        }
        unsafe {
            (self.lib.ei_device_pointer_motion_absolute)(self.pointer_dev, x, y);
        }
        self.frame(self.pointer_dev);
        true
    }

    pub fn button(&mut self, evdev_button: u32, press: bool) -> bool {
        if self.button_dev.is_null() {
            return false;
        }
        unsafe {
            (self.lib.ei_device_button_button)(self.button_dev, evdev_button, press);
        }
        self.frame(self.button_dev);
        true
    }

    pub fn scroll_discrete(&mut self, dx_clicks: i32, dy_clicks: i32) -> bool {
        if self.scroll_dev.is_null() {
            return false;
        }
        // libei scroll_discrete uses 120 units per wheel detent (standard v120).
        unsafe {
            (self.lib.ei_device_scroll_discrete)(self.scroll_dev, dx_clicks * 120, dy_clicks * 120);
        }
        self.frame(self.scroll_dev);
        true
    }

    /// Injects a keysym via XKB-mapped evdev keycode in <0.2 ms.
    /// Returns `false` if the keysym isn't in the active XKB keymap (caller falls back to D-Bus).
    pub fn keysym(&mut self, keysym: u32, press: bool) -> bool {
        if self.keyboard_dev.is_null() {
            return false;
        }
        let Some(&(evdev, level)) = self.keysyms.get(&keysym) else {
            return false;
        };
        unsafe {
            match (level, press) {
                (1, true) => {
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, KEY_LEFTSHIFT, true);
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, evdev, true);
                }
                (1, false) => {
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, evdev, false);
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, KEY_LEFTSHIFT, false);
                }
                (2, true) => {
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, KEY_RIGHTALT, true);
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, evdev, true);
                }
                (2, false) => {
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, evdev, false);
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, KEY_RIGHTALT, false);
                }
                _ => {
                    (self.lib.ei_device_keyboard_key)(self.keyboard_dev, evdev, press);
                }
            }
        }
        self.frame(self.keyboard_dev);
        true
    }
}

impl Drop for EisClient {
    fn drop(&mut self) {
        let mut stopped = Vec::new();
        for dev in [self.pointer_dev, self.button_dev, self.scroll_dev, self.keyboard_dev] {
            if !dev.is_null() {
                if self.emulating && !stopped.contains(&dev) {
                    unsafe {
                        (self.lib.ei_device_stop_emulating)(dev);
                    }
                    stopped.push(dev);
                }
                unsafe {
                    (self.lib.ei_device_unref)(dev);
                }
            }
        }
        if !self.ei.is_null() {
            unsafe {
                (self.lib.ei_unref)(self.ei);
            }
        }
    }
}
