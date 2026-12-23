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
    ComicBookmarksStore, ComicFitMode, ComicLayoutMode, ComicViewerConfig, ReadingDirection, is_image_file, natural_cmp,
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
    pub zoom: f32,
    pub show_sidebar: bool,
    pub left_tab: ComicLeftTab,
    pub bookmarks: Vec<usize>,
    pub current_image: Option<Arc<RenderImage>>,
    pub second_image: Option<Arc<RenderImage>>,
    pub current_dims: Option<(u32, u32)>,
    pub loaded_key: Option<(usize, ComicLayoutMode)>,
    pub error: Option<String>,
    pub listed: bool,
    pub stage_scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
    cache_dir: PathBuf,
}

impl ComicViewState {
    pub fn new(path: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(ComicViewerConfig::load).unwrap_or_default();
        let bookmarks = config_dir
            .as_deref()
            .map(|d| ComicBookmarksStore::load(d).get(&path))
            .unwrap_or_default();
        let cache_dir = config_dir
            .as_deref()
            .map(|d| d.join("cache").join("comic"))
            .unwrap_or_else(|| std::env::temp_dir().join("rustyfiles-comic"));
        Self {
            path,
            pages: Vec::new(),
            page_index: 0,
            fit_mode: cfg.fit_mode,
            layout_mode: cfg.layout_mode,
            direction: cfg.reading_direction,
            webtoon_mode: false,
            zoom: 1.0,
            show_sidebar: cfg.show_page_sidebar,
            left_tab: ComicLeftTab::Pages,
            bookmarks,
            current_image: None,
            second_image: None,
            current_dims: None,
            loaded_key: None,
            error: None,
            listed: false,
            stage_scroll: ScrollHandle::new(),
            config_dir,
            cache_dir,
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
        let buf = image::RgbaImage::from_raw(bgra.width, bgra.height, bgra.data)
            .ok_or_else(|| "Invalid RGBA buffer.".to_string())?;
        Ok((Arc::new(RenderImage::new(vec![image::Frame::new(buf)])), (dec.width, dec.height)))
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
                    self.pages = imgs;
                }
                Err(e) => {
                    self.error = Some(format!("Failed to read comic archive: {e}"));
                    return;
                }
            }
        }
        let key = (self.page_index, self.layout_mode);
        if self.pages.is_empty() || self.loaded_key == Some(key) {
            return;
        }
        let idx = self.page_index.min(self.pages.len() - 1);
        self.page_index = idx;
        self.loaded_key = Some((idx, self.layout_mode));

        let _ = std::fs::remove_dir_all(&self.cache_dir);
        let _ = std::fs::create_dir_all(&self.cache_dir);

        match self.decode_entry(&self.pages[idx]) {
            Ok((img, dims)) => {
                self.current_image = Some(img);
                self.current_dims = Some(dims);
                self.error = None;
            }
            Err(e) => {
                self.current_image = None;
                self.second_image = None;
                self.current_dims = None;
                self.error = Some(e);
                return;
            }
        }
        self.second_image = if self.layout_mode == ComicLayoutMode::DoublePage && idx + 1 < self.pages.len() {
            self.decode_entry(&self.pages[idx + 1]).ok().map(|(img, _)| img)
        } else {
            None
        };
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
    let right_group = h_flex()
        .gap_1()
        .items_center()
        .child(tb_btn("cv-bm", if bookmarked { "★" } else { "☆" }, bookmarked).on_click(cx.listener(move |v, _, _, cx| cb_bm(v, cx))))
        .child(tb_btn("cv-single", "Single", state.layout_mode == ComicLayoutMode::SinglePage).on_click(cx.listener(move |v, _, _, cx| cb_single(v, ComicLayoutMode::SinglePage, cx))))
        .child(tb_btn("cv-double", "Double", state.layout_mode == ComicLayoutMode::DoublePage).on_click(cx.listener(move |v, _, _, cx| cb_double(v, ComicLayoutMode::DoublePage, cx))))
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

        v_flex()
            .w(px(220.))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .border_r_1()
            .border_color(p.divider)
            .child(tab_bar)
            .child(list)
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
        let content: AnyElement = if let Some(img2) = state.second_image.clone() {
            let (left, right) = if is_rtl { (img2, img1) } else { (img1, img2) };
            h_flex()
                .gap_2()
                .h_full()
                .items_center()
                .justify_center()
                .child(img(left).max_w_1_2().max_h_full().object_fit(ObjectFit::Contain))
                .child(img(right).max_w_1_2().max_h_full().object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            fit_el(img1).into_any_element()
        };
        div()
            .id("cv-stage")
            .track_scroll(&state.stage_scroll)
        .overflow_scroll()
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
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 100.0,
                    ScrollDelta::Lines(l) => l.y / 3.0,
                };
                if dy == 0.0 {
                    return;
                }
                if ev.modifiers.control {
                    let factor = 1.15_f32.powf(dy.clamp(-3.0, 3.0));
                    cb_w_zoom(v, (cur_zoom * factor).clamp(0.25, 4.0), cx);
                    cx.stop_propagation();
                } else if matches!(fit_mode, ComicFitMode::FitPage | ComicFitMode::FitHeight) {
                    let next = if dy < 0.0 {
                        (cur + step_size).min(total.saturating_sub(1))
                    } else {
                        cur.saturating_sub(step_size)
                    };
                    if next != cur {
                        cb_w_page(v, next, cx);
                    }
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
