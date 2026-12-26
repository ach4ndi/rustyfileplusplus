//! Disk usage page (Location::DiskUsage): where the space under a folder or drive goes.
//! The walk is [`rf_win::diskusage`] (below-normal priority, closing the tab stops it); this
//! file draws the result: the current folder's children as a list, biggest first, and as a
//! squarified treemap (folders show their own children inside them, one level deep). A second tab finds duplicate files under the
//! folder shown (`disk_dupes`, issue 1378).

use std::path::PathBuf;
use std::sync::Arc;

use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_core::classify::{Classifier, Safety};
use rf_core::format;
use rf_core::treemap::{Rect, squarify};
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::diskusage::{DiskScan, DiskTree, Metric};

use crate::fluent_menu::{self, Item, Menu, MenuIcon};
use crate::icons;
use crate::t;
use crate::theme::{self, Palette};

/// Drag payload of the divider between the list and the map.
#[derive(Clone)]
struct ListResize;
struct ListGhost;
impl Render for ListGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The least the list and the map keep.
const LIST_MIN_W: f32 = 300.;
const MAP_MIN_W: f32 = 200.;

/// Rows in the list (the biggest ones; the treemap shows the rest by area).
const LIST_MAX: usize = 400;
/// Rectangles smaller than this (either side) are not drawn.
const MIN_RECT: f32 = 3.;
/// Height of a folder's name strip inside the treemap.
const HEAD_H: f32 = 17.;
/// A folder rectangle shows its children when it is at least this big.
const NEST_MIN: (f32, f32) = (70., 46.);

thread_local! {
    static NEXT_TAB: std::cell::Cell<Option<Tab>> = const { std::cell::Cell::new(None) };
}

/// Request that the next `DiskUsageView::new` opens directly on `tab`.
pub fn set_next_tab(tab: Tab) {
    NEXT_TAB.with(|c| c.set(Some(tab)));
}

/// No-op kept for callers; each standalone tool now has its own `Location::Tool(ToolKind, PathBuf)`.
pub fn set_tab_label(_root: &std::path::Path, _tab: Tab) {}

/// Tab and breadcrumb title for Disk Usage tabs.
pub fn title(root: &std::path::Path) -> String {
    format!("{} — {}", t!("Disk kullanımı"), rf_core::history::display_name(root))
}

/// Tab icon for Disk Usage tabs.
pub fn tab_icon(_root: &std::path::Path) -> L {
    L::ChartPie
}

pub enum DiskEvent {
    /// Open this path's folder in a normal view with the item selected.
    ShowInFolder(PathBuf),
    /// Open this folder in a new tab, and leave this tab on the analysis (issue 35: "investigating a large subfolder ruins your
    /// current analysis progress because you lose the broader disk usage view and have to trigger a rescan all over again").
    OpenInNewTab(PathBuf),
    /// Open a dedicated tool tab (e.g. Duplicates, Permissions Reporter) in a new tab.
    OpenTool(rf_core::ToolKind, PathBuf),
    /// Delete this item, asked about as in a folder (issue 2985).
    Delete(Vec<PathBuf>),
}

impl EventEmitter<DiskEvent> for DiskUsageView {}

/// The page's tabs: Details, Bar Graph, Pie Graph, Folder Map, Report, Save Space, Excluded, and Duplicates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Usage,
    BarGraph,
    PieGraph,
    FolderMap,
    Report,
    SaveSpace,
    Excluded,
    Duplicates,
}

// `NEXT_TAB` and `set_next_tab` are defined alongside `TAB_TITLES` above.

use crate::folderanalyze::reporter::{BuiltReport, ReportKind, ReportSortCol};

/// One drawn rectangle of the treemap.
struct Cell {
    id: u32,
    rect: Rect,
    /// A folder's name strip (its children are separate cells inside it).
    head: bool,
    nested: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum UsageViewMode {
    #[default]
    Both,
    List,
    Map,
    Tree,
}

impl UsageViewMode {
    const ALL: [Self; 4] = [Self::Both, Self::List, Self::Map, Self::Tree];
    fn label(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::List => "List",
            Self::Map => "Map",
            Self::Tree => "Tree",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PieStyle {
    #[default]
    Sunburst,
    ClassicPie,
}

pub struct DiskUsageView {
    root: PathBuf,
    scan: Option<DiskScan>,
    /// (entries, bytes) while walking.
    progress: (u64, u64),
    /// (shared: the Duplicates tab's search reads it on its own thread)
    tree: Option<Arc<DiskTree>>,
    tab: Tab,
    usage_view: UsageViewMode,
    tree_expanded: std::collections::HashSet<u32>,
    sunburst_depth: usize,
    pie_style: PieStyle,
    sunburst_hover: Option<u32>,
    sunburst_anim_start: Option<std::time::Instant>,
    sunburst_geom: std::rc::Rc<std::cell::Cell<(f32, f32, f32, f32)>>,
    basket: Vec<u32>,
    basket_status: Option<String>,
    list_scroll: ScrollHandle,
    tree_scroll: ScrollHandle,
    bars_scroll: ScrollHandle,
    save_scroll: ScrollHandle,
    excl_scroll: ScrollHandle,
    legend_scroll: ScrollHandle,
    excluded: Vec<PathBuf>,
    dupes: Option<Entity<crate::disk_dupes::DupesView>>,
    _dupes_sub: Option<Subscription>,
    cur: u32,
    metric: Metric,
    safety_filter: Option<Safety>,
    report_kind: ReportKind,
    report_sort_col: ReportSortCol,
    report_sort_desc: bool,
    report_row_limit: usize,
    report_filter: String,
    report_filter_input: Option<Entity<rf_ui::input::InputState>>,
    _rep_flt_sub: Option<Subscription>,
    report_cache: Option<((u32, ReportKind, Metric, usize, usize), BuiltReport)>,
    report_export_status: Option<String>,
    snapshot_diff: Option<(String, Vec<crate::folderanalyze::reporter::ReportRow>)>,
    classifier: Arc<Classifier>,
    /// Children of `cur`, biggest first.
    kids: Vec<u32>,
    /// The picked items of the analysis, in the order they were picked (Del deletes them all).
    selected: Vec<u32>,
    /// The row a Shift+click stretches from.
    anchor: Option<u32>,
    hover: Option<u32>,
    /// The list's width while its divider is dragged.
    list_width: Option<f32>,
    /// Size of the treemap area, measured while drawing.
    area: Size<Pixels>,
    cells: Option<((u32, Metric, i32, i32), Vec<Cell>)>,
    started: std::time::Instant,
    /// The folders the mouse's Back button came up from, the last one first: its Forward button goes down them again (issue 1495).
    ahead: Vec<u32>,
    /// The folder that was shown when F5 started a new scan: shown again when the new tree arrives (issue 2172).
    reopen: Option<PathBuf>,
    _poll: Option<Task<()>>,
}

impl DiskUsageView {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        let cfg_dir = crate::settings::app_dir();
        let classifier = Arc::new(
            cfg_dir
                .as_deref()
                .map(Classifier::load_from_dir)
                .unwrap_or_else(Classifier::load_default),
        );
        let cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
        let start_usage_view = match cfg.default_usage_view {
            rf_core::folderanalyze::disk_usage_config::DefaultUsageView::Both => UsageViewMode::Both,
            rf_core::folderanalyze::disk_usage_config::DefaultUsageView::List => UsageViewMode::List,
            rf_core::folderanalyze::disk_usage_config::DefaultUsageView::Map => UsageViewMode::Map,
            rf_core::folderanalyze::disk_usage_config::DefaultUsageView::Tree => UsageViewMode::Tree,
        };
        let start_pie_style = match cfg.default_pie_style {
            rf_core::folderanalyze::disk_usage_config::DefaultPieStyle::Sunburst => PieStyle::Sunburst,
            rf_core::folderanalyze::disk_usage_config::DefaultPieStyle::ClassicPie => PieStyle::ClassicPie,
        };
        let start_metric = if cfg.default_on_disk { Metric::OnDisk } else { Metric::Logical };
        let start_tab = NEXT_TAB.with(|c| c.take()).unwrap_or(Tab::Usage);
        let mut this = Self {
            scan: Some(DiskScan::start_with(root.clone(), crate::admin_helper::fast_tree)),
            root,
            progress: (0, 0),
            tree: None,
            tab: start_tab,
            usage_view: start_usage_view,
            tree_expanded: std::collections::HashSet::new(),
            sunburst_depth: cfg.sunburst_depth,
            pie_style: start_pie_style,
            sunburst_hover: None,
            sunburst_anim_start: None,
            sunburst_geom: std::rc::Rc::new(std::cell::Cell::new((0.0, 0.0, 0.0, 0.0))),
            basket: Vec::new(),
            basket_status: None,
            list_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            bars_scroll: ScrollHandle::new(),
            save_scroll: ScrollHandle::new(),
            excl_scroll: ScrollHandle::new(),
            legend_scroll: ScrollHandle::new(),
            excluded: Self::load_excluded(),
            dupes: None,
            _dupes_sub: None,
            cur: 0,
            metric: start_metric,
            safety_filter: None,
            report_kind: ReportKind::LargestFiles,
            report_sort_col: ReportSortCol::Size,
            report_sort_desc: true,
            report_row_limit: 100,
            report_filter: String::new(),
            report_filter_input: None,
            _rep_flt_sub: None,
            report_cache: None,
            report_export_status: None,
            snapshot_diff: None,
            classifier,
            kids: Vec::new(),
            selected: Vec::new(),
            anchor: None,
            hover: None,
            list_width: None,
            area: size(px(600.), px(400.)),
            cells: None,
            started: std::time::Instant::now(),
            ahead: Vec::new(),
            reopen: None,
            _poll: None,
        };
        if start_tab == Tab::Duplicates {
            this.set_tab(Tab::Duplicates, cx);
        }
        this.poll(cx);
        this
    }

    /// F5 in the analysis: the folder is measured again (issue 2172: F5 did nothing here), and the folder on screen is shown again
    /// once the new tree is there. A scan still running is dropped, which stops it.
    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        self.reopen = self.tree.as_ref().map(|t| t.path(self.cur));
        self.scan = Some(DiskScan::start_with(self.root.clone(), crate::admin_helper::fast_tree));
        self.tree = None;
        self.progress = (0, 0);
        self.cur = 0;
        self.kids.clear();
        self.selected.clear();
        self.hover = None;
        self.cells = None;
        self.ahead.clear();
        self.started = std::time::Instant::now();
        self.poll(cx);
        cx.notify();
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Watches the walk: the counters 20 times a second (they are atomics: reading them costs nothing, and four updates a second
    /// looked stuck next to the copy cards, a Discord report), the finished tree when it arrives.
    fn poll(&mut self, cx: &mut Context<Self>) {
        self._poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                let Ok(done) = this.update(cx, |v, cx| {
                    let Some(scan) = &v.scan else { return true };
                    v.progress = scan.progress();
                    if let Some(t) = scan.take() {
                        // (after F5, the folder that was on screen, if it is still there)
                        v.cur = v.reopen.take().and_then(|p| t.find(&p)).unwrap_or(0);
                        v.tree = Some(Arc::new(t));
                        v.scan = None;
                        v.refresh_kids();
                        cx.notify();
                        return true;
                    }
                    cx.notify();
                    false
                }) else {
                    return;
                };
                if done {
                    return;
                }
            }
        }));
    }

    /// What the Duplicates tab searches: the tree, the folder shown, and its path.
    pub(crate) fn search_target(&self) -> Option<(Arc<DiskTree>, u32, PathBuf)> {
        let t = self.tree.as_ref()?;
        Some((t.clone(), self.cur, t.path(self.cur)))
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == Tab::Duplicates && self.dupes.is_none() {
            let me = cx.entity().downgrade();
            let view = cx.new(|_| crate::disk_dupes::DupesView::new(me));
            self._dupes_sub = Some(cx.subscribe(&view, |_, _, ev: &DiskEvent, cx| match ev {
                DiskEvent::ShowInFolder(p) => cx.emit(DiskEvent::ShowInFolder(p.clone())),
                DiskEvent::OpenInNewTab(p) => cx.emit(DiskEvent::OpenInNewTab(p.clone())),
                DiskEvent::OpenTool(k, p) => cx.emit(DiskEvent::OpenTool(*k, p.clone())),
                DiskEvent::Delete(p) => cx.emit(DiskEvent::Delete(p.clone())),
            }));
            self.dupes = Some(view);
        }
        self.tab = tab;
        cx.notify();
    }

    fn save_snapshot(&mut self) {
        let Some(t) = self.tree.as_ref() else { return };
        let Some(dir) = crate::settings::app_dir() else { return };
        let snap_dir = dir.join("snapshots");
        let _ = std::fs::create_dir_all(&snap_dir);
        let root_path = t.path(self.cur);
        let items: Vec<(String, u64, u64)> = t
            .sorted_children(self.cur, self.metric)
            .into_iter()
            .filter(|&id| !self.is_excluded(&t.path(id)))
            .map(|id| (t.name(id).to_string(), t.weight(id, self.metric), t.files(id) as u64))
            .collect();
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let out_path = snap_dir.join(format!("snapshot_{ts}.json"));
        let payload = serde_json::json!({
            "root": root_path.display().to_string(),
            "created_at": ts,
            "items": items,
        });
        if let Ok(j) = serde_json::to_string_pretty(&payload) {
            if std::fs::write(&out_path, j).is_ok() {
                self.report_export_status = Some(format!("Snapshot saved: {}", out_path.display()));
                return;
            }
        }
        self.report_export_status = Some("Failed to save snapshot.".into());
    }

    fn compare_snapshot_path(&mut self, path: &std::path::Path) {
        let Some(t) = self.tree.as_ref() else { return };
        let Ok(raw) = std::fs::read_to_string(path) else {
            self.report_export_status = Some("Could not read snapshot file.".into());
            return;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            self.report_export_status = Some("Invalid snapshot JSON.".into());
            return;
        };
        let mut old_map: std::collections::HashMap<String, (u64, u64)> = std::collections::HashMap::new();
        if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
            for item in arr {
                if let (Some(n), Some(sz), Some(fl)) = (
                    item.get(0).and_then(|x| x.as_str()),
                    item.get(1).and_then(|x| x.as_u64()),
                    item.get(2).and_then(|x| x.as_u64()),
                ) {
                    old_map.insert(n.to_string(), (sz, fl));
                }
            }
        }
        let mut cur_map: std::collections::HashMap<String, (u64, u64)> = std::collections::HashMap::new();
        for id in t.sorted_children(self.cur, self.metric) {
            if !self.is_excluded(&t.path(id)) {
                cur_map.insert(t.name(id).to_string(), (t.weight(id, self.metric), t.files(id) as u64));
            }
        }
        let mut diff_rows = Vec::new();
        for (name, (new_sz, new_fl)) in &cur_map {
            let (old_sz, old_fl) = old_map.get(name).copied().unwrap_or((0, 0));
            let delta_sz = *new_sz as i128 - old_sz as i128;
            let delta_fl = *new_fl as i128 - old_fl as i128;
            if delta_sz != 0 || delta_fl != 0 {
                let sign = if delta_sz >= 0 { "+" } else { "-" };
                let fsign = if delta_fl >= 0 { "+" } else { "-" };
                let badge = if old_sz == 0 { "New" } else if delta_sz > 0 { "Grew" } else { "Shrank" };
                diff_rows.push(crate::folderanalyze::reporter::ReportRow {
                    name: name.clone(),
                    safety: badge,
                    safety_color: Some(if delta_sz > 0 { rgb(0xe4ae30) } else { rgb(0x3eb258) }),
                    size: delta_sz.unsigned_abs() as u64,
                    allocated: *new_sz,
                    detail: format!("{sign}{} · {fsign}{} files (was {})", format::size(delta_sz.unsigned_abs() as u64), delta_fl.unsigned_abs(), format::size(old_sz)),
                });
            }
        }
        for (name, (old_sz, _)) in &old_map {
            if !cur_map.contains_key(name) {
                diff_rows.push(crate::folderanalyze::reporter::ReportRow {
                    name: name.clone(),
                    safety: "Removed",
                    safety_color: Some(rgb(0xd64e48)),
                    size: *old_sz,
                    allocated: 0,
                    detail: format!("-{} (removed since snapshot)", format::size(*old_sz)),
                });
            }
        }
        diff_rows.sort_by(|a, b| b.size.cmp(&a.size));
        let fname = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.snapshot_diff = Some((fname, diff_rows));
        self.report_export_status = Some("Snapshot comparison ready.".into());
    }

    fn load_excluded() -> Vec<PathBuf> {
        crate::settings::app_dir()
            .and_then(|d| std::fs::read_to_string(d.join("disk_usage_excluded.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_excluded(&self) {
        if let Some(dir) = crate::settings::app_dir() {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(j) = serde_json::to_string_pretty(&self.excluded) {
                let _ = std::fs::write(dir.join("disk_usage_excluded.json"), j);
            }
        }
    }

    fn is_excluded(&self, path: &std::path::Path) -> bool {
        if self.excluded.is_empty() {
            return false;
        }
        let low = path.to_string_lossy().to_lowercase();
        self.excluded.iter().any(|e| {
            let ex = e.to_string_lossy().to_lowercase();
            low == ex || (low.starts_with(&ex) && low.as_bytes().get(ex.len()).is_some_and(|b| *b == b'\\' || *b == b'/'))
        })
    }

    fn exclude_item(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(path) = self.tree.as_ref().map(|t| t.path(id)) else { return };
        if !self.is_excluded(&path) {
            self.excluded.push(path);
            self.save_excluded();
        }
        if self.selected.contains(&id) {
            self.selected.retain(|&x| x != id);
        }
        self.refresh_kids();
        cx.notify();
    }

    fn remove_excluded(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.excluded.len() {
            self.excluded.remove(idx);
            self.save_excluded();
            self.refresh_kids();
            cx.notify();
        }
    }

    fn clear_excluded(&mut self, cx: &mut Context<Self>) {
        if !self.excluded.is_empty() {
            self.excluded.clear();
            self.save_excluded();
            self.refresh_kids();
            cx.notify();
        }
    }

    fn refresh_kids(&mut self) {
        self.cells = None;
        let excl = self.excluded.clone();
        self.kids = self
            .tree
            .as_ref()
            .map(|t| {
                t.sorted_children(self.cur, self.metric)
                    .into_iter()
                    .filter(|&id| {
                        if excl.is_empty() {
                            return true;
                        }
                        let low = t.path(id).to_string_lossy().to_lowercase();
                        !excl.iter().any(|e| {
                            let ex = e.to_string_lossy().to_lowercase();
                            low == ex || (low.starts_with(&ex) && low.as_bytes().get(ex.len()).is_some_and(|b| *b == b'\\' || *b == b'/'))
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
    }

    fn go(&mut self, id: u32, cx: &mut Context<Self>) {
        // a folder picked by hand: the way Back came up no longer leads anywhere
        self.ahead.clear();
        self.cur = id;
        self.selected.clear();
        self.anchor = None;
        self.refresh_kids();
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.tree.as_ref().and_then(|t| t.parent(self.cur)) {
            let from = self.cur;
            self.go(p, cx);
            self.selected = vec![from];
        }
    }

    /// Whether Back has a folder to go up to: the toolbar's Back button lights up by it (issue 4227).
    pub(crate) fn can_back(&self) -> bool {
        self.tree.as_ref().and_then(|t| t.parent(self.cur)).is_some()
    }

    /// Whether Forward has a folder to go down into again (issue 4227).
    pub(crate) fn can_forward(&self) -> bool {
        self.ahead.last().is_some_and(|&next| self.tree.as_ref().and_then(|t| t.parent(next)) == Some(self.cur))
    }

    /// The mouse's Back button: up one folder, as the Up button (issue 1495: it did nothing here, while it goes back in a folder view).
    /// The toolbar's Back button and Alt+Left come here too (issue 4227).
    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        let from = self.cur;
        let mut ahead = std::mem::take(&mut self.ahead);
        self.up(cx);
        if self.cur != from {
            ahead.push(from);
        }
        self.ahead = ahead;
    }

    /// The mouse's Forward button: down again into the folder Back came up from.
    pub(crate) fn forward(&mut self, cx: &mut Context<Self>) {
        let Some(&next) = self.ahead.last() else { return };
        if self.tree.as_ref().and_then(|t| t.parent(next)) != Some(self.cur) {
            self.ahead.clear();
            return;
        }
        let mut ahead = std::mem::take(&mut self.ahead);
        ahead.pop();
        self.go(next, cx);
        self.ahead = ahead;
    }

    fn set_metric(&mut self, m: Metric, cx: &mut Context<Self>) {
        if self.metric != m {
            self.metric = m;
            self.refresh_kids();
            cx.notify();
        }
    }

    /// Click on a row or rectangle: folders open, files get selected; a double click on a
    /// file opens it.
    fn activate(&mut self, id: u32, clicks: usize, cx: &mut Context<Self>) {
        let Some(t) = &self.tree else { return };
        if t.is_dir(id) {
            self.go(id, cx);
        } else if clicks >= 2 {
            crate::folder_view::open_in_background(t.path(id), cx);
        } else {
            self.selected = vec![id];
            self.anchor = Some(id);
            cx.notify();
        }
    }

    /// A click on a row or rectangle: Ctrl picks or drops one item (a folder too, which is not entered), Shift picks the rows
    /// from the last one picked to this one, and a plain click is `activate`.
    fn click(&mut self, id: u32, ev: &ClickEvent, cx: &mut Context<Self>) {
        let m = ev.modifiers();
        if m.control {
            self.toggle(id, cx);
        } else if m.shift {
            let at = |of: u32| self.kids.iter().position(|&k| k == of);
            match (self.anchor.and_then(at), at(id)) {
                (Some(a), Some(b)) => {
                    self.selected = self.kids[a.min(b)..=a.max(b)].to_vec();
                    cx.notify();
                }
                _ => self.toggle(id, cx),
            }
        } else {
            self.activate(id, ev.click_count(), cx);
        }
    }

    fn toggle(&mut self, id: u32, cx: &mut Context<Self>) {
        match self.selected.iter().position(|&s| s == id) {
            Some(i) => {
                self.selected.remove(i);
            }
            None => self.selected.push(id),
        }
        self.anchor = Some(id);
        cx.notify();
    }

    /// Every row of the list (Ctrl+A, and the box above the list).
    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.tab != Tab::Usage {
            return;
        }
        self.selected = self.kids.iter().take(LIST_MAX).copied().collect();
        cx.notify();
    }

    fn select_none(&mut self, cx: &mut Context<Self>) {
        self.selected.clear();
        cx.notify();
    }

    /// The picked items without those inside another picked one (the treemap can pick a folder and a file in it): deleting the
    /// folder takes the file with it, and its size is counted once.
    fn picked(&self) -> Vec<u32> {
        let Some(t) = &self.tree else { return Vec::new() };
        self.selected.iter().copied().filter(|&id| !self.selected.iter().any(|&other| other != id && t.lies_in(id, other))).collect()
    }

    fn show_in_folder(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = &self.tree {
            cx.emit(DiskEvent::ShowInFolder(t.path(id)));
        }
    }

    /// A folder of the analysis in a tab of its own: from its menu, or a middle click on its row or rectangle. A file has no tab to
    /// open; its folder is what "show in folder" is for.
    fn open_in_new_tab(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = &self.tree
            && t.is_dir(id)
        {
            cx.emit(DiskEvent::OpenInNewTab(t.path(id)));
        }
    }

    /// What Del deletes here: the selected items, while the tab that shows them is in front.
    pub(crate) fn selected_paths(&self) -> Vec<PathBuf> {
        let Some(t) = self.tree.as_ref().filter(|_| self.tab == Tab::Usage) else { return Vec::new() };
        self.picked().into_iter().map(|id| t.path(id)).collect()
    }

    /// These are gone from the disk: they leave the analysis, and their sizes the folders above them, without a new scan.
    fn drop_gone(&mut self, gone: &[PathBuf], cx: &mut Context<Self>) {
        let Some(tree) = self.tree.as_mut() else { return };
        let ids: Vec<u32> = gone.iter().filter_map(|p| tree.find(p)).filter(|&id| id != 0).collect();
        if ids.is_empty() {
            return;
        }
        let t = Arc::make_mut(tree);
        for id in ids {
            if t.lies_in(self.cur, id) {
                self.cur = t.parent(id).unwrap_or(0);
            }
            t.remove(id);
        }
        self.ahead.clear();
        self.selected.clear();
        self.anchor = None;
        self.hover = None;
        self.refresh_kids();
        cx.notify();
    }

    fn context_menu(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &self.tree else { return };
        let is_dir = t.is_dir(id);
        // the menu of a picked item is the whole selection's; of another one, that item's alone
        if !self.selected.contains(&id) {
            self.selected = vec![id];
            self.anchor = Some(id);
        }
        cx.notify();
        let me = cx.entity().downgrade();
        let mut items = Vec::new();
        {
            let me = me.clone();
            let label = if is_dir { t!("Bu klasöre git") } else { t!("Aç") };
            items.push(Item::action(label, MenuIcon::Lucide(if is_dir { L::FolderOpen } else { L::SquareArrowOutUpRight }), move |_, cx| {
                let _ = me.update(cx, |v, cx| v.activate(id, 2, cx));
            }));
        }
        if is_dir {
            let me = me.clone();
            items.push(Item::action(t!("Yeni sekmede aç"), MenuIcon::Lucide(L::SquarePlus), move |_, cx| {
                let _ = me.update(cx, |v, cx| v.open_in_new_tab(id, cx));
            }));
        }
        items.push(Item::action(t!("Klasörde göster"), MenuIcon::Lucide(L::FolderSearch), {
            let me = me.clone();
            move |_, cx| {
                let _ = me.update(cx, |v, cx| v.show_in_folder(id, cx));
            }
        }));
        if id != self.cur {
            items.push(Item::action("Exclude", MenuIcon::Lucide(L::Folder), {
                let me = me.clone();
                move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.exclude_item(id, cx));
                }
            }));
        }
        items.push(Item::Separator);
        let delete = Item::action(t!("Sil"), MenuIcon::Lucide(L::Trash), move |_, cx| {
            let _ = me.update(cx, |v, cx| cx.emit(DiskEvent::Delete(v.selected_paths())));
        });
        items.push(delete.hint("Del"));
        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }

    // ---------- treemap layout

    /// Rectangles for the current folder inside `w` x `h`.
    fn layout(&mut self, w: f32, h: f32) -> &[Cell] {
        let key = (self.cur, self.metric, w as i32, h as i32);
        if self.cells.as_ref().is_none_or(|(k, _)| *k != key) {
            let cells = self.tree.as_ref().map(|t| build_cells(t, self.metric, &self.kids, w, h)).unwrap_or_default();
            self.cells = Some((key, cells));
        }
        self.cells.as_ref().map(|(_, c)| c.as_slice()).unwrap_or(&[])
    }
}

/// After a deletion of ours: what is really gone (looked at off this thread) leaves the analyses that are open, which would count
/// it until F5 (issue 2985).
pub(crate) fn forget_deleted(cx: &mut App, paths: Vec<PathBuf>) {
    let open = crate::workspace::open_analyses(cx);
    if open.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        let gone: Vec<PathBuf> =
            cx.background_spawn(async move { paths.into_iter().filter(|p| std::fs::symlink_metadata(p).is_err()).collect() }).await;
        for view in open {
            let _ = view.update(cx, |v, cx| v.drop_gone(&gone, cx));
        }
    })
    .detach();
}

fn build_cells(t: &DiskTree, m: Metric, kids: &[u32], w: f32, h: f32) -> Vec<Cell> {
    let mut out = Vec::new();
    let weights: Vec<u64> = kids.iter().map(|&k| t.weight(k, m)).collect();
    let rects = squarify(&weights, Rect::new(0., 0., w, h));
    for (&id, r) in kids.iter().zip(rects) {
        if r.w < MIN_RECT || r.h < MIN_RECT {
            continue;
        }
        let r = r.inset(1.);
        out.push(Cell { id, rect: r, head: false, nested: false });
        if !t.is_dir(id) || r.w < NEST_MIN.0 || r.h < NEST_MIN.1 {
            continue;
        }
        // the folder's children inside it, below its name strip
        let inner = Rect::new(r.x + 3., r.y + HEAD_H, (r.w - 6.).max(0.), (r.h - HEAD_H - 3.).max(0.));
        let sub = t.sorted_children(id, m);
        let sw: Vec<u64> = sub.iter().map(|&k| t.weight(k, m)).collect();
        out.push(Cell { id, rect: Rect::new(r.x, r.y, r.w, HEAD_H), head: true, nested: false });
        for (&c, cr) in sub.iter().zip(squarify(&sw, inner)) {
            if cr.w >= MIN_RECT && cr.h >= MIN_RECT {
                out.push(Cell { id: c, rect: cr.inset(0.5), head: false, nested: true });
            }
        }
    }
    out
}

/// A check box as the file list draws it: ticked, a dash (some of the rows), or empty.
fn check_box(id: impl Into<ElementId>, on: bool, some: bool, p: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(16.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .cursor_pointer()
        .when(on || some, |d| d.bg(p.accent).border_color(p.accent))
        .when(!on && !some, |d| d.bg(p.card_bg).border_color(p.text_tertiary))
        .when(on, |d| d.child(Icon::new(L::Check).size(px(11.)).text_color(p.accent_text)))
        .when(some, |d| d.child(Icon::new(L::Minus).size(px(11.)).text_color(p.accent_text)))
}

fn category_of(t: &DiskTree, id: u32) -> icons::Category {
    if t.is_dir(id) {
        return icons::Category::Folder;
    }
    let name = t.name(id);
    name.rsplit_once('.').map_or(icons::Category::Other, |(_, e)| icons::category_for_ext(&e.to_ascii_lowercase()))
}

fn count(n: u64) -> String {
    crate::bench_view::count(n)
}

impl Render for DiskUsageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let Some(t) = self.tree.as_ref() else {
            return self.render_scanning(&p).into_any_element();
        };
        let metric = self.metric;
        let cur = self.cur;
        let total = t.weight(cur, metric).max(1);

        // ---- header: up button, path, size, metric switch
        let mut crumbs = Vec::new();
        let mut c = cur;
        loop {
            crumbs.push(c);
            match t.parent(c) {
                Some(par) => c = par,
                None => break,
            }
        }
        crumbs.reverse();
        let root_name = {
            let n = rf_core::history::display_name(&self.root);
            if n.is_empty() { self.root.to_string_lossy().into_owned() } else { n }
        };
        let mut path_row = h_flex().gap_1().items_center().min_w_0().overflow_hidden();
        for (i, &c) in crumbs.iter().enumerate() {
            let label = if i == 0 { root_name.clone() } else { t.name(c).to_string() };
            let last = i + 1 == crumbs.len();
            if i > 0 {
                path_row = path_row.child(Icon::new(L::ChevronRight).size(icon::XS).text_color(p.text_tertiary));
            }
            path_row = path_row.child(
                div()
                    .id(("crumb", i))
                    .px_1p5()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .text_sm()
                    .whitespace_nowrap()
                    .when(last, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(p.text))
                    .when(!last, |d| d.text_color(p.text_secondary).cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| v.go(c, cx))))
                    .child(label),
            );
        }
        let can_up = t.parent(cur).is_some();
        let up_btn = div()
            .id("du-up")
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::RADIUS_SM)
            .when(can_up, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(|v, _, _, cx| v.up(cx))))
            .child(Icon::new(L::ArrowUp).size(icon::MD).text_color(if can_up { p.text } else { p.text_tertiary }));
        let seg = |id: &'static str, label: &'static str, m: Metric| {
            let on = metric == m;
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| v.set_metric(m, cx)))
                .child(label)
        };
        let tab = self.tab;
        let tab_seg = |id: &'static str, label: &'static str, which: Tab| {
            let on = tab == which;
            div()
                .id(id)
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| v.set_tab(which, cx)))
                .child(label)
        };
        let tabs = h_flex()
            .gap_0p5()
            .p_0p5()
            .rounded(theme::RADIUS_SM)
            .bg(p.pressed)
            .child(tab_seg("t-usage", "Details", Tab::Usage))
            .child(tab_seg("t-bar", "Bar Graph", Tab::BarGraph))
            .child(tab_seg("t-pie", "Pie Graph", Tab::PieGraph))
            .child(tab_seg("t-map", "Folder Map", Tab::FolderMap))
            .child(tab_seg("t-report", "Report", Tab::Report))
            .child(tab_seg("t-save", "Save Space", Tab::SaveSpace))
            .child(tab_seg("t-excl", if self.excluded.is_empty() { "Excluded" } else { "Excluded •" }, Tab::Excluded));
        let hidden_bytes: u64 = if self.excluded.is_empty() {
            0
        } else {
            t.sorted_children(cur, metric)
                .into_iter()
                .filter(|&id| self.is_excluded(&t.path(id)))
                .map(|id| t.weight(id, metric))
                .sum()
        };
        let summary = if hidden_bytes > 0 {
            format!(
                "{} · {} (Hidden: {})",
                format::size(t.weight(cur, metric)),
                format!("{} {}", count(t.files(cur) as u64), t!("dosya")),
                format::size(hidden_bytes),
            )
        } else {
            format!(
                "{} · {}",
                format::size(t.weight(cur, metric)),
                format!("{} {}", count(t.files(cur) as u64), t!("dosya"))
            )
        };
        let top_row = h_flex()
            .flex_shrink_0()
            .overflow_hidden()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(tabs)
            .child(div().flex_1())
            .child(div().text_xs().text_color(p.text_secondary).whitespace_nowrap().child(summary))
            .when(tab == Tab::Usage, |d| {
                let mut vm_seg = h_flex().gap_0p5().p_0p5().rounded(theme::RADIUS_SM).bg(p.pressed);
                for (i, vm) in UsageViewMode::ALL.into_iter().enumerate() {
                    let on = self.usage_view == vm;
                    vm_seg = vm_seg.child(
                        div()
                            .id(("du-vm", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .text_xs()
                            .cursor_pointer()
                            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.usage_view = vm;
                                cx.notify();
                            }))
                            .child(vm.label()),
                    );
                }
                d.child(vm_seg).child(
                    h_flex()
                        .gap_0p5()
                        .p_0p5()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.pressed)
                        .child(seg("m-logical", t!("Boyut"), Metric::Logical))
                        .child(seg("m-disk", t!("Diskteki boyut"), Metric::OnDisk)),
                )
            });
        let nav_row = h_flex()
            .flex_shrink_0()
            .overflow_hidden()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(up_btn)
            .child(div().flex_1().min_w_0().child(path_row));
        let header = v_flex().flex_shrink_0().w_full().child(top_row).child(nav_row);
        let du_cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
        // Compact export bar shown on Details, Bar Graph, Pie Graph, and Folder Map.
        let export_bar = |id_prefix: &'static str, status: Option<&str>, cx: &mut Context<Self>| {
            use rf_core::folderanalyze::report_export::ExportFormat;
            let mut row = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_1p5()
                .items_center()
                .border_b_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(div().text_xs().text_color(p.text_secondary).child("Export:"));
            for (i, fmt) in ExportFormat::ALL.into_iter().enumerate() {
                let lbl = fmt.label();
                row = row.child(
                    div()
                        .id((id_prefix, i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.content_bg)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
                            if cfg.ask_report_save_path {
                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                    files: false,
                                    directories: true,
                                    multiple: false,
                                    prompt: Some("Choose folder to save report".into()),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await {
                                        if let Some(dir) = paths.into_iter().next() {
                                            let _ = this.update(cx, |v, cx| {
                                                if let Some(tree) = v.tree.clone() {
                                                    let rpath = tree.path(v.cur);
                                                    let mut rep = crate::folderanalyze::reporter::build_report(&tree, v.cur, v.metric, v.report_kind, &v.classifier, &v.excluded, Some(v.report_row_limit));
                                                    crate::folderanalyze::reporter::sort_report(&mut rep, v.report_sort_col, v.report_sort_desc);
                                                    match crate::folderanalyze::report_exporter::export_report_to_dir(&rep, v.report_kind, &rpath, fmt, &dir) {
                                                        Ok(out_path) => v.report_export_status = Some(format!("Saved to: {}", out_path.display())),
                                                        Err(e) => v.report_export_status = Some(format!("Export failed: {e}")),
                                                    }
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    }
                                })
                                .detach();
                            } else if let Some(tree) = v.tree.clone() {
                                let rpath = tree.path(v.cur);
                                let mut rep = crate::folderanalyze::reporter::build_report(&tree, v.cur, v.metric, v.report_kind, &v.classifier, &v.excluded, Some(v.report_row_limit));
                                crate::folderanalyze::reporter::sort_report(&mut rep, v.report_sort_col, v.report_sort_desc);
                                match crate::folderanalyze::report_exporter::export_report(&rep, v.report_kind, &rpath, fmt) {
                                    Ok(out_path) => v.report_export_status = Some(format!("Saved to: {}", out_path.display())),
                                    Err(e) => v.report_export_status = Some(format!("Export failed: {e}")),
                                }
                                cx.notify();
                            }
                        }))
                        .child(lbl),
                );
            }
            if let Some(msg) = status {
                row = row.child(div().ml_2().flex_1().min_w_0().text_xs().text_color(p.accent).overflow_hidden().text_ellipsis().whitespace_nowrap().child(msg.to_string()));
            }
            row
        };

        // Standalone Duplicates view: no Disk Usage tab bar above it.
        if tab == Tab::Duplicates
            && let Some(d) = self.dupes.clone()
        {
            return v_flex()
                .size_full()
                .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|v, _: &MouseDownEvent, _, cx| if v.can_back() { v.back(cx); cx.stop_propagation(); }))
                .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|v, _: &MouseDownEvent, _, cx| if v.can_forward() { v.forward(cx); cx.stop_propagation(); }))
                .child(div().flex_1().min_h_0().child(d))
                .into_any_element();
        }

        // ---- Pie Graph / Sunburst tab (Sunburst default + Classic Pie alternative)
        if tab == Tab::PieGraph {
            let accent = p.accent;
            let dark = p.dark;
            let style_bar = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_1p5()
                .items_center()
                .border_b_1()
                .border_color(p.divider)
                .child(div().text_xs().text_color(p.text_secondary).child("Chart:"))
                .child(
                    div()
                        .id("du-pie-sunburst")
                        .px_2p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if self.pie_style == PieStyle::Sunburst { p.accent } else { p.divider })
                        .bg(if self.pie_style == PieStyle::Sunburst { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if self.pie_style == PieStyle::Sunburst { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.pie_style = PieStyle::Sunburst;
                            v.sunburst_anim_start = Some(std::time::Instant::now());
                            cx.notify();
                        }))
                        .child("Sunburst"),
                )
                .child(
                    div()
                        .id("du-pie-classic")
                        .px_2p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if self.pie_style == PieStyle::ClassicPie { p.accent } else { p.divider })
                        .bg(if self.pie_style == PieStyle::ClassicPie { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if self.pie_style == PieStyle::ClassicPie { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.pie_style = PieStyle::ClassicPie;
                            v.sunburst_anim_start = Some(std::time::Instant::now());
                            cx.notify();
                        }))
                        .child("Pie"),
                );

            let chart_anim_t = if du_cfg.sunburst_animate {
                match self.sunburst_anim_start {
                    Some(st) => {
                        let e = st.elapsed().as_secs_f32() / 0.24;
                        if e < 1.0 {
                            window.request_animation_frame();
                            crate::disk_sunburst::ease_out_cubic(e)
                        } else {
                            1.0
                        }
                    }
                    None => 1.0,
                }
            } else {
                1.0
            };

            if self.pie_style == PieStyle::ClassicPie {
                let border_col: Hsla = p.text_secondary;
                let hue_offsets = [0.0_f32, 0.08, 0.56, 0.72, 0.34, 0.16, 0.86, 0.44, 0.62, 0.24, 0.92, 0.38];
                let slice_color = |idx: usize| -> Hsla {
                    let h = (accent.h + hue_offsets[idx % hue_offsets.len()]).rem_euclid(1.0);
                    let s = if dark { 0.56 } else { 0.62 };
                    let l = if dark { 0.48 } else { 0.54 };
                    hsla(h, s, l, 0.95)
                };
                let mut classic_slices: Vec<(String, u64, Hsla)> = Vec::new();
                let mut sum_top = 0u64;
                for (i, &id) in self.kids.iter().take(du_cfg.pie_max_slices).enumerate() {
                    let w = t.weight(id, metric);
                    if w == 0 {
                        continue;
                    }
                    sum_top = sum_top.saturating_add(w);
                    classic_slices.push((t.name(id).to_string(), w, slice_color(i)));
                }
                if total > sum_top {
                    classic_slices.push(("Other".to_string(), total - sum_top, hsla(0.0, 0.0, if dark { 0.40 } else { 0.68 }, 0.90)));
                }
                if classic_slices.is_empty() {
                    classic_slices.push((t.name(cur).to_string(), 1, slice_color(0)));
                }
                let slice_total: u64 = classic_slices.iter().map(|s| s.1).sum::<u64>().max(1);
                let mut paint_classic: Vec<(f32, f32, Hsla)> = Vec::with_capacity(classic_slices.len());
                let mut angle = -std::f32::consts::FRAC_PI_2;
                for (_, w, col) in &classic_slices {
                    let sweep = (*w as f64 / slice_total as f64) as f32 * std::f32::consts::TAU * chart_anim_t;
                    paint_classic.push((angle, sweep, *col));
                    angle += sweep;
                }
                let pie_canvas = canvas(
                    move |_, _, _| {},
                    move |bounds, _, window, _| {
                        let cx_p = f32::from(bounds.origin.x + bounds.size.width * 0.5);
                        let cy_p = f32::from(bounds.origin.y + bounds.size.height * 0.5);
                        let r = f32::from(bounds.size.width.min(bounds.size.height)) * 0.46 * (0.85 + 0.15 * chart_anim_t);
                        if r < 10.0 {
                            return;
                        }
                        for &(start, sweep, col) in &paint_classic {
                            if sweep < 0.002 {
                                continue;
                            }
                            let steps = ((sweep / 0.05).ceil() as usize).max(4);
                            let mut fb = PathBuilder::fill();
                            fb.move_to(point(px(cx_p), px(cy_p)));
                            for s in 0..=steps {
                                let a = start + sweep * (s as f32 / steps as f32);
                                fb.line_to(point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin())));
                            }
                            fb.close();
                            if let Ok(path) = fb.build() {
                                window.paint_path(path, col);
                            }
                            let mut sb = PathBuilder::stroke(px(1.0));
                            sb.move_to(point(px(cx_p), px(cy_p)));
                            sb.line_to(point(px(cx_p + r * start.cos()), px(cy_p + r * start.sin())));
                            if let Ok(line) = sb.build() {
                                window.paint_path(line, border_col);
                            }
                        }
                    },
                )
                .size_full();
                let mut legend_c = v_flex().id("du-classic-legend").size_full().overflow_y_scroll().track_scroll(&self.legend_scroll).p_3().gap_1p5().border_l_1().border_color(p.divider);
                legend_c = legend_c.child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Breakdown — {}", format::size(total))));
                for (i, (name, bytes, col)) in classic_slices.into_iter().enumerate() {
                    let share = bytes as f32 / slice_total as f32 * 100.;
                    legend_c = legend_c.child(
                        h_flex()
                            .id(("du-cpie-row", i))
                            .h(px(24.))
                            .px_1p5()
                            .gap_2()
                            .items_center()
                            .flex_shrink_0()
                            .rounded(theme::RADIUS_SM)
                            .hover(|s| s.bg(p.hover))
                            .child(div().size(px(12.)).rounded(px(2.)).bg(col).flex_shrink_0())
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(p.text).child(name))
                            .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(format::size(bytes)))
                            .child(div().w(px(44.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(crate::i18n::pct(share))),
                    );
                }
                let exp_c = export_bar("du-exp-cpie", self.report_export_status.as_deref(), cx);
                return v_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(header)
                    .child(exp_c)
                    .child(style_bar)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(div().flex_1().min_w_0().h_full().p_4().child(pie_canvas))
                            .child(
                                div()
                                    .relative()
                                    .w(px(280.))
                                    .flex_shrink_0()
                                    .h_full()
                                    .child(legend_c)
                                    .child(rf_ui::scrollbar::Scrollbar::vertical("du-cpie-scroll", &self.legend_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                            ),
                    )
                    .into_any_element();
            }

            let max_depth = self.sunburst_depth.clamp(2, 6);
            let slices = crate::disk_sunburst::build_sunburst(t, cur, metric, max_depth, accent.h, dark);
            let bg_sep: Hsla = p.window_bg;
            let hub_bg: Hsla = p.card_bg;
            let hover_id = self.sunburst_hover;

            let anim_t = if du_cfg.sunburst_animate {
                match self.sunburst_anim_start {
                    Some(st) => {
                        let e = st.elapsed().as_secs_f32() / 0.22;
                        if e < 1.0 {
                            window.request_animation_frame();
                            crate::disk_sunburst::ease_out_cubic(e)
                        } else {
                            1.0
                        }
                    }
                    None => 1.0,
                }
            } else {
                1.0
            };

            let paint_slices = slices.clone();
            let geom_write = self.sunburst_geom.clone();
            let sunburst_canvas = canvas(
                move |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx_p = f32::from(bounds.origin.x + bounds.size.width * 0.5);
                    let cy_p = f32::from(bounds.origin.y + bounds.size.height * 0.5);
                    let max_r = f32::from(bounds.size.width.min(bounds.size.height)) * 0.46 * (0.86 + 0.14 * anim_t);
                    if max_r < 24.0 {
                        return;
                    }
                    let inner_r = max_r * 0.28;
                    let ring_w = (max_r - inner_r) / max_depth as f32;
                    geom_write.set((cx_p, cy_p, inner_r, ring_w));

                    // Paint annular wedges outer-to-inner with thin crisp separators
                    for s in &paint_slices {
                        let r0 = inner_r + (s.depth - 1) as f32 * ring_w;
                        let r1 = r0 + ring_w - 1.5;
                        if r1 <= r0 {
                            continue;
                        }
                        let is_hov = hover_id == Some(s.id);
                        let mut col = s.color;
                        if hover_id.is_some() && !is_hov {
                            col.a *= 0.62;
                        } else if is_hov {
                            col.l = (col.l + 0.08).min(0.92);
                        }
                        let steps = ((s.sweep / 0.05).ceil() as usize).max(4);
                        let mut fb = PathBuilder::fill();
                        for st in 0..=steps {
                            let a = s.start + s.sweep * (st as f32 / steps as f32);
                            let pt = point(px(cx_p + r1 * a.cos()), px(cy_p + r1 * a.sin()));
                            if st == 0 {
                                fb.move_to(pt);
                            } else {
                                fb.line_to(pt);
                            }
                        }
                        for st in (0..=steps).rev() {
                            let a = s.start + s.sweep * (st as f32 / steps as f32);
                            fb.line_to(point(px(cx_p + r0 * a.cos()), px(cy_p + r0 * a.sin())));
                        }
                        fb.close();
                        if let Ok(path) = fb.build() {
                            window.paint_path(path, col);
                        }
                        let mut sb = PathBuilder::stroke(px(if is_hov { 2.0 } else { 1.0 }));
                        sb.move_to(point(px(cx_p + r0 * s.start.cos()), px(cy_p + r0 * s.start.sin())));
                        sb.line_to(point(px(cx_p + r1 * s.start.cos()), px(cy_p + r1 * s.start.sin())));
                        if let Ok(line) = sb.build() {
                            window.paint_path(line, bg_sep);
                        }
                    }

                    // Center hub circle
                    let mut hb = PathBuilder::fill();
                    let hsteps = 48usize;
                    for st in 0..=hsteps {
                        let a = std::f32::consts::TAU * (st as f32 / hsteps as f32);
                        let pt = point(px(cx_p + (inner_r - 2.0) * a.cos()), px(cy_p + (inner_r - 2.0) * a.sin()));
                        if st == 0 { hb.move_to(pt); } else { hb.line_to(pt); }
                    }
                    hb.close();
                    if let Ok(hp) = hb.build() {
                        window.paint_path(hp, hub_bg);
                    }
                },
            )
            .size_full();

            let focus_id = hover_id.unwrap_or(cur);
            let focus_size = t.weight(focus_id, metric);
            let focus_name = t.name(focus_id).to_string();
            let focus_files = t.files(focus_id) as u64;
            let focus_path = t.path(focus_id).display().to_string();

            let geom_move = self.sunburst_geom.clone();
            let slices_move = slices.clone();
            let geom_click = self.sunburst_geom.clone();
            let slices_click = slices.clone();

            let chart_area = div()
                .id("du-sunburst-area")
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .size_full()
                .on_mouse_move(cx.listener(move |v, ev: &MouseMoveEvent, _, cx| {
                    let (cx_p, cy_p, inner_r, ring_w) = geom_move.get();
                    let hit = crate::disk_sunburst::hit_test(
                        &slices_move,
                        cx_p,
                        cy_p,
                        inner_r,
                        ring_w,
                        f32::from(ev.position.x),
                        f32::from(ev.position.y),
                    );
                    let next_hov = match hit {
                        Some(crate::disk_sunburst::SunburstHit::Slice(idx)) => slices_move.get(idx).map(|s| s.id),
                        _ => None,
                    };
                    if v.sunburst_hover != next_hov {
                        v.sunburst_hover = next_hov;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                    let (cx_p, cy_p, inner_r, ring_w) = geom_click.get();
                    let hit = crate::disk_sunburst::hit_test(
                        &slices_click,
                        cx_p,
                        cy_p,
                        inner_r,
                        ring_w,
                        f32::from(ev.position.x),
                        f32::from(ev.position.y),
                    );
                    match hit {
                        Some(crate::disk_sunburst::SunburstHit::Center) => {
                            if let Some(tr) = v.tree.as_ref() {
                                if let Some(par) = tr.parent(v.cur) {
                                    v.go(par, cx);
                                    v.sunburst_anim_start = Some(std::time::Instant::now());
                                    v.sunburst_hover = None;
                                    cx.notify();
                                }
                            }
                        }
                        Some(crate::disk_sunburst::SunburstHit::Slice(idx)) => {
                            if let Some(sl) = slices_click.get(idx) {
                                if sl.is_dir {
                                    v.go(sl.id, cx);
                                    v.sunburst_anim_start = Some(std::time::Instant::now());
                                    v.sunburst_hover = None;
                                    cx.notify();
                                } else {
                                    v.selected = vec![sl.id];
                                    cx.notify();
                                }
                            }
                        }
                        None => {}
                    }
                }))
                .child(sunburst_canvas)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            v_flex()
                                .items_center()
                                .gap_0p5()
                                .max_w(px(140.))
                                .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(p.text).child(format::size(focus_size)))
                                .child(div().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(focus_name.clone())),
                        ),
                );

            // Synchronized right-hand card (matching SquirrelDisk screenshot)
            let depth_bar = h_flex()
                .gap_1()
                .items_center()
                .child(div().text_xs().text_color(p.text_tertiary).child("Rings:"))
                .children([2usize, 3, 4, 5, 6].into_iter().map(|d_val| {
                    let on = max_depth == d_val;
                    div()
                        .id(("sb-d", d_val))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .cursor_pointer()
                        .bg(if on { p.selection } else { p.pressed })
                        .text_color(if on { p.text } else { p.text_secondary })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.sunburst_depth = d_val;
                            v.sunburst_anim_start = Some(std::time::Instant::now());
                            cx.notify();
                        }))
                        .child(d_val.to_string())
                }));

            let mut legend = v_flex()
                .id("du-pie-legend")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.legend_scroll)
                .p_3()
                .gap_1p5()
                .border_l_1()
                .border_color(p.divider)
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(focus_name))
                        .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(p.text).child(format::size(focus_size))),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} files · {} items", count(focus_files), self.kids.len())))
                .child(depth_bar)
                .child(div().h(px(1.)).bg(p.divider).my_1());

            let top_slices: Vec<_> = slices.iter().filter(|s| s.depth == 1).collect();
            for (i, sl) in top_slices.into_iter().enumerate() {
                let sid = sl.id;
                let sdir = sl.is_dir;
                let is_hov = hover_id == Some(sid);
                let in_basket = self.basket.contains(&sid);
                legend = legend.child(
                    h_flex()
                        .id(("du-sb-row", i))
                        .h(px(26.))
                        .px_1p5()
                        .gap_2()
                        .items_center()
                        .flex_shrink_0()
                        .rounded(theme::RADIUS_SM)
                        .bg(if is_hov { p.selection } else { hsla(0.0, 0.0, 0.0, 0.0) })
                        .hover(|s| s.bg(p.hover))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(sid, window, cx)))
                        .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(sid, cx)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if sdir {
                                v.go(sid, cx);
                                v.sunburst_anim_start = Some(std::time::Instant::now());
                                v.sunburst_hover = None;
                            } else {
                                v.selected = vec![sid];
                            }
                            cx.notify();
                        }))
                        .child(div().size(px(10.)).rounded_full().bg(sl.color).flex_shrink_0())
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(p.text).child(sl.name.clone()))
                        .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(format::size(sl.bytes)))
                        .child(
                            div()
                                .id(("du-sb-bsk", i))
                                .px_1()
                                .rounded(theme::RADIUS_SM)
                                .text_xs()
                                .text_color(if in_basket { p.accent } else { p.text_tertiary })
                                .hover(|s| s.bg(p.pressed))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(pos) = v.basket.iter().position(|&x| x == sid) {
                                        v.basket.remove(pos);
                                    } else {
                                        v.basket.push(sid);
                                    }
                                    cx.notify();
                                }))
                                .child(if in_basket { "✓" } else { "+" }),
                        ),
                );
            }

            // Bottom cleanup basket (safe Recycle Bin staging)
            let basket_bytes: u64 = self.basket.iter().map(|&id| t.weight(id, metric)).sum();
            let basket_bar = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(div().text_xs().text_color(p.text_secondary).child(if self.basket.is_empty() {
                    "Click + beside items to stage them for safe cleanup (Recycle Bin)".to_string()
                } else {
                    format!("Basket: {} item(s) · {}", self.basket.len(), format::size(basket_bytes))
                }))
                .when_some(self.basket_status.as_ref(), |d, msg| {
                    d.child(div().text_xs().text_color(p.accent).child(msg.clone()))
                })
                .child(div().flex_1())
                .when(!self.basket.is_empty(), |d| {
                    d.child(
                        div()
                            .id("du-bsk-clr")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .text_xs()
                            .text_color(p.text_secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.basket.clear();
                                v.basket_status = None;
                                cx.notify();
                            }))
                            .child("Clear"),
                    )
                    .child(
                        div()
                            .id("du-bsk-del")
                            .px_2p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .bg(rgb(0xd64e48))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(tr) = v.tree.as_ref() {
                                    let paths: Vec<PathBuf> = v.basket.iter().map(|&id| tr.path(id)).collect();
                                    let n = paths.len();
                                    if n > 0 {
                                        crate::status_center::delete(cx, paths, false);
                                        v.basket.clear();
                                        v.basket_status = Some(format!("Sent {n} item(s) to Recycle Bin."));
                                        cx.notify();
                                    }
                                }
                            }))
                            .child("Move to Recycle Bin"),
                    )
                });

            let exp_pie = export_bar("du-exp-pie", self.report_export_status.as_deref(), cx);
            return v_flex()
                .size_full()
                .overflow_hidden()
                .child(header)
                .child(exp_pie)
                .child(style_bar)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(chart_area)
                                .child(div().px_3().py_1().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(focus_path)),
                        )
                        .child(
                            div()
                                .relative()
                                .w(px(310.))
                                .flex_shrink_0()
                                .h_full()
                                .child(legend)
                                .child(rf_ui::scrollbar::Scrollbar::vertical("du-sb-scroll", &self.legend_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                        ),
                )
                .child(basket_bar)
                .into_any_element();
        }

        // ---- File Reporter tab (modular folderanalyze::reporter with TOTALS row & proportional bar)
        if tab == Tab::Report {
            if self.report_filter_input.is_none() {
                use rf_ui::input::{InputEvent, InputState};
                let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Filter report rows (name or path)…"));
                let sub = cx.subscribe_in(&inp, window, |v: &mut Self, i, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) {
                        v.report_filter = i.read(cx).value().to_string();
                        cx.notify();
                    }
                });
                self.report_filter_input = Some(inp);
                self._rep_flt_sub = Some(sub);
            }
            let key = (cur, self.report_kind, metric, self.report_row_limit, self.excluded.len());
            if self.report_cache.as_ref().is_none_or(|(k, _)| *k != key) {
                let mut built = crate::folderanalyze::reporter::build_report(
                    t,
                    cur,
                    metric,
                    self.report_kind,
                    &self.classifier,
                    &self.excluded,
                    Some(self.report_row_limit),
                );
                crate::folderanalyze::reporter::sort_report(&mut built, self.report_sort_col, self.report_sort_desc);
                self.report_cache = Some((key, built));
                self.report_export_status = None;
            }
            let snap_override = self.snapshot_diff.as_ref().map(|(_, rows)| crate::folderanalyze::reporter::BuiltReport {
                total_size: rows.iter().map(|r| r.size).sum(),
                total_allocated: rows.iter().map(|r| r.allocated).sum(),
                rows: rows.clone(),
                capped: false,
            });
            let report_ref = snap_override.as_ref().unwrap_or_else(|| &self.report_cache.as_ref().expect("report cached").1);
            let root_path = t.path(cur);
            let export_status = self.report_export_status.as_deref();
            let rk = self.report_kind;
            let sort_col = self.report_sort_col;
            let sort_desc = self.report_sort_desc;
            let row_lim = self.report_row_limit;
            let flt_txt = self.report_filter.clone();
            let snap_banner = self.snapshot_diff.as_ref().map(|(name, rows)| format!("Snapshot Diff vs {name}: {} changed folder(s)", rows.len()));
            let flt_bar = self.report_filter_input.as_ref().map(|inp| {
                h_flex()
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().w(px(280.)).child(crate::text_menu::input(inp)))
                    .when_some(snap_banner, |d, msg| {
                        d.child(div().text_xs().text_color(p.accent).child(msg))
                            .child(
                                div()
                                    .id("du-snap-clr")
                                    .px_2()
                                    .py_0p5()
                                    .rounded(theme::RADIUS_SM)
                                    .border_1()
                                    .border_color(p.divider)
                                    .bg(p.pressed)
                                    .text_xs()
                                    .text_color(p.text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.snapshot_diff = None;
                                        cx.notify();
                                    }))
                                    .child("Close Diff"),
                            )
                    })
            });
            let view = crate::folderanalyze::reporter::render_reporter(
                report_ref,
                rk,
                sort_col,
                sort_desc,
                row_lim,
                &flt_txt,
                &root_path,
                export_status,
                &p,
                cx,
                |v: &mut Self, new_kind, cx| {
                    v.snapshot_diff = None;
                    v.report_kind = new_kind;
                    v.report_cache = None;
                    v.report_export_status = None;
                    cx.notify();
                },
                |v: &mut Self, col, cx| {
                    if v.report_sort_col == col {
                        v.report_sort_desc = !v.report_sort_desc;
                    } else {
                        v.report_sort_col = col;
                        v.report_sort_desc = matches!(col, ReportSortCol::Size | ReportSortCol::Allocated);
                    }
                    if let Some((_, rep)) = &mut v.report_cache {
                        crate::folderanalyze::reporter::sort_report(rep, v.report_sort_col, v.report_sort_desc);
                    }
                    cx.notify();
                },
                move |v: &mut Self, fmt, cx| {
                    let cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
                    if cfg.ask_report_save_path {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Choose folder to save report".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                if let Some(dir) = paths.into_iter().next() {
                                    let _ = this.update(cx, |v, cx| {
                                        if let Some((_, rep)) = &v.report_cache {
                                            let rpath = v.tree.as_ref().map(|t| t.path(v.cur)).unwrap_or_else(|| v.root.clone());
                                            match crate::folderanalyze::report_exporter::export_report_to_dir(rep, v.report_kind, &rpath, fmt, &dir) {
                                                Ok(p) => v.report_export_status = Some(format!("Saved to: {}", p.display())),
                                                Err(e) => v.report_export_status = Some(format!("Export failed: {e}")),
                                            }
                                            cx.notify();
                                        }
                                    });
                                }
                            }
                        })
                        .detach();
                    } else if let Some((_, rep)) = &v.report_cache {
                        let rpath = v.tree.as_ref().map(|t| t.path(v.cur)).unwrap_or_else(|| v.root.clone());
                        match crate::folderanalyze::report_exporter::export_report(rep, v.report_kind, &rpath, fmt) {
                            Ok(p) => v.report_export_status = Some(format!("Saved to: {}", p.display())),
                            Err(e) => v.report_export_status = Some(format!("Export failed: {e}")),
                        }
                        cx.notify();
                    }
                },
                |_v: &mut Self, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some("Choose folder for All-Reports Bundle".into()),
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(dir) = paths.into_iter().next() {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(tr) = v.tree.as_ref() {
                                        let rpath = tr.path(v.cur);
                                        match crate::folderanalyze::report_exporter::export_all_reports_to_dir(
                                            tr,
                                            v.cur,
                                            v.metric,
                                            &v.classifier,
                                            &v.excluded,
                                            &rpath,
                                            &dir,
                                        ) {
                                            Ok(p) => v.report_export_status = Some(format!("Bundle saved: {}", p.display())),
                                            Err(e) => v.report_export_status = Some(format!("Bundle failed: {e}")),
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        }
                    })
                    .detach();
                },
                |v: &mut Self, lim, cx| {
                    v.report_row_limit = lim;
                    v.report_cache = None;
                    cx.notify();
                },
                |v: &mut Self, cx| {
                    v.save_snapshot();
                    cx.notify();
                },
                |_v: &mut Self, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some("Pick a saved Disk Usage snapshot (.json)".into()),
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(p) = paths.into_iter().next() {
                                let _ = this.update(cx, |v, cx| {
                                    v.compare_snapshot_path(&p);
                                    cx.notify();
                                });
                            }
                        }
                    })
                    .detach();
                },
                |v: &mut Self, excl_p, cx| {
                    if !v.is_excluded(&excl_p) {
                        v.excluded.push(excl_p);
                        v.save_excluded();
                        v.refresh_kids();
                        v.report_cache = None;
                        cx.notify();
                    }
                },
                |v: &mut Self, cx| {
                    let rpath = v.tree.as_ref().map(|t| t.path(v.cur)).unwrap_or_else(|| v.root.clone());
                    cx.emit(DiskEvent::OpenTool(rf_core::ToolKind::Duplicates, rpath));
                },
                |v: &mut Self, cx| {
                    let rpath = v.tree.as_ref().map(|t| t.path(v.cur)).unwrap_or_else(|| v.root.clone());
                    crate::folderanalyze::perm_view::set_next_dirs(vec![rpath.clone()]);
                    cx.emit(DiskEvent::OpenTool(rf_core::ToolKind::PermissionsReporter, rpath));
                },
            );
            return v_flex().size_full().overflow_hidden().child(header).when_some(flt_bar, |d, fb| d.child(fb)).child(view).into_any_element();
        }
        // ---- Bar Graph tab (FolderSizes-style horizontal bar chart)
        if tab == Tab::BarGraph {
            let classifier = self.classifier.clone();
            let mut bars = v_flex().id("du-bars").size_full().overflow_y_scroll().track_scroll(&self.bars_scroll).p_3().gap_1p5();
            let top_max = self.kids.first().map(|&id| t.weight(id, metric)).unwrap_or(1).max(1);
            for (i, &id) in self.kids.iter().take(du_cfg.bar_max_items).enumerate() {
                let w = t.weight(id, metric);
                let frac = (w as f32 / top_max as f32).clamp(0.0, 1.0);
                let share = w as f32 / total as f32 * 100.;
                let cat = category_of(t, id);
                let cls = classifier.classify(&t.path(id), t.is_dir(id));
                let bar_col = match cls.safety {
                    Some(Safety::Green) => rgb(0x3eb258),
                    Some(Safety::Yellow) => rgb(0xe4ae30),
                    Some(Safety::Red) => rgb(0xd64e48),
                    None => theme::kind_color(cat, p.dark).into(),
                };
                bars = bars.child(
                    h_flex()
                        .id(("du-bar", i))
                        .h(px(26.))
                        .px_2()
                        .gap_2()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(id, window, cx)))
                        .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(id, cx)))
                        .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| v.activate(id, ev.click_count(), cx)))
                        .child(div().w(px(220.)).flex_shrink_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_sm().child(t.name(id).to_string()))
                        .child(div().flex_1().h(px(14.)).rounded(theme::RADIUS_SM).bg(p.pressed).child(div().h_full().rounded(theme::RADIUS_SM).bg(bar_col).w(relative(frac))))
                        .child(div().w(px(80.)).flex_shrink_0().text_right().text_xs().text_color(p.text_secondary).child(format::size(w)))
                        .child(div().w(px(44.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(crate::i18n::pct(share))),
                );
            }
            let exp_bar = export_bar("du-exp-bar", self.report_export_status.as_deref(), cx);
            return v_flex()
                .size_full()
                .child(header)
                .child(exp_bar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(bars)
                        .child(rf_ui::scrollbar::Scrollbar::vertical("du-bars-scroll", &self.bars_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                )
                .into_any_element();
        }

        // ---- Save Space tab (DiskRoot reclaimable items + Fresher 4-level danger summary)
        if tab == Tab::SaveSpace {
            use rf_core::classify::DangerZone;
            let classifier = self.classifier.clone();
            let mut safe_items: Vec<(u32, u64, String, String, DangerZone)> = Vec::new();
            let mut safe_total = 0u64;
            let mut zone_totals = [0u64; 4]; // Safe, Low, Medium, High
            for &id in &self.kids {
                let cls = classifier.classify(&t.path(id), t.is_dir(id));
                let w = t.weight(id, metric);
                let dz = DangerZone::from_classification(&cls);
                match dz {
                    DangerZone::Safe => zone_totals[0] += w,
                    DangerZone::Low => zone_totals[1] += w,
                    DangerZone::Medium => zone_totals[2] += w,
                    DangerZone::High => zone_totals[3] += w,
                }
                if cls.safety == Some(Safety::Green) {
                    safe_total = safe_total.saturating_add(w);
                    let note = cls.note.unwrap_or_else(|| dz.meaning().to_string());
                    safe_items.push((id, w, format!("{} › {}", cls.category, cls.subcategory), note, dz));
                }
            }
            let mut body = v_flex().id("du-save").size_full().overflow_y_scroll().track_scroll(&self.save_scroll).p_3().gap_1p5();
            body = body.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .mb_1()
                    .child(div().px_2().py_1().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(rgb(0x3eb258)).child(format!("Safe (recreated by apps): {}", format::size(zone_totals[0]))))
                    .child(div().px_2().py_1().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(rgb(0x4a90e2)).child(format!("Low (re-downloadable): {}", format::size(zone_totals[1]))))
                    .child(div().px_2().py_1().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(rgb(0xe4ae30)).child(format!("Medium (check first): {}", format::size(zone_totals[2]))))
                    .child(div().px_2().py_1().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(rgb(0xd64e48)).child(format!("High (keep unless sure): {}", format::size(zone_totals[3])))),
            );
            body = body.child(
                h_flex()
                    .px_2()
                    .py_2()
                    .mb_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.pressed)
                    .justify_between()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x3eb258)).child(format!("Reclaimable in this folder: {}", format::size(safe_total))))
                    .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} safe item(s) · rules from config/rules.json", safe_items.len()))),
            );
            if safe_items.is_empty() {
                body = body.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No 'Safe to clear' items directly inside this folder. Drill into a subfolder or drive root to check caches and temp files."));
            } else {
                for (i, (id, w, cat_txt, note, dz)) in safe_items.into_iter().enumerate() {
                    let _ = dz;
                    body = body.child(
                        v_flex()
                            .id(("du-save-row", i))
                            .px_2p5()
                            .py_2()
                            .gap_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(id, cx)))
                            .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| v.activate(id, ev.click_count(), cx)))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(id, window, cx)))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().flex_1().min_w_0().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(t.name(id).to_string()))
                                    .child(div().text_xs().text_color(rgb(0x3eb258)).child(cat_txt))
                                    .child(div().w(px(78.)).text_right().text_sm().text_color(p.text).child(format::size(w))),
                            )
                            .when(!note.is_empty(), |d| d.child(div().text_xs().text_color(p.text_secondary).child(note))),
                    );
                }
            }
            return v_flex()
                .size_full()
                .child(header)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(body)
                        .child(rf_ui::scrollbar::Scrollbar::vertical("du-save-scroll", &self.save_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                )
                .into_any_element();
        }

        // ---- Excluded tab
        if tab == Tab::Excluded {
            let excl_count = self.excluded.len();
            let mut body = v_flex().id("du-excl").size_full().overflow_y_scroll().track_scroll(&self.excl_scroll).p_3().gap_1p5();
            body = body.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .mb_1()
                    .child(div().flex_1().text_xs().text_color(p.text_secondary).child(format!("{excl_count} excluded item(s) — hidden from Disk Usage views")))
                    .when(excl_count > 0, |d| {
                        d.child(
                            div()
                                .id("du-excl-clear")
                                .px_2p5()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .bg(p.pressed)
                                .text_xs()
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(|v, _, _, cx| v.clear_excluded(cx)))
                                .child("Clear All"),
                        )
                    }),
            );
            if self.excluded.is_empty() {
                body = body.child(
                    v_flex()
                        .py_8()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .child(div().text_sm().text_color(p.text_secondary).child("No excluded items"))
                        .child(div().text_xs().text_color(p.text_tertiary).child("Select a file or folder and click Exclude (or right-click → Exclude) to hide it here.")),
                );
            } else {
                for (i, ep) in self.excluded.iter().enumerate() {
                    let full_str = ep.display().to_string();
                    let name = ep.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| full_str.clone());
                    let copy_s = full_str.clone();
                    let show_p = ep.clone();
                    let act_btn = |id: (&'static str, usize), label: &'static str| {
                        div()
                            .id(id)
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
                            .child(label)
                    };
                    body = body.child(
                        h_flex()
                            .id(("du-ex-row", i))
                            .px_2p5()
                            .py_1p5()
                            .gap_2()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                                    .child(div().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(full_str)),
                            )
                            .child(act_btn(("du-ex-cp", i), "Copy Path").on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_s.clone()));
                            })))
                            .child(act_btn(("du-ex-sh", i), "Show in folder").on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(DiskEvent::ShowInFolder(show_p.clone()));
                            })))
                            .child(act_btn(("du-ex-rs", i), "Restore").on_click(cx.listener(move |v, _, _, cx| {
                                v.remove_excluded(i, cx);
                            }))),
                    );
                }
            }
            return v_flex()
                .size_full()
                .child(header)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(body)
                        .child(rf_ui::scrollbar::Scrollbar::vertical("du-excl-scroll", &self.excl_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                )
                .into_any_element();
        }

        // ---- list (FolderSizes-style columns + DiskRoot safety filter & badges)
        let classifier = self.classifier.clone();
        let filter = self.safety_filter;
        let filter_chip = |id: &'static str, label: &'static str, val: Option<Safety>| {
            let on = filter == val;
            div()
                .id(id)
                .px_1p5()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text))
                .when(!on, |d| d.text_color(p.text_tertiary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.safety_filter = val;
                    cx.notify();
                }))
                .child(label)
        };
        let show_tree = tab == Tab::Usage && self.usage_view == UsageViewMode::Tree;
        let list_header = v_flex()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.divider)
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_1()
                    .items_center()
                    .child(filter_chip("sf-all", "All", None))
                    .child(filter_chip("sf-green", "Safe", Some(Safety::Green)))
                    .child(filter_chip("sf-yellow", "Check", Some(Safety::Yellow)))
                    .child(filter_chip("sf-red", "Protected", Some(Safety::Red)))
                    .when(show_tree, |d| {
                        d.child(div().flex_1())
                            .child(
                                div()
                                    .id("du-tr-exp")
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
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        if let Some(tr) = v.tree.clone() {
                                            let mut stk = vec![v.cur];
                                            let mut added = 0usize;
                                            while let Some(nid) = stk.pop() {
                                                for cid in tr.children(nid) {
                                                    if tr.is_dir(cid) && !v.is_excluded(&tr.path(cid)) {
                                                        v.tree_expanded.insert(cid);
                                                        stk.push(cid);
                                                        added += 1;
                                                        if added >= 10_000 {
                                                            break;
                                                        }
                                                    }
                                                }
                                                if added >= 10_000 {
                                                    break;
                                                }
                                            }
                                            cx.notify();
                                        }
                                    }))
                                    .child("Expand All"),
                            )
                            .child(
                                div()
                                    .id("du-tr-col")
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
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.tree_expanded.clear();
                                        cx.notify();
                                    }))
                                    .child("Collapse All"),
                            )
                    }),
            )
            .child(
                h_flex()
                    .px_2()
                    .py_0p5()
                    .gap_2()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(div().flex_1().min_w_0().child("Name"))
                    .child(div().w(px(58.)).flex_shrink_0().text_right().child("Safety"))
                    .child(div().w(px(76.)).flex_shrink_0().text_right().child("Size"))
                    .child(div().w(px(64.)).flex_shrink_0().text_right().child("%"))
                    .child(div().w(px(54.)).flex_shrink_0().text_right().child("Files")),
            );
        let images = crate::look::LookManager::images(cx);
        let folder = t.path(cur);
        let mut list = v_flex().id("du-list").size_full().overflow_y_scroll().track_scroll(&self.list_scroll).p_1();
        let list_limit = if du_cfg.list_max_items == 0 { usize::MAX } else { du_cfg.list_max_items };
        for (i, &id) in self.kids.iter().take(list_limit).enumerate() {
            let w = t.weight(id, metric);
            let frac = w as f32 / total as f32;
            let cat = category_of(t, id);
            let is_dir = t.is_dir(id);
            let cls = classifier.classify(&t.path(id), is_dir);
            if let Some(want) = filter
                && cls.safety != Some(want)
            {
                continue;
            }
            let sel = self.selected.contains(&id);
            let real = images.update(cx, |c, cx| c.path_icon(folder.join(t.name(id)), cx));
            let hov = self.hover == Some(id);
            let safety_badge = cls.safety.map(|sv| {
                let col = match sv {
                    Safety::Green => rgb(0x3eb258),
                    Safety::Yellow => rgb(0xe4ae30),
                    Safety::Red => rgb(0xd64e48),
                };
                div().px_1().rounded(theme::RADIUS_SM).text_xs().text_color(col).flex_shrink_0().child(sv.short())
            });
            list = list.child(
                h_flex()
                    .id(("du-row", i))
                    .relative()
                    .h(theme::ROW_H)
                    .px_2()
                    .gap_2()
                    .items_center()
                    .flex_shrink_0()
                    .rounded(theme::RADIUS_SM)
                    .text_sm()
                    .cursor_pointer()
                    .when(sel, |d| d.bg(p.selection).child(theme::selection_pill(&p)))
                    .when(!sel && hov, |d| d.bg(p.hover))
                    .on_hover(cx.listener(move |v, on: &bool, _, cx| {
                        let want = on.then_some(id);
                        if *on && v.hover != want || !*on && v.hover == Some(id) {
                            v.hover = want;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| v.click(id, ev, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(id, window, cx)))
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(id, cx)))
                    .child(
                        check_box(("du-chk", i), sel, false, &p)
                            // (the press is the box's alone: the row under it would enter the folder)
                            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                v.toggle(id, cx);
                            }))
                            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    )
                    .child(match real {
                        Some(picture) => img(picture).size(px(16.)).flex_shrink_0().into_any_element(),
                        None => Icon::new(icons::icon_for(cat)).size(icon::MD).text_color(theme::kind_color(cat, p.dark)).into_any_element(),
                    })
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(t.name(id).to_string()))
                    .when_some(safety_badge, |d, b| d.child(b))
                    // (at least this wide: Arabic's "99.9 ميغابايت" needs more and would wrap into a second line)
                    .child(div().min_w(px(76.)).flex_shrink_0().text_right().whitespace_nowrap().text_color(p.text_secondary).child(format::size(w)))
                    .child(
                        div()
                            .w(px(64.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().h(px(4.)).flex_1().rounded_full().bg(p.pressed).child(div().h_full().rounded_full().bg(p.accent).w(relative(frac.clamp(0.0, 1.0)))))
                            .child(div().w(px(34.)).text_xs().text_right().text_color(p.text_tertiary).child(crate::i18n::pct(frac * 100.))),
                    )
                    .child(div().w(px(54.)).flex_shrink_0().text_xs().text_right().text_color(p.text_tertiary).when(is_dir, |d| d.child(count(t.files(id) as u64)))),
            );
        }
        let hidden = self.kids.len().saturating_sub(LIST_MAX);
        if hidden > 0 {
            list = list.child(div().px_2().py_1().text_xs().text_color(p.text_tertiary).child(format!("+{} {}", count(hidden as u64), t!("öğe daha"))));
        }
        if self.kids.is_empty() {
            list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child(t!("Bu klasör boş")));
        }

        // ---- the bar above the list: every row at once, and what is picked
        let picked = self.picked();
        let picked_weight: u64 = picked.iter().map(|&id| t.weight(id, metric)).sum();
        let shown = self.kids.len().min(LIST_MAX);
        let all = shown > 0 && self.kids.iter().take(LIST_MAX).all(|k| self.selected.contains(k));
        let any = !self.selected.is_empty();
        let select_bar = h_flex()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .text_sm()
            .child(
                check_box("du-chk-all", all, any && !all, &p).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, _: &MouseDownEvent, _, cx| if all { v.select_none(cx) } else { v.select_all(cx) }),
                ),
            )
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text_secondary).child(if any {
                format!("{}  ·  {}", crate::i18n::items_selected(picked.len()), format::size(picked_weight))
            } else {
                t!("Tümünü seç").to_string()
            }))
            .when(any, |d| {
                d.child(
                    h_flex()
                        .id("du-delete")
                        .px_2()
                        .py_0p5()
                        .gap_1()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.pressed)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .child(Icon::new(L::Trash).size(px(13.)))
                        .child(t!("Sil"))
                        .on_click(cx.listener(|v, _, _, cx| cx.emit(DiskEvent::Delete(v.selected_paths())))),
                )
            });

        // ---- treemap
        let (aw, ah) = (f32::from(self.area.width), f32::from(self.area.height));
        let hover = self.hover;
        let selected = self.selected.clone();
        let dark = p.dark;
        let accent = p.accent;
        // Derive a cohesive colorful palette from the active theme's accent hue + semantic kind colors.
        let tile_color = |id: u32, is_head: bool, lit: bool| -> Hsla {
            let hue_offsets = [0.0_f32, 0.08, 0.56, 0.72, 0.34, 0.16, 0.86, 0.44];
            let h = (accent.h + hue_offsets[(id as usize) % hue_offsets.len()]).rem_euclid(1.0);
            let s = if dark {
                if is_head { 0.52 } else { 0.42 }
            } else {
                if is_head { 0.58 } else { 0.46 }
            };
            let l = if dark {
                if is_head { 0.34 } else { 0.24 }
            } else {
                if is_head { 0.76 } else { 0.86 }
            };
            let a = if lit { 1.0 } else if is_head { 0.94 } else { 0.86 };
            hsla(h, s, l, a)
        };
        let cells: Vec<(u32, Rect, bool, bool)> = self.layout(aw, ah).iter().map(|c| (c.id, c.rect, c.head, c.nested)).collect();
        let t = self.tree.as_ref().expect("tree");
        let mut map = div().relative().size_full().overflow_hidden();
        // a folder's label is measured as it is drawn, to tell how much of "name  size  share" fits (issue 1217)
        let xs = px(f32::from(window.rem_size()) * 0.75);
        let style = window.text_style();
        let measure = |s: &str| f32::from(window.text_system().layout_line(s, xs, &[style.to_run(s.len())], None).width);
        for (i, &(id, r, head, nested)) in cells.iter().enumerate() {
            let is_dir = t.is_dir(id);
            let cat = category_of(t, id);
            let lit = hover == Some(id) || selected.contains(&id);
            let base = if is_dir {
                tile_color(id, head, lit)
            } else {
                let mut c = theme::kind_color(cat, dark);
                c.a = if lit { 1.0 } else { 0.86 };
                c
            };
            let mut cell = div()
                .id(("du-cell", i))
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                .rounded(px(if r.w > 14. && r.h > 14. { 4. } else { 1.5 }))
                .overflow_hidden()
                .bg(base)
                // every tile has its 1 px border, clear when it shows none: one added only under the pointer moved the text by a pixel
                // (a Discord report)
                .when(!head, |d| {
                    d.border_1().border_color(if lit {
                        p.text_secondary
                    } else if is_dir && !nested {
                        p.border
                    } else {
                        gpui::transparent_black()
                    })
                })
                .cursor_pointer()
                .on_hover(cx.listener(move |v, on: &bool, _, cx| {
                    let want = on.then_some(id);
                    if *on && v.hover != want || !*on && v.hover == Some(id) {
                        v.hover = want;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| v.click(id, ev, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(id, window, cx)))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(id, cx)));
            // a folder's body sits behind its children: only its strip and the empty part take
            // clicks, which is the same folder either way
            let label_color = if is_dir { p.text } else { gpui::white() };
            let weight = t.weight(id, metric);
            let share = || t.parent(id).and_then(|up| share_text(weight, t.weight(up, metric)));
            // a folder shows its size and share after its name as far as they fit, the share first to go (issue 1217); the strip is
            // semibold, measured in the regular weight, hence the slack
            let fits = |room: f32, share: Option<&str>| {
                let (name, size) = (measure(t.name(id)), measure(&format::size(weight)));
                label_parts(name + 4., size, share.map_or(f32::INFINITY, measure), 6., room)
            };
            if head {
                let share = share();
                let (_, with_share) = fits(r.w - 12., share.as_deref());
                cell = cell.px_1p5().flex().items_center().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(label_color).whitespace_nowrap().child(div().min_w_0().overflow_hidden().text_ellipsis().child(t.name(id).to_string()))
                    // (the size keeps its room: in a narrow column it was the part cut off, issue 1217)
                    .child(div().flex_shrink_0().ml_1p5().child(format::size(weight)))
                    .when_some(share.filter(|_| with_share), |d, s| d.child(div().flex_shrink_0().ml_1p5().opacity(0.7).child(s)));
            } else if !is_dir && r.w > 44. && r.h > 20. {
                // the size first and the name under it when there is room: a small tile showed a cut name and no size (issue 1217)
                let two = r.h > 36.;
                cell = cell
                    .p_1()
                    .text_xs()
                    .text_color(label_color)
                    .child(div().overflow_hidden().whitespace_nowrap().child(format::size(t.weight(id, metric))))
                    .when(two, |d| d.child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().opacity(0.85).child(t.name(id).to_string())));
            } else if is_dir && !head && !cells.iter().any(|&(i2, _, h2, _)| h2 && i2 == id) && r.w > 44. && r.h > 20. {
                // a folder without room for its children (or one inside another folder): its name, and its size and share when they fit
                // (issue 1217: a 40 px high folder read just "z")
                let share = share();
                let (with_size, with_share) = fits(r.w - 10., share.as_deref());
                cell = cell
                    .p_1()
                    .flex()
                    .items_start()
                    .text_xs()
                    .text_color(label_color)
                    .whitespace_nowrap()
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().child(t.name(id).to_string()))
                    .when(with_size, |d| d.child(div().flex_shrink_0().ml_1p5().child(format::size(weight))))
                    .when_some(share.filter(|_| with_share), |d, s| d.child(div().flex_shrink_0().ml_1p5().opacity(0.7).child(s)));
            }
            // every tile tells its name, size and share of its folder under the pointer, however small it is (issue 1217)
            // Keep the scan free to change in place. Only the hovered tile needs its text.
            let tree = Arc::downgrade(t);
            cell = cell.tooltip(move |_, cx| {
                let Some(t) = tree.upgrade() else { return cx.new(|_| gpui::EmptyView).into() };
                let tip = match t.parent(id).and_then(|up| share_text(weight, t.weight(up, metric))) {
                    Some(share) => format!("{}\n{}  ·  {share}", t.name(id), format::size(weight)),
                    None => format!("{}\n{}", t.name(id), format::size(weight)),
                };
                rf_ui::tooltip::text(tip, cx)
            });
            map = map.child(cell);
        }
        let this = cx.entity();
        let probe = canvas(
            move |bounds, window, cx| {
                let changed = this.update(cx, |v, cx| {
                    let ch = v.area != bounds.size;
                    if ch {
                        v.area = bounds.size;
                        cx.notify();
                    }
                    ch
                });
                if changed {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        // ---- footer: what is under the pointer + DiskRoot explanation
        let focus = hover.or(selected.last().copied()).unwrap_or(cur);
        let foot = {
            let path = t.path(focus);
            let cls = classifier.classify(&path, t.is_dir(focus));
            let mut s = format!("{}  ·  {}", path.to_string_lossy(), crate::rtl::size_after_name(&format::size(t.weight(focus, metric))));
            if t.is_dir(focus) {
                s.push_str(&format!("  ·  {}", format!("{} {}", count(t.files(focus) as u64), t!("dosya"))));
            }
            if cls.category != "Other" || cls.safety.is_some() {
                s.push_str(&format!("  ·  {} › {}", cls.category, cls.subcategory));
            }
            if let Some(sv) = cls.safety {
                s.push_str(&format!("  ·  {}", sv.label()));
            }
            if let Some(note) = cls.note {
                s.push_str(&format!("  —  {}", note));
            }
            if t.skipped() > 0 && focus == 0 {
                s.push_str(&format!("  ·  {} {}", t.skipped(), t!("klasör okunamadı")));
            }
            s
        };

        let show_list = tab != Tab::FolderMap && matches!(self.usage_view, UsageViewMode::Both | UsageViewMode::List);
        let show_map = tab == Tab::FolderMap || matches!(self.usage_view, UsageViewMode::Both | UsageViewMode::Map);

        let mut list_hdr = Some(list_header);
        let tree_view: Option<AnyElement> = show_tree.then(|| {
            let mut flat: Vec<(u32, usize)> = Vec::new();
            let mut stack: Vec<(u32, usize)> = Vec::new();
            let mut root_kids: Vec<u32> = t.children(cur).filter(|&id| !self.is_excluded(&t.path(id))).collect();
            root_kids.sort_by(|&a, &b| t.weight(b, metric).cmp(&t.weight(a, metric)));
            for id in root_kids.into_iter().rev() {
                stack.push((id, 0));
            }
            while let Some((id, depth)) = stack.pop() {
                flat.push((id, depth));
                if du_cfg.tree_max_rows > 0 && flat.len() >= du_cfg.tree_max_rows {
                    break;
                }
                if t.is_dir(id) && self.tree_expanded.contains(&id) {
                    let mut ch: Vec<u32> = t.children(id).filter(|&cid| !self.is_excluded(&t.path(cid))).collect();
                    ch.sort_by(|&a, &b| t.weight(b, metric).cmp(&t.weight(a, metric)));
                    for cid in ch.into_iter().rev() {
                        stack.push((cid, depth + 1));
                    }
                }
            }
            let mut rows = v_flex().id("du-tree-list").size_full().overflow_y_scroll().track_scroll(&self.tree_scroll).p_1().gap_0p5();
            for (i, (id, depth)) in flat.into_iter().enumerate() {
                let is_dir = t.is_dir(id);
                let expanded = is_dir && self.tree_expanded.contains(&id);
                let w = t.weight(id, metric);
                let pct = if total > 0 { (w as f64 * 100.0 / total as f64).round() as f32 } else { 0.0 };
                let bar_frac = if total > 0 { (w as f64 / total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let sel = self.selected.contains(&id);
                let name = t.name(id).to_string();
                let icon_col: Hsla = if is_dir { p.accent } else { p.text_secondary };
                let files_txt = if is_dir { count(t.files(id) as u64) } else { String::new() };
                let cls = self.classifier.classify(&t.path(id), is_dir);
                let safety_txt = cls.safety.map(|s| s.label()).unwrap_or("");
                let safety_col: Hsla = match cls.safety {
                    Some(Safety::Green) => rgb(0x3eb258).into(),
                    Some(Safety::Yellow) => rgb(0xd99b26).into(),
                    Some(Safety::Red) => rgb(0xd9534f).into(),
                    None => p.text_tertiary,
                };
                let bar_col: Hsla = if is_dir {
                    let mut c = p.accent;
                    c.a = 0.28;
                    c
                } else {
                    let mut c = p.text_secondary;
                    c.a = 0.20;
                    c
                };
                rows = rows.child(
                    h_flex()
                        .id(("du-tr", i))
                        .w_full()
                        .h(px(26.))
                        .px_2()
                        .pl(px(8.0 + depth as f32 * 16.0))
                        .gap_1p5()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .when(sel, |d| d.bg(p.selection))
                        .when(!sel, |d| d.hover(|s| s.bg(p.hover)))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, window, cx| v.context_menu(id, window, cx)))
                        .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _, _, cx| v.open_in_new_tab(id, cx)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.selected = vec![id];
                            if is_dir {
                                if !v.tree_expanded.remove(&id) {
                                    v.tree_expanded.insert(id);
                                }
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(14.))
                                .text_xs()
                                .text_color(p.text_tertiary)
                                .child(if is_dir { if expanded { "▾" } else { "▸" } } else { "" }),
                        )
                        .child(Icon::new(if is_dir { L::Folder } else { L::File }).size(px(14.)).text_color(icon_col))
                        .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                        .child(
                            div()
                                .w(px(110.))
                                .h(px(8.))
                                .flex_shrink_0()
                                .rounded(px(3.))
                                .bg(p.pressed)
                                .overflow_hidden()
                                .when(bar_frac > 0.0, |d| d.child(div().h_full().w(relative(bar_frac)).bg(bar_col))),
                        )
                        .child(div().w(px(58.)).flex_shrink_0().text_xs().text_color(safety_col).child(safety_txt))
                        .child(div().w(px(84.)).flex_shrink_0().text_right().text_xs().text_color(p.text_secondary).child(format::size(w)))
                        .child(div().w(px(46.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(crate::i18n::pct(pct)))
                        .child(div().w(px(56.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(files_txt)),
                );
            }
            let hdr = list_hdr.take().unwrap();
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(hdr)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(rows)
                        .child(rf_ui::scrollbar::Scrollbar::vertical("du-tree-scroll", &self.tree_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                )
                .into_any_element()
        });

        let exp_main = export_bar("du-exp-main", self.report_export_status.as_deref(), cx);
        v_flex()
            .size_full()
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|v, _: &MouseDownEvent, _, cx| if v.can_back() { v.back(cx); cx.stop_propagation(); }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|v, _: &MouseDownEvent, _, cx| if v.can_forward() { v.forward(cx); cx.stop_propagation(); }))
            .child(header)
            .child(exp_main)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .when(show_list, |d| {
                        let pane = v_flex()
                            .h_full()
                            .when_some(list_hdr.take(), |p, h| p.child(h))
                            .child(select_bar)
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(list)
                                    .child(rf_ui::scrollbar::Scrollbar::vertical("du-list-scroll", &self.list_scroll, rf_ui::scrollbar::ScrollbarMode::Always)),
                            );
                        if show_map {
                            d.on_drag_move(cx.listener(|v, e: &DragMoveEvent<ListResize>, _, cx| {
                                let wanted = f32::from(e.event.position.x - e.bounds.left());
                                let most = (f32::from(e.bounds.size.width) - MAP_MIN_W).max(LIST_MIN_W);
                                let width = wanted.clamp(LIST_MIN_W, most).round();
                                if v.list_width != Some(width) {
                                    v.list_width = Some(width);
                                    cx.notify();
                                }
                            }))
                            .on_drop(cx.listener(|v, _: &ListResize, _, cx| {
                                if let Some(width) = v.list_width.take() {
                                    crate::settings::update(cx, |s| s.disk_list_width = width);
                                }
                            }))
                            .child(pane.w(px(self.list_width.unwrap_or(cx.global::<crate::settings::Settings>().disk_list_width))).flex_shrink_0().border_r_1().border_color(p.divider))
                            .child(
                                div()
                                    .id("du-divider")
                                    .w(px(5.))
                                    .ml(px(-3.))
                                    .flex_shrink_0()
                                    .h_full()
                                    .cursor_col_resize()
                                    .hover(|s| s.bg(p.accent))
                                    .on_drag(ListResize, |_, _, _, cx| cx.new(|_| ListGhost)),
                            )
                        } else {
                            d.child(pane.flex_1().min_w_0())
                        }
                    })
                    .when_some(tree_view, |d, tv| d.child(tv))
                    .when(show_map, |d| {
                        d.child(div().relative().flex_1().min_w_0().h_full().p_2().child(div().relative().size_full().child(probe).child(map)))
                    }),
            )
            .child({
                let foot_path = t.path(focus).to_string_lossy().into_owned();
                let foot_share = if total > 0 {
                    format!("{:.1}% of folder", t.weight(focus, metric) as f64 * 100.0 / total as f64)
                } else {
                    String::new()
                };
                let copy_foot = foot_path.clone();
                let foot_btn = |id: &'static str, label: &'static str| {
                    div()
                        .id(id)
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
                        .child(label)
                };
                h_flex()
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(p.divider)
                    .bg(p.window_bg)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(foot),
                    )
                    .when(!foot_share.is_empty(), |d| {
                        d.child(div().text_xs().text_color(p.text_tertiary).whitespace_nowrap().child(foot_share))
                    })
                    .child(foot_btn("du-ft-copy", "Copy Path").on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_foot.clone()));
                    })))
                    .child(foot_btn("du-ft-show", "Show in folder").on_click(cx.listener(move |v, _, _, cx| {
                        v.show_in_folder(focus, cx);
                    })))
                    .when(focus != cur, |d| {
                        d.child(foot_btn("du-ft-excl", "Exclude").on_click(cx.listener(move |v, _, _, cx| {
                            v.exclude_item(focus, cx);
                        })))
                        .child(foot_btn("du-ft-del", "Delete").on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(tr) = v.tree.as_ref() {
                                cx.emit(DiskEvent::Delete(vec![tr.path(focus)]));
                            }
                        })))
                    })
            })
            .into_any_element()
    }
}

impl DiskUsageView {
    fn render_scanning(&self, p: &Palette) -> impl IntoElement {
        let (entries, bytes) = self.progress;
        let secs = self.started.elapsed().as_secs();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Icon::new(L::ChartPie).size(px(40.)).text_color(p.accent))
            .child(div().text_color(p.text).child(t!("Disk kullanımı hesaplanıyor…")))
            .child(div().text_sm().text_color(p.text_secondary).child(format!("{} {} · {} · {} s", count(entries), t!("öğe"), format::size(bytes), secs)))
            .child(div().text_xs().text_color(p.text_tertiary).child(t!("Sekmeyi kapatmak taramayı durdurur")))
    }
}

/// Which of a folder label's size and share fit in `room` px after its name (widths in px, `gap` before each): the size when the
/// name and it fit, the share only when all three do; a label too short for the size keeps just the name (issue 1217). Pure.
fn label_parts(name: f32, size: f32, share: f32, gap: f32, room: f32) -> (bool, bool) {
    let with_size = name + gap + size;
    let size_fits = with_size <= room;
    (size_fits, size_fits && with_size + gap + share <= room)
}

/// The share `part` has of `whole`, for a tile's tooltip: whole percents written as the list beside writes them (`i18n::pct`), and
/// "<1%" for a sliver that would read 0%.
fn share_text(part: u64, whole: u64) -> Option<String> {
    if whole == 0 {
        return None;
    }
    let pct = part as f64 * 100.0 / whole as f64;
    Some(if part > 0 && pct < 1.0 { format!("<{}", crate::i18n::pct(1.0)) } else { crate::i18n::pct(pct.round() as f32) })
}

#[cfg(test)]
mod share_tests {
    #[test]
    fn a_tile_share_is_in_whole_percents_and_a_sliver_is_not_zero() {
        use super::share_text;
        use crate::i18n::pct;
        assert_eq!(share_text(9, 100), Some(pct(9.0)));
        assert_eq!(share_text(1, 1000), Some(format!("<{}", pct(1.0))));
        assert_eq!(share_text(0, 1000), Some(pct(0.0)));
        assert_eq!(share_text(5, 5), Some(pct(100.0)));
        assert_eq!(share_text(994, 1000), Some(pct(99.0)), "rounded, not cut");
        assert_eq!(share_text(5, 0), None);
    }

    #[test]
    fn a_folder_label_drops_the_share_then_the_size_and_keeps_the_name() {
        use super::label_parts;
        // name 20, size 40, share 20, gaps 6: name+size needs 66, all three 92
        assert_eq!(label_parts(20., 40., 20., 6., 200.), (true, true));
        assert_eq!(label_parts(20., 40., 20., 6., 92.), (true, true), "exactly enough");
        assert_eq!(label_parts(20., 40., 20., 6., 91.), (true, false));
        assert_eq!(label_parts(20., 40., 20., 6., 66.), (true, false));
        assert_eq!(label_parts(20., 40., 20., 6., 65.), (false, false), "too short for both keeps the name");
        assert_eq!(label_parts(20., 40., f32::INFINITY, 6., 1000.), (true, false), "no share to show");
    }
}
