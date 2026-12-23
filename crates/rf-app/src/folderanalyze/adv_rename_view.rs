//! Advanced Bulk Rename tab UI modeled after Rename Expert's 4-quadrant layout,
//! powered by `rf_core::folderanalyze::adv_rename`.

use std::path::PathBuf;
use std::sync::Mutex;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::adv_rename::{
    ActionStep, BatchMode, META_VARS, RenameAction, RenameProfile, TagContext, UndoBatch, UndoEntry, apply_pipeline, check_conflicts, long_path,
};
use rf_core::format;

use crate::theme::{self, Palette};

static NEXT_INPUTS: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

/// Stage selected files/folders from Bulk Rename before opening `ToolKind::AdvancedRename`.
pub fn set_next_inputs(paths: Vec<PathBuf>) {
    if let Ok(mut g) = NEXT_INPUTS.lock() {
        *g = Some(paths);
    }
}

fn load_history() -> Vec<UndoBatch> {
    crate::settings::app_dir()
        .and_then(|d| std::fs::read_to_string(d.join("adv_rename_history.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn take_next_inputs() -> Option<Vec<PathBuf>> {
    NEXT_INPUTS.lock().ok().and_then(|mut g| g.take())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Preview,
    Filter,
    Log,
}

#[derive(Clone, Debug)]
pub struct RenameEntry {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub checked: bool,
}

pub struct AdvRenameState {
    pub base_dir: PathBuf,
    pub mode: BatchMode,
    pub inspector_tab: InspectorTab,
    pub entries: Vec<RenameEntry>,
    pub selected_entry: usize,
    pub steps: Vec<ActionStep>,
    pub selected_step: usize,
    pub filter_files: bool,
    pub filter_folders: bool,
    pub show_meta_picker: bool,
    pub show_add_menu: bool,
    pub log: Vec<String>,
    pub undo_stack: Vec<UndoBatch>,
    pub redo_stack: Vec<UndoBatch>,
    pub notice: Option<String>,
    pub table_scroll: ScrollHandle,
    /// Shared live-updating form inputs bound to the currently selected action step.
    pub input_a: Option<Entity<InputState>>,
    pub input_b: Option<Entity<InputState>>,
    pub input_c: Option<Entity<InputState>>,
    pub inputs_synced_step: Option<usize>,
}

impl AdvRenameState {
    pub fn new(base_dir: PathBuf) -> Self {
        let staged = take_next_inputs().unwrap_or_default();
        let entries = if !staged.is_empty() {
            staged
                .into_iter()
                .map(|p| {
                    let meta = std::fs::metadata(&p).ok();
                    RenameEntry {
                        is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                        size: meta.map(|m| m.len()).unwrap_or(0),
                        checked: true,
                        path: p,
                    }
                })
                .collect()
        } else {
            let mut out = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&base_dir) {
                for e in rd.flatten().take(500) {
                    let p = e.path();
                    let meta = e.metadata().ok();
                    out.push(RenameEntry {
                        is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                        size: meta.map(|m| m.len()).unwrap_or(0),
                        checked: true,
                        path: p,
                    });
                }
            }
            out
        };
        Self {
            base_dir,
            mode: BatchMode::Rename,
            inspector_tab: InspectorTab::Preview,
            entries,
            selected_entry: 0,
            steps: vec![ActionStep {
                enabled: true,
                action: RenameAction::default_of("Renumber"),
            }],
            selected_step: 0,
            filter_files: true,
            filter_folders: true,
            show_meta_picker: false,
            show_add_menu: false,
            log: vec!["Advanced Bulk Rename ready.".into()],
            undo_stack: load_history(),
            redo_stack: Vec::new(),
            notice: None,
            table_scroll: ScrollHandle::new(),
            input_a: None,
            input_b: None,
            input_c: None,
            inputs_synced_step: None,
        }
    }

    pub fn persist_history(&self) {
        if let Some(dir) = crate::settings::app_dir() {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(j) = serde_json::to_string_pretty(&self.undo_stack) {
                let _ = std::fs::write(dir.join("adv_rename_history.json"), j);
            }
        }
    }

    pub fn redo_last(&mut self) {
        let Some(batch) = self.redo_stack.pop() else {
            self.notice = Some("Nothing to redo.".into());
            return;
        };
        let mut redone = 0usize;
        for en in &batch.entries {
            let res = if en.mode == BatchMode::Copy {
                std::fs::copy(long_path(&en.old_path), long_path(&en.new_path)).map(|_| ())
            } else {
                std::fs::rename(long_path(&en.old_path), long_path(&en.new_path))
            };
            if res.is_ok() {
                redone += 1;
                if en.mode != BatchMode::Copy {
                    if let Some(item) = self.entries.iter_mut().find(|e| e.path == en.old_path) {
                        item.path = en.new_path.clone();
                    }
                }
            }
        }
        self.undo_stack.push(batch);
        self.persist_history();
        self.log.push(format!("Redo: re-applied {redone} item(s)."));
        self.notice = Some(format!("Redone {redone} item(s)."));
    }

    /// Reads the 3 shared text boxes for the currently selected action step.
    pub fn input_values_for_selected(&self) -> (String, String, String) {
        let Some(st) = self.steps.get(self.selected_step) else {
            return (String::new(), String::new(), String::new());
        };
        match &st.action {
            RenameAction::Replace { find, replace, .. } => (find.clone(), replace.clone(), String::new()),
            RenameAction::NewName { template, .. } => (template.clone(), String::new(), String::new()),
            RenameAction::Remove { start, count, .. } => (start.to_string(), count.to_string(), String::new()),
            RenameAction::RemovePattern { pattern, .. } => (pattern.clone(), String::new(), String::new()),
            RenameAction::Add { text, index, .. } => (text.clone(), index.to_string(), String::new()),
            RenameAction::MovePart { from, count, to, .. } => (from.to_string(), count.to_string(), to.to_string()),
            RenameAction::FromList { lines, .. } => (lines.join("\n"), String::new(), String::new()),
            RenameAction::ListReplace { pairs, .. } => (
                pairs.iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join("; "),
                String::new(),
                String::new(),
            ),
            RenameAction::Trim { chars, .. } => (chars.clone(), String::new(), String::new()),
            RenameAction::Renumber { prefix, suffix, start, .. } => (prefix.clone(), suffix.clone(), start.to_string()),
            RenameAction::Swap { separator, .. } => (separator.clone(), String::new(), String::new()),
            RenameAction::ChangeExt { new_ext } => (new_ext.clone(), String::new(), String::new()),
            RenameAction::Random { length, .. } => (length.to_string(), String::new(), String::new()),
            RenameAction::CaptureTemp { start, count, .. } => (start.to_string(), count.to_string(), String::new()),
            RenameAction::ChangeCase { .. } => (String::new(), String::new(), String::new()),
        }
    }

    /// Writes edited text box value back into the selected action step (`slot`: 0=a, 1=b, 2=c).
    pub fn apply_input_edit(&mut self, slot: usize, val: String) {
        let Some(st) = self.steps.get_mut(self.selected_step) else { return };
        match &mut st.action {
            RenameAction::Replace { find, replace, .. } => {
                if slot == 0 { *find = val; } else if slot == 1 { *replace = val; }
            }
            RenameAction::NewName { template, .. } => if slot == 0 { *template = val; },
            RenameAction::Remove { start, count, .. } => {
                if slot == 0 { if let Ok(n) = val.parse() { *start = n; } }
                else if slot == 1 { if let Ok(n) = val.parse() { *count = n; } }
            }
            RenameAction::RemovePattern { pattern, .. } => if slot == 0 { *pattern = val; },
            RenameAction::Add { text, index, .. } => {
                if slot == 0 { *text = val; }
                else if slot == 1 { if let Ok(n) = val.parse() { *index = n; } }
            }
            RenameAction::MovePart { from, count, to, .. } => {
                if let Ok(n) = val.parse() {
                    if slot == 0 { *from = n; } else if slot == 1 { *count = n; } else if slot == 2 { *to = n; }
                }
            }
            RenameAction::FromList { lines, .. } => {
                if slot == 0 { *lines = val.lines().map(|s| s.to_string()).collect(); }
            }
            RenameAction::ListReplace { pairs, .. } => {
                if slot == 0 {
                    *pairs = val
                        .split(';')
                        .filter_map(|p| {
                            let (a, b) = p.split_once('=')?;
                            Some((a.trim().to_string(), b.trim().to_string()))
                        })
                        .collect();
                }
            }
            RenameAction::Trim { chars, .. } => if slot == 0 { *chars = val; },
            RenameAction::Renumber { prefix, suffix, start, .. } => {
                if slot == 0 { *prefix = val; }
                else if slot == 1 { *suffix = val; }
                else if slot == 2 { if let Ok(n) = val.parse() { *start = n; } }
            }
            RenameAction::Swap { separator, .. } => if slot == 0 { *separator = val; },
            RenameAction::ChangeExt { new_ext } => if slot == 0 { *new_ext = val; },
            RenameAction::Random { length, .. } => {
                if slot == 0 { if let Ok(n) = val.parse::<usize>() { *length = n.clamp(1, 64); } }
            }
            RenameAction::CaptureTemp { start, count, .. } => {
                if slot == 0 { if let Ok(n) = val.parse() { *start = n; } }
                else if slot == 1 { if let Ok(n) = val.parse() { *count = n; } }
            }
            RenameAction::ChangeCase { .. } => {}
        }
    }

    pub fn preview(&self) -> (Vec<(usize, String, Option<String>, bool)>, usize, usize, usize, usize, usize) {
        let mut out = Vec::new();
        let mut targets = Vec::new();
        let mut excluded = 0usize;
        let mut changed_files = 0usize;
        let mut changed_folders = 0usize;

        let mut active_idx = 0usize;
        for (i, e) in self.entries.iter().enumerate() {
            if (e.is_dir && !self.filter_folders) || (!e.is_dir && !self.filter_files) {
                excluded += 1;
                continue;
            }
            let old_name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = e.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.base_dir.clone());
            let dir_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut ctx = TagContext {
                index: active_idx,
                size: e.size,
                is_dir: e.is_dir,
                dir_name,
                ..Default::default()
            };
            let new_name = if e.checked {
                active_idx += 1;
                apply_pipeline(&old_name, &self.steps, &mut ctx)
            } else {
                old_name.clone()
            };
            let changed = new_name != old_name;
            if changed {
                if e.is_dir { changed_folders += 1; } else { changed_files += 1; }
            }
            targets.push((dir, new_name.clone()));
            out.push((i, new_name, None, changed));
        }
        let (errs, conflicts, warnings) = check_conflicts(&targets);
        for (slot, err) in out.iter_mut().zip(errs.into_iter()) {
            slot.2 = err;
        }
        (out, conflicts, warnings, excluded, changed_files, changed_folders)
    }

    pub fn apply(&mut self) {
        let (rows, conflicts, _, _, _, _) = self.preview();
        if conflicts > 0 {
            self.notice = Some(format!("Cannot apply: {conflicts} conflict(s) detected."));
            return;
        }
        let mut ops: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
        for (idx, new_name, _, changed) in rows {
            if !changed {
                continue;
            }
            let entry = &self.entries[idx];
            if let Some(parent) = entry.path.parent() {
                ops.push((entry.path.clone(), parent.join(new_name), entry.is_dir));
            }
        }
        // Bottom-up ordering so renaming parent folders never breaks child paths.
        ops.sort_by_key(|(old, _, _)| std::cmp::Reverse(old.components().count()));

        let mut undo_entries = Vec::new();
        let mut ok_count = 0usize;
        for (old, new, is_dir) in ops {
            let old_lp = long_path(&old);
            let new_lp = long_path(&new);
            let res = match self.mode {
                BatchMode::Rename | BatchMode::Move => std::fs::rename(&old_lp, &new_lp),
                BatchMode::Copy => {
                    if is_dir {
                        std::fs::create_dir_all(&new_lp)
                    } else {
                        std::fs::copy(&old_lp, &new_lp).map(|_| ())
                    }
                }
            };
            match res {
                Ok(()) => {
                    ok_count += 1;
                    undo_entries.push(UndoEntry { old_path: old.clone(), new_path: new.clone(), mode: self.mode });
                    if self.mode != BatchMode::Copy {
                        if let Some(en) = self.entries.iter_mut().find(|e| e.path == old) {
                            en.path = new;
                        }
                    }
                }
                Err(e) => {
                    self.log.push(format!("ERROR {} → {}: {e}", old.display(), new.display()));
                }
            }
        }
        if !undo_entries.is_empty() {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            self.undo_stack.push(UndoBatch { timestamp: ts, label: format!("{} {ok_count} item(s)", self.mode.label()), entries: undo_entries });
            self.redo_stack.clear();
            self.persist_history();
        }
        self.log.push(format!("Applied {} mode: {ok_count} item(s) processed.", self.mode.label()));
        self.notice = Some(format!("Done: {ok_count} item(s) processed ({}).", self.mode.label()));
    }

    pub fn undo_last(&mut self) {
        let Some(batch) = self.undo_stack.pop() else {
            self.notice = Some("Nothing to undo.".into());
            return;
        };
        let mut undone = 0usize;
        for en in batch.entries.iter().rev() {
            let res = if en.mode == BatchMode::Copy {
                let p = long_path(&en.new_path);
                if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }
            } else {
                std::fs::rename(long_path(&en.new_path), long_path(&en.old_path))
            };
            if res.is_ok() {
                undone += 1;
                if en.mode != BatchMode::Copy {
                    if let Some(item) = self.entries.iter_mut().find(|e| e.path == en.new_path) {
                        item.path = en.old_path.clone();
                    }
                }
            }
        }
        self.redo_stack.push(batch);
        self.persist_history();
        self.log.push(format!("Undo: reverted {undone} item(s)."));
        self.notice = Some(format!("Undone {undone} item(s)."));
    }

    pub fn save_profile(&mut self) {
        let Some(dir) = crate::settings::app_dir() else { return };
        let prof = RenameProfile { name: "Default".into(), mode: self.mode, steps: self.steps.clone() };
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(j) = serde_json::to_string_pretty(&prof) {
            let _ = std::fs::write(dir.join("adv_rename_profile.json"), j);
            self.notice = Some("Profile saved to config\\adv_rename_profile.json.".into());
        }
    }

    pub fn load_profile(&mut self) {
        let Some(dir) = crate::settings::app_dir() else { return };
        let p = dir.join("adv_rename_profile.json");
        if let Ok(s) = std::fs::read_to_string(p) {
            if let Ok(prof) = serde_json::from_str::<RenameProfile>(&s) {
                self.mode = prof.mode;
                self.steps = prof.steps;
                self.selected_step = 0;
                self.notice = Some("Profile loaded.".into());
                return;
            }
        }
        self.notice = Some("No saved profile found yet.".into());
    }
}

pub fn render_adv_rename<V: 'static>(
    state: &AdvRenameState,
    p: &Palette,
    cx: &mut Context<V>,
    on_mut: impl Fn(&mut V, Box<dyn FnOnce(&mut AdvRenameState)>, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let (rows, conflicts, warnings, excluded, ch_files, ch_folders) = state.preview();
    let total_files = state.entries.iter().filter(|e| !e.is_dir).count();
    let total_folders = state.entries.iter().filter(|e| e.is_dir).count();

    let btn = |id: &'static str, label: String, active: bool, f: Box<dyn FnOnce(&mut AdvRenameState)>, cx: &mut Context<V>| {
        let cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
        let cb = on_mut.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if active { p.accent } else { p.divider })
            .bg(if active { p.selection } else { p.pressed })
            .text_xs()
            .text_color(p.text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(op) = cell.borrow_mut().take() {
                    cb(v, op, cx);
                }
            }))
            .child(label)
    };

    // Top bar (Rename Expert style)
    let top_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.window_bg)
        .child(btn("ar-mode", format!("Mode: {} ▾", state.mode.label()), false, Box::new(|s| s.mode = s.mode.next()), cx))
        .child(btn("ar-meta", "Meta-Vars ▾".into(), state.show_meta_picker, Box::new(|s| s.show_meta_picker = !s.show_meta_picker), cx))
        .child(div().flex_1())
        .child(btn("ar-prof-s", "★ Save Profile".into(), false, Box::new(|s| s.save_profile()), cx))
        .child(btn("ar-prof-l", "Load Profile".into(), false, Box::new(|s| s.load_profile()), cx))
        .child(btn("ar-undo", format!("↺ Undo ({})", state.undo_stack.len()), false, Box::new(|s| s.undo_last()), cx))
        .child(btn("ar-redo", format!("↻ Redo ({})", state.redo_stack.len()), false, Box::new(|s| s.redo_last()), cx))
        .child({
            let cb = on_mut.clone();
            div()
                .id("ar-apply")
                .px_3()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .bg(if conflicts == 0 { p.accent } else { rgb(0x6b7280).into() })
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| {
                    cb(v, Box::new(|s| s.apply()), cx);
                }))
                .child("▶ Apply…")
        });

    // Top-left Inspector (Preview | Filter | Log)
    let insp_tabs = h_flex()
        .gap_1()
        .pb_1p5()
        .border_b_1()
        .border_color(p.divider)
        .child(btn("ar-it-p", "Preview".into(), state.inspector_tab == InspectorTab::Preview, Box::new(|s| s.inspector_tab = InspectorTab::Preview), cx))
        .child(btn("ar-it-f", "Filter".into(), state.inspector_tab == InspectorTab::Filter, Box::new(|s| s.inspector_tab = InspectorTab::Filter), cx))
        .child(btn("ar-it-l", "Log".into(), state.inspector_tab == InspectorTab::Log, Box::new(|s| s.inspector_tab = InspectorTab::Log), cx));

    let insp_body = match state.inspector_tab {
        InspectorTab::Preview => {
            let sel = state.entries.get(state.selected_entry);
            if let Some(en) = sel {
                let is_img = rf_core::folderanalyze::media_config::is_image_file(&en.path);
                let mut col = v_flex().gap_1p5().pt_2();
                if is_img {
                    col = col.child(img(en.path.clone()).w_full().h(px(120.)).object_fit(ObjectFit::Contain).rounded(theme::RADIUS_SM).bg(p.pressed));
                }
                col.child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(en.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("Type: {}", if en.is_dir { "Folder" } else { "File" })))
                    .child(div().text_xs().text_color(p.text_secondary).child(format!("Size: {}", format::size(en.size))))
                    .into_any_element()
            } else {
                div().pt_2().text_xs().text_color(p.text_tertiary).child("No item selected.").into_any_element()
            }
        }
        InspectorTab::Filter => v_flex()
            .gap_1p5()
            .pt_2()
            .child(btn("ar-flt-f", format!("[{}] Files", if state.filter_files { "✓" } else { " " }), state.filter_files, Box::new(|s| s.filter_files = !s.filter_files), cx))
            .child(btn("ar-flt-d", format!("[{}] Folders", if state.filter_folders { "✓" } else { " " }), state.filter_folders, Box::new(|s| s.filter_folders = !s.filter_folders), cx))
            .into_any_element(),
        InspectorTab::Log => v_flex()
            .gap_0p5()
            .pt_2()
            .children(state.log.iter().rev().take(12).map(|l| div().text_xs().text_color(p.text_secondary).child(l.clone())))
            .into_any_element(),
    };

    let top_left = v_flex()
        .w(px(250.))
        .flex_shrink_0()
        .h_full()
        .p_2()
        .border_r_1()
        .border_color(p.divider)
        .child(insp_tabs)
        .child(insp_body);

    // Top-right Live Preview Table
    let table_hdr = h_flex()
        .flex_shrink_0()
        .px_2()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_secondary)
        .child(div().w(px(22.)))
        .child(div().flex_1().child("Current name"))
        .child(div().flex_1().child("New name"))
        .child(div().w(px(170.)).child("Current path"));

    let mut table_rows = v_flex()
        .id("ar-preview-rows")
        .track_scroll(&state.table_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll();

    for (pos, (entry_idx, new_name, err, changed)) in rows.into_iter().enumerate() {
        let en = &state.entries[entry_idx];
        let old_name = en.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let cur_dir = en.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let is_sel = entry_idx == state.selected_entry;
        let cb_sel = on_mut.clone();
        let cb_chk = on_mut.clone();
        table_rows = table_rows.child(
            h_flex()
                .id(("ar-row", pos))
                .px_2()
                .py_0p5()
                .gap_2()
                .border_b_1()
                .border_color(p.divider)
                .bg(if is_sel { p.selection } else { rgba(0x00000000).into() })
                .text_xs()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| {
                    cb_sel(v, Box::new(move |s| s.selected_entry = entry_idx), cx);
                }))
                .child(
                    div()
                        .id(("ar-chk", pos))
                        .w(px(22.))
                        .cursor_pointer()
                        .text_color(if en.checked { p.accent } else { p.text_tertiary })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cb_chk(v, Box::new(move |s| {
                                if let Some(it) = s.entries.get_mut(entry_idx) {
                                    it.checked = !it.checked;
                                }
                            }), cx);
                        }))
                        .child(if en.checked { "☑" } else { "☐" }),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(old_name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_color(if err.is_some() { rgb(0xd64e48) } else if changed { rgb(0x3eb258) } else { p.text_secondary.into() })
                        .child(if let Some(e) = err { format!("{new_name}  ({e})") } else { new_name }),
                )
                .child(div().w(px(170.)).flex_shrink_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text_tertiary).child(cur_dir)),
        );
    }

    let top_right = v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(
            h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(p.divider)
                .child(div().text_xs().text_color(p.text_secondary).child(format!("Changed: {ch_files}/{total_files} files and {ch_folders}/{total_folders} folders")))
                .child(div().flex_1())
                .when_some(state.notice.clone(), |d, n| d.child(div().text_xs().text_color(p.accent).child(n))),
        )
        .child(table_hdr)
        .child(
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(table_rows).child(
                Scrollbar::vertical(&state.table_scroll)
                    .id("ar-preview-scroll")
                    .mode(ScrollbarMode::Always),
            ),
        );

    // Bottom-left Actions list
    let mut act_list = v_flex().id("ar-act-list").gap_1().flex_1().min_h_0().overflow_y_scroll();
    for (i, st) in state.steps.iter().enumerate() {
        let on = i == state.selected_step;
        let cb_s = on_mut.clone();
        let cb_t = on_mut.clone();
        act_list = act_list.child(
            h_flex()
                .id(("ar-st", i))
                .px_2()
                .py_1()
                .gap_1p5()
                .rounded(theme::RADIUS_SM)
                .bg(if on { p.selection } else { rgba(0x00000000).into() })
                .text_xs()
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| cb_s(v, Box::new(move |s| s.selected_step = i), cx)))
                .child(
                    div()
                        .id(("ar-st-chk", i))
                        .text_color(if st.enabled { p.accent } else { p.text_tertiary })
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cb_t(v, Box::new(move |s| {
                                if let Some(it) = s.steps.get_mut(i) {
                                    it.enabled = !it.enabled;
                                }
                            }), cx);
                        }))
                        .child(if st.enabled { "☑" } else { "☐" }),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(format!("{}. {}", i + 1, st.action.kind_name()))),
        );
    }

    let bot_left = v_flex()
        .w(px(270.))
        .flex_shrink_0()
        .h_full()
        .p_2()
        .gap_1p5()
        .border_r_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .flex_wrap()
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Actions:"))
                .child(div().flex_1())
                .child(btn("ar-add-toggle", "+ Add Action ▾".into(), state.show_add_menu, Box::new(|s| s.show_add_menu = !s.show_add_menu), cx))
                .child(btn("ar-st-up", "↑".into(), false, Box::new(|s| {
                    if s.selected_step > 0 && s.selected_step < s.steps.len() {
                        s.steps.swap(s.selected_step, s.selected_step - 1);
                        s.selected_step -= 1;
                    }
                }), cx))
                .child(btn("ar-st-dn", "↓".into(), false, Box::new(|s| {
                    if s.selected_step + 1 < s.steps.len() {
                        s.steps.swap(s.selected_step, s.selected_step + 1);
                        s.selected_step += 1;
                    }
                }), cx))
                .child(btn("ar-del-st", "×".into(), false, Box::new(|s| {
                    if !s.steps.is_empty() && s.selected_step < s.steps.len() {
                        s.steps.remove(s.selected_step);
                        s.selected_step = s.selected_step.saturating_sub(1);
                    }
                }), cx)),
        )
        .when(state.show_add_menu, |d| {
            let kinds: [(&'static str, &'static str); 15] = [
                ("NewName", "New Name (Tags)"),
                ("ChangeCase", "New Case"),
                ("Remove", "Remove / Crop"),
                ("RemovePattern", "Remove Pattern"),
                ("Replace", "Replace / Regex"),
                ("Add", "Add / Insert"),
                ("MovePart", "Move Part"),
                ("FromList", "From List"),
                ("ListReplace", "List Replace"),
                ("Trim", "Trim"),
                ("Renumber", "Renumber"),
                ("Swap", "Swap"),
                ("ChangeExt", "Change Extension"),
                ("Random", "Random"),
                ("CaptureTemp", "Capture <Temp>"),
            ];
            let mut grid = h_flex().gap_1().flex_wrap().p_1p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed);
            for (i, (key, label)) in kinds.into_iter().enumerate() {
                let cb = on_mut.clone();
                grid = grid.child(
                    div()
                        .id(("ar-ak", i))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.window_bg)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cb(v, Box::new(move |s| {
                                s.steps.push(ActionStep { enabled: true, action: RenameAction::default_of(key) });
                                s.selected_step = s.steps.len().saturating_sub(1);
                                s.show_add_menu = false;
                            }), cx);
                        }))
                        .child(label),
                );
            }
            d.child(grid)
        })
        .child(act_list);

    // Bottom-right Action Settings (What to replace? | What to replace with?)
    let cur_step = state.steps.get(state.selected_step);
    let sel_idx = state.selected_step;
    let bot_right = if let Some(st) = cur_step {
        let right_controls: AnyElement = match &st.action {
            RenameAction::Renumber { prefix, suffix, num_type, start, step, pad, sep_folders, sep_filetypes, .. } => v_flex()
                .gap_1p5()
                .child(div().text_xs().text_color(p.text_secondary).child(format!("Prefix: '{prefix}'  ·  Type: {}  ·  Suffix: '{suffix}'", num_type.label())))
                .child(div().text_xs().text_color(p.text_secondary).child(format!("Initial value: {:0width$}  ·  Step: {step}", start, width = (*pad).max(1))))
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .child(btn("ar-nt", format!("Type: {}", num_type.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { num_type, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *num_type = num_type.next();
                            }
                        }), cx))
                        .child(btn("ar-p-up", "Start +1".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { start, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *start += 1;
                            }
                        }), cx))
                        .child(btn("ar-sf", format!("[{}] Folders", if *sep_folders { "✓" } else { " " }), *sep_folders, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { sep_folders, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *sep_folders = !*sep_folders;
                            }
                        }), cx))
                        .child(btn("ar-st", format!("[{}] File types", if *sep_filetypes { "✓" } else { " " }), *sep_filetypes, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { sep_filetypes, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *sep_filetypes = !*sep_filetypes;
                            }
                        }), cx)),
                )
                .into_any_element(),
            RenameAction::ChangeCase { mode, target } => v_flex()
                .gap_1p5()
                .child(div().text_xs().text_color(p.text_secondary).child(format!("Case: {}  ·  Target: {}", mode.label(), target.label())))
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .children(rf_core::folderanalyze::adv_rename::CaseMode::ALL.into_iter().enumerate().map(|(ci, cm)| {
                            let on = *mode == cm;
                            let id = match ci { 0 => "ar-cm0", 1 => "ar-cm1", 2 => "ar-cm2", 3 => "ar-cm3", 4 => "ar-cm4", _ => "ar-cm5" };
                            btn(id, cm.label().into(), on, Box::new(move |s| {
                                if let Some(ActionStep { action: RenameAction::ChangeCase { mode, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                    *mode = cm;
                                }
                            }), cx)
                        })),
                )
                .into_any_element(),
            RenameAction::Replace { case_sensitive, regex, all, target, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Search for:")).child(div().flex_1().child(Input::new(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Replace by:")).child(div().flex_1().child(Input::new(&b)))))
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .child(btn("ar-rep-all", format!("[{}] Replace all occurrences", if *all { "✓" } else { " " }), *all, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { all, .. }, .. }) = s.steps.get_mut(sel_idx) { *all = !*all; }
                        }), cx))
                        .child(btn("ar-rep-cs", format!("[{}] Case sensitive", if *case_sensitive { "✓" } else { " " }), *case_sensitive, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { case_sensitive, .. }, .. }) = s.steps.get_mut(sel_idx) { *case_sensitive = !*case_sensitive; }
                        }), cx))
                        .child(btn("ar-rep-re", format!("[{}] Use regex", if *regex { "✓" } else { " " }), *regex, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { regex, .. }, .. }) = s.steps.get_mut(sel_idx) { *regex = !*regex; }
                        }), cx))
                        .child(btn("ar-rep-tgt", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .into_any_element(),
            other => {
                let (la, lb, lc) = match other {
                    RenameAction::NewName { .. } => (Some("Template:"), None, None),
                    RenameAction::Remove { .. } => (Some("Start index:"), Some("Delete count:"), None),
                    RenameAction::RemovePattern { .. } => (Some("Pattern:"), None, None),
                    RenameAction::Add { .. } => (Some("Insert text:"), Some("At index:"), None),
                    RenameAction::MovePart { .. } => (Some("From index:"), Some("Count:"), Some("To index:")),
                    RenameAction::FromList { .. } => (Some("Names list:"), None, None),
                    RenameAction::ListReplace { .. } => (Some("old=new; ...:"), None, None),
                    RenameAction::Trim { .. } => (Some("Trim chars:"), None, None),
                    RenameAction::Swap { .. } => (Some("Separator:"), None, None),
                    RenameAction::ChangeExt { .. } => (Some("New ext:"), None, None),
                    RenameAction::Random { .. } => (Some("Length:"), None, None),
                    RenameAction::CaptureTemp { .. } => (Some("Start index:"), Some("Length:"), None),
                    _ => (None, None, None),
                };
                v_flex()
                    .gap_1p5()
                    .when_some(la.zip(state.input_a.clone()), |d, (lbl, inp)| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child(lbl)).child(div().flex_1().child(Input::new(&inp)))))
                    .when_some(lb.zip(state.input_b.clone()), |d, (lbl, inp)| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child(lbl)).child(div().flex_1().child(Input::new(&inp)))))
                    .when_some(lc.zip(state.input_c.clone()), |d, (lbl, inp)| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child(lbl)).child(div().flex_1().child(Input::new(&inp)))))
                    .child(div().text_xs().text_color(p.text_tertiary).child(other.summary()))
                    .into_any_element()
            }
        };

        h_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_2()
            .gap_3()
            .child(
                v_flex()
                    .w(px(240.))
                    .flex_shrink_0()
                    .gap_1p5()
                    .p_2()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("What to replace?"))
                    .child(div().text_xs().text_color(p.accent).child(st.action.kind_name()))
                    .child(div().text_xs().text_color(p.text_secondary).child(st.action.summary())),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .p_2()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("What to replace with?"))
                    .child(right_controls),
            )
    } else {
        h_flex().flex_1().p_4().child(div().text_xs().text_color(p.text_tertiary).child("Add an action on the left to configure it."))
    };

    // Optional Meta-Variables Helper Picker bar (Rename Master v4.05 feature)
    let meta_bar = state.show_meta_picker.then(|| {
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1p5()
            .gap_1p5()
            .flex_wrap()
            .border_t_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .children(META_VARS.into_iter().map(|(tok, _cat, _desc)| {
                div()
                    .px_2()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .text_xs()
                    .font_family("Consolas")
                    .text_color(p.text)
                    .child(tok)
            }))
    });

    // Bottom Status Bar (Rename Expert style)
    let status_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_3()
        .border_t_1()
        .border_color(p.divider)
        .bg(p.window_bg)
        .text_xs()
        .child(div().flex_1())
        .child(div().text_color(if warnings > 0 { rgb(0xf97316) } else { p.text_tertiary.into() }).child(format!("⚠ Warnings: {warnings}")))
        .child(div().text_color(if conflicts > 0 { rgb(0xd64e48) } else { p.text_tertiary.into() }).child(format!("! Conflicts: {conflicts}")))
        .child(div().text_color(p.text_tertiary).child(format!("⏚ Excluded: {excluded}")));

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(top_bar)
        .child(h_flex().flex_1().min_h_0().w_full().border_b_1().border_color(p.divider).child(top_left).child(top_right))
        .child(h_flex().h(px(210.)).flex_shrink_0().w_full().child(bot_left).child(bot_right))
        .when_some(meta_bar, |d, mb| d.child(mb))
        .child(status_bar)
        .into_any_element()
}
