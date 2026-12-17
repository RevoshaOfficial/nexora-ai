//! What `open "name"` opens on Windows: an app, a plain folder or a web or
//! mail link. The rules follow the macOS client's OpenTarget:
//!
//! - a link only for http, https and mailto, checked strictly; any other
//!   scheme is refused and never looked up as an app;
//! - a path (`C:\...`, `~`, `~\...`) only when it is an existing folder,
//!   never a file or a program;
//! - a well-known folder name ("downloads", "desktop", ...);
//! - an app by name: a Start menu shortcut with exactly that name, or one of
//!   a few built-in Windows apps. Shells, terminals and script hosts are
//!   refused, so a model's text can never start a command line.
//!
//! Pure: the file system is injected, so tests need no real apps. Nothing here
//! starts anything; the window opens the result with the shell, with no
//! arguments.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum OpenTarget {
    Folder(PathBuf),
    /// A Start menu shortcut or a program in the Windows folder.
    App(PathBuf),
    Link(String),
}

/// What resolving needs from the machine.
pub trait OpenEnv {
    fn home(&self) -> PathBuf;
    /// A known folder by its spoken name ("downloads"), if this PC has it.
    fn known_folder(&self, name: &str) -> Option<PathBuf>;
    fn is_dir(&self, p: &Path) -> bool;
    fn is_file(&self, p: &Path) -> bool;
    /// Entry names of a folder, and whether each is a folder.
    fn list(&self, dir: &Path) -> Vec<(String, bool)>;
    /// The Start menu "Programs" folders (all users, then this user).
    fn start_menus(&self) -> Vec<PathBuf>;
    /// `C:\Windows\System32`.
    fn system32(&self) -> PathBuf;
}

/// Spoken names of the known folders.
pub const FOLDERS: [&str; 10] = [
    "home",
    "home folder",
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "videos",
    "movies",
    "public",
];

/// Built-in apps with no Start menu shortcut of their own: name -> program.
const BUILT_IN: [(&str, &str); 9] = [
    ("notepad", "notepad.exe"),
    ("calculator", "calc.exe"),
    ("calc", "calc.exe"),
    ("paint", "mspaint.exe"),
    ("mspaint", "mspaint.exe"),
    ("file explorer", "explorer.exe"),
    ("explorer", "explorer.exe"),
    ("snipping tool", "SnippingTool.exe"),
    ("character map", "charmap.exe"),
];

/// Never opened by name: anything that runs commands or scripts, or edits
/// the system. Matched anywhere in the lowercase name.
const REFUSED: [&str; 16] = [
    "cmd",
    "command prompt",
    "powershell",
    "pwsh",
    "terminal",
    "console",
    "bash",
    "wsl",
    "ubuntu",
    "regedit",
    "registry",
    "script host",
    "wscript",
    "cscript",
    "mshta",
    "rundll",
];

const MAX_LINK: usize = 200;
/// How deep the Start menu is searched (Programs\Folder\App.lnk is 2).
const START_MENU_DEPTH: usize = 3;

/// The scheme of `text` when it looks like a link (`word:`), lowercase.
fn scheme_of(text: &str) -> Option<String> {
    let (scheme, _) = text.split_once(':')?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    // One letter is a drive (C:), not a scheme.
    if scheme.len() < 2 || !first.is_ascii_alphabetic() {
        return None;
    }
    chars
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        .then(|| scheme.to_ascii_lowercase())
}

/// Percent-decoded bytes, or None for a broken escape.
fn percent_decoded(text: &str) -> Option<Vec<u8>> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

fn host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !host.starts_with(['.', '-'])
}

/// A link to open, None when `name` is not a link, or the reason it is refused.
pub fn link(name: &str) -> Result<Option<String>, &'static str> {
    let text = name.trim();
    let Some(scheme) = scheme_of(text) else {
        return Ok(None);
    };
    if !matches!(scheme.as_str(), "http" | "https" | "mailto") {
        return Err("open_scheme_refused");
    }
    let invalid = Err("open_invalid_url");
    if text.chars().count() > MAX_LINK || text.contains('\\') || text.chars().any(|c| c.is_whitespace()) {
        return invalid;
    }
    match percent_decoded(text) {
        Some(bytes) if !bytes.iter().any(|&b| b < 0x20 || b == 0x7f) => {}
        _ => return invalid,
    }
    let rest = &text[scheme.len() + 1..];
    if scheme == "mailto" {
        let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
        let Some((user, domain)) = address.split_once('@') else {
            return invalid;
        };
        let user_ok = !user.is_empty() && !user.contains(['@', '/', ':', ',', ';', '?', '&', '%', '#']);
        let domain_ok = !domain.is_empty()
            && domain
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'));
        let query_ok = query.is_empty()
            || query.split('&').all(|pair| {
                pair.split_once('=')
                    .is_some_and(|(k, _)| matches!(k.to_ascii_lowercase().as_str(), "subject" | "body"))
            });
        if !(user_ok && domain_ok && query_ok) || text.contains('#') {
            return invalid;
        }
        return Ok(Some(text.to_string()));
    }
    let Some(after) = rest.strip_prefix("//") else {
        return invalid;
    };
    let authority = after.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return invalid; // no user name or password in a link
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n >= 1));
    if !host_ok(host) || !port_ok {
        return invalid;
    }
    Ok(Some(text.to_string()))
}

/// The name as an app name: trimmed, lowercase, without .exe or .lnk.
fn app_key(name: &str) -> String {
    let low = name.trim().to_lowercase();
    low.strip_suffix(".exe")
        .or_else(|| low.strip_suffix(".lnk"))
        .unwrap_or(&low)
        .trim()
        .to_string()
}

pub fn refused_app(name: &str) -> bool {
    let key = app_key(name);
    REFUSED.iter().any(|r| key.contains(r))
}

/// A path without `..` (and only under a drive or the home folder).
fn plain_path(p: &Path) -> bool {
    !p.components().any(|c| matches!(c, Component::ParentDir))
}

fn find_shortcut(env: &dyn OpenEnv, dir: &Path, want: &str, depth: usize) -> Option<PathBuf> {
    let entries = env.list(dir);
    for (name, _) in entries.iter().filter(|(_, is_dir)| !is_dir) {
        if name.to_lowercase() == want {
            return Some(dir.join(name));
        }
    }
    if depth == 0 {
        return None;
    }
    entries
        .iter()
        .filter(|(_, is_dir)| *is_dir)
        .find_map(|(name, _)| find_shortcut(env, &dir.join(name), want, depth - 1))
}

/// What `open "name"` opens, or why not.
pub fn resolve(name: &str, env: &dyn OpenEnv) -> Result<OpenTarget, String> {
    let n = name.trim();
    if n.is_empty() || n.contains('\0') || n.chars().any(char::is_control) {
        return Err("open_not_found".into());
    }
    if let Some(url) = link(n).map_err(str::to_string)? {
        return Ok(OpenTarget::Link(url));
    }
    let low = n.to_lowercase();
    // A path: a folder that exists, nothing else.
    let path = if n == "~" {
        Some(env.home())
    } else if let Some(rest) = n.strip_prefix("~\\").or_else(|| n.strip_prefix("~/")) {
        Some(env.home().join(rest))
    } else if n.len() >= 3 && n.as_bytes()[1] == b':' && matches!(n.as_bytes()[2], b'\\' | b'/') {
        Some(PathBuf::from(n))
    } else {
        None
    };
    if let Some(p) = path {
        return if plain_path(&p) && env.is_dir(&p) {
            Ok(OpenTarget::Folder(p))
        } else {
            Err("open_not_found: no such folder".into())
        };
    }
    if FOLDERS.contains(&low.as_str())
        && let Some(p) = env.known_folder(&low)
        && env.is_dir(&p)
    {
        return Ok(OpenTarget::Folder(p));
    }
    if n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("open_not_found".into());
    }
    if refused_app(n) {
        return Err("open_refused: Freefall does not open command lines or script hosts".into());
    }
    let key = app_key(n);
    let want = format!("{key}.lnk");
    for dir in env.start_menus() {
        if let Some(p) = find_shortcut(env, &dir, &want, START_MENU_DEPTH) {
            return Ok(OpenTarget::App(p));
        }
    }
    if let Some((_, exe)) = BUILT_IN.iter().find(|(k, _)| *k == key) {
        let p = env.system32().join(exe);
        if env.is_file(&p) {
            return Ok(OpenTarget::App(p));
        }
    }
    Err(format!("open_not_found: no app named {n:?}"))
}

// Windows paths (C:\...) in the fakes: these run on Windows only.
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A tiny file system: folders and files by full path.
    struct Fake {
        dirs: Vec<&'static str>,
        files: Vec<&'static str>,
    }

    impl OpenEnv for Fake {
        fn home(&self) -> PathBuf {
            PathBuf::from(r"C:\Users\u")
        }
        fn known_folder(&self, name: &str) -> Option<PathBuf> {
            let sub = match name {
                "home" | "home folder" => "",
                "downloads" => "Downloads",
                "desktop" => "Desktop",
                _ => return None,
            };
            Some(self.home().join(sub))
        }
        fn is_dir(&self, p: &Path) -> bool {
            let p = p.to_string_lossy().trim_end_matches('\\').to_string();
            self.dirs.iter().any(|d| *d == p)
        }
        fn is_file(&self, p: &Path) -> bool {
            self.files.iter().any(|f| Path::new(f) == p)
        }
        fn list(&self, dir: &Path) -> Vec<(String, bool)> {
            let mut out = BTreeMap::new();
            let prefix = format!("{}\\", dir.to_string_lossy());
            for (path, is_dir) in self
                .dirs
                .iter()
                .map(|d| (d, true))
                .chain(self.files.iter().map(|f| (f, false)))
            {
                if let Some(rest) = path.strip_prefix(&prefix)
                    && !rest.contains('\\')
                {
                    out.insert(rest.to_string(), is_dir);
                }
            }
            out.into_iter().collect()
        }
        fn start_menus(&self) -> Vec<PathBuf> {
            vec![PathBuf::from(r"C:\ProgramData\Start\Programs")]
        }
        fn system32(&self) -> PathBuf {
            PathBuf::from(r"C:\Windows\System32")
        }
    }

    fn env() -> Fake {
        Fake {
            dirs: vec![
                r"C:\Users\u",
                r"C:\Users\u\Downloads",
                r"C:\Users\u\Projects",
                r"C:\Data",
                r"C:\ProgramData\Start\Programs",
                r"C:\ProgramData\Start\Programs\Accessories",
            ],
            files: vec![
                r"C:\ProgramData\Start\Programs\Word.lnk",
                r"C:\ProgramData\Start\Programs\Accessories\Remote Desktop Connection.lnk",
                r"C:\ProgramData\Start\Programs\Windows PowerShell.lnk",
                r"C:\Windows\System32\notepad.exe",
                r"C:\Windows\System32\calc.exe",
                r"C:\Data\report.docx",
            ],
        }
    }

    #[test]
    fn apps_by_shortcut_or_built_in_name() {
        let e = env();
        let app = |p: &str| Ok(OpenTarget::App(PathBuf::from(p)));
        assert_eq!(resolve("Word", &e), app(r"C:\ProgramData\Start\Programs\Word.lnk"));
        assert_eq!(resolve(" word ", &e), app(r"C:\ProgramData\Start\Programs\Word.lnk"));
        assert_eq!(
            resolve("remote desktop connection", &e),
            app(r"C:\ProgramData\Start\Programs\Accessories\Remote Desktop Connection.lnk")
        );
        assert_eq!(resolve("Notepad", &e), app(r"C:\Windows\System32\notepad.exe"));
        assert_eq!(resolve("notepad.exe", &e), app(r"C:\Windows\System32\notepad.exe"));
        assert_eq!(resolve("Calculator", &e), app(r"C:\Windows\System32\calc.exe"));
        assert!(resolve("Paint", &e).is_err(), "built in, but not on this PC");
        assert!(resolve("Excel", &e).is_err());
    }

    #[test]
    fn shells_and_script_hosts_are_refused_even_with_a_shortcut() {
        let e = env();
        for name in [
            "Windows PowerShell",
            "powershell",
            "cmd",
            "cmd.exe",
            "Command Prompt",
            "Terminal",
            "wt",
            "wscript",
            "mshta",
            "regedit",
        ] {
            let got = resolve(name, &e);
            assert!(got.is_err(), "{name}: {got:?}");
        }
        assert!(resolve("powershell", &e).unwrap_err().starts_with("open_refused"));
    }

    #[test]
    fn folders_only_when_they_exist_and_never_files() {
        let e = env();
        let folder = |p: &str| Ok(OpenTarget::Folder(PathBuf::from(p)));
        assert_eq!(resolve("downloads", &e), folder(r"C:\Users\u\Downloads"));
        assert_eq!(resolve("Downloads", &e), folder(r"C:\Users\u\Downloads"));
        assert_eq!(resolve("~", &e), folder(r"C:\Users\u"));
        assert_eq!(resolve(r"~\Projects", &e), folder(r"C:\Users\u\Projects"));
        assert_eq!(resolve("~/Projects", &e), folder(r"C:\Users\u\Projects"));
        assert_eq!(resolve(r"C:\Data", &e), folder(r"C:\Data"));
        assert!(resolve(r"C:\Data\report.docx", &e).is_err(), "a file, not a folder");
        assert!(
            resolve(r"C:\Windows\System32\calc.exe", &e).is_err(),
            "a program by path"
        );
        assert!(resolve(r"C:\Data\..\Users", &e).is_err());
        assert!(resolve("desktop", &e).is_err(), "no Desktop folder on this PC");
        assert!(resolve(r"Programs\Word", &e).is_err(), "no partial paths");
    }

    #[test]
    fn links_only_web_and_mail_and_checked() {
        let e = env();
        let link_to = |u: &str| Ok(OpenTarget::Link(u.into()));
        assert_eq!(
            resolve("https://example.com/a?b=c#d", &e),
            link_to("https://example.com/a?b=c#d")
        );
        assert_eq!(
            resolve("http://example.com:8080", &e),
            link_to("http://example.com:8080")
        );
        assert_eq!(resolve("mailto:ann@example.com", &e), link_to("mailto:ann@example.com"));
        assert_eq!(
            resolve("mailto:ann@example.com?subject=Hi&body=Yes", &e),
            link_to("mailto:ann@example.com?subject=Hi&body=Yes")
        );
        for bad in [
            "file:///C:/Windows/System32/cmd.exe",
            "ms-settings:privacy",
            "javascript:alert(1)",
            "shell:startup",
            "search-ms:query=x",
        ] {
            assert_eq!(resolve(bad, &e), Err("open_scheme_refused".into()), "{bad}");
        }
        for bad in [
            "https://user:pw@example.com",
            "https://exa mple.com",
            "https://example.com:0",
            "https://example.com:99999",
            "https://",
            "https:example.com",
            "https://ex%41mple.com",
            "https://example.com/%0a",
            "https://example.com\\x",
            "mailto:ann@example.com?cc=bob@example.com",
            "mailto:a,b@example.com",
        ] {
            assert_eq!(resolve(bad, &e), Err("open_invalid_url".into()), "{bad}");
        }
        let long = format!("https://example.com/{}", "a".repeat(200));
        assert_eq!(resolve(&long, &e), Err("open_invalid_url".into()));
    }

    #[test]
    fn a_drive_letter_is_a_path_not_a_scheme() {
        assert_eq!(scheme_of(r"C:\Data"), None);
        assert_eq!(scheme_of("https://x"), Some("https".into()));
        assert_eq!(scheme_of("Notepad"), None);
    }
}
