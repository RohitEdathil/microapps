//! Per-app settings stored in a JSON file next to the app.

use std::{io, path::PathBuf};

use rmcp::schemars;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::{
    core::context::Context,
    services::{apps::ensure_app_exists, database::DatabaseSettings, network::NetworkSettings},
};

/// File inside an app directory that holds its settings.
pub const SETTINGS_FILE: &str = "settings.json";

/// User-controlled settings for an app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AppSettings {
    #[serde(default)]
    pub database: DatabaseSettings,
    #[serde(default)]
    pub network: NetworkSettings,
}

/// Reads an app's settings, defaulting every absent field.
pub async fn get(ctx: &Context, app_id: &str, show_secrets: bool) -> io::Result<AppSettings> {
    let path = settings_path(ctx, app_id).await?;

    let mut settings = match fs::read_to_string(&path).await {
        Ok(contents) => serde_json::from_str(&contents).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid settings for app `{app_id}`: {error}"),
            )
        })?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => AppSettings::default(),
        Err(error) => return Err(error),
    };

    if !show_secrets {
        for domain in &mut settings.network.domains {
            for secret in &mut domain.secrets {
                secret.value.clear();
            }
        }
    }

    Ok(settings)
}

/// Replaces an app's settings and returns the written values.
pub async fn put(ctx: &Context, app_id: &str, settings: AppSettings) -> io::Result<AppSettings> {
    settings.network.validate()?;

    let path = settings_path(ctx, app_id).await?;
    let contents = serde_json::to_string_pretty(&settings)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

    fs::write(path, contents).await?;

    Ok(settings)
}

/// Resolves an app's settings file, verifying that the app exists.
async fn settings_path(ctx: &Context, app_id: &str) -> io::Result<PathBuf> {
    Ok(ensure_app_exists(ctx, app_id).await?.join(SETTINGS_FILE))
}

#[cfg(test)]
mod tests {
    use std::{
        fs as std_fs,
        path::{Path, PathBuf},
    };

    use super::*;
    use crate::services::{
        apps::{APP_ID_PREFIX, SOURCE_DIRECTORY},
        database::DatabaseSettings,
        network::{NetworkDomain, NetworkSecret, NetworkSettings},
    };
    use uuid::Uuid;

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-settings-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ))
    }

    fn add_app(data_dir: &Path) -> String {
        let app_id = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let source_dir = data_dir.join("apps").join(&app_id).join(SOURCE_DIRECTORY);

        std_fs::create_dir_all(&source_dir).expect("create source dir");
        std_fs::write(source_dir.join("index.html"), "<h1>app</h1>").expect("write index");

        app_id
    }

    #[test]
    fn defaults_to_disabled_access() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = Context::for_test(&data_dir);

        let settings =
            tauri::async_runtime::block_on(get(&ctx, &app_id, true)).expect("get settings");

        assert!(!settings.database.agent_live_data_access_allowed);
        assert!(settings.network.domains.is_empty());
        assert!(
            !data_dir
                .join("apps")
                .join(&app_id)
                .join(SETTINGS_FILE)
                .exists()
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn defaults_fields_within_an_empty_scope() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = Context::for_test(&data_dir);
        let path = data_dir.join("apps").join(&app_id).join(SETTINGS_FILE);

        std_fs::write(&path, r#"{"database":{}}"#).expect("write settings");

        let settings =
            tauri::async_runtime::block_on(get(&ctx, &app_id, true)).expect("get settings");
        assert!(!settings.database.agent_live_data_access_allowed);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn persists_settings_in_a_separate_file() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = Context::for_test(&data_dir);

        let written = tauri::async_runtime::block_on(put(
            &ctx,
            &app_id,
            AppSettings {
                database: DatabaseSettings {
                    agent_live_data_access_allowed: true,
                },
                network: NetworkSettings {
                    domains: vec![NetworkDomain {
                        domain: "api.example.com".to_owned(),
                        secrets: vec![],
                    }],
                },
            },
        ))
        .expect("put settings");

        assert!(written.database.agent_live_data_access_allowed);
        assert_eq!(written.network.domains[0].domain, "api.example.com");

        let loaded =
            tauri::async_runtime::block_on(get(&ctx, &app_id, true)).expect("get settings");
        assert_eq!(loaded, written);

        let path = data_dir.join("apps").join(&app_id).join(SETTINGS_FILE);
        let contents = std_fs::read_to_string(path).expect("read settings file");
        assert!(contents.contains("\"database\": {"));
        assert!(contents.contains("\"agent_live_data_access_allowed\": true"));
        assert!(contents.contains("\"network\": {"));
        assert!(contents.contains("\"api.example.com\""));

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn redacts_secret_values_unless_requested() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = Context::for_test(&data_dir);

        tauri::async_runtime::block_on(put(
            &ctx,
            &app_id,
            AppSettings {
                network: NetworkSettings {
                    domains: vec![NetworkDomain {
                        domain: "api.example.com".to_owned(),
                        secrets: vec![NetworkSecret {
                            name: "token".to_owned(),
                            value: "abc123".to_owned(),
                        }],
                    }],
                },
                ..AppSettings::default()
            },
        ))
        .expect("put settings");

        let redacted =
            tauri::async_runtime::block_on(get(&ctx, &app_id, false)).expect("get settings");
        assert_eq!(redacted.network.domains[0].domain, "api.example.com");
        assert_eq!(redacted.network.domains[0].secrets[0].name, "token");
        assert!(redacted.network.domains[0].secrets[0].value.is_empty());

        let full = tauri::async_runtime::block_on(get(&ctx, &app_id, true)).expect("get settings");
        assert_eq!(full.network.domains[0].secrets[0].value, "abc123");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_invalid_network_patterns() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let ctx = Context::for_test(&data_dir);
        let path = data_dir.join("apps").join(&app_id).join(SETTINGS_FILE);

        let error = tauri::async_runtime::block_on(put(
            &ctx,
            &app_id,
            AppSettings {
                network: NetworkSettings {
                    domains: vec![NetworkDomain {
                        domain: "*example.com".to_owned(),
                        secrets: vec![],
                    }],
                },
                ..AppSettings::default()
            },
        ))
        .expect_err("invalid patterns must be rejected");

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!path.exists(), "invalid settings must not be written");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_unknown_apps_and_invalid_ids() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(&data_dir).expect("create temp data dir");
        let ctx = Context::for_test(&data_dir);
        let unknown = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());

        let error =
            tauri::async_runtime::block_on(get(&ctx, &unknown, false)).expect_err("unknown app");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);

        let error =
            tauri::async_runtime::block_on(get(&ctx, "not-an-app-id", false)).expect_err("id");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }
}
