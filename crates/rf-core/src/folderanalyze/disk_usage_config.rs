//! Portable configuration for Disk Usage limits, defaults, and visuals
//! (`<exe_dir>\config\disk_usage.json`).

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DefaultUsageView {
    #[default]
    Both,
    List,
    Map,
    Tree,
}

impl DefaultUsageView {
    pub const ALL: [Self; 4] = [Self::Both, Self::List, Self::Map, Self::Tree];
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::List => "List",
            Self::Map => "Map",
            Self::Tree => "Tree",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DefaultPieStyle {
    #[default]
    Sunburst,
    ClassicPie,
}

impl DefaultPieStyle {
    pub const ALL: [Self; 2] = [Self::Sunburst, Self::ClassicPie];
    pub fn label(self) -> &'static str {
        match self {
            Self::Sunburst => "Sunburst",
            Self::ClassicPie => "Pie",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskUsageConfig {
    // Report limits
    pub report_max_rows: usize,
    pub report_max_files: usize,
    pub owner_sample_limit: usize,
    pub hidden_scan_limit: usize,
    // View & graph limits
    pub list_max_items: usize,
    pub tree_max_rows: usize,
    pub bar_max_items: usize,
    pub pie_max_slices: usize,
    pub sunburst_depth: usize,
    // Defaults & visuals
    pub sunburst_animate: bool,
    pub always_show_scrollbars: bool,
    pub default_on_disk: bool,
    pub default_usage_view: DefaultUsageView,
    pub default_pie_style: DefaultPieStyle,
    // Report output directory
    /// Ask where to save each exported report (default: true). When false, saves directly to `default_report_dir`.
    pub ask_report_save_path: bool,
    /// Custom default output directory (empty = `<exe_dir>\config\exports\`).
    pub default_report_dir: String,
}

impl Default for DiskUsageConfig {
    fn default() -> Self {
        Self {
            report_max_rows: 0,
            report_max_files: 0,
            owner_sample_limit: 0,
            hidden_scan_limit: 0,
            list_max_items: 0,
            tree_max_rows: 0,
            bar_max_items: 40,
            pie_max_slices: 12,
            sunburst_depth: 4,
            sunburst_animate: true,
            always_show_scrollbars: true,
            default_on_disk: false,
            default_usage_view: DefaultUsageView::Both,
            default_pie_style: DefaultPieStyle::Sunburst,
            ask_report_save_path: true,
            default_report_dir: String::new(),
        }
    }
}

impl DiskUsageConfig {
    pub const FILE_NAME: &'static str = "disk_usage.json";

    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join(Self::FILE_NAME);
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
            .clamped()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(&self.clone().clamped()) {
            let _ = std::fs::write(config_dir.join(Self::FILE_NAME), json);
        }
    }

    pub fn clamped(mut self) -> Self {
        let opt_clamp = |v: usize, lo: usize, hi: usize| if v == 0 { 0 } else { v.clamp(lo, hi) };
        self.report_max_rows = opt_clamp(self.report_max_rows, 10, 50_000);
        self.report_max_files = opt_clamp(self.report_max_files, 1_000, 1_000_000);
        self.owner_sample_limit = opt_clamp(self.owner_sample_limit, 100, 100_000);
        self.hidden_scan_limit = opt_clamp(self.hidden_scan_limit, 100, 100_000);
        self.list_max_items = opt_clamp(self.list_max_items, 50, 20_000);
        self.tree_max_rows = opt_clamp(self.tree_max_rows, 100, 50_000);
        self.bar_max_items = opt_clamp(self.bar_max_items, 10, 500);
        self.pie_max_slices = opt_clamp(self.pie_max_slices, 3, 60);
        self.sunburst_depth = self.sunburst_depth.clamp(2, 6);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_clamping() {
        let d = DiskUsageConfig::default();
        assert_eq!(d.report_max_rows, 0);
        assert_eq!(d.report_max_files, 0);
        assert_eq!(d.sunburst_depth, 4);

        let mut bad = d.clone();
        bad.report_max_rows = 3;
        bad.sunburst_depth = 99;
        let fixed = bad.clamped();
        assert_eq!(fixed.report_max_rows, 10);
        assert_eq!(fixed.sunburst_depth, 6);
    }

    #[test]
    fn json_round_trip() {
        let mut cfg = DiskUsageConfig::default();
        cfg.report_max_rows = 500;
        cfg.default_usage_view = DefaultUsageView::Tree;
        cfg.default_pie_style = DefaultPieStyle::ClassicPie;
        let json = serde_json::to_string(&cfg).unwrap();
        let parsed: DiskUsageConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.report_max_rows, 500);
        assert_eq!(parsed.default_usage_view, DefaultUsageView::Tree);
        assert_eq!(parsed.default_pie_style, DefaultPieStyle::ClassicPie);
    }
}
