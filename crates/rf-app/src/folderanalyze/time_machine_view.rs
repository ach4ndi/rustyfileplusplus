//! Time Machine tab (`ToolKind::TimeMachine`): browse Windows VSS Shadow Copies
//! and compare/restore past versions of files inside the target folder.

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::glint_tools::{TimeMachineConfig, VssShadow};
use rf_core::format;
use rf_win::folderanalyze::time_machine::{self as win_tm, SnapshotItem, SnapshotItemStatus};

use crate::theme::{self, Palette};

pub struct TimeMachineState {
    pub live_dir: PathBuf,
    pub shadows: Vec<VssShadow>,
    pub selected: usize,
    pub items: Vec<SnapshotItem>,
    pub loaded: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub scroll_left: ScrollHandle,
    pub scroll_right: ScrollHandle,
    config_dir: Option<PathBuf>,
}

impl TimeMachineState {
    pub fn new(live_dir: PathBuf, config_dir: Option<PathBuf>) -> Self {
        Self {
            live_dir,
            shadows: Vec::new(),
            selected: 0,
            items: Vec::new(),
            loaded: false,
            error: None,
            notice: None,
            scroll_left: ScrollHandle::new(),
            scroll_right: ScrollHandle::new(),
            config_dir,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if !self.loaded {
            self.refresh();
        }
    }

    pub fn refresh(&mut self) {
        self.loaded = true;
        match win_tm::list_shadows() {
            Ok(list) => {
                self.shadows = list;
                self.error = None;
                if !self.shadows.is_empty() {
                    self.selected = self.selected.min(self.shadows.len() - 1);
                    self.load_selected();
                } else {
                    self.items.clear();
                    self.notice = Some("No Windows Shadow Copies found on this system.".into());
                }
            }
            Err(e) => {
                self.shadows.clear();
                self.items.clear();
                self.error = Some(e);
            }
        }
    }

    pub fn select(&mut self, idx: usize) {
        if idx < self.shadows.len() {
            self.selected = idx;
            self.load_selected();
        }
    }

    fn load_selected(&mut self) {
        let Some(sh) = self.shadows.get(self.selected) else { return };
        match win_tm::list_snapshot_folder(&self.live_dir, sh) {
            Ok(list) => {
                self.items = list;
                self.error = None;
            }
            Err(e) => {
                self.items.clear();
                self.notice = Some(e);
            }
        }
    }

    pub fn restore_beside(&mut self, idx: usize) {
        let Some(it) = self.items.get(idx) else { return };
        let cfg = self.config_dir.as_deref().map(TimeMachineConfig::load).unwrap_or_default();
        let dest = if it.live_path.exists() {
            let name = format!("{}{}", it.name, cfg.restore_suffix);
            self.live_dir.join(name)
        } else {
            it.live_path.clone()
        };
        match win_tm::restore_file(&it.shadow_path, &dest) {
            Ok(_) => self.notice = Some(format!("Restored to {}", dest.display())),
            Err(e) => self.notice = Some(e),
        }
    }
}

pub fn render_time_machine<V: 'static>(
    state: &TimeMachineState,
    p: &Palette,
    cx: &mut Context<V>,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_select: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_restore: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let cb_ref = on_refresh.clone();
    let header = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Time Machine — {}", state.live_dir.display())))
        .child(div().flex_1())
        .child(
            div()
                .id("tm-ref")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb_ref(v, cx)))
                .child("Refresh Snapshots"),
        );

    let body: AnyElement = if let Some(err) = &state.error {
        div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
    } else {
        let mut left = v_flex().id("tm-snaps").track_scroll(&state.scroll_left).size_full().overflow_hidden().overflow_y_scroll().p_2().gap_1();
        for (i, sh) in state.shadows.iter().enumerate() {
            let on = i == state.selected;
            let cb = on_select.clone();
            left = left.child(
                v_flex()
                    .id(("tm-sh", i))
                    .p_2()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.selection } else { p.pressed })
                    .cursor_pointer()
                    .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                    .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(sh.creation_time.clone()))
                    .child(div().text_xs().text_color(p.text_tertiary).child(sh.original_volume.clone())),
            );
        }

        let mut right = v_flex().id("tm-items").track_scroll(&state.scroll_right).size_full().overflow_hidden().overflow_y_scroll().p_2().gap_1();
        if state.items.is_empty() {
            right = right.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No items in this snapshot folder."));
        } else {
            for (i, it) in state.items.iter().enumerate() {
                let (lbl, col) = match it.status {
                    SnapshotItemStatus::DeletedFromLive => ("Deleted", rgb(0xef4444)),
                    SnapshotItemStatus::Modified => ("Modified", rgb(0xdcb22a)),
                    SnapshotItemStatus::Same => ("Same", rgb(0x22c55e)),
                };
                let cb_rs = on_restore.clone();
                let it_name = it.name.clone();
                right = right.child(
                    h_flex()
                        .id(("tm-it", i))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(p.divider)
                        .hover(|s| s.bg(p.hover))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let nm = it_name.clone();
                            let items = vec![
                                Item::action("Copy Name", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(nm.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(div().w(px(64.)).text_xs().text_color(col).child(lbl))
                        .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(it.name.clone()))
                        .child(div().w(px(74.)).text_xs().text_color(p.text_tertiary).child(format::size(it.size)))
                        .child(
                            div()
                                .id(("tm-rs", i))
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
                                .on_click(cx.listener(move |v, _, _, cx| cb_rs(v, i, cx)))
                                .child("Restore"),
                        ),
                );
            }
        }
        h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .w(px(260.))
                    .flex_shrink_0()
                    .h_full()
                    .overflow_hidden()
                    .border_r_1()
                    .border_color(p.divider)
                    .child(left)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll_left)
                            .id("tm-snaps-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(right)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll_right)
                            .id("tm-items-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
            )
            .into_any_element()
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
