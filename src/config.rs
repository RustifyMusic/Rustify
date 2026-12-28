//! Non-secret settings. The refresh token lives in the credential store instead.
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub client_id: String,
    /// "en" or "tr"; empty follows the system.
    #[serde(default)]
    pub language: String,
    /// Whether to offer lyrics from LRCLIB. They are only requested on the lyrics page.
    #[serde(default = "yes")]
    pub lyrics: bool,
}

fn yes() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self { client_id: String::new(), language: String::new(), lyrics: true }
    }
}

impl Config {
    pub fn load() -> Self {
        path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = path().ok_or_else(|| Error::Other("No settings folder found".into()))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_string_pretty(self).expect("settings serialise"))?;
        Ok(())
    }
}

fn path() -> Option<PathBuf> {
    Some(directories::ProjectDirs::from("", "", "rustify")?.config_dir().join("config.json"))
}

pub fn is_client_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}
