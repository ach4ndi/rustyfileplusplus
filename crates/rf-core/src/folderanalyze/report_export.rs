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
    Json,
    Markdown,
}

impl ExportFormat {
    pub const ALL: [Self; 6] = [Self::Csv, Self::Xlsx, Self::Html, Self::Pdf, Self::Json, Self::Markdown];

    pub fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Xlsx => "XLSX",
            Self::Html => "HTML",
            Self::Pdf => "PDF",
            Self::Json => "JSON",
            Self::Markdown => "MD",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::Json => "json",
            Self::Markdown => "md",
        }
    }
}

/// Bucket label for file age distribution reports.
pub fn age_bucket_label(age_days: u64) -> &'static str {
    if age_days < 7 {
        "< 7 days"
    } else if age_days < 30 {
        "7–30 days"
    } else if age_days < 180 {
        "1–6 months"
    } else if age_days < 365 {
        "6–12 months"
    } else if age_days < 1095 {
        "1–3 years"
    } else {
        "> 3 years"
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
            max_rows: 0,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delimiter_and_round_trip_work() {
        let mut cfg = ReportExportConfig::default();
        assert_eq!(cfg.delimiter(), ",");
        cfg.csv_delimiter = ";".into();
        assert_eq!(cfg.delimiter(), ";");
        cfg.csv_delimiter = "\t".into();
        assert_eq!(cfg.delimiter(), "\t");
        cfg.csv_delimiter = "invalid".into();
        assert_eq!(cfg.delimiter(), ",");
        let json = serde_json::to_string(&cfg).unwrap();
        let back: ReportExportConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.delimiter(), ",");
        assert_eq!(age_bucket_label(2), "< 7 days");
        assert_eq!(age_bucket_label(45), "1–6 months");
        assert_eq!(age_bucket_label(1500), "> 3 years");
        assert_eq!(ExportFormat::Json.ext(), "json");
        assert_eq!(ExportFormat::Markdown.ext(), "md");
    }
}
