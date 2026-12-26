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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AssocPriority {
    /// Custom rule overrides built-in / system default on double-click.
    #[default]
    CustomOverride,
    /// Keeps built-in / system default on double-click; custom rules appear only in Open With.
    SystemOpenWithOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleStatus {
    Found,
    OnPath,
    Missing,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssocRule {
    pub enabled: bool,
    /// Semicolon-separated extensions, `|"Label" *>`, or a header starting with `#`.
    pub extensions: String,
    /// Executable path (absolute, relative to `<exe_dir>`, or bare name on PATH), optionally with args (`%1`, `%dir%`).
    pub program: String,
    /// If true, this rule appears only in right-click Open With and does not override double-click.
    #[serde(default)]
    pub open_with_only: bool,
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
                open_with_only: false,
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
            open_with_only: false,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FileAssocConfig {
    pub enabled: bool,
    pub priority: AssocPriority,
    pub shift_bypasses: bool,
    pub custom_icons_enabled: bool,
    pub auto_inherit_icons: bool,
    pub rules: Vec<AssocRule>,
    /// Optional custom icon path per lowercase extension (e.g. `"otf": "icons\\font.ico"` or `"tools\\app.exe,0"`).
    pub icon_rules: BTreeMap<String, String>,
}

impl Default for FileAssocConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            priority: AssocPriority::CustomOverride,
            shift_bypasses: true,
            custom_icons_enabled: false,
            auto_inherit_icons: false,
            rules: vec![
                AssocRule { enabled: false, extensions: "##Common File##".into(), program: String::new(), open_with_only: false },
                AssocRule { enabled: true, extensions: "txt;ini;log;cfg".into(), program: "notepad.exe".into(), open_with_only: false },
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

    /// Find the first matching enabled executable for double-click (respects `priority` & `open_with_only`).
    pub fn match_program(&self, file_path: &Path, base_dir: Option<&Path>) -> Option<PathBuf> {
        if !self.enabled || self.priority == AssocPriority::SystemOpenWithOnly {
            return None;
        }
        let ext = file_path.extension()?.to_str()?.to_ascii_lowercase();
        let rule = self.rules.iter().find(|r| !r.open_with_only && r.matches_ext(&ext))?;
        let (prog_str, _) = split_program_and_args(&expand_tokens(rule.program.trim(), base_dir, None));
        if prog_str.starts_with("::") || prog_str.is_empty() {
            return None;
        }
        resolve_exe_path(&prog_str, base_dir)
    }

    /// Resolve `(executable, args)` for double-click launch, expanding tokens (`%EXE_DIR%`, `%1`, `%dir%`, etc.).
    pub fn resolve_launch(&self, file_path: &Path, base_dir: Option<&Path>, config_dir: Option<&Path>) -> Option<(PathBuf, Vec<String>)> {
        if !self.enabled || self.priority == AssocPriority::SystemOpenWithOnly {
            return None;
        }
        let ext = file_path.extension()?.to_str()?.to_ascii_lowercase();
        let rule = self.rules.iter().find(|r| !r.open_with_only && r.matches_ext(&ext))?;
        let expanded = expand_tokens(rule.program.trim(), base_dir, config_dir);
        let (prog_str, raw_args) = split_program_and_args(&expanded);
        if prog_str.starts_with("::") || prog_str.is_empty() {
            return None;
        }
        let exe = resolve_exe_path(&prog_str, base_dir)?;
        let file_s = file_path.to_string_lossy().into_owned();
        let dir_s = file_path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let name_s = file_path.file_name().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let mut saw_file = false;
        let mut args: Vec<String> = raw_args
            .into_iter()
            .map(|a| {
                if a.contains("%1") || a.contains("<file>") {
                    saw_file = true;
                }
                a.replace("%1", &file_s)
                    .replace("<file>", &file_s)
                    .replace("%dir%", &dir_s)
                    .replace("%name%", &name_s)
                    .replace("%ext%", &ext)
            })
            .collect();
        if !saw_file {
            args.push(file_s);
        }
        Some((exe, args))
    }

    /// Return all matching enabled rules for right-click Open With (regardless of `priority` or `open_with_only`).
    pub fn matching_programs(&self, file_path: &Path, base_dir: Option<&Path>, config_dir: Option<&Path>) -> Vec<(String, PathBuf, Vec<String>)> {
        if !self.enabled {
            return Vec::new();
        }
        let Some(ext) = file_path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) else {
            return Vec::new();
        };
        let file_s = file_path.to_string_lossy().into_owned();
        let mut out = Vec::new();
        for rule in self.rules.iter().filter(|r| r.matches_ext(&ext)) {
            let expanded = expand_tokens(rule.program.trim(), base_dir, config_dir);
            let (prog_str, raw_args) = split_program_and_args(&expanded);
            if prog_str.starts_with("::") || prog_str.is_empty() {
                continue;
            }
            if let Some(exe) = resolve_exe_path(&prog_str, base_dir) {
                let label = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| prog_str.clone());
                let mut saw = false;
                let mut args: Vec<String> = raw_args.into_iter().map(|a| {
                    if a.contains("%1") || a.contains("<file>") { saw = true; }
                    a.replace("%1", &file_s).replace("<file>", &file_s)
                }).collect();
                if !saw { args.push(file_s.clone()); }
                out.push((label, exe, args));
            }
        }
        out
    }
}

/// Expand portable path tokens (`%EXE_DIR%`, `%TOOLS_DIR%`, `%CONFIG_DIR%`) and common env vars.
pub fn expand_tokens(raw: &str, base_dir: Option<&Path>, config_dir: Option<&Path>) -> String {
    let mut s = raw.to_string();
    if let Some(base) = base_dir {
        let bs = base.to_string_lossy();
        s = s.replace("%EXE_DIR%", &bs);
        s = s.replace("%TOOLS_DIR%", &base.join("tools").to_string_lossy());
    }
    if let Some(cfg) = config_dir {
        s = s.replace("%CONFIG_DIR%", &cfg.to_string_lossy());
    }
    for var in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "ProgramFiles", "ProgramFiles(x86)", "SystemRoot", "WINDIR"] {
        let tok = format!("%{var}%");
        if s.contains(&tok) {
            if let Ok(val) = std::env::var(var) {
                s = s.replace(&tok, &val);
            }
        }
    }
    s
}

/// Split a command string like `"C:\Program Files\App\app.exe" --flag "%1"` into `(program, args)`.
pub fn split_program_and_args(raw: &str) -> (String, Vec<String>) {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for ch in raw.trim().chars() {
        match ch {
            '"' => in_quote = !in_quote,
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    if tokens.is_empty() {
        (String::new(), Vec::new())
    } else {
        let prog = tokens.remove(0);
        (prog, tokens)
    }
}

fn resolve_exe_path(prog: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let raw = PathBuf::from(prog);
    if raw.is_absolute() {
        Some(raw)
    } else if let Some(base) = base_dir {
        let joined = base.join(&raw);
        let has_sep = prog.contains('\\') || prog.contains('/');
        if joined.exists() || has_sep {
            Some(joined)
        } else {
            Some(raw)
        }
    } else {
        Some(raw)
    }
}

/// Fast in-process executable availability check (no `where.exe` spawn).
pub fn resolve_status(program: &str, base_dir: Option<&Path>, config_dir: Option<&Path>) -> RuleStatus {
    let trimmed = program.trim();
    if trimmed.is_empty() || trimmed.starts_with("::") {
        return RuleStatus::Other;
    }
    let expanded = expand_tokens(trimmed, base_dir, config_dir);
    let (prog_str, _) = split_program_and_args(&expanded);
    if prog_str.is_empty() {
        return RuleStatus::Other;
    }
    let raw = PathBuf::from(&prog_str);
    if raw.is_absolute() {
        return if raw.is_file() { RuleStatus::Found } else { RuleStatus::Missing };
    }
    if let Some(base) = base_dir {
        let joined = base.join(&raw);
        if joined.is_file() {
            return RuleStatus::Found;
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            if dir.join(&raw).is_file() {
                return RuleStatus::OnPath;
            }
        }
    }
    RuleStatus::Missing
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
        let mut cfg = FileAssocConfig { enabled: true, rules: Vec::new(), icon_rules: BTreeMap::new(), ..Default::default() };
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
            ..Default::default()
        };
        assert_eq!(
            cfg.match_program(Path::new("README.MD"), None),
            Some(PathBuf::from("C:\\Tools\\Editor.exe"))
        );
        assert_eq!(cfg.match_program(Path::new("notes.txt"), None), None);
    }

    #[test]
    fn resolves_bare_exe_for_path_and_relative_sep_against_base() {
        let cfg = FileAssocConfig {
            enabled: true,
            rules: vec![
                AssocRule { enabled: true, extensions: "png".into(), program: "notepad.exe".into(), open_with_only: false },
                AssocRule { enabled: true, extensions: "pdf".into(), program: r"..\..\tools\viewer.exe".into(), open_with_only: false },
            ],
            ..Default::default()
        };
        let base = Path::new(r"C:\nonexistent_rf_dir");
        assert_eq!(cfg.match_program(Path::new("a.png"), Some(base)), Some(PathBuf::from("notepad.exe")));
        assert_eq!(cfg.match_program(Path::new("a.pdf"), Some(base)), Some(base.join(r"..\..\tools\viewer.exe")));
    }

    #[test]
    fn resolves_args_tokens_and_respects_system_priority() {
        let mut cfg = FileAssocConfig {
            enabled: true,
            priority: AssocPriority::CustomOverride,
            rules: vec![
                AssocRule::parse_line("+txt>\"%TOOLS_DIR%\\ed.exe\" --flag \"%1\"").unwrap(),
            ],
            ..Default::default()
        };
        let base = Path::new(r"D:\rf");
        let (exe, args) = cfg.resolve_launch(Path::new(r"C:\docs\a.txt"), Some(base), None).unwrap();
        assert_eq!(exe, PathBuf::from(r"D:\rf\tools\ed.exe"));
        assert_eq!(args, vec!["--flag", r"C:\docs\a.txt"]);

        cfg.priority = AssocPriority::SystemOpenWithOnly;
        assert_eq!(cfg.resolve_launch(Path::new(r"C:\docs\a.txt"), Some(base), None), None);
        assert_eq!(cfg.matching_programs(Path::new(r"C:\docs\a.txt"), Some(base), None).len(), 1);
    }

    #[test]
    fn per_entry_open_with_only_is_respected_independently() {
        let cfg = FileAssocConfig {
            enabled: true,
            priority: AssocPriority::CustomOverride,
            rules: vec![
                AssocRule { enabled: true, extensions: "txt".into(), program: "notepad.exe".into(), open_with_only: false },
                AssocRule { enabled: true, extensions: "png".into(), program: "notepad.exe".into(), open_with_only: true },
            ],
            ..Default::default()
        };
        assert!(cfg.resolve_launch(Path::new("a.txt"), None, None).is_some());
        assert!(cfg.resolve_launch(Path::new("a.png"), None, None).is_none());
        assert_eq!(cfg.matching_programs(Path::new("a.png"), None, None).len(), 1);
    }

    #[test]
    fn disabled_config_returns_none() {
        let cfg = FileAssocConfig::default();
        assert_eq!(cfg.match_program(Path::new("notes.txt"), None), None);
    }
}
