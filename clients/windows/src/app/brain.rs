//! How the app starts Python: the brain (`freefall.cli serve`) and the key and
//! update helpers (`freefall.winkeys`, `freefall.winupdate`), and how it
//! reads their answers. OS-neutral, so tested everywhere; `gui::proc` runs
//! them hidden on Windows.
//!
//! Installed: `<install>\brain\python\python.exe -I -B -m ...`, next to
//! Freefall.exe. `-I` (isolated) keeps PYTHONPATH and user site-packages from
//! loading code into the brain. Debug builds only (a developer's checkout):
//! FREEFALL_BRAIN_PYTHON names another python.exe and FREEFALL_BRAIN_PYTHONPATH
//! the source folder; then `-I` is left out so PYTHONPATH applies. Release
//! builds ignore both.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::bridge::Provider;

/// A Python command line: program, arguments, extra environment.
#[derive(Debug, Clone, PartialEq)]
pub struct PyCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Where Python comes from: the install folder, or a developer's override.
#[derive(Debug, Clone, PartialEq)]
pub struct PythonSource {
    pub python: PathBuf,
    /// A developer's source folder (PYTHONPATH); never in release builds.
    pub pythonpath: Option<String>,
}

impl PythonSource {
    /// The bundled Python next to the app.
    pub fn installed(install_dir: &Path) -> PythonSource {
        PythonSource {
            python: install_dir.join("brain").join("python").join("python.exe"),
            pythonpath: None,
        }
    }

    /// `installed`, or the developer overrides from `env` in debug builds.
    pub fn from_env(install_dir: &Path, env: impl Fn(&str) -> Option<String>) -> PythonSource {
        if cfg!(debug_assertions)
            && let Some(python) = env("FREEFALL_BRAIN_PYTHON").filter(|p| !p.is_empty())
        {
            return PythonSource {
                python: PathBuf::from(python),
                pythonpath: env("FREEFALL_BRAIN_PYTHONPATH").filter(|p| !p.is_empty()),
            };
        }
        PythonSource::installed(install_dir)
    }

    /// `python -I -B -m <module> <args>` (no -I with a developer PYTHONPATH).
    pub fn module(&self, module: &str, args: &[&str]) -> PyCommand {
        let mut all: Vec<String> = Vec::new();
        if self.pythonpath.is_none() {
            all.push("-I".into());
        }
        all.extend(["-B".into(), "-m".into(), module.into()]);
        all.extend(args.iter().map(|a| a.to_string()));
        let env = match &self.pythonpath {
            Some(p) => vec![("PYTHONPATH".to_string(), p.clone())],
            None => Vec::new(),
        };
        PyCommand {
            program: self.python.clone(),
            args: all,
            env,
        }
    }

    /// The brain: `freefall.cli serve`, with the offline demo planner when chosen.
    pub fn brain(&self, demo: bool) -> PyCommand {
        self.brain_with(demo, None)
    }

    /// `brain`, transcribing speech with `stt` (a model on this PC).
    pub fn brain_with(&self, demo: bool, stt: Option<&str>) -> PyCommand {
        let mut args = vec!["serve"];
        if demo {
            args.extend(["--provider", "fake:demo"]);
        }
        if let Some(stt) = stt {
            args.extend(["--stt", stt]);
        }
        self.module("freefall.cli", &args)
    }

    /// `freefall speech-model <action> <SPEECH_MODEL>`.
    pub fn speech(&self, action: &str) -> PyCommand {
        self.module("freefall.cli", &["speech-model", action, SPEECH_MODEL])
    }
}

/// Speech on this PC: the model the app offers, its name and download size.
/// Audio is transcribed here; only the text goes to the planner.
pub const SPEECH_MODEL: &str = "parakeet:v3";
pub const SPEECH_NAME: &str = "Parakeet v3";
pub const SPEECH_SIZE_MB: u32 = 671;
/// Where the model is kept (FREEFALL_MODELS_DIR for the brain), under
/// %LOCALAPPDATA%\Freefall.
pub const MODELS_DIR: &str = "models";
pub const MODELS_ENV: &str = "FREEFALL_MODELS_DIR";

/// What `speech-model status` says about SPEECH_MODEL.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeechStatus {
    Ready,
    /// The runtime is there; the model is not downloaded.
    Missing,
    /// This brain cannot transcribe (no local-stt extra, as on ARM64, or
    /// another Python): voice is off and the session is typed.
    Unsupported,
}

pub fn speech_status(stdout: &str) -> SpeechStatus {
    let mut status = SpeechStatus::Unsupported;
    for line in stdout.lines().map(str::trim) {
        match line {
            "unavailable" | "needs-runtime" => return SpeechStatus::Unsupported,
            _ => {
                if let Some(rest) = line.strip_prefix(SPEECH_MODEL).map(str::trim) {
                    status = match rest {
                        "ready" => SpeechStatus::Ready,
                        "missing" => SpeechStatus::Missing,
                        _ => SpeechStatus::Unsupported,
                    };
                }
            }
        }
    }
    status
}

/// One line of `speech-model install`.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeechLine {
    Progress(f64),
    Ready,
    Error(String),
}

pub fn speech_line(line: &str) -> Option<SpeechLine> {
    let line = line.trim();
    if line == "ready" {
        return Some(SpeechLine::Ready);
    }
    if let Some(why) = line.strip_prefix("error ") {
        return Some(SpeechLine::Error(why.trim().chars().take(300).collect()));
    }
    let p: f64 = line.strip_prefix("progress ")?.trim().parse().ok()?;
    p.is_finite().then(|| SpeechLine::Progress(p.clamp(0.0, 1.0)))
}

/// The last `n` non-empty lines of a log, for the page's error screen.
pub fn log_tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The last line of a helper's stdout that is a JSON object.
fn last_json<T: for<'de> Deserialize<'de>>(stdout: &str) -> Option<T> {
    stdout
        .lines()
        .rev()
        .map(str::trim)
        .filter(|l| l.starts_with('{'))
        .find_map(|l| serde_json::from_str(l).ok())
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeyService {
    pub vendor: String,
    pub label: String,
    #[serde(default)]
    pub saved: bool,
    #[serde(default)]
    pub in_environment: bool,
}

/// `winkeys info`.
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub services: Vec<KeyService>,
    #[serde(default)]
    pub preferred: Option<String>,
    #[serde(default)]
    pub sign_in_available: bool,
    #[serde(default)]
    pub claude_signed_in: bool,
    #[serde(default)]
    pub has_key: bool,
}

impl KeyInfo {
    pub fn parse(stdout: &str) -> Option<KeyInfo> {
        last_json::<KeyInfo>(stdout).filter(|k| k.ok)
    }

    /// The page's provider list: a key in the environment counts as saved.
    pub fn providers(&self) -> Vec<Provider> {
        self.services
            .iter()
            .map(|s| Provider {
                vendor: s.vendor.clone(),
                label: s.label.clone(),
                saved: s.saved || s.in_environment,
            })
            .collect()
    }
}

/// `winkeys save|remove|sign-in|sign-out`: Ok, or the error in words.
pub fn helper_outcome(stdout: &str) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Outcome {
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    }
    match last_json::<Outcome>(stdout) {
        Some(Outcome { ok: true, .. }) => Ok(()),
        Some(Outcome { error, .. }) => Err(error.unwrap_or_else(|| "it did not work".into())),
        None => Err("no answer from Freefall's key store".into()),
    }
}

/// `winupdate --check-json`.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct UpdateCheck {
    pub status: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
}

impl UpdateCheck {
    pub fn parse(stdout: &str) -> Option<UpdateCheck> {
        last_json(stdout)
    }

    /// The new version when one is waiting.
    pub fn available(&self) -> Option<&str> {
        (self.status == "available")
            .then_some(self.version.as_deref())
            .flatten()
    }
}

/// winupdate's exit code when the installer runs and the app must close.
pub const UPDATE_APPLYING: i32 = 10;

/// The installed version (version.txt, written by build-msi.ps1), else ours.
pub fn version(version_txt: Option<&str>) -> String {
    version_txt
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.len() < 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c)))
        .map(str::to_string)
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_on_this_pc_is_read_from_the_brain() {
        let src = PythonSource::installed(Path::new(r"C:\F"));
        assert_eq!(
            src.speech("install").args[4..],
            ["speech-model", "install", "parakeet:v3"]
        );
        let b = src.brain_with(false, Some(SPEECH_MODEL));
        assert_eq!(b.args[4..], ["serve", "--stt", "parakeet:v3"]);
        assert_eq!(src.brain(true).args, src.brain_with(true, None).args);
        let all = "parakeet:v3 ready\ncanary:180m-flash missing\nwhisper:small missing\n";
        assert_eq!(speech_status(all), SpeechStatus::Ready);
        assert_eq!(
            speech_status("parakeet:v3 missing\nwhisper:small ready\n"),
            SpeechStatus::Missing
        );
        assert_eq!(
            speech_status("needs-runtime\nparakeet:v3 missing\n"),
            SpeechStatus::Unsupported
        );
        assert_eq!(speech_status("unavailable\n"), SpeechStatus::Unsupported);
        assert_eq!(speech_status(""), SpeechStatus::Unsupported);
        assert_eq!(speech_line("progress 0.42"), Some(SpeechLine::Progress(0.42)));
        assert_eq!(speech_line("progress 7"), Some(SpeechLine::Progress(1.0)));
        assert_eq!(speech_line("progress NaN"), None);
        assert_eq!(speech_line("ready\r"), Some(SpeechLine::Ready));
        assert_eq!(
            speech_line("error Download failed (ConnectError). Check your connection and try again."),
            Some(SpeechLine::Error(
                "Download failed (ConnectError). Check your connection and try again.".into()
            ))
        );
        assert_eq!(speech_line("note: something else"), None);
    }

    #[test]
    fn the_installed_brain_runs_isolated() {
        let src = PythonSource::from_env(Path::new(r"C:\Program Files\Freefall"), |_| None);
        let cmd = src.brain(false);
        assert_eq!(
            cmd.program,
            Path::new(r"C:\Program Files\Freefall")
                .join("brain")
                .join("python")
                .join("python.exe")
        );
        assert_eq!(cmd.args, ["-I", "-B", "-m", "freefall.cli", "serve"]);
        assert!(cmd.env.is_empty());
        assert_eq!(src.brain(true).args[5..], ["--provider", "fake:demo"]);
        assert_eq!(
            src.module("freefall.winkeys", &["save", "openai"]).args,
            ["-I", "-B", "-m", "freefall.winkeys", "save", "openai"]
        );
    }

    #[test]
    fn developer_overrides_only_in_debug_builds() {
        let env = |k: &str| match k {
            "FREEFALL_BRAIN_PYTHON" => Some(r"C:\venv\python.exe".to_string()),
            "FREEFALL_BRAIN_PYTHONPATH" => Some(r"C:\src".to_string()),
            _ => None,
        };
        let src = PythonSource::from_env(Path::new(r"C:\x"), env);
        if cfg!(debug_assertions) {
            assert_eq!(src.python, PathBuf::from(r"C:\venv\python.exe"));
            let cmd = src.brain(true);
            assert_eq!(
                cmd.args,
                ["-B", "-m", "freefall.cli", "serve", "--provider", "fake:demo"]
            );
            assert_eq!(cmd.env, [("PYTHONPATH".to_string(), r"C:\src".to_string())]);
        } else {
            assert_eq!(src, PythonSource::installed(Path::new(r"C:\x")));
        }
    }

    #[test]
    fn helper_answers_are_read_from_their_last_json_line() {
        let info = KeyInfo::parse(
            "noise\n{\"ok\": true, \"services\": [{\"vendor\": \"openai\", \"label\": \"OpenAI\", \"url\": \"u\", \
             \"saved\": false, \"inEnvironment\": true}], \"preferred\": null, \"signInAvailable\": true, \
             \"claudeSignedIn\": false, \"hasKey\": true}\n",
        )
        .unwrap();
        assert!(info.has_key && info.sign_in_available && !info.claude_signed_in);
        assert_eq!(
            info.providers(),
            [Provider {
                vendor: "openai".into(),
                label: "OpenAI".into(),
                saved: true
            }]
        );
        assert_eq!(KeyInfo::parse("{\"ok\": false}"), None);
        assert_eq!(helper_outcome("{\"ok\": true}"), Ok(()));
        assert_eq!(
            helper_outcome("{\"ok\": false, \"error\": \"that does not look like an API key\"}"),
            Err("that does not look like an API key".into())
        );
        assert!(helper_outcome("Traceback ...").is_err());
        let up =
            UpdateCheck::parse(r#"{"status": "available", "version": "0.3.0", "current": "0.2.0", "detail": null}"#)
                .unwrap();
        assert_eq!(up.available(), Some("0.3.0"));
        assert_eq!(
            UpdateCheck::parse(r#"{"status": "current"}"#).unwrap().available(),
            None
        );
    }

    #[test]
    fn the_log_tail_and_the_version() {
        assert_eq!(log_tail("a\n\nb\nc\n\n", 2), "b\nc");
        assert_eq!(log_tail("", 5), "");
        assert_eq!(version(Some("1.2.3\r\n")), "1.2.3");
        assert_eq!(version(Some("<script>")), env!("CARGO_PKG_VERSION"));
        assert_eq!(version(None), env!("CARGO_PKG_VERSION"));
    }
}
