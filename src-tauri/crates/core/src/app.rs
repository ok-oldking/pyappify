use crate::path;
use crate::path::get_app_base_path;
use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::vec::Vec;
use tokio::io::AsyncWriteExt;
use tracing::{debug, info, warn};

pub const YML_FILE_NAME: &str = "pyappify.yml";
pub const UPDATE_METHOD_OPTION_MANUAL: &str = "MANUAL_UPDATE";
pub const UPDATE_METHOD_OPTION_AUTO: &str = "AUTO_UPDATE";
pub const UPDATE_METHOD_OPTION_AUTO_PRE_RELEASE: &str = "AUTO_UPDATE_PRE_RELEASE";
static APP_JSON_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn default_update_method_fn() -> String {
    UPDATE_METHOD_OPTION_AUTO.to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AppUpdateState {
    #[default]
    Idle,
    Updating,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct App {
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_launcher_version: Option<String>,
    #[serde(default)]
    pub current_version: Option<String>,
    #[serde(default, skip_serializing)]
    pub current_version_missing: bool,
    #[serde(default)]
    pub app_starting_version: Option<String>,
    #[serde(default)]
    pub update_note: Vec<String>,
    #[serde(default)]
    pub available_versions: Vec<String>,
    #[serde(default)]
    pub running: bool,
    #[serde(default = "default_last_start_fn")]
    pub last_start: DateTime<Utc>,
    #[serde(default)]
    pub current_profile: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default = "default_update_method_fn")]
    pub update_method: String,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub update_state: AppUpdateState,
    #[serde(default)]
    pub update_target_version: Option<String>,
    #[serde(default)]
    pub update_error: Option<String>,
    #[serde(default)]
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub show_add_defender: bool,
    /// How many of the newest release versions the app's repository keeps
    /// (with the prereleases newer than the oldest of them). `None` keeps all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_releases: Option<usize>,
}

fn default_last_start_fn() -> DateTime<Utc> {
    Utc::now()
}

impl App {
    /// Parse project configuration before resolving any paths beneath the output directory.
    pub fn from_yaml(text: &str) -> anyhow::Result<Self> {
        let mut app: Self = serde_yaml::from_str(text).context("Invalid pyappify.yml")?;
        anyhow::ensure!(
            !app.name.trim().is_empty()
                && !app.name.contains(['/', '\\', ':'])
                && !app.name.ends_with([' ', '.']),
            "Invalid application name {:?}",
            app.name
        );
        let first = app
            .profiles
            .first()
            .context("pyappify.yml needs at least one profile")?;
        if app.current_profile.is_empty() {
            app.current_profile.clone_from(&first.name);
        }
        apply_profile_inheritance(&mut app);
        app.normalize_preferences();
        Ok(app)
    }

    /// Packaging must never silently switch to the first profile.
    pub fn require_profile(&self, name: &str) -> anyhow::Result<&Profile> {
        let mut matches = self.profiles.iter().filter(|p| p.name == name);
        let profile = matches
            .next()
            .with_context(|| format!("Profile '{name}' not found in {YML_FILE_NAME}"))?;
        anyhow::ensure!(
            !name.trim().is_empty() && matches.next().is_none(),
            "Invalid or duplicate profile '{name}'"
        );
        Ok(profile)
    }

    pub fn get_repo_path(&self) -> PathBuf {
        path::get_app_repo_path(&self.name)
    }

    pub fn get_current_profile_settings(&self) -> &Profile {
        debug!(
            "get_current_profile_settings {} {}",
            self.current_profile,
            self.profiles.len()
        );
        self.get_profile(&self.current_profile)
            .expect("Critical: Default profile missing in AppConfig.")
    }

    pub fn get_profile(&self, profile_name: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.name == profile_name)
            .or_else(|| self.profiles.first())
    }

    pub fn effective_update_method(&self) -> &str {
        match self.update_method.as_str() {
            UPDATE_METHOD_OPTION_AUTO => UPDATE_METHOD_OPTION_AUTO,
            UPDATE_METHOD_OPTION_AUTO_PRE_RELEASE => UPDATE_METHOD_OPTION_AUTO_PRE_RELEASE,
            _ => UPDATE_METHOD_OPTION_MANUAL,
        }
    }

    pub fn normalize_preferences(&mut self) {
        if !matches!(
            self.update_method.as_str(),
            UPDATE_METHOD_OPTION_MANUAL
                | UPDATE_METHOD_OPTION_AUTO
                | UPDATE_METHOD_OPTION_AUTO_PRE_RELEASE
        ) {
            warn!(
                "Unknown update method '{}' for app '{}'. Resetting to '{}'.",
                self.update_method, self.name, UPDATE_METHOD_OPTION_AUTO
            );
            self.update_method = default_update_method_fn();
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub main_script: String,
    #[serde(default, alias = "uac")]
    pub admin: Option<bool>,
    #[serde(default)]
    pub use_pythonw: Option<bool>,
    #[serde(default)]
    pub show_add_defender: Option<bool>,
    #[serde(default)]
    pub requirements: String,
    #[serde(default, rename = "PYTHONPATH")]
    pub python_path: String,
    #[serde(default)]
    pub git_url: String,
    #[serde(default)]
    pub requires_python: String,
    #[serde(default)]
    pub pip_args: String,
}

impl Profile {
    pub fn is_admin(&self) -> bool {
        self.admin.unwrap_or(false)
    }

    pub fn use_pythonw(&self) -> bool {
        self.use_pythonw.unwrap_or(false)
    }

    pub fn show_add_defender(&self) -> bool {
        self.show_add_defender.unwrap_or(false)
    }
}

fn apply_profile_inheritance(config: &mut App) {
    if let Some(first_profile) = config.profiles.first().cloned() {
        for profile in config.profiles.iter_mut().skip(1) {
            if profile.main_script.is_empty() {
                profile.main_script = first_profile.main_script.clone();
            }
            if profile.requirements.is_empty() {
                profile.requirements = first_profile.requirements.clone();
            }
            if profile.python_path.is_empty() {
                profile.python_path = first_profile.python_path.clone();
            }
            if profile.git_url.is_empty() {
                profile.git_url = first_profile.git_url.clone();
            }
            if profile.requires_python.is_empty() {
                profile.requires_python = first_profile.requires_python.clone();
            }
            if profile.admin.is_none() {
                profile.admin = first_profile.admin;
            }
            if profile.use_pythonw.is_none() {
                profile.use_pythonw = first_profile.use_pythonw;
            }
            if profile.show_add_defender.is_none() {
                profile.show_add_defender = first_profile.show_add_defender;
            }
            if profile.pip_args.is_empty() {
                profile.pip_args = first_profile.pip_args.clone();
            }
        }
    }
}

pub fn update_app_from_yml(app: &mut App, file_path_str: &str) {
    let file_path = Path::new(file_path_str);

    if !file_path.exists() {
        return;
    }

    info!("update_app_from_yml: {}", file_path.display());

    let yaml_content = match fs::read_to_string(file_path) {
        Ok(content) => content,
        Err(e) => {
            warn!(
                "Error reading config file {}: {}. Not updating app '{}'.",
                file_path.display(),
                e,
                app.name
            );
            return;
        }
    };

    let mut parsed_app: App = match serde_yaml::from_str(&yaml_content) {
        Ok(app_from_yml) => app_from_yml,
        Err(e) => {
            warn!(
                "Error parsing YAML from {}: {}. Not updating app '{}'.",
                file_path.display(),
                e,
                app.name
            );
            return;
        }
    };

    apply_profile_inheritance(&mut parsed_app);

    app.icon = parsed_app.icon;
    app.website = parsed_app.website;
    app.minimum_launcher_version = parsed_app.minimum_launcher_version;
    app.profiles = parsed_app.profiles;
    app.keep_releases = parsed_app.keep_releases;

    if app.get_profile(&app.current_profile).is_none() {
        if let Some(first_profile) = app.profiles.first() {
            app.current_profile = first_profile.name.clone();
        }
    }
}

pub fn get_app_config_json_path(app_name: &str) -> PathBuf {
    get_app_base_path(app_name).join("app.json")
}

pub async fn save_app_config_to_json(app: &App) -> anyhow::Result<()> {
    let config_path = get_app_config_json_path(&app.name);
    let json_data = serde_json::to_string_pretty(app)
        .with_context(|| format!("Failed to serialize app config for {}", app.name))?;
    if let Some(parent) = config_path.parent() {
        tokio::fs::create_dir_all(parent).await.with_context(|| {
            format!(
                "Failed to create parent directory for app.json for {}",
                app.name
            )
        })?;
    }
    write_file_atomically(&config_path, json_data.as_bytes())
        .await
        .with_context(|| format!("Failed to write app.json for {}", app.name))?;
    debug!(
        "Saved app config for {} to {}",
        app.name,
        config_path.display()
    );
    Ok(())
}

async fn write_file_atomically(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let sequence = APP_JSON_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp_path = path.with_file_name(format!(".app.json.{}.{sequence}.tmp", std::process::id()));

    let write_result = async {
        let mut temp_file = tokio::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp_path)
            .await?;
        temp_file.write_all(contents).await?;
        temp_file.flush().await?;
        temp_file.sync_all().await?;
        drop(temp_file);

        crate::platform::replace_file(&temp_path, path)?;
        Ok::<(), std::io::Error>(())
    }
    .await;

    if write_result.is_err() {
        let _ = tokio::fs::remove_file(&temp_path).await;
    }
    write_result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        write_file_atomically, App, AppUpdateState, Profile, UPDATE_METHOD_OPTION_AUTO,
        UPDATE_METHOD_OPTION_MANUAL,
    };

    #[tokio::test]
    async fn atomically_replaces_existing_app_json() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pyappify-atomic-app-json-{}-{unique}",
            std::process::id()
        ));
        tokio::fs::create_dir_all(&root).await.unwrap();
        let config_path = root.join("app.json");
        tokio::fs::write(&config_path, br#"{"name":"old"}"#)
            .await
            .unwrap();

        write_file_atomically(&config_path, br#"{"name":"new"}"#)
            .await
            .unwrap();

        assert_eq!(
            tokio::fs::read_to_string(&config_path).await.unwrap(),
            r#"{"name":"new"}"#
        );
        assert_eq!(
            std::fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .count(),
            1
        );
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[test]
    fn icon_defaults_to_empty_when_omitted_from_yaml() {
        let app: App = serde_yaml::from_str("name: example\n").unwrap();
        assert!(app.icon.is_empty());
    }

    #[test]
    fn reads_relative_icon_path_from_yaml() {
        let app: App = serde_yaml::from_str("name: example\nicon: assets/icon.png\n").unwrap();
        assert_eq!(app.icon, "assets/icon.png");
    }

    #[test]
    fn website_is_optional_and_read_from_yaml() {
        let without_website: App = serde_yaml::from_str("name: example\n").unwrap();
        assert_eq!(without_website.website, None);

        let with_website: App =
            serde_yaml::from_str("name: example\nwebsite: https://example.com/downloads\n")
                .unwrap();
        assert_eq!(
            with_website.website.as_deref(),
            Some("https://example.com/downloads")
        );
    }

    #[test]
    fn accepts_uac_as_an_alias_for_profile_admin() {
        let profile: Profile =
            serde_yaml::from_str("name: release\nmain_script: main.py\nuac: true\n").unwrap();
        assert!(profile.is_admin());
    }

    #[test]
    fn app_preferences_have_per_app_defaults_when_omitted() {
        let app: App = serde_json::from_str(r#"{"name":"example"}"#).unwrap();

        assert_eq!(app.update_method, UPDATE_METHOD_OPTION_AUTO);
        assert!(!app.auto_start);
        assert_eq!(app.update_state, AppUpdateState::Idle);
        assert_eq!(app.update_target_version, None);
        assert_eq!(app.update_error, None);

        let saved = serde_json::to_value(app).unwrap();
        assert_eq!(saved["update_method"], UPDATE_METHOD_OPTION_AUTO);
        assert_eq!(saved["auto_start"], false);
        assert_eq!(saved["update_state"], "idle");
    }

    #[test]
    fn unknown_update_method_is_treated_as_manual() {
        let app: App = serde_json::from_str(
            r#"{"name":"example","update_method":"UNKNOWN","auto_start":true}"#,
        )
        .unwrap();

        assert_eq!(app.effective_update_method(), UPDATE_METHOD_OPTION_MANUAL);
        assert!(app.auto_start);
    }

    #[test]
    fn builder_uses_exact_profile_with_inherited_defaults() {
        let app = App::from_yaml("name: sample\nprofiles:\n  - name: main\n    git_url: source\n    requires_python: '3.12'\n    admin: true\n  - name: debug\n    admin: false").unwrap();
        let debug = app.require_profile("debug").unwrap();
        assert_eq!(debug.git_url, "source");
        assert_eq!(debug.requires_python, "3.12");
        assert!(!debug.is_admin());
        assert!(app.require_profile("missing").is_err());
    }

    #[test]
    fn invalid_root_and_ambiguous_profiles_fail_before_setup() {
        for name in ["", "..", "../outside", "a/b", "a\\b", "C:app"] {
            assert!(
                App::from_yaml(&format!("name: '{name}'\nprofiles: [{{name: release}}]")).is_err()
            );
        }
        assert!(App::from_yaml("name: sample\nprofiles: []").is_err());
        let app = App::from_yaml("name: sample\nprofiles: [{name: a}, {name: a}]").unwrap();
        assert!(app.require_profile("a").is_err());
    }
}
