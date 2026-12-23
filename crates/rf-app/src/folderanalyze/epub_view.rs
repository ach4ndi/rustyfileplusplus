//! EPUB ebook viewer tab (`.epub`) modeled after ComicPersonal:
//! - 3-section toolbar: Left (Sidebar, Reading themes: Dark/Sepia/Light/Slate/E-Ink) · Center (« ‹ N / M › ») · Right (★ Bookmark, A-/A+)
//! - Left sidebar with `Chapters` and `Bookmarks` tabs (persisted portably in `config\epub_bookmarks.json`).

use std::path::{Path, PathBuf};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::media_config::{EpubBookmark, EpubBookmarksStore, EpubViewerConfig, ReflowTheme, html_to_text, natural_cmp};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EpubLeftTab {
    #[default]
    Chapters,
    Bookmarks,
}

#[derive(Clone, Debug)]
pub struct EpubChapter {
    pub title: String,
    pub entry_path: String,
}

pub struct EpubViewState {
    pub path: PathBuf,
    pub chapters: Vec<EpubChapter>,
    pub chapter_index: usize,
    pub chapter_text: String,
    pub loaded_chapter: Option<usize>,
    pub font_size: u32,
    pub theme: ReflowTheme,
    pub show_sidebar: bool,
    pub left_tab: EpubLeftTab,
    pub bookmarks: Vec<EpubBookmark>,
    pub error: Option<String>,
    pub listed: bool,
    pub reader_scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
    cache_dir: PathBuf,
}

impl EpubViewState {
    pub fn new(path: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(EpubViewerConfig::load).unwrap_or_default();
        let bookmarks = config_dir
            .as_deref()
            .map(|d| EpubBookmarksStore::load(d).get(&path))
            .unwrap_or_default();
        let cache_dir = config_dir
            .as_deref()
            .map(|d| d.join("cache").join("epub"))
            .unwrap_or_else(|| std::env::temp_dir().join("rustyfiles-epub"));
        Self {
            path,
            chapters: Vec::new(),
            chapter_index: 0,
            chapter_text: String::new(),
            loaded_chapter: None,
            font_size: cfg.font_size_px.clamp(12, 32),
            theme: cfg.theme,
            show_sidebar: cfg.show_toc_sidebar,
            left_tab: EpubLeftTab::Chapters,
            bookmarks,
            error: None,
            listed: false,
            reader_scroll: ScrollHandle::new(),
            config_dir,
            cache_dir,
        }
    }

    pub fn ensure_loaded(&mut self) {
        let is_fb2 = self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fb2"));
        if is_fb2 {
            if !self.listed {
                self.listed = true;
                match std::fs::read_to_string(&self.path) {
                    Ok(xml) => {
                        let title = self
                            .path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Book".into());
                        self.chapters = vec![EpubChapter { title, entry_path: "body".into() }];
                        self.chapter_index = 0;
                        self.loaded_chapter = Some(0);
                        self.chapter_text = html_to_text(&xml);
                        self.error = None;
                    }
                    Err(e) => {
                        self.error = Some(format!("Failed to read FB2 file: {e}"));
                    }
                }
            }
            return;
        }
        if !self.listed {
            self.listed = true;
            match rf_archive::list(&self.path) {
                Ok(entries) => {
                    let mut chs: Vec<EpubChapter> = entries
                        .into_iter()
                        .filter(|e| !e.is_dir)
                        .filter(|e| {
                            let low = e.path.to_ascii_lowercase();
                            (low.ends_with(".xhtml") || low.ends_with(".html") || low.ends_with(".htm"))
                                && !low.contains("toc.xhtml")
                                && !low.contains("nav.xhtml")
                        })
                        .map(|e| {
                            let title = Path::new(&e.path)
                                .file_stem()
                                .map(|s| s.to_string_lossy().replace(['_', '-'], " "))
                                .unwrap_or_else(|| e.path.clone());
                            EpubChapter { title, entry_path: e.path }
                        })
                        .collect();
                    chs.sort_by(|a, b| natural_cmp(&a.entry_path, &b.entry_path));
                    if chs.is_empty() {
                        self.error = Some("No readable XHTML chapters found in this EPUB.".into());
                    }
                    self.chapters = chs;
                }
                Err(e) => {
                    self.error = Some(format!("Failed to read EPUB archive: {e}"));
                    return;
                }
            }
        }
        if self.chapters.is_empty() || self.loaded_chapter == Some(self.chapter_index) {
            return;
        }
        let idx = self.chapter_index.min(self.chapters.len() - 1);
        self.chapter_index = idx;
        self.loaded_chapter = Some(idx);
        let entry = self.chapters[idx].entry_path.clone();

        let _ = std::fs::remove_dir_all(&self.cache_dir);
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let opts = rf_archive::Options {
            only: vec![entry.clone()],
            max_bytes: Some(16 * 1024 * 1024),
            ..Default::default()
        };
        if let Err(e) = rf_archive::extract_with(&self.path, &self.cache_dir, &opts, &mut |_| {}, &|| false) {
            self.error = Some(format!("Failed to extract chapter {entry}: {e}"));
            return;
        }
        let file_path = self.cache_dir.join(entry.replace('/', std::path::MAIN_SEPARATOR_STR));
        match std::fs::read_to_string(&file_path) {
            Ok(html) => {
                self.chapter_text = html_to_text(&html);
                self.error = None;
            }
            Err(e) => {
                self.error = Some(format!("Failed to read chapter text: {e}"));
            }
        }
    }

    pub fn set_chapter(&mut self, idx: usize) {
        if self.chapters.is_empty() {
            return;
        }
        let next = idx.min(self.chapters.len() - 1);
        if next != self.chapter_index {
            self.chapter_index = next;
            self.loaded_chapter = None;
            self.reader_scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    pub fn scroll_by(&self, dy: f32) {
        let cur = self.reader_scroll.offset();
        let max_y = f32::from(self.reader_scroll.max_offset().y).max(0.0);
        let next_y = (f32::from(cur.y) + dy).clamp(-max_y, 0.0);
        self.reader_scroll.set_offset(point(cur.x, px(next_y)));
    }

    pub fn scroll_to_top(&self) {
        self.reader_scroll.set_offset(point(px(0.), px(0.)));
    }

    pub fn scroll_to_bottom(&self) {
        let max_y = f32::from(self.reader_scroll.max_offset().y).max(0.0);
        self.reader_scroll.set_offset(point(px(0.), px(-max_y)));
    }

    pub fn is_bookmarked(&self, idx: usize) -> bool {
        self.bookmarks.iter().any(|b| b.chapter_index == idx)
    }

    pub fn toggle_bookmark(&mut self) {
        if self.chapters.is_empty() {
            return;
        }
        let idx = self.chapter_index;
        let title = self.chapters[idx].title.clone();
        if let Some(dir) = self.config_dir.as_deref() {
            let mut store = EpubBookmarksStore::load(dir);
            store.toggle(&self.path, idx, title);
            store.save(dir);
            self.bookmarks = store.get(&self.path);
        }
    }
}

pub fn render_epub_view<V: 'static>(
    state: &EpubViewState,
    p: &Palette,
    cx: &mut Context<V>,
    on_chapter: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_font_size: impl Fn(&mut V, u32, &mut Context<V>) + 'static + Clone,
    on_theme: impl Fn(&mut V, ReflowTheme, &mut Context<V>) + 'static + Clone,
    on_bookmark: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_toggle_sidebar: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_left_tab: impl Fn(&mut V, EpubLeftTab, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let total = state.chapters.len();
    let cur = state.chapter_index;
    let can_prev = total > 0 && cur > 0;
    let can_next = total > 0 && cur + 1 < total;
    let bookmarked = state.is_bookmarked(cur);
    let (bg_hex, fg_hex) = state.theme.colors();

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
        let cb = on_chapter.clone();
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
    let mut left_group = h_flex()
        .gap_1()
        .items_center()
        .child(tb_btn("ep-sb-tog", "Sidebar", state.show_sidebar).on_click(cx.listener(move |v, _, _, cx| cb_sb(v, cx))));
    for (i, th) in ReflowTheme::ALL.into_iter().enumerate() {
        let on = state.theme == th;
        let cb = on_theme.clone();
        left_group = left_group.child(
            div()
                .id(("ep-th", i))
                .px_1p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb(v, th, cx)))
                .child(th.label()),
        );
    }

    let center_nav = h_flex()
        .gap_1()
        .items_center()
        .child(nav_btn("ep-first", "«", can_prev, 0, cx))
        .child(nav_btn("ep-prev", "‹", can_prev, cur.saturating_sub(1), cx))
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
        .child(nav_btn("ep-next", "›", can_next, cur + 1, cx))
        .child(nav_btn("ep-last", "»", can_next, total.saturating_sub(1), cx));

    let cb_bm = on_bookmark.clone();
    let cb_minus = on_font_size.clone();
    let cb_plus = on_font_size.clone();
    let sz_minus = state.font_size.saturating_sub(2).max(12);
    let sz_plus = (state.font_size + 2).min(32);

    let right_group = h_flex()
        .gap_1()
        .items_center()
        .child(tb_btn("ep-bm", if bookmarked { "★" } else { "☆" }, bookmarked).on_click(cx.listener(move |v, _, _, cx| cb_bm(v, cx))))
        .child(tb_btn("ep-sz-m", "A-", false).on_click(cx.listener(move |v, _, _, cx| cb_minus(v, sz_minus, cx))))
        .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} px", state.font_size)))
        .child(tb_btn("ep-sz-p", "A+", false).on_click(cx.listener(move |v, _, _, cx| cb_plus(v, sz_plus, cx))));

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
        let cb_tc = on_left_tab.clone();
        let cb_tb = on_left_tab.clone();
        let tab_bar = h_flex()
            .flex_shrink_0()
            .gap_1()
            .p_1p5()
            .border_b_1()
            .border_color(p.divider)
            .child(tb_btn("ep-lt-ch", "Chapters", state.left_tab == EpubLeftTab::Chapters).on_click(cx.listener(move |v, _, _, cx| cb_tc(v, EpubLeftTab::Chapters, cx))))
            .child(tb_btn("ep-lt-bm", "Bookmarks", state.left_tab == EpubLeftTab::Bookmarks).on_click(cx.listener(move |v, _, _, cx| cb_tb(v, EpubLeftTab::Bookmarks, cx))));

        let mut list = v_flex()
            .id("ep-sb-list")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .overflow_y_scroll()
            .p_1p5()
            .gap_0p5();

        match state.left_tab {
            EpubLeftTab::Chapters => {
                for (i, ch) in state.chapters.iter().enumerate() {
                    let on = i == cur;
                    let star = state.is_bookmarked(i);
                    let cb = on_chapter.clone();
                    list = list.child(
                        h_flex()
                            .id(("ep-ch", i))
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                            .child(div().text_xs().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(ch.title.clone()))
                            .when(star, |d| d.child(div().text_xs().text_color(p.accent).child("★"))),
                    );
                }
            }
            EpubLeftTab::Bookmarks => {
                if state.bookmarks.is_empty() {
                    list = list.child(div().p_2().text_xs().text_color(p.text_tertiary).child("No bookmarks yet. Click ☆ to bookmark a chapter."));
                } else {
                    for (i, bm) in state.bookmarks.iter().enumerate() {
                        let target = bm.chapter_index;
                        let cb = on_chapter.clone();
                        list = list.child(
                            div()
                                .id(("ep-bmk", i))
                                .w_full()
                                .px_2()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .text_xs()
                                .text_color(p.accent)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, target, cx)))
                                .child(format!("★ {}", bm.chapter_title)),
                        );
                    }
                }
            }
        }

        v_flex()
            .w(px(230.))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .border_r_1()
            .border_color(p.divider)
            .child(tab_bar)
            .child(list)
    });

    let body: AnyElement = if let Some(err) = &state.error {
        div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
    } else {
        let title = state.chapters.get(cur).map(|c| c.title.clone()).unwrap_or_default();
        let cb_fs = on_font_size.clone();
        let cur_fs = state.font_size;
        v_flex()
            .id("ep-reader")
            .track_scroll(&state.reader_scroll)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(rgb(bg_hex))
            .overflow_hidden()
            .overflow_y_scroll()
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                if !ev.modifiers.control {
                    return;
                }
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                    ScrollDelta::Lines(l) => l.y,
                };
                if dy == 0.0 {
                    return;
                }
                let next_fs = if dy > 0.0 { (cur_fs + 2).min(32) } else { cur_fs.saturating_sub(2).max(12) };
                if next_fs != cur_fs {
                    cb_fs(v, next_fs, cx);
                    cx.stop_propagation();
                }
            }))
            .p_6()
            .gap_3()
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).text_color(rgb(fg_hex)).child(title))
            .children(state.chapter_text.split("\n\n").map(|para| {
                div()
                    .max_w(px(760.))
                    .text_size(px(state.font_size as f32))
                    .line_height(relative(1.6))
                    .text_color(rgb(fg_hex))
                    .child(para.to_string())
            }))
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
                .child(div().relative().flex_1().min_w_0().min_h_0().h_full().overflow_hidden().child(body).child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&state.reader_scroll)
                        .id("ep-reader-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                )),
        )
        .into_any_element()
}
