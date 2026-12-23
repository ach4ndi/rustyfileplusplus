//! Portable configs and pure-Rust helpers for Glint / SpaceKnife / TRACE / File Locker tools.
//! Configs save under `<exe_dir>\config\`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

fn load_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_json<T: Serialize>(path: &Path, val: &T) {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(json) = serde_json::to_string_pretty(val) {
        let _ = std::fs::write(path, json);
    }
}

// ---------------------------------------------------------------------------
// 1. Time Machine (VSS + USN)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeMachineConfig {
    pub max_snapshots: usize,
    pub show_usn_events: bool,
    pub restore_suffix: String,
}

impl Default for TimeMachineConfig {
    fn default() -> Self {
        Self {
            max_snapshots: 20,
            show_usn_events: true,
            restore_suffix: ".restored".into(),
        }
    }
}

impl TimeMachineConfig {
    pub fn file_path(dir: &Path) -> PathBuf { dir.join("time_machine.json") }
    pub fn load(dir: &Path) -> Self { load_json(&Self::file_path(dir)) }
    pub fn save(&self, dir: &Path) { save_json(&Self::file_path(dir), self); }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VssShadow {
    pub id: String,
    pub creation_time: String,
    pub original_volume: String,
    pub shadow_volume: String,
}

/// Parses `vssadmin list shadows` stdout into [`VssShadow`] entries.
pub fn parse_vssadmin_shadows(output: &str) -> Vec<VssShadow> {
    let mut out = Vec::new();
    let mut cur: Option<VssShadow> = None;
    for raw in output.lines() {
        let line = raw.trim();
        if line.starts_with("Contents of shadow copy set") {
            if let Some(s) = cur.take() {
                if !s.shadow_volume.is_empty() {
                    out.push(s);
                }
            }
            cur = Some(VssShadow {
                id: String::new(),
                creation_time: String::new(),
                original_volume: String::new(),
                shadow_volume: String::new(),
            });
        } else if let Some(s) = cur.as_mut() {
            if let Some(rest) = line.strip_prefix("Shadow Copy ID:") {
                s.id = rest.trim().to_string();
            } else if line.contains("creation time:") {
                if let Some((_, rhs)) = line.split_once("creation time:") {
                    s.creation_time = rhs.trim().to_string();
                }
            } else if let Some(rest) = line.strip_prefix("Original Volume:") {
                s.original_volume = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("Shadow Copy Volume:") {
                s.shadow_volume = rest.trim().to_string();
            }
        }
    }
    if let Some(s) = cur {
        if !s.shadow_volume.is_empty() {
            out.push(s);
        }
    }
    out
}

/// Maps a live path like `C:\Users\me\docs` onto a VSS shadow volume path.
pub fn map_to_shadow_path(live: &Path, shadow_volume: &str) -> Option<PathBuf> {
    let s = live.to_string_lossy();
    let rest = if s.len() >= 3 && s.as_bytes()[1] == b':' && (s.as_bytes()[2] == b'\\' || s.as_bytes()[2] == b'/') {
        &s[3..]
    } else if s.len() == 2 && s.as_bytes()[1] == b':' {
        ""
    } else {
        return None;
    };
    let base = shadow_volume.trim_end_matches(['\\', '/']);
    if rest.is_empty() {
        Some(PathBuf::from(format!("{base}\\")))
    } else {
        Some(PathBuf::from(format!("{base}\\{rest}")))
    }
}

// ---------------------------------------------------------------------------
// 2. Folder Sync
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SyncMode {
    #[default]
    LeftToRight,
    RightToLeft,
    MirrorLeftToRight,
    TwoWayNewer,
}

impl SyncMode {
    pub const ALL: [Self; 4] = [Self::LeftToRight, Self::RightToLeft, Self::MirrorLeftToRight, Self::TwoWayNewer];
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "Left → Right",
            Self::RightToLeft => "Right → Left",
            Self::MirrorLeftToRight => "Mirror L → R",
            Self::TwoWayNewer => "Two-Way Newer",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderSyncConfig {
    pub default_mode: SyncMode,
    pub confirm_mirror_delete: bool,
    pub skip_hidden: bool,
}

impl Default for FolderSyncConfig {
    fn default() -> Self {
        Self {
            default_mode: SyncMode::LeftToRight,
            confirm_mirror_delete: true,
            skip_hidden: false,
        }
    }
}

impl FolderSyncConfig {
    pub fn file_path(dir: &Path) -> PathBuf { dir.join("folder_sync.json") }
    pub fn load(dir: &Path) -> Self { load_json(&Self::file_path(dir)) }
    pub fn save(&self, dir: &Path) { save_json(&Self::file_path(dir), self); }
}

// ---------------------------------------------------------------------------
// 3. SpaceKnife-style Disk Analyze UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorByMode {
    #[default]
    Theme,
    Category,
    Age,
}

impl ColorByMode {
    pub const ALL: [Self; 3] = [Self::Theme, Self::Category, Self::Age];
    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Category => "Category",
            Self::Age => "Age",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskAnalyzeUiConfig {
    pub color_by: ColorByMode,
    pub min_size_mb: u64, // 0 = All
    pub live_treemap_updates: bool,
    pub show_hover_card: bool,
}

impl Default for DiskAnalyzeUiConfig {
    fn default() -> Self {
        Self {
            color_by: ColorByMode::Theme,
            min_size_mb: 0,
            live_treemap_updates: true,
            show_hover_card: true,
        }
    }
}

impl DiskAnalyzeUiConfig {
    pub fn file_path(dir: &Path) -> PathBuf { dir.join("disk_analyze_ui.json") }
    pub fn load(dir: &Path) -> Self { load_json(&Self::file_path(dir)) }
    pub fn save(&self, dir: &Path) { save_json(&Self::file_path(dir), self); }
}

// ---------------------------------------------------------------------------
// 4. TRACE Forensics (Hex Viewer, Timeline, Quick Triage, YARA)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ForensicsConfig {
    pub hex_bytes_per_row: usize,
    pub triage_min_string_len: usize,
    pub timeline_include_usn: bool,
    pub yara_default_rule: String,
}

impl Default for ForensicsConfig {
    fn default() -> Self {
        Self {
            hex_bytes_per_row: 16,
            triage_min_string_len: 5,
            timeline_include_usn: false,
            yara_default_rule: String::new(),
        }
    }
}

impl ForensicsConfig {
    pub fn file_path(dir: &Path) -> PathBuf { dir.join("forensics_tools.json") }
    pub fn load(dir: &Path) -> Self { load_json(&Self::file_path(dir)) }
    pub fn save(&self, dir: &Path) { save_json(&Self::file_path(dir), self); }
}

/// Formats one row of a hex viewer (`offset`, `hex columns`, `ASCII`).
pub fn format_hex_row(offset: u64, bytes: &[u8]) -> (String, String, String) {
    let mut hex = String::with_capacity(48);
    let mut ascii = String::with_capacity(16);
    for (i, &b) in bytes.iter().enumerate() {
        if i == 8 {
            hex.push(' ');
        }
        hex.push_str(&format!("{b:02X} "));
        ascii.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
    }
    (format!("{offset:08X}"), hex, ascii)
}

#[derive(Debug, Clone, Default)]
pub struct ExtractedIndicators {
    pub urls: Vec<String>,
    pub emails: Vec<String>,
    pub ips: Vec<String>,
    pub strings: Vec<String>,
}

/// Extracts printable ASCII strings, URLs, emails, and IPv4 addresses from raw bytes.
pub fn extract_indicators(bytes: &[u8], min_len: usize, max_strings: usize) -> ExtractedIndicators {
    let min_len = min_len.max(3);
    let mut out = ExtractedIndicators::default();
    let mut cur = Vec::new();
    let mut flush = |buf: &mut Vec<u8>| {
        if buf.len() >= min_len {
            let s = String::from_utf8_lossy(buf).into_owned();
            for tok in s.split_whitespace() {
                if (tok.starts_with("http://") || tok.starts_with("https://")) && out.urls.len() < 200 && !out.urls.contains(&tok.to_string()) {
                    out.urls.push(tok.to_string());
                } else if tok.contains('@') && tok.contains('.') && tok.len() >= 5 && out.emails.len() < 200 && !out.emails.contains(&tok.to_string()) {
                    out.emails.push(tok.to_string());
                } else if is_ipv4(tok) && out.ips.len() < 200 && !out.ips.contains(&tok.to_string()) {
                    out.ips.push(tok.to_string());
                }
            }
            if out.strings.len() < max_strings {
                out.strings.push(s);
            }
        }
        buf.clear();
    };
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) {
            cur.push(b);
        } else {
            flush(&mut cur);
        }
    }
    flush(&mut cur);
    out
}

fn is_ipv4(s: &str) -> bool {
    let trimmed = s.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
}

// ---------------------------------------------------------------------------
// 5. File Lock Scanner & Process Unlocker
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileLockerConfig {
    pub confirm_end_process: bool,
    pub show_system_processes: bool,
    pub allow_delete_on_reboot: bool,
}

impl Default for FileLockerConfig {
    fn default() -> Self {
        Self {
            confirm_end_process: true,
            show_system_processes: false,
            allow_delete_on_reboot: false,
        }
    }
}

impl FileLockerConfig {
    pub fn file_path(dir: &Path) -> PathBuf { dir.join("file_locker.json") }
    pub fn load(dir: &Path) -> Self { load_json(&Self::file_path(dir)) }
    pub fn save(&self, dir: &Path) { save_json(&Self::file_path(dir), self); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vss_and_maps_shadow_path() {
        let sample = "\
Contents of shadow copy set ID: {1111}\r\n\
   Contained 1 shadow copies at creation time: 12/20/2026 10:00:00 AM\r\n\
      Shadow Copy ID: {2222}\r\n\
      Original Volume: (C:)\\\\?\\Volume{abc}\\\r\n\
      Shadow Copy Volume: \\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy3\r\n";
        let list = parse_vssadmin_shadows(sample);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "{2222}");
        let mapped = map_to_shadow_path(Path::new("C:\\Users\\me\\file.txt"), &list[0].shadow_volume).unwrap();
        assert_eq!(mapped, PathBuf::from(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\Users\me\file.txt"));
    }

    #[test]
    fn formats_hex_and_extracts_indicators() {
        let (off, hex, asc) = format_hex_row(0, b"Hello, world!\x00\x01\x02");
        assert_eq!(off, "00000000");
        assert!(hex.starts_with("48 65 6C 6C"));
        assert_eq!(asc, "Hello, world!...");
        let ind = extract_indicators(b"visit https://example.com mail a@b.co ip 10.0.0.1\x00", 5, 100);
        assert_eq!(ind.urls, vec!["https://example.com"]);
        assert_eq!(ind.emails, vec!["a@b.co"]);
        assert_eq!(ind.ips, vec!["10.0.0.1"]);
    }
}
