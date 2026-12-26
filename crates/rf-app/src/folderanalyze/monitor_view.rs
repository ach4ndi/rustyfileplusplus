//! Live Folder Monitor tab (`ToolKind::FolderMonitor`).
//! Adds opened/selected folders to its Folder List, auto-starts monitoring with `notify`,
//! supports Start / Stop, adding more folders live, event-type filters, live text filter, and CSV export.

use std::cell::RefCell;
use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::monitor_config::FolderMonitorConfig;
use rf_win::folderanalyze::monitor::{MonitorEvent, MonitorEventKind, MonitorHandle};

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
pub enum MonitorSubTab {
    #[default]
    Events,
    FolderList,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EventFilter {
    #[default]
    All,
    Created,
    Modified,
    Removed,
    Renamed,
}

impl EventFilter {
    pub const ALL: [Self; 5] = [Self::All, Self::Created, Self::Modified, Self::Removed, Self::Renamed];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Created => "Created",
            Self::Modified => "Modified",
            Self::Removed => "Removed",
            Self::Renamed => "Renamed",
        }
    }

    pub fn matches(self, k: MonitorEventKind) -> bool {
        match self {
            Self::All => true,
            Self::Created => k == MonitorEventKind::Created,
            Self::Modified => k == MonitorEventKind::Modified,
            Self::Removed => k == MonitorEventKind::Removed,
            Self::Renamed => k == MonitorEventKind::Renamed,
        }
    }
}

pub struct FolderMonitorState {
    pub dirs: Vec<PathBuf>,
    pub sub_tab: MonitorSubTab,
    pub events: Vec<MonitorEvent>,
    pub filter: EventFilter,
    pub search_text: String,
    pub search_input: Option<Entity<InputState>>,
    pub cfg: FolderMonitorConfig,
    pub handle: Option<MonitorHandle>,
    pub notice: Option<String>,
    config_dir: Option<PathBuf>,
}

impl FolderMonitorState {
    pub fn new(target: PathBuf, dirs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(FolderMonitorConfig::load).unwrap_or_default();
        let initial_dirs = if dirs.is_empty() { vec![target] } else { dirs };
        let mut this = Self {
            dirs: initial_dirs,
            sub_tab: MonitorSubTab::Events,
            events: Vec::new(),
            filter: EventFilter::All,
            search_text: String::new(),
            search_input: None,
            cfg,
            handle: None,
            notice: None,
            config_dir,
        };
        if this.cfg.auto_start_on_open && !this.dirs.is_empty() {
            this.start();
        }
        this
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_some()
    }

    pub fn start(&mut self) {
        self.stop();
        if let Some(d) = self.config_dir.as_deref() {
            self.cfg = FolderMonitorConfig::load(d);
        }
        if self.dirs.is_empty() {
            self.notice = Some("Add at least one folder to monitor.".into());
            return;
        }
        match MonitorHandle::start(self.dirs.clone(), self.cfg.clone()) {
            Ok(h) => {
                self.handle = Some(h);
                self.notice = Some(format!("Monitoring {} folder(s)…", self.dirs.len()));
            }
            Err(e) => {
                self.notice = Some(e);
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(h) = self.handle.take() {
            h.stop();
            self.notice = Some("Monitoring stopped.".into());
        }
    }

    pub fn add_dirs(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0usize;
        for p in paths {
            if !self.dirs.contains(&p) {
                self.dirs.push(p);
                added += 1;
            }
        }
        if added > 0 && self.is_running() {
            self.start();
        }
    }

    pub fn remove_dir(&mut self, idx: usize) {
        if idx < self.dirs.len() {
            self.dirs.remove(idx);
            if self.is_running() {
                if self.dirs.is_empty() {
                    self.stop();
                } else {
                    self.start();
                }
            }
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(h) = self.handle.as_ref() else { return false };
        let _ = h.drain(&mut self.events, self.cfg.max_events.max(200));
        true
    }

    pub fn export_csv(&mut self) {
        let Some(base) = self.dirs.first() else { return };
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let out_path = base.join(format!("folder_monitor_{ts}.csv"));
        let mut csv = String::from("Time,Event,Path\n");
        for ev in &self.events {
            csv.push_str(&format!("\"{}\",\"{}\",\"{}\"\n", ev.time, ev.kind.label(), ev.path.replace('"', "\"\"")));
        }
        match std::fs::write(&out_path, csv) {
            Ok(_) => self.notice = Some(format!("Exported {} event(s) to {}", self.events.len(), out_path.display())),
            Err(e) => self.notice = Some(format!("Export failed: {e}")),
        }
    }
}

fn kind_badge(k: MonitorEventKind) -> (u32, u32) {
    match k {
        MonitorEventKind::Created => (0x22c55e, 0x071a0e),
        MonitorEventKind::Modified => (0x3898ec, 0x071522),
        MonitorEventKind::Removed => (0xef4444, 0x1a0808),
        MonitorEventKind::Renamed => (0xdcb22a, 0x191404),
        MonitorEventKind::Other => (0x64748b, 0x0f172a),
    }
}

pub fn render_folder_monitor<V: 'static>(
    state: &FolderMonitorState,
    p: &Palette,
    cx: &mut Context<V>,
    on_sub_tab: impl Fn(&mut V, MonitorSubTab, &mut Context<V>) + 'static + Clone,
    on_toggle_run: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_dir: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_remove_dir: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_clear_dirs: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_clear_events: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_filter: impl Fn(&mut V, EventFilter, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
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

    let running = state.is_running();
    let cb_run = on_toggle_run.clone();
    let cb_add = on_add_dir.clone();
    let cb_clr = on_clear_events.clone();
    let cb_exp = on_export.clone();
    let cb_t1 = on_sub_tab.clone();
    let cb_t2 = on_sub_tab.clone();

    let sub_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(pill(("fm-st", 0), format!("Events ({})", state.events.len()), state.sub_tab == MonitorSubTab::Events).on_click(cx.listener(move |v, _, _, cx| cb_t1(v, MonitorSubTab::Events, cx))))
        .child(pill(("fm-st", 1), format!("Folder List ({})", state.dirs.len()), state.sub_tab == MonitorSubTab::FolderList).on_click(cx.listener(move |v, _, _, cx| cb_t2(v, MonitorSubTab::FolderList, cx))))
        .child(div().flex_1())
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if running { rgb(0x22c55e).into() } else { p.text_tertiary })
                .child(if running { "● Live" } else { "○ Stopped" }),
        );

    let toolbar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .flex_wrap()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(btn("fm-run", if running { "Stop" } else { "Start Monitoring" }, !running).on_click(cx.listener(move |v, _, _, cx| cb_run(v, cx))))
        .child(btn("fm-add", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_add(v, cx))))
        .child(btn("fm-clr", "Clear Log", false).on_click(cx.listener(move |v, _, _, cx| cb_clr(v, cx))))
        .child(btn("fm-exp", "Export CSV", false).on_click(cx.listener(move |v, _, _, cx| cb_exp(v, cx))))
        .when_some(state.search_input.clone(), |d, inp| {
            d.child(div().w(px(220.)).child(Input::new(&inp)))
        });

    let body: AnyElement = match state.sub_tab {
        MonitorSubTab::Events => {
            let mut filter_bar = h_flex().flex_shrink_0().px_3().py_1().gap_1p5().border_b_1().border_color(p.divider);
            for (i, f) in EventFilter::ALL.into_iter().enumerate() {
                let cb = on_filter.clone();
                filter_bar = filter_bar.child(
                    pill(("fm-flt", i), f.label().into(), state.filter == f)
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, f, cx))),
                );
            }
            let needle = state.search_text.trim().to_ascii_lowercase();
            let ev_scroll = ScrollHandle::new();
            let mut list = v_flex().id("fm-rows").track_scroll(&ev_scroll).size_full().overflow_hidden().overflow_y_scroll();
            let shown: Vec<&MonitorEvent> = state
                .events
                .iter()
                .filter(|ev| state.filter.matches(ev.kind) && (needle.is_empty() || ev.path.to_ascii_lowercase().contains(&needle)))
                .take(500)
                .collect();
            if shown.is_empty() {
                list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child(if running { "Waiting for file system changes…" } else { "Monitoring is stopped. Click Start Monitoring to watch your folders." }));
            } else {
                for (i, ev) in shown.into_iter().enumerate() {
                    let (bg_hex, fg_hex) = kind_badge(ev.kind);
                    let ev_path = ev.path.clone();
                    list = list.child(
                        h_flex()
                            .id(("fm-ev", i))
                            .px_3()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(p.divider)
                            .hover(|s| s.bg(p.hover))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                use gpui_kit::assets::IconName as L;
                                let p_open = PathBuf::from(&ev_path);
                                let p_tab = PathBuf::from(&ev_path);
                                let p_cp = ev_path.clone();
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
                                ];
                                fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                            }))
                            .child(div().w(px(64.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(ev.time.clone()))
                            .child(div().w(px(74.)).flex_shrink_0().px_1p5().py_0p5().rounded(theme::RADIUS_SM).bg(rgb(bg_hex)).text_xs().text_color(rgb(fg_hex)).font_weight(FontWeight::MEDIUM).child(ev.kind.label()))
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(ev.path.clone())),
                    );
                }
            }
            let list_wrap = div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(Scrollbar::vertical(&ev_scroll).id("fm-rows-scroll").mode(ScrollbarMode::Always));
            v_flex().flex_1().min_h_0().child(filter_bar).child(list_wrap).into_any_element()
        }
        MonitorSubTab::FolderList => {
            let cb_cl = on_clear_dirs.clone();
            let dir_scroll = ScrollHandle::new();
            let mut list = v_flex().id("fm-dirs").track_scroll(&dir_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            if state.dirs.is_empty() {
                list = list.child(div().text_sm().text_color(p.text_tertiary).child("No folders in watch list. Click + Add Folder."));
            } else {
                for (i, d) in state.dirs.iter().enumerate() {
                    let cb_rm = on_remove_dir.clone();
                    list = list.child(
                        h_flex()
                            .id(("fm-di", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(d.to_string_lossy().into_owned()))
                            .child(div().id(("fm-rm", i)).px_1p5().text_xs().text_color(p.text_tertiary).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_rm(v, i, cx))).child("×")),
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
                        .py_1()
                        .gap_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(btn("fm-dl-cl", "Clear List", false).on_click(cx.listener(move |v, _, _, cx| cb_cl(v, cx)))),
                )
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(Scrollbar::vertical(&dir_scroll).id("fm-dirs-scroll").mode(ScrollbarMode::Always)))
                .into_any_element()
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(sub_bar)
        .child(toolbar)
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
