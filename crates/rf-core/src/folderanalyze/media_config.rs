//! Portable configs for Comic Viewer (`.cbz`/`.cbr`/`.cb7`/`.cbt`),
//! EPUB Viewer (`.epub`), and Internal Image Viewer tabs.
//! All saved under `<exe_dir>\config\`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const COMIC_EXTENSIONS: &[&str] = &["cbz", "cbr", "cb7", "cbt"];
pub const EPUB_EXTENSIONS: &[&str] = &["epub"];
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "apng", "gif", "bmp", "dib", "ico", "cur", "webp", "avif",
    "heic", "heif", "tif", "tiff", "svg", "svgz", "tga", "psd", "dds", "exr", "hdr", "jxl", "qoi",
    "pbm", "pgm", "ppm", "pnm", "wdp", "jxr", "arw", "cr2", "cr3", "crw", "dng", "erf", "kdc",
    "mef", "mos", "mrw", "nef", "nrw", "orf", "pef", "raf", "raw", "rw2", "rwl", "sr2", "srf",
    "srw", "x3f",
];

fn has_ext(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| list.iter().any(|c| c.eq_ignore_ascii_case(ext)))
}

pub fn is_comic_file(path: &Path) -> bool {
    has_ext(path, COMIC_EXTENSIONS)
}

pub fn is_epub_file(path: &Path) -> bool {
    has_ext(path, EPUB_EXTENSIONS)
}

pub fn is_image_file(path: &Path) -> bool {
    has_ext(path, IMAGE_EXTENSIONS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ComicFitMode {
    #[default]
    FitPage,
    FitWidth,
    FitHeight,
    Actual,
}

impl ComicFitMode {
    pub const ALL: [Self; 4] = [Self::FitPage, Self::FitWidth, Self::FitHeight, Self::Actual];
    pub fn label(self) -> &'static str {
        match self {
            Self::FitPage => "Fit",
            Self::FitWidth => "Fit W",
            Self::FitHeight => "Fit H",
            Self::Actual => "1:1",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ComicLayoutMode {
    #[default]
    SinglePage,
    DoublePage,
    ContinuousVertical,
}

impl ComicLayoutMode {
    pub const ALL: [Self; 3] = [Self::SinglePage, Self::DoublePage, Self::ContinuousVertical];
    pub fn label(self) -> &'static str {
        match self {
            Self::SinglePage => "Single",
            Self::DoublePage => "Double",
            Self::ContinuousVertical => "Webtoon",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReadingDirection {
    #[default]
    LeftToRight,
    RightToLeft,
}

impl ReadingDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "LTR",
            Self::RightToLeft => "RTL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReflowTheme {
    #[default]
    Dark,
    Sepia,
    Light,
    NightSlate,
    EInk,
}

impl ReflowTheme {
    pub const ALL: [Self; 5] = [Self::Dark, Self::Sepia, Self::Light, Self::NightSlate, Self::EInk];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
            Self::Light => "Light",
            Self::NightSlate => "Slate",
            Self::EInk => "E-Ink",
        }
    }
    pub fn colors(self) -> (u32, u32) {
        match self {
            Self::Dark => (0x1A1A1A, 0xE8E8E8),
            Self::Sepia => (0xF4ECD8, 0x3B2F2F),
            Self::Light => (0xFFFFFF, 0x1E1E1E),
            Self::NightSlate => (0x1E242E, 0xD6DEE8),
            Self::EInk => (0xEAEAE6, 0x111111),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ComicBookmarksStore {
    pub comics: BTreeMap<String, Vec<usize>>,
}

impl ComicBookmarksStore {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("comic_bookmarks.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("comic_bookmarks.json"), json);
        }
    }
    pub fn get(&self, comic_path: &Path) -> Vec<usize> {
        self.comics
            .get(&comic_path.to_string_lossy().into_owned())
            .cloned()
            .unwrap_or_default()
    }
    pub fn toggle(&mut self, comic_path: &Path, page_index: usize) -> bool {
        let key = comic_path.to_string_lossy().into_owned();
        let list = self.comics.entry(key).or_default();
        if let Some(pos) = list.iter().position(|&p| p == page_index) {
            list.remove(pos);
            false
        } else {
            list.push(page_index);
            list.sort_unstable();
            true
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ComicViewerConfig {
    pub open_on_double_click: bool,
    pub fit_mode: ComicFitMode,
    pub layout_mode: ComicLayoutMode,
    pub reading_direction: ReadingDirection,
    pub sort_pages_natural: bool,
    pub show_page_sidebar: bool,
    pub auto_save_toolbar: bool,
    pub wheel_debounce_ms: u64,
    pub wheel_invert: bool,
    pub wheel_step_spread: bool,
    pub click_zones_enabled: bool,
    pub cover_alone_in_double: bool,
    pub remember_progress: bool,
    pub loop_pages: bool,
    pub loupe_zoom: f32,
    pub webtoon_gap_px: u32,
    pub filter_mode: ComicFilter,
}

impl Default for ComicViewerConfig {
    fn default() -> Self {
        Self {
            open_on_double_click: true,
            fit_mode: ComicFitMode::FitPage,
            layout_mode: ComicLayoutMode::SinglePage,
            reading_direction: ReadingDirection::LeftToRight,
            sort_pages_natural: true,
            show_page_sidebar: true,
            auto_save_toolbar: true,
            wheel_debounce_ms: 120,
            wheel_invert: false,
            wheel_step_spread: false,
            click_zones_enabled: true,
            cover_alone_in_double: true,
            remember_progress: true,
            loop_pages: false,
            loupe_zoom: 2.5,
            webtoon_gap_px: 8,
            filter_mode: ComicFilter::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ComicFilter {
    #[default]
    Normal,
    Warm,
    HighContrast,
    Invert,
}

impl ComicFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Warm => "Warm",
            Self::HighContrast => "Contrast",
            Self::Invert => "Invert",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Warm,
            Self::Warm => Self::HighContrast,
            Self::HighContrast => Self::Invert,
            Self::Invert => Self::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EpubFontFamily {
    #[default]
    Serif,
    Sans,
    Mono,
}

impl EpubFontFamily {
    pub fn label(self) -> &'static str {
        match self {
            Self::Serif => "Serif",
            Self::Sans => "Sans",
            Self::Mono => "Mono",
        }
    }
    pub fn font_name(self) -> &'static str {
        match self {
            Self::Serif => "Georgia",
            Self::Sans => "Segoe UI",
            Self::Mono => "Consolas",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Serif => Self::Sans,
            Self::Sans => Self::Mono,
            Self::Mono => Self::Serif,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HighlightColor {
    #[default]
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
}

impl HighlightColor {
    pub const ALL: [Self; 5] = [Self::Yellow, Self::Green, Self::Blue, Self::Pink, Self::Purple];
    pub fn rgba_u32(self) -> u32 {
        match self {
            Self::Yellow => 0xfef08a44,
            Self::Green => 0x86efac44,
            Self::Blue => 0x93c5fd44,
            Self::Pink => 0xf9a8d444,
            Self::Purple => 0xd8b4fe44,
        }
    }
    pub fn dot_rgb(self) -> u32 {
        match self {
            Self::Yellow => 0xfacc15,
            Self::Green => 0x4ade80,
            Self::Blue => 0x60a5fa,
            Self::Pink => 0xf472b6,
            Self::Purple => 0xc084fc,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EpubAnnotation {
    pub chapter_index: usize,
    pub chapter_title: String,
    pub paragraph_index: usize,
    pub quote: String,
    pub note: String,
    pub color: HighlightColor,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpubAnnotationsStore {
    pub books: BTreeMap<String, Vec<EpubAnnotation>>,
}

impl EpubAnnotationsStore {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("epub_annotations.json");
        std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("epub_annotations.json"), json);
        }
    }
    pub fn get(&self, book_path: &Path) -> Vec<EpubAnnotation> {
        self.books.get(&book_path.to_string_lossy().into_owned()).cloned().unwrap_or_default()
    }
    pub fn set(&mut self, book_path: &Path, items: Vec<EpubAnnotation>) {
        let key = book_path.to_string_lossy().into_owned();
        if items.is_empty() {
            self.books.remove(&key);
        } else {
            self.books.insert(key, items);
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ReadingProgress {
    pub chapter_or_page: usize,
    pub spread_page: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingProgressStore {
    pub items: BTreeMap<String, ReadingProgress>,
}

impl ReadingProgressStore {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("reading_progress.json");
        std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("reading_progress.json"), json);
        }
    }
    pub fn get(&self, path: &Path) -> Option<ReadingProgress> {
        self.items.get(&path.to_string_lossy().into_owned()).cloned()
    }
    pub fn set(&mut self, path: &Path, progress: ReadingProgress) {
        self.items.insert(path.to_string_lossy().into_owned(), progress);
    }
}

/// Group paragraph indices into balanced 2-column book spreads `(left_col, right_col)`.
pub fn paginate_paragraphs_2col(paragraphs: &[String], chars_per_col: usize) -> Vec<(Vec<usize>, Vec<usize>)> {
    let cap = chars_per_col.max(250);
    let mut cols: Vec<Vec<usize>> = Vec::new();
    let mut cur_col: Vec<usize> = Vec::new();
    let mut cur_chars = 0usize;
    for (idx, p) in paragraphs.iter().enumerate() {
        let plen = p.chars().count().max(40);
        if !cur_col.is_empty() && cur_chars + plen > cap {
            cols.push(std::mem::take(&mut cur_col));
            cur_chars = 0;
        }
        cur_col.push(idx);
        cur_chars += plen;
    }
    if !cur_col.is_empty() {
        cols.push(cur_col);
    }
    if cols.is_empty() {
        return vec![(Vec::new(), Vec::new())];
    }
    let mut spreads = Vec::with_capacity((cols.len() + 1) / 2);
    for pair in cols.chunks(2) {
        let left = pair[0].clone();
        let right = pair.get(1).cloned().unwrap_or_default();
        spreads.push((left, right));
    }
    spreads
}

/// Pure debounce helper ensuring one mouse-wheel flick steps strictly 1 page per cooldown window.
pub fn should_step_page(elapsed_ms: Option<u128>, cooldown_ms: u64, dy: f32, invert: bool) -> Option<isize> {
    if dy.abs() < 0.01 {
        return None;
    }
    if let Some(el) = elapsed_ms {
        if el < cooldown_ms as u128 {
            return None;
        }
    }
    let forward = if invert { dy > 0.0 } else { dy < 0.0 };
    Some(if forward { 1 } else { -1 })
}

impl ComicViewerConfig {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("comic_viewer.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("comic_viewer.json"), json);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EpubViewerConfig {
    pub open_on_double_click: bool,
    pub font_size_px: u32,
    pub show_toc_sidebar: bool,
    pub theme: ReflowTheme,
    pub auto_save_toolbar: bool,
    pub line_height_pct: u32,
    pub max_width_px: u32,
    pub show_reading_time: bool,
    pub remember_progress: bool,
    pub spread_2col: bool,
    pub font_family: EpubFontFamily,
    pub show_footer_progress: bool,
}

impl Default for EpubViewerConfig {
    fn default() -> Self {
        Self {
            open_on_double_click: true,
            font_size_px: 16,
            show_toc_sidebar: true,
            theme: ReflowTheme::Dark,
            auto_save_toolbar: true,
            line_height_pct: 160,
            max_width_px: 760,
            show_reading_time: true,
            remember_progress: true,
            spread_2col: false,
            font_family: EpubFontFamily::Serif,
            show_footer_progress: true,
        }
    }
}

impl EpubViewerConfig {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("epub_viewer.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("epub_viewer.json"), json);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EpubBookmark {
    pub chapter_index: usize,
    pub chapter_title: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpubBookmarksStore {
    pub books: BTreeMap<String, Vec<EpubBookmark>>,
}

impl EpubBookmarksStore {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("epub_bookmarks.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("epub_bookmarks.json"), json);
        }
    }
    pub fn get(&self, book_path: &Path) -> Vec<EpubBookmark> {
        self.books
            .get(&book_path.to_string_lossy().into_owned())
            .cloned()
            .unwrap_or_default()
    }
    pub fn toggle(&mut self, book_path: &Path, chapter_index: usize, chapter_title: String) -> bool {
        let key = book_path.to_string_lossy().into_owned();
        let list = self.books.entry(key).or_default();
        if let Some(pos) = list.iter().position(|b| b.chapter_index == chapter_index) {
            list.remove(pos);
            false
        } else {
            list.push(EpubBookmark { chapter_index, chapter_title });
            list.sort_by_key(|b| b.chapter_index);
            true
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PanMode {
    #[default]
    ShiftArrow,
    ArrowWhenZoomed,
    WasdPan,
}

impl PanMode {
    pub const ALL: [Self; 3] = [Self::ShiftArrow, Self::ArrowWhenZoomed, Self::WasdPan];
    pub fn label(self) -> &'static str {
        match self {
            Self::ShiftArrow => "Shift + Arrow",
            Self::ArrowWhenZoomed => "Arrow when zoomed",
            Self::WasdPan => "WASD pan",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WheelAction {
    #[default]
    Zoom,
    PrevNext,
    PanVertical,
}

impl WheelAction {
    pub const ALL: [Self; 3] = [Self::Zoom, Self::PrevNext, Self::PanVertical];
    pub fn label(self) -> &'static str {
        match self {
            Self::Zoom => "Zoom",
            Self::PrevNext => "Prev / Next",
            Self::PanVertical => "Pan vertical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DblClickAction {
    #[default]
    FitToggle,
    Zoom2x,
    NextImage,
    Disabled,
}

impl DblClickAction {
    pub const ALL: [Self; 4] = [Self::FitToggle, Self::Zoom2x, Self::NextImage, Self::Disabled];
    pub fn label(self) -> &'static str {
        match self {
            Self::FitToggle => "Fit ↔ 1:1",
            Self::Zoom2x => "Zoom 200%",
            Self::NextImage => "Next image",
            Self::Disabled => "Disabled",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MiddleClickAction {
    #[default]
    ResetFit,
    Zoom100,
    CopyPath,
    Disabled,
}

impl MiddleClickAction {
    pub const ALL: [Self; 4] = [Self::ResetFit, Self::Zoom100, Self::CopyPath, Self::Disabled];
    pub fn label(self) -> &'static str {
        match self {
            Self::ResetFit => "Reset & Fit",
            Self::Zoom100 => "Zoom 1:1",
            Self::CopyPath => "Copy path",
            Self::Disabled => "Disabled",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageViewerConfig {
    /// Default: true (open images in internal tab viewer on double-click).
    /// Turn off to open images with the system default app (or `external_app_path`).
    pub open_in_internal_viewer: bool,
    pub play_animations: bool,
    pub anim_loop: bool,
    pub anim_default_delay_ms: u32,
    pub allow_external_anim_decode: bool,
    pub show_checkerboard: bool,
    pub default_fit: bool,
    pub show_status_bar: bool,
    pub show_gallery_strip: bool,
    pub show_metadata_panel: bool,
    pub metadata_show_gps: bool,
    pub metadata_show_png_text: bool,
    pub metadata_show_raw_exif: bool,
    pub gallery_thumb_size: u32,
    pub gallery_radius: usize,
    pub max_decode_dim: u32,
    pub wheel_zoom: bool,
    pub wheel_action: WheelAction,
    pub dbl_click_action: DblClickAction,
    pub middle_click_action: MiddleClickAction,
    pub side_buttons_navigate: bool,
    pub pan_mode: PanMode,
    pub loop_folder: bool,
    pub arrow_pans_when_zoomed: bool,
    pub show_nav_arrows: bool,
    pub keep_zoom_across_images: bool,
    pub pan_step_px: u32,
    pub middle_click_resets: bool,
    pub ocr_lang: String,
    pub external_app_path: String,
}

impl Default for ImageViewerConfig {
    fn default() -> Self {
        Self {
            open_in_internal_viewer: true,
            play_animations: true,
            anim_loop: true,
            anim_default_delay_ms: 100,
            allow_external_anim_decode: false,
            show_checkerboard: false,
            default_fit: true,
            show_status_bar: true,
            show_gallery_strip: true,
            show_metadata_panel: false,
            metadata_show_gps: true,
            metadata_show_png_text: true,
            metadata_show_raw_exif: false,
            gallery_thumb_size: 56,
            gallery_radius: 12,
            max_decode_dim: 4096,
            wheel_zoom: true,
            wheel_action: WheelAction::Zoom,
            dbl_click_action: DblClickAction::FitToggle,
            middle_click_action: MiddleClickAction::ResetFit,
            side_buttons_navigate: true,
            pan_mode: PanMode::ShiftArrow,
            loop_folder: false,
            arrow_pans_when_zoomed: true,
            show_nav_arrows: true,
            keep_zoom_across_images: false,
            pan_step_px: 60,
            middle_click_resets: true,
            ocr_lang: "eng".into(),
            external_app_path: String::new(),
        }
    }
}

/// Compute a windowed `[start..end)` range of neighboring thumbnails centered around `cur`.
pub fn filmstrip_window(cur: usize, len: usize, radius: usize) -> std::ops::Range<usize> {
    if len == 0 {
        return 0..0;
    }
    let c = cur.min(len - 1);
    let start = c.saturating_sub(radius);
    let end = (c + radius + 1).min(len);
    start..end
}

impl ImageViewerConfig {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("image_viewer.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(config_dir.join("image_viewer.json"), json);
        }
    }
}

/// Natural numeric-aware comparator for comic page names ("page2.jpg" < "page10.jpg").
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.bytes().peekable();
    let mut ib = b.bytes().peekable();
    while let (Some(&ca), Some(&cb)) = (ia.peek(), ib.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na = String::new();
            while ia.peek().is_some_and(|c| c.is_ascii_digit()) {
                na.push(ia.next().unwrap() as char);
            }
            let mut nb = String::new();
            while ib.peek().is_some_and(|c| c.is_ascii_digit()) {
                nb.push(ib.next().unwrap() as char);
            }
            let va = na.trim_start_matches('0');
            let vb = nb.trim_start_matches('0');
            let ord = va.len().cmp(&vb.len()).then_with(|| va.cmp(vb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        } else {
            let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ia.next();
            ib.next();
        }
    }
    ia.count().cmp(&ib.count())
}

/// Lightweight XHTML-to-readable-text extractor for EPUB chapters.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut in_skip = false;
    let mut tag = String::new();
    let mut chars = html.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            in_tag = true;
            tag.clear();
            continue;
        }
        if in_tag {
            if c == '>' {
                in_tag = false;
                let t = tag.trim().to_ascii_lowercase();
                let name = t.split_whitespace().next().unwrap_or("");
                if name == "script" || name == "style" || name == "head" {
                    in_skip = true;
                } else if name == "/script" || name == "/style" || name == "/head" {
                    in_skip = false;
                } else if matches!(name, "p" | "/p" | "br" | "br/" | "div" | "/div" | "h1" | "/h1" | "h2" | "/h2" | "h3" | "/h3" | "h4" | "/h4" | "li" | "/li" | "blockquote" | "/blockquote") {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                    if matches!(name, "/p" | "/h1" | "/h2" | "/h3" | "/h4" | "/blockquote") && !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                }
            } else {
                tag.push(c);
            }
            continue;
        }
        if in_skip {
            continue;
        }
        if c == '&' {
            let mut ent = String::new();
            while let Some(&nc) = chars.peek() {
                if nc == ';' || ent.len() > 10 {
                    if nc == ';' {
                        chars.next();
                    }
                    break;
                }
                ent.push(chars.next().unwrap());
            }
            let ch = match ent.as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                "mdash" | "#8212" => Some('—'),
                "ndash" | "#8211" => Some('–'),
                "hellip" | "#8230" => Some('…'),
                "rsquo" | "#8217" => Some('’'),
                "lsquo" | "#8216" => Some('‘'),
                "rdquo" | "#8221" => Some('”'),
                "ldquo" | "#8220" => Some('“'),
                _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = ch {
                out.push(ch);
            }
        } else if c == '\r' {
            continue;
        } else if c == '\n' || c == '\t' {
            if !out.ends_with(' ') && !out.ends_with('\n') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out.lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_media_extensions() {
        assert!(is_comic_file(Path::new("issue1.cbz")));
        assert!(is_comic_file(Path::new("issue2.CBR")));
        assert!(is_comic_file(Path::new("issue3.cb7")));
        assert!(is_epub_file(Path::new("book.epub")));
        assert!(is_image_file(Path::new("anim.apng")));
        assert!(is_image_file(Path::new("photo.jxl")));
        assert!(is_image_file(Path::new("clip.avif")));
        assert!(is_image_file(Path::new("loop.webp")));
        assert!(!is_comic_file(Path::new("book.epub")));
    }

    #[test]
    fn natural_sort_orders_comic_pages() {
        let mut names = vec!["p10.jpg", "p2.jpg", "p1.jpg", "p20.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, vec!["p1.jpg", "p2.jpg", "p10.jpg", "p20.png"]);
    }

    #[test]
    fn html_to_text_extracts_paragraphs() {
        let src = "<html><head><style>body{}</style></head><body><h1>Ch 1</h1><p>Hello &amp; world!</p><p>Next &mdash; line.</p></body></html>";
        let txt = html_to_text(src);
        assert!(txt.contains("Ch 1"));
        assert!(txt.contains("Hello & world!"));
        assert!(txt.contains("Next — line."));
        assert!(!txt.contains("body{}"));
    }

    #[test]
    fn paginate_2col_and_progress_store_work() {
        let paras = vec!["a".repeat(200), "b".repeat(200), "c".repeat(200), "d".repeat(200)];
        let spreads = paginate_paragraphs_2col(&paras, 250);
        assert_eq!(spreads.len(), 2);
        let mut store = ReadingProgressStore::default();
        let p = Path::new("C:\\books\\dune.epub");
        store.set(p, ReadingProgress { chapter_or_page: 4, spread_page: 2 });
        assert_eq!(store.get(p).unwrap().chapter_or_page, 4);
    }
}
