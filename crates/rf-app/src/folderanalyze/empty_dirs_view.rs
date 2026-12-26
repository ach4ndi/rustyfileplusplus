//! Remove Empty Directories (RED-style) standalone scan view.
//! Split into dedicated `Scan List (N)` and `Results` sub-tabs matching Duplicate Search.
//! Supports `List` / `Tree` views, single/multi-select checkboxes, Recycle Bin, and Permanent Delete.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::empty_dirs::{EmptyDirSettings, EmptyScanResult, scan_empty_dirs};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptySubTab {
    ScanList,
    #[default]
    Results,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptyViewMode {
    #[default]
    List,
    Tree,
}

pub struct EmptyDirsState {
    pub settings: EmptyDirSettings,
    pub config_dir: Option<PathBuf>,
    pub sub_tab: EmptySubTab,
    pub view_mode: EmptyViewMode,
    pub result: Option<EmptyScanResult>,
    /// Selected indices into `result.empty_dirs`.
    pub selected: BTreeSet<usize>,
    pub status: String,
    pub scanning: bool,
    pub scroll: ScrollHandle,
}

impl EmptyDirsState {
    pub fn new(config_dir: Option<PathBuf>) -> Self {
        let settings = config_dir
            .as_deref()
            .map(EmptyDirSettings::load)
            .unwrap_or_default();
        Self {
            settings,
            config_dir,
            sub_tab: EmptySubTab::ScanList,
            view_mode: EmptyViewMode::List,
            result: None,
            selected: BTreeSet::new(),
            status: "Ready. Click Start Scan to find empty directories.".into(),
            scanning: false,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn reload_settings(&mut self) {
        if let Some(dir) = &self.config_dir {
            self.settings = EmptyDirSettings::load(dir);
        }
    }

    pub fn save_settings(&self) {
        if let Some(dir) = &self.config_dir {
            self.settings.save(dir);
        }
    }

    pub fn run_scan_sync(&mut self, root: PathBuf) {
        self.reload_settings();
        self.sub_tab = EmptySubTab::Results;
        self.scanning = true;
        let targets: Vec<PathBuf> = if self.settings.scan_folders.is_empty() {
            vec![root]
        } else {
            self.settings.scan_folders.iter().map(PathBuf::from).collect()
        };
        let mut combined = EmptyScanResult {
            empty_dirs: Vec::new(),
            scanned_dirs: 0,
            errors: 0,
        };
        for t in &targets {
            let res = scan_empty_dirs(t, &self.settings);
            combined.scanned_dirs += res.scanned_dirs;
            combined.errors += res.errors;
            combined.empty_dirs.extend(res.empty_dirs);
        }
        self.selected = (0..combined.empty_dirs.len()).collect();
        self.status = format!(
            "Found {} empty director(ies) across {} root(s) (scanned {}, {} errors).",
            combined.empty_dirs.len(),
            targets.len(),
            combined.scanned_dirs,
            combined.errors
        );
        self.result = Some(combined);
        self.scanning = false;
    }

    pub fn toggle_select(&mut self, idx: usize) {
        if !self.selected.remove(&idx) {
            self.selected.insert(idx);
        }
    }

    pub fn select_all(&mut self) {
        if let Some(res) = &self.result {
            self.selected = (0..res.empty_dirs.len()).collect();
        }
    }

    pub fn select_none(&mut self) {
        self.selected.clear();
    }

    pub fn delete_selected(&mut self, permanent: bool) {
        self.reload_settings();
        let Some(res) = self.result.as_mut() else {
            self.status = "Run a scan first.".into();
            return;
        };
        if self.selected.is_empty() {
            self.status = "Select one or more folders first.".into();
            return;
        }
        let mut removed = 0usize;
        let mut failed = 0usize;
        let mut kept = Vec::new();
        for (i, entry) in std::mem::take(&mut res.empty_dirs).into_iter().enumerate() {
            if !self.selected.contains(&i) {
                kept.push(entry);
                continue;
            }
            let p = PathBuf::from(&entry.path);
            let r = if permanent {
                std::fs::remove_dir(&p).map_err(|e| e.to_string())
            } else {
                rf_win::fileops::shell_delete_quiet(&[p], true).map(|_| ()).map_err(|e| e.to_string())
            };
            match r {
                Ok(()) => removed += 1,
                Err(_) => {
                    failed += 1;
                    kept.push(entry);
                    if !self.settings.ignore_delete_errors || failed as u32 >= self.settings.max_loop_errors {
                        break;
                    }
                }
            }
            if self.settings.delete_pause_ms > 0 && self.settings.delete_pause_ms <= 500 {
                std::thread::sleep(std::time::Duration::from_millis(self.settings.delete_pause_ms));
            }
        }
        res.empty_dirs = kept;
        self.selected.clear();
        let verb = if permanent { "Permanently deleted" } else { "Recycled" };
        self.status = format!("{verb} {removed} empty director(ies), {failed} failed.");
    }
}

/// Flattened tree row for `EmptyViewMode::Tree`.
struct TreeRow {
    depth: usize,
    label: String,
    reason: String,
    /// `Some(idx)` for an actual empty folder found by the scan; `None` for a parent branch header.
    entry_idx: Option<usize>,
}

fn build_tree_rows(entries: &[rf_core::folderanalyze::empty_dirs::EmptyDirEntry]) -> Vec<TreeRow> {
    // Group by parent directory, preserving sorted order.
    let mut groups: BTreeMap<String, Vec<(usize, String, String)>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        let p = Path::new(&e.path);
        let parent = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| e.path.clone());
        groups.entry(parent).or_default().push((i, name, e.reason.clone()));
    }
    let mut out = Vec::new();
    for (parent, children) in groups {
        out.push(TreeRow { depth: 0, label: parent, reason: format!("{} item(s)", children.len()), entry_idx: None });
        for (idx, name, reason) in children {
            out.push(TreeRow { depth: 1, label: name, reason, entry_idx: Some(idx) });
        }
    }
    out
}

pub fn render_empty_dirs<V: 'static>(
    state: &EmptyDirsState,
    root: &std::path::Path,
    p: &Palette,
    cx: &mut Context<V>,
    on_scan: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_delete: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
    on_subtab: impl Fn(&mut V, EmptySubTab, &mut Context<V>) + 'static + Clone,
    on_view_mode: impl Fn(&mut V, EmptyViewMode, &mut Context<V>) + 'static + Clone,
    on_toggle_sel: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_sel_all: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
    on_add_folder: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_remove_folder: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_clear_folders: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let q_count = state.settings.scan_folders.len();
    let r_count = state.result.as_ref().map(|r| r.empty_dirs.len()).unwrap_or(0);
    let sel_count = state.selected.len();

    let tab_btn = |id: &'static str, label: String, which: EmptySubTab, cx: &mut Context<V>| {
        let on = state.sub_tab == which;
        let cb = on_subtab.clone();
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, which, cx)))
            .child(label)
    };

    let sub_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(tab_btn("ed-tab-list", format!("Scan List ({q_count})"), EmptySubTab::ScanList, cx))
        .child(tab_btn(
            "ed-tab-res",
            if r_count > 0 { format!("Results ({r_count})") } else { "Results".into() },
            EmptySubTab::Results,
            cx,
        ));

    let body: AnyElement = match state.sub_tab {
        EmptySubTab::ScanList => {
            let cb_scan = on_scan.clone();
            let cb_add = on_add_folder.clone();
            let cb_clr = on_clear_folders.clone();
            let mut list = v_flex().gap_1();
            if state.settings.scan_folders.is_empty() {
                list = list.child(div().p_2().text_xs().text_color(p.text_tertiary).child(format!(
                    "No extra folders queued. Scanning will use default root ({}). Right-click any folder → 'Add to Empty Folder Scan List', or click '+ Add Folder'.",
                    root.display()
                )));
            } else {
                for (i, path_str) in state.settings.scan_folders.iter().enumerate() {
                    let cb_rm = on_remove_folder.clone();
                    list = list.child(
                        h_flex()
                            .id(("ed-q", i))
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .bg(p.pressed)
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(path_str.clone()))
                            .child(
                                div()
                                    .id(("ed-q-rm", i))
                                    .px_1()
                                    .text_xs()
                                    .text_color(p.text_tertiary)
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(p.text))
                                    .on_click(cx.listener(move |v, _, _, cx| cb_rm(v, i, cx)))
                                    .child("×"),
                            ),
                    );
                }
            }
            v_flex()
                .size_full()
                .p_3()
                .gap_2()
                .overflow_hidden()
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Scan List ({q_count})")))
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("ed-q-scan")
                                .px_3()
                                .py_1p5()
                                .rounded(theme::RADIUS_SM)
                                .bg(p.accent)
                                .text_xs()
                                .text_color(rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(move |v, _, _, cx| cb_scan(v, cx)))
                                .child("Start Scan"),
                        )
                        .child(
                            div()
                                .id("ed-q-add")
                                .px_2p5()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .text_xs()
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| cb_add(v, cx)))
                                .child("+ Add Folder"),
                        )
                        .child(
                            div()
                                .id("ed-q-clr")
                                .px_2p5()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .text_xs()
                                .text_color(if q_count > 0 { p.text } else { p.text_tertiary })
                                .when(q_count > 0, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_clr(v, cx))))
                                .child("Clear List"),
                        )
                        .child(
                            div()
                                .id("ed-q-cfg")
                                .px_2p5()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .text_xs()
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(|_, window, cx| { crate::workspace::open_settings_tab_in(window, cx); })
                                .child("⚙ Settings"),
                        ),
                )
                .child(
                    div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(
                        v_flex().id("ed-q-scroll").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().child(list),
                    ).child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                            .id("ed-q-bar")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
                )
                .into_any_element()
        }
        EmptySubTab::Results => {
            let cb_rec = on_delete.clone();
            let cb_perm = on_delete.clone();
            let cb_vl = on_view_mode.clone();
            let cb_vt = on_view_mode.clone();
            let cb_sa = on_sel_all.clone();
            let cb_sn = on_sel_all.clone();
            let has_sel = sel_count > 0;

            let bar = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_2()
                .gap_1p5()
                .items_center()
                .flex_wrap()
                .border_b_1()
                .border_color(p.divider)
                .child(
                    div()
                        .id("ed-run-scan")
                        .px_3()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.accent)
                        .text_xs()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| on_scan(v, cx)))
                        .child("Scan Now"),
                )
                .child(
                    div()
                        .id("ed-sel-all")
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| cb_sa(v, true, cx)))
                        .child("Select All"),
                )
                .child(
                    div()
                        .id("ed-sel-none")
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| cb_sn(v, false, cx)))
                        .child("None"),
                )
                .child(
                    div()
                        .id("ed-run-rec")
                        .px_2p5()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(if has_sel { p.text } else { p.text_tertiary })
                        .when(has_sel, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_rec(v, false, cx))))
                        .child(format!("Recycle Selected ({sel_count})")),
                )
                .child(
                    div()
                        .id("ed-run-perm")
                        .px_2p5()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if has_sel { rgb(0xd64e48).into() } else { p.divider })
                        .text_xs()
                        .text_color(if has_sel { rgb(0xd64e48).into() } else { p.text_tertiary })
                        .when(has_sel, |d| d.cursor_pointer().hover(|s| s.bg(rgba(0xd64e4822))).on_click(cx.listener(move |v, _, _, cx| cb_perm(v, true, cx))))
                        .child(format!("Delete Permanently ({sel_count})")),
                )
                .child(div().flex_1().min_w_0().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(state.status.clone()))
                .child({
                    let root_csv = state
                        .settings
                        .scan_folders
                        .first()
                        .map(PathBuf::from)
                        .or_else(|| state.result.as_ref().and_then(|r| r.empty_dirs.first()).and_then(|d| std::path::Path::new(&d.path).parent().map(|p| p.to_path_buf())));
                    let csv_rows: Vec<String> = state
                        .result
                        .as_ref()
                        .map(|r| r.empty_dirs.iter().map(|f| format!("\"{}\"", f.path.replace('"', "\"\""))).collect())
                        .unwrap_or_default();
                    div()
                        .id("ed-exp-csv")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |_, _, _, _| {
                            let mut out = String::from("EmptyFolderPath\n");
                            for r in &csv_rows {
                                out.push_str(r);
                                out.push('\n');
                            }
                            if let Some(dir) = &root_csv {
                                let _ = std::fs::write(dir.join("empty_folders.csv"), out);
                            }
                        }))
                        .child("Export CSV")
                })
                .child(
                    div()
                        .id("ed-vm-list")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .when(state.view_mode == EmptyViewMode::List, |d| d.bg(p.selection).text_color(p.text))
                        .when(state.view_mode != EmptyViewMode::List, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                        .on_click(cx.listener(move |v, _, _, cx| cb_vl(v, EmptyViewMode::List, cx)))
                        .child("List"),
                )
                .child(
                    div()
                        .id("ed-vm-tree")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .when(state.view_mode == EmptyViewMode::Tree, |d| d.bg(p.selection).text_color(p.text))
                        .when(state.view_mode != EmptyViewMode::Tree, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                        .on_click(cx.listener(move |v, _, _, cx| cb_vt(v, EmptyViewMode::Tree, cx)))
                        .child("Tree"),
                );

            let mut list = v_flex()
                .id("ed-list")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_2()
                .gap_0p5();

            let checkbox = |checked: bool| {
                div()
                    .size(px(14.))
                    .flex_shrink_0()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓"))
            };

            if let Some(res) = &state.result {
                if res.empty_dirs.is_empty() {
                    list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No empty directories found."));
                } else {
                    match state.view_mode {
                        EmptyViewMode::List => {
                            for (i, entry) in res.empty_dirs.iter().take(600).enumerate() {
                                let checked = state.selected.contains(&i);
                                let cb_t = on_toggle_sel.clone();
                                let row_path = PathBuf::from(&entry.path);
                                let row_path_cp = entry.path.clone();
                                list = list.child(
                                    h_flex()
                                        .id(("ed-row", i))
                                        .h(theme::ROW_H)
                                        .flex_shrink_0()
                                        .overflow_hidden()
                                        .px_2()
                                        .gap_2()
                                        .items_center()
                                        .rounded(theme::RADIUS_SM)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.hover))
                                        .on_click(cx.listener(move |v, _, _, cx| cb_t(v, i, cx)))
                                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                            use gpui_kit::assets::IconName as L;
                                            let p_open = row_path.clone();
                                            let p_cp = row_path_cp.clone();
                                            let p_del = row_path.clone();
                                            let items = vec![
                                                Item::action("Open in New Tab", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |window, cx| {
                                                    let _ = crate::workspace::open_path_in_tab(p_open.clone(), window, cx);
                                                }),
                                                Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                                }),
                                                Item::Separator,
                                                Item::action("Move to Recycle Bin", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                                    crate::status_center::delete(cx, vec![p_del.clone()], false);
                                                }),
                                            ];
                                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                        }))
                                        .child(checkbox(checked))
                                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_sm().text_color(p.text).child(entry.path.clone()))
                                        .child(div().w(px(160.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(entry.reason.clone())),
                                );
                            }
                        }
                        EmptyViewMode::Tree => {
                            for (ri, row) in build_tree_rows(&res.empty_dirs).into_iter().take(800).enumerate() {
                                if let Some(idx) = row.entry_idx {
                                    let checked = state.selected.contains(&idx);
                                    let cb_t = on_toggle_sel.clone();
                                    list = list.child(
                                        h_flex()
                                            .id(("ed-tr", ri))
                                            .h(theme::ROW_H)
                                            .flex_shrink_0()
                                            .overflow_hidden()
                                            .pl(px(12. + row.depth as f32 * 22.))
                                            .pr_2()
                                            .gap_2()
                                            .items_center()
                                            .rounded(theme::RADIUS_SM)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(p.hover))
                                            .on_click(cx.listener(move |v, _, _, cx| cb_t(v, idx, cx)))
                                            .child(checkbox(checked))
                                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_sm().text_color(p.text).child(row.label))
                                            .child(div().w(px(160.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(row.reason)),
                                    );
                                } else {
                                    list = list.child(
                                        h_flex()
                                            .id(("ed-th", ri))
                                            .px_2()
                                            .py_1()
                                            .gap_2()
                                            .items_center()
                                            .rounded(theme::RADIUS_SM)
                                            .bg(p.pressed)
                                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(row.label))
                                            .child(div().text_xs().text_color(p.text_tertiary).child(row.reason)),
                                    );
                                }
                            }
                        }
                    }
                }
            } else {
                list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child("Click Scan Now or Start Scan from the Scan List tab."));
            }

            v_flex().size_full().overflow_hidden().child(bar).child(list).into_any_element()
        }
    };

    v_flex().size_full().overflow_hidden().child(sub_bar).child(div().flex_1().min_h_0().w_full().overflow_hidden().child(body)).into_any_element()
}
