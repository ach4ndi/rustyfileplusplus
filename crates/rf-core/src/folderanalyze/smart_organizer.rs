//! Portable config, classification modes, and format definitions for the
//! 4-step File Organizer (`Scan -> Analyze -> Review -> Apply Changes`).
//! Saved under `<exe_dir>\config\smart_organizer.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DOC_EXTS: &[&str] = &[
    "pdf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "txt", "md", "markdown",
    "rtf", "csv", "tsv", "json", "xml", "yml", "yaml", "ini", "cfg", "conf",
    "log", "html", "htm", "tex", "rst",
];

pub const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff", "tga", "psd",
    "hdr", "pic", "pnm", "ppm", "pgm", "pbm", "heic", "heif", "avif", "ico", "svg",
];

pub const IMAGE_VISUAL_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "bmp", "gif", "webp", "tga", "psd", "hdr", "pic",
    "pnm", "ppm", "pgm", "pbm",
];

pub const MEDIA_EXTS: &[&str] = &[
    "aac", "aif", "aiff", "alac", "ape", "flac", "m4a", "mp3", "ogg", "oga",
    "opus", "wav", "wma", "3gp", "avi", "flv", "m4v", "mkv", "mov", "mp4",
    "mpeg", "mpg", "mts", "m2ts", "ts", "webm", "wmv",
];

pub const AUDIO_EXTS: &[&str] = &[
    "aac", "aif", "aiff", "alac", "ape", "flac", "m4a", "mp3", "ogg", "oga", "opus", "wav", "wma",
];

pub fn ext_lower(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_doc_ext(ext: &str) -> bool {
    DOC_EXTS.contains(&ext)
}

pub fn is_image_ext(ext: &str) -> bool {
    IMAGE_EXTS.contains(&ext)
}

pub fn is_visual_image_ext(ext: &str) -> bool {
    IMAGE_VISUAL_EXTS.contains(&ext)
}

pub fn is_media_ext(ext: &str) -> bool {
    MEDIA_EXTS.contains(&ext)
}

pub fn is_audio_ext(ext: &str) -> bool {
    AUDIO_EXTS.contains(&ext)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OrganizeMode {
    ByExtension,
    ByBinary,
    ByFilename,
    #[default]
    ContentAware,
    ByAi,
}

impl OrganizeMode {
    pub const ALL: [Self; 5] = [
        Self::ByExtension,
        Self::ByBinary,
        Self::ByFilename,
        Self::ContentAware,
        Self::ByAi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ByExtension => "Extension",
            Self::ByBinary => "Binary Signature",
            Self::ByFilename => "Filename",
            Self::ContentAware => "Content-Aware",
            Self::ByAi => "AI (LLM / API)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiProvider {
    #[default]
    LocalOllama,
    LocalLmStudio,
    OpenAiCompatApi,
}

impl AiProvider {
    pub const ALL: [Self; 3] = [Self::LocalOllama, Self::LocalLmStudio, Self::OpenAiCompatApi];

    pub fn label(self) -> &'static str {
        match self {
            Self::LocalOllama => "Local Ollama",
            Self::LocalLmStudio => "LM Studio",
            Self::OpenAiCompatApi => "Custom API",
        }
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Self::LocalOllama => "http://127.0.0.1:11434/v1/chat/completions",
            Self::LocalLmStudio => "http://127.0.0.1:1234/v1/chat/completions",
            Self::OpenAiCompatApi => "https://api.openai.com/v1/chat/completions",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartOrganizerConfig {
    pub default_mode: OrganizeMode,
    pub recursive: bool,
    pub include_hidden: bool,
    pub auto_scan_on_open: bool,
    pub ai_provider: AiProvider,
    pub ai_endpoint: String,
    pub ai_model: String,
    pub ai_api_key: String,
}

impl Default for SmartOrganizerConfig {
    fn default() -> Self {
        Self {
            default_mode: OrganizeMode::ContentAware,
            recursive: true,
            include_hidden: false,
            auto_scan_on_open: true,
            ai_provider: AiProvider::LocalOllama,
            ai_endpoint: AiProvider::LocalOllama.default_endpoint().into(),
            ai_model: "llama3.2".into(),
            ai_api_key: String::new(),
        }
    }
}

impl SmartOrganizerConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("smart_organizer.json")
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

pub fn classify_by_extension(path: &Path) -> (String, String) {
    let ext = ext_lower(path);
    if ext.is_empty() {
        return ("Other/No Extension".into(), "no extension".into());
    }
    let group = if is_doc_ext(&ext) {
        format!("Documents/{}", ext.to_uppercase())
    } else if is_image_ext(&ext) {
        format!("Images/{}", ext.to_uppercase())
    } else if is_audio_ext(&ext) {
        format!("Audio/{}", ext.to_uppercase())
    } else if is_media_ext(&ext) {
        format!("Video/{}", ext.to_uppercase())
    } else if matches!(ext.as_str(), "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "iso") {
        format!("Archives/{}", ext.to_uppercase())
    } else if matches!(ext.as_str(), "exe" | "msi" | "dll" | "bat" | "ps1" | "cmd") {
        format!("Programs/{}", ext.to_uppercase())
    } else if matches!(ext.as_str(), "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "java" | "c" | "cpp" | "h" | "cs" | "sql" | "sh") {
        format!("Code/{}", ext.to_uppercase())
    } else {
        format!("Other/{}", ext.to_uppercase())
    };
    (group, format!("ext .{ext}"))
}

pub fn classify_by_filename(path: &Path) -> (String, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let rules: [(&[&str], &str, &str); 10] = [
        (&["invoice", "receipt", "billing", "payment", "tax", "statement", "faktur"], "Finance/Invoices", "matched finance keyword"),
        (&["screenshot", "screen shot", "capture", "snip"], "Images/Screenshots", "matched screenshot keyword"),
        (&["resume", "cv", "cover_letter", "portfolio"], "Career", "matched career keyword"),
        (&["contract", "agreement", "nda", "policy", "legal"], "Legal", "matched legal keyword"),
        (&["report", "summary", "analysis", "audit"], "Documents/Reports", "matched report keyword"),
        (&["backup", "bak", "archive", "dump"], "Backups", "matched backup keyword"),
        (&["setup", "installer", "install", "portable"], "Programs/Installers", "matched installer keyword"),
        (&["img_", "dsc_", "pxl_", "photo"], "Images/Photos", "matched camera prefix"),
        (&["readme", "changelog", "notes", "todo"], "Documents/Notes", "matched notes keyword"),
        (&["log", "debug", "trace", "error"], "Documents/Logs", "matched log keyword"),
    ];
    for (keys, dest, reason) in rules {
        if keys.iter().any(|k| name.contains(k)) {
            return (dest.into(), reason.into());
        }
    }
    if let Some(year) = extract_year(&name) {
        return (format!("By Year/{year}"), format!("year {year} in name"));
    }
    classify_by_extension(path)
}

fn extract_year(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    for i in 0..b.len().saturating_sub(3) {
        if b[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            if let Ok(y) = s[i..i + 4].parse::<u32>() {
                if (1990..=2035).contains(&y) {
                    return Some(y);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_requested_content_aware_formats() {
        assert!(is_doc_ext("pdf") && is_doc_ext("docx") && is_doc_ext("markdown") && is_doc_ext("rst") && is_doc_ext("tex"));
        assert!(is_image_ext("heic") && is_image_ext("avif") && is_image_ext("svg") && is_image_ext("pbm"));
        assert!(is_visual_image_ext("jpg") && is_visual_image_ext("tga") && is_visual_image_ext("hdr") && is_visual_image_ext("ppm"));
        assert!(!is_visual_image_ext("svg") && !is_visual_image_ext("heic"));
        assert!(is_media_ext("flac") && is_media_ext("opus") && is_media_ext("m2ts") && is_media_ext("wmv"));
        assert_eq!(classify_by_filename(Path::new("invoice_2025.pdf")).0, "Finance/Invoices");
    }
}
