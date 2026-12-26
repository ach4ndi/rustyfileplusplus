//! Batch Timestamp & Attributes tab (`ToolKind::TimeAttrs`) combining NewFileTime,
//! Attribute/EXIF Changer, and file-list batch apply workflows.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::time_attrs::{
    AttrTri, DateTimeParts, ExifTimeKind, ShiftUnit, TimeAttrsConfig, TimeField, TimeOpMode,
    parse_datetime, parse_filename_time,
};
use rf_win::folderanalyze::time_attrs as win_ta;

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
pub enum TimeAttrsSubTab {
    #[default]
    Changes,
    FileList,
}

fn format_dt(dt: DateTimeParts) -> String {
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second)
}

pub struct TimeAttrsState {
    pub inputs: Vec<PathBuf>,
    pub sub_tab: TimeAttrsSubTab,
    pub mode: TimeOpMode,
    pub apply_modified: bool,
    pub apply_created: bool,
    pub apply_accessed: bool,
    pub modified_text: String,
    pub created_text: String,
    pub accessed_text: String,
    pub shift_text: String,
    pub shift_unit: ShiftUnit,
    pub copy_from: TimeField,
    pub exif_kind: ExifTimeKind,
    pub attr_r: AttrTri,
    pub attr_a: AttrTri,
    pub attr_h: AttrTri,
    pub attr_s: AttrTri,
    pub change_attrs: bool,
    pub recursive: bool,
    pub include_folders: bool,
    pub include_hidden: bool,
    pub notice: Option<String>,
    pub modified_input: Option<Entity<InputState>>,
    pub created_input: Option<Entity<InputState>>,
    pub accessed_input: Option<Entity<InputState>>,
    pub shift_input: Option<Entity<InputState>>,
    pub list_scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
}

impl TimeAttrsState {
    pub fn new(target: PathBuf, inputs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(TimeAttrsConfig::load).unwrap_or_default();
        let now = format_dt(win_ta::now_parts());
        Self {
            inputs: if inputs.is_empty() { vec![target] } else { inputs },
            sub_tab: TimeAttrsSubTab::FileList,
            mode: cfg.default_mode,
            apply_modified: cfg.default_apply_modified,
            apply_created: cfg.default_apply_created,
            apply_accessed: cfg.default_apply_accessed,
            modified_text: now.clone(),
            created_text: now.clone(),
            accessed_text: now,
            shift_text: "1".into(),
            shift_unit: ShiftUnit::Hours,
            copy_from: TimeField::Modified,
            exif_kind: ExifTimeKind::Generated,
            attr_r: AttrTri::Unchanged,
            attr_a: AttrTri::Unchanged,
            attr_h: AttrTri::Unchanged,
            attr_s: AttrTri::Unchanged,
            change_attrs: false,
            recursive: cfg.recursive_subfolders,
            include_folders: cfg.include_folders,
            include_hidden: cfg.include_hidden,
            notice: None,
            modified_input: None,
            created_input: None,
            accessed_input: None,
            shift_input: None,
            list_scroll: ScrollHandle::new(),
            config_dir,
        }
    }

    pub fn set_now_all(&mut self) {
        let now = format_dt(win_ta::now_parts());
        self.modified_text = now.clone();
        self.created_text = now.clone();
        self.accessed_text = now;
    }

    pub fn collect_targets(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stack: Vec<PathBuf> = self.inputs.iter().cloned().rev().collect();
        while let Some(p) = stack.pop() {
            let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
            let is_dir = meta.is_dir();
            if is_dir {
                if self.include_folders && seen.insert(p.clone()) {
                    out.push(p.clone());
                }
                if self.recursive || self.inputs.contains(&p) {
                    if let Ok(rd) = std::fs::read_dir(&p) {
                        for ent in rd.flatten() {
                            let ch = ent.path();
                            if !self.include_hidden {
                                if let Some(n) = ch.file_name().map(|s| s.to_string_lossy()) {
                                    if n.starts_with('.') {
                                        continue;
                                    }
                                }
                            }
                            let ch_dir = std::fs::symlink_metadata(&ch).is_ok_and(|m| m.is_dir());
                            if ch_dir && !self.recursive {
                                if self.include_folders && seen.insert(ch.clone()) {
                                    out.push(ch);
                                }
                            } else {
                                stack.push(ch);
                            }
                        }
                    }
                }
            } else if seen.insert(p.clone()) {
                out.push(p);
            }
        }
        out
    }

    pub fn apply_all(&mut self) {
        let targets = self.collect_targets();
        if targets.is_empty() {
            self.notice = Some("No matching files or folders to update.".into());
            return;
        }
        let attrs = if self.change_attrs {
            win_ta::AttrChanges {
                readonly: self.attr_r,
                archive: self.attr_a,
                hidden: self.attr_h,
                system: self.attr_s,
            }
        } else {
            win_ta::AttrChanges::default()
        };

        let mut updated = 0usize;
        let mut skipped = 0usize;
        let mut errors = 0usize;
        let mut first_err: Option<String> = None;

        let shift_amt = self.shift_text.trim().parse::<u64>().unwrap_or(0);
        let delta_secs = match self.mode {
            TimeOpMode::BeOlder => -self.shift_unit.to_secs(shift_amt),
            TimeOpMode::BeYounger => self.shift_unit.to_secs(shift_amt),
            _ => 0,
        };

        for path in &targets {
            let mut changed_any = false;
            let mut time_err: Option<String> = None;

            if self.apply_modified || self.apply_created || self.apply_accessed {
                let (c_ft, a_ft, m_ft) = match self.mode {
                    TimeOpMode::SetTime => {
                        let c = self.apply_created.then(|| parse_datetime(&self.created_text).and_then(win_ta::local_parts_to_filetime)).flatten();
                        let a = self.apply_accessed.then(|| parse_datetime(&self.accessed_text).and_then(win_ta::local_parts_to_filetime)).flatten();
                        let m = self.apply_modified.then(|| parse_datetime(&self.modified_text).and_then(win_ta::local_parts_to_filetime)).flatten();
                        (c, a, m)
                    }
                    TimeOpMode::BeOlder | TimeOpMode::BeYounger => match win_ta::get_file_times(path) {
                        Ok(cur) => (
                            self.apply_created.then(|| win_ta::shift_filetime(cur.created, delta_secs)),
                            self.apply_accessed.then(|| win_ta::shift_filetime(cur.accessed, delta_secs)),
                            self.apply_modified.then(|| win_ta::shift_filetime(cur.modified, delta_secs)),
                        ),
                        Err(e) => {
                            time_err = Some(e.to_string());
                            (None, None, None)
                        }
                    },
                    TimeOpMode::FilenameToTime => {
                        let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                        match parse_filename_time(&name).and_then(win_ta::local_parts_to_filetime) {
                            Some(ft) => (
                                self.apply_created.then_some(ft),
                                self.apply_accessed.then_some(ft),
                                self.apply_modified.then_some(ft),
                            ),
                            None => (None, None, None),
                        }
                    }
                    TimeOpMode::CopyTime => match win_ta::get_file_times(path) {
                        Ok(cur) => {
                            let src = match self.copy_from {
                                TimeField::Created => cur.created,
                                TimeField::Modified => cur.modified,
                                TimeField::Accessed => cur.accessed,
                            };
                            (
                                self.apply_created.then_some(src),
                                self.apply_accessed.then_some(src),
                                self.apply_modified.then_some(src),
                            )
                        }
                        Err(e) => {
                            time_err = Some(e.to_string());
                            (None, None, None)
                        }
                    },
                    TimeOpMode::FromExif => match win_ta::read_jpeg_exif_time(path, self.exif_kind).and_then(win_ta::local_parts_to_filetime) {
                        Some(ft) => (
                            self.apply_created.then_some(ft),
                            self.apply_accessed.then_some(ft),
                            self.apply_modified.then_some(ft),
                        ),
                        None => (None, None, None),
                    },
                };
                if let Some(e) = time_err {
                    errors += 1;
                    if first_err.is_none() {
                        first_err = Some(format!("{}: {e}", path.display()));
                    }
                    continue;
                }
                if c_ft.is_some() || a_ft.is_some() || m_ft.is_some() {
                    match win_ta::set_file_times(path, c_ft, a_ft, m_ft) {
                        Ok(_) => changed_any = true,
                        Err(e) => {
                            errors += 1;
                            if first_err.is_none() {
                                first_err = Some(format!("{}: {e}", path.display()));
                            }
                            continue;
                        }
                    }
                }
            }

            if attrs.any() {
                match win_ta::apply_attr_changes(path, attrs) {
                    Ok(_) => changed_any = true,
                    Err(e) => {
                        errors += 1;
                        if first_err.is_none() {
                            first_err = Some(format!("{}: {e}", path.display()));
                        }
                        continue;
                    }
                }
            }

            if changed_any {
                updated += 1;
            } else {
                skipped += 1;
            }
        }

        let mut msg = format!("Updated {updated} item(s), skipped {skipped}, errors {errors}.");
        if let Some(e) = first_err {
            msg.push_str(&format!(" First error: {e}"));
        }
        self.notice = Some(msg);
    }

    pub fn save_defaults(&mut self) {
        if let Some(d) = self.config_dir.as_deref() {
            let cfg = TimeAttrsConfig {
                recursive_subfolders: self.recursive,
                include_folders: self.include_folders,
                include_hidden: self.include_hidden,
                default_apply_modified: self.apply_modified,
                default_apply_created: self.apply_created,
                default_apply_accessed: self.apply_accessed,
                default_mode: self.mode,
            };
            cfg.save(d);
            self.notice = Some(format!("Saved defaults to {}", TimeAttrsConfig::file_path(d).display()));
        }
    }
}

pub fn render_time_attrs<V: 'static>(
    state: &TimeAttrsState,
    p: &Palette,
    cx: &mut Context<V>,
    on_sub: impl Fn(&mut V, TimeAttrsSubTab, &mut Context<V>) + 'static + Clone,
    on_mutate: impl Fn(&mut V, Box<dyn FnOnce(&mut TimeAttrsState)>, &mut Context<V>) + 'static + Clone,
    on_apply: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_save_defaults: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_now_all: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static + Clone,
    on_add_files: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_folder: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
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

    let chk = |id: &'static str, label: &'static str, on: bool, f: fn(&mut TimeAttrsState), cx: &mut Context<V>| {
        let cb = on_mutate.clone();
        h_flex()
            .id(id)
            .gap_1p5()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(f), cx)))
            .child(
                div()
                    .w(px(15.))
                    .h(px(15.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if on { "✓" } else { "" }),
            )
            .child(div().text_xs().text_color(p.text).child(label))
    };

    let tri_btn = |id: &'static str, label: &'static str, tri: AttrTri, f: fn(&mut TimeAttrsState), cx: &mut Context<V>| {
        let cb = on_mutate.clone();
        let (bd, bg, fg) = match tri {
            AttrTri::Unchanged => (p.divider, p.pressed, p.text_secondary),
            AttrTri::Set => (p.accent, p.selection, p.text),
            AttrTri::Clear => (rgb(0xef4444).into(), rgba(0xef444422).into(), rgb(0xef4444).into()),
        };
        h_flex()
            .id(id)
            .px_2p5()
            .py_1()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(bd)
            .bg(bg)
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(f), cx)))
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(fg).child(tri.symbol()))
            .child(div().text_xs().text_color(p.text).child(format!("{label}: {}", tri.label())))
    };

    let cb_s1 = on_sub.clone();
    let cb_s2 = on_sub.clone();
    let sub_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .border_b_1()
        .border_color(p.divider)
        .child(pill(("ta-st", 0), format!("File List ({})", state.inputs.len()), state.sub_tab == TimeAttrsSubTab::FileList).on_click(cx.listener(move |v, _, _, cx| cb_s2(v, TimeAttrsSubTab::FileList, cx))))
        .child(pill(("ta-st", 1), "Timestamps & Attributes".into(), state.sub_tab == TimeAttrsSubTab::Changes).on_click(cx.listener(move |v, _, _, cx| cb_s1(v, TimeAttrsSubTab::Changes, cx))));

    let body: AnyElement = match state.sub_tab {
        TimeAttrsSubTab::Changes => {
            let mut mode_row = h_flex().gap_1p5().flex_wrap();
            for (i, m) in TimeOpMode::ALL.into_iter().enumerate() {
                let cb = on_mutate.clone();
                mode_row = mode_row.child(
                    pill(("ta-md", i), m.label().into(), state.mode == m)
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |s| s.mode = m), cx))),
                );
            }

            let mode_panel: AnyElement = match state.mode {
                TimeOpMode::SetTime => {
                    let cb_now = on_now_all.clone();
                    v_flex()
                        .gap_2()
                        .when_some(state.modified_input.clone(), |d, inp| {
                            d.child(h_flex().gap_2().items_center().child(chk("ta-fm", "Modified", state.apply_modified, |s| s.apply_modified = !s.apply_modified, cx)).child(div().w(px(210.)).child(Input::new(&inp))))
                        })
                        .when_some(state.created_input.clone(), |d, inp| {
                            d.child(h_flex().gap_2().items_center().child(chk("ta-fc", "Created ", state.apply_created, |s| s.apply_created = !s.apply_created, cx)).child(div().w(px(210.)).child(Input::new(&inp))))
                        })
                        .when_some(state.accessed_input.clone(), |d, inp| {
                            d.child(h_flex().gap_2().items_center().child(chk("ta-fa", "Accessed", state.apply_accessed, |s| s.apply_accessed = !s.apply_accessed, cx)).child(div().w(px(210.)).child(Input::new(&inp))))
                        })
                        .child(h_flex().gap_2().child(btn("ta-now", "Set All to Current Time", false).on_click(cx.listener(move |v, _, w, cx| cb_now(v, w, cx)))))
                        .into_any_element()
                }
                TimeOpMode::BeOlder | TimeOpMode::BeYounger => {
                    let mut units = h_flex().gap_1p5();
                    for (i, u) in ShiftUnit::ALL.into_iter().enumerate() {
                        let cb = on_mutate.clone();
                        units = units.child(
                            pill(("ta-un", i), u.label().into(), state.shift_unit == u)
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |s| s.shift_unit = u), cx))),
                        );
                    }
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().text_xs().text_color(p.text_secondary).child(if state.mode == TimeOpMode::BeOlder { "Subtract:" } else { "Add:" }))
                                .when_some(state.shift_input.clone(), |d, inp| d.child(div().w(px(90.)).child(Input::new(&inp))))
                                .child(units),
                        )
                        .child(
                            h_flex()
                                .gap_3()
                                .child(chk("ta-sm", "Modified", state.apply_modified, |s| s.apply_modified = !s.apply_modified, cx))
                                .child(chk("ta-sc", "Created", state.apply_created, |s| s.apply_created = !s.apply_created, cx))
                                .child(chk("ta-sa", "Accessed", state.apply_accessed, |s| s.apply_accessed = !s.apply_accessed, cx)),
                        )
                        .into_any_element()
                }
                TimeOpMode::FilenameToTime => v_flex()
                    .gap_2()
                    .child(div().text_xs().text_color(p.text_secondary).child("Extracts dates like YYYYMMDD_HHMMSS or YYYY-MM-DD_HH-MM-SS from each filename."))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(chk("ta-nm", "Modified", state.apply_modified, |s| s.apply_modified = !s.apply_modified, cx))
                            .child(chk("ta-nc", "Created", state.apply_created, |s| s.apply_created = !s.apply_created, cx))
                            .child(chk("ta-na", "Accessed", state.apply_accessed, |s| s.apply_accessed = !s.apply_accessed, cx)),
                    )
                    .into_any_element(),
                TimeOpMode::CopyTime => {
                    let mut src_row = h_flex().gap_1p5();
                    for (i, tf) in TimeField::ALL.into_iter().enumerate() {
                        let cb = on_mutate.clone();
                        src_row = src_row.child(
                            pill(("ta-cf", i), tf.label().into(), state.copy_from == tf)
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |s| s.copy_from = tf), cx))),
                        );
                    }
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_2().items_center().child(div().text_xs().text_color(p.text_secondary).child("Copy from:")).child(src_row))
                        .child(
                            h_flex()
                                .gap_3()
                                .child(div().text_xs().text_color(p.text_secondary).child("To:"))
                                .child(chk("ta-cm", "Modified", state.apply_modified, |s| s.apply_modified = !s.apply_modified, cx))
                                .child(chk("ta-cc", "Created", state.apply_created, |s| s.apply_created = !s.apply_created, cx))
                                .child(chk("ta-ca", "Accessed", state.apply_accessed, |s| s.apply_accessed = !s.apply_accessed, cx)),
                        )
                        .into_any_element()
                }
                TimeOpMode::FromExif => {
                    let mut ex_row = h_flex().gap_1p5();
                    for (i, ek) in ExifTimeKind::ALL.into_iter().enumerate() {
                        let cb = on_mutate.clone();
                        ex_row = ex_row.child(
                            pill(("ta-ex", i), ek.label().into(), state.exif_kind == ek)
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, Box::new(move |s| s.exif_kind = ek), cx))),
                        );
                    }
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().text_color(p.text_secondary).child("Reads embedded EXIF DateTime from .jpg / .jpeg files."))
                        .child(ex_row)
                        .child(
                            h_flex()
                                .gap_3()
                                .child(chk("ta-em", "Modified", state.apply_modified, |s| s.apply_modified = !s.apply_modified, cx))
                                .child(chk("ta-ec", "Created", state.apply_created, |s| s.apply_created = !s.apply_created, cx))
                                .child(chk("ta-ea", "Accessed", state.apply_accessed, |s| s.apply_accessed = !s.apply_accessed, cx)),
                        )
                        .into_any_element()
                }
            };

            let cb_apply = on_apply.clone();
            let cb_save = on_save_defaults.clone();
            v_flex()
                .id("ta-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("File Date / Time"))
                .child(mode_row)
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(mode_panel),
                )
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .child(chk("ta-chg-a", "Change Attributes (click each pill to cycle: Unchanged → Set → Remove)", state.change_attrs, |s| s.change_attrs = !s.change_attrs, cx))
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .child(tri_btn("ta-ar", "R (Read-only)", state.attr_r, |s| s.attr_r = s.attr_r.cycle(), cx))
                                .child(tri_btn("ta-aa", "A (Archive)", state.attr_a, |s| s.attr_a = s.attr_a.cycle(), cx))
                                .child(tri_btn("ta-ah", "H (Hidden)", state.attr_h, |s| s.attr_h = s.attr_h.cycle(), cx))
                                .child(tri_btn("ta-as", "S (System)", state.attr_s, |s| s.attr_s = s.attr_s.cycle(), cx)),
                        ),
                )
                .child(
                    h_flex()
                        .gap_4()
                        .flex_wrap()
                        .child(chk("ta-rec", "Change in all subfolders", state.recursive, |s| s.recursive = !s.recursive, cx))
                        .child(chk("ta-incf", "Include folders", state.include_folders, |s| s.include_folders = !s.include_folders, cx))
                        .child(chk("ta-inch", "Include hidden", state.include_hidden, |s| s.include_hidden = !s.include_hidden, cx)),
                )
                .child(
                    h_flex()
                        .pt_1()
                        .gap_2()
                        .items_center()
                        .child(btn("ta-apply", "Apply to All", true).on_click(cx.listener(move |v, _, _, cx| cb_apply(v, cx))))
                        .child(btn("ta-save", "Save Defaults", false).on_click(cx.listener(move |v, _, _, cx| cb_save(v, cx)))),
                )
                .when_some(state.notice.clone(), |d, n| d.child(div().text_xs().text_color(p.accent).child(n)))
                .into_any_element()
        }
        TimeAttrsSubTab::FileList => {
            let cb_af = on_add_files.clone();
            let cb_ad = on_add_folder.clone();
            let cb_cl = on_mutate.clone();
            let mut rows = v_flex().id("ta-fl").track_scroll(&state.list_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            if state.inputs.is_empty() {
                rows = rows.child(div().text_sm().text_color(p.text_tertiary).child("No files or folders queued."));
            } else {
                for (i, path) in state.inputs.iter().enumerate() {
                    let cb_rm = on_mutate.clone();
                    let p_row = path.clone();
                    let cb_rm_ctx = on_mutate.clone();
                    let weak_ta = cx.entity().downgrade();
                    rows = rows.child(
                        h_flex()
                            .id(("ta-in", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .hover(|s| s.bg(p.hover))
                            .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                use gpui_kit::assets::IconName as L;
                                let p_open = p_row.clone();
                                let p_tab = p_row.clone();
                                let p_cp = p_row.display().to_string();
                                let w = weak_ta.clone();
                                let cb = cb_rm_ctx.clone();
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
                                    Item::action("Remove from Queue", MenuIcon::Lucide(L::Trash), move |_, cx| {
                                        let cb_i = cb.clone();
                                        let _ = w.update(cx, |v, cx| cb_i(v, Box::new(move |s| { if i < s.inputs.len() { s.inputs.remove(i); } }), cx));
                                    }),
                                ];
                                fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                            }))
                            .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(path.to_string_lossy().into_owned()))
                            .child(
                                div()
                                    .id(("ta-rm", i))
                                    .px_1p5()
                                    .text_xs()
                                    .text_color(p.text_tertiary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _, _, cx| cb_rm(v, Box::new(move |s| { if i < s.inputs.len() { s.inputs.remove(i); } }), cx)))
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
                        .child(btn("ta-fl-af", "+ Add Files", false).on_click(cx.listener(move |v, _, _, cx| cb_af(v, cx))))
                        .child(btn("ta-fl-ad", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_ad(v, cx))))
                        .child(btn("ta-fl-cl", "Clear", false).on_click(cx.listener(move |v, _, _, cx| cb_cl(v, Box::new(|s| s.inputs.clear()), cx))))
                        .child({
                            let paths_csv: Vec<String> = state.inputs.iter().map(|p| p.display().to_string()).collect();
                            let base_csv = state.inputs.first().and_then(|p| if p.is_dir() { Some(p.clone()) } else { p.parent().map(|x| x.to_path_buf()) });
                            btn("ta-fl-exp", "Export CSV", false).on_click(cx.listener(move |_, _, _, _| {
                                let mut csv = String::from("Path\n");
                                for s in &paths_csv {
                                    csv.push_str(&format!("\"{}\"\n", s.replace('"', "\"\"")));
                                }
                                if let Some(dir) = &base_csv {
                                    let _ = std::fs::write(dir.join("time_attrs_queue.csv"), csv);
                                }
                            }))
                        }),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(rows)
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&state.list_scroll)
                                .id("ta-fl-scroll")
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                        ),
                )
                .into_any_element()
        }
    };

    v_flex().size_full().overflow_hidden().child(sub_bar).child(body).into_any_element()
}
