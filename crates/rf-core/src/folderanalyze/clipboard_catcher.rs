//! Clipboard Catcher core data model, preferences, type detection, secret masking,
//! offline text transforms, deduplication, pruning, and portable JSON persistence.
//!
//! Inspired by Beetroot, ClipPocket, Clipboard Studio, PasteBar, Clipcat, Ditto, and CopyQ.
//! Disabled by default (`ClipboardPrefs::enabled == false`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipKind {
    Text,
    Url,
    Code,
    FileList,
    Image,
}

impl ClipKind {
    pub fn label(self) -> &'static str {
        match self {
            ClipKind::Text => "Text",
            ClipKind::Url => "URL",
            ClipKind::Code => "Code",
            ClipKind::FileList => "Files",
            ClipKind::Image => "Image",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub id: String,
    pub kind: ClipKind,
    /// Raw text payload for Text/Url/Code, newline-joined paths for FileList,
    /// or image filename/label for Image.
    pub text: String,
    /// Relative filename inside `cache/clipboard/` for Image entries.
    #[serde(default)]
    pub image_file: Option<String>,
    /// Unix timestamp in seconds when captured.
    pub captured_at: u64,
    /// Foreground app exe name (best effort, e.g. `notepad.exe`).
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_secret: bool,
    /// Simple content hash used for deduplication.
    #[serde(default)]
    pub hash: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardPrefs {
    /// Disabled by default — no polling, disk writes, or tray menu entry when false.
    pub enabled: bool,
    pub poll_interval_ms: u64,
    pub persist_history: bool,
    pub max_items: usize,
    pub capture_text: bool,
    pub capture_files: bool,
    pub capture_images: bool,
    pub dedupe_consecutive: bool,
    pub mask_secrets: bool,
    pub ignored_apps: Vec<String>,
    pub save_default_dir: String,
    pub save_ask_folder: bool,
    pub save_text_ext: String,
    pub show_preview_pane: bool,
}

impl Default for ClipboardPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            poll_interval_ms: 500,
            persist_history: true,
            max_items: 0,
            capture_text: true,
            capture_files: true,
            capture_images: true,
            dedupe_consecutive: true,
            mask_secrets: true,
            ignored_apps: vec![
                "keepass.exe".into(),
                "keepassxc.exe".into(),
                "1password.exe".into(),
                "bitwarden.exe".into(),
            ],
            save_default_dir: String::new(),
            save_ask_folder: true,
            save_text_ext: "txt".into(),
            show_preview_pane: true,
        }
    }
}

impl ClipboardPrefs {
    pub fn load(config_dir: &Path) -> Self {
        std::fs::read_to_string(config_dir.join("clipboard_catcher.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(config_dir.join("clipboard_catcher.json"), data)
    }

    pub fn is_app_ignored(&self, exe_name: &str) -> bool {
        if exe_name.is_empty() {
            return false;
        }
        let lower = exe_name.to_ascii_lowercase();
        self.ignored_apps
            .iter()
            .any(|a| !a.trim().is_empty() && a.trim().to_ascii_lowercase() == lower)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteSpecialPrefs {
    /// "png" | "jpg" | "webp"
    pub image_format: String,
    /// 50..=100
    pub image_quality: u8,
    pub image_prefix: String,
    pub image_timestamp_suffix: bool,
    pub image_prompt_name: bool,
    /// "txt" | "md" | "json" | "log"
    pub text_ext: String,
    pub text_prefix: String,
    pub text_prompt_name: bool,
    /// 0..=9
    pub zip_level: u8,
    pub zip_default_name: String,
    /// true = readable YYYY-MM-DD_HH-MM-SS, false = Unix seconds
    pub backup_readable_time: bool,
    pub keep_prev_snapshot: bool,
    pub share_image_format_with_catcher: bool,
}

impl Default for PasteSpecialPrefs {
    fn default() -> Self {
        Self {
            image_format: "png".into(),
            image_quality: 90,
            image_prefix: "pasted".into(),
            image_timestamp_suffix: false,
            image_prompt_name: false,
            text_ext: "txt".into(),
            text_prefix: "pasted".into(),
            text_prompt_name: false,
            zip_level: 5,
            zip_default_name: "Pasted.zip".into(),
            backup_readable_time: true,
            keep_prev_snapshot: true,
            share_image_format_with_catcher: true,
        }
    }
}

impl PasteSpecialPrefs {
    pub fn load(config_dir: &Path) -> Self {
        std::fs::read_to_string(config_dir.join("paste_special.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(config_dir.join("paste_special.json"), data)
    }

    pub fn normalized_image_ext(&self) -> &'static str {
        match self.image_format.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => "jpg",
            "webp" => "webp",
            _ => "png",
        }
    }

    pub fn normalized_text_ext(&self) -> &'static str {
        match self.text_ext.to_ascii_lowercase().as_str() {
            "md" => "md",
            "json" => "json",
            "log" => "log",
            _ => "txt",
        }
    }
}

pub fn history_path(config_dir: &Path) -> PathBuf {
    config_dir.join("clipboard_history.json")
}

pub fn image_cache_dir(config_dir: &Path) -> PathBuf {
    config_dir.parent().unwrap_or(config_dir).join("cache").join("clipboard")
}

pub fn load_history(config_dir: &Path) -> Vec<ClipboardEntry> {
    std::fs::read_to_string(history_path(config_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_history(config_dir: &Path, entries: &[ClipboardEntry]) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let data = serde_json::to_string_pretty(entries)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(history_path(config_dir), data)
}

pub fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn detect_text_kind(text: &str) -> ClipKind {
    let t = text.trim();
    if t.is_empty() {
        return ClipKind::Text;
    }
    if !t.contains('\n') && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("ftp://")) {
        return ClipKind::Url;
    }
    let code_markers = [
        "fn ", "pub fn ", "let mut ", "impl ", "struct ", "enum ",
        "function ", "const ", "=>", "import ", "export ", "class ",
        "def ", "return ", "#include", "SELECT ", "INSERT INTO",
        "{\n", "};\n", "```",
    ];
    let lines = t.lines().count();
    let hits = code_markers.iter().filter(|m| t.contains(**m)).count();
    if hits >= 2 || (lines >= 2 && hits >= 1 && t.contains('{') && t.contains('}')) {
        return ClipKind::Code;
    }
    ClipKind::Text
}

pub fn looks_like_secret(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.len() > 4096 {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if t.starts_with("sk-") && t.len() >= 20 {
        return true;
    }
    if t.starts_with("ghp_") || t.starts_with("gho_") || t.starts_with("github_pat_") {
        return true;
    }
    if t.starts_with("AKIA") && t.len() >= 16 {
        return true;
    }
    if t.starts_with("eyJ") && t.matches('.').count() == 2 && !t.contains(' ') {
        return true;
    }
    if (lower.contains("password=") || lower.contains("api_key=") || lower.contains("secret=")) && !t.contains('\n') {
        return true;
    }
    false
}

pub fn mask_preview(text: &str, max_chars: usize) -> String {
    let n = text.chars().count();
    if n <= 8 {
        return "•".repeat(n.max(4));
    }
    let prefix: String = text.chars().take(4).collect();
    let dots = "•".repeat((n - 4).min(max_chars.saturating_sub(4)).min(16));
    format!("{prefix}{dots}")
}

/// Inserts a new entry at index 0, applying optional dedupe and pruning unpinned entries past `max_items`.
pub fn push_entry(entries: &mut Vec<ClipboardEntry>, entry: ClipboardEntry, max_items: usize, dedupe: bool) {
    if dedupe {
        if let Some(pos) = entries.iter().position(|e| e.kind == entry.kind && e.hash == entry.hash && e.text == entry.text) {
            let mut existing = entries.remove(pos);
            existing.captured_at = entry.captured_at;
            if !entry.source_app.is_empty() {
                existing.source_app = entry.source_app;
            }
            entries.insert(0, existing);
            return;
        }
    }
    entries.insert(0, entry);
    if max_items > 0 {
        let cap = max_items.clamp(20, 2000);
        while entries.len() > cap {
            if let Some(idx) = entries.iter().rposition(|e| !e.pinned) {
                entries.remove(idx);
            } else {
                break;
            }
        }
    }
}

pub fn format_timestamp_compact(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    let s = sod % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}{mo:02}{d:02}_{h:02}{m:02}{s:02}")
}

pub fn format_timestamp_readable(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    let s = sod % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}_{h:02}-{m:02}-{s:02}")
}

pub fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let cand = dir.join(filename);
    if !cand.exists() {
        return cand;
    }
    let p = Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
    for i in 1..10_000 {
        let next = if ext.is_empty() {
            format!("{stem} ({i})")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let c = dir.join(next);
        if !c.exists() {
            return c;
        }
    }
    dir.join(format!("{stem}_copy.{ext}"))
}

pub fn save_filename(entry: &ClipboardEntry, index: usize, text_ext: &str, image_ext: &str) -> String {
    let stamp = format_timestamp_compact(entry.captured_at);
    let ext = match entry.kind {
        ClipKind::Image => image_ext,
        ClipKind::FileList => "txt",
        _ => text_ext,
    };
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let final_ext = if clean_ext.is_empty() { "txt" } else { clean_ext.as_str() };
    format!("clip_{stamp}_{:03}.{final_ext}", index + 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTransform {
    Trim,
    DedupeLines,
    SortLines,
    Uppercase,
    Lowercase,
    StripBlankLines,
}

pub fn transform_text(input: &str, op: TextTransform) -> String {
    match op {
        TextTransform::Trim => input.trim().to_string(),
        TextTransform::Uppercase => input.to_uppercase(),
        TextTransform::Lowercase => input.to_lowercase(),
        TextTransform::StripBlankLines => input
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        TextTransform::SortLines => {
            let mut lines: Vec<&str> = input.lines().collect();
            lines.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
            lines.join("\n")
        }
        TextTransform::DedupeLines => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for l in input.lines() {
                if seen.insert(l) {
                    out.push(l);
                }
            }
            out.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_detection_works() {
        assert_eq!(detect_text_kind("https://example.com/a/b"), ClipKind::Url);
        assert_eq!(detect_text_kind("fn main() {\n    let mut x = 1;\n}"), ClipKind::Code);
        assert_eq!(detect_text_kind("hello world"), ClipKind::Text);
    }

    #[test]
    fn secret_masking_detects_tokens() {
        assert!(looks_like_secret("sk-1234567890abcdefghijklmnop"));
        assert!(looks_like_secret("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert!(looks_like_secret("api_key=abcdef123456"));
        assert!(!looks_like_secret("normal clipboard note"));
        assert!(mask_preview("sk-1234567890abcdefgh", 16).starts_with("sk-1"));
        assert!(mask_preview("sk-1234567890abcdefgh", 16).contains('•'));
    }

    #[test]
    fn push_entry_dedupes_and_preserves_pinned() {
        let mut entries = Vec::new();
        let make = |id: &str, text: &str, pinned: bool| ClipboardEntry {
            id: id.into(),
            kind: ClipKind::Text,
            text: text.into(),
            image_file: None,
            captured_at: 1,
            source_app: "app.exe".into(),
            pinned,
            tags: Vec::new(),
            is_secret: false,
            hash: fnv1a_hash(text.as_bytes()),
        };
        push_entry(&mut entries, make("1", "pinned", true), 20, true);
        for i in 0..25 {
            push_entry(&mut entries, make(&format!("n{i}"), &format!("item {i}"), false), 20, true);
        }
        assert_eq!(entries.len(), 20);
        assert!(entries.iter().any(|e| e.text == "pinned" && e.pinned));

        // Dedupe moves existing entry to index 0
        push_entry(&mut entries, make("dup", "item 10", false), 20, true);
        assert_eq!(entries[0].text, "item 10");
        assert_eq!(entries.iter().filter(|e| e.text == "item 10").count(), 1);
    }

    #[test]
    fn text_transforms_work() {
        assert_eq!(transform_text("  hi  ", TextTransform::Trim), "hi");
        assert_eq!(transform_text("b\na\nc", TextTransform::SortLines), "a\nb\nc");
        assert_eq!(transform_text("a\nb\na\nc", TextTransform::DedupeLines), "a\nb\nc");
        assert_eq!(transform_text("a\n\n  \nb", TextTransform::StripBlankLines), "a\nb");
    }

    #[test]
    fn default_prefs_are_disabled() {
        let p = ClipboardPrefs::default();
        assert!(!p.enabled);
        let ps = PasteSpecialPrefs::default();
        assert_eq!(ps.normalized_image_ext(), "png");
    }
}
