//! Portable config, tri-state attribute flags, and date/filename parsing
//! for the Batch Timestamp & Attributes tab (`ToolKind::TimeAttrs`).
//! Saved under `<exe_dir>\config\time_attrs.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AttrTri {
    #[default]
    Unchanged,
    Set,
    Clear,
}

impl AttrTri {
    pub fn cycle(self) -> Self {
        match self {
            Self::Unchanged => Self::Set,
            Self::Set => Self::Clear,
            Self::Clear => Self::Unchanged,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Unchanged => "–",
            Self::Set => "✓",
            Self::Clear => "×",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unchanged => "Unchanged",
            Self::Set => "Set",
            Self::Clear => "Remove",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimeOpMode {
    #[default]
    SetTime,
    BeOlder,
    BeYounger,
    FilenameToTime,
    CopyTime,
    FromExif,
}

impl TimeOpMode {
    pub const ALL: [Self; 6] = [
        Self::SetTime,
        Self::BeOlder,
        Self::BeYounger,
        Self::FilenameToTime,
        Self::CopyTime,
        Self::FromExif,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SetTime => "Set Time",
            Self::BeOlder => "Be Older (−)",
            Self::BeYounger => "Be Younger (+)",
            Self::FilenameToTime => "Filename → Time",
            Self::CopyTime => "Copy Time",
            Self::FromExif => "EXIF (.jpg)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ShiftUnit {
    Seconds,
    Minutes,
    #[default]
    Hours,
    Days,
}

impl ShiftUnit {
    pub const ALL: [Self; 4] = [Self::Seconds, Self::Minutes, Self::Hours, Self::Days];

    pub fn label(self) -> &'static str {
        match self {
            Self::Seconds => "Seconds",
            Self::Minutes => "Minutes",
            Self::Hours => "Hours",
            Self::Days => "Days",
        }
    }

    pub fn to_secs(self, amount: u64) -> i64 {
        let mult: i64 = match self {
            Self::Seconds => 1,
            Self::Minutes => 60,
            Self::Hours => 3600,
            Self::Days => 86_400,
        };
        (amount as i64).saturating_mul(mult)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimeField {
    Created,
    #[default]
    Modified,
    Accessed,
}

impl TimeField {
    pub const ALL: [Self; 3] = [Self::Created, Self::Modified, Self::Accessed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Created => "Created",
            Self::Modified => "Modified",
            Self::Accessed => "Accessed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ExifTimeKind {
    #[default]
    Generated, // DateTimeOriginal (0x9003)
    Stored,    // DateTimeDigitized (0x9004)
    Modified,  // DateTime (0x0132)
}

impl ExifTimeKind {
    pub const ALL: [Self; 3] = [Self::Generated, Self::Stored, Self::Modified];

    pub fn label(self) -> &'static str {
        match self {
            Self::Generated => "EXIF Generated",
            Self::Stored => "EXIF Stored",
            Self::Modified => "EXIF Modified",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TimeAttrsConfig {
    pub recursive_subfolders: bool,
    pub include_folders: bool,
    pub include_hidden: bool,
    pub default_apply_modified: bool,
    pub default_apply_created: bool,
    pub default_apply_accessed: bool,
    pub default_mode: TimeOpMode,
}

impl Default for TimeAttrsConfig {
    fn default() -> Self {
        Self {
            recursive_subfolders: false,
            include_folders: true,
            include_hidden: false,
            default_apply_modified: true,
            default_apply_created: false,
            default_apply_accessed: false,
            default_mode: TimeOpMode::SetTime,
        }
    }
}

impl TimeAttrsConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("time_attrs.json")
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
}

/// Simple civil date/time tuple (local time components).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTimeParts {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DateTimeParts {
    pub fn valid(&self) -> bool {
        (1601..=9999).contains(&self.year)
            && (1..=12).contains(&self.month)
            && (1..=31).contains(&self.day)
            && self.hour <= 23
            && self.minute <= 59
            && self.second <= 59
    }
}

/// Parses `YYYY-MM-DD`, `YYYY/MM/DD`, `YYYY-MM-DD HH:MM`, or `YYYY-MM-DD HH:MM:SS` (and EXIF `YYYY:MM:DD HH:MM:SS`).
pub fn parse_datetime(s: &str) -> Option<DateTimeParts> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut parts = s.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty());
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let hour: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let minute: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let second: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let dt = DateTimeParts { year, month, day, hour, minute, second };
    dt.valid().then_some(dt)
}

/// Extracts a timestamp from common filenames like `IMG_20240517_143022.jpg`,
/// `Screenshot_2024-05-17-14-30-22.png`, or `2024-05-17 report.pdf`.
pub fn parse_filename_time(name: &str) -> Option<DateTimeParts> {
    let bytes = name.as_bytes();
    let n = bytes.len();
    // Look for compact YYYYMMDD[ _-]?HHMMSS
    for i in 0..n {
        if i + 8 <= n && bytes[i..i + 8].iter().all(|b| b.is_ascii_digit()) {
            let y: i32 = name[i..i + 4].parse().ok()?;
            let mo: u32 = name[i + 4..i + 6].parse().ok()?;
            let d: u32 = name[i + 6..i + 8].parse().ok()?;
            if (1970..=2100).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d) {
                let mut rest = i + 8;
                if rest < n && matches!(bytes[rest], b'_' | b'-' | b' ' | b'T') {
                    rest += 1;
                }
                let (h, mi, s) = if rest + 6 <= n && bytes[rest..rest + 6].iter().all(|b| b.is_ascii_digit()) {
                    (
                        name[rest..rest + 2].parse().unwrap_or(0),
                        name[rest + 2..rest + 4].parse().unwrap_or(0),
                        name[rest + 4..rest + 6].parse().unwrap_or(0),
                    )
                } else {
                    (0, 0, 0)
                };
                let dt = DateTimeParts { year: y, month: mo, day: d, hour: h, minute: mi, second: s };
                if dt.valid() {
                    return Some(dt);
                }
            }
        }
        // Look for separated YYYY-MM-DD (or YYYY_MM_DD)
        if i + 10 <= n
            && bytes[i..i + 4].iter().all(|b| b.is_ascii_digit())
            && matches!(bytes[i + 4], b'-' | b'_' | b'.')
            && bytes[i + 5..i + 7].iter().all(|b| b.is_ascii_digit())
            && matches!(bytes[i + 7], b'-' | b'_' | b'.')
            && bytes[i + 8..i + 10].iter().all(|b| b.is_ascii_digit())
        {
            let y: i32 = name[i..i + 4].parse().ok()?;
            let mo: u32 = name[i + 5..i + 7].parse().ok()?;
            let d: u32 = name[i + 8..i + 10].parse().ok()?;
            if (1970..=2100).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d) {
                let mut rest = i + 10;
                if rest < n && matches!(bytes[rest], b'_' | b'-' | b' ' | b'T') {
                    rest += 1;
                }
                let (h, mi, s) = if rest + 8 <= n
                    && bytes[rest..rest + 2].iter().all(|b| b.is_ascii_digit())
                    && matches!(bytes[rest + 2], b'-' | b':' | b'.')
                    && bytes[rest + 3..rest + 5].iter().all(|b| b.is_ascii_digit())
                    && matches!(bytes[rest + 5], b'-' | b':' | b'.')
                    && bytes[rest + 6..rest + 8].iter().all(|b| b.is_ascii_digit())
                {
                    (
                        name[rest..rest + 2].parse().unwrap_or(0),
                        name[rest + 3..rest + 5].parse().unwrap_or(0),
                        name[rest + 6..rest + 8].parse().unwrap_or(0),
                    )
                } else {
                    (0, 0, 0)
                };
                let dt = DateTimeParts { year: y, month: mo, day: d, hour: h, minute: mi, second: s };
                if dt.valid() {
                    return Some(dt);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_filename_patterns() {
        let a = parse_filename_time("IMG_20240517_143022.jpg").unwrap();
        assert_eq!((a.year, a.month, a.day, a.hour, a.minute, a.second), (2024, 5, 17, 14, 30, 22));
        let b = parse_filename_time("2023-11-02_09-15-00_note.txt").unwrap();
        assert_eq!((b.year, b.month, b.day, b.hour, b.minute, b.second), (2023, 11, 2, 9, 15, 0));
        let c = parse_datetime("2026:12:22 08:28:01").unwrap();
        assert_eq!((c.year, c.month, c.day, c.hour, c.minute, c.second), (2026, 12, 22, 8, 28, 1));
    }
}
