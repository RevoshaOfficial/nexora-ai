//! Native Linux / KDE Plasma app, folder, and URL launcher for `open "<target>"`.
//!
//! Resolves:
//! - `https://` / `http://` URLs via `kioclient exec` or `xdg-open`
//! - Existing directories/paths (`~/Downloads`, `/home/...`) via `xdg-open`
//! - XDG `.desktop` applications (`/usr/share/applications`, `~/.local/share/applications`,
//!   Flatpak exports) by Name, GenericName, or desktop file ID, launched detached via
//!   `gtk-launch` / `kioclient` / parsed `Exec=` command.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    if raw == "~"
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home);
    }
    PathBuf::from(raw)
}

fn spawn_detached(mut cmd: Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to launch: {e}"))
}

fn xdg_open(target: &str) -> Result<&'static str, String> {
    if spawn_detached({
        let mut c = Command::new("kioclient");
        c.args(["exec", target]);
        c
    })
    .is_ok()
    {
        return Ok("hid-events");
    }
    let mut c = Command::new("xdg-open");
    c.arg(target);
    spawn_detached(c)?;
    Ok("hid-events")
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        dirs.push(h.join(".local/share/applications"));
        dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from("/usr/share/applications"));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs
}

struct DesktopEntry {
    desktop_id: String,
    name: String,
    exec: String,
}

fn parse_desktop(path: &Path) -> Option<DesktopEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut no_display = false;
    for line in content.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
            continue;
        }
        if !in_entry || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            match k.trim() {
                "Name" if name.is_none() => name = Some(v.trim().to_string()),
                "Exec" if exec.is_none() => exec = Some(v.trim().to_string()),
                "NoDisplay" if v.trim().eq_ignore_ascii_case("true") => no_display = true,
                _ => {}
            }
        }
    }
    if no_display {
        return None;
    }
    let desktop_id = path.file_name()?.to_string_lossy().to_string();
    Some(DesktopEntry {
        desktop_id,
        name: name?,
        exec: exec?,
    })
}

fn common_alias(name: &str) -> &str {
    match name {
        "files" | "finder" | "file manager" => "dolphin",
        "terminal" | "shell" => "konsole",
        "settings" | "system settings" | "preferences" => "systemsettings",
        "editor" | "text editor" | "notes" => "kate",
        "browser" => "firefox",
        "calculator" => "kcalc",
        "browser chrome" | "chrome" => "google-chrome",
        _ => name,
    }
}

/// Open an application, folder, or web URL on Linux / KDE Plasma.
pub fn open_target(raw: &str) -> Result<&'static str, String> {
    let target = raw.trim();
    if target.is_empty() {
        return Err("bad_command: open needs a target".into());
    }

    // 1. Web URLs
    if target.starts_with("https://") || target.starts_with("http://") {
        return xdg_open(target);
    }

    // 2. Existing directory or file path
    let path = expand_tilde(target);
    if path.exists() {
        return xdg_open(&path.to_string_lossy());
    }

    // 3. Match XDG `.desktop` applications (exact first, then substring)
    let needle = common_alias(&target.to_lowercase()).to_string();
    let mut exact: Option<DesktopEntry> = None;
    let mut partial: Option<DesktopEntry> = None;

    for dir in desktop_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(de) = parse_desktop(&p) else { continue };
            let id_low = de.desktop_id.trim_end_matches(".desktop").to_lowercase();
            let name_low = de.name.to_lowercase();
            if name_low == needle || id_low == needle || id_low.ends_with(&format!(".{needle}")) {
                exact = Some(de);
                break;
            }
            if partial.is_none() && (name_low.contains(&needle) || id_low.contains(&needle)) {
                partial = Some(de);
            }
        }
        if exact.is_some() {
            break;
        }
    }

    if let Some(de) = exact.or(partial) {
        // Prefer `gtk-launch` (uses desktop file cleanly with KDE startup notification)
        if spawn_detached({
            let mut c = Command::new("gtk-launch");
            c.arg(&de.desktop_id);
            c
        })
        .is_ok()
        {
            return Ok("hid-events");
        }
        // Fallback: parse Exec= tokens, stripping field codes (%u, %f, %F, %U, etc.)
        let parts: Vec<&str> = de
            .exec
            .split_whitespace()
            .filter(|tok| !tok.starts_with('%'))
            .collect();
        if let Some((bin, args)) = parts.split_first() {
            let mut c = Command::new(bin.trim_matches('"'));
            for a in args {
                c.arg(a.trim_matches('"'));
            }
            spawn_detached(c)?;
            return Ok("hid-events");
        }
    }

    // 4. Direct binary in PATH (e.g. `firefox`, `konsole`, `dolphin`, `code`)
    let lower = target.to_lowercase();
    let bin = common_alias(&lower);
    if !bin.contains(char::is_whitespace) && !bin.contains('/') {
        let c = Command::new(bin);
        if spawn_detached(c).is_ok() {
            return Ok("hid-events");
        }
    }

    Err(format!("bad_command: could not find app or folder {target:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_macos_app_names_to_kde_equivalents() {
        assert_eq!(common_alias("finder"), "dolphin");
        assert_eq!(common_alias("terminal"), "konsole");
        assert_eq!(common_alias("system settings"), "systemsettings");
    }
}
