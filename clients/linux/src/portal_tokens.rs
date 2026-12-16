//! Persistent xdg-desktop-portal `restore_token` storage (KDE Plasma 6 / Wayland).
//!
//! Saves ScreenCast & RemoteDesktop restore tokens in `~/.local/share/freefall/portal_tokens.json`
//! (mode 0600) so KDE Plasma remembers the user's screen/input consent across restarts,
//! matching macOS TCC "approve once" UX.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
struct TokenStore {
    tokens: HashMap<String, String>,
}

fn store_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("freefall").join("portal_tokens.json"))
}

pub fn token_key(private: bool, remote: bool) -> &'static str {
    match (private, remote) {
        (false, false) => "screencast_monitor",
        (true, false) => "screencast_window",
        (false, true) => "remotedesktop_monitor",
        (true, true) => "remotedesktop_window",
    }
}

pub fn load_token(key: &str) -> Option<String> {
    let path = store_path()?;
    let raw = fs::read_to_string(path).ok()?;
    let store: TokenStore = serde_json::from_str(&raw).ok()?;
    store.tokens.get(key).filter(|v| !v.trim().is_empty()).cloned()
}

pub fn save_token(key: &str, token: &str) {
    if token.trim().is_empty() {
        return;
    }
    let Some(path) = store_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    let mut store: TokenStore = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    store.tokens.insert(key.to_string(), token.to_string());
    if let Ok(json) = serde_json::to_string_pretty(&store) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            }
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn clear_token(key: &str) {
    let Some(path) = store_path() else { return };
    let Ok(raw) = fs::read_to_string(&path) else { return };
    let Ok(mut store) = serde_json::from_str::<TokenStore>(&raw) else {
        return;
    };
    if store.tokens.remove(key).is_some()
        && let Ok(json) = serde_json::to_string_pretty(&store)
    {
        let _ = fs::write(&path, json);
    }
}
