//! Portable configuration and `Zone.Identifier` parser for NTFS Tools (`ToolKind::NtfsTools`).
//! Saved under `<exe_dir>\config\ntfs_tools.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NtfsToolsConfig {
    pub recursive_streams: bool,
    pub only_non_default_streams: bool,
    pub max_stream_files: usize,
    pub usn_max_entries: usize,
}

impl Default for NtfsToolsConfig {
    fn default() -> Self {
        Self {
            recursive_streams: false,
            only_non_default_streams: true,
            max_stream_files: 1000,
            usn_max_entries: 500,
        }
    }
}

impl NtfsToolsConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("ntfs_tools.json")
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneIdentifier {
    pub zone_id: Option<u32>,
    pub referrer_url: Option<String>,
    pub host_url: Option<String>,
}

impl ZoneIdentifier {
    pub fn zone_label(&self) -> &'static str {
        match self.zone_id {
            Some(0) => "0 — Local machine",
            Some(1) => "1 — Local intranet",
            Some(2) => "2 — Trusted sites",
            Some(3) => "3 — Internet",
            Some(4) => "4 — Restricted sites",
            Some(_) => "Unknown zone",
            None => "—",
        }
    }
}

pub fn parse_zone_identifier(text: &str) -> ZoneIdentifier {
    let mut zi = ZoneIdentifier::default();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("ZoneId") {
                zi.zone_id = val.parse().ok();
            } else if key.eq_ignore_ascii_case("ReferrerUrl") {
                zi.referrer_url = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("HostUrl") {
                zi.host_url = Some(val.to_string());
            }
        }
    }
    zi
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zone_identifier_ini() {
        let txt = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/\r\nHostUrl=https://cdn.example.com/app.zip\r\n";
        let zi = parse_zone_identifier(txt);
        assert_eq!(zi.zone_id, Some(3));
        assert_eq!(zi.zone_label(), "3 — Internet");
        assert_eq!(zi.referrer_url.as_deref(), Some("https://example.com/"));
        assert_eq!(zi.host_url.as_deref(), Some("https://cdn.example.com/app.zip"));
    }
}
