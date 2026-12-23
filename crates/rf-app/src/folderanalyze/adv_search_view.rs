//! Advanced Search tab UI (modeled after XYplorer / Directory Opus Find Files):
//! Tabs: `Name & Location` | `Size` | `Date` | `Attributes` | `Tags` | `Contents`
//! Right sidebar: `Find Now` + `Applied filters` checkboxes.
//! Bottom area: live matching results list.

use std::path::PathBuf;

use gpui_kit::component::input::{InputState, TextareaState};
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
}

pub struct AdvSearchState {
    pub ui_mode: SearchUiMode,
    pub active_tab: AdvSearchTab,
    pub view_mode: ResultsViewMode,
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
}

impl AdvSearchState {
    pub fn new(root: PathBuf) -> Self {
        Self {
            ui_mode: SearchUiMode::Standard,
            active_tab: AdvSearchTab::NameLocation,
            view_mode: ResultsViewMode::Details,
            query: AdvSearchQuery::new(root),
            query_text: "size > 10mb ORDER BY size DESC LIMIT 50".into(),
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
        }
    }

    pub fn run(&mut self) {
        self.query_error = None;
        if self.ui_mode == SearchUiMode::Document {
            let root = self.query.root.clone();
            let cfg = crate::folderanalyze::settings_page::load_doc_search_config();
            if self.doc_query_text.trim().is_empty() {
                self.doc_results.clear();
                self.status = "Enter search terms or \"exact phrase\" for Document search.".into();
                return;
            }
            let hits = rf_win::folderanalyze::doc_search::search_documents(&root, &self.doc_query_text, self.doc_category, &cfg);
            self.doc_results = hits;
            self.results.clear();
            self.searched = true;
            self.status = format!("Document search found {} matching file(s).", self.doc_results.len());
            return;
        }
        if self.ui_mode == SearchUiMode::Query {
            let root = self.query.root.clone();
            match rf_core::folderanalyze::fselect_query::run_fselect_query(&self.query_text, &root) {
                Ok(hits) => {
                    self.results = hits;
                    self.searched = true;
                    self.status = format!("Query found {} matching item(s) [built-in].", self.results.len());
                }
                Err(builtin_err) => {
                    // If optional fselect.exe is installed in tools\ / PATH, try delegating full SQL queries to it.
                    if rf_win::folderanalyze::ext_search::find_tool("fselect.exe").is_some() {
                        match rf_win::folderanalyze::ext_search::run_fselect(&self.query_text, &root) {
                            Ok(paths) => {
                                self.results = paths
                                    .into_iter()
                                    .map(|path| {
                                        let meta = std::fs::metadata(&path).ok();
                                        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                                        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                                        AdvSearchHit { path, size, is_dir }
                                    })
                                    .collect();
                                self.searched = true;
                                self.status = format!("Query found {} matching item(s) [fselect.exe].", self.results.len());
                                return;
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
                }
            }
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
                .child(div().w(px(220.)).child("Name"))
                .child(div().w(px(64.)).child("Ext"))
                .child(div().w(px(88.)).text_right().child("Size"))
                .child(div().flex_1().child("Path"));
            let mut rows = v_flex()
                .id("as-results")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_1()
                .gap_0p5();
            for (i, hit) in state.results.iter().take(500).enumerate() {
                let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let ext = if hit.is_dir { String::new() } else { hit.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default() };
                let cat = if hit.is_dir { icons::Category::Folder } else { icons::category_for_ext(&ext.to_ascii_lowercase()) };
                let icon_col: Hsla = theme::kind_color(cat, p.dark).into();
                let parent = hit.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
                rows = rows.child(
                    h_flex()
                        .id(("as-hit", i))
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_3()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .hover(|s| s.bg(p.hover))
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
                        .child(div().w(px(64.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(ext))
                        .child(div().w(px(88.)).flex_shrink_0().text_right().text_xs().text_color(p.text_secondary).child(if hit.is_dir { "<DIR>".into() } else { format::size(hit.size) }))
                        .child(div().flex_1().min_w_0().text_xs().text_color(p.text_tertiary).overflow_hidden().whitespace_nowrap().child(parent)),
                );
            }
            v_flex().flex_1().min_h_0().w_full().overflow_hidden().child(hdr).child(rows).into_any_element()
        }
        ResultsViewMode::Grid => {
            let mut grid = h_flex().flex_wrap().gap_2().p_3().items_start();
            for (i, hit) in state.results.iter().take(400).enumerate() {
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
                .id("as-grid")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .overflow_y_scroll()
                .child(grid)
                .into_any_element()
        }
    };

    let cb_det = on_view_mode.clone();
    let cb_grd = on_view_mode.clone();
    let status_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_2()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().text_color(p.text_secondary).child(state.status.clone()))
        .child(
            h_flex()
                .gap_1()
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
                ),
        );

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

    let doc_results_view: AnyElement = {
        let mut rows = v_flex()
            .id("as-doc-list")
            .flex_1()
            .min_h_0()
            .w_full()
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
            for (i, hit) in state.doc_results.iter().take(250).enumerate() {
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
        rows.into_any_element()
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
        .child(mode_bar)
        .when(state.ui_mode == SearchUiMode::Standard, |d| {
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
        .when(state.ui_mode == SearchUiMode::Query, |d| d.child(query_panel))
        .when(state.ui_mode == SearchUiMode::Document, |d| d.child(doc_panel))
        .when(state.ui_mode == SearchUiMode::Image, |d| {
            let root = state.query.root.clone();
            let root_s = root.display().to_string();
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
                            .child(
                                div()
                                    .id("as-img-pick")
                                    .px_3()
                                    .py_1()
                                    .rounded(theme::RADIUS_SM)
                                    .bg(p.accent)
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: true,
                                            directories: false,
                                            multiple: false,
                                            prompt: Some("Pick a reference image".into()),
                                        });
                                        let root_c = root.clone();
                                        let cb = cb_hits.clone();
                                        cx.spawn(async move |this, cx| {
                                            let Ok(Ok(Some(paths))) = rx.await else { return };
                                            let Some(ref_img) = paths.into_iter().next() else { return };
                                            let ref_name = ref_img.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                            let hits = cx.background_spawn(async move {
                                                let dhash = |p: &std::path::Path| -> Option<u64> {
                                                    let img = image::open(p).ok()?.grayscale();
                                                    let small = img.resize_exact(9, 8, image::imageops::FilterType::Triangle).to_luma8();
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
                                                    Some(h)
                                                };
                                                let Some(ref_h) = dhash(&ref_img) else { return Vec::new() };
                                                let mut stack = vec![root_c];
                                                let mut scored: Vec<(u32, AdvSearchHit)> = Vec::new();
                                                let mut seen = 0usize;
                                                while let Some(dir) = stack.pop() {
                                                    if seen > 5000 { break; }
                                                    let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                                                    for e in rd.flatten() {
                                                        let p = e.path();
                                                        if p.is_dir() {
                                                            stack.push(p);
                                                        } else if rf_core::folderanalyze::media_config::is_image_file(&p) {
                                                            seen += 1;
                                                            if let Some(h) = dhash(&p) {
                                                                let dist = (ref_h ^ h).count_ones();
                                                                if dist <= 12 {
                                                                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                                                                    scored.push((dist, AdvSearchHit { path: p, size, is_dir: false }));
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                scored.sort_by_key(|(d, _)| *d);
                                                scored.into_iter().map(|(_, h)| h).collect::<Vec<_>>()
                                            }).await;
                                            let msg = format!("Found {} similar image(s) matching {ref_name} (dHash ≤ 12).", hits.len());
                                            let _ = this.update(cx, |view, cx| {
                                                cb(view, hits, msg, cx);
                                            });
                                        }).detach();
                                    }))
                                    .child("Pick Reference Image…"),
                            )
                            .child(div().text_xs().text_color(p.text_tertiary).child("Uses pure-Rust 8×8 dHash similarity (distance ≤ 12).")),
                    ),
            )
        })
        .child(status_bar)
        .child(if state.ui_mode == SearchUiMode::Document { doc_results_view } else { results_list })
        .into_any_element()
}
