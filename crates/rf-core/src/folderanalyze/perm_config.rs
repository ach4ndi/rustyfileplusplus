//! Portable configuration for the Permissions Reporter tab (`ToolKind::PermissionsReporter`).
//! Saved under `<exe_dir>\config\permissions_reporter.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PermReporterConfig {
    pub include_files: bool,
    pub only_non_inheriting_files: bool,
    pub include_hidden: bool,
    pub max_depth: u32, // 0 = unlimited
    pub auto_start_on_open: bool,
}

impl Default for PermReporterConfig {
    fn default() -> Self {
        Self {
            include_files: true,
            only_non_inheriting_files: true,
            include_hidden: true,
            max_depth: 0,
            auto_start_on_open: true,
        }
    }
}

impl PermReporterConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("permissions_reporter.json")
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
        let cfg = PermReporterConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: PermReporterConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
}
