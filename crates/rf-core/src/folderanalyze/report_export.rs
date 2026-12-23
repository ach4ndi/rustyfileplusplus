//! Portable export configuration (format, template, structure, and included sections)
//! for Disk Analyze reports (`xlsx`, `csv`, `html`, `pdf`).
//! Saved under `<exe_dir>\config\report_export.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ExportFormat {
    #[default]
    Csv,
    Xlsx,
    Html,
    Pdf,
}

impl ExportFormat {
    pub const ALL: [Self; 4] = [Self::Csv, Self::Xlsx, Self::Html, Self::Pdf];

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Xlsx => "XLSX",
            Self::Html => "HTML",
            Self::Pdf => "PDF",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
            Self::Html => "html",
            Self::Pdf => "pdf",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HtmlTemplate {
    #[default]
    ModernDark,
    CleanLight,
    CompactTable,
}

impl HtmlTemplate {
    pub const ALL: [Self; 3] = [Self::ModernDark, Self::CleanLight, Self::CompactTable];

    pub fn label(self) -> &'static str {
        match self {
            Self::ModernDark => "Modern Dark",
            Self::CleanLight => "Clean Light",
            Self::CompactTable => "Compact Table",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportExportConfig {
    pub default_format: ExportFormat,
    pub html_template: HtmlTemplate,
    pub include_summary: bool,
    pub include_space_analysis: bool,
    pub include_permissions: bool,
    pub include_safety_col: bool,
    pub include_allocated_col: bool,
    pub include_timestamps: bool,
    pub max_rows: usize, // 0 = all rows
    pub csv_delimiter: String,
    pub report_title: String,
    pub output_subdir: String,
}

impl Default for ReportExportConfig {
    fn default() -> Self {
        Self {
            default_format: ExportFormat::Csv,
            html_template: HtmlTemplate::ModernDark,
            include_summary: true,
            include_space_analysis: true,
            include_permissions: false,
            include_safety_col: true,
            include_allocated_col: true,
            include_timestamps: true,
            max_rows: 1000,
            csv_delimiter: ",".into(),
            report_title: "Disk Analyze Report".into(),
            output_subdir: "exports".into(),
        }
    }
}

impl ReportExportConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("report_export.json")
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

    pub fn delimiter(&self) -> &str {
        match self.csv_delimiter.as_str() {
            ";" => ";",
            "\t" => "\t",
            _ => ",",
        }
    }
}
