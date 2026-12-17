//! What the app remembers between runs, in `%LOCALAPPDATA%\Freefall\app.json`:
//! the default mode, the offline demo choice and the live-session consent.
//! Never a key (those live in the DPAPI store, freefall.winkeys).

use serde::{Deserialize, Serialize};
use std::path::Path;

use super::bridge::valid_mode;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub mode: String,
    /// Plan with the offline demo model (chosen on the setup screen).
    pub demo: bool,
    /// The user agreed to the live session's consent screen.
    pub consented: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: "dry-run".into(),
            demo: false,
            consented: false,
        }
    }
}

impl Settings {
    /// The saved settings; defaults for a missing or damaged file.
    pub fn load(path: &Path) -> Settings {
        let mut s: Settings = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if !valid_mode(&s.mode) {
            s.mode = "dry-run".into();
        }
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_bad_files_give_defaults() {
        let dir = std::env::temp_dir().join(format!("freefall-settings-{}", std::process::id()));
        let path = dir.join("app.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings {
            mode: "background".into(),
            demo: true,
            consented: true,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::write(&path, "{\"mode\": \"warp\"}").unwrap();
        assert_eq!(Settings::load(&path).mode, "dry-run");
        std::fs::write(&path, "garbage").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
