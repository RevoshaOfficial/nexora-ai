//! Wayland backends over xdg-desktop-portal (Linux / Fedora KDE Plasma 6):
//! - ScreenCast capture (PipeWire, persistent `restore_token`, `FrameGate` change detection,
//!   zero-copy fused downscale + direct BGRx/RGBx JPEG encoding)
//! - RemoteDesktop drive-mode input via direct `libei` EIS (`ConnectToEIS`, <0.2 ms)
//!   with seamless D-Bus `Notify*` fallback and full `Held` release tracking
//! - GlobalShortcuts v2 for Stop (`Meta+Esc`), Push-to-Talk (`Ctrl+Space` Activated/Deactivated),
//!   and Clear Drawings (`Meta+Shift+Esc`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use freefall_client_core::backend::{Capture, Frame, Input};
use freefall_client_core::plan::{Held, PlannedEvent};
use freefall_client_core::privacy::{CapturePlan, TargetBinding, WindowInfo};
use freefall_client_core::protocol::{DisplayInfo, Mode};
use zbus::blocking::Connection;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value};

use crate::eis::EisClient;
use crate::frame_gate;
use crate::input::{self, Op};
use crate::keysyms;
use crate::monitor;
use crate::pixels::{self, PixelFormat};
use crate::portal::{self, DESTINATION, OBJECT, Stream};
use crate::portal_tokens;

fn e<E: std::fmt::Display>(err: E) -> String {
    format!("portal: {err}")
}

type Options<'a> = HashMap<&'a str, Value<'a>>;

/// One portal session on the session bus (closed when dropped).
pub struct Portal {
    conn: Connection,
    tokens: u32,
}

const CALL_TIMEOUT: Duration = Duration::from_secs(10);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);
/// ScreenCast / RemoteDesktop `persist_mode = 2`: persist until explicitly revoked.
const PERSIST_REVOCABLE: u32 = 2;

impl Portal {
    pub fn connect() -> Result<Portal, String> {
        let conn = zbus::blocking::connection::Builder::session()
            .map_err(e)?
            .method_timeout(CALL_TIMEOUT)
            .build()
            .map_err(e)?;
        Ok(Portal { conn, tokens: 0 })
    }

    fn token(&mut self) -> String {
        self.tokens += 1;
        format!("freefall_{}_{}", std::process::id(), self.tokens)
    }

    fn request<B>(
        &self,
        iface: &str,
        method: &str,
        token: &str,
        body: &B,
    ) -> Result<HashMap<String, OwnedValue>, String>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let unique = self
            .conn
            .unique_name()
            .ok_or("no unique name on the session bus")?
            .to_string();
        let path = portal::request_path(&unique, token);
        let proxy = zbus::blocking::proxy::Builder::<zbus::blocking::Proxy>::new(&self.conn)
            .destination(DESTINATION)
            .map_err(e)?
            .path(path)
            .map_err(e)?
            .interface("org.freedesktop.portal.Request")
            .map_err(e)?
            .cache_properties(CacheProperties::No)
            .build()
            .map_err(e)?;
        let mut responses = proxy.receive_signal("Response").map_err(e)?;
        let (answer, answered) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("freefall-portal-response".into())
            .spawn(move || {
                let _ = answer.send(responses.next());
            })
            .map_err(|err| format!("portal thread: {err}"))?;
        self.conn
            .call_method(Some(DESTINATION), OBJECT, Some(iface), method, body)
            .map_err(e)?;
        let msg = match answered.recv_timeout(RESPONSE_TIMEOUT) {
            Ok(Some(msg)) => msg,
            Ok(None) => return Err("the portal went away".into()),
            Err(_) => {
                return Err(format!(
                    "the portal did not answer {method} within {} s",
                    RESPONSE_TIMEOUT.as_secs()
                ));
            }
        };
        let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize().map_err(e)?;
        portal::response(code)?;
        Ok(results)
    }

    fn session_handle(results: &HashMap<String, OwnedValue>) -> Result<OwnedObjectPath, String> {
        let v = results.get("session_handle").ok_or("no session handle")?;
        let s: String = match &**v {
            Value::Str(s) => s.to_string(),
            Value::ObjectPath(p) => p.to_string(),
            _ => return Err("bad session handle".into()),
        };
        OwnedObjectPath::try_from(s).map_err(e)
    }

    fn create_session(&mut self, iface: &str) -> Result<OwnedObjectPath, String> {
        let token = self.token();
        let session_token = self.token();
        let mut o = Options::new();
        o.insert("handle_token", Value::from(token.as_str()));
        o.insert("session_handle_token", Value::from(session_token.as_str()));
        let r = self.request(iface, "CreateSession", &token, &(o,))?;
        Self::session_handle(&r)
    }

    /// Start a screencast (and, for drive mode, remote input + EIS in the same
    /// session). Uses persistent `restore_token` so KDE Plasma remembers approval
    /// across restarts without repeating dialogs.
    pub fn start(mut self, private: bool, remote: bool) -> Result<PortalSession, String> {
        const SC: &str = "org.freedesktop.portal.ScreenCast";
        const RD: &str = "org.freedesktop.portal.RemoteDesktop";
        let store_key = portal_tokens::token_key(private, remote);
        let saved_token = portal_tokens::load_token(store_key);

        let session = self.create_session(if remote { RD } else { SC })?;
        let handle = ObjectPath::from(&session);
        if remote {
            let token = self.token();
            let mut o = Options::new();
            o.insert("handle_token", Value::from(token.as_str()));
            o.insert("types", Value::from(portal::DEVICE_KEYBOARD | portal::DEVICE_POINTER));
            o.insert("persist_mode", Value::from(PERSIST_REVOCABLE));
            if let Some(ref rt) = saved_token {
                o.insert("restore_token", Value::from(rt.as_str()));
            }
            if self.request(RD, "SelectDevices", &token, &(&handle, o)).is_err() {
                // Retry without persist_mode/restore_token for older portal backends.
                let token = self.token();
                let mut o = Options::new();
                o.insert("handle_token", Value::from(token.as_str()));
                o.insert("types", Value::from(portal::DEVICE_KEYBOARD | portal::DEVICE_POINTER));
                self.request(RD, "SelectDevices", &token, &(&handle, o))?;
            }
        }

        let sc_select = |this: &mut Self, with_cursor: bool, with_persist: bool| -> Result<(), String> {
            let token = this.token();
            let mut o = Options::new();
            o.insert("handle_token", Value::from(token.as_str()));
            o.insert("types", Value::from(portal::source_type(private)));
            o.insert("multiple", Value::from(false));
            if with_cursor {
                o.insert("cursor_mode", Value::from(portal::CURSOR_EMBEDDED));
            }
            if with_persist && !remote {
                o.insert("persist_mode", Value::from(PERSIST_REVOCABLE));
                if let Some(ref rt) = saved_token {
                    o.insert("restore_token", Value::from(rt.as_str()));
                }
            }
            this.request(SC, "SelectSources", &token, &(&handle, o)).map(|_| ())
        };

        if sc_select(&mut self, true, true).is_err()
            && sc_select(&mut self, false, true).is_err()
            && sc_select(&mut self, true, false).is_err()
        {
            sc_select(&mut self, false, false)?;
        }

        let token = self.token();
        let mut o = Options::new();
        o.insert("handle_token", Value::from(token.as_str()));
        let results = match self.request(if remote { RD } else { SC }, "Start", &token, &(&handle, "", o)) {
            Ok(r) => r,
            Err(err) => {
                // If a saved restore_token became stale, clear it so the next try shows a fresh picker.
                if saved_token.is_some() {
                    portal_tokens::clear_token(store_key);
                }
                return Err(err);
            }
        };

        // Save new restore_token returned by KWin/portal for silent reuse next launch.
        if let Some(val) = results.get("restore_token")
            && let Value::Str(rt) = &**val
        {
            portal_tokens::save_token(store_key, rt.as_str());
        }

        let streams = results.get("streams").map(|v| parse_streams(v)).unwrap_or_default();
        let stream = streams.into_iter().next().ok_or("the portal started no stream")?;
        if private && stream.source_type.is_some_and(|t| t != portal::SOURCE_WINDOW) {
            return Err("Private mode needs a window, and a whole screen was picked".into());
        }
        let fd: OwnedFd = self
            .conn
            .call_method(
                Some(DESTINATION),
                OBJECT,
                Some(SC),
                "OpenPipeWireRemote",
                &(&handle, Options::new()),
            )
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;

        // Try direct ConnectToEIS on RemoteDesktop v2 (KWin 6.6 supports it natively!).
        let eis_fd = if remote {
            self.conn
                .call_method(
                    Some(DESTINATION),
                    OBJECT,
                    Some(RD),
                    "ConnectToEIS",
                    &(&handle, Options::new()),
                )
                .ok()
                .and_then(|reply| reply.body().deserialize::<OwnedFd>().ok())
        } else {
            None
        };

        Ok(PortalSession {
            conn: self.conn,
            handle: session,
            stream,
            fd: Some(fd),
            eis_fd,
        })
    }
}

fn parse_streams(v: &Value) -> Vec<Stream> {
    let v = if let Value::Value(inner) = v { &**inner } else { v };
    let Value::Array(items) = v else { return Vec::new() };
    let mut out = Vec::new();
    for item in items.iter() {
        let item = if let Value::Value(inner) = item { &**inner } else { item };
        let Value::Structure(s) = item else { continue };
        let (Some(Value::U32(node)), Some(Value::Dict(props))) = (s.fields().first(), s.fields().get(1)) else {
            continue;
        };
        let mut stream = Stream {
            node: *node,
            ..Default::default()
        };
        for (k, val) in props.iter() {
            let val = if let Value::Value(inner) = val { &**inner } else { val };
            let pair = |v: &Value| match v {
                Value::Structure(p) => match p.fields() {
                    [Value::I32(a), Value::I32(b)] => Some([*a, *b]),
                    _ => None,
                },
                _ => None,
            };
            match (k, val) {
                (Value::Str(k), v) if k.as_str() == "position" => stream.position = pair(v),
                (Value::Str(k), v) if k.as_str() == "size" => stream.size = pair(v),
                (Value::Str(k), Value::U32(t)) if k.as_str() == "source_type" => stream.source_type = Some(*t),
                _ => {}
            }
        }
        out.push(stream);
    }
    out
}

fn parse_shortcuts(v: &Value) -> Vec<(String, String)> {
    let v = if let Value::Value(inner) = v { &**inner } else { v };
    let Value::Array(items) = v else { return Vec::new() };
    let mut out = Vec::new();
    for item in items.iter() {
        let item = if let Value::Value(inner) = item { &**inner } else { item };
        let Value::Structure(s) = item else { continue };
        let (Some(Value::Str(id)), Some(Value::Dict(props))) = (s.fields().first(), s.fields().get(1)) else {
            continue;
        };
        let mut trigger = String::new();
        for (k, val) in props.iter() {
            let val = if let Value::Value(inner) = val { &**inner } else { val };
            if let (Value::Str(k), Value::Str(t)) = (k, val)
                && k.as_str() == "trigger_description"
            {
                trigger = t.to_string();
            }
        }
        out.push((id.to_string(), trigger));
    }
    out
}

/// A started screencast (and remote desktop) session.
pub struct PortalSession {
    conn: Connection,
    handle: OwnedObjectPath,
    pub stream: Stream,
    /// The PipeWire remote; taken by the frame source.
    pub fd: Option<OwnedFd>,
    /// Optional EIS Unix socket fd from `RemoteDesktop.ConnectToEIS`.
    pub eis_fd: Option<OwnedFd>,
}

impl PortalSession {
    fn notify<B>(&self, method: &str, body: &B) -> Result<(), String>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        self.conn
            .call_method(
                Some(DESTINATION),
                OBJECT,
                Some("org.freedesktop.portal.RemoteDesktop"),
                method,
                body,
            )
            .map(|_| ())
            .map_err(e)
    }
}

impl Drop for PortalSession {
    fn drop(&mut self) {
        let _ = self.conn.call_method(
            Some(DESTINATION),
            &self.handle,
            Some("org.freedesktop.portal.Session"),
            "Close",
            &(),
        );
    }
}

// ------------------------------------------------------------------ frames

/// The newest frame PipeWire delivered (already gated by `FrameGate`).
#[derive(Debug, Clone)]
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub format: PixelFormat,
    pub data: Vec<u8>,
    pub changed_rect: Option<[i64; 4]>,
}

pub trait FrameSource {
    fn latest(&self) -> Option<RawFrame>;
    fn generation(&self) -> u64 {
        0
    }
    fn wait_next(&self, _last_seen: u64, _timeout: Duration) -> Option<RawFrame> {
        self.latest()
    }
}

/// Capture over a portal stream with zero-copy fused downscale + direct BGRx/RGBx JPEG.
pub struct PortalCapture {
    session: Rc<PortalSession>,
    frames: Box<dyn FrameSource>,
    target: Option<TargetBinding>,
    last_gen: u64,
    last_changed: Option<[i64; 4]>,
    scratch_4ch: Vec<u8>,
    jpeg_buf: Vec<u8>,
    max_width: u32,
}

impl PortalCapture {
    pub fn new(session: Rc<PortalSession>, frames: Box<dyn FrameSource>, target: Option<TargetBinding>) -> Self {
        PortalCapture {
            session,
            frames,
            target,
            last_gen: 0,
            last_changed: None,
            scratch_4ch: Vec::new(),
            jpeg_buf: Vec::with_capacity(256 * 1024),
            max_width: pixels::FAST_FRAME_WIDTH,
        }
    }

    fn frame_size(&self) -> Option<[u32; 2]> {
        self.frames.latest().map(|f| [f.width, f.height])
    }

    fn bounds(&self) -> Option<[f64; 4]> {
        let b = self.session.stream.bounds(self.frame_size())?;
        Some(if self.target.is_some() {
            [0.0, 0.0, b[2], b[3]]
        } else {
            b
        })
    }
}

impl Capture for PortalCapture {
    fn displays(&self) -> Vec<DisplayInfo> {
        let Some(b) = self.bounds() else { return Vec::new() };
        let scale = self.frame_size().map(|f| f[0] as f64 / b[2]).unwrap_or(1.0);
        vec![DisplayInfo {
            id: 1,
            width_pt: b[2],
            height_pt: b[3],
            scale,
            origin: [b[0], b[1]],
        }]
    }

    fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
        (display == 1).then(|| self.bounds()).flatten()
    }

    fn windows(&self) -> Vec<WindowInfo> {
        match self.target {
            Some(t) => portal::private_window(&self.session.stream, t, self.frame_size()),
            None => Vec::new(),
        }
    }

    fn has_pending_frame(&self) -> bool {
        let g = self.frames.generation();
        g == 0 || g > self.last_gen
    }

    fn last_changed_rect(&self) -> Option<[i64; 4]> {
        self.last_changed
    }

    fn grab(&mut self, _display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        // Wait briefly for the very first compositor frame if PipeWire is still negotiating.
        let f = match self.frames.latest() {
            Some(f) => f,
            None => self
                .frames
                .wait_next(0, Duration::from_secs(3))
                .ok_or("no frame from the compositor yet")?,
        };
        let frame_gen = self.frames.generation();
        if frame_gen > 0 {
            self.last_gen = frame_gen;
        }
        let bounds = self.bounds().ok_or("unknown stream size")?;
        let region = [
            plan.region[0] - bounds[0],
            plan.region[1] - bounds[1],
            plan.region[2],
            plan.region[3],
        ];
        let crop = pixels::to_canvas(region, [0.0, 0.0, bounds[2], bounds[3]], [f.width, f.height]);
        let owner = match (plan.keep.is_some(), self.target) {
            (false, _) => None,
            (true, Some(t)) if self.session.stream.source_type == Some(portal::SOURCE_WINDOW) => Some(t),
            (true, _) => return Err("Private mode without a window stream".into()),
        };

        let (out_w, out_h) = pixels::encode_fast_raw(
            &f.data,
            f.width,
            f.height,
            f.stride,
            f.format,
            crop,
            self.max_width,
            pixels::JPEG_QUALITY,
            &mut self.scratch_4ch,
            &mut self.jpeg_buf,
        )?;
        self.last_changed = f
            .changed_rect
            .map(|r| frame_gate::scale_rect(r, [f.width, f.height], [out_w, out_h]));

        Ok(Frame {
            jpeg: self.jpeg_buf.clone(),
            width: out_w,
            height: out_h,
            owner,
        })
    }
}

// ------------------------------------------------------------------ drive-mode input

/// RemoteDesktop portal input for drive mode: uses direct `libei` EIS (<0.2 ms)
/// when available on KWin 6 / mutter, with automatic D-Bus `Notify*` fallback.
pub struct RemoteInput {
    session: Rc<PortalSession>,
    eis: Option<EisClient>,
    held: Held,
}

impl RemoteInput {
    pub fn new(session: Rc<PortalSession>, eis_fd: Option<OwnedFd>) -> Self {
        let eis = eis_fd.and_then(|fd| {
            let std_fd: std::os::fd::OwnedFd = fd.into();
            match EisClient::connect(std_fd) {
                Ok(c) => Some(c),
                Err(err) => {
                    eprintln!("freefall-linux: EIS unavailable ({err}), falling back to D-Bus RemoteDesktop");
                    None
                }
            }
        });
        RemoteInput {
            session,
            eis,
            held: Held::default(),
        }
    }

    fn post_events_raw(&mut self, events: &[PlannedEvent]) -> Result<(), String> {
        let s = &self.session;
        let handle = ObjectPath::from(&s.handle);
        let origin = s.stream.position.unwrap_or([0, 0]);
        for op in input::ops(events)? {
            match op {
                Op::Motion { x, y } => {
                    let rx = x - origin[0] as f64;
                    let ry = y - origin[1] as f64;
                    if let Some(ref mut eis) = self.eis
                        && eis.motion_absolute(rx, ry)
                    {
                        continue;
                    }
                    s.notify(
                        "NotifyPointerMotionAbsolute",
                        &(&handle, Options::new(), s.stream.node, rx, ry),
                    )?;
                }
                Op::Button { button, press } => {
                    let code = keysyms::evdev_button(button);
                    if let Some(ref mut eis) = self.eis
                        && eis.button(code as u32, press)
                    {
                        continue;
                    }
                    s.notify("NotifyPointerButton", &(&handle, Options::new(), code, press as u32))?;
                }
                Op::Scroll { x_button, count } => {
                    let (dx, dy) = match x_button {
                        4 => (0, -(count as i32)),
                        5 => (0, count as i32),
                        6 => (-(count as i32), 0),
                        7 => (count as i32, 0),
                        _ => (0, count as i32),
                    };
                    if let Some(ref mut eis) = self.eis
                        && eis.scroll_discrete(dx, dy)
                    {
                        continue;
                    }
                    let axis: u32 = if x_button >= 6 { 1 } else { 0 };
                    let steps = if axis == 1 { dx } else { dy };
                    s.notify("NotifyPointerAxisDiscrete", &(&handle, Options::new(), axis, steps))?;
                }
                Op::Key { keysym, press } => {
                    if let Some(ref mut eis) = self.eis
                        && eis.keysym(keysym, press)
                    {
                        continue;
                    }
                    s.notify(
                        "NotifyKeyboardKeysym",
                        &(&handle, Options::new(), keysym as i32, press as u32),
                    )?;
                }
                Op::Sleep { ms } => std::thread::sleep(Duration::from_millis(ms)),
            }
        }
        Ok(())
    }
}

impl Input for RemoteInput {
    fn name(&self) -> &'static str {
        if self.eis.is_some() {
            "portal-eis"
        } else {
            "portal-remote-desktop"
        }
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        if mode != Mode::Drive {
            return input::ElementsOnly.post(events, mode, target);
        }
        for ev in events {
            self.post_events_raw(std::slice::from_ref(ev))?;
            self.held.apply(ev);
        }
        Ok("hid-events")
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        let names = self.held.names();
        let events = self.held.release_events();
        self.held.clear();
        if !events.is_empty() {
            self.post_events_raw(&events)?;
        }
        Ok(names)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        let names = self.held.names();
        let events = self.held.let_go_events();
        self.held.clear();
        if !events.is_empty() {
            self.post_events_raw(&events)?;
        }
        Ok(names)
    }

    fn open(&mut self, target: &str) -> Result<&'static str, String> {
        crate::launcher::open_target(target)
    }
}

// ------------------------------------------------------------------ global shortcuts

/// Bind Stop (`Meta+Esc`), Push-to-Talk (`Ctrl+Space`), and Clear Drawings (`Meta+Shift+Esc`)
/// through the KDE GlobalShortcuts v2 portal and stream both `Activated` and `Deactivated`
/// signals to `tx`.
pub fn start_shortcut_monitor(tx: Sender<monitor::Signal>) -> Result<(), String> {
    const GS: &str = "org.freedesktop.portal.GlobalShortcuts";
    let mut p = Portal::connect()?;
    let session = p.create_session(GS)?;
    // First check if shortcuts are already bound (avoids re-prompting KDE Plasma dialog every launch).
    let list_token = p.token();
    let mut lo = Options::new();
    lo.insert("handle_token", Value::from(list_token.as_str()));
    let existing = p
        .request(GS, "ListShortcuts", &list_token, &(ObjectPath::from(&session), lo))
        .ok()
        .and_then(|r| r.get("shortcuts").map(|v| parse_shortcuts(v)))
        .unwrap_or_default();

    let already_bound = monitor::bound_trigger(&existing).is_ok();
    if !already_bound {
        let token = p.token();
        let mut o = Options::new();
        o.insert("handle_token", Value::from(token.as_str()));

        let mut stop_props: HashMap<&str, Value> = HashMap::new();
        stop_props.insert("description", Value::from("Stop Freefall (everything it is doing)"));
        stop_props.insert("preferred_trigger", Value::from(monitor::STOP_SHORTCUT_TRIGGER));

        let mut talk_props: HashMap<&str, Value> = HashMap::new();
        talk_props.insert("description", Value::from("Freefall Push-to-Talk (hold to speak)"));
        talk_props.insert("preferred_trigger", Value::from(monitor::TALK_SHORTCUT_TRIGGER));

        let mut clear_props: HashMap<&str, Value> = HashMap::new();
        clear_props.insert("description", Value::from("Clear Freefall drawings on screen"));
        clear_props.insert("preferred_trigger", Value::from(monitor::CLEAR_DRAW_SHORTCUT_TRIGGER));

        let shortcuts = vec![
            (monitor::STOP_SHORTCUT_ID, stop_props),
            (monitor::TALK_SHORTCUT_ID, talk_props),
            (monitor::CLEAR_DRAW_SHORTCUT_ID, clear_props),
        ];
        let results = p.request(
            GS,
            "BindShortcuts",
            &token,
            &(ObjectPath::from(&session), shortcuts, "", o),
        )?;
        let bound = results.get("shortcuts").map(|v| parse_shortcuts(v)).unwrap_or_default();
        monitor::bound_trigger(&bound)?;
    }

    let proxy = zbus::blocking::proxy::Builder::<zbus::blocking::Proxy>::new(&p.conn)
        .destination(DESTINATION)
        .map_err(e)?
        .path(OBJECT)
        .map_err(e)?
        .interface(GS)
        .map_err(e)?
        .cache_properties(CacheProperties::No)
        .build()
        .map_err(e)?;

    let activated = proxy.receive_signal("Activated").map_err(e)?;
    let deactivated = proxy.receive_signal("Deactivated").map_err(e)?;

    let tx_act = tx.clone();
    let session_act = session.clone();
    let conn_keep = p.conn.clone();
    std::thread::Builder::new()
        .name("freefall-shortcuts-act".into())
        .spawn(move || {
            let _keep = (p, session_act.clone());
            for msg in activated {
                let Ok((handle, id, _ts, _o)) = msg
                    .body()
                    .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
                else {
                    continue;
                };
                if handle != session_act {
                    continue;
                }
                if let Some(ev) = monitor::shortcut_activated(&id)
                    && tx_act.send(ev).is_err()
                {
                    return;
                }
            }
        })
        .map_err(|err| format!("shortcut act thread: {err}"))?;

    std::thread::Builder::new()
        .name("freefall-shortcuts-deact".into())
        .spawn(move || {
            let _keep = conn_keep;
            for msg in deactivated {
                let Ok((handle, id, _ts, _o)) = msg
                    .body()
                    .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
                else {
                    continue;
                };
                if handle != session {
                    continue;
                }
                if let Some(ev) = monitor::shortcut_deactivated(&id)
                    && tx.send(ev).is_err()
                {
                    return;
                }
            }
        })
        .map_err(|err| format!("shortcut deact thread: {err}"))?;
    Ok(())
}
