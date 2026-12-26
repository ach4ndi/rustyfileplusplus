//! Multi-file and folder Batch Hash tab (`ToolKind::BatchHash`).
//! Runs `rf_win::hash::compute_selected` off the UI thread with Pause/Resume/Cancel,
//! algorithm selection, advanced options, live expected-hash verification, and export.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::hash_config::{BatchHashConfig, HashAlgo, parse_path_list};
use rf_core::format;
use rf_win::hash::{self, SelectedHashes};

use crate::theme::{self, Palette};

thread_local! {
    static NEXT_INPUTS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// Queue a multi-file/folder selection for the next `ToolKind::BatchHash` tab opened.
pub fn set_next_inputs(paths: Vec<PathBuf>) {
    NEXT_INPUTS.with(|c| *c.borrow_mut() = paths);
}

pub fn take_next_inputs() -> Vec<PathBuf> {
    NEXT_INPUTS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum HashSubTab {
    #[default]
    Results,
    Options,
    FileList,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStatus {
    Pending,
    Hashing,
    Done,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct HashRow {
    pub path: PathBuf,
    pub display: String,
    pub size: u64,
    pub status: RowStatus,
    pub hashes: SelectedHashes,
}

impl HashRow {
    pub fn digest_for(&self, algo: HashAlgo) -> Option<&str> {
        self.hashes.get(algo)
    }

    pub fn matches_expected(&self, expected: &str) -> bool {
        let needle = expected.trim();
        if needle.is_empty() || !matches!(self.status, RowStatus::Done) {
            return false;
        }
        HashAlgo::ALL.into_iter().any(|a| {
            self.digest_for(a).is_some_and(|d| d.eq_ignore_ascii_case(needle))
        })
    }
}

#[derive(Default)]
struct WorkerShared {
    rows: Vec<HashRow>,
    done_count: usize,
    total_count: usize,
    bytes_done: u64,
    current_file: String,
    finished: bool,
    cancelled: bool,
}

pub struct BatchHashState {
    pub base_dir: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub sub_tab: HashSubTab,
    pub cfg: BatchHashConfig,
    pub rows: Vec<HashRow>,
    pub running: bool,
    pub paused: bool,
    pub done_count: usize,
    pub total_count: usize,
    pub bytes_done: u64,
    pub current_file: String,
    pub started_at: Option<Instant>,
    pub verify_text: String,
    pub verify_input: Option<Entity<InputState>>,
    pub notice: Option<String>,
    pub scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    shared: Arc<Mutex<WorkerShared>>,
}

fn is_hidden(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    if name.starts_with('.') {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = std::fs::symlink_metadata(path) {
            return (m.file_attributes() & 0x2) != 0;
        }
    }
    false
}

fn collect_files(inputs: &[PathBuf], base_dir: &Path, cfg: &BatchHashConfig) -> Vec<(PathBuf, String, u64)> {
    let mut out = Vec::new();
    let max_bytes = if cfg.max_file_size_mb > 0 { Some(cfg.max_file_size_mb.saturating_mul(1024 * 1024)) } else { None };
    let mut stack: Vec<PathBuf> = inputs.iter().cloned().rev().collect();
    let mut seen = std::collections::HashSet::new();

    while let Some(path) = stack.pop() {
        let meta = if cfg.follow_symlinks {
            std::fs::metadata(&path)
        } else {
            std::fs::symlink_metadata(&path)
        };
        let Ok(meta) = meta else { continue };
        if !cfg.include_hidden && inputs.len() != 1 && is_hidden(&path) && !inputs.contains(&path) {
            continue;
        }
        if meta.is_dir() {
            if !cfg.recursive_folders && !inputs.contains(&path) {
                continue;
            }
            if let Ok(rd) = std::fs::read_dir(&path) {
                let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                children.sort();
                for ch in children.into_iter().rev() {
                    if !cfg.include_hidden && is_hidden(&ch) {
                        continue;
                    }
                    let is_dir = if cfg.follow_symlinks { ch.is_dir() } else { std::fs::symlink_metadata(&ch).is_ok_and(|m| m.is_dir()) };
                    if is_dir && !cfg.recursive_folders {
                        continue;
                    }
                    stack.push(ch);
                }
            }
        } else if meta.is_file() {
            let len = meta.len();
            if cfg.skip_empty_files && len == 0 {
                continue;
            }
            if let Some(lim) = max_bytes {
                if len > lim {
                    continue;
                }
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let display = if cfg.show_relative_paths {
                path.strip_prefix(base_dir).unwrap_or(&path).to_string_lossy().into_owned()
            } else {
                path.to_string_lossy().into_owned()
            };
            out.push((path, display, len));
        }
    }
    out
}

impl BatchHashState {
    pub fn new(target: PathBuf, inputs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(BatchHashConfig::load).unwrap_or_default();
        let base_dir = if target.is_dir() {
            target.clone()
        } else {
            target.parent().map(Path::to_path_buf).unwrap_or_else(|| target.clone())
        };
        let initial_inputs = if inputs.is_empty() { vec![target] } else { inputs };
        let mut this = Self {
            base_dir,
            inputs: initial_inputs,
            sub_tab: HashSubTab::Results,
            cfg,
            rows: Vec::new(),
            running: false,
            paused: false,
            done_count: 0,
            total_count: 0,
            bytes_done: 0,
            current_file: String::new(),
            started_at: None,
            verify_text: String::new(),
            verify_input: None,
            notice: None,
            scroll: ScrollHandle::new(),
            config_dir,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(WorkerShared::default())),
        };
        if this.cfg.auto_start_on_open && !this.inputs.is_empty() {
            this.start();
        }
        this
    }

    pub fn save_defaults(&mut self) {
        if let Some(dir) = self.config_dir.as_deref() {
            self.cfg.save(dir);
            self.notice = Some(format!("Saved defaults to {}", BatchHashConfig::file_path(dir).display()));
        }
    }

    pub fn start(&mut self) {
        self.cancel();
        let files = collect_files(&self.inputs, &self.base_dir, &self.cfg);
        let initial_rows: Vec<HashRow> = files
            .iter()
            .map(|(p, disp, sz)| HashRow {
                path: p.clone(),
                display: disp.clone(),
                size: *sz,
                status: RowStatus::Pending,
                hashes: SelectedHashes::default(),
            })
            .collect();
        let total = initial_rows.len();
        self.rows = initial_rows.clone();
        self.total_count = total;
        self.done_count = 0;
        self.bytes_done = 0;
        self.current_file.clear();
        self.notice = None;
        self.paused = false;
        self.started_at = Some(Instant::now());

        let cancel = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(WorkerShared {
            rows: initial_rows,
            total_count: total,
            ..Default::default()
        }));
        self.cancel_flag = cancel.clone();
        self.pause_flag = pause.clone();
        self.shared = shared.clone();

        if total == 0 {
            self.running = false;
            self.notice = Some("No matching files found to hash.".into());
            return;
        }
        self.running = true;
        let algos = self.cfg.algos.clone();

        std::thread::spawn(move || {
            let mut bytes_total_done = 0u64;
            for i in 0..total {
                while pause.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(60));
                }
                if cancel.load(Ordering::Relaxed) {
                    if let Ok(mut s) = shared.lock() {
                        s.cancelled = true;
                        s.finished = true;
                    }
                    return;
                }
                let path = match shared.lock() {
                    Ok(mut s) => {
                        s.rows[i].status = RowStatus::Hashing;
                        s.current_file = s.rows[i].display.clone();
                        s.rows[i].path.clone()
                    }
                    Err(_) => return,
                };
                let mut file_done = 0u64;
                let res = hash::compute_selected(
                    &path,
                    &algos,
                    &mut |d, _| {
                        while pause.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(60));
                        }
                        let delta = d.saturating_sub(file_done);
                        file_done = d;
                        bytes_total_done += delta;
                        if let Ok(mut s) = shared.try_lock() {
                            s.bytes_done = bytes_total_done;
                        }
                    },
                    &|| cancel.load(Ordering::Relaxed),
                );
                if let Ok(mut s) = shared.lock() {
                    match res {
                        Ok(h) => {
                            s.rows[i].size = h.size;
                            s.rows[i].hashes = h;
                            s.rows[i].status = RowStatus::Done;
                        }
                        Err(e) => {
                            if e.downcast_ref::<hash::Cancelled>().is_some() {
                                s.cancelled = true;
                                s.finished = true;
                                return;
                            }
                            s.rows[i].status = RowStatus::Error(e.to_string());
                        }
                    }
                    s.done_count = i + 1;
                    s.bytes_done = bytes_total_done;
                }
            }
            if let Ok(mut s) = shared.lock() {
                s.finished = true;
                s.current_file.clear();
            }
        });
    }

    pub fn toggle_pause(&mut self) {
        if !self.running {
            return;
        }
        self.paused = !self.paused;
        self.pause_flag.store(self.paused, Ordering::Relaxed);
    }

    pub fn cancel(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.pause_flag.store(false, Ordering::Relaxed);
        self.running = false;
        self.paused = false;
    }

    /// Pulls latest progress from the worker thread; returns true while still running.
    pub fn poll(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if let Ok(s) = self.shared.lock() {
            self.rows = s.rows.clone();
            self.done_count = s.done_count;
            self.total_count = s.total_count;
            self.bytes_done = s.bytes_done;
            self.current_file = s.current_file.clone();
            if s.finished {
                self.running = false;
                self.paused = false;
                if s.cancelled {
                    self.notice = Some(format!("Cancelled after {} / {} files.", self.done_count, self.total_count));
                }
                return false;
            }
        }
        true
    }

    pub fn copy_all_text(&self) -> String {
        let mut lines = Vec::new();
        let mut header = vec!["File".to_string(), "Size".to_string()];
        for a in &self.cfg.algos {
            header.push(a.label().to_string());
        }
        lines.push(header.join("\t"));
        for r in &self.rows {
            if !matches!(r.status, RowStatus::Done) {
                continue;
            }
            let mut cols = vec![r.display.clone(), r.size.to_string()];
            for a in &self.cfg.algos {
                let d = r.digest_for(*a).map(|x| self.cfg.format_digest(x)).unwrap_or_default();
                cols.push(d);
            }
            lines.push(cols.join("\t"));
        }
        lines.join("\n")
    }

    pub fn add_paths_from_text(&mut self, text: &str) {
        let (added, dupes, missing) = parse_path_list(text, &self.base_dir, &self.inputs);
        let n = added.len();
        self.inputs.extend(added);
        self.notice = Some(format!("Added {n} path(s), skipped {dupes} duplicate(s), {missing} missing."));
    }

    pub fn export_file(&mut self, ext: &str) {
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let out_path = self.base_dir.join(format!("hashes_{ts}.{ext}"));
        let mut body = String::new();
        match ext {
            "csv" => {
                body.push_str("File,Size");
                for a in &self.cfg.algos {
                    body.push(',');
                    body.push_str(a.label());
                }
                body.push('\n');
                for r in &self.rows {
                    if !matches!(r.status, RowStatus::Done) { continue; }
                    body.push_str(&format!("\"{}\",{}", r.display.replace('"', "\"\""), r.size));
                    for a in &self.cfg.algos {
                        let d = r.digest_for(*a).map(|x| self.cfg.format_digest(x)).unwrap_or_default();
                        body.push(',');
                        body.push_str(&d);
                    }
                    body.push('\n');
                }
            }
            "xlsx" => {
                // Valid Excel XML Spreadsheet (zero extra crates, opens natively in Excel & LibreOffice Calc).
                let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
                body.push_str("<?xml version=\"1.0\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet ss:Name=\"BatchHash\"><Table>\n");
                body.push_str("<Row><Cell><Data ss:Type=\"String\">File</Data></Cell><Cell><Data ss:Type=\"String\">Size</Data></Cell>");
                for a in &self.cfg.algos {
                    body.push_str(&format!("<Cell><Data ss:Type=\"String\">{}</Data></Cell>", esc(a.label())));
                }
                body.push_str("</Row>\n");
                for r in &self.rows {
                    if !matches!(r.status, RowStatus::Done) { continue; }
                    body.push_str(&format!("<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"Number\">{}</Data></Cell>", esc(&r.display), r.size));
                    for a in &self.cfg.algos {
                        let d = r.digest_for(*a).map(|x| self.cfg.format_digest(x)).unwrap_or_default();
                        body.push_str(&format!("<Cell><Data ss:Type=\"String\">{}</Data></Cell>", esc(&d)));
                    }
                    body.push_str("</Row>\n");
                }
                body.push_str("</Table></Worksheet></Workbook>\n");
            }
            "txt" => {
                for r in &self.rows {
                    let mut parts = Vec::new();
                    for algo in &self.cfg.algos {
                        if let Some(d) = r.digest_for(*algo) {
                            parts.push(format!("{}: {}", algo.label(), self.cfg.format_digest(d)));
                        }
                    }
                    if parts.is_empty() {
                        body.push_str(&format!("{}\n", r.display));
                    } else {
                        body.push_str(&format!("{}  |  {}\n", r.display, parts.join("  |  ")));
                    }
                }
            }
            "sha256" | "sha512" | "blake3" | "md5" => {
                let algo = match ext {
                    "md5" => HashAlgo::Md5,
                    "sha512" => HashAlgo::Sha512,
                    "blake3" => HashAlgo::Blake3,
                    _ => HashAlgo::Sha256,
                };
                for r in &self.rows {
                    if let Some(d) = r.digest_for(algo) {
                        body.push_str(&format!("{} *{}\n", self.cfg.format_digest(d), r.display));
                    }
                }
            }
            "sfv" => {
                for r in &self.rows {
                    if let Some(d) = r.digest_for(HashAlgo::Crc32) {
                        body.push_str(&format!("{} {}\n", r.display, self.cfg.format_digest(d)));
                    }
                }
            }
            _ => {
                body = self.copy_all_text();
                body.push('\n');
            }
        }
        match std::fs::write(&out_path, body) {
            Ok(_) => self.notice = Some(format!("Exported to {}", out_path.display())),
            Err(e) => self.notice = Some(format!("Export failed: {e}")),
        }
    }
}

pub fn render_batch_hash<V: 'static>(
    state: &BatchHashState,
    p: &Palette,
    cx: &mut Context<V>,
    on_sub_tab: impl Fn(&mut V, HashSubTab, &mut Context<V>) + 'static + Clone,
    on_start: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_pause: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_files: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_folder: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_paste_list: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_import_txt: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_remove_input: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_clear_inputs: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_toggle_algo: impl Fn(&mut V, HashAlgo, &mut Context<V>) + 'static + Clone,
    on_preset: impl Fn(&mut V, Vec<HashAlgo>, &mut Context<V>) + 'static + Clone,
    on_cfg: impl Fn(&mut V, fn(&mut BatchHashConfig), &mut Context<V>) + 'static + Clone,
    on_save_defaults: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, &'static str, &mut Context<V>) + 'static + Clone,
    on_copy_all: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_copy_one: impl Fn(&mut V, String, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let pill = |id: (&'static str, usize), label: String, active: bool| {
        div()
            .id(id)
            .px_2p5()
            .py_1()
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

    // Sub-tab bar
    let cb_t1 = on_sub_tab.clone();
    let cb_t2 = on_sub_tab.clone();
    let cb_t3 = on_sub_tab.clone();
    let sub_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .border_b_1()
        .border_color(p.divider)
        .child(
            pill(("bh-st", 0), format!("Results ({}/{})", state.done_count, state.total_count), state.sub_tab == HashSubTab::Results)
                .on_click(cx.listener(move |v, _, _, cx| cb_t1(v, HashSubTab::Results, cx))),
        )
        .child(
            pill(("bh-st", 1), format!("Algorithms & Options ({})", state.cfg.algos.len()), state.sub_tab == HashSubTab::Options)
                .on_click(cx.listener(move |v, _, _, cx| cb_t2(v, HashSubTab::Options, cx))),
        )
        .child(
            pill(("bh-st", 2), format!("File List ({})", state.inputs.len()), state.sub_tab == HashSubTab::FileList)
                .on_click(cx.listener(move |v, _, _, cx| cb_t3(v, HashSubTab::FileList, cx))),
        );

    let body: AnyElement = match state.sub_tab {
        HashSubTab::Results => {
            let cb_start = on_start.clone();
            let cb_pause = on_pause.clone();
            let cb_cancel = on_cancel.clone();
            let cb_copy = on_copy_all.clone();
            let cb_txt = on_export.clone();
            let cb_csv = on_export.clone();
            let cb_xlsx = on_export.clone();
            let cb_sha = on_export.clone();
            let cb_sha5 = on_export.clone();
            let cb_b3 = on_export.clone();
            let cb_md5 = on_export.clone();
            let cb_sfv = on_export.clone();
            let cb_af = on_add_files.clone();
            let cb_ad = on_add_folder.clone();

            let toolbar = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_1p5()
                .flex_wrap()
                .items_center()
                .border_b_1()
                .border_color(p.divider)
                .when(!state.running, |d| {
                    d.child(btn("bh-start", "Hash Now", true).on_click(cx.listener(move |v, _, _, cx| cb_start(v, cx))))
                })
                .when(state.running, |d| {
                    d.child(btn("bh-pause", if state.paused { "Resume" } else { "Pause" }, false).on_click(cx.listener(move |v, _, _, cx| cb_pause(v, cx))))
                        .child(btn("bh-cancel", "Cancel", false).on_click(cx.listener(move |v, _, _, cx| cb_cancel(v, cx))))
                })
                .child(btn("bh-af", "+ Files", false).on_click(cx.listener(move |v, _, _, cx| cb_af(v, cx))))
                .child(btn("bh-ad", "+ Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_ad(v, cx))))
                .child(btn("bh-cpy", "Copy All", false).on_click(cx.listener(move |v, _, _, cx| cb_copy(v, cx))))
                .child(btn("bh-txt", "TXT", false).on_click(cx.listener(move |v, _, _, cx| cb_txt(v, "txt", cx))))
                .child(btn("bh-csv", "CSV", false).on_click(cx.listener(move |v, _, _, cx| cb_csv(v, "csv", cx))))
                .child(btn("bh-xlsx", "XLSX", false).on_click(cx.listener(move |v, _, _, cx| cb_xlsx(v, "xlsx", cx))))
                .child(btn("bh-sha", ".sha256", false).on_click(cx.listener(move |v, _, _, cx| cb_sha(v, "sha256", cx))))
                .child(btn("bh-sha5", ".sha512", false).on_click(cx.listener(move |v, _, _, cx| cb_sha5(v, "sha512", cx))))
                .child(btn("bh-b3", ".blake3", false).on_click(cx.listener(move |v, _, _, cx| cb_b3(v, "blake3", cx))))
                .child(btn("bh-md5", ".md5", false).on_click(cx.listener(move |v, _, _, cx| cb_md5(v, "md5", cx))))
                .child(btn("bh-sfv", ".sfv", false).on_click(cx.listener(move |v, _, _, cx| cb_sfv(v, "sfv", cx))))
                .when_some(state.verify_input.clone(), |d, inp| {
                    d.child(div().flex_1().min_w(px(220.)).child(Input::new(&inp)))
                });

            let status_line = {
                let pct = if state.total_count > 0 {
                    (state.done_count as f32 / state.total_count as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let speed = state
                    .started_at
                    .map(|t| {
                        let secs = t.elapsed().as_secs_f64().max(0.001);
                        format!("{}/s", format::size((state.bytes_done as f64 / secs) as u64))
                    })
                    .unwrap_or_default();
                let msg = if let Some(n) = &state.notice {
                    n.clone()
                } else if state.running {
                    format!("{} / {} · {} · {} · {}", state.done_count, state.total_count, format::size(state.bytes_done), speed, state.current_file)
                } else {
                    format!("{} file(s) · {} hashed · click any hash to copy", state.rows.len(), format::size(state.bytes_done))
                };
                v_flex()
                    .flex_shrink_0()
                    .px_3()
                    .py_1()
                    .gap_1()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(msg))
                    .when(state.running || state.done_count > 0, |d| {
                        d.child(
                            div().w_full().h(px(4.)).rounded_full().bg(p.divider).overflow_hidden().child(
                                div().h_full().w(relative(pct)).bg(p.accent),
                            ),
                        )
                    })
            };

            let mut header = h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1p5()
                .gap_2()
                .border_b_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(div().w(px(260.)).flex_shrink_0().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("File"))
                .child(div().w(px(74.)).flex_shrink_0().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Size"))
                .child(div().w(px(66.)).flex_shrink_0().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Status"));
            for a in &state.cfg.algos {
                header = header.child(div().w(px(a.col_width())).flex_shrink_0().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child(a.label()));
            }

            let expected = state.verify_text.trim().to_string();
            let mut rows_el = v_flex().id("bh-rows").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll();
            if state.rows.is_empty() {
                rows_el = rows_el.child(div().p_6().text_sm().text_color(p.text_tertiary).child("No files queued yet. Use + Files / + Folder or click Hash Now."));
            } else {
                for (ri, row) in state.rows.iter().enumerate() {
                    let is_match = !expected.is_empty() && row.matches_expected(&expected);
                    let is_mismatch = !expected.is_empty() && matches!(row.status, RowStatus::Done) && !is_match;
                    let status_label = match &row.status {
                        RowStatus::Pending => "Pending",
                        RowStatus::Hashing => "Hashing…",
                        RowStatus::Done if is_match => "MATCH",
                        RowStatus::Done if is_mismatch => "NO MATCH",
                        RowStatus::Done => "Done",
                        RowStatus::Error(_) => "Error",
                    };
                    let status_color = match &row.status {
                        RowStatus::Done if is_match => rgb(0x22c55e).into(),
                        RowStatus::Done if is_mismatch => rgb(0xef4444).into(),
                        RowStatus::Error(_) => rgb(0xef4444).into(),
                        RowStatus::Hashing => p.accent,
                        _ => p.text_tertiary,
                    };
                    let row_path = row.path.clone();
                    let row_display = row.display.clone();
                    let mut r_el = h_flex()
                        .id(("bh-row", ri))
                        .px_3()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .when(is_match, |d| d.bg(rgba(0x22c55e22)))
                        .when(is_mismatch, |d| d.bg(rgba(0xef444418)))
                        .hover(|s| s.bg(p.hover))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let p_open = row_path.clone();
                            let p_tab = row_path.clone();
                            let p_cp = row_path.display().to_string();
                            let p_nm = row_display.clone();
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
                                Item::action("Copy Name", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(p_nm.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(div().w(px(260.)).flex_shrink_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(row.display.clone()))
                        .child(div().w(px(74.)).flex_shrink_0().text_xs().text_color(p.text_secondary).child(format::size(row.size)))
                        .child(div().w(px(66.)).flex_shrink_0().text_xs().text_color(status_color).child(status_label));
                    for (ai, a) in state.cfg.algos.iter().enumerate() {
                        let w = a.col_width();
                        let txt = row.digest_for(*a).map(|x| state.cfg.format_digest(x)).unwrap_or_else(|| "—".into());
                        let copy_val = txt.clone();
                        let cb_one = on_copy_one.clone();
                        let has_val = row.digest_for(*a).is_some();
                        r_el = r_el.child(
                            div()
                                .id(("bh-cell", ri * 32 + ai))
                                .w(px(w))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(if has_val { p.text_secondary } else { p.text_tertiary })
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .when(has_val, |d| d.cursor_pointer().hover(|s| s.text_color(p.accent)).on_click(cx.listener(move |v, _, _, cx| cb_one(v, copy_val.clone(), cx))))
                                .child(txt),
                        );
                    }
                    rows_el = rows_el.child(r_el);
                }
            }

            v_flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(toolbar)
                .child(status_line)
                .child(div().id("bh-table").flex_1().min_h_0().overflow_hidden().overflow_x_scroll().child(v_flex().h_full().min_w_full().child(header).child(
                    div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(rows_el).child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                            .id("bh-rows-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
                )))
                .into_any_element()
        }
        HashSubTab::Options => {
            let mut algos_groups = v_flex().gap_2();
            for cat in HashAlgo::CATEGORIES {
                let mut row = h_flex().gap_1p5().flex_wrap().items_center();
                row = row.child(div().w(px(76.)).flex_shrink_0().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_tertiary).child(cat));
                for (i, a) in HashAlgo::ALL.into_iter().enumerate().filter(|(_, a)| a.category() == cat) {
                    let on = state.cfg.is_enabled(a);
                    let cb = on_toggle_algo.clone();
                    row = row.child(
                        pill(("bh-alg", i), a.label().into(), on)
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, a, cx))),
                    );
                }
                algos_groups = algos_groups.child(row);
            }
            let cb_p1 = on_preset.clone();
            let cb_p2 = on_preset.clone();
            let cb_p3 = on_preset.clone();
            let cb_p4 = on_preset.clone();
            let cb_p5 = on_preset.clone();
            let cb_sv = on_save_defaults.clone();
            let cb_re = on_start.clone();

            let toggle_row = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut BatchHashConfig), cx: &mut Context<V>| {
                let cb = on_cfg.clone();
                h_flex()
                    .id(id)
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .py_0p5()
                    .on_click(cx.listener(move |v, _, _, cx| cb(v, f, cx)))
                    .child(
                        div()
                            .w(px(16.))
                            .h(px(16.))
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if checked { p.accent } else { p.divider })
                            .bg(if checked { p.accent } else { p.pressed })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(0x0b120e))
                            .child(if checked { "✓" } else { "" }),
                    )
                    .child(div().text_sm().text_color(p.text).child(label))
            };

            v_flex()
                .id("bh-opts")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Hash Methods"))
                .child(algos_groups)
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .child(btn("bh-pr-common", "Common", false).on_click(cx.listener(move |v, _, _, cx| cb_p1(v, HashAlgo::preset_common(), cx))))
                        .child(btn("bh-pr-sha2", "SHA-2", false).on_click(cx.listener(move |v, _, _, cx| cb_p2(v, HashAlgo::preset_sha2(), cx))))
                        .child(btn("bh-pr-sha3", "SHA-3", false).on_click(cx.listener(move |v, _, _, cx| cb_p3(v, HashAlgo::preset_sha3(), cx))))
                        .child(btn("bh-pr-fast", "Fast", false).on_click(cx.listener(move |v, _, _, cx| cb_p4(v, HashAlgo::preset_fast(), cx))))
                        .child(btn("bh-pr-all", "All (26)", false).on_click(cx.listener(move |v, _, _, cx| cb_p5(v, HashAlgo::ALL.to_vec(), cx)))),
                )
                .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Advanced Options"))
                .child(toggle_row("bh-opt-rec", "Recurse into subfolders", state.cfg.recursive_folders, |c| c.recursive_folders = !c.recursive_folders, cx))
                .child(toggle_row("bh-opt-hid", "Include hidden files & folders", state.cfg.include_hidden, |c| c.include_hidden = !c.include_hidden, cx))
                .child(toggle_row("bh-opt-sym", "Follow symlinks / junctions", state.cfg.follow_symlinks, |c| c.follow_symlinks = !c.follow_symlinks, cx))
                .child(toggle_row("bh-opt-up", "Uppercase hex output", state.cfg.uppercase, |c| c.uppercase = !c.uppercase, cx))
                .child(toggle_row("bh-opt-emp", "Skip empty (0-byte) files", state.cfg.skip_empty_files, |c| c.skip_empty_files = !c.skip_empty_files, cx))
                .child(toggle_row("bh-opt-rel", "Show relative paths", state.cfg.show_relative_paths, |c| c.show_relative_paths = !c.show_relative_paths, cx))
                .child(toggle_row("bh-opt-auto", "Auto-start hashing when tab opens", state.cfg.auto_start_on_open, |c| c.auto_start_on_open = !c.auto_start_on_open, cx))
                .child(
                    h_flex()
                        .pt_2()
                        .gap_2()
                        .child(btn("bh-save-def", "Save as Defaults", false).on_click(cx.listener(move |v, _, _, cx| cb_sv(v, cx))))
                        .child(btn("bh-rehash", "Re-hash Now", true).on_click(cx.listener(move |v, _, _, cx| cb_re(v, cx)))),
                )
                .when_some(state.notice.clone(), |d, n| d.child(div().text_xs().text_color(p.accent).child(n)))
                .into_any_element()
        }
        HashSubTab::FileList => {
            let cb_af = on_add_files.clone();
            let cb_ad = on_add_folder.clone();
            let cb_ps = on_paste_list.clone();
            let cb_im = on_import_txt.clone();
            let cb_cl = on_clear_inputs.clone();
            let cb_go = on_start.clone();
            let mut list = v_flex().id("bh-fl").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            if state.inputs.is_empty() {
                list = list.child(div().text_sm().text_color(p.text_tertiary).child("No files or folders queued."));
            } else {
                for (i, path) in state.inputs.iter().enumerate() {
                    let cb_rm = on_remove_input.clone();
                    list = list.child(
                        h_flex()
                            .id(("bh-in", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(path.to_string_lossy().into_owned()))
                            .child(
                                div()
                                    .id(("bh-rm", i))
                                    .px_1p5()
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
                        .child(btn("bh-fl-af", "+ Add Files", false).on_click(cx.listener(move |v, _, _, cx| cb_af(v, cx))))
                        .child(btn("bh-fl-ad", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_ad(v, cx))))
                        .child(btn("bh-fl-ps", "Paste from Clipboard", false).on_click(cx.listener(move |v, _, _, cx| cb_ps(v, cx))))
                        .child(btn("bh-fl-im", "Import from .txt", false).on_click(cx.listener(move |v, _, _, cx| cb_im(v, cx))))
                        .child(btn("bh-fl-cl", "Clear", false).on_click(cx.listener(move |v, _, _, cx| cb_cl(v, cx))))
                        .child(btn("bh-fl-go", "Hash Now", true).on_click(cx.listener(move |v, _, _, cx| cb_go(v, cx)))),
                )
                .when_some(state.notice.clone(), |d, n| d.child(div().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n)))
                .child(
                    div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                            .id("bh-fl-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
                )
                .into_any_element()
        }
    };

    v_flex().size_full().overflow_hidden().child(sub_bar).child(body).into_any_element()
}
