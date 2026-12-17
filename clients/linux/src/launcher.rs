//! Native Linux / KDE Plasma app, folder, and URL launcher for `open "<target>"`.
//!
//! Resolves:
//! - `https://`, `http://` and `mailto:` links via `kioclient exec` or `xdg-open`
//!   (the brain already refused any other scheme and malformed links)
//! - Existing directories/paths (`~/Downloads`, `/home/...`) via `xdg-open`
//! - XDG `.desktop` applications (`~/.local/share/applications`, Flatpak exports,
//!   `/usr/share/applications`) by name, localized name, or desktop file ID,
//!   launched detached via `gtk-launch` or the entry's parsed `Exec=` command.
//!
//! A name matches loosely ("Brave" and "Brave Browser" both find "Brave Web
//! Browser"), and the stable release wins over a nightly, beta or dev build
//! unless the name asks for one. Nothing else in PATH is run: an `open` line
//! starts a desktop app, never an arbitrary program (`open "reboot"`).
//! A name with no match fails with `open_not_found`, which tells the brain
//! nothing was launched, so the planner may try another name.

use std::collections::HashSet;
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

/// XDG data dirs in precedence order: an entry in an earlier dir shadows the
/// same desktop file ID in a later one.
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

#[derive(Debug)]
struct DesktopEntry {
    desktop_id: String,
    /// `Name=` first, then every `Name[locale]=`, lowercased.
    names: Vec<String>,
    exec: String,
}

impl DesktopEntry {
    fn id_lower(&self) -> String {
        self.desktop_id.trim_end_matches(".desktop").to_lowercase()
    }

    /// Every word of every name and of the desktop ID.
    fn words(&self) -> HashSet<String> {
        let mut w: HashSet<String> = self.names.iter().flat_map(|n| words(n)).collect();
        w.extend(words(&self.id_lower()));
        w
    }
}

/// `None` for anything that is not a visible application: no name or Exec,
/// `NoDisplay`, `Hidden` (deleted), or a `Type` other than Application.
fn parse_desktop(path: &Path) -> Option<DesktopEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut localized = Vec::new();
    let mut exec = None;
    let mut hidden = false;
    let mut application = true;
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
            let (k, v) = (k.trim(), v.trim());
            match k {
                "Name" if name.is_none() => name = Some(v.to_lowercase()),
                "Exec" if exec.is_none() => exec = Some(v.to_string()),
                "NoDisplay" | "Hidden" if v.eq_ignore_ascii_case("true") => hidden = true,
                "Type" => application = v == "Application",
                _ if k.starts_with("Name[") && !v.is_empty() => localized.push(v.to_lowercase()),
                _ => {}
            }
        }
    }
    if hidden || !application {
        return None;
    }
    let mut names = vec![name?];
    names.extend(localized);
    Some(DesktopEntry {
        desktop_id: path.file_name()?.to_string_lossy().to_string(),
        names,
        exec: exec?,
    })
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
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

/// Builds that are not the one a plain name means.
const VARIANT_WORDS: [&str; 7] = ["nightly", "beta", "dev", "canary", "unstable", "preview", "insiders"];

/// How well `entry` matches `needle` (lowercase): 0 a name or the desktop ID
/// exactly, 1 every word of the needle among the entry's words, 2 a name or
/// the ID containing the needle (3 characters or more). None: no match.
fn rank(entry: &DesktopEntry, needle: &str) -> Option<u8> {
    let id = entry.id_lower();
    if entry.names.iter().any(|n| n == needle) || id == needle || id.ends_with(&format!(".{needle}")) {
        return Some(0);
    }
    let wanted = words(needle);
    let have = entry.words();
    if !wanted.is_empty() && wanted.iter().all(|w| have.contains(w)) {
        return Some(1);
    }
    if needle.chars().count() >= 3 && (entry.names.iter().any(|n| n.contains(needle)) || id.contains(needle)) {
        return Some(2);
    }
    None
}

/// The best `.desktop` entry for `target` in `dirs`, or None.
fn find_entry(dirs: &[PathBuf], target: &str) -> Option<DesktopEntry> {
    let lower = target.trim().to_lowercase();
    let lower = lower.trim_end_matches(".desktop").trim_end_matches(".app").trim();
    let needle = common_alias(lower);
    let asks_variant: HashSet<String> = words(needle)
        .into_iter()
        .filter(|w| VARIANT_WORDS.contains(&w.as_str()))
        .collect();

    let mut seen = HashSet::new();
    let mut best: Option<((u8, u8, usize, String), DesktopEntry)> = None;
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            // The first dir that has this ID decides, even when it hides it.
            if !seen.insert(id) {
                continue;
            }
            let Some(de) = parse_desktop(&p) else { continue };
            let Some(r) = rank(&de, needle) else { continue };
            let variant = de
                .words()
                .iter()
                .any(|w| VARIANT_WORDS.contains(&w.as_str()) && !asks_variant.contains(w));
            let key = (r, u8::from(variant), de.names[0].len(), de.desktop_id.clone());
            if best.as_ref().is_none_or(|(k, _)| key < *k) {
                best = Some((key, de));
            }
        }
    }
    best.map(|(_, de)| de)
}

fn launch(de: &DesktopEntry) -> Result<&'static str, String> {
    // Prefer `gtk-launch` (uses the desktop file cleanly with KDE startup notification).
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
    let parts: Vec<&str> = de.exec.split_whitespace().filter(|tok| !tok.starts_with('%')).collect();
    let (bin, args) = parts
        .split_first()
        .ok_or_else(|| format!("bad_command: {} has an empty Exec line", de.desktop_id))?;
    let mut c = Command::new(bin.trim_matches('"'));
    for a in args {
        c.arg(a.trim_matches('"'));
    }
    spawn_detached(c)?;
    Ok("hid-events")
}

/// Open an application, folder, or web URL on Linux / KDE Plasma.
pub fn open_target(raw: &str) -> Result<&'static str, String> {
    let target = raw.trim();
    if target.is_empty() {
        return Err("bad_command: open needs a target".into());
    }

    // 1. Links (the brain allows only these schemes)
    let lower = target.to_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:") {
        return xdg_open(target);
    }

    // 2. Existing directory or file path
    let path = expand_tilde(target);
    if path.exists() {
        return xdg_open(&path.to_string_lossy());
    }

    // 3. XDG `.desktop` applications
    if let Some(de) = find_entry(&desktop_dirs(), target) {
        return launch(&de);
    }

    // 4. A well-known app by its binary (`common_alias`), when it has no
    //    desktop entry. Never any other name: that could run any program.
    let bin = common_alias(&lower);
    if bin != lower && spawn_detached(Command::new(bin)).is_ok() {
        return Ok("hid-events");
    }

    Err(format!("open_not_found: no app or folder named {target:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn maps_macos_app_names_to_kde_equivalents() {
        assert_eq!(common_alias("finder"), "dolphin");
        assert_eq!(common_alias("terminal"), "konsole");
        assert_eq!(common_alias("system settings"), "systemsettings");
    }

    /// A fresh dir of `.desktop` files: (file name, contents).
    fn apps(files: &[(&str, &str)]) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "freefall-launcher-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (name, body) in files {
            fs::write(dir.join(name), body).unwrap();
        }
        dir
    }

    fn app(name: &str, exec: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n")
    }

    /// Brave installed from its RPM, with the nightly next to it and the
    /// hidden `com.brave.*` aliases, as on Fedora.
    fn brave() -> PathBuf {
        apps(&[
            (
                "brave-browser.desktop",
                &app("Brave Web Browser", "/usr/bin/brave-browser-stable %U"),
            ),
            (
                "brave-browser-nightly.desktop",
                &app("Brave Web Browser (nightly)", "/usr/bin/brave-browser-nightly %U"),
            ),
            (
                "com.brave.Browser.desktop",
                &(app("Brave Web Browser", "/usr/bin/brave-browser-stable %U") + "NoDisplay=true\n"),
            ),
            ("org.mozilla.firefox.desktop", &app("Firefox", "firefox %u")),
            ("org.kde.dolphin.desktop", &app("Dolphin", "dolphin %u")),
        ])
    }

    fn found(dirs: &[PathBuf], target: &str) -> Option<String> {
        find_entry(dirs, target).map(|de| de.desktop_id)
    }

    #[test]
    fn brave_by_any_usual_name_is_the_stable_release() {
        let dirs = [brave()];
        for name in [
            "Brave",
            "brave",
            "Brave Browser",
            "Brave Web Browser",
            "brave-browser",
            "Brave.app",
        ] {
            assert_eq!(found(&dirs, name).as_deref(), Some("brave-browser.desktop"), "{name}");
        }
        for name in ["Brave Nightly", "brave browser nightly"] {
            assert_eq!(
                found(&dirs, name).as_deref(),
                Some("brave-browser-nightly.desktop"),
                "{name}"
            );
        }
    }

    #[test]
    fn reverse_dns_ids_and_aliases_match_exactly() {
        let dirs = [brave()];
        assert_eq!(found(&dirs, "Firefox").as_deref(), Some("org.mozilla.firefox.desktop"));
        assert_eq!(found(&dirs, "browser").as_deref(), Some("org.mozilla.firefox.desktop"));
        assert_eq!(found(&dirs, "Finder").as_deref(), Some("org.kde.dolphin.desktop"));
    }

    #[test]
    fn unknown_names_and_hidden_entries_find_nothing() {
        let dirs = [brave()];
        assert_eq!(found(&dirs, "Navegador Brave"), None);
        assert_eq!(found(&dirs, "reboot"), None);
        assert_eq!(found(&dirs, "fi"), None, "two letters are not a substring match");
        let hidden = apps(&[(
            "secret.desktop",
            &(app("Secret Tool", "secret-tool") + "NoDisplay=true\n"),
        )]);
        assert_eq!(found(&[hidden], "Secret Tool"), None);
    }

    #[test]
    fn localized_names_match() {
        let dirs = [apps(&[(
            "org.kde.systemsettings.desktop",
            &(app("System Settings", "systemsettings") + "Name[pt_BR]=Configurações do sistema\n"),
        )])];
        assert_eq!(
            found(&dirs, "Configurações do Sistema").as_deref(),
            Some("org.kde.systemsettings.desktop")
        );
    }

    #[test]
    fn an_earlier_dir_shadows_the_same_id() {
        let user = apps(&[(
            "brave-browser.desktop",
            &(app("Brave Web Browser", "brave-browser-stable") + "Hidden=true\n"),
        )]);
        // The user deleted the stable entry, so only the nightly is left.
        assert_eq!(
            found(&[user, brave()], "Brave").as_deref(),
            Some("brave-browser-nightly.desktop")
        );
    }

    #[test]
    fn a_missing_app_says_open_not_found_and_runs_nothing() {
        let err = open_target("definitely-not-an-app-freefall").unwrap_err();
        assert!(err.starts_with("open_not_found:"), "{err}");
    }
}
