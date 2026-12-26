//! Disk usage's Duplicates tab (issue 1378): files with the same content under the folder the Usage tab shows. The search is
//! [`rf_win::duplicates`] (size, then the first 64 KB, then the whole file); it starts only from the button, as it reads files,
//! and closing the tab stops it. Includes Scan List, Exclude List, Results with Smart Select (SmartMark), Processing actions
//! (Move / Zip / Delete Marked with Recycle Bin & Permanent Delete), Processing Options, and a bottom Inspector panel
//! (File Preview, File Properties, File Report).

use std::collections::{BTreeMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::dupes_config::{
    BottomTab, DuplicateOptions, LinkKind, ProcessAction, relative_subpath, unique_dest_path,
};
use rf_core::format;
use rf_win::duplicates::{Dup, DupScan, Outcome, Phase};

use crate::disk_usage::{DiskEvent, DiskUsageView};
use crate::fluent_menu::{self, Item, Menu, MenuIcon};
use crate::t;
use crate::theme::{self, Palette};

const ROW_H: f32 = 30.;

enum State {
    /// Before a search (or after a cancelled one).
    Idle,
    Searching { scan: DupScan, folder: PathBuf, started: Instant },
    Done { folder: PathBuf, out: Outcome },
}

/// A line of the results: a group's heading, or one of its files.
#[derive(Clone, Copy)]
enum Row {
    Head(usize),
    File(usize, usize),
}

/// Sub-tab inside Duplicate Search: manage Scan List, Exclude List, and Results separately.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum DupSubTab {
    ScanList,
    ExcludeList,
    #[default]
    Results,
}

#[derive(Clone, Debug)]
struct FilePropsInfo {
    path: PathBuf,
    size: u64,
    wasted: u64,
    copies: usize,
    created: Option<u64>,
    modified: Option<u64>,
    accessed: Option<u64>,
    owner: String,
    readonly: bool,
    hidden: bool,
    system: bool,
    archive: bool,
    protected: bool,
    links: Vec<PathBuf>,
    siblings: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
enum PreviewContent {
    Image { path: PathBuf, dims: String },
    Text { path: PathBuf, text: String, truncated: bool },
    Other { path: PathBuf, ext: String, size: u64, modified: u64 },
}

#[derive(Clone, Debug)]
struct TypeStatRow {
    label: String,
    groups: usize,
    files: usize,
    total_bytes: u64,
    wasted_bytes: u64,
}

#[derive(Clone, Debug)]
struct TopGroupRow {
    group_idx: usize,
    sample_name: String,
    copies: usize,
    file_size: u64,
    wasted_bytes: u64,
}

#[derive(Clone, Debug)]
struct OwnerStatRow {
    owner: String,
    files: usize,
    total_bytes: u64,
    wasted_bytes: u64,
}

#[derive(Clone, Debug, Default)]
struct ReportData {
    types: Vec<TypeStatRow>,
    top_groups: Vec<TopGroupRow>,
    owners: Vec<OwnerStatRow>,
    total_wasted: u64,
    total_files: usize,
}

pub struct DupesView {
    parent: WeakEntity<DiskUsageView>,
    sub_tab: DupSubTab,
    state: State,
    /// Per group, per file: ticked for processing.
    ticks: Vec<Vec<bool>>,
    /// Files explicitly locked as Kept so Smart Select never marks them.
    locked: HashSet<PathBuf>,
    rows: Vec<Row>,
    scroll: UniformListScrollHandle,
    /// Currently focused row for Preview / Properties / navigation.
    focused: Option<(usize, usize)>,
    /// Last navigated row index in `self.rows`.
    nav_row: Option<usize>,
    /// Expandable Pic 4 Processing Options panel inside the Results view.
    show_options_panel: bool,
    /// Bottom Inspector panel state.
    show_bottom_panel: bool,
    bottom_tab: BottomTab,
    props_cache: Option<FilePropsInfo>,
    props_loading: bool,
    preview_cache: Option<PreviewContent>,
    preview_loading: bool,
    report_cache: Option<ReportData>,
    report_loading: bool,
    /// Inputs for Exclude List (created lazily when Exclude List tab is opened).
    exclude_pattern_input: Option<Entity<InputState>>,
    exclude_ext_input: Option<Entity<InputState>>,
    /// One line on what the last action did.
    note: Option<String>,
    /// A batch operation (check / move / zip / delete) is running.
    checking: bool,
    /// Copies of these results were processed.
    moved: bool,
    _poll: Option<Task<()>>,
}

impl EventEmitter<DiskEvent> for DupesView {}

impl DupesView {
    pub fn new(parent: WeakEntity<DiskUsageView>) -> Self {
        let cfg = crate::settings::app_dir()
            .as_deref()
            .map(DuplicateOptions::load)
            .unwrap_or_default();
        Self {
            parent,
            sub_tab: DupSubTab::ScanList,
            state: State::Idle,
            ticks: Vec::new(),
            locked: HashSet::new(),
            rows: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            focused: None,
            nav_row: None,
            show_options_panel: false,
            show_bottom_panel: cfg.inspector.show_bottom_panel,
            bottom_tab: cfg.inspector.default_bottom_tab,
            props_cache: None,
            props_loading: false,
            preview_cache: None,
            preview_loading: false,
            report_cache: None,
            report_loading: false,
            exclude_pattern_input: None,
            exclude_ext_input: None,
            note: None,
            checking: false,
            moved: false,
            _poll: None,
        }
    }

    fn ensure_exclude_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.exclude_pattern_input.is_none() {
            self.exclude_pattern_input = Some(cx.new(|cx| InputState::new(window, cx).placeholder("e.g. *.tmp, node_modules, thumbs.db")));
        }
        if self.exclude_ext_input.is_none() {
            self.exclude_ext_input = Some(cx.new(|cx| InputState::new(window, cx).placeholder("e.g. .tmp, .log, .bak")));
        }
    }

    fn load_opts() -> DuplicateOptions {
        crate::settings::app_dir()
            .as_deref()
            .map(DuplicateOptions::load)
            .unwrap_or_default()
    }

    fn update_opts<F: FnOnce(&mut DuplicateOptions)>(f: F) {
        if let Some(dir) = crate::settings::app_dir() {
            let mut o = DuplicateOptions::load(&dir);
            f(&mut o);
            o.save(&dir);
        }
    }

    fn browse_add_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Add folders or files to Duplicate Scan List".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                Self::update_opts(|opts| {
                    for p in paths {
                        let s = p.to_string_lossy().into_owned();
                        if !opts.scan_folders.contains(&s) {
                            opts.scan_folders.push(s);
                        }
                    }
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn browse_add_exclude_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Exclude folders from Duplicate Search".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                Self::update_opts(|opts| {
                    for p in paths {
                        let s = p.to_string_lossy().into_owned();
                        if !opts.exclude.folders.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
                            opts.exclude.folders.push(s);
                        }
                    }
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn browse_move_dest(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select destination folder for moved duplicates".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let s = p.to_string_lossy().into_owned();
                    Self::update_opts(|opts| {
                        opts.processing.move_dest = s;
                    });
                    let _ = this.update(cx, |_, cx| cx.notify());
                }
            }
        })
        .detach();
    }

    fn browse_zip_dest(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            Some("duplicates.zip"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                let s = p.to_string_lossy().into_owned();
                Self::update_opts(|opts| {
                    opts.processing.zip_dest = s;
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn browse_log_dest(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            Some("duplicates_processing.log"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                let s = p.to_string_lossy().into_owned();
                Self::update_opts(|opts| {
                    opts.processing.log_path = s;
                    opts.processing.log_enabled = true;
                });
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn min_bytes(cx: &App) -> u64 {
        cx.global::<crate::settings::Settings>().duplicates_min_mb as u64 * 1024 * 1024
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some((tree, under, folder)) = self.parent.upgrade().and_then(|p| p.read(cx).search_target()) else { return };
        self.sub_tab = DupSubTab::Results;
        self.state = State::Searching { scan: DupScan::start(tree, under, Self::min_bytes(cx)), folder, started: Instant::now() };
        self.note = None;
        self.moved = false;
        self.ticks.clear();
        self.rows.clear();
        self.focused = None;
        self.nav_row = None;
        self.props_cache = None;
        self.preview_cache = None;
        self.report_cache = None;
        self._poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let Ok(done) = this.update(cx, |v, cx| {
                    let State::Searching { scan, folder, .. } = &v.state else { return true };
                    let Some(mut out) = scan.take() else {
                        cx.notify();
                        return false;
                    };
                    let folder = folder.clone();
                    if out.cancelled {
                        v.state = State::Idle;
                        v.note = Some(t!("Arama durduruldu.").to_string());
                    } else {
                        // Apply Exclude List rules before building groups/ticks.
                        let opts = Self::load_opts();
                        let excluded_files = apply_exclude_rules(&mut out, &opts.exclude);
                        v.ticks = out.groups.iter().map(|g| spare_system(&g.files, keep_newest(&g.files))).collect();
                        v.state = State::Done { folder, out };
                        v.rebuild_rows();
                        if excluded_files > 0 {
                            v.note = Some(format!("Excluded {excluded_files} file(s) using Exclude List rules."));
                        }
                        if v.show_bottom_panel && v.bottom_tab == BottomTab::Report {
                            v.compute_report(cx);
                        }
                        // Focus first file automatically so preview/properties are populated.
                        if let Some(Row::File(gi, fi)) = v.rows.iter().copied().find(|r| matches!(r, Row::File(_, _))) {
                            v.focus_file(gi, fi, cx);
                        }
                    }
                    cx.notify();
                    true
                }) else {
                    return;
                };
                if done {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let State::Searching { scan, .. } = &self.state {
            scan.cancel();
        }
        self._poll = None;
        self.state = State::Idle;
        self.note = Some(t!("Arama durduruldu.").to_string());
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        if let State::Done { out, .. } = &self.state {
            for (gi, g) in out.groups.iter().enumerate() {
                self.rows.push(Row::Head(gi));
                self.rows.extend((0..g.files.len()).map(|fi| Row::File(gi, fi)));
            }
        }
    }

    fn outcome(&self) -> Option<&Outcome> {
        match &self.state {
            State::Done { out, .. } => Some(out),
            _ => None,
        }
    }

    fn toggle(&mut self, gi: usize, fi: usize, cx: &mut Context<Self>) {
        let ensure_one = Self::load_opts().ensure_one_unmarked;
        let Some(t) = self.ticks.get_mut(gi) else { return };
        if t[fi] {
            t[fi] = false;
        } else if !ensure_one || may_tick(t, fi) {
            t[fi] = true;
            if !ensure_one && !may_tick(t, fi) {
                self.note = Some("Warning: all copies of this group are now marked.".to_string());
            }
        } else {
            self.note = Some(t!("Her dosyanın bir kopyası kalır: sonuncusu işaretlenemez.").to_string());
        }
        cx.notify();
    }

    fn focus_file(&mut self, gi: usize, fi: usize, cx: &mut Context<Self>) {
        self.focused = Some((gi, fi));
        self.nav_row = self.rows.iter().position(|r| matches!(r, Row::File(g, f) if *g == gi && *f == fi));
        if self.show_bottom_panel {
            match self.bottom_tab {
                BottomTab::Preview => self.load_preview(gi, fi, cx),
                BottomTab::Properties => self.load_props(gi, fi, cx),
                BottomTab::Report => {
                    if self.report_cache.is_none() && !self.report_loading {
                        self.compute_report(cx);
                    }
                }
            }
        }
        cx.notify();
    }

    fn load_preview(&mut self, gi: usize, fi: usize, cx: &mut Context<Self>) {
        let Some(out) = self.outcome() else { return };
        let Some(g) = out.groups.get(gi) else { return };
        let Some(d) = g.files.get(fi) else { return };
        let path = d.path.clone();
        let size = g.size;
        let modified = d.modified;
        let cfg = Self::load_opts().inspector;
        self.preview_loading = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let content = cx
                .background_spawn(async move {
                    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "tif" | "tiff");
                    let is_txt = matches!(
                        ext.as_str(),
                        "txt" | "md" | "markdown" | "log" | "json" | "xml" | "yml" | "yaml" | "toml" | "ini" | "cfg" | "conf" | "csv" | "tsv" | "rs" | "py" | "js" | "ts" | "html" | "htm" | "css" | "sql" | "sh" | "ps1" | "bat"
                    );
                    if is_img && cfg.preview_images {
                        let dims = image::image_dimensions(&path)
                            .map(|(w, h)| format!("{w} × {h}"))
                            .unwrap_or_else(|_| "unknown".to_string());
                        PreviewContent::Image { path, dims }
                    } else if is_txt && cfg.preview_text {
                        let cap = (cfg.preview_text_kb.max(1) as usize) * 1024;
                        let mut buf = vec![0u8; cap + 1];
                        let n = std::fs::File::open(&path)
                            .and_then(|mut f| std::io::Read::read(&mut f, &mut buf))
                            .unwrap_or(0);
                        let truncated = n > cap;
                        buf.truncate(n.min(cap));
                        let text = String::from_utf8_lossy(&buf).into_owned();
                        PreviewContent::Text { path, text, truncated }
                    } else {
                        PreviewContent::Other { path, ext, size, modified }
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.preview_loading = false;
                v.preview_cache = Some(content);
                cx.notify();
            });
        })
        .detach();
    }

    fn load_props(&mut self, gi: usize, fi: usize, cx: &mut Context<Self>) {
        let Some(out) = self.outcome() else { return };
        let Some(g) = out.groups.get(gi) else { return };
        let Some(d) = g.files.get(fi) else { return };
        let path = d.path.clone();
        let size = g.size;
        let wasted = g.wasted();
        let copies = g.files.len();
        let protected = d.protected;
        let links = d.links.clone();
        let siblings: Vec<PathBuf> = g.files.iter().map(|x| x.path.clone()).collect();
        self.props_loading = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let info = cx
                .background_spawn(async move {
                    let meta = std::fs::metadata(&path).ok();
                    let created = meta.as_ref().and_then(|m| m.created().ok()).and_then(sys_time_ms);
                    let modified = meta.as_ref().and_then(|m| m.modified().ok()).and_then(sys_time_ms);
                    let accessed = meta.as_ref().and_then(|m| m.accessed().ok()).and_then(sys_time_ms);
                    let (readonly, hidden, system, archive) = file_attrs(&path);
                    let owner = rf_win::folderanalyze::permissions::read_item_security(&path)
                        .map(|(o, _, _)| o)
                        .unwrap_or_else(|_| "Unknown".to_string());
                    FilePropsInfo {
                        path,
                        size,
                        wasted,
                        copies,
                        created,
                        modified,
                        accessed,
                        owner,
                        readonly,
                        hidden,
                        system,
                        archive,
                        protected,
                        links,
                        siblings,
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.props_loading = false;
                v.props_cache = Some(info);
                cx.notify();
            });
        })
        .detach();
    }

    fn compute_report(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.outcome() else { return };
        let groups: Vec<(u64, Vec<PathBuf>)> = out
            .groups
            .iter()
            .map(|g| (g.size, g.files.iter().map(|d| d.path.clone()).collect()))
            .collect();
        let cfg = Self::load_opts().inspector;
        self.report_loading = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let data = cx
                .background_spawn(async move {
                    build_report(&groups, cfg.report_top_files_limit, cfg.report_top_owners_limit, cfg.report_resolve_owners)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.report_loading = false;
                v.report_cache = Some(data);
                cx.notify();
            });
        })
        .detach();
    }

    fn export_report_csv(&mut self, cx: &mut Context<Self>) {
        let Some(rep) = self.report_cache.clone() else {
            self.note = Some("Open File Report first to generate statistics.".to_string());
            cx.notify();
            return;
        };
        let rx = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            Some("duplicate_report.csv"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let res = cx
                    .background_spawn(async move {
                        let mut buf = String::from("Section,Name,Groups,Files,TotalBytes,WastedBytes\n");
                        for t in &rep.types {
                            buf.push_str(&format!("FileType,\"{}\",{},{},{},{}\n", t.label.replace('"', "\"\""), t.groups, t.files, t.total_bytes, t.wasted_bytes));
                        }
                        for g in &rep.top_groups {
                            buf.push_str(&format!("TopGroup,\"{}\",1,{},{},{}\n", g.sample_name.replace('"', "\"\""), g.copies, g.file_size * g.copies as u64, g.wasted_bytes));
                        }
                        for o in &rep.owners {
                            buf.push_str(&format!("Owner,\"{}\",0,{},{},{}\n", o.owner.replace('"', "\"\""), o.files, o.total_bytes, o.wasted_bytes));
                        }
                        std::fs::write(&dest, buf).map(|_| dest)
                    })
                    .await;
                let _ = this.update(cx, |v, cx| {
                    v.note = Some(match res {
                        Ok(p) => format!("Report exported to {}", p.display()),
                        Err(e) => format!("Export failed: {e}"),
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn keep_all(&mut self, newest: bool, cx: &mut Context<Self>) {
        if let State::Done { out, .. } = &self.state {
            self.ticks = out
                .groups
                .iter()
                .map(|g| spare_system(&g.files, if newest { keep_newest(&g.files) } else { keep_oldest(&g.files) }))
                .collect();
            self.note = None;
            cx.notify();
        }
    }

    fn apply_smart_rule(&mut self, rule: SmartRule, cx: &mut Context<Self>) {
        // Async rules that read extra filesystem metadata (Created/Accessed timestamps or image dimensions).
        if matches!(
            rule,
            SmartRule::OldestCreated
                | SmartRule::OldestAccessed
                | SmartRule::NewestCreated
                | SmartRule::NewestAccessed
                | SmartRule::ImgLowestRes
                | SmartRule::ImgHighestRes
        ) {
            self.apply_smart_rule_async(rule, cx);
            return;
        }
        let ensure_one = Self::load_opts().ensure_one_unmarked;
        let State::Done { out, .. } = &self.state else { return };
        let new_ticks: Vec<Vec<bool>> = out
            .groups
            .iter()
            .zip(self.ticks.iter())
            .map(|(g, cur)| {
                let mut t = apply_rule_to_group(&g.files, g.size, cur, rule);
                if ensure_one && g.files.len() > 1 && t.iter().all(|&x| x) {
                    t[0] = false;
                }
                for (d, on) in g.files.iter().zip(t.iter_mut()) {
                    if self.locked.contains(&d.path) {
                        *on = false;
                    }
                }
                spare_system(&g.files, t)
            })
            .collect();
        self.ticks = new_ticks;
        self.note = Some(format!("Applied Smart Select: {}", rule.label()));
        cx.notify();
    }

    fn apply_smart_rule_async(&mut self, rule: SmartRule, cx: &mut Context<Self>) {
        let Some(out) = self.outcome() else { return };
        let paths: Vec<Vec<PathBuf>> = out.groups.iter().map(|g| g.files.iter().map(|d| d.path.clone()).collect()).collect();
        let ensure_one = Self::load_opts().ensure_one_unmarked;
        self.note = Some(format!("Applying Smart Select: {}…", rule.label()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picks: Vec<Vec<bool>> = cx
                .background_spawn(async move {
                    paths
                        .iter()
                        .map(|group| {
                            let n = group.len();
                            if n == 0 {
                                return Vec::new();
                            }
                            let keep_idx = match rule {
                                SmartRule::OldestCreated => (0..n)
                                    .max_by_key(|&i| std::fs::metadata(&group[i]).and_then(|m| m.created()).ok().and_then(sys_time_ms).unwrap_or(0))
                                    .unwrap_or(0),
                                SmartRule::NewestCreated => (0..n)
                                    .min_by_key(|&i| std::fs::metadata(&group[i]).and_then(|m| m.created()).ok().and_then(sys_time_ms).unwrap_or(u64::MAX))
                                    .unwrap_or(0),
                                SmartRule::OldestAccessed => (0..n)
                                    .max_by_key(|&i| std::fs::metadata(&group[i]).and_then(|m| m.accessed()).ok().and_then(sys_time_ms).unwrap_or(0))
                                    .unwrap_or(0),
                                SmartRule::NewestAccessed => (0..n)
                                    .min_by_key(|&i| std::fs::metadata(&group[i]).and_then(|m| m.accessed()).ok().and_then(sys_time_ms).unwrap_or(u64::MAX))
                                    .unwrap_or(0),
                                SmartRule::ImgLowestRes => (0..n)
                                    .max_by_key(|&i| image::image_dimensions(&group[i]).map(|(w, h)| w as u64 * h as u64).unwrap_or(0))
                                    .unwrap_or(0),
                                SmartRule::ImgHighestRes => (0..n)
                                    .min_by_key(|&i| image::image_dimensions(&group[i]).map(|(w, h)| w as u64 * h as u64).unwrap_or(u64::MAX))
                                    .unwrap_or(0),
                                _ => 0,
                            };
                            (0..n).map(|i| i != keep_idx).collect()
                        })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if let State::Done { out, .. } = &v.state {
                    v.ticks = out
                        .groups
                        .iter()
                        .zip(picks.into_iter())
                        .map(|(g, mut t)| {
                            if ensure_one && g.files.len() > 1 && t.iter().all(|&x| x) {
                                t[0] = false;
                            }
                            spare_system(&g.files, t)
                        })
                        .collect();
                    v.note = Some(format!("Applied Smart Select: {}", rule.label()));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn mark_in_search_path(&mut self, prefix: &Path, mark: bool, cx: &mut Context<Self>) {
        let ensure_one = Self::load_opts().ensure_one_unmarked;
        let pref_low = prefix.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
        let State::Done { out, .. } = &self.state else { return };
        for (g, t) in out.groups.iter().zip(self.ticks.iter_mut()) {
            for (d, on) in g.files.iter().zip(t.iter_mut()) {
                let p_low = d.path.to_string_lossy().to_ascii_lowercase();
                if p_low == pref_low || p_low.starts_with(&format!("{pref_low}\\")) || p_low.starts_with(&format!("{pref_low}/")) {
                    *on = mark;
                }
            }
            if ensure_one && g.files.len() > 1 && t.iter().all(|&x| x) {
                t[0] = false;
            }
            *t = spare_system(&g.files, t.clone());
        }
        self.note = Some(format!(
            "{} files under {}",
            if mark { "Marked" } else { "Unmarked" },
            prefix.display()
        ));
        cx.notify();
    }

    fn prompt_mark_matching_paths(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        crate::prompt::show(
            "Mark Matching File Paths",
            Some("Enter a substring or wildcard (* and ?) to mark matching duplicate paths:".to_string()),
            Some((String::new(), "e.g. *backup* or \\temp\\ or *.jpg".to_string())),
            vec![
                crate::prompt::Button::new("Mark Matching", crate::prompt::Kind::Primary, move |val, _, cx| {
                    if let Some(pat) = val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                        let _ = me.update(cx, |v, cx| v.mark_matching_paths(&pat, cx));
                    }
                    Ok(())
                }),
                crate::prompt::Button::cancel(),
            ],
            window,
            cx,
        );
    }

    fn mark_matching_paths(&mut self, pattern: &str, cx: &mut Context<Self>) {
        let ensure_one = Self::load_opts().ensure_one_unmarked;
        let pat_low = pattern.to_ascii_lowercase();
        let has_wild = pattern.contains(['*', '?']);
        let State::Done { out, .. } = &self.state else { return };
        let mut matched = 0usize;
        for (g, t) in out.groups.iter().zip(self.ticks.iter_mut()) {
            for (d, on) in g.files.iter().zip(t.iter_mut()) {
                let ps = d.path.to_string_lossy();
                let hit = if has_wild {
                    rf_core::folderanalyze::dupes_config::glob_match(pattern, &ps, false)
                } else {
                    ps.to_ascii_lowercase().contains(&pat_low)
                };
                if hit {
                    *on = true;
                    matched += 1;
                }
            }
            if ensure_one && g.files.len() > 1 && t.iter().all(|&x| x) {
                t[0] = false;
            }
            *t = spare_system(&g.files, t.clone());
        }
        self.note = Some(format!("Matched and marked {matched} path(s) for '{pattern}'."));
        cx.notify();
    }

    fn navigate_marked(&mut self, forward: bool, cx: &mut Context<Self>) {
        let total = self.rows.len();
        if total == 0 {
            return;
        }
        let start = self.nav_row.unwrap_or(if forward { 0 } else { total.saturating_sub(1) });
        for step in 1..=total {
            let idx = if forward { (start + step) % total } else { (start + total - step) % total };
            if let Row::File(gi, fi) = self.rows[idx] {
                if self.ticks.get(gi).and_then(|t| t.get(fi)).copied().unwrap_or(false) {
                    self.nav_row = Some(idx);
                    self.focused = Some((gi, fi));
                    self.scroll.scroll_to_item(idx, ScrollStrategy::Center);
                    if self.show_bottom_panel {
                        match self.bottom_tab {
                            BottomTab::Preview => self.load_preview(gi, fi, cx),
                            BottomTab::Properties => self.load_props(gi, fi, cx),
                            BottomTab::Report => {}
                        }
                    }
                    cx.notify();
                    return;
                }
            }
        }
        self.note = Some("No marked duplicates to navigate to.".to_string());
        cx.notify();
    }

    fn navigate_group(&mut self, which: GroupNav, cx: &mut Context<Self>) {
        let heads: Vec<(usize, usize)> = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(ri, r)| match r {
                Row::Head(gi) => Some((ri, *gi)),
                _ => None,
            })
            .collect();
        if heads.is_empty() {
            return;
        }
        let cur_gi = self.focused.map(|(g, _)| g).unwrap_or(0);
        let pos = heads.iter().position(|(_, gi)| *gi == cur_gi).unwrap_or(0);
        let target_pos = match which {
            GroupNav::First => 0,
            GroupNav::Last => heads.len() - 1,
            GroupNav::Next => (pos + 1) % heads.len(),
            GroupNav::Prev => (pos + heads.len() - 1) % heads.len(),
        };
        let (row_idx, gi) = heads[target_pos];
        self.nav_row = Some(row_idx);
        self.focused = Some((gi, 0));
        self.scroll.scroll_to_item(row_idx, ScrollStrategy::Top);
        cx.notify();
    }

    fn jump_to_group(&mut self, gi: usize, cx: &mut Context<Self>) {
        if let Some(row_idx) = self.rows.iter().position(|r| matches!(r, Row::Head(g) if *g == gi)) {
            self.nav_row = Some(row_idx);
            self.focused = Some((gi, 0));
            self.scroll.scroll_to_item(row_idx, ScrollStrategy::Top);
            cx.notify();
        }
    }

    fn smart_select_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let opts = Self::load_opts();
        let ensure_one = opts.ensure_one_unmarked;
        let rule_item = |label: &'static str, rule: SmartRule| {
            let me = me.clone();
            Item::action(label, MenuIcon::None, move |_, cx| {
                let _ = me.update(cx, |v, cx| v.apply_smart_rule(rule, cx));
            })
        };

        // Gather search paths (current scanned folder + queued scan_folders).
        let mut search_paths: Vec<PathBuf> = Vec::new();
        if let State::Done { folder, .. } = &self.state {
            search_paths.push(folder.clone());
        }
        for s in &opts.scan_folders {
            let pb = PathBuf::from(s);
            if !search_paths.iter().any(|x| x.to_string_lossy().eq_ignore_ascii_case(s)) {
                search_paths.push(pb);
            }
        }
        let mark_in_items: Vec<Item> = if search_paths.is_empty() {
            vec![Item::action("(no search paths)", MenuIcon::None, |_, _| {}).enabled(false)]
        } else {
            search_paths
                .iter()
                .map(|sp| {
                    let me = me.clone();
                    let spc = sp.clone();
                    Item::action(sp.to_string_lossy().into_owned(), MenuIcon::None, move |_, cx| {
                        let _ = me.update(cx, |v, cx| v.mark_in_search_path(&spc, true, cx));
                    })
                })
                .collect()
        };
        let unmark_in_items: Vec<Item> = if search_paths.is_empty() {
            vec![Item::action("(no search paths)", MenuIcon::None, |_, _| {}).enabled(false)]
        } else {
            search_paths
                .iter()
                .map(|sp| {
                    let me = me.clone();
                    let spc = sp.clone();
                    Item::action(sp.to_string_lossy().into_owned(), MenuIcon::None, move |_, cx| {
                        let _ = me.update(cx, |v, cx| v.mark_in_search_path(&spc, false, cx));
                    })
                })
                .collect()
        };

        let items = vec![
            Item::sub(
                "Mark by Position",
                MenuIcon::Lucide(L::ListOrdered),
                vec![
                    rule_item("Mark All Except First", SmartRule::ExceptFirst),
                    rule_item("Mark All Except Last", SmartRule::ExceptLast),
                    rule_item("Mark First Only", SmartRule::FirstOnly),
                    rule_item("Mark Last Only", SmartRule::LastOnly),
                    Item::Separator,
                    rule_item("Reverse Markings", SmartRule::Reverse),
                    rule_item("Unmark All", SmartRule::UnmarkAll),
                ],
            ),
            Item::sub(
                "Mark by Path",
                MenuIcon::Lucide(L::Folder),
                vec![
                    {
                        let me = me.clone();
                        Item::action("Mark Matching File Paths…", MenuIcon::None, move |window, cx| {
                            let _ = me.update(cx, |v, cx| v.prompt_mark_matching_paths(window, cx));
                        })
                    },
                    Item::sub("Mark All In Search Path", MenuIcon::None, mark_in_items),
                    Item::sub("UnMark All In Search Path", MenuIcon::None, unmark_in_items),
                    Item::Separator,
                    rule_item("Mark Deepest Folder Depth", SmartRule::DeepestPath),
                    rule_item("Mark Shallowest Folder Depth", SmartRule::ShallowestPath),
                    rule_item("Mark Longest Full Path", SmartRule::LongestPath),
                    rule_item("Mark Shortest Full Path", SmartRule::ShortestPath),
                ],
            ),
            Item::sub(
                "Mark by Age",
                MenuIcon::Lucide(L::Clock),
                vec![
                    rule_item("Mark Oldest (by File Modified Date) in Each Group", SmartRule::KeepNewest),
                    rule_item("Mark Oldest (by File Created Date) in Each Group", SmartRule::OldestCreated),
                    rule_item("Mark Oldest (by File Accessed Date) in Each Group", SmartRule::OldestAccessed),
                    Item::Separator,
                    rule_item("Mark Newest (by File Modified Date) in Each Group", SmartRule::KeepOldest),
                    rule_item("Mark Newest (by File Created Date) in Each Group", SmartRule::NewestCreated),
                    rule_item("Mark Newest (by File Accessed Date) in Each Group", SmartRule::NewestAccessed),
                    Item::Separator,
                    rule_item("Mark Older (by File Modified Date) Than an Hour", SmartRule::OlderThanHour),
                    rule_item("Mark Older (by File Modified Date) Than a Day", SmartRule::OlderThanDay),
                    rule_item("Mark Older (by File Modified Date) Than a Week", SmartRule::OlderThanWeek),
                    rule_item("Mark Older (by File Modified Date) Than a Month", SmartRule::OlderThanMonth),
                    rule_item("Mark Older (by File Modified Date) Than a Year", SmartRule::OlderThanYear),
                ],
            ),
            Item::sub(
                "Mark by Size",
                MenuIcon::Lucide(L::Scale),
                vec![
                    rule_item("Mark Largest (by Size) in Each Group", SmartRule::KeepSmallest),
                    rule_item("Mark Smallest (by Size) in Each Group", SmartRule::KeepLargest),
                    Item::Separator,
                    rule_item("Mark Larger Than 1 KB", SmartRule::LargerThan1KB),
                    rule_item("Mark Larger Than 1 MB", SmartRule::LargerThan1MB),
                    rule_item("Mark Larger Than 10 MB", SmartRule::LargerThan10MB),
                    rule_item("Mark Larger Than 100 MB", SmartRule::LargerThan100MB),
                    rule_item("Mark Larger Than 500 MB", SmartRule::LargerThan500MB),
                    rule_item("Mark Larger Than 1 GB", SmartRule::LargerThan1GB),
                ],
            ),
            Item::sub(
                "Mark by Name (or Path) Length",
                MenuIcon::Lucide(L::FileText),
                vec![
                    rule_item("Mark Longest Filename", SmartRule::LongestName),
                    rule_item("Mark Shortest Filename", SmartRule::ShortestName),
                    rule_item("Mark Longest Full Path", SmartRule::LongestPath),
                    rule_item("Mark Shortest Full Path", SmartRule::ShortestPath),
                ],
            ),
            Item::sub(
                "Mark by Music Tag",
                MenuIcon::Lucide(L::Music),
                vec![
                    rule_item("Keep Shortest Clean Filename", SmartRule::LongestName),
                    rule_item("Keep Newest Copy", SmartRule::KeepNewest),
                ],
            ),
            Item::sub(
                "Mark by Image Tag",
                MenuIcon::Lucide(L::Image),
                vec![
                    rule_item("Mark Lowest Resolution (Keep Highest W×H)", SmartRule::ImgLowestRes),
                    rule_item("Mark Highest Resolution (Keep Lowest W×H)", SmartRule::ImgHighestRes),
                    Item::Separator,
                    rule_item("Mark Non-PNG (Keep PNG / Lossless)", SmartRule::ImgKeepPng),
                    rule_item("Mark Lossy Formats (JPG/JPEG/WebP)", SmartRule::ImgMarkLossy),
                ],
            ),
            Item::Separator,
            {
                let me = me.clone();
                Item::action("Navigate to Next Marked Duplicate", MenuIcon::Lucide(L::ArrowDown), move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.navigate_marked(true, cx));
                })
            },
            {
                let me = me.clone();
                Item::action("Navigate to Previous Marked Duplicate", MenuIcon::Lucide(L::ArrowUp), move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.navigate_marked(false, cx));
                })
            },
            Item::sub(
                "Navigate to Duplicate Group",
                MenuIcon::Lucide(L::List),
                vec![
                    {
                        let me = me.clone();
                        Item::action("First Group", MenuIcon::None, move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.navigate_group(GroupNav::First, cx));
                        })
                    },
                    {
                        let me = me.clone();
                        Item::action("Previous Group", MenuIcon::None, move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.navigate_group(GroupNav::Prev, cx));
                        })
                    },
                    {
                        let me = me.clone();
                        Item::action("Next Group", MenuIcon::None, move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.navigate_group(GroupNav::Next, cx));
                        })
                    },
                    {
                        let me = me.clone();
                        Item::action("Last Group", MenuIcon::None, move |_, cx| {
                            let _ = me.update(cx, |v, cx| v.navigate_group(GroupNav::Last, cx));
                        })
                    },
                ],
            ),
            Item::Separator,
            {
                let me = me.clone();
                Item::action(
                    if ensure_one { "✓ Ensure One Unmarked File per Group" } else { "Ensure One Unmarked File per Group" },
                    MenuIcon::Lucide(L::ShieldCheck),
                    move |_, cx| {
                        Self::update_opts(|o| o.ensure_one_unmarked = !o.ensure_one_unmarked);
                        let _ = me.update(cx, |_, cx| cx.notify());
                    },
                )
            },
            Item::Separator,
            Item::action("SmartMark Help", MenuIcon::Lucide(L::Info), move |window, cx| {
                crate::prompt::show(
                    "SmartMark (Smart Select) Help",
                    Some(
                        "• Mark by Position: keep first/last copy, reverse markings, or clear all.\n\
                         • Mark by Path: prefer keeping shallower/deeper folders or shorter/longer paths.\n\
                         • Mark by Age: keep the newest or oldest copy in every group.\n\
                         • Mark by Size: keep the largest or smallest file (best for similar-image groups).\n\
                         • Ensure One Unmarked File: prevents accidentally marking every copy of a file."
                            .to_string(),
                    ),
                    None,
                    vec![crate::prompt::Button::cancel()],
                    window,
                    cx,
                );
            }),
        ];

        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }

    fn delete_dropdown_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let ticked = self.ticked();
        let bytes: u64 = ticked.iter().map(|(.., frees)| frees).sum();
        let count = ticked.len();
        let items = vec![
            {
                let me = me.clone();
                Item::action(
                    format!("Move {count} to Recycle Bin ({})", format::size(bytes)),
                    MenuIcon::Lucide(L::Trash),
                    move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.delete_marked(false, window, cx));
                    },
                )
            },
            {
                let me = me.clone();
                Item::action(
                    format!("Delete {count} Permanently ({})", format::size(bytes)),
                    MenuIcon::Lucide(L::Trash),
                    move |window, cx| {
                        let _ = me.update(cx, |v, cx| v.delete_marked(true, window, cx));
                    },
                )
            },
        ];
        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }

    /// Ticks, in every group with a copy in `folder`, all the copies outside it.
    fn keep_in_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if let State::Done { out, .. } = &self.state {
            for (g, t) in out.groups.iter().zip(self.ticks.iter_mut()) {
                if let Some(k) = keep_in(&g.files, folder) {
                    *t = spare_system(&g.files, k);
                }
            }
            self.note = None;
            cx.notify();
        }
    }

    /// The ticked files: (path, size, when it was read as modified, what putting it away frees).
    fn ticked(&self) -> Vec<(PathBuf, u64, u64, u64)> {
        let Some(out) = self.outcome() else { return Vec::new() };
        out.groups
            .iter()
            .zip(&self.ticks)
            .flat_map(|(g, t)| {
                g.files
                    .iter()
                    .zip(t)
                    .filter(|(_, on)| **on)
                    .map(move |(d, _)| (d.path.clone(), g.size, d.modified, if d.links.is_empty() { g.size } else { 0 }))
            })
            .collect()
    }

    /// Pairs each marked file with its first unmarked sibling in the same group (for link replacement).
    fn ticked_with_sibling(&self) -> Vec<(PathBuf, Option<PathBuf>, u64, u64)> {
        let Some(out) = self.outcome() else { return Vec::new() };
        let mut res = Vec::new();
        for (g, t) in out.groups.iter().zip(&self.ticks) {
            let keeper = g.files.iter().zip(t).find(|(_, on)| !**on).map(|(d, _)| d.path.clone());
            for (d, on) in g.files.iter().zip(t) {
                if *on {
                    res.push((d.path.clone(), keeper.clone(), g.size, d.modified));
                }
            }
        }
        res
    }

    fn delete_marked(&mut self, permanent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ticked = self.ticked();
        let pairs = self.ticked_with_sibling();
        if ticked.is_empty() || self.checking {
            return;
        }
        let proc_opts = Self::load_opts().processing;
        self.checking = true;
        self.note = None;
        cx.notify();
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let checked = cx
                .background_spawn(async move {
                    let (same, changed): (Vec<_>, Vec<_>) = ticked
                        .into_iter()
                        .partition(|(p, size, modified, _)| rf_win::duplicates::unchanged(p, *size, *modified));
                    let paths: Vec<PathBuf> = same.iter().map(|(p, ..)| p.clone()).collect();
                    let bytes: u64 = same.iter().map(|(.., frees)| frees).sum();
                    let no_bin = !permanent
                        && (paths.iter().any(|p| rf_win::localized::is_network(p))
                            || rf_win::fastrecycle::bin_refuses_any(&paths));
                    (paths, bytes, changed.len(), no_bin)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.checking = false;
                let (paths, bytes, changed, no_bin) = checked;
                if changed > 0 {
                    v.note = Some(match changed {
                        1 => t!("1 dosya aramadan sonra değişti, ona dokunulmadı.").to_string(),
                        n => t!("{n} dosya aramadan sonra değişti, onlara dokunulmadı.").replace("{n}", &n.to_string()),
                    });
                }
                cx.notify();
                if paths.is_empty() {
                    return;
                }
                if no_bin {
                    v.note = Some(
                        t!("Hiçbir şey taşınmadı: bu dosyaların bir sürücüsünde Geri Dönüşüm Kutusu yok ya da kutusu onları kalıcı olarak silerdi.")
                            .to_string(),
                    );
                    return;
                }
                let me = cx.entity().downgrade();
                let title = if permanent {
                    "Delete duplicates permanently?".to_string()
                } else {
                    t!("Kopyalar Geri Dönüşüm Kutusu'na taşınsın mı?").to_string()
                };
                let msg = if permanent {
                    format!(
                        "{} ({}) will be PERMANENTLY DELETED and cannot be restored from the Recycle Bin.",
                        crate::i18n::items(paths.len()),
                        format::size(bytes)
                    )
                } else {
                    t!("{items} ({size}) Geri Dönüşüm Kutusu'na taşınacak. Her dosyanın bir kopyası yerinde kalır.")
                        .replace("{items}", &crate::i18n::items(paths.len()))
                        .replace("{size}", &format::size(bytes))
                };
                let btn_label = if permanent {
                    "Delete Permanently".to_string()
                } else {
                    t!("Geri Dönüşüm Kutusu'na taşı").to_string()
                };
                let _ = window.update(cx, |_, window, cx| {
                    crate::prompt::show(
                        title,
                        Some(msg),
                        None,
                        vec![
                            crate::prompt::Button::new(btn_label, crate::prompt::Kind::Primary, move |_, _, cx| {
                                let paths_c = paths.clone();
                                let paths_bg = paths.clone();
                                let pairs_c = pairs.clone();
                                let opts_c = proc_opts.clone();
                                crate::status_center::delete(cx, paths_c.clone(), permanent);
                                // Run optional post-actions (link replacement, empty parent cleanup, logging) off UI thread.
                                cx.background_spawn(async move {
                                    post_process_files(&pairs_c, &paths_bg, &opts_c, if permanent { "DELETE_PERM" } else { "RECYCLE" });
                                })
                                .detach();
                                let _ = me.update(cx, |v, cx| v.forget(&paths_c, cx));
                                Ok(())
                            }),
                            crate::prompt::Button::cancel(),
                        ],
                        window,
                        cx,
                    );
                });
            });
        })
        .detach();
    }

    fn move_marked(&mut self, cx: &mut Context<Self>) {
        let pairs = self.ticked_with_sibling();
        if pairs.is_empty() || self.checking {
            return;
        }
        let proc_opts = Self::load_opts().processing;
        if !proc_opts.move_dest.trim().is_empty() {
            let dest = PathBuf::from(proc_opts.move_dest.trim());
            self.run_move(pairs, dest, proc_opts, cx);
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Move marked duplicates to folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dest) = paths.into_iter().next() {
                    let _ = this.update(cx, |v, cx| v.run_move(pairs, dest, proc_opts, cx));
                }
            }
        })
        .detach();
    }

    fn run_move(&mut self, pairs: Vec<(PathBuf, Option<PathBuf>, u64, u64)>, dest: PathBuf, opts: rf_core::folderanalyze::dupes_config::ProcessingOptions, cx: &mut Context<Self>) {
        self.checking = true;
        self.note = Some(format!("Moving {} file(s) to {}…", pairs.len(), dest.display()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (moved, errors) = cx
                .background_spawn(async move {
                    let mut moved = Vec::new();
                    let mut errs = 0usize;
                    if opts.create_dest_folders {
                        let _ = std::fs::create_dir_all(&dest);
                    }
                    for (src, sibling, ..) in &pairs {
                        let target_raw = if opts.retain_folder_structure {
                            dest.join(relative_subpath(src))
                        } else {
                            dest.join(src.file_name().unwrap_or_default())
                        };
                        if opts.create_dest_folders {
                            if let Some(par) = target_raw.parent() {
                                let _ = std::fs::create_dir_all(par);
                            }
                        }
                        let target = if opts.rename_on_conflict {
                            unique_dest_path(&target_raw)
                        } else {
                            target_raw
                        };
                        let ok = std::fs::rename(src, &target).is_ok()
                            || (std::fs::copy(src, &target).is_ok() && std::fs::remove_file(src).is_ok());
                        if ok {
                            append_log(&opts, &format!("MOVED {} -> {}", src.display(), target.display()));
                            if opts.replace_with_link {
                                if let Some(keep) = sibling {
                                    let _ = create_link_for(src, keep, opts.link_kind);
                                }
                            }
                            if opts.delete_empty_parents {
                                remove_empty_parent(src);
                            }
                            moved.push(src.clone());
                        } else {
                            errs += 1;
                            append_log(&opts, &format!("ERROR moving {}", src.display()));
                            if opts.halt_on_first_error {
                                break;
                            }
                        }
                    }
                    (moved, errs)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.checking = false;
                let mc = moved.len();
                if !moved.is_empty() {
                    v.forget(&moved, cx);
                }
                v.note = Some(if errors == 0 {
                    format!("Moved {mc} duplicate(s).")
                } else {
                    format!("Moved {mc} duplicate(s); {errors} failed.")
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn zip_marked(&mut self, cx: &mut Context<Self>) {
        let pairs = self.ticked_with_sibling();
        if pairs.is_empty() || self.checking {
            return;
        }
        let proc_opts = Self::load_opts().processing;
        if !proc_opts.zip_dest.trim().is_empty() {
            let dest = PathBuf::from(proc_opts.zip_dest.trim());
            self.run_zip(pairs, dest, proc_opts, cx);
            return;
        }
        let rx = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            Some("duplicates.zip"),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let _ = this.update(cx, |v, cx| v.run_zip(pairs, dest, proc_opts, cx));
            }
        })
        .detach();
    }

    fn run_zip(&mut self, pairs: Vec<(PathBuf, Option<PathBuf>, u64, u64)>, dest: PathBuf, opts: rf_core::folderanalyze::dupes_config::ProcessingOptions, cx: &mut Context<Self>) {
        self.checking = true;
        self.note = Some(format!("Zipping {} file(s) to {}…", pairs.len(), dest.display()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let dest_bg = dest.clone();
            let opts_bg = opts.clone();
            let (zipped, errs) = cx
                .background_spawn(async move {
                    if opts_bg.create_dest_folders {
                        if let Some(par) = dest_bg.parent() {
                            let _ = std::fs::create_dir_all(par);
                        }
                    }
                    let sources: Vec<PathBuf> = pairs.iter().map(|(src, ..)| src.clone()).collect();
                    match rf_archive::compress(&sources, &dest_bg, rf_archive::Format::Zip, 5, &mut |_| {}, &|| false) {
                        Ok(_) => {
                            for src in &sources {
                                append_log(&opts_bg, &format!("ZIPPED {} -> {}", src.display(), dest_bg.display()));
                            }
                            (sources, 0)
                        }
                        Err(e) => {
                            append_log(&opts_bg, &format!("ERROR zipping to {}: {e}", dest_bg.display()));
                            (Vec::new(), sources.len())
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.checking = false;
                let zc = zipped.len();
                if opts.zip_delete_originals && !zipped.is_empty() {
                    let permanent = !opts.always_recycle_bin;
                    crate::status_center::delete(cx, zipped.clone(), permanent);
                    v.forget(&zipped, cx);
                }
                v.note = Some(if errs == 0 {
                    format!("Zipped {zc} duplicate(s) to {}.", dest.display())
                } else {
                    format!("Zipped {zc} duplicate(s); {errs} failed.")
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Files sent away leave their groups; a group with one copy left goes away.
    fn forget(&mut self, gone: &[PathBuf], cx: &mut Context<Self>) {
        let State::Done { out, .. } = &mut self.state else { return };
        let gone: HashSet<&Path> = gone.iter().map(PathBuf::as_path).collect();
        let mut ticks = std::mem::take(&mut self.ticks).into_iter();
        let mut kept_ticks = Vec::new();
        out.groups.retain_mut(|g| {
            let t = ticks.next().unwrap_or_default();
            let (files, t): (Vec<Dup>, Vec<bool>) = std::mem::take(&mut g.files)
                .into_iter()
                .zip(t)
                .filter(|(d, _)| !gone.contains(d.path.as_path()))
                .unzip();
            g.files = files;
            if g.files.len() > 1 {
                kept_ticks.push(t);
                true
            } else {
                false
            }
        });
        self.ticks = kept_ticks;
        self.moved = true;
        self.report_cache = None;
        self.rebuild_rows();
        cx.notify();
    }

    fn file_menu(&mut self, gi: usize, fi: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.outcome().and_then(|o| o.groups.get(gi)).and_then(|g| g.files.get(fi)) else { return };
        let path = d.path.clone();
        let folder = path.parent().map(Path::to_path_buf);
        let me = cx.entity().downgrade();
        let mut items = Vec::new();
        {
            let path = path.clone();
            items.push(Item::action(t!("Aç"), MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, cx| crate::folder_view::open_in_background(path.clone(), cx)));
        }
        {
            let (me, path) = (me.clone(), path.clone());
            items.push(Item::action(t!("Klasörde göster"), MenuIcon::Lucide(L::FolderSearch), move |_, cx| {
                let _ = me.update(cx, |_, cx| cx.emit(DiskEvent::ShowInFolder(path.clone())));
            }));
        }
        let is_locked = self.locked.contains(&path);
        {
            let (me, path) = (me.clone(), path.clone());
            items.push(Item::action(
                if is_locked { "Unlock Kept File" } else { "Lock as Kept (Protect from Smart Select)" },
                MenuIcon::Lucide(if is_locked { L::LockOpen } else { L::Lock }),
                move |_, cx| {
                    let _ = me.update(cx, |v, cx| {
                        if !v.locked.remove(&path) {
                            v.locked.insert(path.clone());
                            // Immediately unmark if currently ticked.
                            if let State::Done { out, .. } = &v.state {
                                for (g, t) in out.groups.iter().zip(v.ticks.iter_mut()) {
                                    for (d, on) in g.files.iter().zip(t.iter_mut()) {
                                        if d.path == path {
                                            *on = false;
                                        }
                                    }
                                }
                            }
                            v.note = Some("Locked file as Kept.".into());
                        } else {
                            v.note = Some("Unlocked Kept file.".into());
                        }
                        cx.notify();
                    });
                },
            ));
        }
        if let Some(folder) = folder {
            items.push(Item::action(t!("Bu klasördeki kopyaları sakla"), MenuIcon::Lucide(L::Check), move |_, cx| {
                let _ = me.update(cx, |v, cx| v.keep_in_folder(&folder, cx));
            }));
        }
        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }

    fn render_queue_bar(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let cfg_dir = crate::settings::app_dir();
        let opts = Self::load_opts();
        let img_label = opts.image_hash_algo.label();
        let dir_clear = cfg_dir.clone();

        let mut list = v_flex().gap_0p5();
        if opts.scan_folders.is_empty() {
            list = list.child(div().text_xs().text_color(p.text_tertiary).child("No extra folders/files queued yet. Right-click any folder/file → 'Add to Duplicate Scan List', or click '+ Add Folder / File'."));
        } else {
            for (i, path_str) in opts.scan_folders.iter().enumerate() {
                let dir_rm = cfg_dir.clone();
                let s = path_str.clone();
                list = list.child(
                    h_flex()
                        .id(("dup-q", i))
                        .w_full()
                        .px_2()
                        .py_0p5()
                        .gap_2()
                        .items_center()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.pressed)
                        .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(s))
                        .child(
                            div()
                                .id(("dup-q-rm", i))
                                .px_1()
                                .text_xs()
                                .text_color(p.text_tertiary)
                                .cursor_pointer()
                                .hover(|s| s.text_color(p.text))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    if let Some(d) = &dir_rm {
                                        let mut o = DuplicateOptions::load(d);
                                        if i < o.scan_folders.len() {
                                            o.scan_folders.remove(i);
                                            o.save(d);
                                        }
                                    }
                                    cx.notify();
                                }))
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
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Scan List ({})", opts.scan_folders.len())))
                    .child(div().text_xs().text_color(p.text_tertiary).child(format!("Image method: {img_label}")))
                    .child(div().flex_1())
                    .child(btn("dup-q-scan", p, "Start Scan", true, true).on_click(cx.listener(|v, _, _, cx| v.start(cx))))
                    .child(btn("dup-q-add", p, "+ Add Folder / File", false, true).on_click(cx.listener(|v, _, _, cx| v.browse_add_folder(cx))))
                    .child(btn("dup-q-clr", p, "Clear List", false, !opts.scan_folders.is_empty()).when(!opts.scan_folders.is_empty(), |b| {
                        b.on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(d) = &dir_clear {
                                let mut o = DuplicateOptions::load(d);
                                o.scan_folders.clear();
                                o.save(d);
                            }
                            cx.notify();
                        }))
                    }))
                    .child(btn("dup-q-cfg", p, "⚙ Settings", false, true).on_click(cx.listener(|_, _, window, cx| {
                        crate::settings_view::open_page(crate::settings_view::Page::DuplicateSearch, cx);
                        crate::workspace::open_settings_tab_in(window, cx);
                    }))),
            )
            .child(
                v_flex()
                    .id("dup-q-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .overflow_y_scroll()
                    .gap_1()
                    .child(list),
            )
            .into_any_element()
    }

    fn render_exclude_tab(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let opts = Self::load_opts();
        let ex = &opts.exclude;
        let pat_input = self.exclude_pattern_input.clone();
        let ext_input = self.exclude_ext_input.clone();

        let check_row = |id: &'static str, label: &'static str, on: bool, f: fn(&mut DuplicateOptions), cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_1p5()
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    Self::update_opts(f);
                    cx.notify();
                }))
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
        };

        let mut folders_col = v_flex().gap_0p5();
        if ex.folders.is_empty() {
            folders_col = folders_col.child(div().text_xs().text_color(p.text_tertiary).child("No excluded folders."));
        } else {
            for (i, s) in ex.folders.iter().enumerate() {
                folders_col = folders_col.child(
                    h_flex()
                        .id(("dex-f", i))
                        .px_2()
                        .py_0p5()
                        .gap_2()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.pressed)
                        .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(s.clone()))
                        .child(
                            div()
                                .id(("dex-f-rm", i))
                                .text_xs()
                                .text_color(p.text_tertiary)
                                .cursor_pointer()
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    Self::update_opts(|o| {
                                        if i < o.exclude.folders.len() {
                                            o.exclude.folders.remove(i);
                                        }
                                    });
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                );
            }
        }

        let mut pat_chips = h_flex().gap_1().flex_wrap();
        for (i, pat) in ex.patterns.iter().enumerate() {
            pat_chips = pat_chips.child(
                h_flex()
                    .id(("dex-p", i))
                    .px_2()
                    .py_0p5()
                    .gap_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.pressed)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().text_xs().text_color(p.text).child(pat.clone()))
                    .child(
                        div()
                            .id(("dex-p-rm", i))
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                Self::update_opts(|o| {
                                    if i < o.exclude.patterns.len() {
                                        o.exclude.patterns.remove(i);
                                    }
                                });
                                cx.notify();
                            }))
                            .child("×"),
                    ),
            );
        }

        let mut ext_chips = h_flex().gap_1().flex_wrap();
        for (i, ext) in ex.extensions.iter().enumerate() {
            ext_chips = ext_chips.child(
                h_flex()
                    .id(("dex-e", i))
                    .px_2()
                    .py_0p5()
                    .gap_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.pressed)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().text_xs().text_color(p.text).child(ext.clone()))
                    .child(
                        div()
                            .id(("dex-e-rm", i))
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                Self::update_opts(|o| {
                                    if i < o.exclude.extensions.len() {
                                        o.exclude.extensions.remove(i);
                                    }
                                });
                                cx.notify();
                            }))
                            .child("×"),
                    ),
            );
        }

        let mut max_row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Exclude larger than:"));
        for (i, (mb, lbl)) in [(0u64, "Unlimited"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB"), (4096, "4 GB")].into_iter().enumerate() {
            let on = ex.max_file_size_mb == mb;
            max_row = max_row.child(
                div()
                    .id(("dex-max", i))
                    .px_2()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.selection } else { p.pressed })
                    .text_xs()
                    .text_color(if on { p.text } else { p.text_secondary })
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        Self::update_opts(|o| o.exclude.max_file_size_mb = mb);
                        cx.notify();
                    }))
                    .child(lbl),
            );
        }

        v_flex()
            .id("dup-ex-scroll")
            .size_full()
            .p_3()
            .gap_3()
            .overflow_hidden()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Exclude List ({} rules)", ex.total_rules())))
                    .child(btn("dex-pre-dev", p, "+ Dev Artifacts", false, true).on_click(cx.listener(|_, _, _, cx| {
                        Self::update_opts(|o| o.exclude.add_dev_preset());
                        cx.notify();
                    })))
                    .child(btn("dex-pre-tmp", p, "+ Temp & Cache", false, true).on_click(cx.listener(|_, _, _, cx| {
                        Self::update_opts(|o| o.exclude.add_temp_preset());
                        cx.notify();
                    })))
                    .child(btn("dex-pre-sys", p, "+ System / OS", false, true).on_click(cx.listener(|_, _, _, cx| {
                        Self::update_opts(|o| o.exclude.apply_system_preset());
                        cx.notify();
                    })))
                    .child(div().flex_1())
                    .child(btn("dex-rescan", p, "Re-scan with Rules", true, true).on_click(cx.listener(|v, _, _, cx| v.start(cx)))),
            )
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Excluded Folders"))
                            .child(div().flex_1())
                            .child(btn("dex-add-f", p, "+ Add Folder", false, true).on_click(cx.listener(|v, _, _, cx| v.browse_add_exclude_folder(cx))))
                            .child(btn("dex-clr-f", p, "Clear", false, !ex.folders.is_empty()).when(!ex.folders.is_empty(), |b| {
                                b.on_click(cx.listener(|_, _, _, cx| {
                                    Self::update_opts(|o| o.exclude.folders.clear());
                                    cx.notify();
                                }))
                            })),
                    )
                    .child(folders_col),
            )
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Excluded File / Path Patterns"))
                    .when_some(pat_input, |d, inp| {
                        d.child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(&inp)))
                                .child(btn("dex-add-p", p, "Add", false, true).on_click(cx.listener(|v, _, window, cx| {
                                    if let Some(inp) = v.exclude_pattern_input.clone() {
                                        let txt = inp.read(cx).value().to_string();
                                        let items: Vec<String> = txt.split([',', ';', '\n']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                                        if !items.is_empty() {
                                            Self::update_opts(|o| {
                                                for it in items {
                                                    if !o.exclude.patterns.iter().any(|x| x.eq_ignore_ascii_case(&it)) {
                                                        o.exclude.patterns.push(it);
                                                    }
                                                }
                                            });
                                            inp.update(cx, |s, cx| s.set_value("", window, cx));
                                        }
                                    }
                                    cx.notify();
                                }))),
                        )
                    })
                    .child(pat_chips),
            )
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Excluded Extensions"))
                    .when_some(ext_input, |d, inp| {
                        d.child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(&inp)))
                                .child(btn("dex-add-e", p, "Add", false, true).on_click(cx.listener(|v, _, window, cx| {
                                    if let Some(inp) = v.exclude_ext_input.clone() {
                                        let txt = inp.read(cx).value().to_string();
                                        let items: Vec<String> = txt
                                            .split([',', ';', ' ', '\n'])
                                            .map(|s| s.trim().to_ascii_lowercase())
                                            .filter(|s| !s.is_empty())
                                            .map(|s| if s.starts_with('.') { s } else { format!(".{s}") })
                                            .collect();
                                        if !items.is_empty() {
                                            Self::update_opts(|o| {
                                                for it in items {
                                                    if !o.exclude.extensions.iter().any(|x| x.eq_ignore_ascii_case(&it)) {
                                                        o.exclude.extensions.push(it);
                                                    }
                                                }
                                            });
                                            inp.update(cx, |s, cx| s.set_value("", window, cx));
                                        }
                                    }
                                    cx.notify();
                                }))),
                        )
                    })
                    .child(ext_chips),
            )
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Attributes & Size Limits"))
                    .child(
                        h_flex()
                            .gap_4()
                            .flex_wrap()
                            .child(check_row("dex-sub", "Exclude subfolders recursively", ex.exclude_subfolders, |o| o.exclude.exclude_subfolders = !o.exclude.exclude_subfolders, cx))
                            .child(check_row("dex-cs", "Case-sensitive patterns", ex.case_sensitive_patterns, |o| o.exclude.case_sensitive_patterns = !o.exclude.case_sensitive_patterns, cx))
                            .child(check_row("dex-hid", "Exclude hidden", ex.exclude_hidden, |o| o.exclude.exclude_hidden = !o.exclude.exclude_hidden, cx))
                            .child(check_row("dex-sys", "Exclude system", ex.exclude_system, |o| o.exclude.exclude_system = !o.exclude.exclude_system, cx))
                            .child(check_row("dex-ro", "Exclude read-only", ex.exclude_readonly, |o| o.exclude.exclude_readonly = !o.exclude.exclude_readonly, cx))
                            .child(check_row("dex-emp", "Exclude empty (0 B)", ex.exclude_empty_files, |o| o.exclude.exclude_empty_files = !o.exclude.exclude_empty_files, cx))
                            .child(check_row("dex-sym", "Exclude symlinks / junctions", ex.exclude_symlinks, |o| o.exclude.exclude_symlinks = !o.exclude.exclude_symlinks, cx))
                            .child(check_row("dex-os", "Exclude Windows protected dirs", ex.exclude_protected_os_dirs, |o| o.exclude.exclude_protected_os_dirs = !o.exclude.exclude_protected_os_dirs, cx)),
                    )
                    .child(max_row),
            )
            .into_any_element()
    }

    fn render_options_panel(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let po = Self::load_opts().processing;
        let radio = |id: &'static str, label: &'static str, on: bool, f: fn(&mut DuplicateOptions), cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_1p5()
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    Self::update_opts(f);
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(13.))
                        .rounded_full()
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(div().size(px(7.)).rounded_full().bg(p.accent))),
                )
                .child(div().text_xs().text_color(p.text).child(label))
        };
        let chk = |id: &'static str, label: &'static str, on: bool, f: fn(&mut DuplicateOptions), cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_1p5()
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    Self::update_opts(f);
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(13.))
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
        };

        let can_proc = !self.ticked().is_empty() && !self.checking;
        v_flex()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .gap_1p5()
            .border_b_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Processing Action & Options"))
                    .child(btn("dup-move", p, "Move Marked", false, can_proc).when(can_proc, |b| b.on_click(cx.listener(|v, _, _, cx| v.move_marked(cx)))))
                    .child(btn("dup-zip", p, "Zip Marked", false, can_proc).when(can_proc, |b| b.on_click(cx.listener(|v, _, _, cx| v.zip_marked(cx))))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(radio("po-act-mv", "Move files to:", po.action == ProcessAction::Move, |o| o.processing.action = ProcessAction::Move, cx))
                    .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(if po.move_dest.is_empty() { "(prompt on Move)".to_string() } else { po.move_dest.clone() }))
                    .child(btn("po-mv-br", p, "…", false, true).on_click(cx.listener(|v, _, _, cx| v.browse_move_dest(cx)))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(radio("po-act-zp", "Zip files to:", po.action == ProcessAction::Zip, |o| o.processing.action = ProcessAction::Zip, cx))
                    .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(if po.zip_dest.is_empty() { "(prompt on Zip)".to_string() } else { po.zip_dest.clone() }))
                    .child(btn("po-zp-br", p, "…", false, true).on_click(cx.listener(|v, _, _, cx| v.browse_zip_dest(cx)))),
            )
            .child(radio("po-act-dl", "Delete files", po.action == ProcessAction::Delete, |o| o.processing.action = ProcessAction::Delete, cx))
            .child(
                h_flex()
                    .gap_4()
                    .flex_wrap()
                    .pt_1()
                    .child(chk("po-zdel", "Delete originals after zipping", po.zip_delete_originals, |o| o.processing.zip_delete_originals = !o.processing.zip_delete_originals, cx))
                    .child(chk("po-emp", "Delete empty parent folders", po.delete_empty_parents, |o| o.processing.delete_empty_parents = !o.processing.delete_empty_parents, cx))
                    .child(chk("po-bin", "Always delete to Recycle Bin", po.always_recycle_bin, |o| o.processing.always_recycle_bin = !o.processing.always_recycle_bin, cx))
                    .child(chk("po-ret", "Retain folder structure on move", po.retain_folder_structure, |o| o.processing.retain_folder_structure = !o.processing.retain_folder_structure, cx))
                    .child(chk("po-mk", "Create destination folders", po.create_dest_folders, |o| o.processing.create_dest_folders = !o.processing.create_dest_folders, cx))
                    .child(chk("po-ren", "Rename to avoid conflicts", po.rename_on_conflict, |o| o.processing.rename_on_conflict = !o.processing.rename_on_conflict, cx))
                    .child(chk("po-hlt", "Halt on first error", po.halt_on_first_error, |o| o.processing.halt_on_first_error = !o.processing.halt_on_first_error, cx)),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .flex_wrap()
                    .child(chk("po-lnk", "Replace with link to unmarked sibling:", po.replace_with_link, |o| o.processing.replace_with_link = !o.processing.replace_with_link, cx))
                    .child(radio("po-lk-sc", "Shortcut (.lnk)", po.link_kind == LinkKind::Shortcut, |o| o.processing.link_kind = LinkKind::Shortcut, cx))
                    .child(radio("po-lk-hd", "Hard link", po.link_kind == LinkKind::HardLink, |o| o.processing.link_kind = LinkKind::HardLink, cx))
                    .child(radio("po-lk-sy", "Symbolic link", po.link_kind == LinkKind::Symlink, |o| o.processing.link_kind = LinkKind::Symlink, cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(chk("po-log", "Append processing log:", po.log_enabled, |o| o.processing.log_enabled = !o.processing.log_enabled, cx))
                    .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(if po.log_path.is_empty() { "(no log file chosen)".to_string() } else { po.log_path.clone() }))
                    .child(btn("po-lg-br", p, "…", false, true).on_click(cx.listener(|v, _, _, cx| v.browse_log_dest(cx)))),
            )
            .into_any_element()
    }

    fn render_bottom_inspector(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let cfg = Self::load_opts().inspector;
        let h = cfg.bottom_panel_height.clamp(140, 420) as f32;

        let mut tabs = h_flex().gap_1().items_center().px_2().py_1().border_b_1().border_color(p.divider);
        for tab in BottomTab::ALL {
            let on = self.bottom_tab == tab;
            tabs = tabs.child(
                div()
                    .id(("dup-btab", tab as usize))
                    .px_2p5()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .text_xs()
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                    .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.bottom_tab = tab;
                        if let Some((gi, fi)) = v.focused {
                            match tab {
                                BottomTab::Preview => v.load_preview(gi, fi, cx),
                                BottomTab::Properties => v.load_props(gi, fi, cx),
                                BottomTab::Report => v.compute_report(cx),
                            }
                        } else if tab == BottomTab::Report {
                            v.compute_report(cx);
                        }
                        cx.notify();
                    }))
                    .child(tab.label()),
            );
        }
        tabs = tabs
            .child(div().flex_1())
            .when(self.bottom_tab == BottomTab::Report, |d| {
                d.child(btn("dup-rep-csv", p, "Export CSV", false, self.report_cache.is_some()).when(self.report_cache.is_some(), |b| {
                    b.on_click(cx.listener(|v, _, _, cx| v.export_report_csv(cx)))
                }))
            })
            .child(
                div()
                    .id("dup-btab-hide")
                    .px_2()
                    .py_0p5()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .cursor_pointer()
                    .hover(|s| s.text_color(p.text))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.show_bottom_panel = false;
                        cx.notify();
                    }))
                    .child("Hide"),
            );

        let content: AnyElement = match self.bottom_tab {
            BottomTab::Preview => self.render_preview_body(p, cx),
            BottomTab::Properties => self.render_props_body(p, cx),
            BottomTab::Report => self.render_report_body(p, cx),
        };

        v_flex()
            .flex_shrink_0()
            .w_full()
            .h(px(h))
            .border_t_1()
            .border_color(p.divider)
            .bg(p.content_bg)
            .child(tabs)
            .child(div().flex_1().min_h_0().w_full().overflow_hidden().child(content))
            .into_any_element()
    }

    fn render_preview_body(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.preview_loading {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("Loading preview…").into_any_element();
        }
        let Some(prev) = &self.preview_cache else {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("Select a duplicate file to preview it.").into_any_element();
        };
        match prev {
            PreviewContent::Image { path, dims } => {
                let pc = path.clone();
                let pc2 = path.clone();
                let pc3 = path.clone();
                let open_in_iv = Self::load_opts().inspector.preview_open_in_image_viewer;
                let show_dims = Self::load_opts().inspector.preview_show_dimensions;
                h_flex()
                    .size_full()
                    .p_2()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .id("dup-pv-img-box")
                            .h_full()
                            .w(px(260.))
                            .rounded(theme::RADIUS_SM)
                            .bg(p.pressed)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .when(open_in_iv, |d| d.cursor_pointer())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if open_in_iv {
                                    cx.emit(DiskEvent::OpenTool(rf_core::ToolKind::ImageViewer, pc3.clone()));
                                }
                            }))
                            .child(img(path.clone()).max_w_full().max_h_full().object_fit(ObjectFit::Contain)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
                            .when(show_dims, |d| d.child(div().text_xs().text_color(p.text_secondary).child(format!("Dimensions: {dims}"))))
                            .child(div().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(path.to_string_lossy().into_owned()))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .pt_1()
                                    .child(btn("dup-pv-open", p, "Open", false, true).on_click(cx.listener(move |_, _, _, cx| crate::folder_view::open_in_background(pc.clone(), cx))))
                                    .child(btn("dup-pv-show", p, "Show in folder", false, true).on_click(cx.listener(move |_, _, _, cx| cx.emit(DiskEvent::ShowInFolder(pc2.clone()))))),
                            ),
                    )
                    .into_any_element()
            }
            PreviewContent::Text { path, text, truncated } => v_flex()
                .id("dup-pv-txt")
                .size_full()
                .p_2()
                .gap_1()
                .overflow_hidden()
                .overflow_y_scroll()
                .child(div().text_xs().text_color(p.text_tertiary).child(format!(
                    "{}{}",
                    path.to_string_lossy(),
                    if *truncated { " (truncated)" } else { "" }
                )))
                .child(div().text_xs().text_color(p.text).child(text.clone()))
                .into_any_element(),
            PreviewContent::Other { path, ext, size, modified } => {
                let pc = path.clone();
                let pc2 = path.clone();
                h_flex()
                    .size_full()
                    .p_3()
                    .gap_3()
                    .items_center()
                    .child(Icon::new(L::File).size(px(32.)).text_color(p.text_secondary))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
                            .child(div().text_xs().text_color(p.text_secondary).child(format!(
                                "Type: {} · Size: {} · Modified: {}",
                                if ext.is_empty() { "File" } else { ext.as_str() },
                                format::size(*size),
                                format::datetime(format::filetime_to_unix_ms(*modified))
                            )))
                            .child(div().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(path.to_string_lossy().into_owned()))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .pt_1()
                                    .child(btn("dup-po-open", p, "Open", false, true).on_click(cx.listener(move |_, _, _, cx| crate::folder_view::open_in_background(pc.clone(), cx))))
                                    .child(btn("dup-po-show", p, "Show in folder", false, true).on_click(cx.listener(move |_, _, _, cx| cx.emit(DiskEvent::ShowInFolder(pc2.clone()))))),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn render_props_body(&self, p: &Palette, _cx: &mut Context<Self>) -> AnyElement {
        if self.props_loading {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("Loading file properties…").into_any_element();
        }
        let Some(info) = &self.props_cache else {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("Select a duplicate file to inspect its properties.").into_any_element();
        };
        let kv = |k: &'static str, v: String| {
            h_flex()
                .gap_2()
                .child(div().w(px(120.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(k))
                .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(v))
        };
        let attrs = {
            let mut a = Vec::new();
            if info.readonly { a.push("Read-only"); }
            if info.hidden { a.push("Hidden"); }
            if info.system { a.push("System"); }
            if info.archive { a.push("Archive"); }
            if info.protected { a.push("Protected"); }
            if a.is_empty() { "Normal".to_string() } else { a.join(", ") }
        };
        let fmt_ms = |ms: Option<u64>| ms.map(|m| format::datetime(m as i64)).unwrap_or_else(|| "—".to_string());

        v_flex()
            .id("dup-props-scroll")
            .size_full()
            .p_2p5()
            .gap_1()
            .overflow_hidden()
            .overflow_y_scroll()
            .child(kv("Full Path", info.path.to_string_lossy().into_owned()))
            .child(kv("Size / Copies", format!("{} · {} copies ({} wasted)", format::size(info.size), info.copies, format::size(info.wasted))))
            .child(kv("Owner", info.owner.clone()))
            .child(kv("Attributes", attrs))
            .child(kv("Created", fmt_ms(info.created)))
            .child(kv("Modified", fmt_ms(info.modified)))
            .child(kv("Accessed", fmt_ms(info.accessed)))
            .child(kv("Hard Links", if info.links.is_empty() { "None".to_string() } else { format!("{} link(s)", info.links.len()) }))
            .child(div().pt_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child(format!("Sibling Copies ({})", info.siblings.len())))
            .children(info.siblings.iter().map(|s| div().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(s.to_string_lossy().into_owned())))
            .into_any_element()
    }

    fn render_report_body(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.report_loading {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("Building duplicate statistics report…").into_any_element();
        }
        let Some(rep) = &self.report_cache else {
            return div().p_3().text_xs().text_color(p.text_tertiary).child("No report data yet.").into_any_element();
        };
        let total_w = rep.total_wasted.max(1) as f32;
        let top_owner = rep.owners.first();

        let type_card = v_flex()
            .flex_1()
            .min_w(px(220.))
            .gap_1()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("File Type Statistics"))
            .children(rep.types.iter().take(12).map(|r| {
                let frac = (r.wasted_bytes as f32 / total_w).clamp(0.02, 1.0);
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .text_xs()
                            .gap_2()
                            .child(div().flex_1().text_color(p.text).child(r.label.clone()))
                            .child(div().text_color(p.text_tertiary).child(format!("{} files", r.files)))
                            .child(div().text_color(p.text_secondary).child(format::size(r.wasted_bytes))),
                    )
                    .child(div().w_full().h(px(3.)).rounded_full().bg(p.pressed).child(div().h_full().rounded_full().bg(p.accent).w(relative(frac))))
            }));

        let top_files_card = v_flex()
            .flex_1()
            .min_w(px(240.))
            .gap_1()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Top Files (Most Wasted Space)"))
            .children(rep.top_groups.iter().enumerate().map(|(i, g)| {
                let gi = g.group_idx;
                h_flex()
                    .id(("dup-rep-tg", i))
                    .gap_2()
                    .text_xs()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .rounded(theme::RADIUS_SM)
                    .px_1()
                    .on_click(cx.listener(move |v, _, _, cx| v.jump_to_group(gi, cx)))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(g.sample_name.clone()))
                    .child(div().text_color(p.text_tertiary).child(format!("×{}", g.copies)))
                    .child(div().text_color(p.text_secondary).child(format::size(g.wasted_bytes)))
            }));

        let owners_card = v_flex()
            .flex_1()
            .min_w(px(220.))
            .gap_1()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Top Duplicate Owner & Detail"))
            .when_some(top_owner, |d, o| {
                d.child(
                    v_flex()
                        .p_1p5()
                        .rounded(theme::RADIUS_SM)
                        .bg(p.selection)
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Top: {}", o.owner)))
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("{} files · {} wasted", o.files, format::size(o.wasted_bytes)))),
                )
            })
            .children(rep.owners.iter().map(|o| {
                let pct = (o.wasted_bytes as f32 / total_w * 100.0).round() as u32;
                let frac = (o.wasted_bytes as f32 / total_w).clamp(0.02, 1.0);
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .text_xs()
                            .gap_2()
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(o.owner.clone()))
                            .child(div().text_color(p.text_tertiary).child(format!("{} ({}%)", o.files, pct)))
                            .child(div().text_color(p.text_secondary).child(format::size(o.wasted_bytes))),
                    )
                    .child(div().w_full().h(px(3.)).rounded_full().bg(p.pressed).child(div().h_full().rounded_full().bg(p.accent).w(relative(frac))))
            }));

        v_flex()
            .id("dup-rep-scroll")
            .size_full()
            .p_2p5()
            .gap_2()
            .overflow_hidden()
            .overflow_y_scroll()
            .child(div().text_xs().text_color(p.text_secondary).child(format!(
                "Summary: {} duplicate files across groups · {} reclaimable",
                rep.total_files,
                format::size(rep.total_wasted)
            )))
            .child(h_flex().gap_4().items_start().flex_wrap().child(type_card).child(top_files_card).child(owners_card))
            .into_any_element()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SmartRule {
    ExceptFirst,
    ExceptLast,
    FirstOnly,
    LastOnly,
    Reverse,
    UnmarkAll,
    KeepNewest,
    KeepOldest,
    OldestCreated,
    OldestAccessed,
    NewestCreated,
    NewestAccessed,
    OlderThanHour,
    OlderThanDay,
    OlderThanWeek,
    OlderThanMonth,
    OlderThanYear,
    KeepLargest,
    KeepSmallest,
    LargerThan1KB,
    LargerThan1MB,
    LargerThan10MB,
    LargerThan100MB,
    LargerThan500MB,
    LargerThan1GB,
    DeepestPath,
    ShallowestPath,
    LongestPath,
    ShortestPath,
    LongestName,
    ShortestName,
    ImgLowestRes,
    ImgHighestRes,
    ImgKeepPng,
    ImgMarkLossy,
}

impl SmartRule {
    fn label(self) -> &'static str {
        match self {
            Self::ExceptFirst => "Mark All Except First",
            Self::ExceptLast => "Mark All Except Last",
            Self::FirstOnly => "Mark First Only",
            Self::LastOnly => "Mark Last Only",
            Self::Reverse => "Reverse Markings",
            Self::UnmarkAll => "Unmark All",
            Self::KeepNewest => "Mark Oldest (by File Modified Date)",
            Self::KeepOldest => "Mark Newest (by File Modified Date)",
            Self::OldestCreated => "Mark Oldest (by File Created Date)",
            Self::OldestAccessed => "Mark Oldest (by File Accessed Date)",
            Self::NewestCreated => "Mark Newest (by File Created Date)",
            Self::NewestAccessed => "Mark Newest (by File Accessed Date)",
            Self::OlderThanHour => "Mark Older Than an Hour",
            Self::OlderThanDay => "Mark Older Than a Day",
            Self::OlderThanWeek => "Mark Older Than a Week",
            Self::OlderThanMonth => "Mark Older Than a Month",
            Self::OlderThanYear => "Mark Older Than a Year",
            Self::KeepLargest => "Mark Smallest (by Size)",
            Self::KeepSmallest => "Mark Largest (by Size)",
            Self::LargerThan1KB => "Mark Larger Than 1 KB",
            Self::LargerThan1MB => "Mark Larger Than 1 MB",
            Self::LargerThan10MB => "Mark Larger Than 10 MB",
            Self::LargerThan100MB => "Mark Larger Than 100 MB",
            Self::LargerThan500MB => "Mark Larger Than 500 MB",
            Self::LargerThan1GB => "Mark Larger Than 1 GB",
            Self::DeepestPath => "Mark Deepest Folder Depth",
            Self::ShallowestPath => "Mark Shallowest Folder Depth",
            Self::LongestPath => "Mark Longest Full Path",
            Self::ShortestPath => "Mark Shortest Full Path",
            Self::LongestName => "Mark Longest Filename",
            Self::ShortestName => "Mark Shortest Filename",
            Self::ImgLowestRes => "Mark Lowest Resolution (Image Tag)",
            Self::ImgHighestRes => "Mark Highest Resolution (Image Tag)",
            Self::ImgKeepPng => "Mark Non-PNG (Keep PNG)",
            Self::ImgMarkLossy => "Mark Lossy Formats (JPG/JPEG/WebP)",
        }
    }
}

#[derive(Clone, Copy)]
enum GroupNav {
    First,
    Prev,
    Next,
    Last,
}

/// Apply Exclude List rules to scan output before grouping/ticks.
fn apply_exclude_rules(out: &mut Outcome, ex: &rf_core::folderanalyze::dupes_config::ExcludeOptions) -> usize {
    let mut removed = 0usize;
    out.groups.retain_mut(|g| {
        let size = g.size;
        let before = g.files.len();
        g.files.retain(|d| {
            let (ro, hid, sys, _) = file_attrs(&d.path);
            let is_sym = std::fs::symlink_metadata(&d.path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            !ex.is_excluded(&d.path, size, hid, sys, ro, is_sym)
        });
        removed += before - g.files.len();
        g.files.len() > 1
    });
    removed
}

fn apply_rule_to_group(files: &[Dup], group_size: u64, current: &[bool], rule: SmartRule) -> Vec<bool> {
    let n = files.len();
    if n == 0 {
        return Vec::new();
    }
    let keep_one = |keep: usize| (0..n).map(|i| i != keep).collect();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mark_older_than = |age_ms: i64| {
        files
            .iter()
            .map(|d| now_ms.saturating_sub(format::filetime_to_unix_ms(d.modified)) > age_ms)
            .collect()
    };
    let mark_larger_than = |min_bytes: u64| vec![group_size > min_bytes; n];
    match rule {
        SmartRule::ExceptFirst => keep_one(0),
        SmartRule::ExceptLast => keep_one(n - 1),
        SmartRule::FirstOnly => (0..n).map(|i| i == 0).collect(),
        SmartRule::LastOnly => (0..n).map(|i| i == n - 1).collect(),
        SmartRule::Reverse => current.iter().map(|&b| !b).collect(),
        SmartRule::UnmarkAll => vec![false; n],
        SmartRule::KeepNewest => keep_newest(files),
        SmartRule::KeepOldest => keep_oldest(files),
        SmartRule::OlderThanHour => mark_older_than(3_600 * 1000),
        SmartRule::OlderThanDay => mark_older_than(86_400 * 1000),
        SmartRule::OlderThanWeek => mark_older_than(7 * 86_400 * 1000),
        SmartRule::OlderThanMonth => mark_older_than(30 * 86_400 * 1000),
        SmartRule::OlderThanYear => mark_older_than(365 * 86_400 * 1000),
        SmartRule::KeepLargest | SmartRule::KeepSmallest => {
            if matches!(rule, SmartRule::KeepLargest) { keep_one(0) } else { keep_one(n - 1) }
        }
        SmartRule::LargerThan1KB => mark_larger_than(1024),
        SmartRule::LargerThan1MB => mark_larger_than(1024 * 1024),
        SmartRule::LargerThan10MB => mark_larger_than(10 * 1024 * 1024),
        SmartRule::LargerThan100MB => mark_larger_than(100 * 1024 * 1024),
        SmartRule::LargerThan500MB => mark_larger_than(500 * 1024 * 1024),
        SmartRule::LargerThan1GB => mark_larger_than(1024 * 1024 * 1024),
        SmartRule::ImgKeepPng => {
            let has_png = files
                .iter()
                .any(|d| d.path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("png")).unwrap_or(false));
            if has_png {
                files
                    .iter()
                    .map(|d| !d.path.extension().and_then(|e| e.to_str()).map(|s| s.eq_ignore_ascii_case("png")).unwrap_or(false))
                    .collect()
            } else {
                current.to_vec()
            }
        }
        SmartRule::ImgMarkLossy => files
            .iter()
            .map(|d| {
                d.path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| matches!(s.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "webp"))
                    .unwrap_or(false)
            })
            .collect(),
        SmartRule::DeepestPath => {
            let keep = (0..n).min_by_key(|&i| (files[i].path.components().count(), i)).unwrap_or(0);
            keep_one(keep)
        }
        SmartRule::ShallowestPath => {
            let keep = (0..n).max_by_key(|&i| (files[i].path.components().count(), usize::MAX - i)).unwrap_or(0);
            keep_one(keep)
        }
        SmartRule::LongestPath => {
            let keep = (0..n).min_by_key(|&i| (files[i].path.as_os_str().len(), i)).unwrap_or(0);
            keep_one(keep)
        }
        SmartRule::ShortestPath => {
            let keep = (0..n).max_by_key(|&i| (files[i].path.as_os_str().len(), usize::MAX - i)).unwrap_or(0);
            keep_one(keep)
        }
        SmartRule::LongestName => {
            let keep = (0..n)
                .min_by_key(|&i| (files[i].path.file_name().map(|s| s.len()).unwrap_or(0), i))
                .unwrap_or(0);
            keep_one(keep)
        }
        SmartRule::ShortestName => {
            let keep = (0..n)
                .max_by_key(|&i| (files[i].path.file_name().map(|s| s.len()).unwrap_or(0), usize::MAX - i))
                .unwrap_or(0);
            keep_one(keep)
        }
        // Async rules handled before this function.
        SmartRule::OldestCreated
        | SmartRule::OldestAccessed
        | SmartRule::NewestCreated
        | SmartRule::NewestAccessed
        | SmartRule::ImgLowestRes
        | SmartRule::ImgHighestRes => current.to_vec(),
    }
}

/// The copies one of which is kept: those with other names (hard links) when there are any, as putting one of them away would
/// free nothing (its other names keep the content); all of them otherwise.
fn keepable(files: &[Dup]) -> impl Iterator<Item = (usize, &Dup)> {
    let linked = files.iter().any(|d| !d.links.is_empty());
    files.iter().enumerate().filter(move |(_, d)| !linked || !d.links.is_empty())
}

/// Ticks for a group that keep its newest copy (the first of them on a tie) and tick the others.
pub(crate) fn keep_newest(files: &[Dup]) -> Vec<bool> {
    let keep = keepable(files).max_by(|(i, a), (j, b)| a.modified.cmp(&b.modified).then(j.cmp(i))).map_or(0, |(i, _)| i);
    (0..files.len()).map(|i| i != keep).collect()
}

/// Ticks that keep the oldest copy (the first of them on a tie).
pub(crate) fn keep_oldest(files: &[Dup]) -> Vec<bool> {
    let keep = keepable(files).min_by(|(i, a), (j, b)| a.modified.cmp(&b.modified).then(i.cmp(j))).map_or(0, |(i, _)| i);
    (0..files.len()).map(|i| i != keep).collect()
}

/// Ticks that keep every copy in `folder` (directly in it) and tick the others; `None` when the group has no copy there.
pub(crate) fn keep_in(files: &[Dup], folder: &Path) -> Option<Vec<bool>> {
    let inside: Vec<bool> = files.iter().map(|d| d.path.parent() == Some(folder)).collect();
    inside.iter().any(|&i| i).then(|| inside.iter().map(|&i| !i).collect())
}

/// The ticks with every protected copy left unticked.
pub(crate) fn spare_system(files: &[Dup], mut ticks: Vec<bool>) -> Vec<bool> {
    for (d, t) in files.iter().zip(ticks.iter_mut()) {
        if d.protected {
            *t = false;
        }
    }
    ticks
}

/// Whether file `i` may be ticked: never the last unticked copy of a group (one copy always stays).
pub(crate) fn may_tick(ticks: &[bool], i: usize) -> bool {
    ticks.iter().enumerate().any(|(j, &on)| j != i && !on)
}

fn sys_time_ms(t: std::time::SystemTime) -> Option<u64> {
    t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

#[cfg(windows)]
fn file_attrs(path: &Path) -> (bool, bool, bool, bool) {
    use std::os::windows::fs::MetadataExt;
    let Ok(m) = std::fs::metadata(path) else {
        return (false, false, false, false);
    };
    let a = m.file_attributes();
    (a & 0x01 != 0, a & 0x02 != 0, a & 0x04 != 0, a & 0x20 != 0)
}

#[cfg(not(windows))]
fn file_attrs(_path: &Path) -> (bool, bool, bool, bool) {
    (false, false, false, false)
}

fn append_log(opts: &rf_core::folderanalyze::dupes_config::ProcessingOptions, line: &str) {
    if !opts.log_enabled || opts.log_path.trim().is_empty() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(opts.log_path.trim()) {
        let _ = writeln!(f, "{line}");
    }
}

fn remove_empty_parent(path: &Path) {
    if let Some(par) = path.parent() {
        if std::fs::read_dir(par).map(|mut it| it.next().is_none()).unwrap_or(false) {
            let _ = std::fs::remove_dir(par);
        }
    }
}

fn create_link_for(removed: &Path, target: &Path, kind: LinkKind) -> std::io::Result<()> {
    match kind {
        LinkKind::Shortcut => {
            let lnk = removed.with_extension("lnk");
            rf_win::shortcut::create(&lnk, target).map_err(std::io::Error::other)
        }
        LinkKind::HardLink => std::fs::hard_link(target, removed),
        LinkKind::Symlink => {
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(target, removed)
            }
            #[cfg(not(windows))]
            {
                std::os::unix::fs::symlink(target, removed)
            }
        }
    }
}

fn post_process_files(
    pairs: &[(PathBuf, Option<PathBuf>, u64, u64)],
    processed: &[PathBuf],
    opts: &rf_core::folderanalyze::dupes_config::ProcessingOptions,
    action_tag: &str,
) {
    let set: HashSet<&Path> = processed.iter().map(PathBuf::as_path).collect();
    for (src, sibling, ..) in pairs {
        if !set.contains(src.as_path()) {
            continue;
        }
        append_log(opts, &format!("{action_tag} {}", src.display()));
        if opts.replace_with_link {
            if let Some(keep) = sibling {
                let _ = create_link_for(src, keep, opts.link_kind);
            }
        }
        if opts.delete_empty_parents {
            remove_empty_parent(src);
        }
    }
}

fn build_report(
    groups: &[(u64, Vec<PathBuf>)],
    top_groups_limit: usize,
    top_owners_limit: usize,
    resolve_owners: bool,
) -> ReportData {
    let mut by_type: BTreeMap<String, TypeStatRow> = BTreeMap::new();
    let mut top_groups: Vec<TopGroupRow> = Vec::new();
    let mut by_owner: BTreeMap<String, OwnerStatRow> = BTreeMap::new();
    let mut total_wasted = 0u64;
    let mut total_files = 0usize;

    for (gi, (size, paths)) in groups.iter().enumerate() {
        let copies = paths.len();
        if copies < 2 {
            continue;
        }
        let wasted = size.saturating_mul((copies - 1) as u64);
        total_wasted = total_wasted.saturating_add(wasted);
        total_files += copies;

        let ext = paths[0]
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| format!(".{}", s.to_ascii_lowercase()))
            .unwrap_or_else(|| "(no ext)".to_string());
        let ts = by_type.entry(ext.clone()).or_insert(TypeStatRow {
            label: ext,
            groups: 0,
            files: 0,
            total_bytes: 0,
            wasted_bytes: 0,
        });
        ts.groups += 1;
        ts.files += copies;
        ts.total_bytes = ts.total_bytes.saturating_add(size.saturating_mul(copies as u64));
        ts.wasted_bytes = ts.wasted_bytes.saturating_add(wasted);

        top_groups.push(TopGroupRow {
            group_idx: gi,
            sample_name: paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            copies,
            file_size: *size,
            wasted_bytes: wasted,
        });

        for (pi, p) in paths.iter().enumerate() {
            let owner = if resolve_owners {
                rf_win::folderanalyze::permissions::read_item_security(p)
                    .map(|(o, _, _)| o)
                    .unwrap_or_else(|_| "Unknown".to_string())
            } else {
                "Owner lookup disabled".to_string()
            };
            let os = by_owner.entry(owner.clone()).or_insert(OwnerStatRow {
                owner,
                files: 0,
                total_bytes: 0,
                wasted_bytes: 0,
            });
            os.files += 1;
            os.total_bytes = os.total_bytes.saturating_add(*size);
            if pi > 0 {
                os.wasted_bytes = os.wasted_bytes.saturating_add(*size);
            }
        }
    }

    let mut types: Vec<TypeStatRow> = by_type.into_values().collect();
    types.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));

    top_groups.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));
    top_groups.truncate(top_groups_limit.max(1));

    let mut owners: Vec<OwnerStatRow> = by_owner.into_values().collect();
    owners.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes).then(b.files.cmp(&a.files)));
    owners.truncate(top_owners_limit.max(1));

    ReportData { types, top_groups, owners, total_wasted, total_files }
}

fn btn(id: &'static str, p: &Palette, label: impl Into<SharedString>, primary: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px_3()
        .flex()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .whitespace_nowrap()
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text))
        .when(!primary, |d| d.bg(p.hover).border_1().border_color(p.border).text_color(p.text))
        .when(enabled, |d| d.cursor_pointer().tab_index(0).active(|s| s.opacity(0.8)).when(!primary, |d| d.hover(|s| s.bg(p.pressed))))
        .when(!enabled, |d| d.opacity(0.5))
        .child(label.into())
}

impl Render for DupesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let opts = Self::load_opts();
        let q_count = opts.scan_folders.len();
        let ex_count = opts.exclude.total_rules();
        let r_count = match &self.state {
            State::Done { out, .. } => out.groups.len(),
            _ => 0,
        };
        let tab_btn = |id: &'static str, label: String, which: DupSubTab, cx: &mut Context<Self>| {
            let on = self.sub_tab == which;
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.sub_tab = which;
                    cx.notify();
                }))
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
            .child(tab_btn("dup-tab-list", format!("Scan List ({q_count})"), DupSubTab::ScanList, cx))
            .child(tab_btn("dup-tab-excl", format!("Exclude List ({ex_count})"), DupSubTab::ExcludeList, cx))
            .child(tab_btn(
                "dup-tab-res",
                if r_count > 0 { format!("Results ({r_count})") } else { "Results".into() },
                DupSubTab::Results,
                cx,
            ));

        let body = match self.sub_tab {
            DupSubTab::ScanList => self.render_queue_bar(&p, cx),
            DupSubTab::ExcludeList => {
                self.ensure_exclude_inputs(window, cx);
                self.render_exclude_tab(&p, cx)
            }
            DupSubTab::Results => match &self.state {
                State::Idle => self.render_idle(&p, cx).into_any_element(),
                State::Searching { scan, folder, started } => {
                    let pr = scan.progress();
                    let (files, files_total) = (pr.files_done.load(std::sync::atomic::Ordering::Relaxed), pr.files_total.load(std::sync::atomic::Ordering::Relaxed));
                    let (bytes, bytes_total) = (pr.bytes_done.load(std::sync::atomic::Ordering::Relaxed), pr.bytes_total.load(std::sync::atomic::Ordering::Relaxed));
                    let what = match pr.phase() {
                        Phase::Sizes => t!("Boyutlar karşılaştırılıyor…").to_string(),
                        Phase::Starts => t!("{n} dosyanın başı okunuyor…").replace("{n}", &files_total.to_string()),
                        Phase::Tails => format!("Reading tails (last 64 KB) of {files_total} files…"),
                        Phase::Whole | Phase::Done => t!("{n} dosya tamamen okunuyor…").replace("{n}", &files_total.to_string()),
                    };
                    let frac = if bytes_total > 0 { (bytes as f32 / bytes_total as f32).clamp(0., 1.) } else { 0. };
                    let detail = format!("{files} / {files_total} · {} / {} · {} s", format::size(bytes), format::size(bytes_total), started.elapsed().as_secs());
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(Icon::new(L::Copy).size(px(36.)).text_color(p.accent))
                        .child(div().text_color(p.text).child(what))
                        .child(div().text_xs().text_color(p.text_tertiary).child(folder.to_string_lossy().into_owned()))
                        .child(div().w(px(320.)).h(px(4.)).rounded_full().bg(p.pressed).child(div().h_full().rounded_full().bg(p.accent).w(px(320. * frac))))
                        .child(div().text_sm().text_color(p.text_secondary).child(detail))
                        .child(btn("dup-cancel", &p, t!("İptal"), false, true).on_click(cx.listener(|v, _, _, cx| v.cancel(cx))))
                        .into_any_element()
                }
                State::Done { .. } => self.render_done(&p, cx).into_any_element(),
            },
        };
        v_flex().size_full().overflow_hidden().child(sub_bar).child(div().flex_1().min_h_0().w_full().overflow_hidden().child(body))
    }
}

impl DupesView {
    fn render_idle(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let folder = self.parent.upgrade().and_then(|v| v.read(cx).search_target()).map(|(_, _, f)| f);
        let min = Self::min_bytes(cx);
        let size_line = if min == 0 {
            t!("Her boyuttaki dosya karşılaştırılır (Ayarlar › Dosyalar › Klasör boyutları).").to_string()
        } else {
            t!("{size} altındaki dosyalar dışarıda bırakılır (Ayarlar › Dosyalar › Klasör boyutları).").replace("{size}", &format::size(min))
        };
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .px_6()
            .child(Icon::new(L::Copy).size(px(36.)).text_color(p.accent))
            .child(div().text_color(p.text).child(t!("Aynı içerikteki dosyaları bul")))
            .when_some(folder, |d, f| d.child(div().text_sm().text_color(p.text_secondary).child(f.to_string_lossy().into_owned())))
            .child(div().text_xs().text_color(p.text_tertiary).child(size_line))
            .child(div().text_xs().text_color(p.text_tertiary).child(t!("Karşılaştırmak için dosyalar okunur: büyük bir sürücüde bu biraz sürer.")))
            .when_some(self.note.clone(), |d, n| d.child(div().text_xs().text_color(p.text_secondary).child(n)))
            .child(div().pt_2().child(btn("dup-find", p, t!("Kopyaları bul"), true, true).on_click(cx.listener(|v, _, _, cx| v.start(cx)))))
    }

    fn render_done(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let State::Done { out, folder } = &self.state else { unreachable!() };
        let wasted: u64 = out.groups.iter().map(|g| g.wasted()).sum();
        let ticked = self.ticked();
        let ticked_bytes: u64 = ticked.iter().map(|(.., frees)| frees).sum();
        let always_bin = Self::load_opts().processing.always_recycle_bin;
        let mut summary = if out.groups.is_empty() && self.moved {
            "Duplicates processed.".to_string()
        } else if out.groups.is_empty() {
            t!("Kopya bulunamadı.").to_string()
        } else {
            match out.groups.len() {
                1 => t!("Kopyası olan 1 dosya · {size} boşaltılabilir").to_string(),
                n => t!("Kopyası olan {groups} dosya · {size} boşaltılabilir").replace("{groups}", &n.to_string()),
            }
            .replace("{size}", &format::size(wasted))
        };
        if out.skipped > 0 {
            let skipped = match out.skipped {
                1 => t!("1 dosya okunamadı (kullanımda, erişim yok, yalnızca çevrimiçi ya da değişti)").to_string(),
                n => t!("{n} dosya okunamadı (kullanımda, erişim yok, yalnızca çevrimiçi ya da değişti)").replace("{n}", &n.to_string()),
            };
            summary.push_str(&format!("  ·  {skipped}"));
        }
        let can_proc = !ticked.is_empty() && !self.checking;
        let delete_label = if ticked.is_empty() {
            if always_bin { "Delete Marked".to_string() } else { "Delete Permanently".to_string() }
        } else if always_bin {
            format!("Move {} to Recycle Bin ({})", ticked.len(), format::size(ticked_bytes))
        } else {
            format!("Delete {} Permanently ({})", ticked.len(), format::size(ticked_bytes))
        };
        let has = !out.groups.is_empty();

        let bar = h_flex()
            .px_3()
            .py_2()
            .gap_1p5()
            .items_center()
            .flex_wrap()
            .border_b_1()
            .border_color(p.divider)
            .child(v_flex().flex_1().min_w(px(180.)).child(div().text_sm().text_color(p.text).child(summary)).child(
                div().text_xs().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(folder.to_string_lossy().into_owned()),
            ))
            .when(has, |d| {
                d.child(btn("dup-smart", p, "Smart Select ▾", false, true).on_click(cx.listener(|v, _, window, cx| v.smart_select_menu(window, cx))))
                    .child(btn("dup-opts", p, if self.show_options_panel { "Options ▴" } else { "Options ▾" }, false, true).on_click(cx.listener(|v, _, _, cx| {
                        v.show_options_panel = !v.show_options_panel;
                        cx.notify();
                    })))
            })
            .child(btn("dup-again", p, t!("Yeniden ara"), false, true).on_click(cx.listener(|v, _, _, cx| v.start(cx))))
            .when(has, |d| {
                d.child(
                    h_flex()
                        .gap_0()
                        .child(
                            btn("dup-recycle", p, delete_label, true, can_proc)
                                .rounded_r_none()
                                .when(can_proc, |b| b.on_click(cx.listener(move |v, _, window, cx| v.delete_marked(!always_bin, window, cx)))),
                        )
                        .child(
                            btn("dup-del-dd", p, "▾", true, can_proc)
                                .px_2()
                                .rounded_l_none()
                                .border_l_1()
                                .border_color(rgba(0x00000033))
                                .when(can_proc, |b| b.on_click(cx.listener(|v, _, window, cx| v.delete_dropdown_menu(window, cx)))),
                        ),
                )
            })
            .when(!self.show_bottom_panel, |d| {
                d.child(btn("dup-show-insp", p, "Inspector", false, true).on_click(cx.listener(|v, _, _, cx| {
                    v.show_bottom_panel = true;
                    cx.notify();
                })))
            });

        let note = self.note.clone().map(|n| div().px_3().py_1().text_xs().text_color(p.text_secondary).border_b_1().border_color(p.divider).child(n));
        let options_panel = self.show_options_panel.then(|| self.render_options_panel(p, cx));
        let body = if has {
            let pal = *p;
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    uniform_list("dup-rows", self.rows.len(), cx.processor(move |v, range: std::ops::Range<usize>, _, cx| v.render_rows(range, &pal, cx)))
                        .track_scroll(&self.scroll)
                        .size_full()
                        .p_1(),
                )
                .child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll)
                        .id("dup-rows-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                )
                .into_any_element()
        } else {
            div().flex_1().into_any_element()
        };
        let inspector = self.show_bottom_panel.then(|| self.render_bottom_inspector(p, cx));
        v_flex()
            .size_full()
            .child(bar)
            .children(options_panel)
            .children(note)
            .child(body)
            .children(inspector)
    }

    fn render_rows(&mut self, range: std::ops::Range<usize>, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(out) = self.outcome() else { return Vec::new() };
        range
            .filter_map(|i| {
                let row = *self.rows.get(i)?;
                Some(match row {
                    Row::Head(gi) => {
                        let g = &out.groups[gi];
                        h_flex()
                            .id(("dup-head", i))
                            .w_full()
                            .h(px(ROW_H))
                            .px_2()
                            .gap_2()
                            .items_end()
                            .pb_1()
                            .text_xs()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("{} × {}", format::size(g.size), g.files.len())))
                            .child(div().text_color(p.text_tertiary).child(t!("{size} boşaltılabilir").replace("{size}", &format::size(g.wasted()))))
                            .into_any_element()
                    }
                    Row::File(gi, fi) => {
                        let d = &out.groups[gi].files[fi];
                        let on = self.ticks.get(gi).and_then(|t| t.get(fi)).copied().unwrap_or(false);
                        let is_locked = self.locked.contains(&d.path);
                        let is_focused = self.focused == Some((gi, fi));
                        let name = d.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let dir = d.path.parent().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                        let when = format::datetime(format::filetime_to_unix_ms(d.modified));
                        let links = match d.links.len() {
                            0 => None,
                            1 => Some(t!("+1 sabit bağlantı").to_string()),
                            n => Some(t!("+{n} sabit bağlantı").replace("{n}", &n.to_string())),
                        };
                        h_flex()
                            .id(("dup-file", i))
                            .w_full()
                            .h(px(ROW_H))
                            .px_2()
                            .gap_2()
                            .items_center()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if is_focused { p.accent } else { gpui::transparent_black() })
                            .text_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .when(on, |d| d.bg(p.selection))
                            .child(
                                div()
                                    .id(("dup-chk", i))
                                    .size(px(16.))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .border_1()
                                    .when(on, |d| d.bg(p.accent).border_color(p.accent).child(Icon::new(L::Check).size(px(11.)).text_color(p.accent_text)))
                                    .when(!on, |d| d.border_color(p.text_tertiary))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        cx.stop_propagation();
                                        v.toggle(gi, fi, cx);
                                        v.focus_file(gi, fi, cx);
                                    })),
                            )
                            .child(div().flex_shrink_0().max_w(px(260.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(if is_locked { format!("🔒 {name}") } else { name }))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(p.text_tertiary).child(dir))
                            .children(links.map(|l| div().flex_shrink_0().text_xs().text_color(p.text_tertiary).child(l)))
                            .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(when))
                            .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| {
                                if ev.click_count() >= 2 {
                                    if let Some(d) = v.outcome().and_then(|o| o.groups.get(gi)).and_then(|g| g.files.get(fi)) {
                                        crate::folder_view::open_in_background(d.path.clone(), cx);
                                    }
                                } else {
                                    v.focus_file(gi, fi, cx);
                                }
                            }))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |v, _: &MouseDownEvent, window, cx| v.file_menu(gi, fi, window, cx)))
                            .into_any_element()
                    }
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{SmartRule, apply_rule_to_group, build_report, keep_in, keep_newest, keep_oldest, may_tick, spare_system};
    use rf_win::duplicates::Dup;
    use std::path::{Path, PathBuf};

    fn dup(path: &str, modified: u64) -> Dup {
        Dup { path: path.into(), modified, links: Vec::new(), protected: false }
    }

    fn guarded(path: &str, modified: u64) -> Dup {
        Dup { protected: true, ..dup(path, modified) }
    }

    #[test]
    fn protected_copies_are_never_ticked_by_themselves() {
        let g = vec![guarded(r"C:\Windows\System32\a.dll", 1), guarded(r"C:\Windows\WinSxS\x\a.dll", 3), dup(r"C:\Users\me\a.dll", 2)];
        assert_eq!(spare_system(&g, keep_newest(&g)), vec![false, false, true]);
        let all = vec![guarded(r"C:\Windows\a", 1), guarded(r"C:\ProgramData\a", 2)];
        assert_eq!(spare_system(&all, keep_newest(&all)), vec![false, false]);
        assert_eq!(spare_system(&all, keep_oldest(&all)), vec![false, false]);
        let mixed = vec![dup(r"C:\Users\me\a", 1), guarded(r"C:\Program Files\App\a", 2)];
        assert_eq!(spare_system(&mixed, keep_newest(&mixed)), vec![true, false]);
    }

    #[test]
    fn the_newest_or_the_oldest_copy_stays() {
        let g = [dup(r"C:\a\x", 5), dup(r"C:\b\x", 9), dup(r"C:\c\x", 1)];
        assert_eq!(keep_newest(&g), vec![true, false, true]);
        assert_eq!(keep_oldest(&g), vec![true, true, false]);
        let tie = [dup(r"C:\a\x", 3), dup(r"C:\b\x", 3)];
        assert_eq!(keep_newest(&tie), vec![false, true]);
        assert_eq!(keep_oldest(&tie), vec![false, true]);
    }

    #[test]
    fn a_copy_with_other_names_is_the_one_kept() {
        let mut g = [dup(r"C:\a\x", 5), dup(r"C:\b\x", 9), dup(r"C:\c\x", 1)];
        g[2].links.push(r"C:\d\x".into());
        assert_eq!(keep_newest(&g), vec![true, true, false]);
        assert_eq!(keep_oldest(&g), vec![true, true, false]);
    }

    #[test]
    fn the_copies_in_a_folder_stay() {
        let g = [dup(r"C:\keep\x", 1), dup(r"C:\other\x", 2), dup(r"C:\keep\y", 3)];
        assert_eq!(keep_in(&g, Path::new(r"C:\keep")), Some(vec![false, true, false]));
        assert_eq!(keep_in(&g, Path::new(r"C:\none")), None);
        assert_eq!(keep_in(&g, Path::new(r"C:\")), None);
    }

    #[test]
    fn the_last_copy_cannot_be_ticked() {
        assert!(may_tick(&[false, false], 0));
        assert!(!may_tick(&[false, true], 0));
        assert!(!may_tick(&[true, true, false], 2));
        assert!(may_tick(&[true, false, false], 2));
    }

    #[test]
    fn smart_rules_mark_expected_copies() {
        let g = [
            dup(r"C:\a\short.png", 10),
            dup(r"C:\a\deep\sub\very_long_name.png", 20),
        ];
        assert_eq!(apply_rule_to_group(&g, 100, &[false, true], SmartRule::ExceptFirst), vec![false, true]);
        assert_eq!(apply_rule_to_group(&g, 100, &[false, true], SmartRule::ExceptLast), vec![true, false]);
        assert_eq!(apply_rule_to_group(&g, 100, &[false, true], SmartRule::Reverse), vec![true, false]);
        assert_eq!(apply_rule_to_group(&g, 100, &[true, true], SmartRule::UnmarkAll), vec![false, false]);
        assert_eq!(apply_rule_to_group(&g, 100, &[false, false], SmartRule::DeepestPath), vec![false, true]);
        assert_eq!(apply_rule_to_group(&g, 100, &[false, false], SmartRule::LongestName), vec![false, true]);
    }

    #[test]
    fn build_report_aggregates_types_and_top_groups() {
        let groups = vec![
            (1000u64, vec![PathBuf::from(r"C:\a.png"), PathBuf::from(r"C:\b.png")]),
            (500u64, vec![PathBuf::from(r"C:\c.jpg"), PathBuf::from(r"C:\d.jpg"), PathBuf::from(r"C:\e.jpg")]),
        ];
        let rep = build_report(&groups, 10, 10, false);
        assert_eq!(rep.total_wasted, 2000);
        assert_eq!(rep.total_files, 5);
        assert_eq!(rep.types.len(), 2);
        assert_eq!(rep.top_groups.len(), 2);
        assert_eq!(rep.owners.len(), 1);
    }
}
