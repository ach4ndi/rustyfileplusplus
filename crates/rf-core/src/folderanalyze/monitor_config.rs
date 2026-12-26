//! Portable configuration for the Folder Monitor tab (`ToolKind::FolderMonitor`).
//! Saved under `<exe_dir>\config\folder_monitor.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderMonitorConfig {
    pub recursive: bool,
    pub auto_start_on_open: bool,
    pub include_hidden: bool,
    pub watch_create: bool,
    pub watch_modify: bool,
    pub watch_remove: bool,
    pub watch_rename: bool,
    pub max_events: usize,
}

impl Default for FolderMonitorConfig {
    fn default() -> Self {
        Self {
            recursive: true,
            auto_start_on_open: true,
            include_hidden: false,
            watch_create: true,
            watch_modify: true,
            watch_remove: true,
            watch_rename: true,
            max_events: 0,
        }
    }
}

impl FolderMonitorConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("folder_monitor.json")
    }

    pub fn load(config_dir: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(Self::file_path(config_dir)) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::file_path(config_dir), json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_round_trips_json() {
        let cfg = FolderMonitorConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: FolderMonitorConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
