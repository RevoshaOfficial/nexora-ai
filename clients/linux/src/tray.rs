//! Native KDE Plasma 6 System Tray icon via `org.kde.StatusNotifierItem` (pure Rust `zbus`).
//!
//! Renders a crisp custom ARGB32 icon pixmap reflecting Freefall's live state
//! (Idle / Listening / Thinking / Working / Waiting / Stopped) directly in the
//! KDE Plasma panel. Left-click toggles the Freefall Control Center window;
//! middle-click toggles Push-to-Talk.

use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    ToggleTalk,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Idle,
    Listening,
    Thinking,
    Working,
    Waiting,
    Stopped,
}

impl TrayState {
    pub fn color(self) -> [u8; 3] {
        match self {
            TrayState::Idle => [40, 148, 255],      // Freefall blue
            TrayState::Listening => [0, 214, 240],  // Vivid cyan
            TrayState::Thinking => [168, 92, 246],  // Purple
            TrayState::Working => [48, 209, 88],    // Green
            TrayState::Waiting => [255, 166, 38],   // Amber
            TrayState::Stopped => [235, 68, 68],    // Red
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TrayState::Idle => "Freefall — Ready",
            TrayState::Listening => "Freefall — Listening",
            TrayState::Thinking => "Freefall — Thinking",
            TrayState::Working => "Freefall — Working",
            TrayState::Waiting => "Freefall — Waiting for confirmation",
            TrayState::Stopped => "Freefall — Stopped",
        }
    }
}

/// Generate a crisp 32x32 ARGB32 (big-endian per SNI spec) glowing Freefall orb icon.
fn make_orb_pixmap(rgb: [u8; 3]) -> (i32, i32, Vec<u8>) {
    let size = 32i32;
    let mut bytes = vec![0u8; (size * size * 4) as usize];
    let cx = 15.5f64;
    let cy = 15.5f64;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f64 - cx;
            let dy = y as f64 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let off = ((y * size + x) * 4) as usize;
            if dist <= 13.5 {
                let aa = (13.5 - dist).clamp(0.0, 1.0);
                // Soft inner highlight at top-left
                let hl = (((x as f64 - 11.0).powi(2) + (y as f64 - 11.0).powi(2)).sqrt() / 12.0).clamp(0.0, 1.0);
                let boost = (1.0 - hl) * 85.0;
                let r = (rgb[0] as f64 + boost).min(255.0) as u8;
                let g = (rgb[1] as f64 + boost).min(255.0) as u8;
                let b = (rgb[2] as f64 + boost).min(255.0) as u8;
                let a = (aa * 255.0).round() as u8;
                // SNI IconPixmap uses network byte order: ARGB
                bytes[off] = a;
                bytes[off + 1] = r;
                bytes[off + 2] = g;
                bytes[off + 3] = b;
            }
        }
    }
    (size, size, bytes)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use zbus::interface;
    use zbus::zvariant::{ObjectPath, OwnedValue, Value};

    type MenuLayout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

    struct DbusMenuObject {
        tx: Sender<TrayAction>,
    }

    fn menu_item(id: i32, props: Vec<(&str, Value<'_>)>) -> OwnedValue {
        let mut map: HashMap<String, OwnedValue> = HashMap::new();
        for (k, v) in props {
            if let Ok(ov) = v.try_into() {
                map.insert(k.to_string(), ov);
            }
        }
        let item: MenuLayout = (id, map, Vec::new());
        Value::from(item).try_into().expect("menu item")
    }

    #[interface(name = "com.canonical.dbusmenu")]
    impl DbusMenuObject {
        #[zbus(property)]
        fn version(&self) -> u32 {
            3
        }

        #[zbus(property)]
        fn status(&self) -> &'static str {
            "normal"
        }

        fn get_layout(&self, parent_id: i32, _recursion_depth: i32, _props: Vec<String>) -> (u32, MenuLayout) {
            if parent_id != 0 {
                return (1, (parent_id, HashMap::new(), Vec::new()));
            }
            let children = vec![
                menu_item(1, vec![("label", Value::from("Abrir / Ocultar Freefall"))]),
                menu_item(2, vec![("label", Value::from("🎤 Push-to-Talk"))]),
                menu_item(3, vec![("type", Value::from("separator"))]),
                menu_item(4, vec![("label", Value::from("✕ Fechar Freefall"))]),
            ];
            let mut root_props = HashMap::new();
            if let Ok(ov) = Value::from("submenu").try_into() {
                root_props.insert("children-display".to_string(), ov);
            }
            (1, (0, root_props, children))
        }

        fn get_group_properties(&self, ids: Vec<i32>, _props: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
            ids.into_iter()
                .map(|id| {
                    let mut m = HashMap::new();
                    let label = match id {
                        1 => Some("Abrir / Ocultar Freefall"),
                        2 => Some("🎤 Push-to-Talk"),
                        4 => Some("✕ Fechar Freefall"),
                        _ => None,
                    };
                    if let Some(l) = label
                        && let Ok(ov) = Value::from(l).try_into()
                    {
                        m.insert("label".to_string(), ov);
                    }
                    (id, m)
                })
                .collect()
        }

        fn about_to_show(&self, _id: i32) -> bool {
            false
        }

        fn event(&self, id: i32, event_id: &str, _data: OwnedValue, _timestamp: u32) {
            if event_id != "clicked" {
                return;
            }
            match id {
                1 => {
                    let _ = self.tx.send(TrayAction::ToggleWindow);
                }
                2 => {
                    let _ = self.tx.send(TrayAction::ToggleTalk);
                }
                4 => {
                    let _ = self.tx.send(TrayAction::Quit);
                }
                _ => {}
            }
        }
    }

    struct SharedTray {
        state: TrayState,
        detail: String,
    }

    struct SniObject {
        shared: Arc<Mutex<SharedTray>>,
        tx: Sender<TrayAction>,
    }

    #[interface(name = "org.kde.StatusNotifierItem")]
    impl SniObject {
        #[zbus(property)]
        fn category(&self) -> &'static str {
            "ApplicationStatus"
        }

        #[zbus(property)]
        fn id(&self) -> &'static str {
            "freefall"
        }

        #[zbus(property)]
        fn title(&self) -> &'static str {
            "Freefall"
        }

        #[zbus(property)]
        fn status(&self) -> &'static str {
            "Active"
        }

        #[zbus(property)]
        fn window_id(&self) -> i32 {
            0
        }

        #[zbus(property)]
        fn icon_name(&self) -> &'static str {
            ""
        }

        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
            let st = self.shared.lock().map(|g| g.state).unwrap_or(TrayState::Idle);
            vec![make_orb_pixmap(st.color())]
        }

        #[zbus(property)]
        fn item_is_menu(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn menu(&self) -> ObjectPath<'static> {
            ObjectPath::from_static_str_unchecked("/MenuBar")
        }

        #[zbus(property)]
        fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
            let (title, sub) = self
                .shared
                .lock()
                .map(|g| (g.state.label().to_string(), g.detail.clone()))
                .unwrap_or_else(|_| ("Freefall".into(), String::new()));
            (String::new(), Vec::new(), title, sub)
        }

        fn activate(&self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayAction::ToggleWindow);
        }

        fn secondary_activate(&self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayAction::ToggleTalk);
        }

        fn context_menu(&self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayAction::ToggleWindow);
        }

        fn scroll(&self, _delta: i32, _orientation: &str) {}

        #[zbus(signal)]
        async fn new_icon(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

        #[zbus(signal)]
        async fn new_tool_tip(emitter: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;
    }

    pub struct KdeTray {
        shared: Arc<Mutex<SharedTray>>,
        rx: Receiver<TrayAction>,
        conn: Option<zbus::blocking::Connection>,
    }

    impl KdeTray {
        pub fn start() -> Result<Self, String> {
            let (tx, rx) = channel();
            let shared = Arc::new(Mutex::new(SharedTray {
                state: TrayState::Idle,
                detail: "Left-click to open Freefall · Middle-click for Push-to-Talk".into(),
            }));
            let menu_obj = DbusMenuObject { tx: tx.clone() };
            let obj = SniObject {
                shared: shared.clone(),
                tx,
            };
            let bus_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
            let conn = zbus::blocking::connection::Builder::session()
                .map_err(|e| format!("tray session: {e}"))?
                .name(bus_name.as_str())
                .map_err(|e| format!("tray name: {e}"))?
                .serve_at("/StatusNotifierItem", obj)
                .map_err(|e| format!("tray serve: {e}"))?
                .serve_at("/MenuBar", menu_obj)
                .map_err(|e| format!("tray menu serve: {e}"))?
                .build()
                .map_err(|e| format!("tray build: {e}"))?;

            // Register with Plasma's StatusNotifierWatcher
            let _ = conn.call_method(
                Some("org.kde.StatusNotifierWatcher"),
                "/StatusNotifierWatcher",
                Some("org.kde.StatusNotifierWatcher"),
                "RegisterStatusNotifierItem",
                &(bus_name.as_str(),),
            );

            Ok(Self {
                shared,
                rx,
                conn: Some(conn),
            })
        }

        pub fn set_state(&self, state: TrayState, detail: &str) {
            if let Ok(mut g) = self.shared.lock() {
                if g.state == state && g.detail == detail {
                    return;
                }
                g.state = state;
                g.detail = detail.to_string();
            }
            if let Some(ref conn) = self.conn
                && let Ok(iface) = conn.object_server().interface::<_, SniObject>("/StatusNotifierItem")
            {
                let _ = zbus::block_on(async {
                    let emitter = iface.signal_emitter();
                    let _ = SniObject::new_icon(emitter).await;
                    let _ = SniObject::new_tool_tip(emitter).await;
                });
            }
        }

        pub fn poll_actions(&self) -> Vec<TrayAction> {
            let mut out = Vec::new();
            while let Ok(a) = self.rx.try_recv() {
                out.push(a);
            }
            out
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub struct KdeTray {
        _tx: Sender<TrayAction>,
        rx: Receiver<TrayAction>,
    }

    impl KdeTray {
        pub fn start() -> Result<Self, String> {
            let (tx, rx) = channel();
            Ok(Self { _tx: tx, rx })
        }
        pub fn set_state(&self, _: TrayState, _: &str) {}
        pub fn poll_actions(&self) -> Vec<TrayAction> {
            let mut out = Vec::new();
            while let Ok(a) = self.rx.try_recv() {
                out.push(a);
            }
            out
        }
    }
}

pub use imp::KdeTray;
