use crate::config_manager::GLOBAL_CONFIG_STATE;
use crate::utils::defender::is_defender_excluded;
use anyhow::{anyhow, Context};
pub use pyappify_core::app::*;
use std::fs;
use tracing::{debug, error, info, warn};
pub fn read_embedded_app() -> App {
    let yml_content = fs::read_to_string("pyappify.yml")
        .unwrap_or_else(|_| include_str!("../assets/pyappify.yml").to_string());
    App::from_yaml(&yml_content).expect("Failed to parse pyappify.yml")
}

pub(crate) async fn load_app_config_from_json(app_name: &str) -> anyhow::Result<Option<App>> {
    let config_path = get_app_config_json_path(app_name);
    if !config_path.exists() {
        return Ok(None);
    }
    let json_data = tokio::fs::read_to_string(&config_path)
        .await
        .with_context(|| format!("Failed to read app.json for {}", app_name))?;

    let json_value: serde_json::Value = serde_json::from_str(&json_data)
        .with_context(|| format!("Failed to parse app.json as JSON for {}", app_name))?;
    let has_update_method = json_value.get("update_method").is_some();
    let has_auto_start = json_value.get("auto_start").is_some();

    match serde_json::from_value::<App>(json_value) {
        Ok(mut app) => {
            if app.name != app_name {
                warn!("App name mismatch in app.json ('{}') and directory ('{}'). Correcting to directory name: '{}'.", app.name, app_name, app_name);
                app.name = app_name.to_string();
            }

            if !has_update_method || !has_auto_start {
                if let Some(config_state) = GLOBAL_CONFIG_STATE.get() {
                    let (legacy_update_method, legacy_auto_start) =
                        config_state.lock().unwrap().legacy_app_preferences();
                    let mut migrated = false;
                    if !has_update_method {
                        if let Some(update_method) = legacy_update_method {
                            app.update_method = update_method;
                            migrated = true;
                        }
                    }
                    if !has_auto_start {
                        if let Some(auto_start) = legacy_auto_start {
                            app.auto_start = auto_start;
                            migrated = true;
                        }
                    }
                    if migrated {
                        info!(
                            "Migrated legacy global preferences into app.json for '{}'.",
                            app_name
                        );
                    }
                }
            }

            app.normalize_preferences();

            let profile = app.get_current_profile_settings();
            debug!("app {} current profile: {:?}", app.name, profile);
            if profile.show_add_defender() {
                match is_defender_excluded().await {
                    Ok(excluded) => {
                        app.show_add_defender = !excluded;
                    }
                    Err(e) => {
                        app.show_add_defender = false;
                        warn!("Could not check defender exclusion for {}: {}", app.name, e);
                    }
                }
            }

            Ok(Some(app))
        }
        Err(e) => {
            error!(
                "Failed to deserialize app.json for {}: {}. Content sample: {}",
                app_name,
                e,
                json_data.chars().take(200).collect::<String>()
            );
            Err(anyhow!(
                "Failed to deserialize app.json for {}: {}",
                app_name,
                e
            ))
        }
    }
}
