//! Remove Empty Directories (RED-style) settings and pure pattern matching.
//! Settings are persisted portably in `<exe_dir>\config\empty_dirs.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EmptyDeleteMode {
    #[default]
    RecycleBin,
    Permanent,
    MoveToFolder,
    Simulate,
}

impl EmptyDeleteMode {
    pub const ALL: [Self; 4] = [
        Self::RecycleBin,
        Self::Permanent,
        Self::MoveToFolder,
        Self::Simulate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EmptyDeleteMode::RecycleBin => "Move to Recycle Bin (safe)",
            EmptyDeleteMode::Permanent => "Delete permanently (no undo)",
            EmptyDeleteMode::MoveToFolder => "Move to folder (quarantine)",
            EmptyDeleteMode::Simulate => "Simulate only (dry run)",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EmptyDirSettings {
    pub scan_folders: Vec<String>,
    pub delete_mode: EmptyDeleteMode,
    pub move_dest_dir: String,
    pub retain_structure_on_move: bool,
    pub delete_parents_recursively: bool,
    pub keep_root_folder: bool,
    pub ignore_symlinks: bool,
    pub confirm_before_delete: bool,
    pub always_show_scrollbars: bool,
    pub log_deleted_paths: bool,
    pub default_view_mode: String, // "tree" or "list"
    pub zero_kb_counts_as_empty: bool,
    pub detect_clipboard_paths: bool,
    pub ignore_hidden_folders: bool,
    pub skip_system_dirs: bool,
    pub ignore_delete_errors: bool,
    pub hide_scan_errors: bool,
    pub ignore_file_patterns: Vec<String>,
    pub skip_dir_names: Vec<String>,
    pub max_depth: i32,
    pub delete_pause_ms: u64,
    pub max_loop_errors: u32,
}

impl Default for EmptyDirSettings {
    fn default() -> Self {
        Self {
            scan_folders: Vec::new(),
            delete_mode: EmptyDeleteMode::RecycleBin,
            move_dest_dir: String::new(),
            retain_structure_on_move: true,
            delete_parents_recursively: true,
            keep_root_folder: true,
            ignore_symlinks: true,
            confirm_before_delete: true,
            always_show_scrollbars: true,
            log_deleted_paths: false,
            default_view_mode: "tree".into(),
            zero_kb_counts_as_empty: true,
            detect_clipboard_paths: false,
            ignore_hidden_folders: false,
            skip_system_dirs: true,
            ignore_delete_errors: true,
            hide_scan_errors: false,
            ignore_file_patterns: vec![
                "*.tmp".to_string(),
                "desktop.ini".to_string(),
                "Thumbs.db".to_string(),
            ],
            skip_dir_names: vec![
                "System Volume Information".to_string(),
                "RECYCLER".to_string(),
                "Papierkorb".to_string(),
                "Recycled".to_string(),
                "NtUninstall".to_string(),
                "$RECYCLE.BIN".to_string(),
                "GAC_MSIL".to_string(),
            ],
            max_depth: -1,
            delete_pause_ms: 80,
            max_loop_errors: 10,
        }
    }
}

impl EmptyDirSettings {
    pub fn load(config_dir: &Path) -> Self {
        let path = config_dir.join("empty_dirs.json");
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        let path = config_dir.join("empty_dirs.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn should_skip_dir(&self, name: &str, full_path: &Path) -> bool {
        let n = name.to_ascii_lowercase();
        let p = full_path.to_string_lossy().to_ascii_lowercase();
        if self.skip_system_dirs {
            if matches!(
                n.as_str(),
                "windows" | "program files" | "program files (x86)" | "recovery" | "winsxs" | "$windows.~bt"
            ) {
                return true;
            }
        }
        self.skip_dir_names.iter().any(|pat| {
            let pat_l = pat.trim().to_ascii_lowercase();
            !pat_l.is_empty() && (n == pat_l || p == pat_l)
        })
    }

    pub fn is_ignored_file(&self, name: &str, size: u64) -> bool {
        if self.zero_kb_counts_as_empty && size == 0 {
            return true;
        }
        let n = name.to_ascii_lowercase();
        self.ignore_file_patterns.iter().any(|pat| {
            let pat_l = pat.trim().to_ascii_lowercase();
            !pat_l.is_empty() && glob_match(&pat_l, &n)
        })
    }
}

/// Simple case-insensitive glob matcher supporting `*` and `?`.
pub fn glob_match(pat: &str, text: &str) -> bool {
    let p = pat.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some((pi, ti));
            pi += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            let nst = st + 1;
            star = Some((sp, nst));
            ti = nst;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Debug)]
pub struct EmptyDirEntry {
    pub path: String,
    pub reason: String,
    pub ignored_files: usize,
    pub depth: u32,
}

#[derive(Clone, Debug, Default)]
pub struct EmptyScanResult {
    pub empty_dirs: Vec<EmptyDirEntry>,
    pub scanned_dirs: u64,
    pub errors: u64,
}

/// Scan `root` bottom-up for empty directories according to `settings`.
pub fn scan_empty_dirs(root: &Path, settings: &EmptyDirSettings) -> EmptyScanResult {
    let mut result = EmptyScanResult::default();
    let _ = visit(root, settings, 0, &mut result);
    result.empty_dirs.sort_by(|a, b| b.depth.cmp(&a.depth).then_with(|| a.path.cmp(&b.path)));
    result
}

/// Returns `true` if `dir` is considered empty (so its parent may also become empty).
fn visit(dir: &Path, settings: &EmptyDirSettings, depth: u32, out: &mut EmptyScanResult) -> bool {
    if settings.max_depth >= 0 && depth as i32 > settings.max_depth {
        return false;
    }
    out.scanned_dirs += 1;

    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => {
            out.errors += 1;
            return false;
        }
    };

    let mut has_non_empty_child = false;
    let mut has_real_file = false;
    let mut ignored_count = 0usize;

    for entry in rd.flatten() {
        let ep = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(ft) = entry.file_type() else {
            out.errors += 1;
            has_real_file = true;
            continue;
        };
        if ft.is_symlink() {
            has_real_file = true;
            continue;
        }
        if ft.is_dir() {
            if settings.should_skip_dir(&name, &ep) {
                has_non_empty_child = true;
                continue;
            }
            if settings.ignore_hidden_folders && name.starts_with('.') {
                has_non_empty_child = true;
                continue;
            }
            let child_empty = visit(&ep, settings, depth + 1, out);
            if !child_empty {
                has_non_empty_child = true;
            }
        } else {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(1);
            if settings.is_ignored_file(&name, size) {
                ignored_count += 1;
            } else {
                has_real_file = true;
            }
        }
    }

    let is_empty = !has_non_empty_child && !has_real_file;
    if is_empty && depth > 0 {
        let reason = if ignored_count == 0 {
            "Empty folder".to_string()
        } else {
            format!("Only {} ignored / 0 KB file(s)", ignored_count)
        };
        out.empty_dirs.push(EmptyDirEntry {
            path: dir.to_string_lossy().to_string(),
            reason,
            ignored_files: ignored_count,
            depth,
        });
    }
    is_empty
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_expected_patterns() {
        assert!(glob_match("*.tmp", "cache.tmp"));
        assert!(!glob_match("*.tmp", "cache.txt"));
        assert!(glob_match("thumbs.db", "thumbs.db"));
        assert!(glob_match("file?.log", "file1.log"));
    }
}
