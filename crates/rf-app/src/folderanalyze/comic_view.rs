//! Comic archive viewer tab (`.cbz`, `.cbr`, `.cb7`, `.cbt`) modeled after ComicPersonal:
//! - 3-section toolbar: Left (Fit/Fit W/Fit H/1:1/Zoom/Sidebar) · Center (« ‹ N / M › ») · Right (★ Bookmark, Single/Double, LTR/RTL)
//! - Left sidebar with `Pages` and `Bookmarks` tabs (persisted portably in `config\comic_bookmarks.json`)
//! - Supports Double Page spread with Manga RTL ordering.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::media_config::{
    ComicBookmarksStore, ComicFilter, ComicFitMode, ComicLayoutMode, ComicViewerConfig,
    ReadingDirection, ReadingProgress, ReadingProgressStore, is_comic_file, is_image_file,
    natural_cmp, should_step_page,
};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ComicLeftTab {
    #[default]
    Pages,
    Bookmarks,
}

pub struct ComicViewState {
    pub path: PathBuf,
    pub pages: Vec<String>,
    pub page_index: usize,
    pub fit_mode: ComicFitMode,
    pub layout_mode: ComicLayoutMode,
    pub direction: ReadingDirection,
    pub webtoon_mode: bool,
    pub webtoon_gap_px: u32,
    pub cover_alone: bool,
    pub rot_deg: u16,
    pub filter_mode: ComicFilter,
    pub loupe_on: bool,
    pub loupe_zoom: f32,
    pub loupe_pos: Option<(f32, f32)>,
    pub zoom: f32,
    pub show_sidebar: bool,
    pub left_tab: ComicLeftTab,
    pub bookmarks: Vec<usize>,
    pub siblings: Vec<PathBuf>,
    pub thumb_paths: Vec<Option<PathBuf>>,
    pub webtoon_images: Vec<Arc<RenderImage>>,
    pub current_image: Option<Arc<RenderImage>>,
    pub second_image: Option<Arc<RenderImage>>,
    pub current_dims: Option<(u32, u32)>,
    pub loaded_key: Option<(usize, ComicLayoutMode, u16, bool)>,
    pub error: Option<String>,
    pub listed: bool,
    pub stage_scroll: ScrollHandle,
    pub wheel_debounce_ms: u64,
    pub wheel_invert: bool,
    pub remember_progress: bool,
    pub auto_save: bool,
    pub last_wheel_step: std::sync::Mutex<Option<std::time::Instant>>,
    config_dir: Option<PathBuf>,
    cache_dir: PathBuf,
}

impl ComicViewState {
    pub fn save_prefs(&self) {
        if !self.auto_save {
            return;
        }
        if let Some(d) = &self.config_dir {
            let mut c = ComicViewerConfig::load(d);
            c.fit_mode = self.fit_mode;
            c.layout_mode = self.layout_mode;
            c.reading_direction = self.direction;
            c.show_page_sidebar = self.show_sidebar;
            c.cover_alone_in_double = self.cover_alone;
            c.filter_mode = self.filter_mode;
            c.loupe_zoom = self.loupe_zoom;
            c.save(d);
        }
    }

    pub fn save_progress(&self) {
        if !self.remember_progress {
            return;
        }
        if let Some(d) = &self.config_dir {
            let mut st = ReadingProgressStore::load(d);
            st.set(&self.path, ReadingProgress { chapter_or_page: self.page_index, spread_page: 0 });
            st.save(d);
        }
    }

    pub fn new(path: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(ComicViewerConfig::load).unwrap_or_default();
        let bookmarks = config_dir
            .as_deref()
            .map(|d| ComicBookmarksStore::load(d).get(&path))
            .unwrap_or_default();
        let saved_page = if cfg.remember_progress {
            config_dir
                .as_deref()
                .and_then(|d| ReadingProgressStore::load(d).get(&path))
                .map(|p| p.chapter_or_page)
                .unwrap_or(0)
        } else {
            0
        };
        let mut siblings = Vec::new();
        if let Some(parent) = path.parent() {
            if let Ok(rd) = std::fs::read_dir(parent) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_file() && is_comic_file(&p) {
                        siblings.push(p);
                    }
                }
            }
        }
        siblings.sort_by(|a, b| {
            let na = a.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
            let nb = b.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
            natural_cmp(&na, &nb)
        });
        let cache_dir = config_dir
            .as_deref()
            .map(|d| d.join("cache").join("comic"))
            .unwrap_or_else(|| std::env::temp_dir().join("rustyfiles-comic"));
        Self {
            path,
            pages: Vec::new(),
            page_index: saved_page,
            fit_mode: cfg.fit_mode,
            layout_mode: cfg.layout_mode,
            direction: cfg.reading_direction,
            webtoon_mode: false,
            webtoon_gap_px: cfg.webtoon_gap_px,
            cover_alone: cfg.cover_alone_in_double,
            rot_deg: 0,
            filter_mode: cfg.filter_mode,
            loupe_on: false,
            loupe_zoom: cfg.loupe_zoom.clamp(1.5, 5.0),
            loupe_pos: None,
            zoom: 1.0,
            show_sidebar: cfg.show_page_sidebar,
            left_tab: ComicLeftTab::Pages,
            bookmarks,
            siblings,
            thumb_paths: Vec::new(),
            webtoon_images: Vec::new(),
            current_image: None,
            second_image: None,
            current_dims: None,
            loaded_key: None,
            error: None,
            listed: false,
            stage_scroll: ScrollHandle::new(),
            wheel_debounce_ms: cfg.wheel_debounce_ms,
            wheel_invert: cfg.wheel_invert,
            remember_progress: cfg.remember_progress,
            auto_save: cfg.auto_save_toolbar,
            last_wheel_step: std::sync::Mutex::new(None),
            config_dir,
            cache_dir,
        }
    }

    pub fn open_sibling(&mut self, delta: isize) {
        if self.siblings.len() <= 1 {
            return;
        }
        let cur_pos = self.siblings.iter().position(|p| p == &self.path).unwrap_or(0) as isize;
        let next_pos = (cur_pos + delta).rem_euclid(self.siblings.len() as isize) as usize;
        let next_path = self.siblings[next_pos].clone();
        if next_path != self.path {
            self.path = next_path;
            self.pages.clear();
            self.thumb_paths.clear();
            self.webtoon_images.clear();
            self.page_index = 0;
            self.listed = false;
            self.loaded_key = None;
            self.current_image = None;
            self.second_image = None;
        }
    }

    fn decode_entry(&self, entry_path: &str) -> Result<(Arc<RenderImage>, (u32, u32)), String> {
        let opts = rf_archive::Options {
            only: vec![entry_path.to_string()],
            max_bytes: Some(128 * 1024 * 1024),
            ..Default::default()
        };
        rf_archive::extract_with(&self.path, &self.cache_dir, &opts, &mut |_| {}, &|| false)
            .map_err(|e| format!("Failed to extract page {entry_path}: {e}"))?;
        let file_path = self.cache_dir.join(entry_path.replace('/', std::path::MAIN_SEPARATOR_STR));
        let dec = rf_win::look::decode::decode_full(&file_path, 4096)
            .map_err(|e| format!("Failed to decode image page: {e}"))?;
        let (bgra, _) = dec.frames.into_iter().next().ok_or_else(|| "Decoded page image had no frames.".to_string())?;
        let mut buf = image::RgbaImage::from_raw(bgra.width, bgra.height, bgra.data)
            .ok_or_else(|| "Invalid RGBA buffer.".to_string())?;
        if self.rot_deg != 0 {
            let mut dyn_im = image::DynamicImage::ImageRgba8(buf);
            dyn_im = match self.rot_deg {
                90 => dyn_im.rotate90(),
                180 => dyn_im.rotate180(),
                270 => dyn_im.rotate270(),
                _ => dyn_im,
            };
            buf = dyn_im.to_rgba8();
        }
        let w = buf.width();
        let h = buf.height();
        Ok((Arc::new(RenderImage::new(vec![image::Frame::new(buf)])), (w, h)))
    }

    pub fn ensure_loaded(&mut self) {
        if !self.listed {
            self.listed = true;
            match rf_archive::list(&self.path) {
                Ok(entries) => {
                    let mut imgs: Vec<String> = entries
                        .into_iter()
                        .filter(|e| !e.is_dir && is_image_file(Path::new(&e.path)))
                        .map(|e| e.path)
                        .collect();
                    imgs.sort_by(|a, b| natural_cmp(a, b));
                    if imgs.is_empty() {
                        self.error = Some("No supported image pages found in this comic archive.".into());
                    }
                    self.thumb_paths = vec![None; imgs.len()];
                    self.pages = imgs;
                }
                Err(e) => {
                    self.error = Some(format!("Failed to read comic archive: {e}"));
                    return;
                }
            }
        }
        let key = (self.page_index, self.layout_mode, self.rot_deg, self.webtoon_mode);
        if self.pages.is_empty() || self.loaded_key == Some(key) {
            return;
        }
        let idx = self.page_index.min(self.pages.len() - 1);
        self.page_index = idx;
        self.loaded_key = Some(key);

        let _ = std::fs::remove_dir_all(&self.cache_dir);
        let _ = std::fs::create_dir_all(&self.cache_dir);

        match self.decode_entry(&self.pages[idx]) {
            Ok((img, dims)) => {
                self.current_image = Some(img);
                self.current_dims = Some(dims);
                self.error = None;
                let fp = self.cache_dir.join(self.pages[idx].replace('/', std::path::MAIN_SEPARATOR_STR));
                if fp.is_file() && idx < self.thumb_paths.len() {
                    self.thumb_paths[idx] = Some(fp);
                }
            }
            Err(e) => {
                self.current_image = None;
                self.second_image = None;
                self.current_dims = None;
                self.error = Some(e);
                return;
            }
        }
        let show_second = self.layout_mode == ComicLayoutMode::DoublePage
            && (!self.cover_alone || idx > 0)
            && idx + 1 < self.pages.len();
        self.second_image = if show_second {
            self.decode_entry(&self.pages[idx + 1]).ok().map(|(img, _)| img)
        } else {
            None
        };
        if self.webtoon_mode {
            let start = idx;
            let end = (idx + 6).min(self.pages.len());
            self.webtoon_images = (start..end)
                .filter_map(|pi| self.decode_entry(&self.pages[pi]).ok().map(|(im, _)| im))
                .collect();
        } else {
            self.webtoon_images.clear();
        }
    }

    pub fn set_page(&mut self, idx: usize) {
        if self.pages.is_empty() {
            return;
        }
        let next = idx.min(self.pages.len() - 1);
        if next != self.page_index {
            self.page_index = next;
            self.loaded_key = None;
            self.stage_scroll.set_offset(point(px(0.), px(0.)));
            self.save_progress();
        }
    }

    pub fn step_page(&mut self, dir: isize) {
        let step = if self.layout_mode == ComicLayoutMode::DoublePage { 2 } else { 1 };
        let next = (self.page_index as isize + dir * step).max(0) as usize;
        self.set_page(next);
    }

    pub fn step_visual(&mut self, visual_dir: isize) {
        let logical = if self.direction == ReadingDirection::RightToLeft { -visual_dir } else { visual_dir };
        self.step_page(logical);
    }

    pub fn is_bookmarked(&self, idx: usize) -> bool {
        self.bookmarks.contains(&idx)
    }

    pub fn toggle_bookmark(&mut self) {
        if self.pages.is_empty() {
            return;
        }
        if let Some(dir) = self.config_dir.as_deref() {
            let mut store = ComicBookmarksStore::load(dir);
            store.toggle(&self.path, self.page_index);
            store.save(dir);
            self.bookmarks = store.get(&self.path);
        }
    }
}

pub fn render_comic_view<V: 'static>(
    state: &ComicViewState,
    p: &Palette,
    cx: &mut Context<V>,
    on_page: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_fit: impl Fn(&mut V, ComicFitMode, &mut Context<V>) + 'static + Clone,
    on_layout: impl Fn(&mut V, ComicLayoutMode, &mut Context<V>) + 'static + Clone,
    on_direction: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_zoom: impl Fn(&mut V, f32, &mut Context<V>) + 'static + Clone,
    on_bookmark: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_toggle_sidebar: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_left_tab: impl Fn(&mut V, ComicLeftTab, &mut Context<V>) + 'static + Clone,
    on_mut: impl Fn(&mut V, Box<dyn FnOnce(&mut ComicViewState)>, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let total = state.pages.len();
    let cur = state.page_index;
    let can_prev = total > 0 && cur > 0;
    let can_next = total > 0 && cur + 1 < total;
    let bookmarked = state.is_bookmarked(cur);

    let tb_btn = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if active { p.accent } else { p.divider })
            .bg(if active { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if active { p.text } else { p.text_secondary })
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(label)
    };

    let nav_btn = |id: &'static str, label: &'static str, enabled: bool, target: usize, cx: &mut Context<V>| {
        let cb = on_page.clone();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .text_xs()
            .text_color(if enabled { p.text } else { p.text_tertiary })
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb(v, target, cx))))
            .child(label)
    };

    let cb_sb = on_toggle_sidebar.clone();
    let cb_bm = on_bookmark.clone();
    let cb_dir = on_direction.clone();
    let cb_zo = on_zoom.clone();
    let cb_zi = on_zoom.clone();
    let zoom_out = (state.zoom / 1.2).max(0.25);
    let zoom_in = (state.zoom * 1.2).min(4.0);

    let mut left_group = h_flex().gap_1().items_center();
    for (i, mode) in ComicFitMode::ALL.into_iter().enumerate() {
        let on = state.fit_mode == mode;
        let cb = on_fit.clone();
        left_group = left_group.child(
            div()
                .id(("cv-fit", i))
                .px_1p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb(v, mode, cx)))
                .child(mode.label()),
        );
    }
    left_group = left_group
        .child(tb_btn("cv-zo", "−", false).on_click(cx.listener(move |v, _, _, cx| cb_zo(v, zoom_out, cx))))
        .child(div().text_xs().text_color(p.text_tertiary).w(px(36.)).text_center().child(format!("{:.0}%", state.zoom * 100.0)))
        .child(tb_btn("cv-zi", "+", false).on_click(cx.listener(move |v, _, _, cx| cb_zi(v, zoom_in, cx))))
        .child(tb_btn("cv-sb-tog", "Sidebar", state.show_sidebar).on_click(cx.listener(move |v, _, _, cx| cb_sb(v, cx))));

    let center_nav = h_flex()
        .gap_1()
        .items_center()
        .child(nav_btn("cv-first", "«", can_prev, 0, cx))
        .child(nav_btn("cv-prev", "‹", can_prev, cur.saturating_sub(if state.layout_mode == ComicLayoutMode::DoublePage { 2 } else { 1 }), cx))
        .child(
            div()
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .child(if total == 0 { "0 / 0".into() } else { format!("{} / {}", cur + 1, total) }),
        )
        .child(nav_btn("cv-next", "›", can_next, cur + if state.layout_mode == ComicLayoutMode::DoublePage { 2 } else { 1 }, cx))
        .child(nav_btn("cv-last", "»", can_next, total.saturating_sub(1), cx));

    let cb_single = on_layout.clone();
    let cb_double = on_layout.clone();
    let mut_btn = |id: &'static str, lbl: String, active: bool, f: Box<dyn FnOnce(&mut ComicViewState)>, cx: &mut Context<V>| {
        let cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
        let cb = on_mut.clone();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if active { p.accent } else { p.divider })
            .bg(if active { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if active { p.text } else { p.text_secondary })
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(op) = cell.borrow_mut().take() {
                    cb(v, op, cx);
                }
            }))
            .child(lbl)
    };
    let right_group = h_flex()
        .gap_1()
        .items_center()
        .when(state.siblings.len() > 1, |d| {
            d.child(mut_btn("cv-arc-p", "⏮".into(), false, Box::new(|s| s.open_sibling(-1)), cx))
                .child(mut_btn("cv-arc-n", "⏭".into(), false, Box::new(|s| s.open_sibling(1)), cx))
        })
        .child(tb_btn("cv-bm", if bookmarked { "★" } else { "☆" }, bookmarked).on_click(cx.listener(move |v, _, _, cx| cb_bm(v, cx))))
        .child(tb_btn("cv-single", "Single", !state.webtoon_mode && state.layout_mode == ComicLayoutMode::SinglePage).on_click(cx.listener(move |v, _, _, cx| cb_single(v, ComicLayoutMode::SinglePage, cx))))
        .child(tb_btn("cv-double", "Double", !state.webtoon_mode && state.layout_mode == ComicLayoutMode::DoublePage).on_click(cx.listener(move |v, _, _, cx| cb_double(v, ComicLayoutMode::DoublePage, cx))))
        .child(mut_btn("cv-webtoon", "Webtoon".into(), state.webtoon_mode, Box::new(|s| { s.webtoon_mode = !s.webtoon_mode; s.loaded_key = None; }), cx))
        .when(!state.webtoon_mode && state.layout_mode == ComicLayoutMode::DoublePage, |d| {
            d.child(mut_btn("cv-cover", "Cover".into(), state.cover_alone, Box::new(|s| { s.cover_alone = !s.cover_alone; s.loaded_key = None; s.save_prefs(); }), cx))
        })
        .child(mut_btn("cv-rot", "↻".into(), state.rot_deg != 0, Box::new(|s| { s.rot_deg = (s.rot_deg + 90) % 360; s.loaded_key = None; }), cx))
        .child(mut_btn("cv-loupe", "🔍".into(), state.loupe_on, Box::new(|s| { s.loupe_on = !s.loupe_on; s.loupe_pos = None; }), cx))
        .child(mut_btn("cv-flt", state.filter_mode.label().into(), state.filter_mode != ComicFilter::Normal, Box::new(|s| { s.filter_mode = s.filter_mode.next(); s.save_prefs(); }), cx))
        .child(tb_btn("cv-rtl", state.direction.label(), state.direction == ReadingDirection::RightToLeft).on_click(cx.listener(move |v, _, _, cx| cb_dir(v, cx))))
        .when_some(state.current_dims, |d, (w, h)| {
            d.child(div().text_xs().text_color(p.text_tertiary).pl_1().child(format!("{w}×{h}")))
        });

    let toolbar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_2()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(p.divider)
        .child(left_group)
        .child(center_nav)
        .child(right_group);

    let sidebar = state.show_sidebar.then(|| {
        let cb_tp = on_left_tab.clone();
        let cb_tb = on_left_tab.clone();
        let tab_bar = h_flex()
            .flex_shrink_0()
            .gap_1()
            .p_1p5()
            .border_b_1()
            .border_color(p.divider)
            .child(tb_btn("cv-lt-pg", "Pages", state.left_tab == ComicLeftTab::Pages).on_click(cx.listener(move |v, _, _, cx| cb_tp(v, ComicLeftTab::Pages, cx))))
            .child(tb_btn("cv-lt-bm", "Bookmarks", state.left_tab == ComicLeftTab::Bookmarks).on_click(cx.listener(move |v, _, _, cx| cb_tb(v, ComicLeftTab::Bookmarks, cx))));

        let mut list = v_flex()
            .id("cv-pages")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .overflow_y_scroll()
            .p_1p5()
            .gap_0p5();

        match state.left_tab {
            ComicLeftTab::Pages => {
                for (i, name) in state.pages.iter().enumerate() {
                    let on = i == cur;
                    let star = state.is_bookmarked(i);
                    let short = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone());
                    let cb = on_page.clone();
                    list = list.child(
                        h_flex()
                            .id(("cv-pg", i))
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1p5()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                            .child(div().text_xs().text_color(p.text_tertiary).w(px(26.)).flex_shrink_0().child(format!("{}", i + 1)))
                            .child(div().text_xs().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(short))
                            .when(star, |d| d.child(div().text_xs().text_color(p.accent).child("★"))),
                    );
                }
            }
            ComicLeftTab::Bookmarks => {
                if state.bookmarks.is_empty() {
                    list = list.child(div().p_2().text_xs().text_color(p.text_tertiary).child("No bookmarks yet. Click ☆ to bookmark a page."));
                } else {
                    for (k, &pi) in state.bookmarks.iter().enumerate() {
                        let short = state.pages.get(pi).and_then(|n| Path::new(n).file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let cb = on_page.clone();
                        list = list.child(
                            h_flex()
                                .id(("cv-bmk", k))
                                .w_full()
                                .px_2()
                                .py_1()
                                .gap_1p5()
                                .rounded(theme::RADIUS_SM)
                                .cursor_pointer()
                                .text_color(p.accent)
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, pi, cx)))
                                .child(div().text_xs().child(format!("★ {}", pi + 1)))
                                .child(div().text_xs().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(short)),
                        );
                    }
                }
            }
        }

        let pct = if total == 0 { 0 } else { ((cur + 1) * 100) / total };
        let sb_footer = h_flex()
            .flex_shrink_0()
            .px_2()
            .py_1p5()
            .gap_2()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .child(div().text_xs().text_color(p.text_secondary).child(format!("{} / {}", cur + 1, total)))
            .child(div().flex_1().h(px(4.)).rounded_full().bg(p.divider).overflow_hidden().child(div().h_full().w(relative(pct as f32 / 100.0)).bg(p.accent)))
            .child(div().text_xs().text_color(p.text_tertiary).child(format!("{pct}%")));

        v_flex()
            .w(px(220.))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .border_r_1()
            .border_color(p.divider)
            .child(tab_bar)
            .child(list)
            .child(sb_footer)
    });

    let viewer: AnyElement = if let Some(img1) = state.current_image.clone() {
        let fit_mode = state.fit_mode;
        let show_sidebar = state.show_sidebar;
        let cur_zoom = state.zoom;
        let step_size = if state.layout_mode == ComicLayoutMode::DoublePage { 2 } else { 1 };
        let is_rtl = state.direction == ReadingDirection::RightToLeft;
        let cb_w_zoom = on_zoom.clone();
        let cb_w_page = on_page.clone();
        let cb_click_page = on_page.clone();
        let cb_dbl_fit = on_fit.clone();

        let fit_el = |im: Arc<RenderImage>| match state.fit_mode {
            ComicFitMode::FitPage => img(im).max_w_full().max_h_full().object_fit(ObjectFit::Contain),
            ComicFitMode::FitWidth => img(im).w_full().object_fit(ObjectFit::Contain),
            ComicFitMode::FitHeight => img(im).h_full().object_fit(ObjectFit::Contain),
            ComicFitMode::Actual => match state.current_dims {
                Some((w, h)) => img(im).w(px(w as f32 * state.zoom)).h(px(h as f32 * state.zoom)),
                None => img(im),
            },
        };
        let content: AnyElement = if state.webtoon_mode && !state.webtoon_images.is_empty() {
            v_flex()
                .w_full()
                .items_center()
                .gap(px(state.webtoon_gap_px as f32))
                .children(state.webtoon_images.iter().cloned().map(|im| img(im).max_w_full().object_fit(ObjectFit::Contain)))
                .into_any_element()
        } else if let Some(img2) = state.second_image.clone() {
            let (left, right) = if is_rtl { (img2, img1.clone()) } else { (img1.clone(), img2) };
            h_flex()
                .gap_2()
                .h_full()
                .items_center()
                .justify_center()
                .child(img(left).max_w_1_2().max_h_full().object_fit(ObjectFit::Contain))
                .child(img(right).max_w_1_2().max_h_full().object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            fit_el(img1.clone()).into_any_element()
        };
        let filter_tint: Option<Rgba> = match state.filter_mode {
            ComicFilter::Normal => None,
            ComicFilter::Warm => Some(rgba(0xf59e0b18)),
            ComicFilter::HighContrast => Some(rgba(0x00000022)),
            ComicFilter::Invert => Some(rgba(0xffffff28)),
        };
        let cb_hover_loupe = on_mut.clone();
        let cb_wheel_step = on_mut.clone();
        let loupe_on = state.loupe_on;
        let loupe_pos = state.loupe_pos;
        let loupe_zoom = state.loupe_zoom;
        let debounce_ms = state.wheel_debounce_ms;
        let wheel_inv = state.wheel_invert;
        let is_webtoon = state.webtoon_mode;
        let _ = &cb_w_page;
        div()
            .id("cv-stage")
            .track_scroll(&state.stage_scroll)
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_hidden()
            .overflow_y_scroll()
            .flex()
            .items_start()
            .justify_center()
            .p_3()
            .on_mouse_move(cx.listener(move |v, ev: &MouseMoveEvent, _, cx| {
                if loupe_on {
                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                    cb_hover_loupe(v, Box::new(move |s| s.loupe_pos = Some(pos)), cx);
                }
            }))
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(l) => l.y * 24.0,
                };
                if dy.abs() < 0.01 {
                    return;
                }
                if ev.modifiers.control {
                    let factor = 1.15_f32.powf((dy / 100.0).clamp(-3.0, 3.0));
                    cb_w_zoom(v, (cur_zoom * factor).clamp(0.25, 4.0), cx);
                    cx.stop_propagation();
                } else if !is_webtoon && matches!(fit_mode, ComicFitMode::FitPage | ComicFitMode::FitHeight) {
                    cb_wheel_step(v, Box::new(move |s| {
                        let elapsed = s.last_wheel_step.lock().ok().and_then(|g| g.map(|t| t.elapsed().as_millis()));
                        if let Some(step) = should_step_page(elapsed, debounce_ms, dy, wheel_inv) {
                            if let Ok(mut g) = s.last_wheel_step.lock() {
                                *g = Some(std::time::Instant::now());
                            }
                            s.step_page(step);
                        }
                    }), cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, ev: &MouseDownEvent, window, cx| {
                if ev.click_count == 2 {
                    let next = if fit_mode == ComicFitMode::FitPage { ComicFitMode::Actual } else { ComicFitMode::FitPage };
                    cb_dbl_fit(v, next, cx);
                    return;
                }
                let w = f32::from(window.viewport_size().width).max(1.0);
                let x = f32::from(ev.position.x);
                let side_w = if show_sidebar { 220.0 } else { 0.0 };
                let rel_x = ((x - side_w) / (w - side_w).max(1.0)).clamp(0.0, 1.0);
                if rel_x < 0.25 {
                    let target = if is_rtl { (cur + step_size).min(total.saturating_sub(1)) } else { cur.saturating_sub(step_size) };
                    if target != cur {
                        cb_click_page(v, target, cx);
                    }
                } else if rel_x > 0.75 {
                    let target = if is_rtl { cur.saturating_sub(step_size) } else { (cur + step_size).min(total.saturating_sub(1)) };
                    if target != cur {
                        cb_click_page(v, target, cx);
                    }
                }
            }))
            .child(content)
            .when_some(filter_tint, |d, tint| {
                d.child(div().absolute().inset_0().bg(tint))
            })
            .when(loupe_on && loupe_pos.is_some(), |d| {
                let (lx, ly) = loupe_pos.unwrap_or((200.0, 200.0));
                let sz = 160.0;
                d.child(
                    div()
                        .absolute()
                        .left(px((lx - sz * 0.5 - if show_sidebar { 220.0 } else { 0.0 }).max(8.0)))
                        .top(px((ly - sz * 0.5 - 80.0).max(8.0)))
                        .w(px(sz))
                        .h(px(sz))
                        .rounded_full()
                        .border_2()
                        .border_color(p.accent)
                        .bg(p.window_bg)
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(img(img1).w(px(sz * loupe_zoom)).h(px(sz * loupe_zoom)).object_fit(ObjectFit::Cover)),
                )
            })
            .into_any_element()
    } else {
        div()
            .flex_1()
            .p_6()
            .text_sm()
            .text_color(p.text_secondary)
            .child(state.error.clone().unwrap_or_else(|| "Loading comic page…".into()))
            .into_any_element()
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(toolbar)
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_start()
                .overflow_hidden()
                .when_some(sidebar, |d, sb| d.child(sb))
                .child(div().relative().flex_1().min_w_0().min_h_0().h_full().overflow_hidden().child(viewer).child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&state.stage_scroll)
                        .id("cv-stage-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                )),
        )
        .into_any_element()
}
