//! Persistent desktop settings.
//!
//! The shell keeps a small JSON document in the app's local data directory:
//! the node endpoint the portal talks to and the last window placement. Reads
//! are tolerant by design - a missing file falls back to defaults and a corrupt
//! one is quarantined, never silently overwritten - while writes are atomic so
//! a crash mid-save cannot truncate the document.

use std::{
    fs, io,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Where `drypt serve` listens unless another node is configured.
pub const DEFAULT_NODE_ENDPOINT: &str = "http://127.0.0.1:8787";

/// The persisted shell state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Base URL of the drypt node, e.g. `http://127.0.0.1:8787`.
    pub node_endpoint: String,
    /// Last window geometry, restored on the next launch.
    pub window: Option<WindowPlacement>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            node_endpoint: DEFAULT_NODE_ENDPOINT.to_owned(),
            window: None,
        }
    }
}

/// Outer window geometry in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Why a setting could not be stored.
#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("node endpoint must be an http(s) URL with a host, e.g. {DEFAULT_NODE_ENDPOINT}")]
    Endpoint,
    #[error("settings file: {0}")]
    Io(#[from] io::Error),
    #[error("settings file is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Settings backed by one JSON file.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    settings: Settings,
}

impl SettingsStore {
    /// Opens the document at `path`, falling back to defaults when it is
    /// absent. A file that does not parse is renamed to `*.corrupt.json` and
    /// replaced by defaults, so bad state is kept for inspection but never
    /// blocks a launch.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, SettingsError> {
        let path = path.into();
        let settings = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
                Ok(mut settings) => {
                    if !valid_endpoint(&settings.node_endpoint) {
                        settings.node_endpoint = DEFAULT_NODE_ENDPOINT.to_owned();
                    }
                    settings
                }
                Err(_) => {
                    let _ = fs::rename(&path, path.with_extension("corrupt.json"));
                    Settings::default()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(error) => return Err(SettingsError::Io(error)),
        };
        Ok(Self { path, settings })
    }

    /// A store starting from defaults that writes to `path` on the next save.
    pub fn from_defaults(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            settings: Settings::default(),
        }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Replaces the node endpoint and saves. The endpoint is validated before
    /// anything is written, and a failed save rolls the value back.
    pub fn set_node_endpoint(&mut self, endpoint: &str) -> Result<(), SettingsError> {
        let endpoint = endpoint.trim().trim_end_matches('/');
        if !valid_endpoint(endpoint) {
            return Err(SettingsError::Endpoint);
        }
        let previous = std::mem::replace(&mut self.settings.node_endpoint, endpoint.to_owned());
        if let Err(error) = self.save() {
            self.settings.node_endpoint = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Records the window placement and saves, rolling back on failure.
    pub fn set_window(&mut self, placement: WindowPlacement) -> Result<(), SettingsError> {
        let previous = self.settings.window.replace(placement);
        if let Err(error) = self.save() {
            self.settings.window = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Writes to a sibling temporary file and renames it into place, so a
    /// reader only ever sees a complete document.
    fn save(&self) -> Result<(), SettingsError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(&self.settings)?)?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

/// Whether `endpoint` is an absolute http(s) URL with a non-empty authority
/// and, when a port is given, a numeric one in range.
pub fn valid_endpoint(endpoint: &str) -> bool {
    if endpoint.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(rest) = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return false;
    }
    if let Some((host, port)) = authority.rsplit_once(':') {
        if port.is_empty() {
            return false;
        }
        if port.chars().all(|c| c.is_ascii_digit()) {
            return !host.is_empty()
                && port
                    .parse::<u16>()
                    .map(|port| port != 0)
                    .unwrap_or(false);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A unique scratch directory per test, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "drypt-settings-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_missing_file_opens_with_defaults() {
        let scratch = Scratch::new();
        let store = SettingsStore::open(scratch.file()).unwrap();
        assert_eq!(store.get().node_endpoint, DEFAULT_NODE_ENDPOINT);
        assert_eq!(store.get().window, None);
    }

    #[test]
    fn values_round_trip_through_disk() {
        let scratch = Scratch::new();
        let mut store = SettingsStore::open(scratch.file()).unwrap();
        let placement = WindowPlacement {
            x: 40,
            y: 60,
            width: 1280,
            height: 800,
        };
        store.set_node_endpoint("http://10.0.0.4:9000/").unwrap();
        store.set_window(placement).unwrap();

        let reopened = SettingsStore::open(scratch.file()).unwrap();
        assert_eq!(reopened.get().node_endpoint, "http://10.0.0.4:9000");
        assert_eq!(reopened.get().window, Some(placement));
        assert!(
            !scratch.file().with_extension("json.tmp").exists(),
            "the temporary file is renamed, not left behind"
        );
    }

    #[test]
    fn corrupt_files_are_quarantined_not_lost() {
        let scratch = Scratch::new();
        fs::write(scratch.file(), b"{ this is not json").unwrap();
        let store = SettingsStore::open(scratch.file()).unwrap();
        assert_eq!(store.get().node_endpoint, DEFAULT_NODE_ENDPOINT);
        let quarantine = scratch.file().with_extension("corrupt.json");
        assert_eq!(fs::read(quarantine).unwrap(), b"{ this is not json");
        assert!(!scratch.file().exists());
    }

    #[test]
    fn an_empty_endpoint_in_the_file_is_repaired() {
        let scratch = Scratch::new();
        fs::write(scratch.file(), br#"{"node_endpoint":""}"#).unwrap();
        let store = SettingsStore::open(scratch.file()).unwrap();
        assert_eq!(store.get().node_endpoint, DEFAULT_NODE_ENDPOINT);
    }

    #[test]
    fn invalid_endpoints_are_refused_before_writing() {
        let scratch = Scratch::new();
        let mut store = SettingsStore::open(scratch.file()).unwrap();
        assert!(matches!(
            store.set_node_endpoint("127.0.0.1:8787"),
            Err(SettingsError::Endpoint)
        ));
        assert_eq!(store.get().node_endpoint, DEFAULT_NODE_ENDPOINT);
        assert!(!scratch.file().exists(), "nothing reached disk");
    }

    #[test]
    fn endpoint_validation() {
        for good in [
            "http://127.0.0.1:8787",
            "https://node.example.org",
            "https://node.example.org/drypt",
            "http://[::1]:9000",
            "http://localhost",
        ] {
            assert!(valid_endpoint(good), "{good} should be valid");
        }
        for bad in [
            "",
            "127.0.0.1:8787",
            "ftp://node.example.org",
            "http://",
            "http://:8787",
            "http://node:0",
            "http://node:99999",
            "http://node example.org",
        ] {
            assert!(!valid_endpoint(bad), "{bad} should be invalid");
        }
    }
}
