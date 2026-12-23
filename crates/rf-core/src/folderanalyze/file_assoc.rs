//! Portable Custom File Associations (full XYplorer-style `+ext1;ext2>path\to\app.exe`).
//! Supports:
//! - Section headers (`##Common File##`, `###Lesser File Open##`)
//! - Leading `+` for enabled rules (no `+` = disabled)
//! - Semicolon-separated extensions with optional trailing `\` (`+pdf;\>app.exe`)
//! - Context-menu entries (`+|"Open '*' with Notepad3" *>app.exe`)
//! - Relative paths (`..\..\..\..\Media\...`) resolved against `<exe_dir>`
//! Stored portably in `<exe_dir>\config\file_associations.json` (plus import/export text).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssocRule {
    pub enabled: bool,
    /// Semicolon-separated extensions, `|"Label" *>`, or a header starting with `#`.
    pub extensions: String,
    /// Executable path (absolute or relative to `<exe_dir>`) or `::command`. Empty for headers.
    pub program: String,
}

impl AssocRule {
    pub fn is_header(&self) -> bool {
        self.extensions.trim_start().starts_with('#')
    }

    pub fn is_context_item(&self) -> bool {
        self.extensions.trim_start().starts_with('|')
    }

    pub fn matches_ext(&self, ext_lower: &str) -> bool {
        if !self.enabled || self.is_header() || self.is_context_item() || self.program.trim().is_empty() {
            return false;
        }
        self.extensions
            .split(';')
            .map(|e| e.trim().trim_start_matches('.').trim_end_matches('\\').to_ascii_lowercase())
            .any(|e| !e.is_empty() && e == ext_lower)
    }

    /// Format as XYplorer-style line (`+ext1;ext2>program` or `##Header##`).
    pub fn display_line(&self) -> String {
        if self.is_header() {
            self.extensions.clone()
        } else {
            let prefix = if self.enabled { "+" } else { "" };
            format!("{prefix}{}>{}", self.extensions, self.program)
        }
    }

    /// Parse one XYplorer-style line (`+ext1;ext2>program`, `ext>program`, `+|"Label" *>program`, or `##Header##`).
    pub fn parse_line(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.starts_with('#') {
            return Some(Self {
                enabled: false,
                extensions: trimmed.to_string(),
                program: String::new(),
            });
        }
        let (enabled, rest) = if let Some(s) = trimmed.strip_prefix('+') {
            (true, s)
        } else {
            (false, trimmed)
        };
        let (exts, prog) = rest.split_once('>')?;
        Some(Self {
            enabled,
            extensions: exts.trim().to_string(),
            program: prog.trim().to_string(),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FileAssocConfig {
    pub enabled: bool,
    pub rules: Vec<AssocRule>,
    /// Optional custom icon path per lowercase extension (e.g. `"otf": "icons\\font.ico"`).
    pub icon_rules: BTreeMap<String, String>,
}

impl Default for FileAssocConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            rules: vec![
                AssocRule { enabled: false, extensions: "##Common File##".into(), program: String::new() },
                AssocRule { enabled: true, extensions: "txt;ini;log;cfg".into(), program: "notepad.exe".into() },
            ],
            icon_rules: BTreeMap::new(),
        }
    }
}

impl FileAssocConfig {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("file_associations.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("file_associations.json"), json);
        }
    }

    pub fn txt_path(config_dir: &Path) -> PathBuf {
        config_dir.join("file_associations.txt")
    }

    pub fn export_text(&self) -> String {
        self.rules.iter().map(AssocRule::display_line).collect::<Vec<_>>().join("\n")
    }

    /// Replace rules by parsing every non-empty line in XYplorer format. Returns count parsed.
    pub fn import_text(&mut self, text: &str) -> usize {
        let parsed: Vec<AssocRule> = text.lines().filter_map(AssocRule::parse_line).collect();
        let n = parsed.len();
        if n > 0 {
            self.rules = parsed;
        }
        n
    }

    /// Resolve custom icon path for `ext` (relative paths resolved against `base_dir`).
    pub fn icon_for_ext(&self, ext: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
        let key = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        let raw = PathBuf::from(self.icon_rules.get(&key)?.trim());
        if raw.as_os_str().is_empty() {
            return None;
        }
        if raw.is_absolute() {
            Some(raw)
        } else if let Some(base) = base_dir {
            Some(base.join(raw))
        } else {
            Some(raw)
        }
    }

    /// Find the first matching enabled executable for `file_path`, resolving relative paths against `base_dir`.
    pub fn match_program(&self, file_path: &Path, base_dir: Option<&Path>) -> Option<PathBuf> {
        if !self.enabled {
            return None;
        }
        let ext = file_path.extension()?.to_str()?.to_ascii_lowercase();
        let rule = self.rules.iter().find(|r| r.matches_ext(&ext))?;
        let prog = rule.program.trim();
        if prog.starts_with("::") {
            return None; // internal XYplorer command marker
        }
        let raw = PathBuf::from(prog);
        if raw.is_absolute() {
            Some(raw)
        } else if let Some(base) = base_dir {
            Some(base.join(raw))
        } else {
            Some(raw)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xyplorer_plus_and_relative_paths() {
        let sample = "\
##Common File##
+ttf;ttc;otf>..\\..\\..\\..\\Media\\universalviewer\\Viewer.exe
+pdf;\\>..\\..\\..\\..\\Office\\pdfxedit\\PDFXEditPortable.exe
+|\"Open '*' with Notepad3\" *>..\\..\\..\\..\\Development\\notepad3\\Notepad3Portable.exe
txt>notepad.exe
";
        let mut cfg = FileAssocConfig { enabled: true, rules: Vec::new(), icon_rules: BTreeMap::new() };
        assert_eq!(cfg.import_text(sample), 5);
        assert!(cfg.rules[0].is_header());
        assert!(cfg.rules[1].matches_ext("otf"));
        assert!(cfg.rules[2].matches_ext("pdf"));
        assert!(cfg.rules[3].is_context_item());
        assert!(!cfg.rules[4].enabled); // no leading '+'
    }

    #[test]
    fn matches_semicolon_extensions_case_insensitively() {
        let cfg = FileAssocConfig {
            enabled: true,
            rules: vec![
                AssocRule::parse_line("##Common File##").unwrap(),
                AssocRule::parse_line("+md;markdown>C:\\Tools\\Editor.exe").unwrap(),
            ],
            icon_rules: BTreeMap::new(),
        };
        assert_eq!(
            cfg.match_program(Path::new("README.MD"), None),
            Some(PathBuf::from("C:\\Tools\\Editor.exe"))
        );
        assert_eq!(cfg.match_program(Path::new("notes.txt"), None), None);
    }

    #[test]
    fn disabled_config_returns_none() {
        let cfg = FileAssocConfig::default();
        assert_eq!(cfg.match_program(Path::new("notes.txt"), None), None);
    }
}
