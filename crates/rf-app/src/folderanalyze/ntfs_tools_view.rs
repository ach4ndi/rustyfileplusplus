//! Tier 1 NTFS Tools tab (`ToolKind::NtfsTools`):
//! - `Streams & Zone.ID`: Alternate Data Streams + Mark-of-the-Web inspection & Unblock (no admin needed)
//! - `USN Journal`: Recent NTFS Change Journal entries (read-only, admin usually required)
//! - `Volume Info`: NTFS Volume metadata via `FSCTL_GET_NTFS_VOLUME_DATA`
//! - `Fragmentation`: Batch / per-file cluster & sector fragmentation inspector (`FSCTL_GET_RETRIEVAL_POINTERS`)
//! - `Bad Sectors`: Non-admin batch / per-file read verification with logical sector mapping

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::ntfs_tools::{FileBadSectorReport, FileFragReport, NtfsToolsConfig};
use rf_core::format;
use rf_win::folderanalyze::ntfs_tools as win_ntfs;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum NtfsTab {
    #[default]
    Streams,
    UsnJournal,
    VolumeInfo,
    Fragmentation,
    BadSectors,
}

static NEXT_TARGETS: Mutex<Option<(Vec<PathBuf>, Option<NtfsTab>)>> = Mutex::new(None);

/// Stage selected files/folders and optional initial tab before opening `ToolKind::NtfsTools`.
pub fn set_next_targets(paths: Vec<PathBuf>, initial_tab: Option<NtfsTab>) {
    if let Ok(mut g) = NEXT_TARGETS.lock() {
        *g = Some((paths, initial_tab));
    }
}

fn take_next_targets() -> Option<(Vec<PathBuf>, Option<NtfsTab>)> {
    NEXT_TARGETS.lock().ok().and_then(|mut g| g.take())
}

enum ScanKind {
    Frag,
    BadSectors,
}

struct BgScanState {
    kind: ScanKind,
    done: u64,
    total: u64,
    current_path: String,
    finished: bool,
    frag_results: Vec<FileFragReport>,
    bad_results: Vec<FileBadSectorReport>,
}

pub struct NtfsToolsState {
    pub target: PathBuf,
    pub batch_targets: Vec<PathBuf>,
    pub active_tab: NtfsTab,
    pub streams: Vec<win_ntfs::StreamEntry>,
    pub streams_loaded: bool,
    pub usn_entries: Vec<win_ntfs::UsnEntry>,
    pub usn_error: Option<String>,
    pub usn_loaded: bool,
    pub volume_info: Option<win_ntfs::VolumeInfo>,
    pub volume_error: Option<String>,
    pub volume_loaded: bool,
    pub frag_reports: Vec<FileFragReport>,
    pub frag_loaded: bool,
    pub frag_only_fragmented: bool,
    pub frag_recursive: bool,
    pub frag_expanded: Option<usize>,
    pub bad_reports: Vec<FileBadSectorReport>,
    pub bad_loaded: bool,
    pub bad_only_errors: bool,
    pub bad_chunk_kb: u32,
    pub bad_expanded: Option<usize>,
    pub scanning: bool,
    pub scan_progress: (u64, u64, String),
    cancel_flag: Option<Arc<AtomicBool>>,
    bg_state: Option<Arc<Mutex<BgScanState>>>,
    pub notice: Option<String>,
    pub scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
}

impl NtfsToolsState {
    pub fn new(target: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let staged = take_next_targets();
        let (batch_targets, active_tab) = match staged {
            Some((paths, tab)) if !paths.is_empty() => (paths, tab.unwrap_or(NtfsTab::Streams)),
            Some((_, tab)) => (vec![target.clone()], tab.unwrap_or(NtfsTab::Streams)),
            None => (vec![target.clone()], NtfsTab::Streams),
        };
        let cfg = config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        Self {
            target,
            batch_targets,
            active_tab,
            streams: Vec::new(),
            streams_loaded: false,
            usn_entries: Vec::new(),
            usn_error: None,
            usn_loaded: false,
            volume_info: None,
            volume_error: None,
            volume_loaded: false,
            frag_reports: Vec::new(),
            frag_loaded: false,
            frag_only_fragmented: cfg.frag_only_fragmented,
            frag_recursive: cfg.frag_recursive,
            frag_expanded: None,
            bad_reports: Vec::new(),
            bad_loaded: false,
            bad_only_errors: cfg.bad_only_errors,
            bad_chunk_kb: cfg.bad_sector_chunk_kb.clamp(4, 1024),
            bad_expanded: None,
            scanning: false,
            scan_progress: (0, 0, String::new()),
            cancel_flag: None,
            bg_state: None,
            notice: None,
            scroll: ScrollHandle::new(),
            config_dir,
        }
    }

    pub fn ensure_loaded(&mut self) {
        self.poll_scan();
        match self.active_tab {
            NtfsTab::Streams if !self.streams_loaded => self.reload_streams(),
            NtfsTab::UsnJournal if !self.usn_loaded => self.reload_usn(),
            NtfsTab::VolumeInfo if !self.volume_loaded => self.reload_volume(),
            NtfsTab::Fragmentation if !self.frag_loaded && !self.scanning => self.start_frag_scan(),
            NtfsTab::BadSectors if !self.bad_loaded && !self.scanning => self.start_bad_sector_scan(),
            _ => {}
        }
    }

    pub fn save_filter_prefs(&self) {
        if let Some(dir) = &self.config_dir {
            let mut cfg = NtfsToolsConfig::load(dir);
            cfg.frag_recursive = self.frag_recursive;
            cfg.frag_only_fragmented = self.frag_only_fragmented;
            cfg.bad_only_errors = self.bad_only_errors;
            cfg.bad_sector_chunk_kb = self.bad_chunk_kb;
            cfg.save(dir);
        }
    }

    pub fn stop_scan(&mut self) {
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::Relaxed);
            self.notice = Some("Stopping scan…".into());
        }
    }

    pub fn poll_scan(&mut self) -> bool {
        let Some(bg) = self.bg_state.clone() else {
            return false;
        };
        let Ok(mut g) = bg.lock() else {
            return false;
        };
        self.scan_progress = (g.done, g.total, g.current_path.clone());
        if g.finished {
            match g.kind {
                ScanKind::Frag => {
                    self.frag_reports = std::mem::take(&mut g.frag_results);
                    self.frag_loaded = true;
                    let frag_cnt = self.frag_reports.iter().filter(|r| r.is_fragmented()).count();
                    self.notice = Some(format!(
                        "Fragmentation scan finished: {} file(s), {} fragmented.",
                        self.frag_reports.len(),
                        frag_cnt
                    ));
                }
                ScanKind::BadSectors => {
                    self.bad_reports = std::mem::take(&mut g.bad_results);
                    self.bad_loaded = true;
                    let bad_cnt = self.bad_reports.iter().filter(|r| !r.bad_ranges.is_empty() || r.error.is_some()).count();
                    self.notice = Some(format!(
                        "Bad sector scan finished: {} file(s), {} with read/sector errors.",
                        self.bad_reports.len(),
                        bad_cnt
                    ));
                }
            }
            self.scanning = false;
            self.cancel_flag = None;
            self.bg_state = None;
            return true;
        }
        true
    }

    pub fn start_frag_scan(&mut self) {
        if self.scanning {
            return;
        }
        let mut cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        cfg.frag_recursive = self.frag_recursive;
        let targets = self.batch_targets.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let bg = Arc::new(Mutex::new(BgScanState {
            kind: ScanKind::Frag,
            done: 0,
            total: 0,
            current_path: String::new(),
            finished: false,
            frag_results: Vec::new(),
            bad_results: Vec::new(),
        }));
        self.scanning = true;
        self.frag_expanded = None;
        self.cancel_flag = Some(cancel.clone());
        self.bg_state = Some(bg.clone());
        self.notice = Some("Scanning file fragmentation…".into());
        std::thread::spawn(move || {
            let res = win_ntfs::scan_fragmentation_batch(&targets, &cfg, &cancel, |done, total, p| {
                if let Ok(mut g) = bg.lock() {
                    g.done = done as u64;
                    g.total = total as u64;
                    g.current_path = p.display().to_string();
                }
            });
            if let Ok(mut g) = bg.lock() {
                g.frag_results = res;
                g.finished = true;
            }
        });
    }

    pub fn start_bad_sector_scan(&mut self) {
        if self.scanning {
            return;
        }
        let mut cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        cfg.frag_recursive = self.frag_recursive;
        cfg.bad_sector_chunk_kb = self.bad_chunk_kb.clamp(4, 1024);
        let targets = self.batch_targets.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let bg = Arc::new(Mutex::new(BgScanState {
            kind: ScanKind::BadSectors,
            done: 0,
            total: 0,
            current_path: String::new(),
            finished: false,
            frag_results: Vec::new(),
            bad_results: Vec::new(),
        }));
        self.scanning = true;
        self.bad_expanded = None;
        self.cancel_flag = Some(cancel.clone());
        self.bg_state = Some(bg.clone());
        self.notice = Some("Verifying files for bad sectors…".into());
        std::thread::spawn(move || {
            let res = win_ntfs::scan_bad_sectors_batch(&targets, &cfg, &cancel, |done, total, p| {
                if let Ok(mut g) = bg.lock() {
                    g.done = done;
                    g.total = total;
                    g.current_path = p.display().to_string();
                }
            });
            if let Ok(mut g) = bg.lock() {
                g.bad_results = res;
                g.finished = true;
            }
        });
    }

    pub fn reload_streams(&mut self) {
        let cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        self.streams = win_ntfs::scan_streams(&self.target, &cfg);
        self.streams_loaded = true;
    }

    pub fn unblock_at(&mut self, idx: usize) {
        if let Some(s) = self.streams.get(idx) {
            let p = s.path.clone();
            match win_ntfs::remove_zone_identifier(&p) {
                Ok(_) => {
                    self.notice = Some(format!("Unblocked {}", p.display()));
                    self.reload_streams();
                }
                Err(e) => self.notice = Some(e),
            }
        }
    }

    pub fn reload_usn(&mut self) {
        let cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        match win_ntfs::read_usn_journal(&self.target, cfg.usn_max_entries.max(50)) {
            Ok(v) => {
                self.usn_entries = v;
                self.usn_error = None;
            }
            Err(e) => {
                self.usn_entries.clear();
                self.usn_error = Some(e);
            }
        }
        self.usn_loaded = true;
    }

    pub fn reload_volume(&mut self) {
        match win_ntfs::query_volume_info(&self.target) {
            Ok(v) => {
                self.volume_info = Some(v);
                self.volume_error = None;
            }
            Err(e) => {
                self.volume_info = None;
                self.volume_error = Some(e);
            }
        }
        self.volume_loaded = true;
    }
}

pub fn render_ntfs_tools<V: 'static>(
    state: &NtfsToolsState,
    p: &Palette,
    cx: &mut Context<V>,
    on_tab: impl Fn(&mut V, NtfsTab, &mut Context<V>) + 'static + Clone,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_unblock: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_mut: impl Fn(&mut V, Box<dyn FnOnce(&mut NtfsToolsState)>, &mut Context<V>) + 'static + Clone,
    on_pick_target: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let tab_btn = |id: usize, label: String, tab: NtfsTab, cx: &mut Context<V>| {
        let on = state.active_tab == tab;
        let cb = on_tab.clone();
        div()
            .id(("nt-tb", id))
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

    let frag_cnt_tab = state.frag_reports.iter().filter(|r| r.is_fragmented()).count();
    let bad_cnt_tab = state.bad_reports.iter().filter(|r| !r.bad_ranges.is_empty() || r.error.is_some()).count();
    let frag_lbl = if state.frag_reports.is_empty() {
        "Fragmentation (0)".into()
    } else {
        format!("Fragmentation ({frag_cnt_tab}/{})", state.frag_reports.len())
    };
    let bad_lbl = if state.bad_reports.is_empty() {
        "Bad Sectors (0)".into()
    } else {
        format!("Bad Sectors ({bad_cnt_tab}/{})", state.bad_reports.len())
    };
    let cb_ref = on_refresh.clone();
    let header = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(tab_btn(0, format!("Streams & Zone.ID ({})", state.streams.len()), NtfsTab::Streams, cx))
        .child(tab_btn(1, format!("USN Journal ({})", state.usn_entries.len()), NtfsTab::UsnJournal, cx))
        .child(tab_btn(2, "Volume Info".into(), NtfsTab::VolumeInfo, cx))
        .child(tab_btn(3, frag_lbl, NtfsTab::Fragmentation, cx))
        .child(tab_btn(4, bad_lbl, NtfsTab::BadSectors, cx))
        .child(div().flex_1())
        .child({
            let tab_csv = state.active_tab;
            let streams_csv: Vec<(String, String, u64)> = state.streams.iter().map(|s| (s.path.display().to_string(), s.stream_name.clone(), s.size)).collect();
            let usn_csv: Vec<(i64, String, String)> = state.usn_entries.iter().map(|u| (u.usn, u.reason.clone(), u.file_name.clone())).collect();
            let frag_csv: Vec<(String, u64, usize, u64, String, String)> = state.frag_reports.iter().map(|f| (f.path.display().to_string(), f.size, f.fragments, f.total_clusters, f.sector_summary(), f.error.clone().unwrap_or_else(|| if f.is_fragmented() { "Fragmented".into() } else { "Contiguous".into() }))).collect();
            let bad_csv: Vec<(String, u64, u64, usize, String)> = state.bad_reports.iter().map(|b| (b.path.display().to_string(), b.size, b.bytes_read, b.bad_ranges.len(), b.bad_ranges.first().and_then(|h| h.sector_start).map(|s| s.to_string()).unwrap_or_else(|| "—".into()))).collect();
            let dir_csv = state.target.clone();
            div()
                .id("nt-exp-csv")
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
                .on_click(cx.listener(move |_, _, _, _| {
                    let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
                    let (name, body) = match tab_csv {
                        NtfsTab::UsnJournal => {
                            let mut o = String::from("USN,Reason,FileName\n");
                            for (u, r, f) in &usn_csv {
                                o.push_str(&format!("{u},{},{}\n", esc(r), esc(f)));
                            }
                            ("ntfs_usn_journal.csv", o)
                        }
                        NtfsTab::Fragmentation => {
                            let mut o = String::from("FilePath,Size,Fragments,Clusters,Sectors,Status\n");
                            for (fp, sz, fr, cl, sec, st) in &frag_csv {
                                o.push_str(&format!("{},{sz},{fr},{cl},{},{}\n", esc(fp), esc(sec), esc(st)));
                            }
                            ("ntfs_fragmentation.csv", o)
                        }
                        NtfsTab::BadSectors => {
                            let mut o = String::from("FilePath,Size,BytesRead,BadRangeCount,FirstBadSector\n");
                            for (fp, sz, br, cnt, sec) in &bad_csv {
                                o.push_str(&format!("{},{sz},{br},{cnt},{}\n", esc(fp), esc(sec)));
                            }
                            ("ntfs_bad_sectors.csv", o)
                        }
                        _ => {
                            let mut o = String::from("FilePath,StreamName,Size\n");
                            for (fp, sn, sz) in &streams_csv {
                                o.push_str(&format!("{},{},{sz}\n", esc(fp), esc(sn)));
                            }
                            ("ntfs_streams.csv", o)
                        }
                    };
                    let base = if dir_csv.is_dir() { dir_csv.clone() } else { dir_csv.parent().map(|p| p.to_path_buf()).unwrap_or_default() };
                    let _ = std::fs::write(base.join(name), body);
                }))
                .child("Export CSV")
        })
        .child(
            div()
                .id("nt-ref")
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
                .on_click(cx.listener(move |v, _, _, cx| cb_ref(v, cx)))
                .child("Refresh"),
        );

    let body: AnyElement = match state.active_tab {
        NtfsTab::Streams => {
            let mut list = v_flex().id("nt-str").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1p5();
            if state.streams.is_empty() {
                list = list.child(div().text_sm().text_color(p.text_tertiary).child("No alternate data streams found on this target."));
            } else {
                for (i, st) in state.streams.iter().enumerate() {
                    let is_zone = st.zone.is_some();
                    let cb_ub = on_unblock.clone();
                    list = list.child(
                        v_flex()
                            .id(("nt-se", i))
                            .p_2p5()
                            .gap_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().flex_1().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().whitespace_nowrap().child(format!("{}{}", st.path.display(), st.stream_name)))
                                    .child(div().text_xs().text_color(p.text_tertiary).child(format::size(st.size)))
                                    .when(is_zone, |d| {
                                        d.child(
                                            div()
                                                .id(("nt-ub", i))
                                                .px_2()
                                                .py_0p5()
                                                .rounded(theme::RADIUS_SM)
                                                .bg(p.accent)
                                                .text_xs()
                                                .text_color(rgb(0x0b120e))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |v, _, _, cx| cb_ub(v, i, cx)))
                                                .child("Unblock"),
                                        )
                                    }),
                            )
                            .when_some(st.zone.as_ref(), |d, z| {
                                d.child(div().text_xs().text_color(p.text_secondary).child(format!("Zone: {}", z.zone_label())))
                                    .when_some(z.host_url.as_ref(), |d, u| d.child(div().text_xs().text_color(p.text_tertiary).child(format!("HostUrl: {u}"))))
                                    .when_some(z.referrer_url.as_ref(), |d, u| d.child(div().text_xs().text_color(p.text_tertiary).child(format!("ReferrerUrl: {u}"))))
                            }),
                    );
                }
            }
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(list)
                .child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                        .id("nt-str-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                )
                .into_any_element()
        }
        NtfsTab::UsnJournal => {
            if let Some(err) = &state.usn_error {
                div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
            } else {
                let mut list = v_flex().id("nt-usn").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll();
                if state.usn_entries.is_empty() {
                    list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child("No USN journal records returned."));
                } else {
                    for (i, e) in state.usn_entries.iter().enumerate() {
                        let fn_cp = e.file_name.clone();
                        let rs_cp = e.reason.clone();
                        list = list.child(
                            h_flex()
                                .id(("nt-ue", i))
                                .px_3()
                                .py_1()
                                .gap_2()
                                .border_b_1()
                                .border_color(p.divider)
                                .hover(|s| s.bg(p.hover))
                                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                    use gpui_kit::assets::IconName as L;
                                    let f1 = fn_cp.clone();
                                    let r1 = rs_cp.clone();
                                    let items = vec![
                                        Item::action("Copy File Name", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(f1.clone()));
                                        }),
                                        Item::action("Copy Reason", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(r1.clone()));
                                        }),
                                    ];
                                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                }))
                                .child(div().w(px(110.)).text_xs().text_color(p.text_tertiary).child(format!("{}", e.usn)))
                                .child(div().w(px(220.)).text_xs().text_color(p.accent).overflow_hidden().whitespace_nowrap().child(e.reason.clone()))
                                .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(e.file_name.clone())),
                        );
                    }
                }
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(list)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                            .id("nt-usn-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    )
                    .into_any_element()
            }
        }
        NtfsTab::VolumeInfo => {
            if let Some(err) = &state.volume_error {
                div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
            } else if let Some(v) = &state.volume_info {
                let row = |k: &'static str, val: String| {
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().w(px(220.)).text_xs().text_color(p.text_secondary).child(k))
                        .child(div().text_xs().font_family("Consolas").text_color(p.text).child(val))
                };
                v_flex()
                    .p_4()
                    .child(
                        v_flex()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(row("Drive", v.drive.clone()))
                            .child(row("Volume Serial", v.serial.clone()))
                            .child(row("Bytes / Sector", format!("{}", v.bytes_per_sector)))
                            .child(row("Bytes / Cluster", format!("{}", v.bytes_per_cluster)))
                            .child(row("Bytes / File Record", format!("{}", v.bytes_per_file_record)))
                            .child(row("Total Sectors", format!("{}", v.total_sectors)))
                            .child(row("Total Clusters", format!("{}", v.total_clusters)))
                            .child(row("Free Clusters", format!("{}", v.free_clusters)))
                            .child(row("Reserved Clusters", format!("{}", v.total_reserved)))
                            .child(row("MFT Valid Data Length", format::size(v.mft_valid_data_length)))
                            .child(row("MFT Start LCN", format!("{}", v.mft_start_lcn)))
                            .child(row("MFT Mirror Start LCN", format!("{}", v.mft2_start_lcn))),
                    )
                    .into_any_element()
            } else {
                div().flex_1().p_6().text_sm().text_color(p.text_tertiary).child("Loading NTFS volume metadata…").into_any_element()
            }
        }
        NtfsTab::Fragmentation => {
            let pill = |id: &'static str, lbl: String, on: bool, f: Box<dyn FnOnce(&mut NtfsToolsState)>, cx: &mut Context<V>| {
                let cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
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
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(op) = cell.borrow_mut().take() {
                            cb(v, op, cx);
                        }
                    }))
                    .child(lbl)
            };
            let target_summary = if state.batch_targets.len() == 1 {
                state.batch_targets[0].display().to_string()
            } else {
                format!("{} selected item(s) (folder/file scope only)", state.batch_targets.len())
            };
            let cb_pf1 = on_pick_target.clone();
            let cb_pf2 = on_pick_target.clone();
            let frag_count = state.frag_reports.iter().filter(|r| r.is_fragmented()).count();
            let sub_bar = v_flex()
                .flex_shrink_0()
                .border_b_1()
                .border_color(p.divider)
                .child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .gap_1p5()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().text_xs().text_color(p.text_secondary).child("Target:"))
                        .child(div().flex_1().min_w_0().text_xs().font_family("Consolas").text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(target_summary))
                        .child(div().id("nt-fr-pf").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text).cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_pf1(v, true, cx))).child("Pick Folder…"))
                        .child(div().id("nt-fr-pfi").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text).cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_pf2(v, false, cx))).child("Pick Files…")),
                )
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_1p5()
                        .items_center()
                        .child(pill("nt-fr-rec", format!("[{}] Recursive", if state.frag_recursive { "✓" } else { " " }), state.frag_recursive, Box::new(|s| { s.frag_recursive = !s.frag_recursive; s.save_filter_prefs(); }), cx))
                        .child(pill("nt-fr-flt", format!("[{}] Only Fragmented ({frag_count})", if state.frag_only_fragmented { "✓" } else { " " }), state.frag_only_fragmented, Box::new(|s| { s.frag_only_fragmented = !s.frag_only_fragmented; s.save_filter_prefs(); }), cx))
                        .when(state.scanning, |d| {
                            d.child(pill("nt-fr-stop", "Stop".into(), false, Box::new(|s| s.stop_scan()), cx))
                                .child(div().text_xs().text_color(p.accent).child(format!("{}/{} · {}", state.scan_progress.0, state.scan_progress.1, state.scan_progress.2)))
                        })
                        .when(!state.scanning, |d| {
                            d.child(pill("nt-fr-go", "Scan Now".into(), true, Box::new(|s| s.start_frag_scan()), cx))
                        }),
                );

            let mut list = v_flex().id("nt-frag").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll();
            let shown: Vec<(usize, &FileFragReport)> = state
                .frag_reports
                .iter()
                .enumerate()
                .filter(|(_, r)| !state.frag_only_fragmented || r.is_fragmented())
                .collect();
            if shown.is_empty() {
                list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child(if state.scanning { "Scanning file fragmentation…" } else { "No matching files." }));
            } else {
                for (row_i, (orig_i, r)) in shown.into_iter().take(1000).enumerate() {
                    let expanded = state.frag_expanded == Some(orig_i);
                    let cb_exp = on_mut.clone();
                    let rp = r.path.clone();
                    let sec_sum = r.sector_summary();
                    let st_col = if r.error.is_some() {
                        rgb(0xef4444)
                    } else if r.is_fragmented() {
                        rgb(0xf97316)
                    } else {
                        rgb(0x22c55e)
                    };
                    let mut block = v_flex()
                        .id(("nt-fr-r", row_i))
                        .border_b_1()
                        .border_color(p.divider)
                        .child(
                            h_flex()
                                .id(("nt-fr-h", row_i))
                                .px_3()
                                .py_1()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cb_exp(v, Box::new(move |s| {
                                        s.frag_expanded = if s.frag_expanded == Some(orig_i) { None } else { Some(orig_i) };
                                    }), cx);
                                }))
                                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                    use gpui_kit::assets::IconName as L;
                                    let p_open = rp.clone();
                                    let p_tab = rp.clone();
                                    let p_cp = rp.display().to_string();
                                    let s_cp = sec_sum.clone();
                                    let items = vec![
                                        Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, _| {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }),
                                        Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                            crate::workspace::open_path_select_in_tab(p_tab.clone(), window, cx);
                                        }),
                                        Item::Separator,
                                        Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                        }),
                                        Item::action("Copy Sector Range(s)", MenuIcon::Lucide(L::Database), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(s_cp.clone()));
                                        }),
                                    ];
                                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                }))
                                .child(div().w(px(280.)).flex_shrink_0().text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(r.path.display().to_string()))
                                .child(div().w(px(72.)).flex_shrink_0().text_xs().text_color(p.text_secondary).child(format::size(r.size)))
                                .child(div().w(px(86.)).flex_shrink_0().text_xs().text_color(st_col).child(format!("{} frag(s)", r.fragments)))
                                .child(div().w(px(86.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(format!("{} clust", r.total_clusters)))
                                .child(div().flex_1().min_w_0().text_xs().font_family("Consolas").text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(r.error.clone().unwrap_or_else(|| r.sector_summary()))),
                        );
                    if expanded && !r.extents.is_empty() {
                        let mut ex_box = v_flex().px_6().py_1p5().gap_0p5().bg(p.pressed);
                        for ex in r.extents.iter().take(64) {
                            let line = match (ex.start_sector, ex.end_sector) {
                                (Some(s), Some(e)) => format!("VCN {}  |  LCN {}  |  {} cluster(s)  |  Sectors {}..{}", ex.vcn_start, ex.lcn_start, ex.clusters, s, e),
                                _ => format!("VCN {}  |  Sparse Hole  |  {} cluster(s)", ex.vcn_start, ex.clusters),
                            };
                            ex_box = ex_box.child(div().text_xs().font_family("Consolas").text_color(p.text_secondary).child(line));
                        }
                        if r.extents.len() > 64 {
                            ex_box = ex_box.child(div().text_xs().text_color(p.text_tertiary).child(format!("… and {} more extent(s) (use Export CSV for all)", r.extents.len() - 64)));
                        }
                        block = block.child(ex_box);
                    }
                    list = list.child(block);
                }
            }
            v_flex()
                .flex_1()
                .min_h_0()
                .child(sub_bar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(list)
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                                .id("nt-frag-scroll")
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                        ),
                )
                .into_any_element()
        }
        NtfsTab::BadSectors => {
            let pill = |id: &'static str, lbl: String, on: bool, f: Box<dyn FnOnce(&mut NtfsToolsState)>, cx: &mut Context<V>| {
                let cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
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
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(op) = cell.borrow_mut().take() {
                            cb(v, op, cx);
                        }
                    }))
                    .child(lbl)
            };
            let target_summary = if state.batch_targets.len() == 1 {
                state.batch_targets[0].display().to_string()
            } else {
                format!("{} selected item(s) (folder/file scope only)", state.batch_targets.len())
            };
            let cb_pf1 = on_pick_target.clone();
            let cb_pf2 = on_pick_target.clone();
            let bad_count = state.bad_reports.iter().filter(|r| !r.bad_ranges.is_empty() || r.error.is_some()).count();
            let sub_bar = v_flex()
                .flex_shrink_0()
                .border_b_1()
                .border_color(p.divider)
                .child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .gap_1p5()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().text_xs().text_color(p.text_secondary).child("Target:"))
                        .child(div().flex_1().min_w_0().text_xs().font_family("Consolas").text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(target_summary))
                        .child(div().id("nt-bs-pf").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text).cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_pf1(v, true, cx))).child("Pick Folder…"))
                        .child(div().id("nt-bs-pfi").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text).cursor_pointer().hover(|s| s.bg(p.hover)).on_click(cx.listener(move |v, _, _, cx| cb_pf2(v, false, cx))).child("Pick Files…")),
                )
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_1p5()
                        .items_center()
                        .child(pill("nt-bs-rec", format!("[{}] Recursive", if state.frag_recursive { "✓" } else { " " }), state.frag_recursive, Box::new(|s| { s.frag_recursive = !s.frag_recursive; s.save_filter_prefs(); }), cx))
                        .child(pill("nt-bs-flt", format!("[{}] Only Bad Sectors ({bad_count})", if state.bad_only_errors { "✓" } else { " " }), state.bad_only_errors, Box::new(|s| { s.bad_only_errors = !s.bad_only_errors; s.save_filter_prefs(); }), cx))
                        .child(pill("nt-bs-64", "64 KB".into(), state.bad_chunk_kb == 64, Box::new(|s| s.bad_chunk_kb = 64), cx))
                        .child(pill("nt-bs-256", "256 KB".into(), state.bad_chunk_kb == 256, Box::new(|s| s.bad_chunk_kb = 256), cx))
                        .child(pill("nt-bs-1m", "1 MB".into(), state.bad_chunk_kb == 1024, Box::new(|s| s.bad_chunk_kb = 1024), cx))
                        .when(state.scanning, |d| {
                            d.child(pill("nt-bs-stop", "Stop".into(), false, Box::new(|s| s.stop_scan()), cx))
                                .child(div().text_xs().text_color(p.accent).child(format!("{}/{} · {}", format::size(state.scan_progress.0), format::size(state.scan_progress.1), state.scan_progress.2)))
                        })
                        .when(!state.scanning, |d| {
                            d.child(pill("nt-bs-go", "Verify Now".into(), true, Box::new(|s| s.start_bad_sector_scan()), cx))
                        }),
                );

            let mut list = v_flex().id("nt-bad").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll();
            let shown: Vec<(usize, &FileBadSectorReport)> = state
                .bad_reports
                .iter()
                .enumerate()
                .filter(|(_, r)| !state.bad_only_errors || !r.bad_ranges.is_empty() || r.error.is_some())
                .collect();
            if shown.is_empty() {
                list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child(if state.scanning { "Verifying file readability…" } else { "No matching files." }));
            } else {
                for (row_i, (orig_i, r)) in shown.into_iter().take(1000).enumerate() {
                    let has_err = !r.bad_ranges.is_empty() || r.error.is_some();
                    let status_txt = if let Some(e) = &r.error {
                        e.clone()
                    } else if !r.bad_ranges.is_empty() {
                        format!("{} bad range(s) · first sector {}", r.bad_ranges.len(), r.bad_ranges[0].sector_start.map(|s| s.to_string()).unwrap_or_else(|| "?".into()))
                    } else {
                        "OK".into()
                    };
                    let rp = r.path.clone();
                    let st_cp = status_txt.clone();
                    let cb_exp = on_mut.clone();
                    let mut block = v_flex()
                        .id(("nt-bs-r", row_i))
                        .border_b_1()
                        .border_color(p.divider)
                        .child(
                            h_flex()
                                .id(("nt-bs-h", row_i))
                                .px_3()
                                .py_1()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cb_exp(v, Box::new(move |s| {
                                        s.bad_expanded = if s.bad_expanded == Some(orig_i) { None } else { Some(orig_i) };
                                    }), cx);
                                }))
                                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                    use gpui_kit::assets::IconName as L;
                                    let p_open = rp.clone();
                                    let p_tab = rp.clone();
                                    let p_cp = rp.display().to_string();
                                    let e_cp = st_cp.clone();
                                    let items = vec![
                                        Item::action("Open", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, _| {
                                            let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                        }),
                                        Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                            crate::workspace::open_path_select_in_tab(p_tab.clone(), window, cx);
                                        }),
                                        Item::Separator,
                                        Item::action("Copy Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                        }),
                                        Item::action("Copy Status / Sector", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(e_cp.clone()));
                                        }),
                                    ];
                                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                }))
                                .child(div().w(px(280.)).flex_shrink_0().text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(r.path.display().to_string()))
                                .child(div().w(px(72.)).flex_shrink_0().text_xs().text_color(p.text_secondary).child(format::size(r.size)))
                                .child(div().w(px(80.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(format::size(r.bytes_read)))
                                .child(div().flex_1().min_w_0().text_xs().text_color(if has_err { rgb(0xef4444) } else { rgb(0x22c55e) }).overflow_hidden().text_ellipsis().whitespace_nowrap().child(status_txt)),
                        );
                    if state.bad_expanded == Some(orig_i) && !r.bad_ranges.is_empty() {
                        let mut ex_box = v_flex().px_6().py_1p5().gap_0p5().bg(p.pressed);
                        for h in r.bad_ranges.iter().take(64) {
                            ex_box = ex_box.child(div().text_xs().font_family("Consolas").text_color(rgb(0xef4444)).child(format!(
                                "Offset {} (+{} B)  |  Sector {}  |  {}",
                                h.byte_offset,
                                h.length,
                                h.sector_start.map(|s| s.to_string()).unwrap_or_else(|| "?".into()),
                                h.error
                            )));
                        }
                        block = block.child(ex_box);
                    }
                    list = list.child(block);
                }
            }
            v_flex()
                .flex_1()
                .min_h_0()
                .child(sub_bar)
                .child(
                    div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.text_tertiary).border_b_1().border_color(p.divider)
                        .child("Safe non-admin read verification across selected files/folders (unallocated raw surface scan is not performed)."),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(list)
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                                .id("nt-bad-scroll")
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                        ),
                )
                .into_any_element()
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(header)
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
