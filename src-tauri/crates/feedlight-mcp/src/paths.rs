//! Where Feedlight keeps its data, and the "AI assistants" switch in its settings.

use std::path::{Path, PathBuf};

/// Bundle identifiers of the release and dev builds (see tauri.conf.json and
/// tauri.dev.conf.json). Each has its own data folder.
const RELEASE_ID: &str = "app.feedlight";
const DEV_ID: &str = "app.feedlight.dev";

/// Settings key the app writes when the user turns on Settings → Integrations.
pub const ENABLED_KEY: &str = "mcp_enabled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir(PathBuf);

impl DataDir {
    #[cfg(test)]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Resolves the data folder from the command line: `--profile dev` picks the
    /// dev build's folder, `--data-dir <path>` overrides both.
    pub fn from_args(args: &[String], home: &Path) -> Result<Self, String> {
        let mut profile = "release";
        let mut explicit: Option<PathBuf> = None;
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--profile" => {
                    profile = it
                        .next()
                        .map(String::as_str)
                        .ok_or("--profile needs a value")?;
                }
                "--data-dir" => {
                    explicit = Some(it.next().ok_or("--data-dir needs a value")?.into());
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }
        if let Some(path) = explicit {
            return Ok(Self(path));
        }
        let id = match profile {
            "release" => RELEASE_ID,
            "dev" => DEV_ID,
            other => return Err(format!("unknown profile '{other}' (use release or dev)")),
        };
        Ok(Self(home.join("Library/Application Support").join(id)))
    }

    pub fn db_path(&self) -> PathBuf {
        self.0.join("feedlight.db")
    }

    fn settings_path(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    /// Whether the user has turned on access for AI assistants. Read on every
    /// tool call so turning it off takes effect immediately. A missing or
    /// unreadable settings file counts as off.
    pub fn access_enabled(&self) -> bool {
        std::fs::read_to_string(self.settings_path())
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get(ENABLED_KEY).and_then(serde_json::Value::as_bool))
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults_to_the_release_data_folder() {
        let dir = DataDir::from_args(&[], Path::new("/Users/me")).unwrap();
        assert_eq!(
            dir.db_path(),
            PathBuf::from("/Users/me/Library/Application Support/app.feedlight/feedlight.db")
        );
    }

    #[test]
    fn dev_profile_uses_the_dev_folder() {
        let dir = DataDir::from_args(&args(&["--profile", "dev"]), Path::new("/h")).unwrap();
        assert_eq!(
            dir,
            DataDir::new("/h/Library/Application Support/app.feedlight.dev")
        );
    }

    #[test]
    fn data_dir_overrides_profile() {
        let a = args(&["--profile", "dev", "--data-dir", "/tmp/x"]);
        assert_eq!(
            DataDir::from_args(&a, Path::new("/h")).unwrap(),
            DataDir::new("/tmp/x")
        );
    }

    #[test]
    fn rejects_unknown_arguments() {
        assert!(DataDir::from_args(&args(&["--nope"]), Path::new("/h")).is_err());
        assert!(DataDir::from_args(&args(&["--profile", "beta"]), Path::new("/h")).is_err());
        assert!(DataDir::from_args(&args(&["--profile"]), Path::new("/h")).is_err());
    }

    #[test]
    fn access_follows_the_settings_file() {
        let tmp = std::env::temp_dir().join(format!("feedlight-mcp-gate-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let dir = DataDir::new(&tmp);
        let settings = tmp.join("settings.json");

        let _ = std::fs::remove_file(&settings);
        assert!(!dir.access_enabled(), "missing file is off");

        std::fs::write(&settings, r#"{"tts_engine":"system"}"#).unwrap();
        assert!(!dir.access_enabled(), "missing key is off");

        std::fs::write(&settings, r#"{"mcp_enabled":true}"#).unwrap();
        assert!(dir.access_enabled());

        std::fs::write(&settings, r#"{"mcp_enabled":false}"#).unwrap();
        assert!(!dir.access_enabled());

        std::fs::write(&settings, "not json").unwrap();
        assert!(!dir.access_enabled(), "unreadable file is off");

        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
