//! Portable Duplicate Search configuration (`<exe_dir>\config\duplicates.json`).
//! Covers General comparison options, Hashing algorithm, Music & Image Tags,
//! Protection warnings/extensions, and Hash Caching.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HashAlgo {
    Crc32,
    Adler32,
    Md5,
    #[default]
    Sha1,
    Sha256,
    Sha512,
    Blake3,
}

impl HashAlgo {
    pub const ALL: [HashAlgo; 7] = [
        HashAlgo::Crc32,
        HashAlgo::Adler32,
        HashAlgo::Md5,
        HashAlgo::Sha1,
        HashAlgo::Sha256,
        HashAlgo::Sha512,
        HashAlgo::Blake3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HashAlgo::Crc32 => "CRC32 (32-bit, fast)",
            HashAlgo::Adler32 => "ADLER32 (32-bit, fast)",
            HashAlgo::Md5 => "MD5 (128-bit)",
            HashAlgo::Sha1 => "SHA1 (160-bit)",
            HashAlgo::Sha256 => "SHA256 (256-bit)",
            HashAlgo::Sha512 => "SHA512 (512-bit)",
            HashAlgo::Blake3 => "BLAKE3 (256-bit, fastest strong)",
        }
    }
}

/// Deduplication method for image files. Default is `FileHash` (follows the main file hash method).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImageHashAlgo {
    #[default]
    FileHash,
    AHash,
    DHash,
    PHash,
    WHash,
    Pdq,
    ColorHash,
    Blockhash,
    TmkPdq,
    RadonPolar,
}

impl ImageHashAlgo {
    pub const ALL: [Self; 10] = [
        Self::FileHash,
        Self::AHash,
        Self::DHash,
        Self::PHash,
        Self::WHash,
        Self::Pdq,
        Self::ColorHash,
        Self::Blockhash,
        Self::TmkPdq,
        Self::RadonPolar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FileHash => "File Hash (default — follows main method)",
            Self::AHash => "aHash (Average Hash)",
            Self::DHash => "dHash (Difference Hash)",
            Self::PHash => "pHash (Perceptual DCT Hash)",
            Self::WHash => "wHash (Wavelet Haar Hash)",
            Self::Pdq => "PDQ (Meta 256-bit)",
            Self::ColorHash => "ColorHash / HSV Histogram (auxiliary)",
            Self::Blockhash => "Blockhash / Median-block Hash",
            Self::TmkPdq => "TMK / TMK+PDQ",
            Self::RadonPolar => "Radon / Polar / Log-polar Transform",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicTagOptions {
    pub title: bool,
    pub artist: bool,
    pub album: bool,
    pub track: bool,
    pub year: bool,
    pub genre: bool,
    pub duration_secs: bool,
    pub bitrate: bool,
    pub fail_on_empty: bool,
    pub always_extract: bool,
}

impl Default for MusicTagOptions {
    fn default() -> Self {
        Self {
            title: true,
            artist: true,
            album: false,
            track: false,
            year: false,
            genre: false,
            duration_secs: false,
            bitrate: false,
            fail_on_empty: true,
            always_extract: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageTagOptions {
    pub dimensions: bool,
    pub format: bool,
    pub aspect_ratio: bool,
    pub camera_model: bool,
    pub fail_on_empty: bool,
}

impl Default for ImageTagOptions {
    fn default() -> Self {
        Self {
            dimensions: true,
            format: true,
            aspect_ratio: false,
            camera_model: false,
            fail_on_empty: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProtectionOptions {
    pub warn_delete_any: bool,
    pub warn_all_marked: bool,
    pub warn_system_files: bool,
    pub warn_readonly_files: bool,
    pub warn_long_path_255: bool,
    pub warn_low_disk_space: bool,
    pub warn_protected_types: bool,
    pub protected_extensions: Vec<String>,
}

impl Default for ProtectionOptions {
    fn default() -> Self {
        Self {
            warn_delete_any: true,
            warn_all_marked: true,
            warn_system_files: true,
            warn_readonly_files: true,
            warn_long_path_255: false,
            warn_low_disk_space: true,
            warn_protected_types: true,
            protected_extensions: vec![
                ".ocx", ".vmem", ".ttf", ".vmsn", ".exe", ".scr", ".cur",
                ".msc", ".com", ".iso", ".drv", ".msi", ".cat",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheOptions {
    pub enabled: bool,
    pub max_entries: usize,
    pub min_file_kb: u64,
    pub persist_on_disk: bool,
}

impl Default for CacheOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: 4096,
            min_file_kb: 50,
            persist_on_disk: true,
        }
    }
}

/// Shared & algorithm-specific advanced options for non-`FileHash` image deduplication.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageDedupeAdvanced {
    // Shared
    pub similarity_pct: u32,
    pub max_distance_override: Option<u32>,
    pub check_rotations: bool,
    pub check_flip_h: bool,
    pub require_color_agreement: bool,
    pub min_image_px: u32,
    pub cache_hashes: bool,
    /// Keep rule: "resolution", "size", "newest", or "oldest".
    pub keep_rule: String,
    // aHash / dHash / pHash / wHash / Blockhash shared sizing
    pub hash_bits: u32, // 64 (8x8) or 256 (16x16)
    pub ahash_median: bool,
    pub gray_mode: String, // "bt601", "bt709", "avg"
    pub dhash_direction: String, // "horizontal", "vertical", "both"
    pub dhash_lanczos: bool,
    pub phash_exclude_dc: bool,
    pub whash_level: u32, // 1, 2, or 3
    // PDQ
    pub pdq_quality_min: u32, // 0..=100
    pub pdq_dihedral: bool,
    pub pdq_max_dist: u32, // default 31
    // ColorHash / HSV
    pub hsv_hue_bins: u32, // 6, 8, or 12
    pub hsv_sv_bins: u32, // 3 or 4
    pub hsv_metric: String, // "bhattacharyya", "chi_square", "cosine"
    pub hsv_primary: bool,
    // Blockhash
    pub blockhash_precise: bool,
    // TMK / TMK+PDQ
    pub tmk_fps: u32, // 1, 2, or 5
    pub tmk_threshold_pct: u32, // 70, 85, or 90
    // Radon / Polar / Log-polar
    pub radon_angles: u32, // 90, 180, or 360
    pub radon_radial_bins: u32, // 16, 32, or 64
    pub radon_fft_magnitude: bool,
}

impl Default for ImageDedupeAdvanced {
    fn default() -> Self {
        Self {
            similarity_pct: 90,
            max_distance_override: None,
            check_rotations: false,
            check_flip_h: false,
            require_color_agreement: false,
            min_image_px: 64,
            cache_hashes: true,
            keep_rule: "resolution".into(),
            hash_bits: 64,
            ahash_median: false,
            gray_mode: "bt601".into(),
            dhash_direction: "horizontal".into(),
            dhash_lanczos: false,
            phash_exclude_dc: true,
            whash_level: 2,
            pdq_quality_min: 50,
            pdq_dihedral: false,
            pdq_max_dist: 31,
            hsv_hue_bins: 8,
            hsv_sv_bins: 3,
            hsv_metric: "bhattacharyya".into(),
            hsv_primary: false,
            blockhash_precise: true,
            tmk_fps: 2,
            tmk_threshold_pct: 85,
            radon_angles: 180,
            radon_radial_bins: 32,
            radon_fft_magnitude: false,
        }
    }
}

impl ImageDedupeAdvanced {
    /// Convert similarity percentage (or manual override) into max Hamming distance for `algo`.
    pub fn effective_max_distance(&self, algo: ImageHashAlgo) -> u32 {
        if let Some(ov) = self.max_distance_override {
            return ov;
        }
        let pct = self.similarity_pct.clamp(50, 100);
        match algo {
            ImageHashAlgo::Pdq => {
                if pct == 90 {
                    self.pdq_max_dist
                } else {
                    ((256 * (100 - pct)) + 50) / 100
                }
            }
            ImageHashAlgo::FileHash => 0,
            _ => {
                let bits = if self.hash_bits == 256 { 256 } else { 64 };
                ((bits * (100 - pct)) + 50) / 100
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProcessAction {
    Move,
    Zip,
    #[default]
    Delete,
}

impl ProcessAction {
    pub const ALL: [Self; 3] = [Self::Move, Self::Zip, Self::Delete];

    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Move files to",
            Self::Zip => "Zip files to",
            Self::Delete => "Delete files",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LinkKind {
    #[default]
    Shortcut,
    HardLink,
    Symlink,
}

impl LinkKind {
    pub const ALL: [Self; 3] = [Self::Shortcut, Self::HardLink, Self::Symlink];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shortcut => "Shell shortcut (.lnk)",
            Self::HardLink => "Hard link (same volume)",
            Self::Symlink => "Symbolic link",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessingOptions {
    pub action: ProcessAction,
    pub move_dest: String,
    pub zip_dest: String,
    pub zip_delete_originals: bool,
    pub delete_empty_parents: bool,
    pub always_recycle_bin: bool,
    pub retain_folder_structure: bool,
    pub create_dest_folders: bool,
    pub rename_on_conflict: bool,
    pub replace_with_link: bool,
    pub link_kind: LinkKind,
    pub halt_on_first_error: bool,
    pub log_enabled: bool,
    pub log_path: String,
}

impl Default for ProcessingOptions {
    fn default() -> Self {
        Self {
            action: ProcessAction::Delete,
            move_dest: String::new(),
            zip_dest: String::new(),
            zip_delete_originals: false,
            delete_empty_parents: false,
            always_recycle_bin: true,
            retain_folder_structure: false,
            create_dest_folders: true,
            rename_on_conflict: true,
            replace_with_link: false,
            link_kind: LinkKind::Shortcut,
            halt_on_first_error: false,
            log_enabled: false,
            log_path: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BottomTab {
    #[default]
    Preview,
    Properties,
    Report,
}

impl BottomTab {
    pub const ALL: [Self; 3] = [Self::Preview, Self::Properties, Self::Report];

    pub fn label(self) -> &'static str {
        match self {
            Self::Preview => "File Preview",
            Self::Properties => "File Properties",
            Self::Report => "File Report",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct InspectorOptions {
    pub show_bottom_panel: bool,
    pub default_bottom_tab: BottomTab,
    pub bottom_panel_height: u32,
    pub preview_images: bool,
    pub preview_text: bool,
    pub preview_text_kb: u32,
    pub preview_open_in_image_viewer: bool,
    pub preview_show_dimensions: bool,
    pub auto_focus_first_result: bool,
    pub auto_compute_report: bool,
    pub delete_confirm_permanent: bool,
    pub default_smart_rule: String,
    pub use_suffix_hash: bool,
    pub parallel_threads: u32, // 0 = Auto (seek-penalty aware)
    pub prefix_kb: u32,
    pub read_buf_kb: u32,
    pub kept_lock_enabled: bool,
    pub transitive_clustering: bool,
    pub show_similarity_presets: bool,
    pub report_top_files_limit: usize,
    pub report_top_owners_limit: usize,
    pub report_resolve_owners: bool,
}

impl Default for InspectorOptions {
    fn default() -> Self {
        Self {
            show_bottom_panel: true,
            default_bottom_tab: BottomTab::Preview,
            bottom_panel_height: 240,
            preview_images: true,
            preview_text: true,
            preview_text_kb: 16,
            preview_open_in_image_viewer: true,
            preview_show_dimensions: true,
            auto_focus_first_result: true,
            auto_compute_report: false,
            delete_confirm_permanent: true,
            default_smart_rule: "keep_newest".into(),
            use_suffix_hash: true,
            parallel_threads: 0,
            prefix_kb: 64,
            read_buf_kb: 1024,
            kept_lock_enabled: true,
            transitive_clustering: true,
            show_similarity_presets: true,
            report_top_files_limit: 25,
            report_top_owners_limit: 10,
            report_resolve_owners: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ExcludeOptions {
    pub folders: Vec<String>,
    pub patterns: Vec<String>,
    pub extensions: Vec<String>,
    pub exclude_subfolders: bool,
    pub case_sensitive_patterns: bool,
    pub exclude_hidden: bool,
    pub exclude_system: bool,
    pub exclude_readonly: bool,
    pub exclude_empty_files: bool,
    pub exclude_symlinks: bool,
    pub exclude_protected_os_dirs: bool,
    /// Maximum file size in MB (0 = unlimited).
    pub max_file_size_mb: u64,
}

impl Default for ExcludeOptions {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            patterns: Vec::new(),
            extensions: Vec::new(),
            exclude_subfolders: true,
            case_sensitive_patterns: false,
            exclude_hidden: false,
            exclude_system: false,
            exclude_readonly: false,
            exclude_empty_files: true,
            exclude_symlinks: true,
            exclude_protected_os_dirs: false,
            max_file_size_mb: 0,
        }
    }
}

/// Simple wildcard matcher supporting `*` and `?`.
pub fn glob_match(pattern: &str, text: &str, case_sensitive: bool) -> bool {
    let (p_owned, t_owned);
    let (p, t) = if case_sensitive {
        (pattern, text)
    } else {
        p_owned = pattern.to_ascii_lowercase();
        t_owned = text.to_ascii_lowercase();
        (p_owned.as_str(), t_owned.as_str())
    };
    let pb: Vec<char> = p.chars().collect();
    let tb: Vec<char> = t.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut match_i) = (None, 0usize);
    while ti < tb.len() {
        if pi < pb.len() && (pb[pi] == '?' || pb[pi] == tb[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pb.len() && pb[pi] == '*' {
            star = Some(pi);
            match_i = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_i += 1;
            ti = match_i;
        } else {
            return false;
        }
    }
    while pi < pb.len() && pb[pi] == '*' {
        pi += 1;
    }
    pi == pb.len()
}

impl ExcludeOptions {
    pub fn total_rules(&self) -> usize {
        self.folders.len() + self.patterns.len() + self.extensions.len()
    }

    pub fn add_dev_preset(&mut self) {
        for pat in ["node_modules", ".git", "target", "dist", "bin", "obj", "__pycache__"] {
            if !self.patterns.iter().any(|p| p.eq_ignore_ascii_case(pat)) {
                self.patterns.push(pat.to_string());
            }
        }
    }

    pub fn add_temp_preset(&mut self) {
        for pat in ["*.tmp", "*.temp", "*.bak", "*.cache", "*.swp", "thumbs.db", "desktop.ini"] {
            if !self.patterns.iter().any(|p| p.eq_ignore_ascii_case(pat)) {
                self.patterns.push(pat.to_string());
            }
        }
    }

    pub fn apply_system_preset(&mut self) {
        self.exclude_hidden = true;
        self.exclude_system = true;
        self.exclude_protected_os_dirs = true;
    }

    pub fn is_excluded(
        &self,
        path: &Path,
        size: u64,
        is_hidden: bool,
        is_system: bool,
        is_readonly: bool,
        is_symlink: bool,
    ) -> bool {
        if self.exclude_empty_files && size == 0 {
            return true;
        }
        if self.max_file_size_mb > 0 && size > self.max_file_size_mb * 1024 * 1024 {
            return true;
        }
        if (self.exclude_hidden && is_hidden)
            || (self.exclude_system && is_system)
            || (self.exclude_readonly && is_readonly)
            || (self.exclude_symlinks && is_symlink)
        {
            return true;
        }
        let path_str = path.to_string_lossy();
        let lower_path = path_str.to_ascii_lowercase();
        if self.exclude_protected_os_dirs
            && (lower_path.contains("\\windows\\")
                || lower_path.contains("\\program files\\")
                || lower_path.contains("\\program files (x86)\\")
                || lower_path.contains("\\programdata\\")
                || lower_path.contains("\\$recycle.bin\\"))
        {
            return true;
        }
        for folder in &self.folders {
            let f = folder.trim().trim_end_matches(['\\', '/']);
            if f.is_empty() {
                continue;
            }
            let f_low = f.to_ascii_lowercase();
            if self.exclude_subfolders {
                if lower_path == f_low
                    || lower_path.starts_with(&format!("{f_low}\\"))
                    || lower_path.starts_with(&format!("{f_low}/"))
                {
                    return true;
                }
            } else if path
                .parent()
                .map(|p| p.to_string_lossy().to_ascii_lowercase() == f_low)
                .unwrap_or(false)
            {
                return true;
            }
        }
        if !self.extensions.is_empty() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let dot = format!(".{}", ext.to_ascii_lowercase());
                if self
                    .extensions
                    .iter()
                    .any(|e| {
                        let t = e.trim().to_ascii_lowercase();
                        let norm = if t.starts_with('.') { t } else { format!(".{t}") };
                        norm == dot
                    })
                {
                    return true;
                }
            }
        }
        if !self.patterns.is_empty() {
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            for pat in &self.patterns {
                let pat = pat.trim();
                if pat.is_empty() {
                    continue;
                }
                if glob_match(pat, file_name, self.case_sensitive_patterns) {
                    return true;
                }
                // Also check path segments (e.g. `node_modules`, `.git`, `target`).
                if !pat.contains(['*', '?']) {
                    let needle = if self.case_sensitive_patterns {
                        pat.to_string()
                    } else {
                        pat.to_ascii_lowercase()
                    };
                    let hay = if self.case_sensitive_patterns {
                        path_str.as_ref()
                    } else {
                        lower_path.as_str()
                    };
                    if hay
                        .split(['\\', '/'])
                        .any(|seg| seg == needle)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Generate a non-conflicting destination path (`name (2).ext`, `name (3).ext`, ...).
pub fn unique_dest_path(dest: &Path) -> std::path::PathBuf {
    if !dest.exists() {
        return dest.to_path_buf();
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new(""));
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = dest.extension().and_then(|e| e.to_str());
    for n in 2..10_000 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let cand = parent.join(name);
        if !cand.exists() {
            return cand;
        }
    }
    dest.to_path_buf()
}

/// Strip the Windows drive prefix (e.g. `C:\foo\bar.txt` -> `foo\bar.txt`) for retaining folder structure.
pub fn relative_subpath(path: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in path.components() {
        if matches!(c, std::path::Component::Normal(_)) {
            out.push(c.as_os_str());
        }
    }
    out
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DuplicateOptions {
    /// Folders queued for duplicate scanning.
    pub scan_folders: Vec<String>,
    /// Smart Select safety option: keep at least one unmarked file per group.
    pub ensure_one_unmarked: bool,
    /// Exclude List configuration.
    pub exclude: ExcludeOptions,
    /// Processing & post-action options (Move / Zip / Delete / Links / Log).
    pub processing: ProcessingOptions,
    /// Bottom inspector (Preview / Properties / Report) options.
    pub inspector: InspectorOptions,
    // General (Pic 1)
    pub compare_names: bool,
    pub ignore_whitespace_special: bool,
    pub ignore_digits: bool,
    pub compare_extensions: bool,
    pub compare_sizes: bool,
    pub compare_contents: bool,
    pub hash_inside_zip: bool,
    pub byte_for_byte_confirm: bool,
    pub compare_modified: bool,
    pub ignore_time: bool,
    pub ignore_seconds: bool,
    pub compare_parent_depth: u32,
    pub compare_parent_enabled: bool,
    pub compare_music_tags: bool,
    pub compare_image_tags: bool,
    // Hashing (Pic 2)
    pub hash_algo: HashAlgo,
    // Image deduplication method (defaults to FileHash = follows main hash_algo)
    pub image_hash_algo: ImageHashAlgo,
    pub image_similarity_pct: u32,
    pub image_adv: ImageDedupeAdvanced,
    // Tags (Pic 3 + Image Tags)
    pub music_tags: MusicTagOptions,
    pub image_tags: ImageTagOptions,
    // Protection (Pic 4)
    pub protection: ProtectionOptions,
    // Caching (Pic 5)
    pub cache: CacheOptions,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self {
            scan_folders: Vec::new(),
            ensure_one_unmarked: true,
            exclude: ExcludeOptions::default(),
            processing: ProcessingOptions::default(),
            inspector: InspectorOptions::default(),
            compare_names: true,
            ignore_whitespace_special: false,
            ignore_digits: false,
            compare_extensions: true,
            compare_sizes: true,
            compare_contents: true,
            hash_inside_zip: true,
            byte_for_byte_confirm: false,
            compare_modified: false,
            ignore_time: false,
            ignore_seconds: false,
            compare_parent_depth: 1,
            compare_parent_enabled: false,
            compare_music_tags: false,
            compare_image_tags: false,
            hash_algo: HashAlgo::Blake3,
            image_hash_algo: ImageHashAlgo::FileHash,
            image_similarity_pct: 90,
            image_adv: ImageDedupeAdvanced::default(),
            music_tags: MusicTagOptions::default(),
            image_tags: ImageTagOptions::default(),
            protection: ProtectionOptions::default(),
            cache: CacheOptions::default(),
        }
    }
}

impl DuplicateOptions {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("duplicates.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        let p = config_dir.join("duplicates.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }

    pub fn is_protected_ext(&self, path: &Path) -> bool {
        if !self.protection.warn_protected_types {
            return false;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let dot = format!(".{}", ext.to_ascii_lowercase());
        self.protection
            .protected_extensions
            .iter()
            .any(|p| p.trim().eq_ignore_ascii_case(&dot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_ext_matches_case_insensitively() {
        let opts = DuplicateOptions::default();
        assert!(opts.is_protected_ext(Path::new("C:\\app\\tool.EXE")));
        assert!(!opts.is_protected_ext(Path::new("C:\\app\\photo.jpg")));
    }

    #[test]
    fn effective_max_distance_scales_by_algo_and_bits() {
        let mut adv = ImageDedupeAdvanced::default();
        assert_eq!(adv.effective_max_distance(ImageHashAlgo::FileHash), 0);
        assert_eq!(adv.effective_max_distance(ImageHashAlgo::AHash), 6); // 10% of 64
        assert_eq!(adv.effective_max_distance(ImageHashAlgo::Pdq), 31); // Meta default
        adv.hash_bits = 256;
        adv.similarity_pct = 95;
        assert_eq!(adv.effective_max_distance(ImageHashAlgo::PHash), 13); // 5% of 256
        adv.max_distance_override = Some(5);
        assert_eq!(adv.effective_max_distance(ImageHashAlgo::Pdq), 5);
    }

    #[test]
    fn exclude_options_match_folders_globs_extensions_and_size() {
        let mut ex = ExcludeOptions::default();
        ex.folders.push(r"C:\Proj\Build".into());
        ex.patterns.push("*.tmp".into());
        ex.patterns.push("node_modules".into());
        ex.extensions.push(".bak".into());
        ex.max_file_size_mb = 10;

        assert!(ex.is_excluded(Path::new(r"C:\Proj\Build\a.bin"), 100, false, false, false, false));
        assert!(ex.is_excluded(Path::new(r"C:\Work\foo.TMP"), 100, false, false, false, false));
        assert!(ex.is_excluded(Path::new(r"C:\Work\node_modules\pkg\index.js"), 100, false, false, false, false));
        assert!(ex.is_excluded(Path::new(r"C:\Work\data.bak"), 100, false, false, false, false));
        assert!(ex.is_excluded(Path::new(r"C:\Work\empty.txt"), 0, false, false, false, false));
        assert!(ex.is_excluded(Path::new(r"C:\Work\big.iso"), 12 * 1024 * 1024, false, false, false, false));
        assert!(!ex.is_excluded(Path::new(r"C:\Work\photo.png"), 50_000, false, false, false, false));
    }

    #[test]
    fn relative_subpath_strips_drive_and_root() {
        let rel = relative_subpath(Path::new(r"C:\Photos\2025\a.jpg"));
        assert_eq!(rel, std::path::PathBuf::from("Photos").join("2025").join("a.jpg"));
    }
}
