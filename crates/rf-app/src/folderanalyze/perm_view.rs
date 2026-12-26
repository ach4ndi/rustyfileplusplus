//! Permissions Reporter tab (`ToolKind::PermissionsReporter`) modeled after
//! Permissions Reporter Enterprise:
//! - Folder Tree | Folder Permissions | File Permissions | File Owners | Share Permissions | Dir List
//! - Color-coded Basic Permissions badges, pagination, CSV export, and background Win32 ACL scan.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rf_ui::input::{Input, InputState};
use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use rf_ui::{h_flex, v_flex};
use rf_ui::FluentBuilder as _;
use gpui::*;
use rf_core::folderanalyze::perm_config::PermReporterConfig;
use rf_core::format;
use rf_win::folderanalyze::permissions as win_perm;

use crate::theme::{self, Palette};

thread_local! {
    static NEXT_DIRS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

pub fn set_next_dirs(dirs: Vec<PathBuf>) {
    NEXT_DIRS.with(|c| *c.borrow_mut() = dirs);
}

pub fn take_next_dirs() -> Vec<PathBuf> {
    NEXT_DIRS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PermTab {
    #[default]
    FolderTree,
    FolderPerms,
    FilePerms,
    FileOwners,
    Shares,
    DirList,
}

const PAGE_SIZE: usize = 100;

pub struct PermReporterState {
    pub dirs: Vec<PathBuf>,
    pub active_tab: PermTab,
    pub selected_node: usize,
    pub expanded: HashSet<usize>,
    pub data: win_perm::PermScanData,
    pub running: bool,
    pub started_at: Option<Instant>,
    pub filter_text: String,
    pub filter_input: Option<Entity<InputState>>,
    pub page: usize,
    pub notice: Option<String>,
    config_dir: Option<PathBuf>,
    cancel_flag: Arc<AtomicBool>,
    shared: Arc<Mutex<win_perm::PermScanData>>,
}

impl PermReporterState {
    pub fn new(target: PathBuf, dirs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let initial_dirs = if dirs.is_empty() { vec![target] } else { dirs };
        let cfg = config_dir.as_deref().map(PermReporterConfig::load).unwrap_or_default();
        let mut this = Self {
            dirs: initial_dirs,
            active_tab: PermTab::FolderTree,
            selected_node: 0,
            expanded: [0usize].into_iter().collect(),
            data: win_perm::PermScanData::default(),
            running: false,
            started_at: None,
            filter_text: String::new(),
            filter_input: None,
            page: 0,
            notice: None,
            config_dir,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(win_perm::PermScanData::default())),
        };
        if cfg.auto_start_on_open && !this.dirs.is_empty() {
            this.start();
        }
        this
    }

    pub fn start(&mut self) {
        self.cancel();
        if self.dirs.is_empty() {
            self.notice = Some("Add at least one folder to Dir List first.".into());
            return;
        }
        let cfg = self.config_dir.as_deref().map(PermReporterConfig::load).unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(win_perm::PermScanData::default()));
        self.cancel_flag = cancel.clone();
        self.shared = shared.clone();
        self.data = win_perm::PermScanData::default();
        self.selected_node = 0;
        self.expanded = [0usize].into_iter().collect();
        self.page = 0;
        self.notice = None;
        self.running = true;
        self.started_at = Some(Instant::now());
        let roots = self.dirs.clone();

        std::thread::spawn(move || {
            win_perm::run_scan(roots, cfg, cancel, shared);
        });
    }

    pub fn cancel(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.running = false;
    }

    pub fn poll(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if let Ok(s) = self.shared.lock() {
            self.data = s.clone();
            if s.progress.finished {
                self.running = false;
                if s.progress.cancelled {
                    self.notice = Some("Scan cancelled.".into());
                }
                return false;
            }
        }
        true
    }

    pub fn export_csv(&mut self) {
        let Some(base) = self.dirs.first() else { return };
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let out_path = base.join(format!("permissions_report_{ts}.csv"));
        let mut csv = String::from("Path,Account Type,Account,Type,Inherited,SID,Owner,Basic Permissions,Scope,Advanced Permissions\n");
        for r in &self.data.folder_rows {
            csv.push_str(&format!(
                "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\"\n",
                r.path.replace('"', "\"\""),
                r.ace.account_type,
                r.ace.account.replace('"', "\"\""),
                r.ace.ace_type,
                if r.ace.inherited { "Yes" } else { "No" },
                r.ace.sid,
                r.owner.replace('"', "\"\""),
                r.ace.basic_perms,
                r.ace.scope,
                r.ace.advanced_perms.replace('"', "\"\""),
            ));
        }
        match std::fs::write(&out_path, csv) {
            Ok(_) => self.notice = Some(format!("Exported {} rows to {}", self.data.folder_rows.len(), out_path.display())),
            Err(e) => self.notice = Some(format!("Export failed: {e}")),
        }
    }
}

fn perm_badge_colors(basic: &str) -> (u32, u32) {
    match basic {
        "Full control" => (0xe06c58, 0x1a0b09),
        "Modify" => (0xd9822b, 0x1a1005),
        "Read and execute, Write" | "Read and execute" | "Read" | "Write" => (0xdcb22a, 0x191404),
        _ => (0x3898ec, 0x071522),
    }
}

fn collect_visible_tree(nodes: &[win_perm::FolderNode], expanded: &HashSet<usize>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    fn dfs(nodes: &[win_perm::FolderNode], expanded: &HashSet<usize>, idx: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
        out.push((idx, depth));
        if expanded.contains(&idx) {
            if let Some(n) = nodes.get(idx) {
                for &ch in &n.children {
                    dfs(nodes, expanded, ch, depth + 1, out);
                }
            }
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        if n.parent.is_none() {
            dfs(nodes, expanded, i, 0, &mut out);
        }
    }
    out
}

pub fn render_perm_reporter<V: 'static>(
    state: &PermReporterState,
    p: &Palette,
    cx: &mut Context<V>,
    on_tab: impl Fn(&mut V, PermTab, &mut Context<V>) + 'static + Clone,
    on_start: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_dir: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_remove_dir: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_clear_dirs: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_select_node: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_toggle_expand: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_page: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let btn = |id: &'static str, label: &'static str, primary: bool| {
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if primary { p.accent } else { p.divider })
            .bg(if primary { p.accent } else { p.pressed })
            .text_xs()
            .text_color(if primary { rgb(0x0b120e).into() } else { p.text })
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(label)
    };

    let tab_btn = |id: usize, label: String, tab: PermTab, cx: &mut Context<V>| {
        let on = state.active_tab == tab;
        let cb = on_tab.clone();
        div()
            .id(("pr-tab", id))
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, tab, cx)))
            .child(label)
    };

    let cb_start = on_start.clone();
    let cb_cancel = on_cancel.clone();
    let cb_add = on_add_dir.clone();
    let cb_exp = on_export.clone();
    let elapsed = state.started_at.map(|t| format!("{}s", t.elapsed().as_secs())).unwrap_or_default();

    let action_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .when(!state.running, |d| {
            d.child(btn("pr-run", "Run / Rescan", true).on_click(cx.listener(move |v, _, _, cx| cb_start(v, cx))))
        })
        .when(state.running, |d| {
            d.child(btn("pr-cancel", "Cancel", false).on_click(cx.listener(move |v, _, _, cx| cb_cancel(v, cx))))
        })
        .child(btn("pr-add", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_add(v, cx))))
        .child(btn("pr-exp", "Export CSV", false).on_click(cx.listener(move |v, _, _, cx| cb_exp(v, cx))))
        .when_some(state.filter_input.clone(), |d, inp| {
            d.child(div().w(px(220.)).child(crate::text_menu::input(&inp)))
        })
        .child(div().flex_1())
        .child(
            div().text_xs().text_color(p.text_secondary).child(format!(
                "Scanned: {} folders / {} files · Events: {} {}",
                state.data.progress.folders_scanned,
                state.data.progress.files_scanned,
                state.data.progress.events_count,
                elapsed,
            )),
        );

    let tab_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .flex_wrap()
        .border_b_1()
        .border_color(p.divider)
        .child(tab_btn(0, format!("Folder Tree [{}]", state.data.nodes.len()), PermTab::FolderTree, cx))
        .child(tab_btn(1, format!("Folder Permissions [{}]", state.data.folder_rows.len()), PermTab::FolderPerms, cx))
        .child(tab_btn(2, format!("File Permissions [{}]", state.data.file_rows.len()), PermTab::FilePerms, cx))
        .child(tab_btn(3, format!("File Owners [{}]", state.data.owners.len()), PermTab::FileOwners, cx))
        .child(tab_btn(4, format!("Share Permissions [{}]", state.data.shares.len()), PermTab::Shares, cx))
        .child(tab_btn(5, format!("Dir List [{}]", state.dirs.len()), PermTab::DirList, cx));

    let body: AnyElement = match state.active_tab {
        PermTab::FolderTree => {
            let visible = collect_visible_tree(&state.data.nodes, &state.expanded);
            let pr_tree_scroll = ScrollHandle::new();
            let mut tree_el = v_flex().id("pr-tree").track_scroll(&pr_tree_scroll).size_full().overflow_hidden().overflow_y_scroll().p_2().gap_0p5();
            if visible.is_empty() {
                tree_el = tree_el.child(div().p_2().text_xs().text_color(p.text_tertiary).child(if state.running { "Scanning folders…" } else { "No folder data yet. Click Run / Rescan." }));
            } else {
                for (i, (nidx, depth)) in visible.into_iter().take(400).enumerate() {
                    let node = &state.data.nodes[nidx];
                    let sel = state.selected_node == nidx;
                    let is_exp = state.expanded.contains(&nidx);
                    let has_ch = !node.children.is_empty();
                    let cb_sel = on_select_node.clone();
                    let cb_tog = on_toggle_expand.clone();
                    tree_el = tree_el.child(
                        h_flex()
                            .id(("pr-tn", i))
                            .pl(px((depth as f32) * 14.0))
                            .pr_2()
                            .py_0p5()
                            .gap_1()
                            .rounded(theme::RADIUS_SM)
                            .cursor_pointer()
                            .when(sel, |d| d.bg(p.selection))
                            .hover(|s| s.bg(p.hover))
                            .on_click(cx.listener(move |v, _, _, cx| cb_sel(v, nidx, cx)))
                            .child(
                                div()
                                    .id(("pr-tg", i))
                                    .w(px(14.))
                                    .text_xs()
                                    .text_color(p.text_tertiary)
                                    .when(has_ch, |d| d.on_click(cx.listener(move |v, _, _, cx| { cb_tog(v, nidx, cx); cx.stop_propagation(); })))
                                    .child(if !has_ch { " " } else if is_exp { "▾" } else { "▸" }),
                            )
                            .child(div().text_xs().text_color(if node.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child("●"))
                            .child(div().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(node.name.clone())),
                    );
                }
            }

            let left_pane = v_flex()
                .w(px(280.))
                .flex_shrink_0()
                .h_full()
                .border_r_1()
                .border_color(p.divider)
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(tree_el).child(rf_ui::scrollbar::Scrollbar::vertical("pr-tree-scroll", &pr_tree_scroll, ScrollbarMode::Always)))
                .child(
                    v_flex()
                        .flex_shrink_0()
                        .p_2()
                        .gap_1()
                        .border_t_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Icon Key"))
                        .child(h_flex().gap_3().child(div().text_xs().text_color(rgb(0x22c55e)).child("● Inherited")).child(div().text_xs().text_color(rgb(0xe06c58)).child("● Non-Inherited"))),
                );

            let right_pane: AnyElement = if let Some(node) = state.data.nodes.get(state.selected_node) {
                let mut ace_rows = v_flex().gap_0p5();
                for (i, a) in node.aces.iter().enumerate() {
                    let (bg_hex, fg_hex) = perm_badge_colors(a.basic_perms);
                    ace_rows = ace_rows.child(
                        h_flex()
                            .id(("pr-da", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(p.divider)
                            .child(div().w(px(52.)).text_xs().text_color(if a.ace_type == "Allow" { rgb(0x22c55e) } else { rgb(0xef4444) }).child(a.ace_type))
                            .child(div().w(px(62.)).text_xs().text_color(if a.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child(if a.inherited { "Yes" } else { "No" }))
                            .child(div().w(px(210.)).text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(a.account.clone()))
                            .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(rgb(bg_hex)).text_xs().text_color(rgb(fg_hex)).font_weight(FontWeight::MEDIUM).child(a.basic_perms))
                            .child(div().flex_1().text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(a.scope)),
                    );
                }

                let mut sub_rows = v_flex().gap_0p5();
                for (i, &cidx) in node.children.iter().take(200).enumerate() {
                    let ch = &state.data.nodes[cidx];
                    let cb_sel = on_select_node.clone();
                    sub_rows = sub_rows.child(
                        h_flex()
                            .id(("pr-sb", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .border_b_1()
                            .border_color(p.divider)
                            .on_click(cx.listener(move |v, _, _, cx| cb_sel(v, cidx, cx)))
                            .child(div().w(px(220.)).text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(ch.name.clone()))
                            .child(div().w(px(180.)).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(ch.owner.clone()))
                            .child(div().w(px(62.)).text_xs().text_color(if ch.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child(if ch.inherited { "Yes" } else { "No" }))
                            .child(div().w(px(80.)).text_xs().text_color(p.text_tertiary).child(format!("{}", ch.immediate_subfolders)))
                            .child(div().w(px(80.)).text_xs().text_color(p.text_tertiary).child(format!("{}", ch.total_subfolders))),
                    );
                }

                let pr_det_scroll = ScrollHandle::new();
                let det = v_flex()
                    .id("pr-detail")
                    .track_scroll(&pr_det_scroll)
                    .size_full()
                    .overflow_hidden()
                    .overflow_y_scroll()
                    .p_3()
                    .gap_3()
                    .child(
                        v_flex()
                            .p_3()
                            .gap_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child("General"))
                            .child(div().text_xs().text_color(p.text).child(format!("PATH: {}", node.path.display())))
                            .child(div().text_xs().text_color(p.text_secondary).child(format!("OWNER: {}", node.owner)))
                            .child(div().text_xs().text_color(p.text_secondary).child(format!("MODIFIED: {}", node.modified)))
                            .child(div().text_xs().text_color(p.text_secondary).child(format!("SUBFOLDERS: {} immediate / {} total ({} non-inheriting)", node.immediate_subfolders, node.total_subfolders, node.non_inheriting_subfolders)))
                            .child(div().text_xs().text_color(if node.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child(format!("INHERITED: {}", if node.inherited { "Yes" } else { "No" }))),
                    )
                    .child(
                        v_flex()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .child(div().px_2().py_1().bg(p.pressed).border_b_1().border_color(p.divider).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child("Permissions"))
                            .child(ace_rows),
                    )
                    .child(
                        v_flex()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .child(div().px_2().py_1().bg(p.pressed).border_b_1().border_color(p.divider).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(format!("Subfolders ({} immediate / {} total)", node.immediate_subfolders, node.total_subfolders)))
                            .child(sub_rows),
                    );
                div().relative().flex_1().min_w_0().h_full().overflow_hidden().child(det).child(rf_ui::scrollbar::Scrollbar::vertical("pr-detail-scroll", &pr_det_scroll, ScrollbarMode::Always)).into_any_element()
            } else {
                div().flex_1().p_6().text_sm().text_color(p.text_tertiary).child("Select a folder in the tree to inspect its permissions.").into_any_element()
            };

            h_flex().flex_1().min_h_0().w_full().overflow_hidden().child(left_pane).child(right_pane).into_any_element()
        }
        PermTab::FolderPerms => {
            let needle = state.filter_text.trim().to_ascii_lowercase();
            let filtered: Vec<&win_perm::FolderPermRow> = if needle.is_empty() {
                state.data.folder_rows.iter().collect()
            } else {
                state.data.folder_rows.iter().filter(|r| {
                    r.path.to_ascii_lowercase().contains(&needle)
                        || r.ace.account.to_ascii_lowercase().contains(&needle)
                        || r.owner.to_ascii_lowercase().contains(&needle)
                        || r.ace.basic_perms.to_ascii_lowercase().contains(&needle)
                }).collect()
            };
            let total_pages = (filtered.len() + PAGE_SIZE - 1).max(1) / PAGE_SIZE;
            let page = state.page.min(total_pages.saturating_sub(1));
            let slice = &filtered[(page * PAGE_SIZE)..filtered.len().min((page + 1) * PAGE_SIZE)];

            let pr_fp_scroll = ScrollHandle::new();
            let mut list = v_flex().id("pr-fp-rows").track_scroll(&pr_fp_scroll).size_full().overflow_hidden().overflow_y_scroll();
            for (i, r) in slice.iter().enumerate() {
                let (bg_hex, fg_hex) = perm_badge_colors(r.ace.basic_perms);
                let rp = r.path.clone();
                let row_own = r.owner.clone();
                let row_acct = r.ace.account.clone();
                list = list.child(
                    h_flex()
                        .id(("pr-fp", i))
                        .px_3()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .hover(|s| s.bg(p.hover))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use rf_ui::IconName as L;
                            let p_tab = PathBuf::from(&rp);
                            let p_cp = rp.clone();
                            let p_ow = row_own.clone();
                            let p_ac = row_acct.clone();
                            let items = vec![
                                Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                    crate::workspace::open_path_select_in_tab(p_tab.clone(), window, cx);
                                }),
                                Item::Separator,
                                Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                }),
                                Item::action("Copy Account", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_ac.clone()));
                                }),
                                Item::action("Copy Owner", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_ow.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(div().w(px(240.)).flex_shrink_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(r.path.clone()))
                        .child(div().w(px(72.)).flex_shrink_0().text_xs().text_color(p.text_secondary).child(r.ace.account_type))
                        .child(div().w(px(190.)).flex_shrink_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(r.ace.account.clone()))
                        .child(div().w(px(48.)).flex_shrink_0().text_xs().text_color(if r.ace.ace_type == "Allow" { rgb(0x22c55e) } else { rgb(0xef4444) }).child(r.ace.ace_type))
                        .child(div().w(px(58.)).flex_shrink_0().text_xs().text_color(if r.ace.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child(if r.ace.inherited { "Yes" } else { "No" }))
                        .child(div().w(px(160.)).flex_shrink_0().text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(r.owner.clone()))
                        .child(div().w(px(140.)).flex_shrink_0().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(rgb(bg_hex)).text_xs().text_color(rgb(fg_hex)).child(r.ace.basic_perms))
                        .child(div().w(px(200.)).flex_shrink_0().text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(r.ace.scope))
                        .child(div().flex_1().min_w(px(220.)).text_xs().text_color(p.text_tertiary).overflow_hidden().whitespace_nowrap().child(r.ace.advanced_perms.clone())),
                );
            }
            let cb_prev = on_page.clone();
            let cb_next = on_page.clone();
            v_flex()
                .flex_1()
                .min_h_0()
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(div().id("pr-fp-wrap").size_full().overflow_hidden().overflow_x_scroll().child(v_flex().h_full().min_w_full().child(list))).child(rf_ui::scrollbar::Scrollbar::vertical("pr-fp-scroll", &pr_fp_scroll, ScrollbarMode::Always)))
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_3()
                        .py_1()
                        .gap_2()
                        .border_t_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(btn("pr-pg-p", "Prev", false).when(page > 0, |d| d.on_click(cx.listener(move |v, _, _, cx| cb_prev(v, page - 1, cx)))))
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("Page {} of {} ({} rows)", page + 1, total_pages.max(1), filtered.len())))
                        .child(btn("pr-pg-n", "Next", false).when(page + 1 < total_pages, |d| d.on_click(cx.listener(move |v, _, _, cx| cb_next(v, page + 1, cx))))),
                )
                .into_any_element()
        }
        PermTab::FilePerms => {
            let pr_flp_scroll = ScrollHandle::new();
            let mut list = v_flex().id("pr-flp").track_scroll(&pr_flp_scroll).size_full().overflow_hidden().overflow_y_scroll();
            if state.data.file_rows.is_empty() {
                list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child("No files with non-inherited or differing permissions found."));
            } else {
                for (i, r) in state.data.file_rows.iter().take(500).enumerate() {
                    list = list.child(
                        h_flex()
                            .id(("pr-fr", i))
                            .px_3()
                            .py_1()
                            .gap_2()
                            .border_b_1()
                            .border_color(p.divider)
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(r.path.clone()))
                            .child(div().w(px(62.)).text_xs().text_color(if r.inherited { rgb(0x22c55e) } else { rgb(0xe06c58) }).child(if r.inherited { "Yes" } else { "No" }))
                            .child(div().w(px(190.)).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(r.owner.clone()))
                            .child(div().w(px(260.)).text_xs().text_color(p.text_tertiary).overflow_hidden().whitespace_nowrap().child(r.reason.clone())),
                    );
                }
            }
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(rf_ui::scrollbar::Scrollbar::vertical("pr-flp-scroll", &pr_flp_scroll, ScrollbarMode::Always)).into_any_element()
        }
        PermTab::FileOwners => {
            let total_bytes: u64 = state.data.owners.iter().map(|o| o.bytes).sum::<u64>().max(1);
            let pr_own_scroll = ScrollHandle::new();
            let mut list = v_flex().id("pr-own").track_scroll(&pr_own_scroll).size_full().overflow_hidden().overflow_y_scroll().p_2().gap_1();
            if state.data.owners.is_empty() {
                list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No file owner data yet."));
            } else {
                for (i, o) in state.data.owners.iter().enumerate() {
                    let frac = (o.bytes as f32 / total_bytes as f32).clamp(0.0, 1.0);
                    list = list.child(
                        h_flex()
                            .id(("pr-ow", i))
                            .px_3()
                            .py_1p5()
                            .gap_3()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(div().w(px(260.)).text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().whitespace_nowrap().child(o.name.clone()))
                            .child(div().w(px(110.)).text_xs().text_color(p.text_secondary).child(format::size(o.bytes)))
                            .child(div().w(px(90.)).text_xs().text_color(p.text_tertiary).child(format!("{} files", o.count)))
                            .child(div().flex_1().h(px(6.)).rounded_full().bg(p.divider).overflow_hidden().child(div().h_full().w(relative(frac)).bg(p.accent))),
                    );
                }
            }
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(rf_ui::scrollbar::Scrollbar::vertical("pr-own-scroll", &pr_own_scroll, ScrollbarMode::Always)).into_any_element()
        }
        PermTab::Shares => {
            let pr_sh_scroll = ScrollHandle::new();
            let mut list = v_flex().id("pr-sh").track_scroll(&pr_sh_scroll).size_full().overflow_hidden().overflow_y_scroll();
            if state.data.shares.is_empty() {
                list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child("No local SMB shares reported."));
            } else {
                for (i, sh) in state.data.shares.iter().enumerate() {
                    list = list.child(
                        h_flex()
                            .id(("pr-sr", i))
                            .px_3()
                            .py_1()
                            .gap_2()
                            .border_b_1()
                            .border_color(p.divider)
                            .child(div().w(px(150.)).text_xs().text_color(p.text).child(sh.computer.clone()))
                            .child(div().w(px(150.)).text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(sh.share_name.clone()))
                            .child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child(sh.share_type))
                            .child(div().flex_1().text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(sh.path.clone()))
                            .child(div().w(px(200.)).text_xs().text_color(p.text_tertiary).overflow_hidden().whitespace_nowrap().child(sh.remark.clone())),
                    );
                }
            }
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(rf_ui::scrollbar::Scrollbar::vertical("pr-sh-scroll", &pr_sh_scroll, ScrollbarMode::Always)).into_any_element()
        }
        PermTab::DirList => {
            let cb_add = on_add_dir.clone();
            let cb_cl = on_clear_dirs.clone();
            let cb_go = on_start.clone();
            let pr_dl_scroll = ScrollHandle::new();
            let mut list = v_flex().id("pr-dl").track_scroll(&pr_dl_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            for (i, d) in state.dirs.iter().enumerate() {
                let cb_rm = on_remove_dir.clone();
                list = list.child(
                    h_flex()
                        .id(("pr-di", i))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(d.to_string_lossy().into_owned()))
                        .child(div().id(("pr-rm", i)).px_1p5().text_xs().text_color(p.text_tertiary).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_rm(v, i, cx))).child("×")),
                );
            }
            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_3()
                        .py_1p5()
                        .gap_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(btn("pr-dl-a", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_add(v, cx))))
                        .child(btn("pr-dl-c", "Clear", false).on_click(cx.listener(move |v, _, _, cx| cb_cl(v, cx))))
                        .child(btn("pr-dl-g", "Scan All", true).on_click(cx.listener(move |v, _, _, cx| cb_go(v, cx)))),
                )
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(rf_ui::scrollbar::Scrollbar::vertical("pr-dl-scroll", &pr_dl_scroll, ScrollbarMode::Always)))
                .into_any_element()
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(action_bar)
        .child(tab_bar)
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
