//! Everything-style inline search filter parser inspired by `PierrunoYT/Anything`.
//!
//! Zero external dependencies. Supports:
//! - `ext:pdf` or `ext:pdf;docx;txt`
//! - `size:>100mb`, `size:<10kb`, `size:>=1mb`, `size:10mb..50mb`
//! - `dm:today`, `dm:yesterday`, `dm:thisweek`, `dm:thismonth`, `dm:last7d`, `dm:last24h`
//! - `folder:name` (folders only) / `file:name` (files only)
//! - `path:substr` (match against full path)
//! - `jpg|png` (OR alternatives)
//! - `!draft` (negate / exclude substring)

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SizeCond {
    Gt(u64),
    Ge(u64),
    Lt(u64),
    Le(u64),
    Eq(u64),
    Range(u64, u64),
}

impl SizeCond {
    pub fn matches(&self, size: u64) -> bool {
        match *self {
            Self::Gt(v) => size > v,
            Self::Ge(v) => size >= v,
            Self::Lt(v) => size < v,
            Self::Le(v) => size <= v,
            Self::Eq(v) => size == v,
            Self::Range(lo, hi) => size >= lo && size <= hi,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct EverythingFilter {
    pub exts: Vec<String>,
    pub size_conds: Vec<SizeCond>,
    /// Max age in seconds from `now_secs` for date modified (`dm:`).
    pub dm_max_age_secs: Option<u64>,
    pub only_folders: bool,
    pub only_files: bool,
    pub path_terms: Vec<String>,
    pub include_groups: Vec<Vec<String>>, // AND of OR-groups (e.g. `jpg|png report`)
    pub exclude_terms: Vec<String>,
}

/// Returns true if `input` contains any Everything-style filter token.
pub fn has_everything_syntax(input: &str) -> bool {
    input.split_whitespace().any(|t| {
        let l = t.to_ascii_lowercase();
        l.starts_with("ext:")
            || l.starts_with("size:")
            || l.starts_with("dm:")
            || l.starts_with("folder:")
            || l.starts_with("file:")
            || l.starts_with("path:")
            || t.starts_with('!')
            || t.contains('|')
    })
}

fn parse_size_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    let split = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let num: f64 = s[..split].parse().ok()?;
    let mult = match s[split..].trim() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}

fn parse_size_cond(val: &str) -> Option<SizeCond> {
    if let Some((a, b)) = val.split_once("..") {
        let lo = parse_size_bytes(a)?;
        let hi = parse_size_bytes(b)?;
        return Some(SizeCond::Range(lo, hi));
    }
    if let Some(rest) = val.strip_prefix(">=") {
        return Some(SizeCond::Ge(parse_size_bytes(rest)?));
    }
    if let Some(rest) = val.strip_prefix("<=") {
        return Some(SizeCond::Le(parse_size_bytes(rest)?));
    }
    if let Some(rest) = val.strip_prefix('>') {
        return Some(SizeCond::Gt(parse_size_bytes(rest)?));
    }
    if let Some(rest) = val.strip_prefix('<') {
        return Some(SizeCond::Lt(parse_size_bytes(rest)?));
    }
    Some(SizeCond::Eq(parse_size_bytes(val)?))
}

fn parse_dm_max_age(val: &str) -> Option<u64> {
    let l = val.trim().to_ascii_lowercase();
    match l.as_str() {
        "today" | "1d" | "last24h" => Some(86_400),
        "yesterday" => Some(2 * 86_400),
        "thisweek" | "week" | "last7d" => Some(7 * 86_400),
        "thismonth" | "month" | "last30d" => Some(30 * 86_400),
        "thisyear" | "year" => Some(365 * 86_400),
        _ => {
            let s = l.strip_prefix("last").unwrap_or(&l);
            let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let n: u64 = s[..split].parse().ok()?;
            match s[split..].trim() {
                "h" | "hr" | "hour" | "hours" => Some(n.saturating_mul(3600)),
                "d" | "day" | "days" => Some(n.saturating_mul(86_400)),
                "w" | "wk" | "week" | "weeks" => Some(n.saturating_mul(7 * 86_400)),
                "m" | "mo" | "month" | "months" => Some(n.saturating_mul(30 * 86_400)),
                "y" | "yr" | "year" | "years" => Some(n.saturating_mul(365 * 86_400)),
                _ => None,
            }
        }
    }
}

pub fn parse_everything_filter(input: &str) -> EverythingFilter {
    let mut f = EverythingFilter::default();
    for raw in input.split_whitespace() {
        let lower = raw.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("ext:") {
            for e in v.split([';', ',']).map(|s| s.trim().trim_start_matches('.')).filter(|s| !s.is_empty()) {
                f.exts.push(e.to_string());
            }
        } else if let Some(v) = lower.strip_prefix("size:") {
            if let Some(cond) = parse_size_cond(v) {
                f.size_conds.push(cond);
            }
        } else if let Some(v) = lower.strip_prefix("dm:") {
            if let Some(age) = parse_dm_max_age(v) {
                f.dm_max_age_secs = Some(age);
            }
        } else if let Some(v) = lower.strip_prefix("folder:") {
            f.only_folders = true;
            if !v.is_empty() {
                f.include_groups.push(vec![v.to_string()]);
            }
        } else if let Some(v) = lower.strip_prefix("file:") {
            f.only_files = true;
            if !v.is_empty() {
                f.include_groups.push(vec![v.to_string()]);
            }
        } else if let Some(v) = lower.strip_prefix("path:") {
            if !v.is_empty() {
                f.path_terms.push(v.to_string());
            }
        } else if let Some(neg) = lower.strip_prefix('!') {
            if !neg.is_empty() {
                f.exclude_terms.push(neg.to_string());
            }
        } else if lower.contains('|') {
            let alts: Vec<String> = lower.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if !alts.is_empty() {
                f.include_groups.push(alts);
            }
        } else {
            f.include_groups.push(vec![lower]);
        }
    }
    f
}

impl EverythingFilter {
    pub fn matches(&self, path: &Path, is_dir: bool, size: u64, modified_secs: u64, now_secs: u64) -> bool {
        if self.only_folders && !is_dir {
            return false;
        }
        if self.only_files && is_dir {
            return false;
        }
        if !self.exts.is_empty() {
            if is_dir {
                return false;
            }
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
            if !self.exts.iter().any(|wanted| wanted == &ext) {
                return false;
            }
        }
        for cond in &self.size_conds {
            if !cond.matches(size) {
                return false;
            }
        }
        if let Some(max_age) = self.dm_max_age_secs {
            if now_secs.saturating_sub(modified_secs) > max_age {
                return false;
            }
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let full = path.to_string_lossy().to_lowercase();
        for pt in &self.path_terms {
            if !full.contains(pt) {
                return false;
            }
        }
        for neg in &self.exclude_terms {
            if name.contains(neg) || full.contains(neg) {
                return false;
            }
        }
        for grp in &self.include_groups {
            if !grp.iter().any(|alt| name.contains(alt) || full.contains(alt)) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_matches_everything_filters() {
        let f = parse_everything_filter("ext:pdf;docx size:>10mb dm:last7d report !draft");
        assert!(has_everything_syntax("ext:pdf;docx size:>10mb"));
        assert!(!has_everything_syntax("plain filename"));

        let now = 10_000_000;
        let fresh = now - 3600;
        let stale = now - 20 * 86_400;
        assert!(f.matches(Path::new("C:\\docs\\report_final.pdf"), false, 15 * 1024 * 1024, fresh, now));
        assert!(!f.matches(Path::new("C:\\docs\\report_draft.pdf"), false, 15 * 1024 * 1024, fresh, now));
        assert!(!f.matches(Path::new("C:\\docs\\report_small.pdf"), false, 1024, fresh, now));
        assert!(!f.matches(Path::new("C:\\docs\\report_old.pdf"), false, 15 * 1024 * 1024, stale, now));
    }

    #[test]
    fn matches_or_groups_and_folder_filter() {
        let f = parse_everything_filter("jpg|png size:1kb..10mb");
        assert!(f.matches(Path::new("C:\\pic\\photo.png"), false, 4096, 100, 200));
        assert!(f.matches(Path::new("C:\\pic\\photo.jpg"), false, 4096, 100, 200));
        assert!(!f.matches(Path::new("C:\\pic\\photo.gif"), false, 4096, 100, 200));

        let d = parse_everything_filter("folder:src");
        assert!(d.matches(Path::new("C:\\repo\\src"), true, 0, 100, 200));
        assert!(!d.matches(Path::new("C:\\repo\\src_notes.txt"), false, 10, 100, 200));
    }
}
