//! EPUB ebook viewer tab (`.epub`) modeled after ComicPersonal:
//! - 3-section toolbar: Left (Sidebar, Reading themes: Dark/Sepia/Light/Slate/E-Ink) · Center (« ‹ N / M › ») · Right (★ Bookmark, A-/A+)
//! - Left sidebar with `Chapters` and `Bookmarks` tabs (persisted portably in `config\epub_bookmarks.json`).

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::media_config::{
    EpubAnnotation, EpubAnnotationsStore, EpubBookmark, EpubBookmarksStore, EpubFontFamily,
    EpubViewerConfig, HighlightColor, ReadingProgress, ReadingProgressStore, ReflowTheme,
    html_to_text, natural_cmp, paginate_paragraphs_2col,
};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EpubLeftTab {
    #[default]
    Chapters,
    Annotations,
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
    pub paragraphs: Vec<String>,
    pub loaded_chapter: Option<usize>,
    pub font_size: u32,
    pub font_family: EpubFontFamily,
    pub theme: ReflowTheme,
    pub spread_2col: bool,
    pub spread_page: usize,
    pub show_sidebar: bool,
    pub show_typography: bool,
    pub show_search: bool,
    pub search_query: String,
    pub search_input: Option<Entity<InputState>>,
    pub search_hits: Vec<(usize, String, usize, String)>,
    pub selected_para: Option<usize>,
    pub editing_note_para: Option<usize>,
    pub note_draft: String,
    pub note_input: Option<Entity<InputState>>,
    pub left_tab: EpubLeftTab,
    pub bookmarks: Vec<EpubBookmark>,
    pub annotations: Vec<EpubAnnotation>,
    pub error: Option<String>,
    pub listed: bool,
    pub reader_scroll: ScrollHandle,
    pub auto_save: bool,
    pub remember_progress: bool,
    pub line_height_pct: u32,
    pub max_width_px: u32,
    pub show_reading_time: bool,
    pub show_footer_progress: bool,
    pub notice: Option<String>,
    config_dir: Option<PathBuf>,
    cache_dir: PathBuf,
}

impl EpubViewState {
    pub fn save_prefs(&self) {
        if !self.auto_save {
            return;
        }
        if let Some(d) = &self.config_dir {
            let mut c = EpubViewerConfig::load(d);
            c.font_size_px = self.font_size;
            c.show_toc_sidebar = self.show_sidebar;
            c.theme = self.theme;
            c.line_height_pct = self.line_height_pct;
            c.max_width_px = self.max_width_px;
            c.spread_2col = self.spread_2col;
            c.font_family = self.font_family;
            c.save(d);
        }
    }

    pub fn save_progress(&self) {
        if !self.remember_progress {
            return;
        }
        if let Some(d) = &self.config_dir {
            let mut st = ReadingProgressStore::load(d);
            st.set(&self.path, ReadingProgress { chapter_or_page: self.chapter_index, spread_page: self.spread_page });
            st.save(d);
        }
    }

    pub fn save_annotations(&self) {
        if let Some(d) = &self.config_dir {
            let mut st = EpubAnnotationsStore::load(d);
            st.set(&self.path, self.annotations.clone());
            st.save(d);
        }
    }

    pub fn new(path: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(EpubViewerConfig::load).unwrap_or_default();
        let bookmarks = config_dir
            .as_deref()
            .map(|d| EpubBookmarksStore::load(d).get(&path))
            .unwrap_or_default();
        let annotations = config_dir
            .as_deref()
            .map(|d| EpubAnnotationsStore::load(d).get(&path))
            .unwrap_or_default();
        let saved = if cfg.remember_progress {
            config_dir.as_deref().and_then(|d| ReadingProgressStore::load(d).get(&path))
        } else {
            None
        };
        let cache_dir = config_dir
            .as_deref()
            .map(|d| d.join("cache").join("epub"))
            .unwrap_or_else(|| std::env::temp_dir().join("rustyfiles-epub"));
        Self {
            path,
            chapters: Vec::new(),
            chapter_index: saved.as_ref().map(|p| p.chapter_or_page).unwrap_or(0),
            chapter_text: String::new(),
            paragraphs: Vec::new(),
            loaded_chapter: None,
            font_size: cfg.font_size_px.clamp(12, 32),
            font_family: cfg.font_family,
            theme: cfg.theme,
            spread_2col: cfg.spread_2col,
            spread_page: saved.map(|p| p.spread_page).unwrap_or(0),
            show_sidebar: cfg.show_toc_sidebar,
            show_typography: false,
            show_search: false,
            search_query: String::new(),
            search_input: None,
            search_hits: Vec::new(),
            selected_para: None,
            editing_note_para: None,
            note_draft: String::new(),
            note_input: None,
            left_tab: EpubLeftTab::Chapters,
            bookmarks,
            annotations,
            error: None,
            listed: false,
            reader_scroll: ScrollHandle::new(),
            auto_save: cfg.auto_save_toolbar,
            remember_progress: cfg.remember_progress,
            line_height_pct: cfg.line_height_pct.clamp(120, 220),
            max_width_px: cfg.max_width_px.clamp(520, 1400),
            show_reading_time: cfg.show_reading_time,
            show_footer_progress: cfg.show_footer_progress,
            notice: None,
            config_dir,
            cache_dir,
        }
    }

    fn set_chapter_text(&mut self, text: String) {
        self.paragraphs = text
            .split("\n\n")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        if self.paragraphs.is_empty() && !text.trim().is_empty() {
            self.paragraphs = text.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
        }
        self.chapter_text = text;
        self.selected_para = None;
        self.editing_note_para = None;
    }

    pub fn run_search(&mut self) {
        self.search_hits.clear();
        let needle = self.search_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return;
        }
        for (pi, para) in self.paragraphs.iter().enumerate() {
            if para.to_ascii_lowercase().contains(&needle) {
                let title = self.chapters.get(self.chapter_index).map(|c| c.title.clone()).unwrap_or_default();
                let snip: String = para.chars().take(120).collect();
                self.search_hits.push((self.chapter_index, title, pi, snip));
                if self.search_hits.len() >= 100 {
                    break;
                }
            }
        }
    }

    pub fn set_highlight(&mut self, para_idx: usize, color: HighlightColor) {
        let Some(quote) = self.paragraphs.get(para_idx).cloned() else { return };
        let ch_title = self.chapters.get(self.chapter_index).map(|c| c.title.clone()).unwrap_or_default();
        if let Some(ex) = self.annotations.iter_mut().find(|a| a.chapter_index == self.chapter_index && a.paragraph_index == para_idx) {
            ex.color = color;
        } else {
            self.annotations.push(EpubAnnotation {
                chapter_index: self.chapter_index,
                chapter_title: ch_title,
                paragraph_index: para_idx,
                quote: quote.chars().take(160).collect(),
                note: String::new(),
                color,
            });
        }
        self.save_annotations();
    }

    pub fn save_note_for_para(&mut self, para_idx: usize, note: String) {
        let Some(quote) = self.paragraphs.get(para_idx).cloned() else { return };
        let ch_title = self.chapters.get(self.chapter_index).map(|c| c.title.clone()).unwrap_or_default();
        if let Some(ex) = self.annotations.iter_mut().find(|a| a.chapter_index == self.chapter_index && a.paragraph_index == para_idx) {
            ex.note = note;
        } else {
            self.annotations.push(EpubAnnotation {
                chapter_index: self.chapter_index,
                chapter_title: ch_title,
                paragraph_index: para_idx,
                quote: quote.chars().take(160).collect(),
                note,
                color: HighlightColor::Yellow,
            });
        }
        self.editing_note_para = None;
        self.save_annotations();
    }

    pub fn clear_annotation(&mut self, para_idx: usize) {
        self.annotations.retain(|a| !(a.chapter_index == self.chapter_index && a.paragraph_index == para_idx));
        self.save_annotations();
    }

    pub fn export_annotations_md(&mut self) {
        let title = self.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Book".into());
        let mut md = format!("# {title} — Highlights & Notes\n\n");
        for a in &self.annotations {
            md.push_str(&format!("## {} (Paragraph {})\n\n> {}\n\n", a.chapter_title, a.paragraph_index + 1, a.quote));
            if !a.note.trim().is_empty() {
                md.push_str(&format!("**Note:** {}\n\n", a.note.trim()));
            }
        }
        if let Some(parent) = self.path.parent() {
            let out = parent.join(format!("{title}_notes.md"));
            match std::fs::write(&out, md) {
                Ok(()) => self.notice = Some(format!("Exported notes to {}", out.display())),
                Err(e) => self.notice = Some(format!("Export failed: {e}")),
            }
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
                        self.set_chapter_text(html_to_text(&xml));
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
                self.set_chapter_text(html_to_text(&html));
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
            self.spread_page = 0;
            self.loaded_chapter = None;
            self.reader_scroll.set_offset(point(px(0.), px(0.)));
            self.save_progress();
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
    on_mut: impl Fn(&mut V, Box<dyn FnOnce(&mut EpubViewState)>, &mut Context<V>) + 'static + Clone,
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
    let mut_btn = |id: &'static str, lbl: String, active: bool, f: Box<dyn FnOnce(&mut EpubViewState)>, cx: &mut Context<V>| {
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
        .child(mut_btn("ep-lyt", if state.spread_2col { "2-Col Spread".into() } else { "Scroll".into() }, state.spread_2col, Box::new(|s| { s.spread_2col = !s.spread_2col; s.spread_page = 0; s.save_prefs(); }), cx))
        .child(mut_btn("ep-srch-t", "🔍".into(), state.show_search, Box::new(|s| s.show_search = !s.show_search), cx))
        .child(mut_btn("ep-aa-t", "Aa".into(), state.show_typography, Box::new(|s| s.show_typography = !s.show_typography), cx))
        .child(tb_btn("ep-bm", if bookmarked { "★" } else { "☆" }, bookmarked).on_click(cx.listener(move |v, _, _, cx| cb_bm(v, cx))))
        .child(tb_btn("ep-sz-m", "A-", false).on_click(cx.listener(move |v, _, _, cx| cb_minus(v, sz_minus, cx))))
        .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} px", state.font_size)))
        .child(tb_btn("ep-sz-p", "A+", false).on_click(cx.listener(move |v, _, _, cx| cb_plus(v, sz_plus, cx))));

    let typog_bar = state.show_typography.then(|| {
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .flex_wrap()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_xs().text_color(p.text_secondary).child("Font:"))
            .child(mut_btn("ep-ff", state.font_family.label().into(), true, Box::new(|s| { s.font_family = s.font_family.next(); s.save_prefs(); }), cx))
            .child(div().text_xs().text_color(p.text_secondary).child("Line:"))
            .child(mut_btn("ep-lh-1", "1.4×".into(), state.line_height_pct == 140, Box::new(|s| { s.line_height_pct = 140; s.save_prefs(); }), cx))
            .child(mut_btn("ep-lh-2", "1.6×".into(), state.line_height_pct == 160, Box::new(|s| { s.line_height_pct = 160; s.save_prefs(); }), cx))
            .child(mut_btn("ep-lh-3", "1.8×".into(), state.line_height_pct == 180, Box::new(|s| { s.line_height_pct = 180; s.save_prefs(); }), cx))
            .child(div().text_xs().text_color(p.text_secondary).child("Width:"))
            .child(mut_btn("ep-wd-1", "640".into(), state.max_width_px == 640, Box::new(|s| { s.max_width_px = 640; s.save_prefs(); }), cx))
            .child(mut_btn("ep-wd-2", "760".into(), state.max_width_px == 760, Box::new(|s| { s.max_width_px = 760; s.save_prefs(); }), cx))
            .child(mut_btn("ep-wd-3", "920".into(), state.max_width_px == 920, Box::new(|s| { s.max_width_px = 920; s.save_prefs(); }), cx))
    });

    let search_bar = state.show_search.then(|| {
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .when_some(state.search_input.clone(), |d, si| d.child(div().w(px(260.)).child(Input::new(&si))))
            .child(mut_btn("ep-sr-go", "Find in Chapter".into(), true, Box::new(|s| s.run_search()), cx))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("{} match(es)", state.search_hits.len())))
    });

    let toolbar = v_flex()
        .flex_shrink_0()
        .child(
            h_flex()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(p.divider)
                .child(left_group)
                .child(center_nav)
                .child(right_group),
        )
        .when_some(typog_bar, |d, tb| d.child(tb))
        .when_some(search_bar, |d, sb| d.child(sb));

    let sidebar = state.show_sidebar.then(|| {
        let cb_tc = on_left_tab.clone();
        let cb_ta = on_left_tab.clone();
        let cb_tb = on_left_tab.clone();
        let tab_bar = h_flex()
            .flex_shrink_0()
            .gap_1()
            .p_1p5()
            .border_t_1()
            .border_color(p.divider)
            .child(tb_btn("ep-lt-ch", "TOC", state.left_tab == EpubLeftTab::Chapters).on_click(cx.listener(move |v, _, _, cx| cb_tc(v, EpubLeftTab::Chapters, cx))))
            .child(tb_btn("ep-lt-an", "Notes", state.left_tab == EpubLeftTab::Annotations).on_click(cx.listener(move |v, _, _, cx| cb_ta(v, EpubLeftTab::Annotations, cx))))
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
            EpubLeftTab::Annotations => {
                let notes_cnt = state.annotations.iter().filter(|a| !a.note.trim().is_empty()).count();
                list = list.child(
                    h_flex()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .child(div().flex_1().text_xs().text_color(p.text_secondary).child(format!("{} Highlights · {notes_cnt} Notes", state.annotations.len())))
                        .when(!state.annotations.is_empty(), |d| {
                            d.child(mut_btn("ep-exp-md", "Export MD".into(), false, Box::new(|s| s.export_annotations_md()), cx))
                        }),
                );
                if state.annotations.is_empty() {
                    list = list.child(div().p_2().text_xs().text_color(p.text_tertiary).child("Click any paragraph to highlight or add a note."));
                } else {
                    for (ai, ann) in state.annotations.iter().enumerate() {
                        let cb_go = on_mut.clone();
                        let ch_i = ann.chapter_index;
                        let pa_i = ann.paragraph_index;
                        list = list.child(
                            v_flex()
                                .id(("ep-ann", ai))
                                .p_2()
                                .gap_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .bg(rgba(ann.color.rgba_u32()))
                                .cursor_pointer()
                                .hover(|s| s.border_color(p.accent))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cb_go(v, Box::new(move |s| {
                                        s.set_chapter(ch_i);
                                        s.selected_para = Some(pa_i);
                                    }), cx);
                                }))
                                .child(div().text_xs().text_color(p.text_tertiary).child(ann.chapter_title.clone()))
                                .child(div().text_xs().text_color(p.text).child(ann.quote.clone()))
                                .when(!ann.note.trim().is_empty(), |d| {
                                    d.child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child(format!("📝 {}", ann.note)))
                                }),
                        );
                    }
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
            .w(px(240.))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .border_r_1()
            .border_color(p.divider)
            .child(list)
            .child(tab_bar)
    });

    let font_fam = state.font_family.font_name();
    let lh_rel = state.line_height_pct as f32 / 100.0;
    let render_para = |pi: usize, para: &str, cx: &mut Context<V>| -> AnyElement {
        let is_sel = state.selected_para == Some(pi);
        let ann = state.annotations.iter().find(|a| a.chapter_index == cur && a.paragraph_index == pi);
        let is_hit = !state.search_query.trim().is_empty()
            && para.to_ascii_lowercase().contains(&state.search_query.trim().to_ascii_lowercase());
        let cb_sel = on_mut.clone();
        let para_cp = para.to_string();
        let mut block = v_flex()
            .id(("ep-p", pi))
            .gap_1()
            .p_1p5()
            .rounded(theme::RADIUS_SM)
            .when_some(ann, |d, a| d.bg(rgba(a.color.rgba_u32())))
            .when(ann.is_none() && is_hit, |d| d.bg(rgba(0xfacc1528)))
            .when(is_sel, |d| d.border_1().border_color(p.accent))
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| {
                cb_sel(v, Box::new(move |s| {
                    s.selected_para = if s.selected_para == Some(pi) { None } else { Some(pi) };
                }), cx);
            }));
        if is_sel {
            let mut pill = h_flex()
                .gap_1p5()
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.window_bg)
                .items_center()
                .child(
                    div()
                        .id(("ep-cp", pi))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(para_cp.clone()));
                        }))
                        .child("Copy"),
                );
            for (ci, col) in HighlightColor::ALL.into_iter().enumerate() {
                let cb_hl = on_mut.clone();
                pill = pill.child(
                    div()
                        .id(("ep-hc", pi * 8 + ci))
                        .w(px(14.))
                        .h(px(14.))
                        .rounded_full()
                        .bg(rgb(col.dot_rgb()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cb_hl(v, Box::new(move |s| s.set_highlight(pi, col)), cx);
                        })),
                );
            }
            pill = pill
                .child(mut_btn("ep-nt-ed", "Note".into(), state.editing_note_para == Some(pi), Box::new(move |s| {
                    s.editing_note_para = if s.editing_note_para == Some(pi) { None } else { Some(pi) };
                }), cx))
                .when(ann.is_some(), |d| {
                    d.child(mut_btn("ep-hl-cl", "Clear".into(), false, Box::new(move |s| s.clear_annotation(pi)), cx))
                });
            block = block.child(pill);
            if state.editing_note_para == Some(pi) {
                block = block.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .when_some(state.note_input.clone(), |d, ni| d.child(div().flex_1().child(Input::new(&ni))))
                        .child(mut_btn("ep-nt-sv", "Save".into(), true, Box::new(move |s| {
                            let n = s.note_draft.clone();
                            s.save_note_for_para(pi, n);
                        }), cx)),
                );
            }
        }
        block = block.child(
            div()
                .font_family(font_fam)
                .text_size(px(state.font_size as f32))
                .line_height(relative(lh_rel))
                .text_color(rgb(fg_hex))
                .child(para.to_string()),
        );
        if let Some(a) = ann {
            if !a.note.trim().is_empty() {
                block = block.child(div().text_xs().text_color(p.accent).child(format!("📝 {}", a.note)));
            }
        }
        block.into_any_element()
    };

    let body: AnyElement = if let Some(err) = &state.error {
        div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
    } else if state.spread_2col {
        let title = state.chapters.get(cur).map(|c| c.title.clone()).unwrap_or_default();
        let spreads = paginate_paragraphs_2col(&state.paragraphs, 1100);
        let sp_total = spreads.len().max(1);
        let sp_idx = state.spread_page.min(sp_total - 1);
        let (left_ids, right_ids) = spreads[sp_idx].clone();
        let left_rem = sp_total.saturating_sub(sp_idx + 1);
        let pct = ((sp_idx + 1) * 100) / sp_total;
        let mut left_col = v_flex().flex_1().min_w_0().gap_3();
        for pi in left_ids {
            if let Some(para) = state.paragraphs.get(pi) {
                left_col = left_col.child(render_para(pi, para, cx));
            }
        }
        let mut right_col = v_flex().flex_1().min_w_0().gap_3();
        for pi in right_ids {
            if let Some(para) = state.paragraphs.get(pi) {
                right_col = right_col.child(render_para(pi, para, cx));
            }
        }
        v_flex()
            .size_full()
            .bg(rgb(bg_hex))
            .overflow_hidden()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_6()
                    .pt_3()
                    .pb_1()
                    .justify_between()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(title)
                    .child(format!("Spread {} / {}", sp_idx + 1, sp_total)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .px_8()
                    .py_3()
                    .gap_8()
                    .items_start()
                    .overflow_hidden()
                    .child(left_col)
                    .child(div().w(px(1.)).h_full().bg(p.divider))
                    .child(right_col),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_6()
                    .py_1p5()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(p.divider)
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(format!("{left_rem} spread(s) left in chapter"))
                    .child(div().flex_1())
                    .child(mut_btn("ep-sp-p", "‹ Prev Spread".into(), sp_idx > 0, Box::new(|s| {
                        s.spread_page = s.spread_page.saturating_sub(1);
                        s.save_progress();
                    }), cx))
                    .child(mut_btn("ep-sp-n", "Next Spread ›".into(), sp_idx + 1 < sp_total, Box::new(move |s| {
                        if s.spread_page + 1 < sp_total {
                            s.spread_page += 1;
                            s.save_progress();
                        }
                    }), cx))
                    .child(div().pl_2().child(format!("{} / {} ({pct}%)", sp_idx + 1, sp_total))),
            )
            .into_any_element()
    } else {
        let title = state.chapters.get(cur).map(|c| c.title.clone()).unwrap_or_default();
        let cb_fs = on_font_size.clone();
        let cur_fs = state.font_size;
        let max_w = state.max_width_px as f32;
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
            .child(div().max_w(px(max_w)).text_lg().font_weight(FontWeight::SEMIBOLD).text_color(rgb(fg_hex)).child(title))
            .children(state.paragraphs.iter().enumerate().map(|(pi, para)| {
                div().max_w(px(max_w)).child(render_para(pi, para, cx))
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
