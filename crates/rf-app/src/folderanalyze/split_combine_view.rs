//! Split & Combine File tab (`ToolKind::SplitCombine`).
//! Runs 1 MiB chunk-buffered streaming split/combine off the UI thread with progress & cancel,
//! configurable prefix on split and automatic prefix removal on combine.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::split_combine::{SplitCombineConfig, part_number};
use rf_core::format;
use rf_win::folderanalyze::split_combine as win_sc;

use crate::theme::{self, Palette};

thread_local! {
    static NEXT_INPUTS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

pub fn set_next_inputs(paths: Vec<PathBuf>) {
    NEXT_INPUTS.with(|c| *c.borrow_mut() = paths);
}

pub fn take_next_inputs() -> Vec<PathBuf> {
    NEXT_INPUTS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitCombineTab {
    #[default]
    Split,
    Combine,
}

#[derive(Default)]
struct SharedProgress {
    done: u64,
    total: u64,
    finished: bool,
    message: Option<String>,
}

pub struct SplitCombineState {
    pub active_tab: SplitCombineTab,
    pub source_file: Option<PathBuf>,
    pub source_size: u64,
    pub chunk_mb: u64,
    pub parts: Vec<PathBuf>,
    pub prefix_text: String,
    pub prefix_input: Option<Entity<InputState>>,
    pub remove_prefix_on_combine: bool,
    pub delete_after: bool,
    pub running: bool,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub notice: Option<String>,
    config_dir: Option<PathBuf>,
    cancel_flag: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedProgress>>,
}

impl SplitCombineState {
    pub fn new(target: PathBuf, inputs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(SplitCombineConfig::load).unwrap_or_default();
        let all = if inputs.is_empty() { vec![target] } else { inputs };
        let files: Vec<PathBuf> = all.into_iter().filter(|p| p.is_file()).collect();
        let likely_combine = files.len() > 1 || files.first().is_some_and(|p| part_number(p).is_some());
        let source_file = files.first().cloned();
        let source_size = source_file
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        let mut parts = files;
        parts.sort_by(|a, b| match (part_number(a), part_number(b)) {
            (Some(na), Some(nb)) => na.cmp(&nb),
            _ => a.cmp(b),
        });
        Self {
            active_tab: if likely_combine { SplitCombineTab::Combine } else { SplitCombineTab::Split },
            source_file,
            source_size,
            chunk_mb: cfg.default_chunk_mb.max(1),
            parts,
            prefix_text: cfg.split_prefix,
            prefix_input: None,
            remove_prefix_on_combine: cfg.remove_prefix_on_combine,
            delete_after: if likely_combine { cfg.delete_parts_after_combine } else { cfg.delete_source_after_split },
            running: false,
            bytes_done: 0,
            bytes_total: 0,
            notice: None,
            config_dir,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            shared: Arc::new(Mutex::new(SharedProgress::default())),
        }
    }

    pub fn current_cfg(&self) -> SplitCombineConfig {
        let mut cfg = self.config_dir.as_deref().map(SplitCombineConfig::load).unwrap_or_default();
        cfg.split_prefix = self.prefix_text.clone();
        cfg.remove_prefix_on_combine = self.remove_prefix_on_combine;
        cfg.default_chunk_mb = self.chunk_mb.max(1);
        if self.active_tab == SplitCombineTab::Split {
            cfg.delete_source_after_split = self.delete_after;
        } else {
            cfg.delete_parts_after_combine = self.delete_after;
        }
        cfg
    }

    pub fn save_defaults(&mut self) {
        if let Some(d) = self.config_dir.as_deref() {
            let cfg = self.current_cfg();
            cfg.save(d);
            self.notice = Some(format!("Saved defaults to {}", SplitCombineConfig::file_path(d).display()));
        }
    }

    pub fn set_source(&mut self, p: PathBuf) {
        self.source_size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        self.source_file = Some(p);
    }

    pub fn start_split(&mut self) {
        let Some(src) = self.source_file.clone() else {
            self.notice = Some("Select a source file to split first.".into());
            return;
        };
        let out_dir = src.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let chunk_bytes = self.chunk_mb.max(1).saturating_mul(1024 * 1024);
        let cfg = self.current_cfg();
        let cancel = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(SharedProgress { total: self.source_size, ..Default::default() }));
        self.cancel_flag = cancel.clone();
        self.shared = shared.clone();
        self.running = true;
        self.bytes_done = 0;
        self.bytes_total = self.source_size;
        self.notice = Some("Splitting file…".into());

        std::thread::spawn(move || {
            let res = win_sc::split_file(
                &src,
                &out_dir,
                chunk_bytes,
                &cfg,
                &mut |d, t| {
                    if let Ok(mut s) = shared.try_lock() {
                        s.done = d;
                        s.total = t;
                    }
                },
                &|| cancel.load(Ordering::Relaxed),
            );
            if let Ok(mut s) = shared.lock() {
                s.finished = true;
                s.message = Some(match res {
                    Ok(created) => format!("Created {} part file(s) in {}", created.len(), out_dir.display()),
                    Err(e) => format!("Split stopped: {e}"),
                });
            }
        });
    }

    pub fn start_combine(&mut self) {
        if self.parts.is_empty() {
            self.notice = Some("Add part files to combine first.".into());
            return;
        }
        let cfg = self.current_cfg();
        let first = &self.parts[0];
        let first_name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let out_name = cfg.combined_filename(&first_name);
        let out_dir = first.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let dest = out_dir.join(out_name);
        let total: u64 = self.parts.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
        let parts = self.parts.clone();
        let delete_parts = self.delete_after;

        let cancel = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(SharedProgress { total, ..Default::default() }));
        self.cancel_flag = cancel.clone();
        self.shared = shared.clone();
        self.running = true;
        self.bytes_done = 0;
        self.bytes_total = total;
        self.notice = Some(format!("Combining into {}…", dest.display()));

        std::thread::spawn(move || {
            let res = win_sc::combine_files(
                parts,
                &dest,
                delete_parts,
                &mut |d, t| {
                    if let Ok(mut s) = shared.try_lock() {
                        s.done = d;
                        s.total = t;
                    }
                },
                &|| cancel.load(Ordering::Relaxed),
            );
            if let Ok(mut s) = shared.lock() {
                s.finished = true;
                s.message = Some(match res {
                    Ok(bytes) => format!("Combined {} into {}", format::size(bytes), dest.display()),
                    Err(e) => format!("Combine stopped: {e}"),
                });
            }
        });
    }

    pub fn cancel(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn poll(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if let Ok(s) = self.shared.lock() {
            self.bytes_done = s.done;
            self.bytes_total = s.total;
            if s.finished {
                self.running = false;
                if let Some(m) = &s.message {
                    self.notice = Some(m.clone());
                }
                return false;
            }
        }
        true
    }
}

pub fn render_split_combine<V: 'static>(
    state: &SplitCombineState,
    p: &Palette,
    cx: &mut Context<V>,
    on_tab: impl Fn(&mut V, SplitCombineTab, &mut Context<V>) + 'static + Clone,
    on_pick_source: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_parts: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_mutate: impl Fn(&mut V, Box<dyn FnOnce(&mut SplitCombineState)>, &mut Context<V>) + 'static + Clone,
    on_start: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_save_defaults: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let pill = |id: (&'static str, usize), label: &'static str, active: bool| {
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
            .px_3()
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

    let cb_t1 = on_tab.clone();
    let cb_t2 = on_tab.clone();
    let tab_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .border_b_1()
        .border_color(p.divider)
        .child(pill(("sc-tb", 0), "Split File", state.active_tab == SplitCombineTab::Split).on_click(cx.listener(move |v, _, _, cx| cb_t1(v, SplitCombineTab::Split, cx))))
        .child(pill(("sc-tb", 1), "Combine Files", state.active_tab == SplitCombineTab::Combine).on_click(cx.listener(move |v, _, _, cx| cb_t2(v, SplitCombineTab::Combine, cx))));

    let cfg = state.current_cfg();
    let pct = if state.bytes_total > 0 { (state.bytes_done as f32 / state.bytes_total as f32).clamp(0.0, 1.0) } else { 0.0 };

    let body: AnyElement = match state.active_tab {
        SplitCombineTab::Split => {
            let cb_pick = on_pick_source.clone();
            let cb_go = on_start.clone();
            let cb_ca = on_cancel.clone();
            let cb_sv = on_save_defaults.clone();
            let cb_del = on_mutate.clone();
            let mut sizes = h_flex().gap_1p5().flex_wrap();
            for (i, (mb, lbl)) in [(10u64, "10 MB"), (50, "50 MB"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB"), (2048, "2 GB"), (4096, "4 GB")].into_iter().enumerate() {
                let on = state.chunk_mb == mb;
                let cb = on_mutate.clone();
                sizes = sizes.child(
                    pill(("sc-sz", i), lbl, on)
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |s| s.chunk_mb = mb), cx))),
                );
            }
            let src_label = state
                .source_file
                .as_ref()
                .map(|p| format!("{} ({})", p.display(), format::size(state.source_size)))
                .unwrap_or_else(|| "No source file selected.".into());
            let first_preview = state
                .source_file
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| cfg.part_filename(&n.to_string_lossy(), 1))
                .unwrap_or_else(|| "—".into());
            let est_parts = if state.source_size == 0 {
                0
            } else {
                (state.source_size + (state.chunk_mb.max(1) * 1024 * 1024) - 1) / (state.chunk_mb.max(1) * 1024 * 1024)
            };

            v_flex()
                .p_4()
                .gap_3()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(btn("sc-pick", "Choose File…", false).on_click(cx.listener(move |v, _, _, cx| cb_pick(v, cx))))
                        .child(div().text_xs().text_color(p.text).child(src_label)),
                )
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Chunk Size"))
                .child(sizes)
                .when_some(state.prefix_input.clone(), |d, inp| {
                    d.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().text_color(p.text_secondary).child("Split prefix:"))
                            .child(div().w(px(200.)).child(Input::new(&inp)))
                            .child(div().text_xs().text_color(p.text_tertiary).child(format!("Preview: {first_preview} ({est_parts} part(s))"))),
                    )
                })
                .child(
                    h_flex()
                        .id("sc-del-s")
                        .gap_2()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb_del(v, Box::new(|s| s.delete_after = !s.delete_after), cx)))
                        .child(div().text_xs().text_color(if state.delete_after { p.accent } else { p.text_tertiary }).child(if state.delete_after { "☑" } else { "☐" }))
                        .child(div().text_xs().text_color(p.text).child("Delete source file after splitting")),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .when(!state.running, |d| d.child(btn("sc-go", "Split Now", true).on_click(cx.listener(move |v, _, _, cx| cb_go(v, cx)))))
                        .when(state.running, |d| d.child(btn("sc-ca", "Cancel", false).on_click(cx.listener(move |v, _, _, cx| cb_ca(v, cx)))))
                        .child(btn("sc-sv", "Save Defaults", false).on_click(cx.listener(move |v, _, _, cx| cb_sv(v, cx)))),
                )
                .into_any_element()
        }
        SplitCombineTab::Combine => {
            let cb_add = on_add_parts.clone();
            let cb_clr = on_mutate.clone();
            let cb_rmp = on_mutate.clone();
            let cb_del = on_mutate.clone();
            let cb_go = on_start.clone();
            let cb_ca = on_cancel.clone();
            let out_preview = state
                .parts
                .first()
                .and_then(|p| p.file_name())
                .map(|n| cfg.combined_filename(&n.to_string_lossy()))
                .unwrap_or_else(|| "—".into());

            let parts_scroll = ScrollHandle::new();
            let mut list = v_flex().id("sc-parts").track_scroll(&parts_scroll).size_full().overflow_hidden().overflow_y_scroll().gap_1();
            for (i, part) in state.parts.iter().enumerate() {
                let cb_rm = on_mutate.clone();
                list = list.child(
                    h_flex()
                        .id(("sc-pt", i))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(part.to_string_lossy().into_owned()))
                        .child(div().id(("sc-rm", i)).text_xs().text_color(p.text_tertiary).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_rm(v, Box::new(move |s| { if i < s.parts.len() { s.parts.remove(i); } }), cx))).child("×")),
                );
            }

            v_flex()
                .flex_1()
                .min_h_0()
                .p_4()
                .gap_2p5()
                .child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(btn("sc-ap", "+ Add Parts", false).on_click(cx.listener(move |v, _, _, cx| cb_add(v, cx))))
                        .child(btn("sc-cl", "Clear", false).on_click(cx.listener(move |v, _, _, cx| cb_clr(v, Box::new(|s| s.parts.clear()), cx))))
                        .child(div().flex_1())
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("Output: {out_preview}"))),
                )
                .when_some(state.prefix_input.clone(), |d, inp| {
                    d.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().text_color(p.text_secondary).child("Prefix to strip:"))
                            .child(div().w(px(180.)).child(Input::new(&inp)))
                            .child(
                                h_flex()
                                    .id("sc-rmp")
                                    .gap_1p5()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _, _, cx| cb_rmp(v, Box::new(|s| s.remove_prefix_on_combine = !s.remove_prefix_on_combine), cx)))
                                    .child(div().text_xs().text_color(if state.remove_prefix_on_combine { p.accent } else { p.text_tertiary }).child(if state.remove_prefix_on_combine { "☑" } else { "☐" }))
                                    .child(div().text_xs().text_color(p.text).child("Remove prefix on combine")),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .id("sc-del-c")
                        .gap_2()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb_del(v, Box::new(|s| s.delete_after = !s.delete_after), cx)))
                        .child(div().text_xs().text_color(if state.delete_after { p.accent } else { p.text_tertiary }).child(if state.delete_after { "☑" } else { "☐" }))
                        .child(div().text_xs().text_color(p.text).child("Delete part files after combining")),
                )
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(Scrollbar::vertical(&parts_scroll).id("sc-parts-scroll").mode(ScrollbarMode::Always)))
                .child(
                    h_flex()
                        .gap_2()
                        .when(!state.running, |d| d.child(btn("sc-cg", "Combine Now", true).on_click(cx.listener(move |v, _, _, cx| cb_go(v, cx)))))
                        .when(state.running, |d| d.child(btn("sc-cc", "Cancel", false).on_click(cx.listener(move |v, _, _, cx| cb_ca(v, cx))))),
                )
                .into_any_element()
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(tab_bar)
        .when(state.running || state.bytes_done > 0, |d| {
            d.child(div().w_full().h(px(4.)).bg(p.divider).child(div().h_full().w(relative(pct)).bg(p.accent)))
        })
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
