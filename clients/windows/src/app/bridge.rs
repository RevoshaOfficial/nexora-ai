//! The JSON bridge between the page (ui/) and the host: ui/CONTRACT.md.
//!
//! Messages from the page are parsed into [`UiMsg`]; anything else (an
//! unknown type, a malformed message) is ignored, as the contract says. A
//! key in `saveKey` is kept in a [`Secret`], whose `Debug` never shows it.

use serde::{Deserialize, Serialize};

/// A value that must never be printed or logged (an API key).
#[derive(Deserialize, Clone, PartialEq)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Page to host.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UiMsg {
    Ready,
    Run {
        text: String,
        mode: String,
    },
    Stop,
    SetMode {
        mode: String,
    },
    SignInClaude,
    SignOutClaude,
    SaveKey {
        vendor: String,
        key: Secret,
    },
    RemoveKey {
        vendor: String,
    },
    UseDemo,
    Retry,
    OpenLog,
    CheckUpdate,
    ApplyUpdate,
    Hide,
    Quit,
    StartSession,
    EndSession,
    GiveConsent,
    InstallSpeech,
    SessionText {
        text: String,
    },
    Confirm {
        id: String,
        allow: bool,
    },
    Mute {
        on: bool,
    },
    OverlayRects {
        rects: Vec<Rect>,
        /// What the overlay draws; absent from an older page.
        #[serde(default)]
        shown: Vec<Rect>,
    },
    OverlayInput {
        open: bool,
    },
    #[serde(other)]
    Unknown,
}

impl UiMsg {
    /// The message, or None for JSON that is not one (ignored).
    pub fn parse(json: &str) -> Option<UiMsg> {
        match serde_json::from_str::<UiMsg>(json) {
            Ok(UiMsg::Unknown) | Err(_) => None,
            Ok(m) => Some(m),
        }
    }
}

/// The modes a typed task can run in.
pub const MODES: [&str; 3] = ["dry-run", "background", "drive"];

pub fn valid_mode(mode: &str) -> bool {
    MODES.contains(&mode)
}

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub vendor: String,
    pub label: String,
    pub saved: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Update {
    pub version: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Speech {
    pub ready: bool,
    pub installing: bool,
    pub progress: f64,
    pub size_mb: u32,
    pub name: String,
}

/// Everything the page shows; sent whole whenever a field changes.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// "starting", "ready" or "error".
    pub brain: String,
    pub detail: String,
    pub needs_setup: bool,
    pub provider: String,
    pub providers: Vec<Provider>,
    pub claude_signed_in: bool,
    pub mode: String,
    pub voice: bool,
    pub version: String,
    pub update: Option<Update>,
    pub consented: bool,
    pub speech: Option<Speech>,
    pub shares_with: String,
    /// Where speech goes when voice is on: "" when it stays on this PC.
    pub voice_shares_with: String,
    /// Background mode's app: the window that was in front before Freefall.
    pub target: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            brain: "starting".into(),
            detail: String::new(),
            needs_setup: false,
            provider: String::new(),
            providers: Vec::new(),
            claude_signed_in: false,
            mode: "dry-run".into(),
            voice: false,
            version: String::new(),
            update: None,
            consented: false,
            speech: None,
            shares_with: String::new(),
            voice_shares_with: String::new(),
            target: None,
        }
    }
}

/// Host to page.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HostMsg {
    State(Box<State>),
    Focus {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    TaskStarted {
        id: u64,
        text: String,
        mode: String,
    },
    Step {
        id: u64,
        index: usize,
        label: String,
        status: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        ms: Option<u64>,
    },
    Say {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<u64>,
        text: String,
    },
    TaskEnded {
        id: u64,
        outcome: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Notice {
        level: String,
        text: String,
    },
    Session {
        status: String,
        muted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    Level {
        value: f64,
    },
    Heard {
        text: String,
        #[serde(rename = "final")]
        is_final: bool,
    },
    ConfirmRequest {
        id: String,
        summary: String,
    },
    ConfirmClosed {
        id: String,
    },
}

impl HostMsg {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn notice(level: &str, text: impl Into<String>) -> HostMsg {
        HostMsg::Notice {
            level: level.into(),
            text: text.into(),
        }
    }
}

/// What the page shows for the brain's planner: the offline demo by name.
pub fn provider_label(provider: &str) -> String {
    match provider {
        "" => String::new(),
        p if p.starts_with("fake:") => "Offline demo".into(),
        p => p.to_string(),
    }
}

/// Who gets screenshots and typed requests: the vendor's own name.
pub fn shares_with(provider: &str) -> String {
    let vendor = provider.split(':').next().unwrap_or_default();
    match vendor {
        "" => String::new(),
        "fake" => String::new(),
        "anthropic" => "Anthropic (Claude)".into(),
        "openai" | "openai-responses" => "OpenAI".into(),
        "openrouter" => "OpenRouter".into(),
        "gemini" | "google" => "Google (Gemini)".into(),
        "deepseek" => "DeepSeek".into(),
        "ollama" => "Ollama on this PC".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_messages_parse_and_unknown_ones_are_ignored() {
        assert_eq!(UiMsg::parse(r#"{"type":"ready"}"#), Some(UiMsg::Ready));
        assert_eq!(
            UiMsg::parse(r#"{"type":"run","text":"open notepad","mode":"dry-run"}"#),
            Some(UiMsg::Run {
                text: "open notepad".into(),
                mode: "dry-run".into()
            })
        );
        assert_eq!(
            UiMsg::parse(r#"{"type":"confirm","id":"c1","allow":true}"#),
            Some(UiMsg::Confirm {
                id: "c1".into(),
                allow: true
            })
        );
        assert_eq!(
            UiMsg::parse(r#"{"type":"overlayRects","rects":[{"x":1,"y":2,"w":3,"h":4}]}"#),
            Some(UiMsg::OverlayRects {
                rects: vec![Rect {
                    x: 1.0,
                    y: 2.0,
                    w: 3.0,
                    h: 4.0
                }],
                shown: Vec::new(),
            })
        );
        assert_eq!(UiMsg::parse(r#"{"type":"somethingNew","x":1}"#), None);
        assert_eq!(UiMsg::parse(r#"{"type":"run"}"#), None, "fields missing");
        assert_eq!(UiMsg::parse("not json"), None);
        assert_eq!(UiMsg::parse(r#""a string""#), None);
    }

    #[test]
    fn a_key_never_shows_in_debug_output() {
        let m = UiMsg::parse(r#"{"type":"saveKey","vendor":"openai","key":"sk-very-secret-123456"}"#).unwrap();
        let shown = format!("{m:?}");
        assert!(!shown.contains("sk-very-secret"), "{shown}");
        assert!(matches!(m, UiMsg::SaveKey { key: Secret(k), .. } if k == "sk-very-secret-123456"));
    }

    #[test]
    fn host_messages_serialise_as_the_contract_says() {
        let state = HostMsg::State(Box::default()).to_json();
        let v: serde_json::Value = serde_json::from_str(&state).unwrap();
        assert_eq!(v["type"], "state");
        assert_eq!(v["brain"], "starting");
        assert_eq!(v["needsSetup"], false);
        assert_eq!(v["claudeSignedIn"], false);
        assert!(v["update"].is_null());
        assert!(v.get("sharesWith").is_some() && v.get("consented").is_some());
        assert_eq!(HostMsg::Focus { reason: None }.to_json(), r#"{"type":"focus"}"#);
        assert_eq!(
            HostMsg::Focus {
                reason: Some("session".into())
            }
            .to_json(),
            r#"{"type":"focus","reason":"session"}"#
        );
        assert_eq!(
            HostMsg::Step {
                id: 1,
                index: 0,
                label: "Click".into(),
                status: "done".into(),
                ms: Some(1200)
            }
            .to_json(),
            r#"{"type":"step","id":1,"index":0,"label":"Click","status":"done","ms":1200}"#
        );
        assert_eq!(
            HostMsg::Heard {
                text: "hi".into(),
                is_final: true
            }
            .to_json(),
            r#"{"type":"heard","text":"hi","final":true}"#
        );
        assert_eq!(
            HostMsg::TaskEnded {
                id: 2,
                outcome: "stopped".into(),
                detail: None
            }
            .to_json(),
            r#"{"type":"taskEnded","id":2,"outcome":"stopped"}"#
        );
    }

    #[test]
    fn the_demo_is_named_for_the_page() {
        assert_eq!(provider_label("fake:demo"), "Offline demo");
        assert_eq!(
            provider_label("anthropic:claude-haiku-5-5"),
            "anthropic:claude-haiku-5-5"
        );
        assert_eq!(shares_with("anthropic:claude-haiku-5-5"), "Anthropic (Claude)");
        assert_eq!(shares_with("fake:demo"), "");
        assert!(valid_mode("drive") && !valid_mode("guide"));
    }
}
