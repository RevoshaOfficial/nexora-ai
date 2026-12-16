//! Native KDE Secret Service (`org.freedesktop.secrets` / `ksecretd`) key store.
//!
//! Linux/KDE equivalent of macOS Keychain: API keys live in KDE Wallet via the
//! FreeDesktop Secret Service D-Bus API and are injected into the brain process
//! environment only when launching `freefall serve` — never written to plaintext files.

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::blocking::Connection;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    const DEST: &str = "org.freedesktop.secrets";
    const SERVICE_PATH: &str = "/org/freedesktop/secrets";
    const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
    const COLLECTION_PATH: &str = "/org/freedesktop/secrets/aliases/default";
    const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
    const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
    const SESSION_IFACE: &str = "org.freedesktop.Secret.Session";

    type SecretStruct = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    fn e<E: std::fmt::Display>(err: E) -> String {
        format!("secret-service: {err}")
    }

    struct Session {
        conn: Connection,
        path: OwnedObjectPath,
    }

    impl Session {
        fn open() -> Result<Self, String> {
            let conn = zbus::blocking::connection::Builder::session()
                .map_err(e)?
                .method_timeout(Duration::from_secs(5))
                .build()
                .map_err(e)?;
            let (_output, session_path): (OwnedValue, OwnedObjectPath) = conn
                .call_method(
                    Some(DEST),
                    SERVICE_PATH,
                    Some(SERVICE_IFACE),
                    "OpenSession",
                    &("plain", Value::from("")),
                )
                .map_err(e)?
                .body()
                .deserialize()
                .map_err(e)?;
            Ok(Self {
                conn,
                path: session_path,
            })
        }

        fn unlock(&self, objects: &[ObjectPath<'_>]) -> Result<(), String> {
            let _ = self.conn.call_method(
                Some(DEST),
                SERVICE_PATH,
                Some(SERVICE_IFACE),
                "Unlock",
                &(objects,),
            );
            Ok(())
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = self.conn.call_method(
                Some(DEST),
                &self.path,
                Some(SESSION_IFACE),
                "Close",
                &(),
            );
        }
    }

    fn attrs(vendor: &str) -> HashMap<&'static str, &str> {
        let mut m = HashMap::new();
        m.insert("application", "freefall");
        m.insert("vendor", vendor);
        m
    }

    pub fn get_key(vendor: &str) -> Result<Option<String>, String> {
        let s = Session::open()?;
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = s
            .conn
            .call_method(
                Some(DEST),
                SERVICE_PATH,
                Some(SERVICE_IFACE),
                "SearchItems",
                &(attrs(vendor),),
            )
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;

        let item = if let Some(p) = unlocked.into_iter().next() {
            p
        } else if let Some(p) = locked.into_iter().next() {
            s.unlock(&[ObjectPath::from(&p)])?;
            p
        } else {
            return Ok(None);
        };

        let (_sess, _params, secret, _content_type): SecretStruct = s
            .conn
            .call_method(
                Some(DEST),
                &item,
                Some(ITEM_IFACE),
                "GetSecret",
                &(ObjectPath::from(&s.path),),
            )
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;

        let text = String::from_utf8(secret).map_err(|_| "secret is not UTF-8".to_string())?;
        let trimmed = text.trim().to_string();
        Ok((!trimmed.is_empty()).then_some(trimmed))
    }

    pub fn set_key(vendor: &str, value: &str) -> Result<(), String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return delete_key(vendor);
        }
        let s = Session::open()?;
        let col_path = ObjectPath::try_from(COLLECTION_PATH).map_err(e)?;
        s.unlock(&[col_path.clone()])?;

        let label = format!("Freefall API Key ({vendor})");
        let mut attr_map: HashMap<String, String> = HashMap::new();
        attr_map.insert("application".into(), "freefall".into());
        attr_map.insert("vendor".into(), vendor.to_string());

        let mut props: HashMap<&str, Value<'_>> = HashMap::new();
        props.insert("org.freedesktop.Secret.Item.Label", Value::from(label.as_str()));
        props.insert("org.freedesktop.Secret.Item.Attributes", Value::from(attr_map));

        let secret = (
            ObjectPath::from(&s.path),
            Vec::<u8>::new(),
            trimmed.as_bytes().to_vec(),
            "text/plain",
        );

        let (_item, _prompt): (OwnedObjectPath, OwnedObjectPath) = s
            .conn
            .call_method(
                Some(DEST),
                COLLECTION_PATH,
                Some(COLLECTION_IFACE),
                "CreateItem",
                &(props, secret, true),
            )
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;
        Ok(())
    }

    pub fn delete_key(vendor: &str) -> Result<(), String> {
        let s = Session::open()?;
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = s
            .conn
            .call_method(
                Some(DEST),
                SERVICE_PATH,
                Some(SERVICE_IFACE),
                "SearchItems",
                &(attrs(vendor),),
            )
            .map_err(e)?
            .body()
            .deserialize()
            .map_err(e)?;
        for item in unlocked.into_iter().chain(locked) {
            let _ = s.conn.call_method(Some(DEST), &item, Some(ITEM_IFACE), "Delete", &());
        }
        Ok(())
    }
}

/// Vendors supported by Freefall and their environment variable names.
pub const KEY_VENDORS: &[(&str, &str)] = &[
    ("openai", "OPENAI_API_KEY"),
    ("anthropic", "ANTHROPIC_API_KEY"),
    ("gemini", "GEMINI_API_KEY"),
    ("openrouter", "OPENROUTER_API_KEY"),
    ("deepseek", "DEEPSEEK_API_KEY"),
    ("vercel", "AI_GATEWAY_API_KEY"),
    ("openai-compatible", "OPENAI_COMPATIBLE_API_KEY"),
    ("deepgram", "DEEPGRAM_API_KEY"),
    ("typesafe", "TYPESAFE_API_KEY"),
    ("dashscope", "DASHSCOPE_API_KEY"),
];

pub fn get_key(vendor: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Ok(Some(v)) = imp::get_key(vendor) {
        return Some(v);
    }
    // Fallback to environment variable if not stored in KDE Wallet.
    for &(v, env_name) in KEY_VENDORS {
        if v == vendor
            && let Ok(val) = std::env::var(env_name)
            && !val.trim().is_empty()
        {
            return Some(val.trim().to_string());
        }
    }
    None
}

pub fn set_key(vendor: &str, value: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        imp::set_key(vendor, value)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (vendor, value);
        Err("secret service is Linux-only".into())
    }
}

pub fn delete_key(vendor: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        imp::delete_key(vendor)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = vendor;
        Ok(())
    }
}

/// Collect all keys stored in KDE Wallet as `(ENV_VAR, value)` pairs for brain launch.
pub fn env_pairs() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for &(vendor, env_name) in KEY_VENDORS {
        if let Some(val) = get_key(vendor) {
            out.push((env_name.to_string(), val));
        }
    }
    out
}
