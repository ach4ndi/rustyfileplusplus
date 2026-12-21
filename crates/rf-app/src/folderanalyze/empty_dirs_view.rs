//! Remove Empty Directories (RED-style) UI state and renderer.
//! Settings persist portably in `<exe_dir>\config\empty_dirs.json`.

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::empty_dirs::{EmptyDeleteMode, EmptyDirSettings, EmptyScanResult, scan_empty_dirs};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptySubTab {
    #[default]
    Scan,
    Settings,
    About,
}

pub struct EmptyDirsState {
    pub sub_tab: EmptySubTab,
    pub settings: EmptyDirSettings,
    pub config_dir: Option<PathBuf>,
    pub result: Option<EmptyScanResult>,
    pub status: String,
    pub scanning: bool,
}

impl EmptyDirsState {
    pub fn new(config_dir: Option<PathBuf>) -> Self {
        let settings = config_dir
            .as_deref()
            .map(EmptyDirSettings::load)
            .unwrap_or_default();
        Self {
            sub_tab: EmptySubTab::Scan,
            settings,
            config_dir,
            result: None,
            status: "Ready. Click Scan Now to find empty directories.".into(),
            scanning: false,
        }
    }

    pub fn save_settings(&self) {
        if let Some(dir) = &self.config_dir {
            self.settings.save(dir);
        }
    }

    pub fn run_scan_sync(&mut self, root: PathBuf) {
        self.scanning = true;
        let res = scan_empty_dirs(&root, &self.settings);
        self.status = format!(
            "Found {} empty director(ies) (scanned {}, {} errors).",
            res.empty_dirs.len(),
            res.scanned_dirs,
            res.errors
        );
        self.result = Some(res);
        self.scanning = false;
    }

    pub fn delete_found(&mut self) {
        let Some(res) = self.result.as_ref() else {
            self.status = "Run a scan first.".into();
            return;
        };
        if self.settings.delete_mode == EmptyDeleteMode::Simulate {
            self.status = format!(
                "Simulated deletion of {} empty director(ies) — nothing removed.",
                res.empty_dirs.len()
            );
            return;
        }
        let mut removed = 0usize;
        let mut failed = 0usize;
        for entry in &res.empty_dirs {
            let p = PathBuf::from(&entry.path);
            let r = match self.settings.delete_mode {
                EmptyDeleteMode::RecycleBin => {
                    rf_win::fileops::shell_delete_quiet(&[p], true).map(|_| ()).map_err(|e| e.to_string())
                }
                EmptyDeleteMode::Permanent => std::fs::remove_dir(&p).map_err(|e| e.to_string()),
                EmptyDeleteMode::Simulate => Ok(()),
            };
            match r {
                Ok(()) => removed += 1,
                Err(_) => {
                    failed += 1;
                    if !self.settings.ignore_delete_errors || failed as u32 >= self.settings.max_loop_errors {
                        break;
                    }
                }
            }
            if self.settings.delete_pause_ms > 0 && self.settings.delete_pause_ms <= 500 {
                std::thread::sleep(std::time::Duration::from_millis(self.settings.delete_pause_ms));
            }
        }
        self.status = format!("Removed {removed} empty director(ies), {failed} failed.");
        self.result = None;
    }
}

pub fn render_empty_dirs<V: 'static>(
    state: &EmptyDirsState,
    root: &std::path::Path,
    p: &Palette,
    cx: &mut Context<V>,
    on_subtab: impl Fn(&mut V, EmptySubTab, &mut Context<V>) + 'static + Clone,
    on_scan: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_delete: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_toggle: impl Fn(&mut V, &'static str, &mut Context<V>) + 'static + Clone,
    on_reset: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> AnyElement {
    let sub_btn = |id: &'static str, label: &'static str, which: EmptySubTab, cx: &mut Context<V>| {
        let on = state.sub_tab == which;
        let cb = on_subtab.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, which, cx)))
            .child(label)
    };

    let bar = h_flex()
        .px_3()
        .py_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(sub_btn("ed-scan", "Scan", EmptySubTab::Scan, cx))
        .child(sub_btn("ed-settings", "Settings", EmptySubTab::Settings, cx))
        .child(sub_btn("ed-about", "About", EmptySubTab::About, cx))
        .child(div().flex_1())
        .child(div().text_xs().text_color(p.text_tertiary).child(format!("Root: {}", root.display())));

    let body: AnyElement = match state.sub_tab {
        EmptySubTab::Scan => {
            let mut v = v_flex().id("ed-body").flex_1().min_h_0().p_3().gap_2();
            v = v.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("ed-run-scan")
                            .px_3()
                            .py_1p5()
                            .rounded(theme::RADIUS_SM)
                            .bg(p.accent)
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| on_scan(v, cx)))
                            .child("Scan Now"),
                    )
                    .child(
                        div()
                            .id("ed-run-del")
                            .px_3()
                            .py_1p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .on_click(cx.listener(move |v, _, _, cx| on_delete(v, cx)))
                            .child(match state.settings.delete_mode {
                                EmptyDeleteMode::RecycleBin => "Recycle Found",
                                EmptyDeleteMode::Permanent => "Delete Found",
                                EmptyDeleteMode::Simulate => "Simulate Delete",
                            }),
                    )
                    .child(div().text_xs().text_color(p.text_secondary).child(state.status.clone())),
            );
            let mut list = v_flex().id("ed-list").flex_1().min_h_0().overflow_y_scroll().gap_0p5();
            if let Some(res) = &state.result {
                if res.empty_dirs.is_empty() {
                    list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No empty directories found under this folder."));
                } else {
                    for (i, entry) in res.empty_dirs.iter().take(400).enumerate() {
                        list = list.child(
                            h_flex()
                                .id(("ed-row", i))
                                .h(theme::ROW_H)
                                .px_2()
                                .gap_2()
                                .items_center()
                                .rounded(theme::RADIUS_SM)
                                .hover(|s| s.bg(p.hover))
                                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_sm().text_color(p.text).child(entry.path.clone()))
                                .child(div().w(px(190.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(entry.reason.clone())),
                        );
                    }
                }
            } else {
                list = list.child(div().p_4().text_sm().text_color(p.text_tertiary).child("Click Scan Now to search for empty folders using your portable settings."));
            }
            v.child(list).into_any_element()
        }
        EmptySubTab::Settings => {
            let toggle = |id: &'static str, key: &'static str, label: &'static str, checked: bool, cx: &mut Context<V>| {
                let cb = on_toggle.clone();
                h_flex()
                    .id(id)
                    .gap_2()
                    .items_center()
                    .cursor_pointer()
                    .py_0p5()
                    .on_click(cx.listener(move |v, _, _, cx| cb(v, key, cx)))
                    .child(
                        div()
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if checked { p.accent } else { p.divider })
                            .when(checked, |d| d.bg(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .when(checked, |d| d.child("✓")),
                    )
                    .child(div().text_sm().text_color(p.text).child(label))
            };
            let s = &state.settings;
            let cb_mode = on_toggle.clone();
            v_flex()
                .id("ed-set")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("General options"))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_sm().text_color(p.text_secondary).child("Delete mode:"))
                        .child(
                            div()
                                .id("ed-mode")
                                .px_2p5()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .text_xs()
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(|st| st.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| cb_mode(v, "delete_mode", cx)))
                                .child(s.delete_mode.label()),
                        ),
                )
                .child(toggle("ed-t-0kb", "zero_kb", "Directories with files that are 0 KB count as empty", s.zero_kb_counts_as_empty, cx))
                .child(toggle("ed-t-clip", "clipboard", "Detect paths in the clipboard", s.detect_clipboard_paths, cx))
                .child(toggle("ed-t-hid", "hidden", "Ignore hidden folders", s.ignore_hidden_folders, cx))
                .child(toggle("ed-t-sys", "system", "Skip system directories (recommended)", s.skip_system_dirs, cx))
                .child(toggle("ed-t-err", "ignore_err", "Ignore errors during deletion", s.ignore_delete_errors, cx))
                .child(toggle("ed-t-herr", "hide_err", "Hide scan errors", s.hide_scan_errors, cx))
                .child(div().h(px(1.)).bg(p.divider))
                .child(
                    h_flex()
                        .gap_4()
                        .child(
                            v_flex()
                                .flex_1()
                                .gap_1()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Ignore these files"))
                                .child(div().text_xs().text_color(rgb(0xd64e48)).child("Be careful: bad patterns can remove important files."))
                                .child(div().p_2().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text_secondary).child(s.ignore_file_patterns.join("\n"))),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .gap_1()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Skip these directories"))
                                .child(div().text_xs().text_color(p.text_tertiary).child("Ignored when searching:"))
                                .child(div().p_2().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed).text_xs().text_color(p.text_secondary).child(s.skip_dir_names.join("\n"))),
                        ),
                )
                .child(div().h(px(1.)).bg(p.divider))
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Advanced"))
                .child(
                    h_flex()
                        .gap_4()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(format!("Max nesting depth (-1 = infinite): {}", s.max_depth))
                        .child(format!("Pause between deletes: {} ms", s.delete_pause_ms))
                        .child(format!("Loop error stop limit: {}", s.max_loop_errors)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .id("ed-reset")
                                .px_3()
                                .py_1p5()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .text_xs()
                                .text_color(p.text)
                                .cursor_pointer()
                                .hover(|st| st.bg(p.hover))
                                .on_click(cx.listener(move |v, _, _, cx| on_reset(v, cx)))
                                .child("Reset to default settings"),
                        )
                        .child(div().text_xs().text_color(p.text_tertiary).child("Saved portably to config\\empty_dirs.json")),
                )
                .into_any_element()
        }
        EmptySubTab::About => v_flex()
            .flex_1()
            .p_4()
            .gap_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Empty Folders Scanner (RED-style)"))
            .child(div().text_xs().text_color(p.text_secondary).child("Scans bottom-up so nested empty folders are detected cleanly. Defaults to Move to Recycle Bin for safety."))
            .child(div().text_xs().text_color(p.text_tertiary).child("Edit config\\empty_dirs.json directly to customize glob patterns (*.tmp, desktop.ini, Thumbs.db) and skipped directory names."))
            .into_any_element(),
    };

    v_flex().size_full().child(bar).child(body).into_any_element()
}
