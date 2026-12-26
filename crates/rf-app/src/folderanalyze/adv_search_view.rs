//! Advanced Search tab UI (modeled after XYplorer / Directory Opus Find Files):
//! Tabs: `Name & Location` | `Size` | `Date` | `Attributes` | `Tags` | `Contents`
//! Right sidebar: `Find Now` + `Applied filters` checkboxes.
//! Bottom area: live matching results list.

use std::path::PathBuf;

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::adv_search::{
    AdvSearchHit, AdvSearchQuery, AdvSearchTab, AttrMatchMode, ContentMode, ContentMultiMode, ContentType, DateCompare, DateField, DateUnit, FileTypePreset, NameMatchMode, NumCmp, SizeUnit, run_search,
};
use rf_core::format;

use crate::icons;
use crate::theme::{self, Palette};

use rf_core::folderanalyze::doc_search::{DocCategory, DocHit};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchUiMode {
    #[default]
    Standard,
    Query,
    Document,
    Image,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ResultsViewMode {
    #[default]
    Details,
    Grid,
    Tree,
}

pub struct AdvSearchState {
    pub ui_mode: SearchUiMode,
    pub active_tab: AdvSearchTab,
    pub view_mode: ResultsViewMode,
    pub default_root: PathBuf,
    pub search_paths: Vec<PathBuf>,
    pub query: AdvSearchQuery,
    pub query_text: String,
    pub query_error: Option<String>,
    pub doc_query_text: String,
    pub doc_category: DocCategory,
    pub doc_results: Vec<DocHit>,
    pub name_input: Option<Entity<InputState>>,
    pub size_min_input: Option<Entity<InputState>>,
    pub size_max_input: Option<Entity<InputState>>,
    pub content_input: Option<Entity<TextareaState>>,
    pub tags_input: Option<Entity<InputState>>,
    pub excluded_input: Option<Entity<InputState>>,
    pub query_input: Option<Entity<TextareaState>>,
    pub doc_input: Option<Entity<InputState>>,
    pub results: Vec<AdvSearchHit>,
    pub searched: bool,
    pub status: String,
    pub options_collapsed: bool,
    pub results_scroll: ScrollHandle,
    pub image_method: rf_core::folderanalyze::dupes_config::ImageHashAlgo,
    pub image_max_distance: u32,
    pub ref_image: Option<PathBuf>,
    pub col_path: bool,
    pub col_size: bool,
    pub col_ext: bool,
    pub col_modified: bool,
    pub show_cols_menu: bool,
    pub selected: std::collections::BTreeSet<usize>,
    pub sort_col: u8, // 0=name, 1=size, 2=modified
    pub sort_asc: bool,
    pub searching: bool,
    pub paused: bool,
    pub cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub pause_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub scanned_count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub finished_banner: Option<String>,
    pub tree_expand_default: bool,
    pub tree_toggled: std::collections::HashSet<PathBuf>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LastState {
    ui_mode: u8,
    view_mode: u8,
    options_collapsed: bool,
    query_text: String,
}

impl AdvSearchState {
    pub fn new(root: PathBuf) -> Self {
        let prefs = crate::settings::app_dir()
            .as_deref()
            .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
            .unwrap_or_default();
        let last: Option<LastState> = crate::settings::app_dir()
            .and_then(|d| std::fs::read_to_string(d.join("adv_search_last.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok());
        let (ui_mode, view_mode, options_collapsed, query_text) = match last {
            Some(l) => (
                match l.ui_mode { 1 => SearchUiMode::Query, 2 => SearchUiMode::Document, 3 => SearchUiMode::Image, _ => SearchUiMode::Standard },
                match l.view_mode { 1 => ResultsViewMode::Grid, 2 => ResultsViewMode::Tree, _ => ResultsViewMode::Details },
                l.options_collapsed,
                if l.query_text.is_empty() { "size > 10mb ORDER BY size DESC LIMIT 50".into() } else { l.query_text },
            ),
            None => (
                SearchUiMode::Standard,
                ResultsViewMode::Details,
                false,
                "size > 10mb ORDER BY size DESC LIMIT 50".into(),
            ),
        };
        Self {
            ui_mode,
            active_tab: AdvSearchTab::NameLocation,
            view_mode,
            default_root: root.clone(),
            search_paths: vec![root.clone()],
            query: AdvSearchQuery::new(root),
            query_text,
            query_error: None,
            doc_query_text: String::new(),
            doc_category: DocCategory::All,
            doc_results: Vec::new(),
            name_input: None,
            size_min_input: None,
            size_max_input: None,
            content_input: None,
            tags_input: None,
            excluded_input: None,
            query_input: None,
            doc_input: None,
            results: Vec::new(),
            searched: false,
            status: "Configure filters above and click Find Now.".into(),
            options_collapsed,
            results_scroll: ScrollHandle::new(),
            image_method: match prefs.default_image_method.as_str() {
                "FileHash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::FileHash,
                "AHash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::AHash,
                "PHash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::PHash,
                "WHash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::WHash,
                "Pdq" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::Pdq,
                "ColorHash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::ColorHash,
                "Blockhash" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::Blockhash,
                "TmkPdq" => rf_core::folderanalyze::dupes_config::ImageHashAlgo::TmkPdq,
                _ => rf_core::folderanalyze::dupes_config::ImageHashAlgo::DHash,
            },
            image_max_distance: prefs.image_max_distance,
            ref_image: None,
            col_path: prefs.col_path,
            col_size: prefs.col_size,
            col_ext: prefs.col_ext,
            col_modified: prefs.col_modified,
            show_cols_menu: false,
            selected: std::collections::BTreeSet::new(),
            sort_col: 0,
            sort_asc: true,
            searching: false,
            paused: false,
            cancel_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            pause_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            scanned_count: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            finished_banner: None,
            tree_expand_default: true,
            tree_toggled: std::collections::HashSet::new(),
        }
    }

    pub fn sync_query_roots(&mut self) {
        if self.search_paths.is_empty() {
            self.search_paths.push(self.default_root.clone());
        }
        self.query.root = self.search_paths[0].clone();
        self.query.extra_roots = self.search_paths.iter().skip(1).cloned().collect();
    }

    pub fn add_search_paths(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            if !self.search_paths.contains(&p) {
                self.search_paths.push(p);
            }
        }
        self.sync_query_roots();
    }

    pub fn remove_search_path(&mut self, idx: usize) {
        if self.search_paths.len() > 1 && idx < self.search_paths.len() {
            self.search_paths.remove(idx);
            self.sync_query_roots();
        }
    }

    pub fn reset_search_paths(&mut self) {
        self.search_paths = vec![self.default_root.clone()];
        self.sync_query_roots();
    }

    pub fn is_tree_dir_expanded(&self, dir: &std::path::Path) -> bool {
        if self.tree_expand_default {
            !self.tree_toggled.contains(dir)
        } else {
            self.tree_toggled.contains(dir)
        }
    }

    pub fn toggle_tree_dir(&mut self, dir: PathBuf) {
        if !self.tree_toggled.remove(&dir) {
            self.tree_toggled.insert(dir);
        }
    }

    pub fn save_last(&self) {
        let Some(dir) = crate::settings::app_dir() else { return };
        let last = LastState {
            ui_mode: match self.ui_mode {
                SearchUiMode::Standard => 0,
                SearchUiMode::Query => 1,
                SearchUiMode::Document => 2,
                SearchUiMode::Image => 3,
            },
            view_mode: match self.view_mode {
                ResultsViewMode::Details => 0,
                ResultsViewMode::Grid => 1,
                ResultsViewMode::Tree => 2,
            },
            options_collapsed: self.options_collapsed,
            query_text: self.query_text.clone(),
        };
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(j) = serde_json::to_string_pretty(&last) {
            let _ = std::fs::write(dir.join("adv_search_last.json"), j);
        }
    }

    pub fn toggle_sort(&mut self, col: u8) {
        if self.sort_col == col {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_col = col;
            self.sort_asc = col == 0;
        }
        let asc = self.sort_asc;
        match col {
            1 => self.results.sort_by(|a, b| if asc { a.size.cmp(&b.size) } else { b.size.cmp(&a.size) }),
            2 => self.results.sort_by(|a, b| {
                let ma = std::fs::metadata(&a.path).and_then(|m| m.modified()).ok();
                let mb = std::fs::metadata(&b.path).and_then(|m| m.modified()).ok();
                if asc { ma.cmp(&mb) } else { mb.cmp(&ma) }
            }),
            _ => self.results.sort_by(|a, b| {
                let na = a.path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                let nb = b.path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if asc { na.cmp(&nb) } else { nb.cmp(&na) }
            }),
        }
        self.selected.clear();
    }

    pub fn run(&mut self) {
        self.query_error = None;
        self.sync_query_roots();
        let roots = self.search_paths.clone();
        if self.ui_mode == SearchUiMode::Document {
            let cfg = crate::folderanalyze::settings_page::load_doc_search_config();
            if self.doc_query_text.trim().is_empty() {
                self.doc_results.clear();
                self.status = "Enter search terms or \"exact phrase\" for Document search.".into();
                return;
            }
            let mut hits = Vec::new();
            let mut seen_paths = std::collections::HashSet::new();
            for root in &roots {
                for h in rf_win::folderanalyze::doc_search::search_documents(root, &self.doc_query_text, self.doc_category, &cfg) {
                    if seen_paths.insert(h.path.clone()) {
                        hits.push(h);
                    }
                }
            }
            self.doc_results = hits;
            self.results.clear();
            self.searched = true;
            self.status = format!("Document search found {} matching file(s).", self.doc_results.len());
            return;
        }
        if self.ui_mode == SearchUiMode::Query {
            let mut all_hits = Vec::new();
            let mut seen_paths = std::collections::HashSet::new();
            let mut used_ext = false;
            for root in &roots {
                match rf_core::folderanalyze::fselect_query::run_fselect_query(&self.query_text, root) {
                    Ok(hits) => {
                        for h in hits {
                            if seen_paths.insert(h.path.clone()) {
                                all_hits.push(h);
                            }
                        }
                    }
                    Err(builtin_err) => {
                        // If optional fselect.exe is installed in tools\ / PATH, try delegating full SQL queries to it.
                        if rf_win::folderanalyze::ext_search::find_tool("fselect.exe").is_some() {
                            match rf_win::folderanalyze::ext_search::run_fselect(&self.query_text, root) {
                                Ok(paths) => {
                                    used_ext = true;
                                    for path in paths {
                                        if seen_paths.insert(path.clone()) {
                                            let meta = std::fs::metadata(&path).ok();
                                            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                                            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                                            all_hits.push(AdvSearchHit { path, size, is_dir });
                                        }
                                    }
                                    continue;
                                }
                                Err(e) => {
                                    self.query_error = Some(e);
                                    self.status = "Query failed.".into();
                                    return;
                                }
                            }
                        }
                        self.query_error = Some(builtin_err);
                        self.status = "Query syntax error.".into();
                        return;
                    }
                }
            }
            self.results = all_hits;
            self.searched = true;
            self.status = format!(
                "Query found {} matching item(s) [{}].",
                self.results.len(),
                if used_ext { "fselect.exe" } else { "built-in" }
            );
            return;
        }
        self.results = run_search(&self.query);
        self.searched = true;
        self.status = format!("Found {} matching item(s).", self.results.len());
    }
}

fn chk<V: 'static>(
    id: &'static str,
    label: &'static str,
    on: bool,
    p: &Palette,
    cx: &mut Context<V>,
    cb: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> AnyElement {
    h_flex()
        .id(id)
        .gap_1p5()
        .items_center()
        .cursor_pointer()
        .on_click(cx.listener(move |v, _, _, cx| cb(v, cx)))
        .child(
            div()
                .size(px(14.))
                .rounded(px(3.))
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .when(on, |d| d.bg(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(rgb(0xffffff))
                .when(on, |d| d.child("✓")),
        )
        .child(div().text_xs().text_color(p.text).child(label))
        .into_any_element()
}

pub fn render_adv_search<V: 'static>(
    state: &AdvSearchState,
    p: &Palette,
    cx: &mut Context<V>,
    on_tab: impl Fn(&mut V, AdvSearchTab, &mut Context<V>) + 'static + Clone,
    on_find: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_mut: impl Fn(&mut V, Box<dyn FnOnce(&mut AdvSearchQuery)>, &mut Context<V>) + 'static + Clone,
    on_view_mode: impl Fn(&mut V, ResultsViewMode, &mut Context<V>) + 'static + Clone,
    on_ui_mode: impl Fn(&mut V, SearchUiMode, &mut Context<V>) + 'static + Clone,
    on_doc_cat: impl Fn(&mut V, DocCategory, &mut Context<V>) + 'static + Clone,
    on_image_hits: impl Fn(&mut V, Vec<AdvSearchHit>, String, &mut Context<V>) + 'static + Clone,
    on_toggle_collapse: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_image_cfg: impl Fn(&mut V, rf_core::folderanalyze::dupes_config::ImageHashAlgo, u32, &mut Context<V>) + 'static + Clone,
    on_state_act: impl Fn(&mut V, Box<dyn FnOnce(&mut AdvSearchState)>, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let pill = |id: (&'static str, usize), label: &'static str, on: bool, f: Box<dyn FnOnce(&mut AdvSearchQuery) + 'static>, cx: &mut Context<V>| {
        // wrap in Rc<Cell<Option>> so Fn can call FnOnce once per click
        let f_cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
        let cb = on_mut.clone();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(fun) = f_cell.borrow_mut().take() {
                    cb(v, fun, cx);
                }
            }))
            .child(label)
    };
    let _ = pill;

    let mut tab_bar = h_flex().flex_shrink_0().gap_1().border_b_1().border_color(p.divider).px_3().py_1p5();
    for (i, t) in AdvSearchTab::ALL.into_iter().enumerate() {
        let on = state.active_tab == t;
        let cb = on_tab.clone();
        tab_bar = tab_bar.child(
            div()
                .id(("as-tab", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| cb(v, t, cx)))
                .child(t.label()),
        );
    }

    let q = &state.query;
    let body_left: AnyElement = match state.active_tab {
        AdvSearchTab::NameLocation => {
            let mut modes = h_flex().gap_1();
            for (i, m) in NameMatchMode::ALL.into_iter().enumerate() {
                let on = q.name_mode == m;
                let cb = on_mut.clone();
                modes = modes.child(
                    div()
                        .id(("as-nm", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| q.name_mode = m), cx)))
                        .child(m.label()),
                );
            }
            let mut types_row = h_flex().gap_1().flex_wrap().items_center();
            for (i, ft) in FileTypePreset::ALL.into_iter().enumerate() {
                let on = q.is_file_type_selected(ft);
                let cb = on_mut.clone();
                types_row = types_row.child(
                    div()
                        .id(("as-ft", i))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.toggle_file_type(ft); q.use_name = true; }), cx)))
                        .child(ft.label()),
                );
            }
            if let Some(dir) = crate::settings::app_dir() {
                let prefs = crate::folderanalyze::settings_page::AdvSearchPrefs::load(&dir);
                for (ci, grp) in prefs.file_type_groups.iter().filter(|g| !g.is_default).enumerate() {
                    let g_exts = grp.extensions.clone();
                    let g_name = grp.name.clone();
                    let on = !g_exts.is_empty() && q.name_text.contains(g_exts.split([',', ';', ' ']).next().unwrap_or(""));
                    let cb = on_mut.clone();
                    types_row = types_row.child(
                        div()
                            .id(("as-ft-cust", ci))
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| {
                                let exts = g_exts.clone();
                                cb(v, Box::new(move |q| {
                                    q.name_mode = NameMatchMode::Regex;
                                    let pat = exts
                                        .split([',', ';', ' '])
                                        .map(|s| s.trim().trim_start_matches('.'))
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                        .join("|");
                                    q.name_text = format!(r"\.({pat})$");
                                    q.use_name = true;
                                }), cx);
                            }))
                            .child(g_name),
                    );
                }
            }
            let (cb1, cb2, cb3, cb4, cb5, cb6, cb7) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
            v_flex()
                .gap_2()
                .when_some(state.name_input.as_ref(), |d, inp| {
                    d.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Name:"))
                            .child(div().flex_1().min_w_0().child(crate::text_menu::input(inp))),
                    )
                })
                .child(h_flex().gap_2().items_start().child(div().w(px(72.)).pt_0p5().text_xs().text_color(p.text_secondary).child("File type:")).child(div().flex_1().child(types_row)))
                .child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Mode:")).child(modes))
                .child(
                    h_flex()
                        .gap_4()
                        .flex_wrap()
                        .child(chk("as-n-case", "Match case", q.name_match_case, p, cx, move |v, cx| cb1(v, Box::new(|q| q.name_match_case = !q.name_match_case), cx)))
                        .child(chk("as-n-ww", "Whole words", q.name_whole_words, p, cx, move |v, cx| cb2(v, Box::new(|q| q.name_whole_words = !q.name_whole_words), cx)))
                        .child(chk("as-n-dia", "Ignore diacritics", q.name_ignore_diacritics, p, cx, move |v, cx| cb3(v, Box::new(|q| q.name_ignore_diacritics = !q.name_ignore_diacritics), cx)))
                        .child(chk("as-n-path", "Path", q.name_match_path, p, cx, move |v, cx| cb4(v, Box::new(|q| q.name_match_path = !q.name_match_path), cx)))
                        .child(chk("as-n-inv", "Invert", q.name_invert, p, cx, move |v, cx| cb5(v, Box::new(|q| q.name_invert = !q.name_invert), cx)))
                        .child(chk("as-n-hid", "Find hidden", q.find_hidden, p, cx, move |v, cx| cb6(v, Box::new(|q| q.find_hidden = !q.find_hidden), cx)))
                        .child(chk("as-n-sub", "Include subfolders", q.include_subfolders, p, cx, move |v, cx| cb7(v, Box::new(|q| q.include_subfolders = !q.include_subfolders), cx))),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child(format!("Location: {}", q.root.display())))
                .into_any_element()
        }
        AdvSearchTab::Size => {
            let mut units = h_flex().gap_1();
            for (i, u) in SizeUnit::ALL.into_iter().enumerate() {
                let on = q.size_unit == u;
                let cb = on_mut.clone();
                units = units.child(
                    div()
                        .id(("as-su", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.size_unit = u; q.use_size = true; }), cx)))
                        .child(u.label()),
                );
            }
            let cb_inc = on_mut.clone();
            v_flex()
                .gap_2()
                .when_some(state.size_min_input.as_ref(), |d, inp| {
                    d.child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("At least:")).child(div().w(px(140.)).child(crate::text_menu::input(inp))))
                })
                .when_some(state.size_max_input.as_ref(), |d, inp| {
                    d.child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("At most:")).child(div().w(px(140.)).child(crate::text_menu::input(inp))))
                })
                .child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Unit:")).child(units))
                .child(chk("as-s-dir", "Search for folders as well", q.size_include_folders, p, cx, move |v, cx| cb_inc(v, Box::new(|q| q.size_include_folders = !q.size_include_folders), cx)))
                .into_any_element()
        }
        AdvSearchTab::Date => {
            let mut fields = h_flex().gap_1();
            for (i, f) in DateField::ALL.into_iter().enumerate() {
                let on = q.date_field == f;
                let cb = on_mut.clone();
                fields = fields.child(
                    div()
                        .id(("as-df", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.date_field = f; q.use_date = true; }), cx)))
                        .child(f.label()),
                );
            }
            let mut units = h_flex().gap_1();
            for (i, u) in DateUnit::ALL.into_iter().enumerate() {
                let on = q.date_unit == u;
                let cb = on_mut.clone();
                units = units.child(
                    div()
                        .id(("as-du", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.date_unit = u; q.use_date = true; }), cx)))
                        .child(u.label()),
                );
            }
            let cmp_pills = |prefix: &'static str, cur: DateCompare, apply: fn(&mut AdvSearchQuery, DateCompare), cx: &mut Context<V>| {
                let mut row = h_flex().gap_1();
                for (i, c) in DateCompare::ALL.into_iter().enumerate() {
                    let on = cur == c;
                    let cb = on_mut.clone();
                    row = row.child(
                        div()
                            .id((prefix, i))
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { apply(q, c); q.use_date = true; }), cx)))
                            .child(c.label()),
                    );
                }
                row
            };
            let (cb_not, cb_dm, cb_dc, cb_da) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
            v_flex()
                .gap_2()
                .child(h_flex().gap_3().items_center()
                    .child(chk("as-dm-on", "Date Modified", q.date_modified.enabled, p, cx, move |v, cx| cb_dm(v, Box::new(|q| { q.date_modified.enabled = !q.date_modified.enabled; q.use_date = true; }), cx)))
                    .child(cmp_pills("as-dm-c", q.date_modified.compare, |q, c| q.date_modified.compare = c, cx))
                    .child(div().text_xs().text_color(p.text_tertiary).child("AND")))
                .child(h_flex().gap_3().items_center()
                    .child(chk("as-dc-on", "Date Creation", q.date_created.enabled, p, cx, move |v, cx| cb_dc(v, Box::new(|q| { q.date_created.enabled = !q.date_created.enabled; q.use_date = true; }), cx)))
                    .child(cmp_pills("as-dc-c", q.date_created.compare, |q, c| q.date_created.compare = c, cx))
                    .child(div().text_xs().text_color(p.text_tertiary).child("AND")))
                .child(h_flex().gap_3().items_center()
                    .child(chk("as-da-on", "Date Last Access", q.date_accessed.enabled, p, cx, move |v, cx| cb_da(v, Box::new(|q| { q.date_accessed.enabled = !q.date_accessed.enabled; q.use_date = true; }), cx)))
                    .child(cmp_pills("as-da-c", q.date_accessed.compare, |q, c| q.date_accessed.compare = c, cx)))
                .child(div().h(px(1.)).bg(p.divider))
                .child(chk("as-d-not", "Not (invert quick date filter)", q.date_not, p, cx, move |v, cx| cb_not(v, Box::new(|q| { q.date_not = !q.date_not; q.use_date = true; }), cx)))
                .child(h_flex().gap_2().items_center().child(div().w(px(64.)).text_xs().text_color(p.text_secondary).child("Field:")).child(fields))
                .child(h_flex().gap_2().items_center().child(div().w(px(64.)).text_xs().text_color(p.text_secondary).child(format!("Last {}:", q.date_last_n))).child(units))
                .into_any_element()
        }
        AdvSearchTab::Attributes => {
            let mut mode_row = h_flex().gap_1p5();
            for (i, m) in AttrMatchMode::ALL.into_iter().enumerate() {
                let on = q.attrs.mode == m;
                let cb = on_mut.clone();
                mode_row = mode_row.child(
                    div()
                        .id(("as-am", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.attrs.mode = m; q.use_attrs = true; }), cx)))
                        .child(m.label()),
                );
            }
            let (cn, ca, cr, cs, ch, cd, cc, ce, ct, ci, cp, cf, co) = (
                on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(),
                on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(),
                on_mut.clone(), on_mut.clone(), on_mut.clone(),
            );
            v_flex()
                .gap_2()
                .child(mode_row)
                .child(
                    h_flex().gap_4().flex_wrap()
                        .child(chk("as-a-nrm", "(N) Normal", q.attrs.normal, p, cx, move |v, cx| cn(v, Box::new(|q| { q.attrs.normal = !q.attrs.normal; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-arc", "(A) Archive", q.attrs.archive, p, cx, move |v, cx| ca(v, Box::new(|q| { q.attrs.archive = !q.attrs.archive; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-ro", "(R) Read Only", q.attrs.read_only, p, cx, move |v, cx| cr(v, Box::new(|q| { q.attrs.read_only = !q.attrs.read_only; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-sys", "(S) System", q.attrs.system, p, cx, move |v, cx| cs(v, Box::new(|q| { q.attrs.system = !q.attrs.system; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-hid", "(H) Hidden", q.attrs.hidden, p, cx, move |v, cx| ch(v, Box::new(|q| { q.attrs.hidden = !q.attrs.hidden; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-dir", "(D) Directory", q.attrs.directory, p, cx, move |v, cx| cd(v, Box::new(|q| { q.attrs.directory = !q.attrs.directory; q.use_attrs = true; }), cx))),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Only in NTFS File System"))
                .child(
                    h_flex().gap_4().flex_wrap()
                        .child(chk("as-a-cmp", "(C) Compressed", q.attrs.compressed, p, cx, move |v, cx| cc(v, Box::new(|q| { q.attrs.compressed = !q.attrs.compressed; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-enc", "(E) Encrypted", q.attrs.encrypted, p, cx, move |v, cx| ce(v, Box::new(|q| { q.attrs.encrypted = !q.attrs.encrypted; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-tmp", "(T) Temporary", q.attrs.temporary, p, cx, move |v, cx| ct(v, Box::new(|q| { q.attrs.temporary = !q.attrs.temporary; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-idx", "(I) Not Indexed", q.attrs.not_indexed, p, cx, move |v, cx| ci(v, Box::new(|q| { q.attrs.not_indexed = !q.attrs.not_indexed; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-rep", "(P) Reparse Point", q.attrs.reparse_point, p, cx, move |v, cx| cp(v, Box::new(|q| { q.attrs.reparse_point = !q.attrs.reparse_point; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-spr", "(F) Sparse File", q.attrs.sparse_file, p, cx, move |v, cx| cf(v, Box::new(|q| { q.attrs.sparse_file = !q.attrs.sparse_file; q.use_attrs = true; }), cx)))
                        .child(chk("as-a-off", "(O) Offline", q.attrs.offline, p, cx, move |v, cx| co(v, Box::new(|q| { q.attrs.offline = !q.attrs.offline; q.use_attrs = true; }), cx))),
                )
                .into_any_element()
        }
        AdvSearchTab::LengthDepth => {
            let cmp_row = |prefix: &'static str, cur: NumCmp, apply: fn(&mut AdvSearchQuery, NumCmp), cx: &mut Context<V>| {
                let mut r = h_flex().gap_1();
                for (i, c) in NumCmp::ALL.into_iter().enumerate() {
                    let on = cur == c;
                    let cb = on_mut.clone();
                    r = r.child(
                        div()
                            .id((prefix, i))
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { apply(q, c); q.use_length = true; }), cx)))
                            .child(c.label()),
                    );
                }
                r
            };
            let (c1, c2, c3, c4) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
            v_flex()
                .gap_2()
                .child(h_flex().gap_2().items_center()
                    .child(chk("as-ln-on", "Length Name", q.len_name_on, p, cx, move |v, cx| c1(v, Box::new(|q| { q.len_name_on = !q.len_name_on; q.use_length = true; }), cx)))
                    .child(cmp_row("as-ln-c", q.len_name_cmp, |q, c| q.len_name_cmp = c, cx))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{} chars", q.len_name_val))))
                .child(h_flex().gap_2().items_center()
                    .child(chk("as-lf-on", "Length Folder", q.len_folder_on, p, cx, move |v, cx| c2(v, Box::new(|q| { q.len_folder_on = !q.len_folder_on; q.use_length = true; }), cx)))
                    .child(cmp_row("as-lf-c", q.len_folder_cmp, |q, c| q.len_folder_cmp = c, cx))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{} chars", q.len_folder_val))))
                .child(h_flex().gap_2().items_center()
                    .child(chk("as-lp-on", "Length Full Path", q.len_full_on, p, cx, move |v, cx| c3(v, Box::new(|q| { q.len_full_on = !q.len_full_on; q.use_length = true; }), cx)))
                    .child(cmp_row("as-lp-c", q.len_full_cmp, |q, c| q.len_full_cmp = c, cx))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{} chars", q.len_full_val))))
                .child(h_flex().gap_2().items_center()
                    .child(chk("as-dp-on", "Depth Level (From Root)", q.depth_on, p, cx, move |v, cx| c4(v, Box::new(|q| { q.depth_on = !q.depth_on; q.use_length = true; }), cx)))
                    .child(cmp_row("as-dp-c", q.depth_cmp, |q, c| q.depth_cmp = c, cx))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("{}", q.depth_val))))
                .into_any_element()
        }
        AdvSearchTab::OwnerGroup => {
            let (c1, c2, c3, c4, c5) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
            v_flex()
                .gap_2()
                .child(chk("as-og-en", "View/Filter Owner and Group (Slow)", q.use_owner_group, p, cx, move |v, cx| c1(v, Box::new(|q| q.use_owner_group = !q.use_owner_group), cx)))
                .child(h_flex().gap_3().items_center()
                    .child(chk("as-ow-on", "Domain\\Owner", q.owner_on, p, cx, move |v, cx| c2(v, Box::new(|q| { q.owner_on = !q.owner_on; q.use_owner_group = true; }), cx)))
                    .child(chk("as-ow-cs", "Case Sensitive", q.owner_case, p, cx, move |v, cx| c3(v, Box::new(|q| q.owner_case = !q.owner_case), cx))))
                .child(h_flex().gap_3().items_center()
                    .child(chk("as-gr-on", "Domain\\Group", q.group_on, p, cx, move |v, cx| c4(v, Box::new(|q| { q.group_on = !q.group_on; q.use_owner_group = true; }), cx)))
                    .child(chk("as-gr-cs", "Case Sensitive", q.group_case, p, cx, move |v, cx| c5(v, Box::new(|q| q.group_case = !q.group_case), cx))))
                .child(div().text_xs().text_color(p.text_tertiary).child("Tip: Use Permissions Reporter tab for full recursive NTFS Owner/ACL inspection."))
                .into_any_element()
        }
        AdvSearchTab::Tags => v_flex()
            .gap_2()
            .when_some(state.tags_input.as_ref(), |d, inp| {
                d.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Tags:"))
                        .child(div().flex_1().min_w_0().child(crate::text_menu::input(inp))),
                )
            })
            .child(div().text_xs().text_color(p.text_tertiary).child("Enter comma-separated tag names to match tagged items."))
            .into_any_element(),
        AdvSearchTab::Contents => {
            let mut modes = h_flex().gap_1();
            for (i, m) in ContentMode::ALL.into_iter().enumerate() {
                let on = q.content_mode == m;
                let cb = on_mut.clone();
                modes = modes.child(
                    div()
                        .id(("as-cm", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.content_mode = m; q.use_contents = true; }), cx)))
                        .child(m.label()),
                );
            }
            let mut types = h_flex().gap_1();
            for (i, ty) in ContentType::ALL.into_iter().enumerate() {
                let on = q.content_type == ty;
                let cb = on_mut.clone();
                types = types.child(
                    div()
                        .id(("as-ct", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.content_type = ty; q.use_contents = true; }), cx)))
                        .child(ty.label()),
                );
            }
            let mut multis = h_flex().gap_1();
            for (i, mm) in ContentMultiMode::ALL.into_iter().enumerate() {
                let on = q.content_multi_mode == mm;
                let cb = on_mut.clone();
                multis = multis.child(
                    div()
                        .id(("as-cmm", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |q| { q.content_multi_mode = mm; q.use_contents = true; }), cx)))
                        .child(mm.label()),
                );
            }
            let (c1, c2, c3, c4) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
            v_flex()
                .gap_2p5()
                .when_some(state.content_input.as_ref(), |d, inp| {
                    d.child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(div().w(px(72.)).pt_1().text_xs().text_color(p.text_secondary).child("Find text:"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p_1p5()
                                    .rounded(theme::RADIUS_SM)
                                    .border_1()
                                    .border_color(p.divider)
                                    .bg(p.content_bg)
                                    .child(crate::text_menu::textarea(inp).appearance(false)),
                            ),
                    )
                })
                .child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Lines:")).child(multis))
                .child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Mode:")).child(modes))
                .child(h_flex().gap_2().items_center().child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Type:")).child(types))
                .child(
                    h_flex()
                        .gap_4()
                        .flex_wrap()
                        .child(chk("as-c-case", "Match case", q.content_match_case, p, cx, move |v, cx| c1(v, Box::new(|q| q.content_match_case = !q.content_match_case), cx)))
                        .child(chk("as-c-inv", "Invert", q.content_invert, p, cx, move |v, cx| c2(v, Box::new(|q| q.content_invert = !q.content_invert), cx)))
                        .child(chk("as-c-hex", "Hex string", q.content_is_hex, p, cx, move |v, cx| c3(v, Box::new(|q| q.content_is_hex = !q.content_is_hex), cx)))
                        .child(chk("as-c-meta", "Metadata", q.content_metadata, p, cx, move |v, cx| c4(v, Box::new(|q| q.content_metadata = !q.content_metadata), cx))),
                )
                .into_any_element()
        }
        AdvSearchTab::Excluded => v_flex()
            .gap_2()
            .when_some(state.excluded_input.as_ref(), |d, inp| {
                d.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().w(px(72.)).text_xs().text_color(p.text_secondary).child("Exclude:"))
                        .child(div().flex_1().min_w_0().child(crate::text_menu::input(inp))),
                )
            })
            .child(div().text_xs().text_color(p.text_tertiary).child("Semicolon-separated folder names or glob patterns to skip (e.g. .git;node_modules;target;*.tmp)."))
            .into_any_element(),
    };

    let (af1, af2, af3, af4, af5, af6, af7, af8, af9) = (on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone(), on_mut.clone());
    let cb_find_std = on_find.clone();
    let right_col = v_flex()
        .w(px(210.))
        .flex_shrink_0()
        .p_3()
        .gap_2()
        .border_l_1()
        .border_color(p.divider)
        .child(
            div()
                .id("as-find-now")
                .w_full()
                .py_1p5()
                .rounded(theme::RADIUS_SM)
                .bg(p.accent)
                .text_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_find_std(v, cx)))
                .child("Find Now"),
        )
        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child("Applied filters:"))
        .child(chk("af-name", "Name", q.use_name, p, cx, move |v, cx| af1(v, Box::new(|q| q.use_name = !q.use_name), cx)))
        .child(chk("af-size", "Size", q.use_size, p, cx, move |v, cx| af2(v, Box::new(|q| q.use_size = !q.use_size), cx)))
        .child(chk("af-date", "Date", q.use_date, p, cx, move |v, cx| af3(v, Box::new(|q| q.use_date = !q.use_date), cx)))
        .child(chk("af-attr", "Attributes", q.use_attrs, p, cx, move |v, cx| af4(v, Box::new(|q| q.use_attrs = !q.use_attrs), cx)))
        .child(chk("af-len", "Length & Depth", q.use_length, p, cx, move |v, cx| af8(v, Box::new(|q| q.use_length = !q.use_length), cx)))
        .child(chk("af-og", "Owner & Group", q.use_owner_group, p, cx, move |v, cx| af9(v, Box::new(|q| q.use_owner_group = !q.use_owner_group), cx)))
        .child(chk("af-tags", "Tags", q.use_tags, p, cx, move |v, cx| af5(v, Box::new(|q| q.use_tags = !q.use_tags), cx)))
        .child(chk("af-cnt", "Contents", q.use_contents, p, cx, move |v, cx| af6(v, Box::new(|q| q.use_contents = !q.use_contents), cx)))
        .child(chk("af-exc", "Excluded", q.use_excluded, p, cx, move |v, cx| af7(v, Box::new(|q| q.use_excluded = !q.use_excluded), cx)));

    let results_list: AnyElement = match state.view_mode {
        ResultsViewMode::Details => {
            let col_prefs = crate::settings::app_dir()
                .as_deref()
                .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
                .unwrap_or_default();
            let arrow = |col: u8| if state.sort_col == col { if state.sort_asc { " ▲" } else { " ▼" } } else { "" };
            let sa_n = on_state_act.clone();
            let sa_s = on_state_act.clone();
            let sa_m = on_state_act.clone();
            let hdr = h_flex()
                .flex_shrink_0()
                .w_full()
                .px_3()
                .py_1()
                .gap_3()
                .border_b_1()
                .border_color(p.divider)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_tertiary)
                .child({
                    let all_sel = !state.results.is_empty() && state.selected.len() >= state.results.len().min(500);
                    let count = state.results.len().min(500);
                    let sa_all = on_state_act.clone();
                    div()
                        .id("as-h-chk")
                        .w(px(14.))
                        .h(px(14.))
                        .flex_shrink_0()
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if all_sel { p.accent } else { p.divider })
                        .bg(if all_sel { p.accent } else { rgba(0x00000000).into() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.))
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            sa_all(v, Box::new(move |st| {
                                if all_sel {
                                    st.selected.clear();
                                } else {
                                    st.selected = (0..count).collect();
                                }
                            }), cx);
                        }))
                        .child(if all_sel { "✓" } else { "" })
                })
                .child(
                    div().id("as-h-name").w(px(220.)).flex_shrink_0().cursor_pointer()
                        .hover(|s| s.text_color(p.text))
                        .on_click(cx.listener(move |v, _, _, cx| sa_n(v, Box::new(|st| st.toggle_sort(0)), cx)))
                        .child(format!("Name{}", arrow(0))),
                )
                .when(col_prefs.col_ext, |d| d.child(div().w(px(58.)).flex_shrink_0().child("Ext")))
                .when(col_prefs.col_size, |d| d.child(
                    div().id("as-h-size").w(px(86.)).flex_shrink_0().text_right().cursor_pointer()
                        .hover(|s| s.text_color(p.text))
                        .on_click(cx.listener(move |v, _, _, cx| sa_s(v, Box::new(|st| st.toggle_sort(1)), cx)))
                        .child(format!("Size{}", arrow(1))),
                ))
                .when(col_prefs.col_modified, |d| d.child(
                    div().id("as-h-mod").w(px(118.)).flex_shrink_0().cursor_pointer()
                        .hover(|s| s.text_color(p.text))
                        .on_click(cx.listener(move |v, _, _, cx| sa_m(v, Box::new(|st| st.toggle_sort(2)), cx)))
                        .child(format!("Modified{}", arrow(2))),
                ))
                .when(col_prefs.col_path, |d| d.child(div().flex_1().min_w_0().child("Path")));
            let mut rows = v_flex()
                .id("as-results")
                .track_scroll(&state.results_scroll)
                .size_full()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_1()
                .gap_0p5();
            let disp_limit = if col_prefs.max_results == 0 { usize::MAX } else { col_prefs.max_results };
            for (i, hit) in state.results.iter().take(disp_limit).enumerate() {
                let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if hit.is_dir { String::new() } else { hit.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default() };
                let cat = if hit.is_dir { icons::Category::Folder } else { icons::category_for_ext(&ext.to_ascii_lowercase()) };
                let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                let parent = hit.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                let is_sel = state.selected.contains(&i);
                let mod_str = String::new();
                let sa_chk = on_state_act.clone();
                let sa_row = on_state_act.clone();
                let row_open_p = hit.path.clone();
                let row_open_dir = hit.is_dir;
                rows = rows.child(
                    h_flex()
                        .id(("as-hit", i))
                        .flex_shrink_0()
                        .h(px(24.))
                        .w_full()
                        .px_2()
                        .py_0p5()
                        .gap_3()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .cursor_pointer()
                        .when(is_sel, |d| d.bg(p.selection))
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, ev: &ClickEvent, window, cx| {
                            if ev.click_count() >= 2 {
                                if row_open_dir {
                                    crate::workspace::open_path_in_tab(row_open_p.clone(), window, cx);
                                } else {
                                    let _ = std::process::Command::new("explorer.exe").arg(&row_open_p).spawn();
                                }
                            } else {
                                let ctrl = ev.modifiers().control || ev.modifiers().platform;
                                sa_row(v, Box::new(move |st| {
                                    if ctrl {
                                        if !st.selected.remove(&i) { st.selected.insert(i); }
                                    } else {
                                        st.selected.clear();
                                        st.selected.insert(i);
                                    }
                                }), cx);
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, {
                            let row_path = hit.path.clone();
                            let row_is_dir = hit.is_dir;
                            let row_name = name.clone();
                            let row_parent = parent.clone();
                            cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                use gpui_kit::assets::IconName as L;
                                let p_open = row_path.clone();
                                let p_dir = row_path.clone();
                                let _ = &row_parent;
                                let p_cp = row_path.display().to_string();
                                let p_nm = row_name.clone();
                                let p_del = row_path.display().to_string();
                                let items = vec![
                                    Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |window, cx| {
                                        if row_is_dir {
                                            crate::workspace::open_path_in_tab(p_open.clone(), window, cx);
                                        } else {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }
                                    }),
                                    Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                        crate::workspace::open_path_select_in_tab(p_dir.clone(), window, cx);
                                    }),
                                    Item::Separator,
                                    Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                    }),
                                    Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                    }),
                                    Item::Separator,
                                    Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                        crate::status_center::delete(cx, vec![PathBuf::from(&p_del)], false);
                                    }),
                                ];
                                fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                            })
                        })
                        .child(
                            div()
                                .id(("as-chk", i))
                                .w(px(14.))
                                .h(px(14.))
                                .flex_shrink_0()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(if is_sel { p.accent } else { p.divider })
                                .bg(if is_sel { p.accent } else { rgba(0x00000000).into() })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .text_color(rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    sa_chk(v, Box::new(move |st| {
                                        if !st.selected.remove(&i) { st.selected.insert(i); }
                                    }), cx);
                                }))
                                .child(if is_sel { "✓" } else { "" }),
                        )
                        .child(
                            h_flex()
                                .w(px(220.))
                                .flex_shrink_0()
                                .gap_1p5()
                                .items_center()
                                .overflow_hidden()
                                .child(Icon::new(icons::icon_for(cat)).size(px(14.)).text_color(icon_col))
                                .child(div().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(name)),
                        )
                        .when(col_prefs.col_ext, |d| d.child(div().w(px(58.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(ext)))
                        .when(col_prefs.col_size, |d| d.child(div().w(px(86.)).flex_shrink_0().text_right().text_xs().text_color(p.text_secondary).child(if hit.is_dir { "<DIR>".into() } else { format::size(hit.size) })))
                        .when(col_prefs.col_modified, |d| d.child(div().w(px(118.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(mod_str)))
                        .when(col_prefs.col_path, |d| d.child(div().flex_1().min_w_0().text_xs().text_color(p.text_tertiary).overflow_hidden().whitespace_nowrap().child(parent))),
                );
            }
            v_flex().flex_1().min_h_0().w_full().overflow_hidden().child(hdr).child(
                div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(rows).child(
                    Scrollbar::vertical(&state.results_scroll)
                        .id("as-results-scroll")
                        .mode(ScrollbarMode::Always),
                ),
            ).into_any_element()
        }
        ResultsViewMode::Grid => {
            let mut grid = h_flex().flex_wrap().gap_2().p_3().items_start();
            let disp_limit = {
                let p = crate::settings::app_dir().as_deref().map(crate::folderanalyze::settings_page::AdvSearchPrefs::load).unwrap_or_default();
                if p.max_results == 0 { usize::MAX } else { p.max_results }
            };
            for (i, hit) in state.results.iter().take(disp_limit).enumerate() {
                let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if hit.is_dir { String::new() } else { hit.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default() };
                let cat = if hit.is_dir { icons::Category::Folder } else { icons::category_for_ext(&ext.to_ascii_lowercase()) };
                let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                grid = grid.child(
                    v_flex()
                        .id(("as-tile", i))
                        .w(px(112.))
                        .p_2()
                        .gap_1p5()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .on_mouse_down(MouseButton::Right, {
                            let row_path = hit.path.clone();
                            let row_is_dir = hit.is_dir;
                            let row_name = name.clone();
                            let row_parent = hit.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                            cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                use gpui_kit::assets::IconName as L;
                                let p_open = row_path.clone();
                                let p_dir = row_path.clone();
                                let _ = &row_parent;
                                let p_cp = row_path.display().to_string();
                                let p_nm = row_name.clone();
                                let p_del = row_path.display().to_string();
                                let items = vec![
                                    Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |window, cx| {
                                        if row_is_dir {
                                            crate::workspace::open_path_in_tab(p_open.clone(), window, cx);
                                        } else {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }
                                    }),
                                    Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                        crate::workspace::open_path_select_in_tab(p_dir.clone(), window, cx);
                                    }),
                                    Item::Separator,
                                    Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                    }),
                                    Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                    }),
                                    Item::Separator,
                                    Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                        crate::status_center::delete(cx, vec![PathBuf::from(&p_del)], false);
                                    }),
                                ];
                                fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                            })
                        })
                        .hover(|s| s.bg(p.hover))
                        .child(Icon::new(icons::icon_for(cat)).size(px(32.)).text_color(icon_col))
                        .child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_center()
                                .text_color(p.text)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(name),
                        ),
                );
            }
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(
                    div()
                        .id("as-grid")
                        .track_scroll(&state.results_scroll)
                        .size_full()
                        .overflow_hidden()
                        .overflow_y_scroll()
                        .child(grid),
                )
                .child(
                    Scrollbar::vertical(&state.results_scroll)
                        .id("as-grid-scroll")
                        .mode(ScrollbarMode::Always),
                )
                .into_any_element()
        }
        ResultsViewMode::Tree => {
            let tree_items: Vec<TreeItem> = state
                .results
                .iter()
                .enumerate()
                .map(|(idx, h)| TreeItem {
                    path: h.path.clone(),
                    size: h.size,
                    is_dir: h.is_dir,
                    idx,
                    badge: None,
                })
                .collect();
            render_results_tree(&tree_items, state, p, &on_state_act, cx)
        }
    };

    let cb_det = on_view_mode.clone();
    let cb_grd = on_view_mode.clone();
    let cb_tre = on_view_mode.clone();
    let active_hits: Vec<AdvSearchHit> = if state.ui_mode == SearchUiMode::Document {
        state
            .doc_results
            .iter()
            .map(|d| AdvSearchHit { path: d.path.clone(), size: d.size, is_dir: false })
            .collect()
    } else {
        state.results.clone()
    };
    let total_files = active_hits.iter().filter(|h| !h.is_dir).count();
    let total_dirs = active_hits.iter().filter(|h| h.is_dir).count();
    let total_bytes: u64 = active_hits.iter().filter(|h| !h.is_dir).map(|h| h.size).sum();
    let stats_text = if active_hits.is_empty() {
        state.status.clone()
    } else {
        format!("{} total · {} file(s) · {} folder(s) · Total size: {}", active_hits.len(), total_files, total_dirs, format::size(total_bytes))
    };
    let target_hits: Vec<AdvSearchHit> = if state.selected.is_empty() {
        active_hits.clone()
    } else {
        active_hits.iter().enumerate().filter(|(i, _)| state.selected.contains(i)).map(|(_, h)| h.clone()).collect()
    };
    let copy_all_paths = target_hits.iter().map(|h| h.path.display().to_string()).collect::<Vec<_>>().join("\n");
    let copy_all_names = target_hits.iter().map(|h| h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect::<Vec<_>>().join("\n");
    let copy_all_csv = {
        let mut s = String::from("Name,Size,IsDir,Path\n");
        for h in &target_hits {
            let nm = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            s.push_str(&format!("\"{}\",{},{},\"{}\"\n", nm.replace('"', "\"\""), h.size, h.is_dir, h.path.display().to_string().replace('"', "\"\"")));
        }
        s
    };
    let export_hits = active_hits.clone();
    let status_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_2()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(stats_text))
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .child(
                    div()
                        .id("as-copy-menu")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .text_color(p.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let cp = copy_all_paths.clone();
                            let cn = copy_all_names.clone();
                            let cc = copy_all_csv.clone();
                            let items = vec![
                                Item::action("Copy Paths", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cp.clone()));
                                }),
                                Item::action("Copy Names", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cn.clone()));
                                }),
                                Item::action("Copy CSV", MenuIcon::Lucide(L::FileSpreadsheet), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cc.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child("Copy ▾"),
                )
                .child(
                    div()
                        .id("as-export-menu")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .text_color(p.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let mk_export = |fmt: &'static str, label: &'static str, ic: L| {
                                let hits = export_hits.clone();
                                Item::action(label, MenuIcon::Lucide(ic), move |_, cx| {
                                    let prefs = crate::settings::app_dir()
                                        .as_deref()
                                        .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
                                        .unwrap_or_default();
                                    let data = build_adv_search_report(fmt, &hits);
                                    let fname = format!("search_results.{fmt}");
                                    if prefs.export_ask_path {
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: Some(format!("Choose folder to save {fname}").into()),
                                        });
                                        cx.spawn(async move |cx| {
                                            if let Ok(Ok(Some(paths))) = rx.await {
                                                if let Some(dir) = paths.into_iter().next() {
                                                    let dest = dir.join(&fname);
                                                    let _ = cx.background_spawn(async move { std::fs::write(&dest, data) }).await;
                                                }
                                            }
                                        }).detach();
                                    } else {
                                        let dir = if !prefs.export_default_dir.is_empty() {
                                            PathBuf::from(&prefs.export_default_dir)
                                        } else {
                                            std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Desktop")).unwrap_or_else(|| PathBuf::from("."))
                                        };
                                        let dest = dir.join(&fname);
                                        cx.background_spawn(async move {
                                            let _ = std::fs::create_dir_all(&dir);
                                            let _ = std::fs::write(&dest, data);
                                        }).detach();
                                    }
                                })
                            };
                            let items = vec![
                                mk_export("txt", "Export as TXT", L::FileText),
                                mk_export("csv", "Export as CSV", L::FileSpreadsheet),
                                mk_export("xlsx", "Export as XLSX", L::Table),
                                mk_export("html", "Export as HTML", L::Code),
                                mk_export("pdf", "Export as PDF", L::FileType),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child("Export ▾"),
                )
                .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
                .child({
                    let prefs = crate::settings::app_dir()
                        .as_deref()
                        .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
                        .unwrap_or_default();
                    let col_chip = |id: &'static str, lbl: &'static str, on: bool, f: fn(&mut crate::folderanalyze::settings_page::AdvSearchPrefs)| {
                        div()
                            .id(id)
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_size(px(10.))
                            .text_color(if on { p.text } else { p.text_tertiary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(dir) = crate::settings::app_dir() {
                                    let mut c = crate::folderanalyze::settings_page::AdvSearchPrefs::load(&dir);
                                    f(&mut c);
                                    c.save(&dir);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lbl)
                    };
                    h_flex()
                        .gap_0p5()
                        .items_center()
                        .child(col_chip("as-col-p", "Path", prefs.col_path, |c| c.col_path = !c.col_path))
                        .child(col_chip("as-col-s", "Size", prefs.col_size, |c| c.col_size = !c.col_size))
                        .child(col_chip("as-col-e", "Ext", prefs.col_ext, |c| c.col_ext = !c.col_ext))
                        .child(col_chip("as-col-m", "Mod", prefs.col_modified, |c| c.col_modified = !c.col_modified))
                })
                .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
                .child(
                    div()
                        .id("as-vm-det")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .when(state.view_mode == ResultsViewMode::Details, |d| d.bg(p.selection).text_color(p.text))
                        .when(state.view_mode != ResultsViewMode::Details, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                        .on_click(cx.listener(move |v, _, _, cx| cb_det(v, ResultsViewMode::Details, cx)))
                        .child("Details"),
                )
                .child(
                    div()
                        .id("as-vm-grd")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .when(state.view_mode == ResultsViewMode::Grid, |d| d.bg(p.selection).text_color(p.text))
                        .when(state.view_mode != ResultsViewMode::Grid, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                        .on_click(cx.listener(move |v, _, _, cx| cb_grd(v, ResultsViewMode::Grid, cx)))
                        .child("Grid"),
                )
                .child(
                    div()
                        .id("as-vm-tre")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .when(state.view_mode == ResultsViewMode::Tree, |d| d.bg(p.selection).text_color(p.text))
                        .when(state.view_mode != ResultsViewMode::Tree, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                        .on_click(cx.listener(move |v, _, _, cx| cb_tre(v, ResultsViewMode::Tree, cx)))
                        .child("Tree"),
                ),
        );

    let paths_bar = {
        let mut chips = h_flex().flex_1().min_w_0().gap_1().flex_wrap().items_center();
        let multi = state.search_paths.len() > 1;
        for (idx, sp) in state.search_paths.iter().enumerate() {
            let label = sp.display().to_string();
            let sa_rm = on_state_act.clone();
            chips = chips.child(
                h_flex()
                    .id(("as-path-chip", idx))
                    .gap_1()
                    .px_2()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .items_center()
                    .child(Icon::new(gpui_kit::assets::IconName::Folder).size(px(12.)).text_color(p.accent))
                    .child(div().text_xs().text_color(p.text).child(label))
                    .when(multi, |d| {
                        d.child(
                            div()
                                .id(("as-path-rm", idx))
                                .px_0p5()
                                .text_xs()
                                .text_color(p.text_tertiary)
                                .cursor_pointer()
                                .hover(|s| s.text_color(rgb(0xef4444)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    sa_rm(v, Box::new(move |st| st.remove_search_path(idx)), cx);
                                }))
                                .child("×"),
                        )
                    }),
            );
        }
        let sa_add = on_state_act.clone();
        let sa_rst = on_state_act.clone();
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .py_1()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(div().text_xs().text_color(p.text_secondary).child("Paths:"))
            .child(chips)
            .child(
                div()
                    .id("as-path-add")
                    .px_2()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .text_xs()
                    .text_color(p.text_secondary)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover).text_color(p.text))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: true,
                            prompt: Some("Add folder(s) to Advanced Search paths".into()),
                        });
                        let sa_done = sa_add.clone();
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                if !paths.is_empty() {
                                    let _ = this.update(cx, |view, cx| {
                                        sa_done(view, Box::new(move |st| st.add_search_paths(paths)), cx);
                                    });
                                }
                            }
                        }).detach();
                    }))
                    .child("+ Add Path…"),
            )
            .when(multi, |d| {
                d.child(
                    div()
                        .id("as-path-clear")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(p.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            sa_rst(v, Box::new(|st| st.reset_search_paths()), cx);
                        }))
                        .child("Reset"),
                )
            })
    };

    let (cb_um_std, cb_um_qry, cb_um_doc) = (on_ui_mode.clone(), on_ui_mode.clone(), on_ui_mode.clone());
    let mode_bar = h_flex()
        .flex_shrink_0()
        .gap_2()
        .px_3()
        .py_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().text_color(p.text_secondary).child("Mode:"))
        .child(
            div()
                .id("as-mode-std")
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if state.ui_mode == SearchUiMode::Standard { p.accent } else { p.divider })
                .bg(if state.ui_mode == SearchUiMode::Standard { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if state.ui_mode == SearchUiMode::Standard { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_um_std(v, SearchUiMode::Standard, cx)))
                .child("Standard"),
        )
        .child(
            div()
                .id("as-mode-qry")
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if state.ui_mode == SearchUiMode::Query { p.accent } else { p.divider })
                .bg(if state.ui_mode == SearchUiMode::Query { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if state.ui_mode == SearchUiMode::Query { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_um_qry(v, SearchUiMode::Query, cx)))
                .child("Query (SQL)"),
        )
        .child(
            div()
                .id("as-mode-doc")
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if state.ui_mode == SearchUiMode::Document { p.accent } else { p.divider })
                .bg(if state.ui_mode == SearchUiMode::Document { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if state.ui_mode == SearchUiMode::Document { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_um_doc(v, SearchUiMode::Document, cx)))
                .child("Document"),
        )
        .child({
            let cb_um_img = on_ui_mode.clone();
            div()
                .id("as-mode-img")
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if state.ui_mode == SearchUiMode::Image { p.accent } else { p.divider })
                .bg(if state.ui_mode == SearchUiMode::Image { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if state.ui_mode == SearchUiMode::Image { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_um_img(v, SearchUiMode::Image, cx)))
                .child("Image")
        })
        .child(div().flex_1())
        .child(
            div()
                .id("as-tpl-exp")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .on_click(cx.listener(|_, _, _, cx| {
                    let cfg = crate::settings::app_dir()
                        .as_deref()
                        .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
                        .unwrap_or_default();
                    let json = serde_json::to_vec_pretty(&cfg).unwrap_or_default();
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some("Choose folder to save adv_search_template.json".into()),
                    });
                    cx.spawn(async move |_, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(dir) = paths.into_iter().next() {
                                let dest = dir.join("adv_search_template.json");
                                let _ = cx.background_spawn(async move { std::fs::write(dest, json) }).await;
                            }
                        }
                    }).detach();
                }))
                .child("Save Tpl"),
        )
        .child(
            div()
                .id("as-tpl-imp")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .on_click(cx.listener(|_, _, _, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some("Choose adv_search_template.json to import".into()),
                    });
                    cx.spawn(async move |_, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(file) = paths.into_iter().next() {
                                let loaded = cx.background_spawn(async move {
                                    std::fs::read_to_string(file)
                                        .ok()
                                        .and_then(|s| serde_json::from_str::<crate::folderanalyze::settings_page::AdvSearchPrefs>(&s).ok())
                                }).await;
                                if let (Some(prefs), Some(dir)) = (loaded, crate::settings::app_dir()) {
                                    prefs.save(&dir);
                                    let _ = cx.update(|cx| cx.refresh_windows());
                                }
                            }
                        }
                    }).detach();
                }))
                .child("Load Tpl"),
        )
        .child({
            let cb_col = on_toggle_collapse.clone();
            div()
                .id("as-opt-collapse")
                .px_2p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .on_click(cx.listener(move |v, _, _, cx| cb_col(v, cx)))
                .child(if state.options_collapsed { "Options ▸" } else { "Options ▾" })
        });

    let cb_run_d = on_find.clone();
    let mut doc_cats = h_flex().gap_1().flex_wrap();
    for (i, dc) in DocCategory::ALL.into_iter().enumerate() {
        let on = state.doc_category == dc;
        let cb = on_doc_cat.clone();
        doc_cats = doc_cats.child(
            div()
                .id(("as-dc", i))
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb(v, dc, cx)))
                .child(dc.label()),
        );
    }
    let doc_panel = v_flex()
        .flex_shrink_0()
        .w_full()
        .p_3()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .when_some(state.doc_input.as_ref(), |d, inp| {
            d.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(crate::text_menu::input(inp)))
                    .child(
                        div()
                            .id("as-run-doc")
                            .w(px(136.))
                            .py_1p5()
                            .rounded(theme::RADIUS_SM)
                            .bg(p.accent)
                            .text_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb_run_d(v, cx)))
                            .child("Search Documents"),
                    ),
            )
        })
        .child(doc_cats)
        .child(
            div()
                .text_xs()
                .text_color(p.text_tertiary)
                .child("Full-text search across PDF, DOCX/XLSX/PPTX, ODT/ODS/ODP, EPUB, HTML/MD/TXT, Code, and optional OCR images. Supports \"exact phrase\" and !exclude."),
        );

    let doc_results_view: AnyElement = match state.view_mode {
        ResultsViewMode::Tree => {
            let tree_items: Vec<TreeItem> = state
                .doc_results
                .iter()
                .enumerate()
                .map(|(idx, hit)| TreeItem {
                    path: hit.path.clone(),
                    size: hit.size,
                    is_dir: false,
                    idx,
                    badge: Some(format!("{} hit(s) · {}", hit.match_count, hit.engine)),
                })
                .collect();
            render_results_tree(&tree_items, state, p, &on_state_act, cx)
        }
        ResultsViewMode::Grid => {
            let mut grid = h_flex().flex_wrap().gap_2().p_3().items_start();
            if state.doc_results.is_empty() {
                grid = grid.child(
                    div()
                        .p_4()
                        .text_xs()
                        .text_color(p.text_tertiary)
                        .child(if state.searched {
                            "No documents matched your query."
                        } else {
                            "Enter terms above and click Search Documents."
                        }),
                );
            } else {
                let disp_limit = {
                    let p = crate::settings::app_dir().as_deref().map(crate::folderanalyze::settings_page::AdvSearchPrefs::load).unwrap_or_default();
                    if p.max_results == 0 { usize::MAX } else { p.max_results }
                };
                for (i, hit) in state.doc_results.iter().take(disp_limit).enumerate() {
                    let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let ext = hit.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                    let cat = icons::category_for_ext(&ext.to_ascii_lowercase());
                    let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                    let is_sel = state.selected.contains(&i);
                    let sa_clk = on_state_act.clone();
                    let open_p = hit.path.clone();
                    grid = grid.child(
                        v_flex()
                            .id(("as-dgrid-it", i))
                            .w(px(136.))
                            .p_2()
                            .gap_1()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if is_sel { p.accent } else { p.divider })
                            .bg(if is_sel { p.selection } else { p.pressed })
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| {
                                if ev.click_count() >= 2 {
                                    let _ = std::process::Command::new("explorer.exe").arg(&open_p).spawn();
                                } else {
                                    let ctrl = ev.modifiers().control || ev.modifiers().shift;
                                    sa_clk(v, Box::new(move |st| {
                                        if ctrl {
                                            if !st.selected.remove(&i) { st.selected.insert(i); }
                                        } else {
                                            st.selected.clear();
                                            st.selected.insert(i);
                                        }
                                    }), cx);
                                }
                            }))
                            .on_mouse_down(MouseButton::Right, {
                                let row_path = hit.path.clone();
                                let row_name = name.clone();
                                cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                    use gpui_kit::assets::IconName as L;
                                    let p_open = row_path.clone();
                                    let p_dir = row_path.clone();
                                    let p_cp = row_path.display().to_string();
                                    let p_nm = row_name.clone();
                                    let p_del = row_path.display().to_string();
                                    let items = vec![
                                        Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, _| {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }),
                                        Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                            crate::workspace::open_path_select_in_tab(p_dir.clone(), window, cx);
                                        }),
                                        Item::Separator,
                                        Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                        }),
                                        Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                        }),
                                        Item::Separator,
                                        Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                            crate::status_center::delete(cx, vec![PathBuf::from(&p_del)], false);
                                        }),
                                    ];
                                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                })
                            })
                            .hover(|s| s.bg(p.hover))
                            .child(Icon::new(icons::icon_for(cat)).size(px(32.)).text_color(icon_col))
                            .child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .text_center()
                                    .text_color(p.text)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.selection)
                                    .text_size(px(10.))
                                    .text_color(p.text_secondary)
                                    .child(format!("{} hit(s) · {}", hit.match_count, format::size(hit.size))),
                            ),
                    );
                }
            }
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(
                    div()
                        .id("as-dgrid")
                        .track_scroll(&state.results_scroll)
                        .size_full()
                        .overflow_hidden()
                        .overflow_y_scroll()
                        .child(grid),
                )
                .child(
                    Scrollbar::vertical(&state.results_scroll)
                        .id("as-dgrid-scroll")
                        .mode(ScrollbarMode::Always),
                )
                .into_any_element()
        }
        ResultsViewMode::Details => {
        let mut rows = v_flex()
            .id("as-doc-list")
            .track_scroll(&state.results_scroll)
            .size_full()
            .overflow_hidden()
            .overflow_y_scroll()
            .p_2()
            .gap_1p5();
        if state.doc_results.is_empty() {
            rows = rows.child(
                div()
                    .p_4()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(if state.searched {
                        "No documents matched your query."
                    } else {
                        "Enter terms above and click Search Documents."
                    }),
            );
        } else {
            let disp_limit = {
                let p = crate::settings::app_dir().as_deref().map(crate::folderanalyze::settings_page::AdvSearchPrefs::load).unwrap_or_default();
                if p.max_results == 0 { usize::MAX } else { p.max_results }
            };
            for (i, hit) in state.doc_results.iter().take(disp_limit).enumerate() {
                let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = hit.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                let cat = icons::category_for_ext(&ext.to_ascii_lowercase());
                let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                let parent = hit.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                rows = rows.child(
                    v_flex()
                        .id(("as-dhit", i))
                        .w_full()
                        .p_2()
                        .gap_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .on_mouse_down(MouseButton::Right, {
                            let row_path = hit.path.clone();
                            let row_is_dir = false;
                            let row_name = name.clone();
                            let row_parent = parent.clone();
                            cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                use gpui_kit::assets::IconName as L;
                                let p_open = row_path.clone();
                                let p_dir = row_path.clone();
                                let _ = &row_parent;
                                let p_cp = row_path.display().to_string();
                                let p_nm = row_name.clone();
                                let p_del = row_path.display().to_string();
                                let items = vec![
                                    Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |window, cx| {
                                        if row_is_dir {
                                            crate::workspace::open_path_in_tab(p_open.clone(), window, cx);
                                        } else {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }
                                    }),
                                    Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                        crate::workspace::open_path_select_in_tab(p_dir.clone(), window, cx);
                                    }),
                                    Item::Separator,
                                    Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                    }),
                                    Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                    }),
                                    Item::Separator,
                                    Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                        crate::status_center::delete(cx, vec![PathBuf::from(&p_del)], false);
                                    }),
                                ];
                                fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                            })
                        })
                        .hover(|s| s.bg(p.hover))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Icon::new(icons::icon_for(cat)).size(px(14.)).text_color(icon_col))
                                .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(name))
                                .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(p.selection).text_xs().text_color(p.text_secondary).child(format!("{} hit(s)", hit.match_count)))
                                .child(div().text_xs().text_color(p.text_tertiary).child(hit.engine))
                                .child(div().flex_1())
                                .child(div().text_xs().text_color(p.text_secondary).child(format::size(hit.size))),
                        )
                        .when(!hit.snippet.is_empty(), |d| {
                            d.child(div().text_xs().text_color(p.text_secondary).child(hit.snippet.clone()))
                        })
                        .child(div().text_xs().text_color(p.text_tertiary).child(parent)),
                );
            }
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(rows)
            .child(
                Scrollbar::vertical(&state.results_scroll)
                    .id("as-doc-scroll")
                    .mode(ScrollbarMode::Always),
            )
            .into_any_element()
        }
    };

    let cb_run_q = on_find.clone();
    let query_panel = v_flex()
        .flex_shrink_0()
        .w_full()
        .p_3()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .when_some(state.query_input.as_ref(), |d, inp| {
            d.child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .p_1p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.content_bg)
                            .child(crate::text_menu::textarea(inp).appearance(false)),
                    )
                    .child(
                        div()
                            .id("as-run-query")
                            .w(px(110.))
                            .py_1p5()
                            .rounded(theme::RADIUS_SM)
                            .bg(p.accent)
                            .text_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb_run_q(v, cx)))
                            .child("Run Query"),
                    ),
            )
        })
        .when_some(state.query_error.as_ref(), |d, err| {
            d.child(div().text_xs().text_color(rgb(0xef4444)).child(format!("Error: {err}")))
        })
        .when_some(state.query_input.clone(), |d, q_inp| {
            let cur_text = q_inp.read(cx).value().to_string();
            let last_tok = cur_text.split_whitespace().last().unwrap_or("").to_ascii_lowercase();
            let pool: &[&str] = if cur_text.trim().is_empty() {
                &[
                    "SELECT name, size, path WHERE ",
                    "size > 100MB",
                    "ext = 'pdf'",
                    "ext IN ('jpg', 'png', 'webp')",
                    "name LIKE '%report%'",
                    "ORDER BY size DESC LIMIT 50",
                ]
            } else {
                &[
                    "WHERE", "AND", "OR", "NOT", "LIKE", "ILIKE", "IN", "ORDER BY", "DESC", "ASC", "LIMIT",
                    "name", "path", "ext", "size", "is_dir", "depth", "modified", "created", "accessed", "hidden", "readonly",
                    "size > 100MB", "ext = 'png'", "LIMIT 50",
                ]
            };
            let mut suggestions: Vec<&str> = pool
                .iter()
                .copied()
                .filter(|s| last_tok.is_empty() || cur_text.ends_with(' ') || s.to_ascii_lowercase().starts_with(&last_tok))
                .take(10)
                .collect();
            if suggestions.is_empty() {
                suggestions = pool.iter().copied().take(8).collect();
            }
            let mut chip_row = h_flex().gap_1().flex_wrap().items_center().child(div().text_xs().text_color(p.text_tertiary).child("Suggest:"));
            for (i, sug) in suggestions.into_iter().enumerate() {
                let qi = q_inp.clone();
                let sug_owned = sug.to_string();
                let replace_last = !cur_text.trim().is_empty() && !cur_text.ends_with(' ') && !last_tok.is_empty() && sug.to_ascii_lowercase().starts_with(&last_tok);
                chip_row = chip_row.child(
                    div()
                        .id(("as-sql-sug", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.border_color(p.accent).bg(p.selection))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let cur = qi.read(cx).value().to_string();
                            let next = if replace_last {
                                let trimmed = cur.trim_end();
                                let cut = trimmed.rfind(|c: char| c.is_whitespace()).map(|idx| idx + 1).unwrap_or(0);
                                format!("{}{sug_owned} ", &trimmed[..cut])
                            } else if cur.is_empty() || cur.ends_with(' ') {
                                format!("{cur}{sug_owned} ")
                            } else {
                                format!("{cur} {sug_owned} ")
                            };
                            qi.update(cx, |s, cx| s.set_value(next, window, cx));
                            cx.notify();
                        }))
                        .child(sug),
                );
            }
            d.child(chip_row)
        })
        .child(
            div()
                .text_xs()
                .text_color(p.text_tertiary)
                .child("Fields: name, path, ext, size, is_dir, depth, modified, created, accessed, hidden, readonly · Ops: = != < <= > >= LIKE IN AND OR NOT · Optional fselect.exe supported via tools\\"),
        );

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(paths_bar)
        .child(mode_bar)
        .when(!state.options_collapsed && state.ui_mode == SearchUiMode::Standard, |d| {
            d.child(tab_bar).child(
                h_flex()
                    .flex_shrink_0()
                    .w_full()
                    .items_start()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().flex_1().min_w_0().p_3().child(body_left))
                    .child(right_col),
            )
        })
        .when(!state.options_collapsed && state.ui_mode == SearchUiMode::Query, |d| d.child(query_panel))
        .when(!state.options_collapsed && state.ui_mode == SearchUiMode::Document, |d| d.child(doc_panel))
        .when(!state.options_collapsed && state.ui_mode == SearchUiMode::Image, |d| {
            let root = state.query.root.clone();
            let root_s = if state.search_paths.len() > 1 {
                format!("{} folders ({}…)", state.search_paths.len(), root.display())
            } else {
                root.display().to_string()
            };
            let cb_hits = on_image_hits.clone();
            d.child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Search by Image (Perceptual Hash Engine)"))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("Searches visually similar images under: {root_s}")))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child({
                                use rf_core::folderanalyze::dupes_config::ImageHashAlgo;
                                let mut row = h_flex().gap_1().items_center().flex_wrap()
                                    .child(div().text_xs().text_color(p.text_secondary).child("Method:"));
                                for (i, (algo, label)) in [
                                    (ImageHashAlgo::FileHash, "FileHash"),
                                    (ImageHashAlgo::AHash, "aHash"),
                                    (ImageHashAlgo::DHash, "dHash"),
                                    (ImageHashAlgo::PHash, "pHash"),
                                    (ImageHashAlgo::WHash, "wHash"),
                                    (ImageHashAlgo::Pdq, "PDQ"),
                                    (ImageHashAlgo::ColorHash, "ColorHash"),
                                    (ImageHashAlgo::Blockhash, "Blockhash"),
                                    (ImageHashAlgo::TmkPdq, "TMK+PDQ"),
                                ].into_iter().enumerate() {
                                    let on = state.image_method == algo;
                                    let cb_cfg = on_image_cfg.clone();
                                    let dist = state.image_max_distance;
                                    row = row.child(
                                        div()
                                            .id(("as-im-m", i))
                                            .px_2()
                                            .py_0p5()
                                            .rounded(theme::RADIUS_SM)
                                            .border_1()
                                            .border_color(if on { p.accent } else { p.divider })
                                            .bg(if on { p.selection } else { p.pressed })
                                            .text_xs()
                                            .text_color(if on { p.text } else { p.text_secondary })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |v, _, _, cx| cb_cfg(v, algo, dist, cx)))
                                            .child(label),
                                    );
                                }
                                row
                            })
                            .child({
                                let mut row = h_flex().gap_1().items_center().flex_wrap()
                                    .child(div().text_xs().text_color(p.text_secondary).child("Similarity:"));
                                for (i, (d, label)) in [
                                    (0u32, "Exact (0)"),
                                    (6, "Strict (≤ 6)"),
                                    (12, "Balanced (≤ 12)"),
                                    (18, "Loose (≤ 18)"),
                                ].into_iter().enumerate() {
                                    let on = state.image_max_distance == d;
                                    let cb_cfg = on_image_cfg.clone();
                                    let m = state.image_method;
                                    row = row.child(
                                        div()
                                            .id(("as-im-d", i))
                                            .px_2()
                                            .py_0p5()
                                            .rounded(theme::RADIUS_SM)
                                            .border_1()
                                            .border_color(if on { p.accent } else { p.divider })
                                            .bg(if on { p.selection } else { p.pressed })
                                            .text_xs()
                                            .text_color(if on { p.text } else { p.text_secondary })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |v, _, _, cx| cb_cfg(v, m, d, cx)))
                                            .child(label),
                                    );
                                }
                                row
                            })
                            .child(
                                div()
                                    .id("as-img-pick")
                                    .px_3()
                                    .py_1()
                                    .rounded(theme::RADIUS_SM)
                                    .bg(if state.searching { p.pressed } else { p.accent })
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if state.searching { p.text_tertiary } else { rgb(0xffffff).into() })
                                    .when(!state.searching, |d| d.cursor_pointer())
                                    .on_click(cx.listener({
                                        let busy = state.searching;
                                        let sa_pick = on_state_act.clone();
                                        move |_, _, _, cx| {
                                            if busy {
                                                return;
                                            }
                                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                                files: true,
                                                directories: false,
                                                multiple: false,
                                                prompt: Some("Pick a reference image".into()),
                                            });
                                            let sa_p = sa_pick.clone();
                                            cx.spawn(async move |this, cx| {
                                                let Ok(Ok(Some(paths))) = rx.await else { return };
                                                let Some(ref_img) = paths.into_iter().next() else { return };
                                                let ref_name = ref_img.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                                let _ = this.update(cx, |view, cx| {
                                                    sa_p(view, Box::new(move |st| {
                                                        st.ref_image = Some(ref_img);
                                                        st.finished_banner = None;
                                                        st.status = format!("Reference image selected: {ref_name}. Choose Method/Similarity and click Find Now.");
                                                    }), cx);
                                                });
                                            }).detach();
                                        }
                                    }))
                                    .child("Pick Reference Image…"),
                                )
                                .child({
                                    let can_find = state.ref_image.is_some() && !state.searching;
                                    let cur_ref = state.ref_image.clone();
                                    let cur_method = state.image_method;
                                    let cur_dist = state.image_max_distance;
                                    let roots_f = state.search_paths.clone();
                                    let cb_f = cb_hits.clone();
                                    let sa_set = on_state_act.clone();
                                    let cancel_f = state.cancel_flag.clone();
                                    let pause_f = state.pause_flag.clone();
                                    let scanned_f = state.scanned_count.clone();
                                    div()
                                        .id("as-img-find")
                                        .px_3()
                                        .py_1()
                                        .rounded(theme::RADIUS_SM)
                                        .bg(if can_find { p.accent } else { p.pressed })
                                        .border_1()
                                        .border_color(if can_find { p.accent } else { p.divider })
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if can_find { rgb(0xffffff).into() } else { p.text_tertiary })
                                        .when(can_find, |d| d.cursor_pointer())
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            if !can_find {
                                                return;
                                            }
                                            let Some(ref_img) = cur_ref.clone() else { return };
                                            let roots_c = roots_f.clone();
                                            let cb = cb_f.clone();
                                            let sa_done = sa_set.clone();
                                            let cancel_c = cancel_f.clone();
                                            let pause_c = pause_f.clone();
                                            let scanned_c = scanned_f.clone();
                                            let method_lbl = format!("{cur_method:?}");
                                            let ref_name = ref_img.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                            cancel_c.store(false, std::sync::atomic::Ordering::Relaxed);
                                            pause_c.store(false, std::sync::atomic::Ordering::Relaxed);
                                            scanned_c.store(0, std::sync::atomic::Ordering::Relaxed);
                                            let scanning_msg = format!("Scanning for {ref_name} ({method_lbl} ≤ {cur_dist})…");
                                            sa_set(v, Box::new(move |st| {
                                                st.searching = true;
                                                st.paused = false;
                                                st.finished_banner = None;
                                                st.status = scanning_msg;
                                            }), cx);
                                            let scanned_poll = scanned_c.clone();
                                            let cancel_poll = cancel_c.clone();
                                            let sa_poll = sa_done.clone();
                                            // Lightweight UI progress ticker while background walk runs.
                                            cx.spawn(async move |this, cx| {
                                                loop {
                                                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                                                    let n = scanned_poll.load(std::sync::atomic::Ordering::Relaxed);
                                                    let keep = this.update(cx, |view, cx| {
                                                        sa_poll(view, Box::new(move |st| {
                                                            if st.searching {
                                                                st.status = if st.paused {
                                                                    format!("Paused · checked {n} image(s)")
                                                                } else {
                                                                    format!("Scanning… checked {n} image(s)")
                                                                };
                                                            }
                                                        }), cx);
                                                    });
                                                    if keep.is_err() || cancel_poll.load(std::sync::atomic::Ordering::Relaxed) {
                                                        break;
                                                    }
                                                }
                                            }).detach();
                                            let cancel_end = cancel_c.clone();
                                            let scanned_end = scanned_c.clone();
                                            cx.spawn(async move |this, cx| {
                                                let res = cx.background_spawn(async move {
                                                    run_image_search(&roots_c, &ref_img, cur_method, cur_dist, &cancel_c, &pause_c, &scanned_c)
                                                }).await;
                                                let was_stopped = cancel_end.load(std::sync::atomic::Ordering::Relaxed);
                                                let total_checked = scanned_end.load(std::sync::atomic::Ordering::Relaxed);
                                                match res {
                                                    Ok(hits) => {
                                                        let n_hits = hits.len();
                                                        let msg = if was_stopped {
                                                            format!("■ Search stopped — {n_hits} match(es) found after checking {total_checked} image(s).")
                                                        } else {
                                                            format!("✓ Search finished — found {n_hits} matching image(s) for {ref_name} ({method_lbl} ≤ {cur_dist}, checked {total_checked}).")
                                                        };
                                                        let msg_b = msg.clone();
                                                        let _ = this.update(cx, |view, cx| {
                                                            sa_done(view, Box::new(move |st| {
                                                                st.searching = false;
                                                                st.paused = false;
                                                                st.finished_banner = Some(msg_b);
                                                            }), cx);
                                                            cb(view, hits, msg, cx);
                                                        });
                                                    }
                                                    Err(err) => {
                                                        let msg = format!("Image search error: {err}");
                                                        let msg_b = msg.clone();
                                                        let _ = this.update(cx, |view, cx| {
                                                            sa_done(view, Box::new(move |st| {
                                                                st.searching = false;
                                                                st.paused = false;
                                                                st.status = msg;
                                                                st.finished_banner = Some(msg_b);
                                                            }), cx);
                                                        });
                                                    }
                                                }
                                            }).detach();
                                        }))
                                        .child("Find Now")
                                })
                                .child(div().text_xs().text_color(p.text_tertiary).child(match &state.ref_image {
                                    Some(rp) => format!(
                                        "Ref: {} · {:?} (≤ {})",
                                        rp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                                        state.image_method,
                                        if state.image_method == rf_core::folderanalyze::dupes_config::ImageHashAlgo::FileHash { 0 } else { state.image_max_distance }
                                    ),
                                    None => format!(
                                        "Using {:?} similarity (distance ≤ {}).",
                                        state.image_method,
                                        if state.image_method == rf_core::folderanalyze::dupes_config::ImageHashAlgo::FileHash { 0 } else { state.image_max_distance }
                                    ),
                                })),
                    ),
            )
        })
        .when(state.searching, |d| {
            let n = state.scanned_count.load(std::sync::atomic::Ordering::Relaxed);
            let frac = ((n as f32) / 5000.0).clamp(0.03, 1.0);
            let sa_pause = on_state_act.clone();
            let sa_stop = on_state_act.clone();
            let is_paused = state.paused;
            d.child(
                h_flex()
                    .flex_shrink_0()
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .child(
                        div()
                            .flex_1()
                            .h(px(6.))
                            .rounded_full()
                            .bg(p.divider)
                            .overflow_hidden()
                            .child(div().h_full().w(relative(frac)).bg(if is_paused { rgb(0xf59e0b) } else { rgb(0x22c55e) })),
                    )
                    .child(div().text_xs().text_color(p.text_secondary).child(if is_paused {
                        format!("Paused ({n} checked)")
                    } else {
                        format!("Scanning… {n} checked")
                    }))
                    .child(
                        div()
                            .id("as-img-pause")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.window_bg)
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| {
                                sa_pause(v, Box::new(|st| {
                                    let next = !st.paused;
                                    st.paused = next;
                                    st.pause_flag.store(next, std::sync::atomic::Ordering::Relaxed);
                                }), cx);
                            }))
                            .child(if is_paused { "Resume" } else { "Pause" }),
                    )
                    .child(
                        div()
                            .id("as-img-stop")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .bg(rgb(0xef4444))
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| {
                                sa_stop(v, Box::new(|st| {
                                    st.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                    st.pause_flag.store(false, std::sync::atomic::Ordering::Relaxed);
                                    st.paused = false;
                                }), cx);
                            }))
                            .child("Stop"),
                    ),
            )
        })
        .when_some(state.finished_banner.clone(), |d, banner| {
            let sa_dis = on_state_act.clone();
            let is_err = banner.contains("error");
            let col = if is_err { rgb(0xef4444) } else { rgb(0x22c55e) };
            let bg = if is_err { rgba(0xef444422) } else { rgba(0x22c55e22) };
            d.child(
                h_flex()
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(col)
                    .bg(bg)
                    .child(div().flex_1().text_xs().font_weight(FontWeight::MEDIUM).text_color(col).child(banner))
                    .child(
                        div()
                            .id("as-ban-x")
                            .px_1p5()
                            .text_xs()
                            .text_color(col)
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| {
                                sa_dis(v, Box::new(|st| st.finished_banner = None), cx);
                            }))
                            .child("×"),
                    ),
            )
        })
        .child(status_bar)
        .child(if state.ui_mode == SearchUiMode::Document { doc_results_view } else { results_list })
        .into_any_element()
}

fn run_image_search(
    roots: &[PathBuf],
    ref_img: &std::path::Path,
    cur_method: rf_core::folderanalyze::dupes_config::ImageHashAlgo,
    cur_dist: u32,
    cancel_flag: &std::sync::atomic::AtomicBool,
    pause_flag: &std::sync::atomic::AtomicBool,
    scanned_count: &std::sync::atomic::AtomicUsize,
) -> Result<Vec<AdvSearchHit>, String> {
    use rf_core::folderanalyze::dupes_config::ImageHashAlgo;
    let hash_of = |p: &std::path::Path| -> Option<Vec<u8>> {
        if cur_method == ImageHashAlgo::FileHash {
            return std::fs::read(p).ok();
        }
        let img = image::open(p).ok()?;
        match cur_method {
            ImageHashAlgo::AHash => {
                let small = img.grayscale().resize_exact(8, 8, image::imageops::FilterType::Triangle).to_luma8();
                let avg: u32 = small.pixels().map(|px| px.0[0] as u32).sum::<u32>() / 64;
                let mut h = 0u64;
                for (idx, px) in small.pixels().enumerate() {
                    if (px.0[0] as u32) >= avg { h |= 1u64 << idx; }
                }
                Some(h.to_le_bytes().to_vec())
            }
            ImageHashAlgo::ColorHash => {
                let small = img.resize_exact(4, 4, image::imageops::FilterType::Triangle).to_rgb8();
                Some(small.into_raw())
            }
            ImageHashAlgo::PHash => {
                let small = img.grayscale().resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_luma8();
                let mut vals = [0.0f32; 64];
                let pi = std::f32::consts::PI;
                for u in 0..8usize {
                    for v in 0..8usize {
                        let mut sum = 0.0f32;
                        for y in 0..32usize {
                            let cy = ((2 * y + 1) as f32 * v as f32 * pi / 64.0).cos();
                            for x in 0..32usize {
                                let cx = ((2 * x + 1) as f32 * u as f32 * pi / 64.0).cos();
                                sum += small.get_pixel(x as u32, y as u32).0[0] as f32 * cx * cy;
                            }
                        }
                        vals[u * 8 + v] = sum;
                    }
                }
                let mut sorted = vals;
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let med = sorted[32];
                let mut h = 0u64;
                for (idx, &val) in vals.iter().enumerate() {
                    if val > med { h |= 1u64 << idx; }
                }
                Some(h.to_le_bytes().to_vec())
            }
            ImageHashAlgo::WHash => {
                let small = img.grayscale().resize_exact(16, 16, image::imageops::FilterType::Triangle).to_luma8();
                let mut band = [0u32; 64];
                let mut total = 0u32;
                for by in 0..8usize {
                    for bx in 0..8usize {
                        let s = small.get_pixel((bx * 2) as u32, (by * 2) as u32).0[0] as u32
                            + small.get_pixel((bx * 2 + 1) as u32, (by * 2) as u32).0[0] as u32
                            + small.get_pixel((bx * 2) as u32, (by * 2 + 1) as u32).0[0] as u32
                            + small.get_pixel((bx * 2 + 1) as u32, (by * 2 + 1) as u32).0[0] as u32;
                        band[by * 8 + bx] = s;
                        total += s;
                    }
                }
                let avg = total / 64;
                let mut h = 0u64;
                for (idx, &val) in band.iter().enumerate() {
                    if val >= avg { h |= 1u64 << idx; }
                }
                Some(h.to_le_bytes().to_vec())
            }
            ImageHashAlgo::Blockhash => {
                let small = img.grayscale().resize_exact(16, 16, image::imageops::FilterType::Nearest).to_luma8();
                let mut blocks = [0u32; 64];
                for by in 0..8usize {
                    for bx in 0..8usize {
                        blocks[by * 8 + bx] =
                            small.get_pixel((bx * 2) as u32, (by * 2) as u32).0[0] as u32
                            + small.get_pixel((bx * 2 + 1) as u32, (by * 2) as u32).0[0] as u32
                            + small.get_pixel((bx * 2) as u32, (by * 2 + 1) as u32).0[0] as u32
                            + small.get_pixel((bx * 2 + 1) as u32, (by * 2 + 1) as u32).0[0] as u32;
                    }
                }
                let mut sorted = blocks;
                sorted.sort_unstable();
                let med = sorted[32];
                let mut h = 0u64;
                for (idx, &val) in blocks.iter().enumerate() {
                    if val >= med { h |= 1u64 << idx; }
                }
                Some(h.to_le_bytes().to_vec())
            }
            ImageHashAlgo::Pdq | ImageHashAlgo::TmkPdq => {
                let small = img.grayscale().resize_exact(9, 9, image::imageops::FilterType::Lanczos3).to_luma8();
                let mut h = 0u64;
                let mut bit = 0;
                for y in 0..8 {
                    for x in 0..8 {
                        let gx = small.get_pixel(x, y).0[0] as i32 - small.get_pixel(x + 1, y).0[0] as i32;
                        let gy = small.get_pixel(x, y).0[0] as i32 - small.get_pixel(x, y + 1).0[0] as i32;
                        if gx + gy > 0 { h |= 1u64 << bit; }
                        bit += 1;
                    }
                }
                Some(h.to_le_bytes().to_vec())
            }
            _ => {
                let small = img.grayscale().resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
                let mut h = 0u64;
                let mut bit = 0;
                for y in 0..8 {
                    for x in 0..8 {
                        if small.get_pixel(x, y).0[0] > small.get_pixel(x + 1, y).0[0] {
                            h |= 1u64 << bit;
                        }
                        bit += 1;
                    }
                }
                Some(h.to_le_bytes().to_vec())
            }
        }
    };
    let dist_of = |a: &[u8], b: &[u8]| -> u32 {
        match cur_method {
            ImageHashAlgo::FileHash => if a == b { 0 } else { u32::MAX },
            ImageHashAlgo::ColorHash => {
                let sum: u32 = a.iter().zip(b.iter()).map(|(x, y)| x.abs_diff(*y) as u32).sum();
                (sum / (a.len().max(1) as u32)).min(64)
            }
            _ => {
                if a.len() == 8 && b.len() == 8 {
                    let ha = u64::from_le_bytes(a.try_into().unwrap());
                    let hb = u64::from_le_bytes(b.try_into().unwrap());
                    (ha ^ hb).count_ones()
                } else { u32::MAX }
            }
        }
    };
    let Some(ref_h) = hash_of(ref_img) else {
        return Err(format!(
            "Could not decode reference image '{}' (built-in decoder supports PNG, JPEG, WebP).",
            ref_img.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        ));
    };
    let mut stack = roots.to_vec();
    let mut seen_files = std::collections::HashSet::new();
    let mut scored: Vec<(u32, AdvSearchHit)> = Vec::new();
    let mut seen = 0usize;
    while let Some(dir) = stack.pop() {
        if cancel_flag.load(std::sync::atomic::Ordering::Relaxed) { break; }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if cancel_flag.load(std::sync::atomic::Ordering::Relaxed) { break; }
            while pause_flag.load(std::sync::atomic::Ordering::Relaxed) {
                if cancel_flag.load(std::sync::atomic::Ordering::Relaxed) { break; }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let p = e.path();
            if p.is_dir() {
                let dn = e.file_name().to_string_lossy().to_ascii_lowercase();
                if matches!(dn.as_str(), "$recycle.bin" | "system volume information" | ".git" | "node_modules") {
                    continue;
                }
                stack.push(p);
            } else if rf_core::folderanalyze::media_config::is_image_file(&p) && seen_files.insert(p.clone()) {
                seen += 1;
                scanned_count.store(seen, std::sync::atomic::Ordering::Relaxed);
                if let Some(h) = hash_of(&p) {
                    let dist = dist_of(&ref_h, &h);
                    let limit = if cur_method == ImageHashAlgo::FileHash { 0 } else { cur_dist };
                    if dist <= limit {
                        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                        scored.push((dist, AdvSearchHit { path: p, size, is_dir: false }));
                    }
                }
            }
        }
    }
    scored.sort_by_key(|(d, _)| *d);
    Ok(scored.into_iter().map(|(_, h)| h).collect())
}

fn build_adv_search_report(fmt: &str, hits: &[AdvSearchHit]) -> Vec<u8> {
    let csv_esc = |s: &str| {
        if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
    };
    let xml_esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    match fmt {
        "txt" => hits.iter().map(|h| h.path.display().to_string()).collect::<Vec<_>>().join("\n").into_bytes(),
        "csv" => {
            let mut out = String::from("Name,Type,Ext,Size,Path\n");
            for h in hits {
                let name = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if h.is_dir { String::new() } else { h.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default() };
                let kind = if h.is_dir { "Folder" } else { "File" };
                out.push_str(&format!("{},{},{},{},{}\n", csv_esc(&name), kind, csv_esc(&ext), h.size, csv_esc(&h.path.display().to_string())));
            }
            out.into_bytes()
        }
        "xlsx" => {
            let mut out = String::from(
                "<?xml version=\"1.0\"?><?mso-application progid=\"Excel.Sheet\"?>\
                 <Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\
                 <Worksheet ss:Name=\"Search Results\"><Table>\
                 <Row><Cell><Data ss:Type=\"String\">Name</Data></Cell><Cell><Data ss:Type=\"String\">Type</Data></Cell>\
                 <Cell><Data ss:Type=\"String\">Ext</Data></Cell><Cell><Data ss:Type=\"String\">Size</Data></Cell>\
                 <Cell><Data ss:Type=\"String\">Path</Data></Cell></Row>",
            );
            for h in hits {
                let name = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if h.is_dir { String::new() } else { h.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default() };
                let kind = if h.is_dir { "Folder" } else { "File" };
                out.push_str(&format!(
                    "<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{kind}</Data></Cell>\
                     <Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"Number\">{}</Data></Cell>\
                     <Cell><Data ss:Type=\"String\">{}</Data></Cell></Row>",
                    xml_esc(&name), xml_esc(&ext), h.size, xml_esc(&h.path.display().to_string()),
                ));
            }
            out.push_str("</Table></Worksheet></Workbook>");
            out.into_bytes()
        }
        "html" => {
            let total_bytes: u64 = hits.iter().filter(|h| !h.is_dir).map(|h| h.size).sum();
            let mut out = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>Advanced Search Report</title>\
                 <style>body{{font-family:Segoe UI,sans-serif;background:#18181b;color:#e4e4e7;padding:24px}}\
                 table{{border-collapse:collapse;width:100%;font-size:13px}}th,td{{border-bottom:1px solid #2e2e33;padding:6px 10px;text-align:left}}</style></head>\
                 <body><h2>Advanced Search Report</h2><p>{} item(s) · Total size: {}</p>\
                 <table><tr><th>Name</th><th>Type</th><th>Size</th><th>Path</th></tr>",
                hits.len(), format::size(total_bytes),
            );
            for h in hits {
                let name = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let kind = if h.is_dir { "Folder" } else { "File" };
                let sz = if h.is_dir { "<DIR>".into() } else { format::size(h.size) };
                out.push_str(&format!("<tr><td>{}</td><td>{kind}</td><td>{sz}</td><td>{}</td></tr>", xml_esc(&name), xml_esc(&h.path.display().to_string())));
            }
            out.push_str("</table></body></html>");
            out.into_bytes()
        }
        _ => {
            let pdf_esc = |s: &str| s.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)").chars().filter(|c| c.is_ascii()).collect::<String>();
            let total_bytes: u64 = hits.iter().filter(|h| !h.is_dir).map(|h| h.size).sum();
            let mut lines = vec![
                "Advanced Search Report".to_string(),
                format!("Items: {}   Total size: {}", hits.len(), format::size(total_bytes)),
                String::new(),
            ];
            for h in hits.iter().take(45) {
                lines.push(pdf_esc(&h.path.display().to_string()));
            }
            let mut stream = String::from("BT /F1 9 Tf 40 760 Td 14 TL ");
            for l in lines {
                stream.push_str(&format!("({l}) Tj T* "));
            }
            stream.push_str("ET");
            let objs = [
                "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n".to_string(),
                "2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_string(),
                "3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj\n".to_string(),
                format!("4 0 obj << /Length {} >> stream\n{stream}\nendstream endobj\n", stream.len()),
                "5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n".to_string(),
            ];
            let mut pdf = String::from("%PDF-1.4\n");
            let mut offs = Vec::new();
            for o in &objs {
                offs.push(pdf.len());
                pdf.push_str(o);
            }
            let xref = pdf.len();
            pdf.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
            for off in offs {
                pdf.push_str(&format!("{off:010} 00000 n \n"));
            }
            pdf.push_str(&format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1));
            pdf.into_bytes()
        }
    }
}

struct TreeItem {
    path: PathBuf,
    size: u64,
    is_dir: bool,
    idx: usize,
    badge: Option<String>,
}

fn render_results_tree<V: 'static>(
    items: &[TreeItem],
    state: &AdvSearchState,
    p: &Palette,
    on_state_act: &(impl Fn(&mut V, Box<dyn FnOnce(&mut AdvSearchState)>, &mut Context<V>) + 'static + Clone),
    cx: &mut Context<V>,
) -> AnyElement {
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    if items.is_empty() {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p_4()
            .text_xs()
            .text_color(p.text_tertiary)
            .child(if state.searched {
                "No files or folders matched your criteria."
            } else {
                "Configure filters above and click Find Now."
            })
            .into_any_element();
    }

    let prefs = crate::settings::app_dir()
        .as_deref()
        .map(crate::folderanalyze::settings_page::AdvSearchPrefs::load)
        .unwrap_or_default();

    let mut top_roots: BTreeSet<PathBuf> = BTreeSet::new();
    let mut child_dirs: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
    let mut child_files: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    let mut dir_stats: HashMap<PathBuf, (usize, u64)> = HashMap::new();

    let disp_limit = if prefs.max_results == 0 { usize::MAX } else { prefs.max_results };
    for (pos, item) in items.iter().take(disp_limit).enumerate() {
        // Find the deepest search path that contains this item, or fall back to its parent.
        let anchor = state
            .search_paths
            .iter()
            .filter(|sp| item.path.starts_with(sp))
            .max_by_key(|sp| sp.components().count())
            .cloned()
            .unwrap_or_else(|| item.path.parent().map(|d| d.to_path_buf()).unwrap_or_else(|| item.path.clone()));
        top_roots.insert(anchor.clone());

        let leaf_dir = if item.is_dir {
            item.path.clone()
        } else {
            item.path.parent().map(|d| d.to_path_buf()).unwrap_or_else(|| anchor.clone())
        };
        if !item.is_dir {
            child_files.entry(leaf_dir.clone()).or_default().push(pos);
        }

        // Register intermediate directories up to `anchor`.
        let mut cur = leaf_dir;
        loop {
            let st = dir_stats.entry(cur.clone()).or_insert((0, 0));
            st.0 += 1;
            if !item.is_dir {
                st.1 = st.1.saturating_add(item.size);
            }
            if cur == anchor {
                break;
            }
            let Some(par) = cur.parent().map(|d| d.to_path_buf()) else {
                top_roots.insert(cur);
                break;
            };
            child_dirs.entry(par.clone()).or_default().insert(cur.clone());
            if !par.starts_with(&anchor) {
                top_roots.insert(cur);
                break;
            }
            cur = par;
        }
    }

    enum FlatRow {
        Dir { path: PathBuf, depth: usize, count: usize, bytes: u64, expanded: bool },
        File { pos: usize, depth: usize },
    }
    fn collect_flat(
        dir: &PathBuf,
        depth: usize,
        state: &AdvSearchState,
        disp_limit: usize,
        child_dirs: &BTreeMap<PathBuf, BTreeSet<PathBuf>>,
        child_files: &BTreeMap<PathBuf, Vec<usize>>,
        dir_stats: &HashMap<PathBuf, (usize, u64)>,
        out: &mut Vec<FlatRow>,
    ) {
        if disp_limit > 0 && out.len() >= disp_limit {
            return;
        }
        let expanded = state.is_tree_dir_expanded(dir);
        let (count, bytes) = dir_stats.get(dir).copied().unwrap_or((0, 0));
        out.push(FlatRow::Dir { path: dir.clone(), depth, count, bytes, expanded });
        if expanded {
            if let Some(subs) = child_dirs.get(dir) {
                for sub in subs {
                    collect_flat(sub, depth + 1, state, disp_limit, child_dirs, child_files, dir_stats, out);
                }
            }
            if let Some(files) = child_files.get(dir) {
                for &pos in files {
                    if disp_limit > 0 && out.len() >= disp_limit {
                        break;
                    }
                    out.push(FlatRow::File { pos, depth: depth + 1 });
                }
            }
        }
    }

    let mut flat = Vec::new();
    for root in &top_roots {
        collect_flat(root, 0, state, disp_limit, &child_dirs, &child_files, &dir_stats, &mut flat);
    }

    let sa_exp = on_state_act.clone();
    let sa_col = on_state_act.clone();
    let hdr = h_flex()
        .flex_shrink_0()
        .w_full()
        .px_3()
        .py_1()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_tertiary).child("Folder Tree"))
        .child(div().flex_1())
        .child(
            div()
                .id("as-tree-exp-all")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .on_click(cx.listener(move |v, _, _, cx| {
                    sa_exp(v, Box::new(|st| {
                        st.tree_expand_default = true;
                        st.tree_toggled.clear();
                    }), cx);
                }))
                .child("Expand All"),
        )
        .child(
            div()
                .id("as-tree-col-all")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .on_click(cx.listener(move |v, _, _, cx| {
                    sa_col(v, Box::new(|st| {
                        st.tree_expand_default = false;
                        st.tree_toggled.clear();
                    }), cx);
                }))
                .child("Collapse All"),
        );

    let mut rows = v_flex()
        .id("as-tree-rows")
        .track_scroll(&state.results_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll();

    for (row_i, row) in flat.into_iter().enumerate() {
        match row {
            FlatRow::Dir { path, depth, count, bytes, expanded } => {
                let label = if depth == 0 {
                    path.display().to_string()
                } else {
                    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
                };
                let sa_tog = on_state_act.clone();
                let tog_p = path.clone();
                let dir_ctx_p = path.clone();
                let dir_ctx_n = label.clone();
                let indent = (depth as f32) * 16.0 + 10.0;
                rows = rows.child(
                    h_flex()
                        .id(("as-tr-dir", row_i))
                        .w_full()
                        .pl(px(indent))
                        .pr_3()
                        .py_1()
                        .gap_1p5()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let dp = tog_p.clone();
                            sa_tog(v, Box::new(move |st| st.toggle_tree_dir(dp)), cx);
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let p_open = dir_ctx_p.clone();
                            let p_cp = dir_ctx_p.display().to_string();
                            let p_nm = dir_ctx_n.clone();
                            let items = vec![
                                Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                    crate::workspace::open_path_in_tab(p_open.clone(), window, cx);
                                }),
                                Item::Separator,
                                Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                }),
                                Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(div().w(px(14.)).text_xs().text_color(p.text_tertiary).child(if expanded { "▾" } else { "▸" }))
                        .child(Icon::new(gpui_kit::assets::IconName::Folder).size(px(14.)).text_color(p.accent))
                        .child(div().flex_1().min_w_0().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                        .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(p.pressed).text_size(px(10.)).text_color(p.text_secondary).child(format!("{count} item(s)")))
                        .when(prefs.col_size, |d| {
                            d.child(div().w(px(72.)).text_right().text_xs().text_color(p.text_secondary).child(format::size(bytes)))
                        }),
                );
            }
            FlatRow::File { pos, depth } => {
                let item = &items[pos];
                let item_idx = item.idx;
                let name = item.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = item.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                let cat = icons::category_for_ext(&ext.to_ascii_lowercase());
                let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                let is_sel = state.selected.contains(&item_idx);
                let sa_row = on_state_act.clone();
                let sa_chk = on_state_act.clone();
                let open_p = item.path.clone();
                let row_path = item.path.clone();
                let row_name = name.clone();
                let indent = (depth as f32) * 16.0 + 10.0;
                let mtime_s = if prefs.col_modified {
                    std::fs::metadata(&item.path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| format::datetime(d.as_millis() as i64))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                rows = rows.child(
                    h_flex()
                        .id(("as-tr-file", row_i))
                        .w_full()
                        .pl(px(indent))
                        .pr_3()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .when(is_sel, |d| d.bg(p.selection))
                        .hover(|s| s.bg(p.hover))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| {
                            if ev.click_count() >= 2 {
                                let _ = std::process::Command::new("explorer.exe").arg(&open_p).spawn();
                            } else {
                                let ctrl = ev.modifiers().control || ev.modifiers().shift;
                                sa_row(v, Box::new(move |st| {
                                    if ctrl {
                                        if !st.selected.remove(&item_idx) { st.selected.insert(item_idx); }
                                    } else {
                                        st.selected.clear();
                                        st.selected.insert(item_idx);
                                    }
                                }), cx);
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let p_open = row_path.clone();
                            let p_dir = row_path.clone();
                            let p_cp = row_path.display().to_string();
                            let p_nm = row_name.clone();
                            let p_del = row_path.display().to_string();
                            let items = vec![
                                Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, _| {
                                    let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                }),
                                Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                    crate::workspace::open_path_select_in_tab(p_dir.clone(), window, cx);
                                }),
                                Item::Separator,
                                Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                }),
                                Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                }),
                                Item::Separator,
                                Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                    crate::status_center::delete(cx, vec![PathBuf::from(&p_del)], false);
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(
                            div()
                                .id(("as-tr-chk", row_i))
                                .w(px(14.))
                                .h(px(14.))
                                .flex_shrink_0()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(if is_sel { p.accent } else { p.divider })
                                .bg(if is_sel { p.accent } else { rgba(0x00000000).into() })
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .text_color(rgb(0xffffff))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    sa_chk(v, Box::new(move |st| {
                                        if !st.selected.remove(&item_idx) { st.selected.insert(item_idx); }
                                    }), cx);
                                }))
                                .child(if is_sel { "✓" } else { "" }),
                        )
                        .child(Icon::new(icons::icon_for(cat)).size(px(14.)).text_color(icon_col))
                        .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                        .when_some(item.badge.clone(), |d, b| {
                            d.child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(p.selection).text_size(px(10.)).text_color(p.text_secondary).child(b))
                        })
                        .when(prefs.col_ext, |d| {
                            d.child(div().w(px(54.)).text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(ext))
                        })
                        .when(prefs.col_size, |d| {
                            d.child(div().w(px(72.)).text_right().text_xs().text_color(p.text_secondary).child(format::size(item.size)))
                        })
                        .when(prefs.col_modified, |d| {
                            d.child(div().w(px(124.)).text_right().text_xs().text_color(p.text_tertiary).child(mtime_s))
                        }),
                );
            }
        }
    }

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(hdr)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(rows)
                .child(
                    Scrollbar::vertical(&state.results_scroll)
                        .id("as-tree-scroll")
                        .mode(ScrollbarMode::Always),
                ),
        )
        .into_any_element()
}
