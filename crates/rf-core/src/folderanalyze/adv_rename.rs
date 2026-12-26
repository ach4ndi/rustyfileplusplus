//! Pure-Rust Advanced Bulk Rename engine combining:
//! - `morfredus/ant-renamer-qt` (stacked actions, undo history, copy mode)
//! - Advanced Renamer (15 methods, tag templates, regex/wildcards, Rename/Copy/Move)
//! - Rename Master v4.05 (meta-variable picker catalog, `<Temp>` holding var, `<Env:>`, `<FileLine:>`)
//! - Rename Expert (separate numbering, profiles, long-path warnings, CSV columns, checksum tags)
//!
//! Zero Windows or UI dependencies so every rule is fast and unit-testable.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BatchMode {
    #[default]
    Rename,
    Copy,
    Move,
}

impl BatchMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rename => "Rename",
            Self::Copy => "Copy",
            Self::Move => "Move",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Rename => Self::Copy,
            Self::Copy => Self::Move,
            Self::Move => Self::Rename,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TargetPart {
    #[default]
    Name,
    Extension,
    Both,
}

impl TargetPart {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name only",
            Self::Extension => "Extension only",
            Self::Both => "Name and extension",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Extension,
            Self::Extension => Self::Both,
            Self::Both => Self::Name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CaseMode {
    #[default]
    Lower,
    Upper,
    Title,
    Sentence,
    CapitalizeFirst,
    Invert,
}

impl CaseMode {
    pub const ALL: [Self; 6] = [
        Self::Lower,
        Self::Upper,
        Self::Title,
        Self::Sentence,
        Self::CapitalizeFirst,
        Self::Invert,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Lower => "lowercase",
            Self::Upper => "UPPERCASE",
            Self::Title => "Title Case",
            Self::Sentence => "Sentence case",
            Self::CapitalizeFirst => "Capitalize First",
            Self::Invert => "Invert cASE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NumberType {
    #[default]
    Numbers,
    LettersLower,
    LettersUpper,
}

impl NumberType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Numbers => "Numbers",
            Self::LettersLower => "Letters (a-z)",
            Self::LettersUpper => "Letters (A-Z)",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Numbers => Self::LettersLower,
            Self::LettersLower => Self::LettersUpper,
            Self::LettersUpper => Self::Numbers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MatchPos {
    #[default]
    Anywhere,
    Beginning,
    End,
}

impl MatchPos {
    pub fn label(self) -> &'static str {
        match self {
            Self::Anywhere => "Anywhere in name",
            Self::Beginning => "Only at beginning",
            Self::End => "Only at end",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Anywhere => Self::Beginning,
            Self::Beginning => Self::End,
            Self::End => Self::Anywhere,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DeleteMode {
    #[default]
    FromPosition,
    AfterString,
    BeforeString,
}

impl DeleteMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FromPosition => "From position",
            Self::AfterString => "After string",
            Self::BeforeString => "Before string",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::FromPosition => Self::AfterString,
            Self::AfterString => Self::BeforeString,
            Self::BeforeString => Self::FromPosition,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RandomMethod {
    #[default]
    CharSet,
    Digits8,
    TickCount,
    Guid,
}

impl RandomMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Digits8 => "Random 8 digits",
            Self::TickCount => "Tick count",
            Self::Guid => "GUID",
            Self::CharSet => "Character set",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Digits8 => Self::TickCount,
            Self::TickCount => Self::Guid,
            Self::Guid => Self::CharSet,
            Self::CharSet => Self::Digits8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenameAction {
    /// 1. New name with tag template (`<Name>`, `<Inc Nr:1>`, `<DirName>`, `<Temp>`, `<Env:VAR>`, etc.)
    NewName { template: String, keep_ext: bool },
    /// 2. Change case
    ChangeCase { mode: CaseMode, target: TargetPart },
    /// 3. Remove / Delete part by char index (Unicode-safe) or relative to anchor string
    Remove {
        start: usize,
        count: usize,
        backwards: bool,
        crop: bool,
        target: TargetPart,
        #[serde(default)]
        mode: DeleteMode,
        #[serde(default)]
        anchor: String,
    },
    /// 4. Remove pattern (literal or wildcard `*`/`?`)
    RemovePattern { pattern: String, case_sensitive: bool, all: bool, target: TargetPart },
    /// 5. Replace part (literal, wildcard `*`/`?`, or regex)
    Replace {
        find: String,
        replace: String,
        case_sensitive: bool,
        regex: bool,
        all: bool,
        target: TargetPart,
        #[serde(default)]
        wildcards: bool,
        #[serde(default)]
        position: MatchPos,
    },
    /// 6. Add / Insert text (supports tags)
    Add { text: String, index: usize, backwards: bool, target: TargetPart },
    /// 7. Move part of filename
    MovePart { from: usize, count: usize, to: usize, backwards: bool },
    /// 8. New names from a list (one per line)
    FromList { lines: Vec<String>, keep_ext: bool },
    /// 9. Replace list of `old=new` pairs
    ListReplace {
        pairs: Vec<(String, String)>,
        case_sensitive: bool,
        target: TargetPart,
        #[serde(default)]
        repair_utf8: bool,
    },
    /// 10. Trim spaces / custom chars / collapse double spaces
    Trim { chars: String, collapse_spaces: bool, target: TargetPart },
    /// 11. Consecutive numbering / renumbering (with separate numbering toggles)
    Renumber {
        prefix: String,
        suffix: String,
        num_type: NumberType,
        start: usize,
        step: usize,
        pad: usize,
        replace_whole: bool,
        sep_folders: bool,
        sep_filetypes: bool,
    },
    /// 12. Swap halves around separator
    Swap { separator: String, last: bool },
    /// 13. Change extension
    ChangeExt { new_ext: String },
    /// 14. Random name
    Random {
        length: usize,
        digits_only: bool,
        keep_ext: bool,
        #[serde(default)]
        method: RandomMethod,
        #[serde(default = "default_true")]
        use_digits: bool,
        #[serde(default = "default_true")]
        use_lower: bool,
        #[serde(default)]
        use_upper: bool,
        #[serde(default)]
        other_chars: String,
        #[serde(default)]
        exclude_lookalikes: bool,
        #[serde(default)]
        prefix: String,
        #[serde(default)]
        suffix: String,
    },
    /// 15. Capture slice into `<Temp>` holding variable (Rename Master feature)
    CaptureTemp { start: usize, count: usize, backwards: bool },
    /// 16. Use file Date & Time (Ant Renamer Qt)
    DateTime { mask: String, use_created: bool, offset_secs: i64, replace_whole: bool },
    /// 17. Use MP3 / ID3v1 tag info (Ant Renamer Qt)
    Mp3Tag { mask: String, pad_track: bool, keep_ext: bool },
    /// 18. Use EXIF / image metadata (Ant Renamer Qt)
    ExifInfo { mask: String, offset_secs: i64, keep_ext: bool },
    /// 19. Use EPUB OPF metadata (Ant Renamer Qt)
    EpubInfo { mask: String, keep_ext: bool },
}

fn default_true() -> bool { true }

impl RenameAction {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::NewName { .. } => "New Name (Tags)",
            Self::ChangeCase { .. } => "New Case",
            Self::Remove { .. } => "Remove",
            Self::RemovePattern { .. } => "Remove Pattern",
            Self::Replace { .. } => "Replace",
            Self::Add { .. } => "Add / Insert",
            Self::MovePart { .. } => "Move",
            Self::FromList { .. } => "List",
            Self::ListReplace { .. } => "List Replace",
            Self::Trim { .. } => "Trim",
            Self::Renumber { .. } => "Renumber",
            Self::Swap { .. } => "Swap",
            Self::ChangeExt { .. } => "Extension",
            Self::Random { .. } => "Random",
            Self::CaptureTemp { .. } => "Capture <Temp>",
            Self::DateTime { .. } => "Date & Time",
            Self::Mp3Tag { .. } => "MP3 / ID3 Tag",
            Self::ExifInfo { .. } => "EXIF Info",
            Self::EpubInfo { .. } => "EPUB Info",
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::NewName { template, .. } => format!("Template: {template}"),
            Self::ChangeCase { mode, target } => format!("{} ({})", mode.label(), target.label()),
            Self::Remove { start, count, crop, .. } => if *crop { format!("Crop {count} at {start}") } else { format!("Delete {count} at {start}") },
            Self::RemovePattern { pattern, .. } => format!("Remove '{pattern}'"),
            Self::Replace { find, replace, regex, .. } => format!("{} '{find}' → '{replace}'", if *regex { "Regex" } else { "Replace" }),
            Self::Add { text, index, backwards, .. } => format!("Insert '{text}' at {}{}", index, if *backwards { " from end" } else { "" }),
            Self::MovePart { from, count, to, .. } => format!("Move {count} chars from {from} → {to}"),
            Self::FromList { lines, .. } => format!("{} list name(s)", lines.len()),
            Self::ListReplace { pairs, .. } => format!("{} replace rule(s)", pairs.len()),
            Self::Trim { collapse_spaces, .. } => if *collapse_spaces { "Trim & collapse spaces".into() } else { "Trim edges".into() },
            Self::Renumber { prefix, suffix, start, step, pad, .. } => format!("'{prefix}' {:0width$} '{suffix}' (step {step})", start, width = (*pad).max(1)),
            Self::Swap { separator, .. } => format!("Swap around '{separator}'"),
            Self::ChangeExt { new_ext } => if new_ext.is_empty() { "Strip extension".into() } else { format!("Set .{new_ext}") },
            Self::Random { length, .. } => format!("Random ({length} chars)"),
            Self::CaptureTemp { start, count, .. } => format!("Store {count} chars at {start} in <Temp>"),
            Self::DateTime { mask, use_created, .. } => format!("{} · {mask}", if *use_created { "Created" } else { "Modified" }),
            Self::Mp3Tag { mask, .. } => format!("ID3: {mask}"),
            Self::ExifInfo { mask, .. } => format!("EXIF: {mask}"),
            Self::EpubInfo { mask, .. } => format!("EPUB: {mask}"),
        }
    }

    pub fn default_of(kind: &str) -> Self {
        match kind {
            "NewName" => Self::NewName { template: "<Name>_<Inc Nr:1>".into(), keep_ext: true },
            "ChangeCase" => Self::ChangeCase { mode: CaseMode::Title, target: TargetPart::Name },
            "Remove" => Self::Remove {
                start: 0,
                count: 1,
                backwards: false,
                crop: false,
                target: TargetPart::Name,
                mode: DeleteMode::FromPosition,
                anchor: String::new(),
            },
            "RemovePattern" => Self::RemovePattern { pattern: "copy".into(), case_sensitive: false, all: true, target: TargetPart::Name },
            "Add" => Self::Add { text: "_new".into(), index: 0, backwards: true, target: TargetPart::Name },
            "MovePart" => Self::MovePart { from: 0, count: 3, to: 0, backwards: true },
            "FromList" => Self::FromList { lines: Vec::new(), keep_ext: true },
            "ListReplace" => Self::ListReplace { pairs: vec![(" ".into(), "_".into())], case_sensitive: false, target: TargetPart::Name, repair_utf8: false },
            "Trim" => Self::Trim { chars: " ._-".into(), collapse_spaces: true, target: TargetPart::Name },
            "Renumber" => Self::Renumber {
                prefix: "image ".into(),
                suffix: String::new(),
                num_type: NumberType::Numbers,
                start: 1,
                step: 1,
                pad: 3,
                replace_whole: true,
                sep_folders: false,
                sep_filetypes: false,
            },
            "Swap" => Self::Swap { separator: " - ".into(), last: false },
            "ChangeExt" => Self::ChangeExt { new_ext: "jpg".into() },
            "Random" => Self::Random {
                length: 8,
                digits_only: false,
                keep_ext: true,
                method: RandomMethod::CharSet,
                use_digits: true,
                use_lower: true,
                use_upper: false,
                other_chars: String::new(),
                exclude_lookalikes: false,
                prefix: String::new(),
                suffix: String::new(),
            },
            "CaptureTemp" => Self::CaptureTemp { start: 0, count: 4, backwards: false },
            "DateTime" => Self::DateTime { mask: "yyyy-mm-dd_HH-nn-ss".into(), use_created: false, offset_secs: 0, replace_whole: false },
            "Mp3Tag" => Self::Mp3Tag { mask: "%author% - %title%".into(), pad_track: true, keep_ext: true },
            "ExifInfo" => Self::ExifInfo { mask: "%datetime%".into(), offset_secs: 0, keep_ext: true },
            "EpubInfo" => Self::EpubInfo { mask: "%author% - %title%".into(), keep_ext: true },
            _ => Self::Replace {
                find: " ".into(),
                replace: "_".into(),
                case_sensitive: false,
                regex: false,
                all: true,
                target: TargetPart::Name,
                wildcards: false,
                position: MatchPos::Anywhere,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionStep {
    pub enabled: bool,
    pub action: RenameAction,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RenameProfile {
    pub name: String,
    pub mode: BatchMode,
    pub steps: Vec<ActionStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UndoEntry {
    pub old_path: PathBuf,
    pub new_path: PathBuf,
    pub mode: BatchMode,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UndoBatch {
    pub timestamp: u64,
    pub label: String,
    pub entries: Vec<UndoEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct TagContext {
    pub index: usize,
    pub size: u64,
    pub is_dir: bool,
    pub dir_name: String,
    pub modified_year: String,
    pub modified_month: String,
    pub modified_day: String,
    pub modified_epoch: Option<i64>,
    pub created_epoch: Option<i64>,
    pub temp: String,
    pub csv_cols: Vec<String>,
    pub file_line: String,
    pub id3_title: String,
    pub id3_artist: String,
    pub id3_album: String,
    pub id3_year: String,
    pub id3_track: String,
    pub exif_datetime: String,
    pub exif_model: String,
    pub epub_title: String,
    pub epub_author: String,
    pub epub_year: String,
}

/// Lightweight pure-Rust JPEG EXIF APP1 reader (DateTimeOriginal/DateTime & Camera Model).
/// Zero external dependencies.
pub fn read_jpeg_exif_tags(path: &Path) -> Option<(String, String)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    let buf = &buf[..n];
    if buf.len() < 12 || buf[0] != 0xFF || buf[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 4 <= buf.len() {
        if buf[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = buf[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if i + 4 > buf.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([buf[i + 2], buf[i + 3]]) as usize;
        if seg_len < 2 || i + 2 + seg_len > buf.len() {
            break;
        }
        if marker == 0xE1 && seg_len >= 8 && &buf[i + 4..i + 10] == b"Exif\0\0" {
            let tiff = &buf[i + 10..i + 2 + seg_len];
            return parse_tiff_exif(tiff);
        }
        i += 2 + seg_len;
    }
    None
}

fn parse_tiff_exif(tiff: &[u8]) -> Option<(String, String)> {
    if tiff.len() < 8 {
        return None;
    }
    let le = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let s = tiff.get(o..o + 2)?;
        Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let s = tiff.get(o..o + 4)?;
        Some(if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    };
    let read_ascii = |val_off: usize, count: usize| -> String {
        if count <= 4 {
            return String::new();
        }
        let end = val_off.saturating_add(count).min(tiff.len());
        if val_off >= end {
            return String::new();
        }
        let raw = &tiff[val_off..end];
        let z = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        String::from_utf8_lossy(&raw[..z]).trim().to_string()
    };
    let mut dt = String::new();
    let mut model = String::new();
    let mut exif_ifd = None;
    let ifd0 = u32_at(4)? as usize;
    let entries0 = u16_at(ifd0)? as usize;
    for k in 0..entries0.min(128) {
        let e = ifd0 + 2 + k * 12;
        let (Some(tag), Some(typ), Some(cnt), Some(val)) = (u16_at(e), u16_at(e + 2), u32_at(e + 4), u32_at(e + 8)) else { break };
        if tag == 0x0110 && typ == 2 {
            model = read_ascii(val as usize, cnt as usize);
        } else if tag == 0x0132 && typ == 2 && dt.is_empty() {
            dt = read_ascii(val as usize, cnt as usize);
        } else if tag == 0x8769 {
            exif_ifd = Some(val as usize);
        }
    }
    if let Some(sub) = exif_ifd {
        if let Some(entries1) = u16_at(sub) {
            for k in 0..(entries1 as usize).min(128) {
                let e = sub + 2 + k * 12;
                let (Some(tag), Some(typ), Some(cnt), Some(val)) = (u16_at(e), u16_at(e + 2), u32_at(e + 4), u32_at(e + 8)) else { break };
                if (tag == 0x9003 || (tag == 0x9004 && dt.is_empty())) && typ == 2 {
                    let s = read_ascii(val as usize, cnt as usize);
                    if !s.is_empty() {
                        dt = s;
                    }
                }
            }
        }
    }
    // Normalize `YYYY:MM:DD HH:MM:SS` -> `YYYY-MM-DD_HH-MM-SS`
    if dt.len() >= 19 {
        dt = format!(
            "{}-{}-{}_{}-{}-{}",
            &dt[0..4], &dt[5..7], &dt[8..10], &dt[11..13], &dt[14..16], &dt[17..19]
        );
    }
    if dt.is_empty() && model.is_empty() { None } else { Some((dt, model)) }
}

/// Parse Dublin Core tags (`dc:title`, `dc:creator`, `dc:date` year) from an EPUB OPF XML string.
pub fn parse_opf_metadata(opf_xml: &str) -> Option<(String, String, String)> {
    let tag_val = |tag: &str| -> String {
        let open_pat = format!("<{tag}");
        let close_pat = format!("</{tag}>");
        let Some(s) = opf_xml.find(&open_pat) else { return String::new() };
        let Some(gt_rel) = opf_xml[s..].find('>') else { return String::new() };
        let body_start = s + gt_rel + 1;
        let Some(end_rel) = opf_xml[body_start..].find(&close_pat) else { return String::new() };
        opf_xml[body_start..body_start + end_rel].trim().to_string()
    };
    let title = tag_val("dc:title");
    let author = tag_val("dc:creator");
    let date = tag_val("dc:date");
    let year = date.chars().take(4).collect::<String>();
    if title.is_empty() && author.is_empty() && year.is_empty() {
        None
    } else {
        Some((title, author, year))
    }
}

/// Lightweight pure-Rust ID3v1 / ID3v1.1 trailing 128-byte tag reader (zero external deps).
pub fn read_id3v1_tags(path: &Path) -> Option<(String, String, String, String, String)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 128 {
        return None;
    }
    f.seek(SeekFrom::End(-128)).ok()?;
    let mut buf = [0u8; 128];
    f.read_exact(&mut buf).ok()?;
    if &buf[0..3] != b"TAG" {
        return None;
    }
    let clean = |s: &[u8]| -> String {
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        String::from_utf8_lossy(&s[..end]).trim().to_string()
    };
    let title = clean(&buf[3..33]);
    let artist = clean(&buf[33..63]);
    let album = clean(&buf[63..93]);
    let year = clean(&buf[93..97]);
    let track = if buf[125] == 0 && buf[126] != 0 {
        buf[126].to_string()
    } else {
        String::new()
    };
    Some((title, artist, album, year, track))
}

/// Split a filename into `(stem, ext_without_dot)`. Folders keep the entire name as stem.
pub fn split_name_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(pos) if pos > 0 => (&name[..pos], &name[pos + 1..]),
        _ => (name, ""),
    }
}

fn join_name_ext(stem: &str, ext: &str) -> String {
    if ext.is_empty() {
        stem.to_string()
    } else {
        format!("{stem}.{ext}")
    }
}

fn apply_to_target(full: &str, is_dir: bool, target: TargetPart, f: impl Fn(&str) -> String) -> String {
    let (stem, ext) = split_name_ext(full, is_dir);
    match target {
        TargetPart::Name => join_name_ext(&f(stem), ext),
        TargetPart::Extension => join_name_ext(stem, &f(ext)),
        TargetPart::Both => f(full),
    }
}

fn format_counter(n: usize, num_type: NumberType, pad: usize) -> String {
    match num_type {
        NumberType::Numbers => format!("{:0width$}", n, width = pad.max(1)),
        NumberType::LettersLower => index_to_alpha(n.saturating_sub(1), false),
        NumberType::LettersUpper => index_to_alpha(n.saturating_sub(1), true),
    }
}

fn index_to_alpha(mut idx: usize, upper: bool) -> String {
    let base = if upper { b'A' } else { b'a' };
    let mut chars = Vec::new();
    loop {
        chars.push((base + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

fn change_case_str(s: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Lower => s.to_lowercase(),
        CaseMode::Upper => s.to_uppercase(),
        CaseMode::Title => {
            let mut out = String::with_capacity(s.len());
            let mut cap = true;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    if cap {
                        for uc in ch.to_uppercase() { out.push(uc); }
                        cap = false;
                    } else {
                        for lc in ch.to_lowercase() { out.push(lc); }
                    }
                } else {
                    out.push(ch);
                    cap = true;
                }
            }
            out
        }
        CaseMode::Sentence | CaseMode::CapitalizeFirst => {
            let mut out = String::with_capacity(s.len());
            let mut done = false;
            for ch in s.chars() {
                if !done && ch.is_alphabetic() {
                    for uc in ch.to_uppercase() { out.push(uc); }
                    done = true;
                } else if mode == CaseMode::Sentence {
                    for lc in ch.to_lowercase() { out.push(lc); }
                } else {
                    out.push(ch);
                }
            }
            out
        }
        CaseMode::Invert => s.chars().flat_map(|ch| {
            if ch.is_uppercase() { ch.to_lowercase().collect::<Vec<_>>() } else { ch.to_uppercase().collect::<Vec<_>>() }
        }).collect(),
    }
}

fn simple_hash_rand(seed: usize, len: usize, digits_only: bool) -> String {
    let alphabet: &[u8] = if digits_only {
        b"0123456789"
    } else {
        b"abcdefghijklmnopqrstuvwxyz0123456789"
    };
    let mut x = (seed as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut out = String::with_capacity(len);
    for _ in 0..len.max(1) {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let idx = ((x >> 33) as usize) % alphabet.len();
        out.push(alphabet[idx] as char);
    }
    out
}

/// Evaluate Advanced Renamer & Rename Master style tags.
pub fn expand_tags(template: &str, stem: &str, ext: &str, ctx: &TagContext) -> String {
    let mut out = template
        .replace("<Name>", stem)
        .replace("<Ext>", ext)
        .replace("<DirName>", &ctx.dir_name)
        .replace("<Size>", &ctx.size.to_string())
        .replace("<Year>", &ctx.modified_year)
        .replace("<Month>", &ctx.modified_month)
        .replace("<Day>", &ctx.modified_day)
        .replace("<Temp>", &ctx.temp)
        .replace("?temp?", &ctx.temp)
        .replace("<FileLine>", &ctx.file_line)
        .replace("<Inc Nr:1>", &format!("{}", ctx.index + 1))
        .replace("<Inc Nr:001>", &format!("{:03}", ctx.index + 1))
        .replace("<Rand:8>", &simple_hash_rand(ctx.index + 1, 8, false));

    // `<Env:VAR>` support
    while let Some(s) = out.find("<Env:") {
        let Some(end_rel) = out[s..].find('>') else { break };
        let var = &out[s + 5..s + end_rel];
        let val = std::env::var(var).unwrap_or_default();
        out.replace_range(s..s + end_rel + 1, &val);
    }
    // `<Csv:N>` (1-indexed column lookup)
    while let Some(s) = out.find("<Csv:") {
        let Some(end_rel) = out[s..].find('>') else { break };
        let col_str = &out[s + 5..s + end_rel];
        let val = col_str.parse::<usize>().ok().and_then(|c| c.checked_sub(1)).and_then(|i| ctx.csv_cols.get(i)).cloned().unwrap_or_default();
        out.replace_range(s..s + end_rel + 1, &val);
    }
    out
}

/// Apply all enabled actions sequentially to one item name (Unicode char-safe).
pub fn apply_pipeline(original_name: &str, steps: &[ActionStep], ctx: &mut TagContext) -> String {
    let mut cur = original_name.to_string();
    for step in steps {
        if !step.enabled {
            continue;
        }
        cur = match &step.action {
            RenameAction::NewName { template, keep_ext } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let next_stem = expand_tags(template, stem, ext, ctx);
                if *keep_ext { join_name_ext(&next_stem, ext) } else { next_stem }
            }
            RenameAction::ChangeCase { mode, target } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| change_case_str(s, *mode))
            }
            RenameAction::Remove { start, count, backwards, crop, target, mode, anchor } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len();
                    let (a, b) = match mode {
                        DeleteMode::FromPosition => {
                            if *backwards {
                                let end = len.saturating_sub(*start);
                                (end.saturating_sub(*count), end)
                            } else {
                                let st = (*start).min(len);
                                (st, (st + *count).min(len))
                            }
                        }
                        DeleteMode::AfterString => {
                            if anchor.is_empty() {
                                return s.to_string();
                            }
                            let Some(byte_pos) = s.find(anchor.as_str()) else { return s.to_string() };
                            let char_end = s[..byte_pos + anchor.len()].chars().count();
                            let st = (char_end + *start).min(len);
                            (st, (st + *count).min(len))
                        }
                        DeleteMode::BeforeString => {
                            if anchor.is_empty() {
                                return s.to_string();
                            }
                            let Some(byte_pos) = s.find(anchor.as_str()) else { return s.to_string() };
                            let char_pos = s[..byte_pos].chars().count();
                            let end = char_pos.saturating_sub(*start);
                            (end.saturating_sub(*count), end)
                        }
                    };
                    if *crop {
                        chars[a..b].iter().collect()
                    } else {
                        chars[..a].iter().chain(&chars[b..]).collect()
                    }
                })
            }
            RenameAction::RemovePattern { pattern, case_sensitive, all, target } => {
                if pattern.is_empty() {
                    cur
                } else {
                    apply_to_target(&cur, ctx.is_dir, *target, |s| {
                        if pattern.contains('*') || pattern.contains('?') {
                            let re_pat = wildcard_to_regex(pattern, *case_sensitive, MatchPos::Anywhere);
                            match regex::Regex::new(&re_pat) {
                                Ok(re) => if *all { re.replace_all(s, "").into_owned() } else { re.replace(s, "").into_owned() },
                                Err(_) => s.to_string(),
                            }
                        } else {
                            replace_literal(s, pattern, "", *case_sensitive, *all)
                        }
                    })
                }
            }
            RenameAction::Replace { find, replace, case_sensitive, regex, all, target, wildcards, position } => {
                if find.is_empty() {
                    cur
                } else {
                    apply_to_target(&cur, ctx.is_dir, *target, |s| {
                        if *regex {
                            let pat = anchor_regex(find, *case_sensitive, *position);
                            match regex::Regex::new(&pat) {
                                Ok(re) => {
                                    if *all && *position == MatchPos::Anywhere {
                                        re.replace_all(s, replace.as_str()).into_owned()
                                    } else {
                                        re.replace(s, replace.as_str()).into_owned()
                                    }
                                }
                                Err(_) => s.to_string(),
                            }
                        } else if *wildcards || *position != MatchPos::Anywhere {
                            let re_pat = if *wildcards {
                                wildcard_to_regex(find, *case_sensitive, *position)
                            } else {
                                anchor_regex(&regex::escape(find), *case_sensitive, *position)
                            };
                            match regex::Regex::new(&re_pat) {
                                Ok(re) => {
                                    if *all && *position == MatchPos::Anywhere {
                                        re.replace_all(s, replace.as_str()).into_owned()
                                    } else {
                                        re.replace(s, replace.as_str()).into_owned()
                                    }
                                }
                                Err(_) => s.to_string(),
                            }
                        } else {
                            replace_literal(s, find, replace, *case_sensitive, *all)
                        }
                    })
                }
            }
            RenameAction::Add { text, index, backwards, target } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let ins = expand_tags(text, stem, ext, ctx);
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let chars: Vec<char> = s.chars().collect();
                    let pos = if *backwards { chars.len().saturating_sub(*index) } else { (*index).min(chars.len()) };
                    let mut out: String = chars[..pos].iter().collect();
                    out.push_str(&ins);
                    out.extend(&chars[pos..]);
                    out
                })
            }
            RenameAction::MovePart { from, count, to, backwards } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let mut chars: Vec<char> = stem.chars().collect();
                let f_start = (*from).min(chars.len());
                let f_end = (f_start + *count).min(chars.len());
                let slice: Vec<char> = chars.drain(f_start..f_end).collect();
                let ins = if *backwards { chars.len().saturating_sub(*to) } else { (*to).min(chars.len()) };
                chars.splice(ins..ins, slice);
                let next_stem: String = chars.into_iter().collect();
                join_name_ext(&next_stem, ext)
            }
            RenameAction::FromList { lines, keep_ext } => {
                if let Some(new_line) = lines.get(ctx.index) {
                    let trimmed = new_line.trim();
                    if !trimmed.is_empty() {
                        let (_, ext) = split_name_ext(&cur, ctx.is_dir);
                        if *keep_ext { join_name_ext(trimmed, ext) } else { trimmed.to_string() }
                    } else {
                        cur
                    }
                } else {
                    cur
                }
            }
            RenameAction::ListReplace { pairs, case_sensitive, target, repair_utf8 } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let mut out = if *repair_utf8 { repair_utf8_latin1(s) } else { s.to_string() };
                    for (old, new) in pairs {
                        if !old.is_empty() {
                            out = replace_literal(&out, old, new, *case_sensitive, true);
                        }
                    }
                    out
                })
            }
            RenameAction::Trim { chars, collapse_spaces, target } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let set: Vec<char> = chars.chars().collect();
                    let trimmed = s.trim_matches(|c| set.contains(&c));
                    if *collapse_spaces {
                        trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
                    } else {
                        trimmed.to_string()
                    }
                })
            }
            RenameAction::Renumber { prefix, suffix, num_type, start, step, pad, replace_whole, .. } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let num_s = format_counter(start.saturating_add(ctx.index.saturating_mul(*step)), *num_type, *pad);
                let next_stem = if *replace_whole {
                    format!("{prefix}{num_s}{suffix}")
                } else {
                    format!("{prefix}{stem}{num_s}{suffix}")
                };
                join_name_ext(&next_stem, ext)
            }
            RenameAction::Swap { separator, last } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let pos = if *last { stem.rfind(separator.as_str()) } else { stem.find(separator.as_str()) };
                let next_stem = match pos {
                    Some(i) if !separator.is_empty() => format!("{}{}{}", &stem[i + separator.len()..], separator, &stem[..i]),
                    _ => stem.to_string(),
                };
                join_name_ext(&next_stem, ext)
            }
            RenameAction::ChangeExt { new_ext } => {
                let (stem, _) = split_name_ext(&cur, ctx.is_dir);
                let clean = new_ext.trim().trim_start_matches('.');
                if ctx.is_dir { stem.to_string() } else { join_name_ext(stem, clean) }
            }
            RenameAction::Random { length, digits_only, keep_ext, method, use_digits, use_lower, use_upper, other_chars, exclude_lookalikes, prefix, suffix } => {
                let (_, ext) = split_name_ext(&cur, ctx.is_dir);
                let raw = generate_random_name(
                    ctx.index + 1,
                    *length,
                    *digits_only,
                    *method,
                    *use_digits,
                    *use_lower,
                    *use_upper,
                    other_chars,
                    *exclude_lookalikes,
                );
                let r = format!("{prefix}{raw}{suffix}");
                if *keep_ext { join_name_ext(&r, ext) } else { r }
            }
            RenameAction::CaptureTemp { start, count, backwards } => {
                let (stem, _) = split_name_ext(&cur, ctx.is_dir);
                let chars: Vec<char> = stem.chars().collect();
                let len = chars.len();
                let (a, b) = if *backwards {
                    let end = len.saturating_sub(*start);
                    (end.saturating_sub(*count), end)
                } else {
                    let st = (*start).min(len);
                    (st, (st + *count).min(len))
                };
                ctx.temp = chars[a..b].iter().collect();
                cur
            }
            RenameAction::DateTime { mask, use_created, offset_secs, replace_whole } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let epoch = if *use_created { ctx.created_epoch.or(ctx.modified_epoch) } else { ctx.modified_epoch };
                let (y, mo, d, h, mi, s) = if let Some(ep) = epoch {
                    epoch_to_ymdhms(ep.saturating_add(*offset_secs))
                } else {
                    (
                        ctx.modified_year.parse::<i64>().unwrap_or(1970),
                        ctx.modified_month.parse::<u32>().unwrap_or(1),
                        ctx.modified_day.parse::<u32>().unwrap_or(1),
                        0,
                        0,
                        0,
                    )
                };
                let formatted = sanitize_win_name(&format_datetime_mask(mask, y, mo, d, h, mi, s, stem, ext));
                let next_stem = if *replace_whole { formatted } else { format!("{formatted}_{stem}") };
                join_name_ext(&next_stem, ext)
            }
            RenameAction::Mp3Tag { mask, pad_track, keep_ext } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let raw_track = if !ctx.id3_track.is_empty() {
                    ctx.id3_track.parse::<usize>().unwrap_or(ctx.index + 1)
                } else {
                    ctx.index + 1
                };
                let track = if *pad_track { format!("{:02}", raw_track) } else { format!("{}", raw_track) };
                let author = if !ctx.id3_artist.is_empty() { &ctx.id3_artist } else { &ctx.dir_name };
                let title = if !ctx.id3_title.is_empty() { &ctx.id3_title } else { stem };
                let album = if !ctx.id3_album.is_empty() { &ctx.id3_album } else { &ctx.dir_name };
                let year = if !ctx.id3_year.is_empty() { &ctx.id3_year } else { &ctx.modified_year };
                let out = mask
                    .replace("%author%", author)
                    .replace("%title%", title)
                    .replace("%album%", album)
                    .replace("%year%", year)
                    .replace("%track%", &track)
                    .replace("%name%", stem)
                    .replace("%ext%", &if ext.is_empty() { String::new() } else { format!(".{ext}") });
                let cleaned = sanitize_win_name(&out);
                if cleaned.trim().is_empty() || cleaned.trim() == "-" {
                    cur
                } else if *keep_ext && !mask.contains("%ext%") {
                    join_name_ext(&cleaned, ext)
                } else {
                    cleaned
                }
            }
            RenameAction::ExifInfo { mask, keep_ext, .. } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let fallback_dt = format!("{}-{}-{}", ctx.modified_year, ctx.modified_month, ctx.modified_day);
                let dt = if !ctx.exif_datetime.is_empty() { &ctx.exif_datetime } else { &fallback_dt };
                let model = if !ctx.exif_model.is_empty() { &ctx.exif_model } else { &ctx.dir_name };
                let out = mask
                    .replace("%datetimeoriginal%", dt)
                    .replace("%datetime%", dt)
                    .replace("%model%", model)
                    .replace("%name%", stem)
                    .replace("%ext%", &if ext.is_empty() { String::new() } else { format!(".{ext}") });
                let cleaned = sanitize_win_name(&out);
                if cleaned.trim().is_empty() {
                    cur
                } else if *keep_ext && !mask.contains("%ext%") {
                    join_name_ext(&cleaned, ext)
                } else {
                    cleaned
                }
            }
            RenameAction::EpubInfo { mask, keep_ext } => {
                let (stem, ext) = split_name_ext(&cur, ctx.is_dir);
                let author = if !ctx.epub_author.is_empty() { &ctx.epub_author } else { &ctx.dir_name };
                let title = if !ctx.epub_title.is_empty() { &ctx.epub_title } else { stem };
                let year = if !ctx.epub_year.is_empty() { &ctx.epub_year } else { &ctx.modified_year };
                let out = mask
                    .replace("%author%", author)
                    .replace("%title%", title)
                    .replace("%year%", year)
                    .replace("%name%", stem)
                    .replace("%ext%", &if ext.is_empty() { String::new() } else { format!(".{ext}") });
                let cleaned = sanitize_win_name(&out);
                if cleaned.trim().is_empty() || cleaned.trim() == "-" {
                    cur
                } else if *keep_ext && !mask.contains("%ext%") {
                    join_name_ext(&cleaned, ext)
                } else {
                    cleaned
                }
            }
        };
    }
    cur
}

fn anchor_regex(pat: &str, case_sensitive: bool, position: MatchPos) -> String {
    let prefix = if case_sensitive { "" } else { "(?i)" };
    match position {
        MatchPos::Anywhere => format!("{prefix}{pat}"),
        MatchPos::Beginning => format!("{prefix}^(?:{pat})"),
        MatchPos::End => format!("{prefix}(?:{pat})$"),
    }
}

fn wildcard_to_regex(pat: &str, case_sensitive: bool, position: MatchPos) -> String {
    let mut rx = String::with_capacity(pat.len() * 2);
    for ch in pat.chars() {
        match ch {
            '*' => rx.push_str(".*"),
            '?' => rx.push('.'),
            other => rx.push_str(&regex::escape(&other.to_string())),
        }
    }
    anchor_regex(&rx, case_sensitive, position)
}

fn generate_random_name(
    seed: usize,
    len: usize,
    digits_only: bool,
    method: RandomMethod,
    use_digits: bool,
    use_lower: bool,
    use_upper: bool,
    other_chars: &str,
    exclude_lookalikes: bool,
) -> String {
    let mut x = (seed as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut next_u64 = || {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        x
    };
    match method {
        RandomMethod::Digits8 => format!("{:08}", (next_u64() >> 16) % 100_000_000),
        RandomMethod::TickCount => format!("{}", (next_u64() >> 8) % 1_000_000_000),
        RandomMethod::Guid => {
            let a = next_u64() as u32;
            let b = (next_u64() >> 16) as u16;
            let c = ((next_u64() >> 16) as u16 & 0x0FFF) | 0x4000;
            let d = ((next_u64() >> 16) as u16 & 0x3FFF) | 0x8000;
            let e = next_u64() & 0xFFFF_FFFF_FFFF;
            format!("{a:08x}-{b:04x}-{c:04x}-{d:04x}-{e:012x}")
        }
        RandomMethod::CharSet => {
            if digits_only {
                return simple_hash_rand(seed, len, true);
            }
            let mut pool = String::new();
            if use_digits { pool.push_str("0123456789"); }
            if use_lower { pool.push_str("abcdefghijklmnopqrstuvwxyz"); }
            if use_upper { pool.push_str("ABCDEFGHIJKLMNOPQRSTUVWXYZ"); }
            if !other_chars.is_empty() { pool.push_str(other_chars); }
            let chars: Vec<char> = pool
                .chars()
                .filter(|c| !exclude_lookalikes || !matches!(c, '0' | 'O' | 'o' | '1' | 'l' | 'I'))
                .collect();
            if chars.is_empty() {
                return simple_hash_rand(seed, len, false);
            }
            let mut out = String::with_capacity(len.max(1));
            for _ in 0..len.max(1) {
                let idx = ((next_u64() >> 33) as usize) % chars.len();
                out.push(chars[idx]);
            }
            out
        }
    }
}

/// Howard Hinnant civil-from-days conversion (UTC Unix epoch seconds -> Y, M, D, h, m, s).
fn epoch_to_ymdhms(epoch: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = epoch.div_euclid(86_400);
    let secs = epoch.rem_euclid(86_400) as u32;
    let h = secs / 3600;
    let mi = (secs % 3600) / 60;
    let s = secs % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d, h, mi, s)
}

/// Format an Ant Renamer style date/time mask (`'literal'`, `yyyy`, `yy`, `mm`, `m`, `dd`, `d`, `HH`, `hh`, `nn`, `ss`, `f`, `e`).
fn format_datetime_mask(mask: &str, y: i64, mo: u32, d: u32, h: u32, mi: u32, s: u32, stem: &str, ext: &str) -> String {
    let chars: Vec<char> = mask.chars().collect();
    let mut out = String::with_capacity(mask.len() + 16);
    let mut i = 0;
    let ext_dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    while i < chars.len() {
        if chars[i] == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                out.push(chars[i]);
                i += 1;
            }
            if i < chars.len() { i += 1; }
            continue;
        }
        let rem: String = chars[i..].iter().collect();
        if rem.starts_with("YYYY") || rem.starts_with("yyyy") {
            out.push_str(&format!("{y:04}"));
            i += 4;
        } else if rem.starts_with("YY") || rem.starts_with("yy") {
            out.push_str(&format!("{:02}", y.rem_euclid(100)));
            i += 2;
        } else if rem.starts_with("MM") || rem.starts_with("mm") {
            out.push_str(&format!("{mo:02}"));
            i += 2;
        } else if rem.starts_with("DD") || rem.starts_with("dd") {
            out.push_str(&format!("{d:02}"));
            i += 2;
        } else if rem.starts_with("HH") || rem.starts_with("hh") {
            out.push_str(&format!("{h:02}"));
            i += 2;
        } else if rem.starts_with("nn") || rem.starts_with("NN") {
            out.push_str(&format!("{mi:02}"));
            i += 2;
        } else if rem.starts_with("ss") || rem.starts_with("SS") {
            out.push_str(&format!("{s:02}"));
            i += 2;
        } else if rem.starts_with("%name%") {
            out.push_str(stem);
            i += 6;
        } else if rem.starts_with("%ext%") {
            out.push_str(&ext_dot);
            i += 5;
        } else if chars[i] == 'm' || chars[i] == 'M' {
            out.push_str(&format!("{mo}"));
            i += 1;
        } else if chars[i] == 'd' || chars[i] == 'D' {
            out.push_str(&format!("{d}"));
            i += 1;
        } else if chars[i] == 'f' {
            out.push_str(stem);
            i += 1;
        } else if chars[i] == 'e' {
            out.push_str(&ext_dot);
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Replace invalid Windows filename characters with `_`.
pub fn sanitize_win_name(s: &str) -> String {
    s.chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect()
}

/// Repair UTF-8 text that was mistakenly decoded as ISO-8859-1 (e.g. `CafÃ©` → `Café`).
pub fn repair_utf8_latin1(s: &str) -> String {
    let bytes: Vec<u8> = s.chars().filter_map(|c| {
        let code = c as u32;
        if code <= 0xFF { Some(code as u8) } else { None }
    }).collect();
    if bytes.len() == s.chars().count() {
        if let Ok(fixed) = String::from_utf8(bytes) {
            return fixed;
        }
    }
    s.to_string()
}

/// Strip common Latin diacritics (e.g. `é` → `e`, `ü` → `u`).
pub fn strip_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'A',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'È' | 'É' | 'Ê' | 'Ë' => 'E',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'O',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
            'ñ' => 'n', 'Ñ' => 'N',
            'ç' => 'c', 'Ç' => 'C',
            other => other,
        })
        .collect()
}

fn replace_literal(s: &str, find: &str, rep: &str, case_sensitive: bool, all: bool) -> String {
    if case_sensitive {
        if all { s.replace(find, rep) } else { s.replacen(find, rep, 1) }
    } else {
        let low_s = s.to_lowercase();
        let low_f = find.to_lowercase();
        if low_f.is_empty() {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        let mut done = false;
        while i < s.len() {
            if !done && low_s[i..].starts_with(&low_f) {
                out.push_str(rep);
                i += low_f.len().max(1);
                if !all { done = true; }
            } else if let Some(ch) = s[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        out
    }
}

/// Returns `(conflicts, warnings)` counts for proposed `(parent_dir, new_name)` targets.
pub fn check_conflicts(targets: &[(PathBuf, String)]) -> (Vec<Option<String>>, usize, usize) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut errs: Vec<Option<String>> = vec![None; targets.len()];
    let mut conflicts = 0usize;
    let mut warnings = 0usize;
    for (i, (dir, name)) in targets.iter().enumerate() {
        let full = dir.join(name);
        if full.to_string_lossy().len() > 260 {
            warnings += 1;
        }
        if let Err(e) = crate::rename::validate(name) {
            errs[i] = Some(e.to_string());
            conflicts += 1;
            continue;
        }
        let key = full.to_string_lossy().to_lowercase();
        if let Some(&prev) = seen.get(&key) {
            errs[i] = Some("Duplicate target name".into());
            if errs[prev].is_none() {
                errs[prev] = Some("Duplicate target name".into());
                conflicts += 1;
            }
            conflicts += 1;
        } else {
            seen.insert(key, i);
        }
    }
    (errs, conflicts, warnings)
}

/// Apply Windows extended-length prefix (`\\?\`) for paths longer than 240 chars.
pub fn long_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.len() > 240 && !s.starts_with(r"\\?\") {
        PathBuf::from(format!(r"\\?\{s}"))
    } else {
        p.to_path_buf()
    }
}

/// Meta-variable catalog for the Rename Master-style Insert Helper Picker.
pub const META_VARS: [(&str, &str, &str); 12] = [
    ("<Name>", "Core", "Original filename without extension"),
    ("<Ext>", "Core", "Original file extension"),
    ("<Inc Nr:1>", "Counters", "Sequential number starting at 1"),
    ("<Inc Nr:001>", "Counters", "3-digit zero-padded number (001, 002...)"),
    ("<DirName>", "Core", "Parent folder name"),
    ("<Size>", "Core", "File size in bytes"),
    ("<Year>", "Date", "Last modified year (YYYY)"),
    ("<Month>", "Date", "Last modified month (MM)"),
    ("<Day>", "Date", "Last modified day (DD)"),
    ("<Temp>", "Special", "Holding variable from Capture <Temp> step"),
    ("<Env:USERNAME>", "Env", "Windows environment variable"),
    ("<Rand:8>", "Special", "Deterministic 8-char random token"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumber_letters_and_numbers() {
        let step = ActionStep {
            enabled: true,
            action: RenameAction::Renumber {
                prefix: "image ".into(),
                suffix: String::new(),
                num_type: NumberType::Numbers,
                start: 1,
                step: 1,
                pad: 3,
                replace_whole: true,
                sep_folders: false,
                sep_filetypes: false,
            },
        };
        let mut ctx = TagContext { index: 0, ..Default::default() };
        assert_eq!(apply_pipeline("IMG_1094.jpg", &[step.clone()], &mut ctx), "image 001.jpg");
        ctx.index = 3;
        assert_eq!(apply_pipeline("IMG_8756.jpg", &[step], &mut ctx), "image 004.jpg");

        let alpha = ActionStep {
            enabled: true,
            action: RenameAction::Renumber {
                prefix: "p_".into(),
                suffix: String::new(),
                num_type: NumberType::LettersUpper,
                start: 1,
                step: 1,
                pad: 1,
                replace_whole: true,
                sep_folders: false,
                sep_filetypes: false,
            },
        };
        ctx.index = 0;
        assert_eq!(apply_pipeline("x.png", &[alpha.clone()], &mut ctx), "p_A.png");
        ctx.index = 26;
        assert_eq!(apply_pipeline("x.png", &[alpha], &mut ctx), "p_AA.png");
    }

    #[test]
    fn chains_temp_swap_case_and_unicode() {
        let steps = vec![
            ActionStep { enabled: true, action: RenameAction::CaptureTemp { start: 0, count: 2, backwards: false } },
            ActionStep { enabled: true, action: RenameAction::Add { text: "_<Temp>".into(), index: 0, backwards: true, target: TargetPart::Name } },
            ActionStep { enabled: true, action: RenameAction::ChangeCase { mode: CaseMode::Title, target: TargetPart::Name } },
        ];
        let mut ctx = TagContext::default();
        assert_eq!(apply_pipeline("猫さん.png", &steps, &mut ctx), "猫さん_猫さ.png");
    }

    #[test]
    fn detects_duplicate_and_invalid_conflicts() {
        let dir = PathBuf::from("C:\\tmp");
        let (errs, conflicts, _) = check_conflicts(&[
            (dir.clone(), "same.txt".into()),
            (dir.clone(), "SAME.TXT".into()),
            (dir, "bad/name.txt".into()),
        ]);
        assert!(errs[0].is_some());
        assert!(errs[1].is_some());
        assert!(errs[2].is_some());
        assert_eq!(conflicts, 3);
    }

    #[test]
    fn mojibake_accents_and_new_actions_work() {
        assert_eq!(repair_utf8_latin1("Caf\u{00c3}\u{00a9}"), "Café");
        assert_eq!(strip_accents("Café über"), "Cafe uber");
        let mut ctx = TagContext::default();
        ctx.modified_year = "2026".into();
        ctx.modified_month = "12".into();
        ctx.modified_day = "23".into();
        let dt = ActionStep {
            enabled: true,
            action: RenameAction::DateTime { mask: "yyyy-mm-dd".into(), use_created: false, offset_secs: 0, replace_whole: false },
        };
        assert_eq!(apply_pipeline("pic.jpg", &[dt], &mut ctx), "2026-12-23_pic.jpg");
    }

    #[test]
    fn wildcard_anchor_delete_mode_and_random_methods_work() {
        let mut ctx = TagContext { index: 0, ..Default::default() };
        let rep = ActionStep {
            enabled: true,
            action: RenameAction::Replace {
                find: "IMG_*".into(),
                replace: "PHOTO".into(),
                case_sensitive: false,
                regex: false,
                all: true,
                target: TargetPart::Name,
                wildcards: true,
                position: MatchPos::Beginning,
            },
        };
        assert_eq!(apply_pipeline("img_1234.jpg", &[rep], &mut ctx), "PHOTO.jpg");

        let del = ActionStep {
            enabled: true,
            action: RenameAction::Remove {
                start: 0,
                count: 3,
                backwards: false,
                crop: false,
                target: TargetPart::Name,
                mode: DeleteMode::AfterString,
                anchor: "-".into(),
            },
        };
        assert_eq!(apply_pipeline("doc-ABCend.txt", &[del], &mut ctx), "doc-end.txt");

        let lr = ActionStep {
            enabled: true,
            action: RenameAction::ListReplace {
                pairs: vec![(" ".into(), "_".into())],
                case_sensitive: false,
                target: TargetPart::Name,
                repair_utf8: true,
            },
        };
        assert_eq!(apply_pipeline("Caf\u{00c3}\u{00a9} 1.txt", &[lr], &mut ctx), "Café_1.txt");

        let rn = ActionStep {
            enabled: true,
            action: RenameAction::Random {
                length: 8,
                digits_only: false,
                keep_ext: true,
                method: RandomMethod::Guid,
                use_digits: true,
                use_lower: true,
                use_upper: false,
                other_chars: String::new(),
                exclude_lookalikes: false,
                prefix: "id_".into(),
                suffix: String::new(),
            },
        };
        let out = apply_pipeline("a.txt", &[rn], &mut ctx);
        assert!(out.starts_with("id_") && out.ends_with(".txt") && out.len() == 3 + 36 + 4);
    }

    #[test]
    fn opf_metadata_parser_extracts_title_author_year() {
        let xml = r#"<metadata><dc:title>Dune</dc:title><dc:creator id="c1">Frank Herbert</dc:creator><dc:date>1965-08-01</dc:date></metadata>"#;
        assert_eq!(
            parse_opf_metadata(xml),
            Some(("Dune".into(), "Frank Herbert".into(), "1965".into()))
        );
    }
}
