//! Portable Font Viewer configuration (`<exe_dir>\config\font_viewer.json`).

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const FONT_EXTENSIONS: &[&str] = &["otf", "ttf", "ttc", "otc", "woff", "woff2"];

pub fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| FONT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontTemplate {
    #[default]
    Pangram,
    Alphabet,
    Numbers,
    LoremIpsum,
    Custom,
}

impl FontTemplate {
    pub const ALL: [FontTemplate; 5] = [
        FontTemplate::Pangram,
        FontTemplate::Alphabet,
        FontTemplate::Numbers,
        FontTemplate::LoremIpsum,
        FontTemplate::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FontTemplate::Pangram => "Pangram",
            FontTemplate::Alphabet => "Alphabet",
            FontTemplate::Numbers => "Numbers",
            FontTemplate::LoremIpsum => "Lorem Ipsum",
            FontTemplate::Custom => "Custom",
        }
    }

    pub fn text(self, custom: &str) -> String {
        match self {
            FontTemplate::Pangram => "Jackdaws love my big sphinx of quartz\n1234567890\nABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz".to_string(),
            FontTemplate::Alphabet => "ABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz\nÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝß".to_string(),
            FontTemplate::Numbers => "0123456789\n$€£¥¢%‰+-×÷=≠<>≤≥±\n(012) 345-6789 · 2026-12-21".to_string(),
            FontTemplate::LoremIpsum => "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.".to_string(),
            FontTemplate::Custom => {
                if custom.trim().is_empty() {
                    "The quick brown fox jumps over the lazy dog 0123456789".to_string()
                } else {
                    custom.to_string()
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FontViewerConfig {
    pub open_on_double_click: bool,
    pub default_size_px: u32,
    pub default_template: FontTemplate,
    pub custom_text: String,
    pub show_unicode_hex: bool,
    pub show_opentype_features: bool,
}

impl Default for FontViewerConfig {
    fn default() -> Self {
        Self {
            open_on_double_click: true,
            default_size_px: 48,
            default_template: FontTemplate::Pangram,
            custom_text: "The quick brown fox jumps over the lazy dog 0123456789".to_string(),
            show_unicode_hex: true,
            show_opentype_features: true,
        }
    }
}

impl FontViewerConfig {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("font_viewer.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        let p = config_dir.join("font_viewer.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_font_extensions() {
        for name in ["a.otf", "b.TTF", "c.woff", "d.woff2", "e.ttc"] {
            assert!(is_font_file(Path::new(name)), "{name}");
        }
        assert!(!is_font_file(Path::new("photo.png")));
    }
}
