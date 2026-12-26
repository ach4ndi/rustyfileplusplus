//! Folder Metadata Timeline (MACB) tab (`ToolKind::Timeline`).
//! Builds chronological Created / Modified / Accessed events across a folder with CSV export.

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

#[derive(Clone, Debug)]
pub struct TimelineEvent {
    pub ts_secs: u64,
    pub time_str: String,
    pub kind: &'static str,
    pub path: String,
}

pub struct TimelineState {
    pub root: PathBuf,
    pub events: Vec<TimelineEvent>,
    pub filter_kind: Option<&'static str>,
    pub loaded: bool,
    pub notice: Option<String>,
    pub scroll: ScrollHandle,
}

impl TimelineState {
    pub fn new(root: PathBuf) -> Self {
        Self { root, events: Vec::new(), filter_kind: None, loaded: false, notice: None, scroll: ScrollHandle::new() }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.reload();
        }
    }

    pub fn reload(&mut self) {
        self.loaded = true;
        let mut evs = Vec::new();
        let mut stack = vec![self.root.clone()];
        let mut seen = 0usize;
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for ent in rd.flatten() {
                if seen >= 2000 {
                    break;
                }
                seen += 1;
                let p = ent.path();
                let Ok(m) = ent.metadata() else { continue };
                if m.is_dir() {
                    stack.push(p.clone());
                }
                let ps = p.to_string_lossy().into_owned();
                for (kind, st) in [("Modified", m.modified().ok()), ("Created", m.created().ok()), ("Accessed", m.accessed().ok())] {
                    if let Some(t) = st {
                        let secs = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                        let dt: chrono::DateTime<chrono::Local> = t.into();
                        evs.push(TimelineEvent {
                            ts_secs: secs,
                            time_str: dt.format("%Y-%m-%d %H:%M:%S").to_string(),
                            kind,
                            path: ps.clone(),
                        });
                    }
                }
            }
        }
        evs.sort_by(|a, b| b.ts_secs.cmp(&a.ts_secs));
        self.events = evs;
    }

    pub fn export_csv(&mut self) {
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let out = self.root.join(format!("timeline_{ts}.csv"));
        let mut csv = String::from("Time,Event,Path\n");
        for e in &self.events {
            csv.push_str(&format!("\"{}\",\"{}\",\"{}\"\n", e.time_str, e.kind, e.path.replace('"', "\"\"")));
        }
        match std::fs::write(&out, csv) {
            Ok(_) => self.notice = Some(format!("Exported {} event(s) to {}", self.events.len(), out.display())),
            Err(e) => self.notice = Some(format!("Export failed: {e}")),
        }
    }
}

pub fn render_timeline<V: 'static>(
    state: &TimelineState,
    p: &Palette,
    cx: &mut Context<V>,
    on_filter: impl Fn(&mut V, Option<&'static str>, &mut Context<V>) + 'static + Clone,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let pill = |id: usize, lbl: &'static str, f: Option<&'static str>, cx: &mut Context<V>| {
        let on = state.filter_kind == f;
        let cb = on_filter.clone();
        div()
            .id(("tl-f", id))
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| cb(v, f, cx)))
            .child(lbl)
    };
    let cb_ref = on_refresh.clone();
    let cb_exp = on_export.clone();
    let bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(pill(0, "All", None, cx))
        .child(pill(1, "Modified", Some("Modified"), cx))
        .child(pill(2, "Created", Some("Created"), cx))
        .child(pill(3, "Accessed", Some("Accessed"), cx))
        .child(div().flex_1())
        .child(div().id("tl-ref").px_2p5().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_ref(v, cx))).child("Refresh"))
        .child(div().id("tl-exp").px_2p5().py_0p5().rounded(theme::RADIUS_SM).bg(p.accent).text_xs().text_color(rgb(0x0b120e)).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_exp(v, cx))).child("Export CSV"));

    let mut list = v_flex().id("tl-rows").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll();
    for (i, e) in state.events.iter().filter(|e| state.filter_kind.is_none_or(|k| e.kind == k)).take(600).enumerate() {
        let col = match e.kind {
            "Created" => rgb(0x22c55e),
            "Modified" => rgb(0x3898ec),
            _ => rgb(0xdcb22a),
        };
        let ev_path = e.path.clone();
        list = list.child(
            h_flex()
                .id(("tl-r", i))
                .px_3()
                .py_1()
                .gap_2()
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
                .child(div().w(px(138.)).text_xs().font_family("Consolas").text_color(p.text_tertiary).child(e.time_str.clone()))
                .child(div().w(px(68.)).text_xs().text_color(col).child(e.kind))
                .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(e.path.clone())),
        );
    }

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(bar)
        .when_some(state.notice.clone(), |d, n| d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n)))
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
                        .id("tl-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                ),
        )
        .into_any_element()
}
