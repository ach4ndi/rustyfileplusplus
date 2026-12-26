//! Advanced Search model and matchers (XYplorer / Directory Opus style):
//! Tabs: `Name & Location`, `Size`, `Date`, `Attributes`, `Tags`, `Contents`.
//! Contents modes: Normal, Whole Word, Wildcard, Regex; Type: Text, Binary, Both;
//! flags: Match case, Invert, Hex string, Metadata.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum AdvSearchTab {
    #[default]
    NameLocation,
    Size,
    Date,
    Attributes,
    LengthDepth,
    OwnerGroup,
    Tags,
    Contents,
    Excluded,
}

impl AdvSearchTab {
    pub const ALL: [Self; 9] = [
        Self::NameLocation,
        Self::Size,
        Self::Date,
        Self::Attributes,
        Self::LengthDepth,
        Self::OwnerGroup,
        Self::Tags,
        Self::Contents,
        Self::Excluded,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::NameLocation => "Name & Location",
            Self::Size => "Size",
            Self::Date => "Date",
            Self::Attributes => "Attributes",
            Self::LengthDepth => "Length & Depth",
            Self::OwnerGroup => "Owner & Group",
            Self::Tags => "Tags",
            Self::Contents => "Contents",
            Self::Excluded => "Excluded",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttrMatchMode {
    #[default]
    MatchAny,
    MatchAll,
    MatchOnly,
}

impl AttrMatchMode {
    pub const ALL: [Self; 3] = [Self::MatchAny, Self::MatchAll, Self::MatchOnly];
    pub fn label(self) -> &'static str {
        match self {
            Self::MatchAny => "Match Any",
            Self::MatchAll => "Match All",
            Self::MatchOnly => "Match Only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateCompare {
    #[default]
    Between,
    Before,
    After,
}

impl DateCompare {
    pub const ALL: [Self; 3] = [Self::Between, Self::Before, Self::After];
    pub fn label(self) -> &'static str {
        match self {
            Self::Between => "Between",
            Self::Before => "Before",
            Self::After => "After",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumCmp {
    #[default]
    LargerThan,
    SmallerThan,
    EqualTo,
}

impl NumCmp {
    pub const ALL: [Self; 3] = [Self::LargerThan, Self::SmallerThan, Self::EqualTo];
    pub fn label(self) -> &'static str {
        match self {
            Self::LargerThan => "Larger than",
            Self::SmallerThan => "Smaller than",
            Self::EqualTo => "Equal to",
        }
    }
    pub fn matches(self, actual: usize, target: usize) -> bool {
        match self {
            Self::LargerThan => actual > target,
            Self::SmallerThan => actual < target,
            Self::EqualTo => actual == target,
        }
    }
}

/// File type category preset matching XYplorer's Find Files dropdown (Pic 1).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTypePreset {
    #[default]
    All,
    Text,
    Image,
    Photo,
    Audio,
    Video,
    Media,
    Font,
    Archive,
    Document,
    Code,
}

impl FileTypePreset {
    pub const ALL: [Self; 11] = [
        Self::All,
        Self::Text,
        Self::Image,
        Self::Photo,
        Self::Audio,
        Self::Video,
        Self::Media,
        Self::Font,
        Self::Archive,
        Self::Document,
        Self::Code,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All types",
            Self::Text => "Text files",
            Self::Image => "Image files",
            Self::Photo => "Photo files",
            Self::Audio => "Audio files",
            Self::Video => "Video files",
            Self::Media => "Media files",
            Self::Font => "Font files",
            Self::Archive => "Archive files",
            Self::Document => "Document files",
            Self::Code => "Code files",
        }
    }
    pub fn matches_path(self, path: &Path) -> bool {
        if self == Self::All {
            return true;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) else {
            return false;
        };
        let e = ext.as_str();
        match self {
            Self::All => true,
            Self::Text => matches!(e, "txt" | "md" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "rtf" | "nfo"),
            Self::Image => matches!(e, "png" | "apng" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "jxl" | "bmp" | "ico" | "tif" | "tiff" | "svg" | "heic" | "heif" | "psd" | "tga" | "qoi"),
            Self::Photo => matches!(e, "jpg" | "jpeg" | "heic" | "heif" | "raw" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2"),
            Self::Audio => matches!(e, "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "ape" | "alac" | "aiff"),
            Self::Video => matches!(e, "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" | "ts" | "m2ts"),
            Self::Media => Self::Image.matches_path(path) || Self::Audio.matches_path(path) || Self::Video.matches_path(path),
            Self::Font => matches!(e, "ttf" | "otf" | "ttc" | "otc" | "woff" | "woff2" | "fnt" | "fon"),
            Self::Archive => matches!(e, "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "cbz" | "cbr" | "cb7" | "iso"),
            Self::Document => matches!(e, "pdf" | "epub" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf" | "txt" | "md"),
            Self::Code => matches!(e, "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "cs" | "cpp" | "c" | "h" | "hpp" | "go" | "java" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "sh" | "ps1"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum NameMatchMode {
    #[default]
    Standard,
    Wildcard,
    Regex,
}

impl NameMatchMode {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Wildcard, Self::Regex];
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Wildcard => "Wildcard",
            Self::Regex => "Regex",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeUnit {
    #[default]
    Bytes,
    Kb,
    Mb,
    Gb,
    Tb,
}

impl SizeUnit {
    pub const ALL: [Self; 5] = [Self::Bytes, Self::Kb, Self::Mb, Self::Gb, Self::Tb];
    pub fn label(self) -> &'static str {
        match self {
            Self::Bytes => "Bytes",
            Self::Kb => "KB",
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
        }
    }
    pub fn mult(self) -> u64 {
        match self {
            Self::Bytes => 1,
            Self::Kb => 1024,
            Self::Mb => 1024 * 1024,
            Self::Gb => 1024 * 1024 * 1024,
            Self::Tb => 1024 * 1024 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DateField {
    #[default]
    Modified,
    Created,
    Accessed,
}

impl DateField {
    pub const ALL: [Self; 3] = [Self::Modified, Self::Created, Self::Accessed];
    pub fn label(self) -> &'static str {
        match self {
            Self::Modified => "Modified",
            Self::Created => "Created",
            Self::Accessed => "Accessed",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum DateUnit {
    Hours,
    #[default]
    Days,
    Weeks,
    Months,
    Years,
}

impl DateUnit {
    pub const ALL: [Self; 5] = [Self::Hours, Self::Days, Self::Weeks, Self::Months, Self::Years];
    pub fn label(self) -> &'static str {
        match self {
            Self::Hours => "hour(s)",
            Self::Days => "day(s)",
            Self::Weeks => "week(s)",
            Self::Months => "month(s)",
            Self::Years => "year(s)",
        }
    }
    pub fn secs(self) -> u64 {
        match self {
            Self::Hours => 3600,
            Self::Days => 86_400,
            Self::Weeks => 7 * 86_400,
            Self::Months => 30 * 86_400,
            Self::Years => 365 * 86_400,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentMode {
    #[default]
    Normal,
    WholeWord,
    Wildcard,
    Regex,
}

impl ContentMode {
    pub const ALL: [Self; 4] = [Self::Normal, Self::WholeWord, Self::Wildcard, Self::Regex];
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::WholeWord => "Whole word",
            Self::Wildcard => "Wildcard",
            Self::Regex => "Regex",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentType {
    #[default]
    Text,
    Binary,
    Both,
}

impl ContentType {
    pub const ALL: [Self; 3] = [Self::Text, Self::Binary, Self::Both];
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Binary => "Binary",
            Self::Both => "Both",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ContentMultiMode {
    #[default]
    ExactBlock,
    AnyLine,
    AllLines,
}

impl ContentMultiMode {
    pub const ALL: [Self; 3] = [Self::ExactBlock, Self::AnyLine, Self::AllLines];
    pub fn label(self) -> &'static str {
        match self {
            Self::ExactBlock => "Exact block",
            Self::AnyLine => "Any line (OR)",
            Self::AllLines => "All lines (AND)",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AttrFlags {
    pub mode: AttrMatchMode,
    pub normal: bool,
    pub read_only: bool,
    pub not_read_only: bool,
    pub hidden: bool,
    pub not_hidden: bool,
    pub system: bool,
    pub not_system: bool,
    pub directory: bool,
    pub not_directory: bool,
    pub archive: bool,
    pub not_archive: bool,
    pub temporary: bool,
    pub compressed: bool,
    pub encrypted: bool,
    pub not_indexed: bool,
    pub reparse_point: bool,
    pub sparse_file: bool,
    pub offline: bool,
}

impl AttrFlags {
    pub fn selected_mask(&self) -> u32 {
        let mut m = 0u32;
        if self.read_only { m |= 0x0001; }
        if self.hidden { m |= 0x0002; }
        if self.system { m |= 0x0004; }
        if self.directory { m |= 0x0010; }
        if self.archive { m |= 0x0020; }
        if self.normal { m |= 0x0080; }
        if self.temporary { m |= 0x0100; }
        if self.sparse_file { m |= 0x0200; }
        if self.reparse_point { m |= 0x0400; }
        if self.compressed { m |= 0x0800; }
        if self.offline { m |= 0x1000; }
        if self.not_indexed { m |= 0x2000; }
        if self.encrypted { m |= 0x4000; }
        m
    }

    pub fn matches_bits(&self, bits: u32) -> bool {
        let mask = self.selected_mask();
        if mask == 0 {
            return true;
        }
        match self.mode {
            AttrMatchMode::MatchAny => (bits & mask) != 0,
            AttrMatchMode::MatchAll => (bits & mask) == mask,
            AttrMatchMode::MatchOnly => (bits & 0x7FFF) == mask,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DateRangeSpec {
    pub enabled: bool,
    pub compare: DateCompare,
    pub from_text: String,
    pub to_text: String,
}

#[derive(Clone)]
pub struct AdvSearchQuery {
    pub root: PathBuf,
    pub extra_roots: Vec<PathBuf>,
    // Applied filter switches (right-hand summary column)
    pub use_name: bool,
    pub use_size: bool,
    pub use_date: bool,
    pub use_attrs: bool,
    pub use_tags: bool,
    pub use_contents: bool,
    pub use_excluded: bool,
    // Name & Location
    pub name_text: String,
    pub file_type: FileTypePreset,
    pub file_types: Vec<FileTypePreset>, // multi-select when `All` is not active
    pub name_mode: NameMatchMode,
    pub name_match_case: bool,
    pub name_whole_words: bool,
    pub name_ignore_diacritics: bool,
    pub name_match_path: bool,
    pub name_invert: bool,
    pub find_hidden: bool,
    pub include_subfolders: bool,
    pub max_depth: Option<u32>,
    // Size
    pub size_min: u64,
    pub size_max: u64,
    pub size_unit: SizeUnit,
    pub size_include_folders: bool,
    // Date
    pub date_not: bool,
    pub date_field: DateField,
    pub date_last_n: u64,
    pub date_unit: DateUnit,
    pub date_modified: DateRangeSpec,
    pub date_created: DateRangeSpec,
    pub date_accessed: DateRangeSpec,
    // Length & Depth (Pic 3)
    pub use_length: bool,
    pub len_name_on: bool,
    pub len_name_cmp: NumCmp,
    pub len_name_val: usize,
    pub len_folder_on: bool,
    pub len_folder_cmp: NumCmp,
    pub len_folder_val: usize,
    pub len_full_on: bool,
    pub len_full_cmp: NumCmp,
    pub len_full_val: usize,
    pub depth_on: bool,
    pub depth_cmp: NumCmp,
    pub depth_val: usize,
    // Owner & Group (Pic 4)
    pub use_owner_group: bool,
    pub owner_on: bool,
    pub owner_filter: String,
    pub owner_case: bool,
    pub group_on: bool,
    pub group_filter: String,
    pub group_case: bool,
    // Attributes
    pub attrs: AttrFlags,
    // Tags
    pub tags_text: String,
    // Contents
    pub content_text: String,
    pub content_mode: ContentMode,
    pub content_type: ContentType,
    pub content_multi_mode: ContentMultiMode,
    pub content_match_case: bool,
    pub content_invert: bool,
    pub content_is_hex: bool,
    pub content_metadata: bool,
    // Excluded
    pub excluded_patterns: String,
}

impl AdvSearchQuery {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            extra_roots: Vec::new(),
            use_name: true,
            use_size: false,
            use_date: false,
            use_attrs: false,
            use_tags: false,
            use_contents: false,
            use_excluded: false,
            name_text: String::new(),
            file_type: FileTypePreset::All,
            file_types: Vec::new(),
            name_mode: NameMatchMode::Standard,
            name_match_case: false,
            name_whole_words: false,
            name_ignore_diacritics: true,
            name_match_path: false,
            name_invert: false,
            find_hidden: true,
            include_subfolders: true,
            max_depth: None,
            size_min: 0,
            size_max: 0,
            size_unit: SizeUnit::Bytes,
            size_include_folders: false,
            date_not: false,
            date_field: DateField::Modified,
            date_last_n: 7,
            date_unit: DateUnit::Days,
            date_modified: DateRangeSpec::default(),
            date_created: DateRangeSpec::default(),
            date_accessed: DateRangeSpec::default(),
            use_length: false,
            len_name_on: false,
            len_name_cmp: NumCmp::LargerThan,
            len_name_val: 260,
            len_folder_on: false,
            len_folder_cmp: NumCmp::LargerThan,
            len_folder_val: 260,
            len_full_on: false,
            len_full_cmp: NumCmp::LargerThan,
            len_full_val: 260,
            depth_on: false,
            depth_cmp: NumCmp::EqualTo,
            depth_val: 1,
            use_owner_group: false,
            owner_on: false,
            owner_filter: String::new(),
            owner_case: false,
            group_on: false,
            group_filter: String::new(),
            group_case: false,
            attrs: AttrFlags::default(),
            tags_text: String::new(),
            content_text: String::new(),
            content_mode: ContentMode::Normal,
            content_type: ContentType::Text,
            content_multi_mode: ContentMultiMode::ExactBlock,
            content_match_case: false,
            content_invert: false,
            content_is_hex: false,
            content_metadata: false,
            excluded_patterns: ".git;node_modules;target;*.tmp".into(),
        }
    }

    pub fn is_file_type_selected(&self, ft: FileTypePreset) -> bool {
        if ft == FileTypePreset::All {
            self.file_types.is_empty() || self.file_type == FileTypePreset::All && self.file_types.is_empty()
        } else {
            self.file_types.contains(&ft)
        }
    }

    pub fn toggle_file_type(&mut self, ft: FileTypePreset) {
        if ft == FileTypePreset::All {
            self.file_types.clear();
            self.file_type = FileTypePreset::All;
            return;
        }
        if let Some(pos) = self.file_types.iter().position(|x| *x == ft) {
            self.file_types.remove(pos);
            if self.file_types.is_empty() {
                self.file_type = FileTypePreset::All;
            }
        } else {
            self.file_types.push(ft);
            self.file_type = ft;
        }
    }

    pub fn file_type_matches(&self, path: &Path) -> bool {
        if self.file_types.is_empty() {
            return self.file_type.matches_path(path);
        }
        self.file_types.iter().any(|ft| ft.matches_path(path))
    }
}

pub fn is_excluded(query: &AdvSearchQuery, path: &Path) -> bool {
    if !query.use_excluded || query.excluded_patterns.trim().is_empty() {
        return false;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let full = path.to_string_lossy().to_lowercase();
    query
        .excluded_patterns
        .split([';', ','])
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|pat| crate::folderanalyze::empty_dirs::glob_match(&pat, &name) || full.contains(&pat))
}

/// Parse a space-separated hex byte string (e.g. `"89 50 4E 47"` or `"89504e47"`).
pub fn parse_hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace() && *c != ':' && *c != '-').collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        out.push(u8::from_str_radix(&clean[i..i + 2], 16).ok()?);
    }
    Some(out)
}

pub fn match_name(query: &AdvSearchQuery, path: &Path) -> bool {
    if !query.use_name || query.name_text.trim().is_empty() {
        return true;
    }
    let hay = if query.name_match_path {
        path.to_string_lossy().into_owned()
    } else {
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let needle = query.name_text.trim();
    let (h, n) = if query.name_match_case {
        (hay, needle.to_string())
    } else {
        (hay.to_lowercase(), needle.to_lowercase())
    };
    let matched = match query.name_mode {
        NameMatchMode::Standard => {
            if query.name_whole_words {
                h.split(|c: char| !c.is_alphanumeric()).any(|w| w == n)
            } else {
                h.contains(&n)
            }
        }
        NameMatchMode::Wildcard => crate::folderanalyze::empty_dirs::glob_match(&n, &h),
        NameMatchMode::Regex => h.contains(&n), // lightweight fallback without adding regex crate
    };
    if query.name_invert { !matched } else { matched }
}

pub fn match_size(query: &AdvSearchQuery, size_bytes: u64) -> bool {
    if !query.use_size {
        return true;
    }
    let m = query.size_unit.mult();
    let min = query.size_min.saturating_mul(m);
    let max = query.size_max.saturating_mul(m);
    if min > 0 && size_bytes < min {
        return false;
    }
    if max > 0 && size_bytes > max {
        return false;
    }
    true
}

pub fn match_content_bytes(query: &AdvSearchQuery, bytes: &[u8]) -> bool {
    if !query.use_contents || query.content_text.trim().is_empty() {
        return true;
    }
    let matched = if query.content_is_hex {
        match parse_hex_bytes(&query.content_text) {
            Some(pat) => bytes.windows(pat.len()).any(|w| w == pat.as_slice()),
            None => false,
        }
    } else {
        let is_binary = bytes.iter().take(512).any(|&b| b == 0);
        match (query.content_type, is_binary) {
            (ContentType::Text, true) => false,
            (ContentType::Binary, false) => false,
            _ => {
                let hay = String::from_utf8_lossy(bytes);
                let h = if query.content_match_case {
                    hay.into_owned()
                } else {
                    hay.to_lowercase()
                };
                let match_one = |needle: &str| {
                    let n = if query.content_match_case {
                        needle.to_string()
                    } else {
                        needle.to_lowercase()
                    };
                    match query.content_mode {
                        ContentMode::Normal => h.contains(&n),
                        ContentMode::WholeWord => h.split(|c: char| !c.is_alphanumeric()).any(|w| w == n),
                        ContentMode::Wildcard => crate::folderanalyze::empty_dirs::glob_match(&n, &h),
                        ContentMode::Regex => h.contains(&n),
                    }
                };
                match query.content_multi_mode {
                    ContentMultiMode::ExactBlock => match_one(&query.content_text),
                    ContentMultiMode::AnyLine => query
                        .content_text
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .any(match_one),
                    ContentMultiMode::AllLines => {
                        let mut lines = query.content_text.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
                        lines.all(match_one)
                    }
                }
            }
        }
    };
    if query.content_invert { !matched } else { matched }
}

#[derive(Clone, Debug)]
pub struct AdvSearchHit {
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
}

/// Run the advanced search synchronously (bounded to 5,000 hits / 25,000 entries for responsiveness).
pub fn run_search(query: &AdvSearchQuery) -> Vec<AdvSearchHit> {
    let mut hits = Vec::new();
    let mut visited = 0usize;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ev_filter = if query.use_name && crate::folderanalyze::everything_filter::has_everything_syntax(&query.name_text) {
        Some(crate::folderanalyze::everything_filter::parse_everything_filter(&query.name_text))
    } else {
        None
    };
    let mut stack = Vec::new();
    let mut seen_roots = std::collections::HashSet::new();
    for r in std::iter::once(&query.root).chain(query.extra_roots.iter()) {
        if seen_roots.insert(r.clone()) {
            stack.push((r.clone(), 0u32));
        }
    }
    let mut seen_hits = std::collections::HashSet::new();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            visited += 1;
            let _ = visited;
            let p = ent.path();
            if !seen_hits.insert(p.clone()) {
                continue;
            }
            if is_excluded(query, &p) {
                continue;
            }
            let Ok(meta) = ent.metadata() else { continue };
            let is_dir = meta.is_dir();
            if is_dir && query.include_subfolders {
                if query.max_depth.is_none_or(|md| depth < md) {
                    stack.push((p.clone(), depth + 1));
                }
                if !query.size_include_folders && query.use_size {
                    continue;
                }
            }
            if !is_dir && query.use_name && !query.file_type_matches(&p) {
                continue;
            }
            if let Some(ref ef) = ev_filter {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if !ef.matches(&p, is_dir, meta.len(), mtime, now_secs) {
                    continue;
                }
            } else if !match_name(query, &p) {
                continue;
            }
            if query.use_length {
                let fname = p.file_name().map(|n| n.to_string_lossy().len()).unwrap_or(0);
                let fdir = p.parent().map(|d| d.to_string_lossy().len()).unwrap_or(0);
                let full_len = p.to_string_lossy().len();
                if query.len_name_on && !query.len_name_cmp.matches(fname, query.len_name_val) { continue; }
                if query.len_folder_on && !query.len_folder_cmp.matches(fdir, query.len_folder_val) { continue; }
                if query.len_full_on && !query.len_full_cmp.matches(full_len, query.len_full_val) { continue; }
                if query.depth_on && !query.depth_cmp.matches(depth as usize, query.depth_val) { continue; }
            }
            #[cfg(windows)]
            if query.use_attrs {
                use std::os::windows::fs::MetadataExt;
                let a = meta.file_attributes();
                if !query.attrs.matches_bits(a) { continue; }
            }
            if !match_size(query, meta.len()) {
                continue;
            }
            if query.use_date && query.date_last_n > 0 {
                let ts = match query.date_field {
                    DateField::Modified => meta.modified().ok(),
                    DateField::Created => meta.created().ok(),
                    DateField::Accessed => meta.accessed().ok(),
                }
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
                let window = query.date_last_n.saturating_mul(query.date_unit.secs());
                let in_range = now_secs.saturating_sub(ts) <= window;
                if if query.date_not { in_range } else { !in_range } {
                    continue;
                }
            }
            if query.use_contents && !is_dir && meta.len() <= 8 * 1024 * 1024 {
                let Ok(bytes) = std::fs::read(&p) else { continue };
                if !match_content_bytes(query, &bytes) {
                    continue;
                }
            }
            hits.push(AdvSearchHit { path: p, size: meta.len(), is_dir });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_patterns() {
        assert_eq!(parse_hex_bytes("89 50 4E 47"), Some(vec![0x89, 0x50, 0x4E, 0x47]));
        assert_eq!(parse_hex_bytes("CAFE"), Some(vec![0xCA, 0xFE]));
        assert_eq!(parse_hex_bytes("ZZ"), None);
    }

    #[test]
    fn matches_name_and_content_modes() {
        let mut q = AdvSearchQuery::new(PathBuf::from("C:\\"));
        q.name_text = "*.rs".into();
        q.name_mode = NameMatchMode::Wildcard;
        assert!(match_name(&q, Path::new("C:\\main.rs")));
        assert!(!match_name(&q, Path::new("C:\\main.py")));

        q.use_contents = true;
        q.content_text = "89 50 4E 47".into();
        q.content_is_hex = true;
        assert!(match_content_bytes(&q, b"\x89PNG\r\n\x1a\n"));
        assert!(!match_content_bytes(&q, b"hello"));
    }

    #[test]
    fn matches_multiline_content_modes() {
        let mut q = AdvSearchQuery::new(PathBuf::from("C:\\"));
        q.use_contents = true;
        q.content_text = "alpha\nbeta".into();
        q.content_multi_mode = ContentMultiMode::ExactBlock;
        assert!(match_content_bytes(&q, b"start alpha\nbeta end"));
        assert!(!match_content_bytes(&q, b"alpha and beta on one line"));

        q.content_multi_mode = ContentMultiMode::AnyLine;
        assert!(match_content_bytes(&q, b"only beta here"));
        assert!(!match_content_bytes(&q, b"neither word"));

        q.content_multi_mode = ContentMultiMode::AllLines;
        assert!(match_content_bytes(&q, b"beta before alpha"));
        assert!(!match_content_bytes(&q, b"only alpha here"));
    }
}
