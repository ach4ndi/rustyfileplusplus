//! Similar folder detection (ported from DiskRoot `session/src/similar.rs`).
//! Finds versioned/copied folder families (`project`, `project_v2`, `project - Copy`)
//! and likely-copy folders sharing identical byte size and file count.

use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct FolderCandidate {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub files: u32,
}

#[derive(Clone, Debug)]
pub struct SimilarGroup {
    pub label: String,
    pub members: Vec<FolderCandidate>,
    pub total_bytes: u64,
    pub reclaim_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SimilarReport {
    pub likely_copies: Vec<SimilarGroup>,
    pub similar_names: Vec<SimilarGroup>,
}

const SKIP_DIRS: &[&str] = &[
    "windows", "$recycle.bin", "system volume information", "appdata", "programdata",
    "node_modules", ".git", ".svn", ".hg", "__pycache__", "site-packages", "dist-packages",
    ".venv", "venv", ".tox", ".cache", ".gradle", ".m2", ".cargo", ".rustup", ".npm",
    ".nuget", "bower_components", ".idea", ".vs", "winsxs", "target", "dist", "build",
];

pub fn should_skip_folder(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    SKIP_DIRS.contains(&l.as_str())
}

/// Normalize a folder name into its base family key (`project_v2`, `project - Copy` → `project`).
pub fn family_key(name: &str) -> String {
    let mut s = name.to_ascii_lowercase();
    for marker in [" - copy", "_copy", "-copy", " copy", "_backup", "-backup", " backup", "_old", "-old"] {
        if let Some(stripped) = s.strip_suffix(marker) {
            s = stripped.to_string();
        }
    }
    // Strip trailing `(2)`, `_v3`, `-2`, etc.
    let trimmed = s.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '_' || c == '-' || c == '.' || c == '(' || c == ')');
    let trimmed = trimmed.strip_suffix("_v").or_else(|| trimmed.strip_suffix("-v")).or_else(|| trimmed.strip_suffix(" v")).unwrap_or(trimmed);
    let cleaned: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if cleaned.len() >= 3 { cleaned } else { String::new() }
}

pub fn analyze_similar(folders: Vec<FolderCandidate>) -> SimilarReport {
    const MIN_COPY_BYTES: u64 = 1 << 20; // 1 MB
    const MIN_MEMBER_BYTES: u64 = 16 << 10; // 16 KB
    const MAX_FAMILY: usize = 40;
    const MAX_GROUPS: usize = 100;

    let mut by_sig: HashMap<(u64, u32), Vec<FolderCandidate>> = HashMap::new();
    let mut by_name: HashMap<String, Vec<FolderCandidate>> = HashMap::new();

    for f in folders {
        if should_skip_folder(&f.name) {
            continue;
        }
        if f.bytes >= MIN_COPY_BYTES && f.files >= 2 {
            by_sig.entry((f.bytes, f.files)).or_default().push(f.clone());
        }
        if f.bytes >= MIN_MEMBER_BYTES {
            let key = family_key(&f.name);
            if !key.is_empty() {
                by_name.entry(key).or_default().push(f);
            }
        }
    }

    let mut likely_copies: Vec<SimilarGroup> = by_sig
        .into_iter()
        .filter(|(_, v)| v.len() >= 2 && v.len() <= MAX_FAMILY)
        .map(|((bytes, _), mut members)| {
            members.sort_by(|a, b| a.path.cmp(&b.path));
            let count = members.len() as u64;
            SimilarGroup {
                label: members[0].name.clone(),
                total_bytes: bytes.saturating_mul(count),
                reclaim_bytes: bytes.saturating_mul(count.saturating_sub(1)),
                members,
            }
        })
        .collect();
    likely_copies.sort_by(|a, b| b.reclaim_bytes.cmp(&a.reclaim_bytes));
    likely_copies.truncate(MAX_GROUPS);

    let mut similar_names: Vec<SimilarGroup> = by_name
        .into_iter()
        .filter(|(_, v)| v.len() >= 2 && v.len() <= MAX_FAMILY)
        .map(|(label, mut members)| {
            members.sort_by(|a, b| b.bytes.cmp(&a.bytes));
            let total_bytes: u64 = members.iter().map(|m| m.bytes).sum();
            SimilarGroup {
                label,
                total_bytes,
                reclaim_bytes: 0,
                members,
            }
        })
        .filter(|g| g.total_bytes >= MIN_COPY_BYTES)
        .collect();
    similar_names.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
    similar_names.truncate(MAX_GROUPS);

    SimilarReport {
        likely_copies,
        similar_names,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_key_groups_copies_and_versions() {
        assert_eq!(family_key("MyProject"), "myproject");
        assert_eq!(family_key("MyProject_v2"), "myproject");
        assert_eq!(family_key("MyProject - Copy"), "myproject");
        assert_eq!(family_key("MyProject (2)"), "myproject");
    }
}
