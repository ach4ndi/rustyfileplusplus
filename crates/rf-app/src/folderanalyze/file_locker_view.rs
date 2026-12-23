//! File Lock Scanner & Process Unlocker tab (`ToolKind::FileLocker`).
//! Uses Windows Restart Manager API (`rstrtmgr.dll`) to detect locking processes and end them.

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::folderanalyze::file_locker::{self as win_fl, LockingProcess};

use crate::theme::{self, Palette};

pub struct FileLockerState {
    pub target: PathBuf,
    pub procs: Vec<LockingProcess>,
    pub loaded: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl FileLockerState {
    pub fn new(target: PathBuf) -> Self {
        Self { target, procs: Vec::new(), loaded: false, error: None, notice: None }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.scan();
        }
    }

    pub fn scan(&mut self) {
        self.loaded = true;
        match win_fl::find_locking_processes(&self.target) {
            Ok(list) => {
                self.procs = list;
                self.error = None;
                self.notice = Some(format!("Found {} locking process(es).", self.procs.len()));
            }
            Err(e) => {
                self.procs.clear();
                self.error = Some(e);
            }
        }
    }

    pub fn end_pid(&mut self, pid: u32) {
        match win_fl::end_process(pid) {
            Ok(_) => {
                self.notice = Some(format!("Terminated PID {pid}. Re-scanning…"));
                self.scan();
            }
            Err(e) => self.notice = Some(e),
        }
    }
}

pub fn render_file_locker<V: 'static>(
    state: &FileLockerState,
    p: &Palette,
    cx: &mut Context<V>,
    on_scan: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_kill: impl Fn(&mut V, u32, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let cb_sc = on_scan.clone();
    let bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("File Locker — {}", state.target.display())))
        .child(div().flex_1())
        .child(div().id("fl-sc").px_2p5().py_1().rounded(theme::RADIUS_SM).bg(p.accent).text_xs().text_color(rgb(0x0b120e)).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_sc(v, cx))).child("Re-scan Locks"));

    let body: AnyElement = if let Some(err) = &state.error {
        div().flex_1().p_6().text_sm().text_color(rgb(0xef4444)).child(err.clone()).into_any_element()
    } else if state.procs.is_empty() {
        div().flex_1().p_6().text_sm().text_color(rgb(0x22c55e)).child("No locking processes found — this file/folder appears unlocked.").into_any_element()
    } else {
        let mut list = v_flex().id("fl-rows").flex_1().min_h_0().overflow_y_scroll().p_3().gap_1p5();
        for (i, pr) in state.procs.iter().enumerate() {
            let pid = pr.pid;
            let cb_k = on_kill.clone();
            list = list.child(
                h_flex()
                    .id(("fl-pr", i))
                    .p_2p5()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .child(div().w(px(72.)).text_xs().font_family("Consolas").text_color(p.accent).child(format!("PID {}", pr.pid)))
                    .child(div().flex_1().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(pr.name.clone()))
                    .child(div().w(px(110.)).text_xs().text_color(p.text_secondary).child(pr.app_type))
                    .child(div().id(("fl-k", i)).px_2p5().py_0p5().rounded(theme::RADIUS_SM).bg(rgb(0xef4444)).text_xs().text_color(rgb(0xffffff)).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_k(v, pid, cx))).child("End Process")),
            );
        }
        list.into_any_element()
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(bar)
        .when_some(state.notice.clone(), |d, n| d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n)))
        .child(body)
        .into_any_element()
}
