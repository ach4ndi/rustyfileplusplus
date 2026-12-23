//! DiskRoot-inspired file and folder classification engine (categories, safety labels,
//! protection locks, and plain-English cleanup hints) loaded from `rules.json`.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_RULES_JSON: &str = include_str!("../assets/rules.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    Green,
    Yellow,
    Red,
}

impl Safety {
    pub fn label(self) -> &'static str {
        match self {
            Safety::Green => "Safe to clear",
            Safety::Yellow => "Check first",
            Safety::Red => "Don't delete by hand",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Safety::Green => "Safe",
            Safety::Yellow => "Check",
            Safety::Red => "Protected",
        }
    }

    /// Plain-English explanation inspired by `AlexSergey/fresher`.
    pub fn explanation(self) -> &'static str {
        match self {
            Safety::Green => "Apps make these again on their own.",
            Safety::Yellow => "Look before removing; may need re-download or hold state.",
            Safety::Red => "Only if you are sure; may hold the only copy of your data.",
        }
    }
}

/// 4-level Fresher-style danger zone derived from a `Classification`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DangerZone {
    Safe,
    Low,
    Medium,
    High,
}

impl DangerZone {
    pub fn label(self) -> &'static str {
        match self {
            DangerZone::Safe => "Safe",
            DangerZone::Low => "Low",
            DangerZone::Medium => "Medium",
            DangerZone::High => "High",
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            DangerZone::Safe => "Apps make these again on their own.",
            DangerZone::Low => "Usually safe; you may need to download them again.",
            DangerZone::Medium => "Look before removing; may hold something you still want.",
            DangerZone::High => "Only if you are sure; may hold the only copy of your data.",
        }
    }

    pub fn from_classification(cls: &Classification) -> Self {
        match cls.safety {
            Some(Safety::Green) => {
                let s = format!("{} {}", cls.category, cls.subcategory).to_ascii_lowercase();
                if s.contains("package") || s.contains("cargo") || s.contains("npm") || s.contains("pip") || s.contains("nuget") || s.contains("gradle") {
                    DangerZone::Low
                } else {
                    DangerZone::Safe
                }
            }
            Some(Safety::Yellow) => DangerZone::Medium,
            Some(Safety::Red) => DangerZone::High,
            None => DangerZone::Medium,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Classification {
    pub category: String,
    pub subcategory: String,
    pub safety: Option<Safety>,
    pub protected: bool,
    pub note: Option<String>,
}

impl Default for Classification {
    fn default() -> Self {
        Self {
            category: "Other".to_string(),
            subcategory: "Unclassified".to_string(),
            safety: None,
            protected: false,
            note: None,
        }
    }
}

#[derive(Deserialize)]
struct RawRulesFile {
    #[serde(default)]
    rules: Vec<RawRule>,
    #[serde(default)]
    extensions: Vec<RawExt>,
}

#[derive(Deserialize)]
struct RawRule {
    #[serde(rename = "match")]
    pattern: String,
    #[serde(default)]
    kind: String,
    cat: String,
    sub: String,
    safety: Option<Safety>,
    protect: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
struct RawExt {
    ext: String,
    cat: String,
    sub: String,
    safety: Option<Safety>,
    note: Option<String>,
}

struct CompiledRule {
    anchored: bool,
    segments: Vec<String>,
    is_dir_only: bool,
    is_file_only: bool,
    cat_name: String,
    sub: String,
    safety: Option<Safety>,
    protected_tree: bool,
    protected_self: bool,
    note: Option<String>,
}

pub struct Classifier {
    rules: Vec<CompiledRule>,
    extensions: HashMap<String, Classification>,
}

impl Classifier {
    pub fn load_default() -> Self {
        Self::from_json(DEFAULT_RULES_JSON)
    }

    /// Loads `rules.json` from a portable config directory, creating it with the bundled
    /// DiskRoot defaults if it does not exist yet.
    pub fn load_from_dir(dir: &Path) -> Self {
        let rules_path = dir.join("rules.json");
        if !rules_path.exists() {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&rules_path, DEFAULT_RULES_JSON);
        }
        std::fs::read_to_string(&rules_path)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| Self::from_json(&s))
            .unwrap_or_else(Self::load_default)
    }

    pub fn from_json(json: &str) -> Self {
        let parsed: RawRulesFile = serde_json::from_str(json)
            .or_else(|_| serde_json::from_str(DEFAULT_RULES_JSON))
            .unwrap_or(RawRulesFile {
                rules: Vec::new(),
                extensions: Vec::new(),
            });

        let mut rules = Vec::with_capacity(parsed.rules.len());
        for r in parsed.rules {
            let anchored = r.pattern.starts_with('/');
            let segments: Vec<String> = r
                .pattern
                .trim_matches('/')
                .split('/')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase())
                .collect();
            if segments.is_empty() {
                continue;
            }
            rules.push(CompiledRule {
                anchored,
                segments,
                is_dir_only: r.kind.eq_ignore_ascii_case("dir"),
                is_file_only: r.kind.eq_ignore_ascii_case("file"),
                cat_name: cat_display(&r.cat).to_string(),
                sub: r.sub,
                safety: r.safety,
                protected_tree: matches!(r.protect.as_deref(), Some("tree")),
                protected_self: matches!(r.protect.as_deref(), Some("self")),
                note: r.note,
            });
        }
        rules.sort_by(|a, b| b.segments.len().cmp(&a.segments.len()));

        let mut extensions = HashMap::new();
        for e in parsed.extensions {
            extensions.insert(
                e.ext.trim_start_matches('.').to_ascii_lowercase(),
                Classification {
                    category: cat_display(&e.cat).to_string(),
                    subcategory: e.sub,
                    safety: e.safety,
                    protected: false,
                    note: e.note,
                },
            );
        }
        Self { rules, extensions }
    }

    pub fn classify(&self, full_path: &Path, is_dir: bool) -> Classification {
        let norm = full_path.to_string_lossy().replace('\\', "/");
        let after = strip_drive(&norm);
        let segs: Vec<String> = after
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect();

        if segs.is_empty() {
            return Classification {
                category: "System".to_string(),
                subcategory: "Drive root".to_string(),
                safety: Some(Safety::Red),
                protected: true,
                note: Some("Drive root cannot be deleted.".to_string()),
            };
        }

        for r in &self.rules {
            if (r.is_dir_only && !is_dir) || (r.is_file_only && is_dir) {
                continue;
            }
            if r.anchored {
                if segs.len() == r.segments.len() && segs_match(&segs, &r.segments) {
                    return Classification {
                        category: r.cat_name.clone(),
                        subcategory: r.sub.clone(),
                        safety: r.safety,
                        protected: r.protected_tree || r.protected_self,
                        note: r.note.clone(),
                    };
                }
                if r.protected_tree
                    && segs.len() > r.segments.len()
                    && segs_match(&segs[..r.segments.len()], &r.segments)
                {
                    return Classification {
                        category: r.cat_name.clone(),
                        subcategory: r.sub.clone(),
                        safety: r.safety,
                        protected: true,
                        note: r.note.clone(),
                    };
                }
            } else if segs.len() >= r.segments.len() {
                let start = segs.len() - r.segments.len();
                if segs_match(&segs[start..], &r.segments) {
                    return Classification {
                        category: r.cat_name.clone(),
                        subcategory: r.sub.clone(),
                        safety: r.safety,
                        protected: r.protected_tree || r.protected_self,
                        note: r.note.clone(),
                    };
                }
            }
        }

        if !is_dir {
            if let Some(ext) = full_path.extension().and_then(|e| e.to_str()) {
                if let Some(c) = self.extensions.get(&ext.to_ascii_lowercase()) {
                    return c.clone();
                }
            }
        }

        Classification::default()
    }
}

fn strip_drive(p: &str) -> &str {
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' {
        p[2..].trim_start_matches('/')
    } else {
        p.trim_start_matches('/')
    }
}

fn segs_match(actual: &[String], pat: &[String]) -> bool {
    actual.len() == pat.len() && actual.iter().zip(pat).all(|(a, p)| wildcard(p, a))
}

fn wildcard(pat: &str, text: &str) -> bool {
    if pat == "*" {
        return true;
    }
    if !pat.contains('*') {
        return pat == text;
    }
    let parts: Vec<&str> = pat.split('*').collect();
    let mut rest = text;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !rest.starts_with(part) {
                return false;
            }
            rest = &rest[part.len()..];
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(pos) = rest.find(part) {
            rest = &rest[pos + part.len()..];
        } else {
            return false;
        }
    }
    true
}

pub fn cat_display(key: &str) -> &'static str {
    match key {
        "apps" => "Apps & Games",
        "media" => "Media",
        "docs" => "Documents",
        "dev" => "Dev stuff",
        "ai" => "AI & data",
        "system" => "System",
        "temp" => "Temp & caches",
        "downloads" => "Downloads",
        "cloud" => "Cloud-synced",
        _ => "Other",
    }
}
