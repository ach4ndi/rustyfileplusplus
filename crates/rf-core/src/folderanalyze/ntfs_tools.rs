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
    pub frag_recursive: bool,
    pub frag_max_files: usize,
    pub frag_only_fragmented: bool,
    pub bad_only_errors: bool,
    pub bad_sector_chunk_kb: u32,
    pub bad_sector_max_files: usize,
}

impl Default for NtfsToolsConfig {
    fn default() -> Self {
        Self {
            recursive_streams: false,
            only_non_default_streams: true,
            max_stream_files: 0,
            usn_max_entries: 0,
            frag_recursive: true,
            frag_max_files: 0,
            frag_only_fragmented: false,
            bad_only_errors: false,
            bad_sector_chunk_kb: 64,
            bad_sector_max_files: 0,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragExtent {
    pub vcn_start: u64,
    pub lcn_start: i64,
    pub clusters: u64,
    pub start_sector: Option<u64>,
    pub end_sector: Option<u64>,
}

/// Convert a cluster run `(lcn_start, clusters)` into inclusive `(start_sector, end_sector)`.
/// Returns `None` for sparse/unallocated extents (`lcn_start < 0`) or zero clusters/sectors.
pub fn lcn_to_sector_range(lcn_start: i64, clusters: u64, sectors_per_cluster: u64) -> Option<(u64, u64)> {
    if lcn_start < 0 || clusters == 0 || sectors_per_cluster == 0 {
        return None;
    }
    let start = (lcn_start as u64).saturating_mul(sectors_per_cluster);
    let total_sectors = clusters.saturating_mul(sectors_per_cluster);
    let end = start.saturating_add(total_sectors.saturating_sub(1));
    Some((start, end))
}

#[derive(Debug, Clone)]
pub struct FileFragReport {
    pub path: PathBuf,
    pub size: u64,
    pub fragments: usize,
    pub total_clusters: u64,
    pub sectors_per_cluster: u64,
    pub extents: Vec<FragExtent>,
    pub error: Option<String>,
}

impl FileFragReport {
    pub fn is_fragmented(&self) -> bool {
        self.fragments > 1
    }

    pub fn sector_summary(&self) -> String {
        let allocated: Vec<&FragExtent> = self.extents.iter().filter(|e| e.lcn_start >= 0).collect();
        if allocated.is_empty() {
            return if self.size == 0 { "Empty / Resident".into() } else { "—".into() };
        }
        let preview: Vec<String> = allocated
            .iter()
            .take(3)
            .filter_map(|e| Some(format!("{}..{}", e.start_sector?, e.end_sector?)))
            .collect();
        if allocated.len() > 3 {
            format!("{} (+{} more)", preview.join(", "), allocated.len() - 3)
        } else {
            preview.join(", ")
        }
    }
}

#[derive(Debug, Clone)]
pub struct BadSectorHit {
    pub byte_offset: u64,
    pub length: u64,
    pub sector_start: Option<u64>,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct FileBadSectorReport {
    pub path: PathBuf,
    pub size: u64,
    pub bytes_read: u64,
    pub bad_ranges: Vec<BadSectorHit>,
    pub error: Option<String>,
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

    #[test]
    fn lcn_to_sector_range_handles_sparse_and_normal_extents() {
        assert_eq!(lcn_to_sector_range(-1, 4, 8), None);
        assert_eq!(lcn_to_sector_range(100, 0, 8), None);
        assert_eq!(lcn_to_sector_range(100, 2, 8), Some((800, 815)));
    }

    #[test]
    fn ntfs_tools_config_round_trips_new_fields() {
        let mut cfg = NtfsToolsConfig::default();
        cfg.frag_recursive = false;
        cfg.bad_sector_chunk_kb = 256;
        let json = serde_json::to_string(&cfg).unwrap();
        let back: NtfsToolsConfig = serde_json::from_str(&json).unwrap();
        assert!(!back.frag_recursive);
        assert_eq!(back.bad_sector_chunk_kb, 256);
    }
}
