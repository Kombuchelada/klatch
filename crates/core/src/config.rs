//! Where things live on disk, the server address, and the password in the system keyring.

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs};
use serde::{Deserialize, Serialize};

const APP: &str = "klatch";

#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub database: PathBuf,
    pub cache: PathBuf,
    /// What makes the desktop start the app, if it exists.
    pub autostart: PathBuf,
}

impl Paths {
    /// Standard XDG locations, readable only by the user: they hold message history.
    pub fn standard() -> Result<Self> {
        let dirs = ProjectDirs::from("", "", APP).context("no home directory")?;
        for dir in [dirs.config_dir(), dirs.data_dir(), dirs.cache_dir()] {
            fs::create_dir_all(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self {
            config: dirs.config_dir().join("config.toml"),
            database: dirs.data_dir().join("messages.db"),
            cache: dirs.cache_dir().to_owned(),
            autostart: BaseDirs::new()
                .context("no home directory")?
                .config_dir()
                .join("autostart/io.github.kombuchelada.klatch.desktop"),
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub server: String,
    /// Whether applets and scripts may list chats and answer.
    #[serde(default)]
    pub applets: bool,
    /// Whether closing the window quits, instead of leaving the app in the tray.
    #[serde(default)]
    pub quit_on_close: bool,
    /// What the desktop last answered. Only for a sandbox, which can't look for itself.
    #[serde(default)]
    pub start_at_login: bool,
}

impl Config {
    pub fn load(paths: &Paths) -> Self {
        fs::read_to_string(&paths.config)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        Ok(fs::write(&paths.config, toml::to_string(self)?)?)
    }
}

/// Accepts what people paste: spaces, a trailing slash, or no scheme.
pub fn normalize_server(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() || s.contains("://") {
        s.to_owned()
    } else {
        format!("https://{s}")
    }
}

pub async fn load_password(server: &str) -> Result<Option<String>> {
    // For scripts and for testing without a keyring.
    if let Some(file) = std::env::var_os("KLATCH_PASSWORD_FILE") {
        let password = fs::read_to_string(file).context("reading KLATCH_PASSWORD_FILE")?;
        return Ok(Some(password.trim_end_matches(['\r', '\n']).to_owned()));
    }
    let keyring = oo7::Keyring::new().await?;
    keyring.unlock().await?;
    let items = keyring
        .search_items(&vec![("app", APP), ("server", server)])
        .await?;
    let Some(item) = items.first() else {
        return Ok(None);
    };
    Ok(Some(String::from_utf8(
        item.secret().await?.as_bytes().to_vec(),
    )?))
}

pub async fn save_password(server: &str, password: &str) -> Result<()> {
    let keyring = oo7::Keyring::new().await?;
    keyring.unlock().await?;
    let attributes = vec![("app", APP), ("server", server)];
    keyring
        .create_item("Klatch server password", &attributes, password, true)
        .await?;
    Ok(())
}
