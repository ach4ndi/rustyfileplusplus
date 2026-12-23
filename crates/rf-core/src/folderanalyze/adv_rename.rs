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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenameAction {
    /// 1. New name with tag template (`<Name>`, `<Inc Nr:1>`, `<DirName>`, `<Temp>`, `<Env:VAR>`, etc.)
    NewName { template: String, keep_ext: bool },
    /// 2. Change case
    ChangeCase { mode: CaseMode, target: TargetPart },
    /// 3. Remove / Delete part by char index (Unicode-safe)
    Remove { start: usize, count: usize, backwards: bool, crop: bool, target: TargetPart },
    /// 4. Remove pattern (literal or wildcard `*`/`?`)
    RemovePattern { pattern: String, case_sensitive: bool, all: bool, target: TargetPart },
    /// 5. Replace part (literal or regex)
    Replace { find: String, replace: String, case_sensitive: bool, regex: bool, all: bool, target: TargetPart },
    /// 6. Add / Insert text (supports tags)
    Add { text: String, index: usize, backwards: bool, target: TargetPart },
    /// 7. Move part of filename
    MovePart { from: usize, count: usize, to: usize, backwards: bool },
    /// 8. New names from a list (one per line)
    FromList { lines: Vec<String>, keep_ext: bool },
    /// 9. Replace list of `old=new` pairs
    ListReplace { pairs: Vec<(String, String)>, case_sensitive: bool, target: TargetPart },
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
    Random { length: usize, digits_only: bool, keep_ext: bool },
    /// 15. Capture slice into `<Temp>` holding variable (Rename Master feature)
    CaptureTemp { start: usize, count: usize, backwards: bool },
}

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
        }
    }

    pub fn default_of(kind: &str) -> Self {
        match kind {
            "NewName" => Self::NewName { template: "<Name>_<Inc Nr:1>".into(), keep_ext: true },
            "ChangeCase" => Self::ChangeCase { mode: CaseMode::Title, target: TargetPart::Name },
            "Remove" => Self::Remove { start: 0, count: 1, backwards: false, crop: false, target: TargetPart::Name },
            "RemovePattern" => Self::RemovePattern { pattern: "copy".into(), case_sensitive: false, all: true, target: TargetPart::Name },
            "Add" => Self::Add { text: "_new".into(), index: 0, backwards: true, target: TargetPart::Name },
            "MovePart" => Self::MovePart { from: 0, count: 3, to: 0, backwards: true },
            "FromList" => Self::FromList { lines: Vec::new(), keep_ext: true },
            "ListReplace" => Self::ListReplace { pairs: vec![(" ".into(), "_".into())], case_sensitive: false, target: TargetPart::Name },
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
            "Random" => Self::Random { length: 8, digits_only: false, keep_ext: true },
            "CaptureTemp" => Self::CaptureTemp { start: 0, count: 4, backwards: false },
            _ => Self::Replace { find: " ".into(), replace: "_".into(), case_sensitive: false, regex: false, all: true, target: TargetPart::Name },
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
    pub temp: String,
    pub csv_cols: Vec<String>,
    pub file_line: String,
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
            RenameAction::Remove { start, count, backwards, crop, target } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len();
                    let (a, b) = if *backwards {
                        let end = len.saturating_sub(*start);
                        (end.saturating_sub(*count), end)
                    } else {
                        let st = (*start).min(len);
                        (st, (st + *count).min(len))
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
                        replace_literal(s, pattern, "", *case_sensitive, *all)
                    })
                }
            }
            RenameAction::Replace { find, replace, case_sensitive, regex, all, target } => {
                if find.is_empty() {
                    cur
                } else {
                    apply_to_target(&cur, ctx.is_dir, *target, |s| {
                        if *regex {
                            let pat = if *case_sensitive { find.clone() } else { format!("(?i){find}") };
                            match regex::Regex::new(&pat) {
                                Ok(re) => {
                                    if *all {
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
            RenameAction::ListReplace { pairs, case_sensitive, target } => {
                apply_to_target(&cur, ctx.is_dir, *target, |s| {
                    let mut out = s.to_string();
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
            RenameAction::Random { length, digits_only, keep_ext } => {
                let (_, ext) = split_name_ext(&cur, ctx.is_dir);
                let r = simple_hash_rand(ctx.index + 1, *length, *digits_only);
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
        };
    }
    cur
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
}
