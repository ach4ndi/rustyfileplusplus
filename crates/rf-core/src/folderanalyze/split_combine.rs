//! Portable configuration and naming helpers for Split & Combine File (`ToolKind::SplitCombine`).
//! Saved under `<exe_dir>\config\split_combine.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitCombineConfig {
    pub split_prefix: String,
    pub remove_prefix_on_combine: bool,
    pub default_chunk_mb: u64,
    pub zero_pad_digits: usize,
    pub delete_source_after_split: bool,
    pub delete_parts_after_combine: bool,
}

impl Default for SplitCombineConfig {
    fn default() -> Self {
        Self {
            split_prefix: String::new(),
            remove_prefix_on_combine: true,
            default_chunk_mb: 100,
            zero_pad_digits: 3,
            delete_source_after_split: false,
            delete_parts_after_combine: false,
        }
    }
}

impl SplitCombineConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("split_combine.json")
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

    /// Formats the filename for 1-based part `index`, applying `split_prefix`.
    /// Example: prefix `"part_"`, name `"archive.zip"`, index `1`, pad `3` -> `"part_archive.zip.001"`.
    pub fn part_filename(&self, orig_name: &str, index: usize) -> String {
        let pad = self.zero_pad_digits.clamp(2, 6);
        format!("{}{}.{:0width$}", self.split_prefix, orig_name, index, width = pad)
    }

    /// Derives the combined output filename from the first part filename,
    /// stripping the numeric `.001` suffix and optionally removing `split_prefix`.
    pub fn combined_filename(&self, first_part_name: &str) -> String {
        let base = if let Some((stem, ext)) = first_part_name.rsplit_once('.') {
            if !ext.is_empty() && ext.chars().all(|c| c.is_ascii_digit()) {
                stem
            } else {
                first_part_name
            }
        } else {
            first_part_name
        };
        if self.remove_prefix_on_combine && !self.split_prefix.is_empty() {
            base.strip_prefix(&self.split_prefix).unwrap_or(base).to_string()
        } else {
            base.to_string()
        }
    }
}

/// Extracts numeric suffix from a part filename like `file.bin.001` -> `Some(1)`.
pub fn part_number(path: &Path) -> Option<u64> {
    let ext = path.extension()?.to_str()?;
    if !ext.is_empty() && ext.chars().all(|c| c.is_ascii_digit()) {
        ext.parse::<u64>().ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_added_on_split_and_removed_on_combine() {
        let cfg = SplitCombineConfig {
            split_prefix: "split_".into(),
            remove_prefix_on_combine: true,
            zero_pad_digits: 3,
            ..Default::default()
        };
        let p1 = cfg.part_filename("movie.mp4", 1);
        assert_eq!(p1, "split_movie.mp4.001");
        assert_eq!(cfg.combined_filename(&p1), "movie.mp4");

        let keep = SplitCombineConfig { remove_prefix_on_combine: false, ..cfg };
        assert_eq!(keep.combined_filename(&p1), "split_movie.mp4");
        assert_eq!(part_number(Path::new(&p1)), Some(1));
    }
}
