//! Advanced Bulk Rename tab UI modeled after Rename Expert's 4-quadrant layout,
//! powered by `rf_core::folderanalyze::adv_rename`.

use std::path::PathBuf;
use std::sync::Mutex;

use rf_ui::input::{Input, InputState};
use rf_ui::scrollbar::{Scrollbar, ScrollbarMode};
use rf_ui::{h_flex, v_flex};
use rf_ui::FluentBuilder as _;
use gpui::*;
use rf_core::folderanalyze::adv_rename::{
    ActionStep, BatchMode, DeleteMode, META_VARS, MatchPos, RandomMethod, RenameAction, RenameProfile, TagContext, UndoBatch, UndoEntry, apply_pipeline, check_conflicts, long_path,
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
    pub modified_epoch: Option<i64>,
    pub created_epoch: Option<i64>,
    pub id3: Option<(String, String, String, String, String)>,
    pub exif: Option<(String, String)>,
    pub epub: Option<(String, String, String)>,
    pub checked: bool,
}

fn sys_time_epoch(t: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    let st = t.ok()?;
    match st.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => Some(d.as_secs() as i64),
        Err(e) => Some(-(e.duration().as_secs() as i64)),
    }
}

fn entry_from_path(p: PathBuf) -> RenameEntry {
    let meta = std::fs::metadata(&p).ok();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let id3 = if !is_dir && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")) {
        rf_core::folderanalyze::adv_rename::read_id3v1_tags(&p)
    } else {
        None
    };
    let exif = if !is_dir && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")) {
        rf_core::folderanalyze::adv_rename::read_jpeg_exif_tags(&p)
    } else {
        None
    };
    let epub = if !is_dir && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub")) {
        read_epub_opf_tags(&p)
    } else {
        None
    };
    RenameEntry {
        is_dir,
        size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        modified_epoch: meta.as_ref().and_then(|m| sys_time_epoch(m.modified())),
        created_epoch: meta.as_ref().and_then(|m| sys_time_epoch(m.created())),
        id3,
        exif,
        epub,
        checked: true,
        path: p,
    }
}

fn read_epub_opf_tags(path: &std::path::Path) -> Option<(String, String, String)> {
    let items = rf_archive::list(path).ok()?;
    let opf_name = items
        .into_iter()
        .find(|e| e.path.to_ascii_lowercase().ends_with(".opf"))?
        .path;
    let tmp = std::env::temp_dir().join(format!(
        "rf_epub_opf_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    let opts = rf_archive::Options {
        only: vec![opf_name.clone()],
        max_bytes: Some(2 * 1024 * 1024),
        ..Default::default()
    };
    let mut parsed = None;
    if rf_archive::extract_with(path, &tmp, &opts, &mut |_| {}, &|| false).is_ok() {
        let extracted = tmp.join(opf_name.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Ok(xml) = std::fs::read_to_string(&extracted) {
            parsed = rf_core::folderanalyze::adv_rename::parse_opf_metadata(&xml);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    parsed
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
    pub bottom_h: f32,
    pub left_w: f32,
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
            staged.into_iter().map(entry_from_path).collect()
        } else {
            let mut out = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&base_dir) {
                for e in rd.flatten().take(500) {
                    out.push(entry_from_path(e.path()));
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
            bottom_h: 240.0,
            left_w: 310.0,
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
            RenameAction::Remove { start, count, anchor, .. } => (start.to_string(), count.to_string(), anchor.clone()),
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
            RenameAction::Random { length, prefix, suffix, .. } => (length.to_string(), prefix.clone(), suffix.clone()),
            RenameAction::CaptureTemp { start, count, .. } => (start.to_string(), count.to_string(), String::new()),
            RenameAction::DateTime { mask, offset_secs, .. } => (mask.clone(), offset_secs.to_string(), String::new()),
            RenameAction::Mp3Tag { mask, .. } => (mask.clone(), String::new(), String::new()),
            RenameAction::ExifInfo { mask, offset_secs, .. } => (mask.clone(), offset_secs.to_string(), String::new()),
            RenameAction::EpubInfo { mask, .. } => (mask.clone(), String::new(), String::new()),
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
            RenameAction::Remove { start, count, anchor, .. } => {
                if slot == 0 { if let Ok(n) = val.parse() { *start = n; } }
                else if slot == 1 { if let Ok(n) = val.parse() { *count = n; } }
                else if slot == 2 { *anchor = val; }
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
            RenameAction::Random { length, prefix, suffix, .. } => {
                if slot == 0 { if let Ok(n) = val.parse::<usize>() { *length = n.clamp(1, 64); } }
                else if slot == 1 { *prefix = val; }
                else if slot == 2 { *suffix = val; }
            }
            RenameAction::CaptureTemp { start, count, .. } => {
                if slot == 0 { if let Ok(n) = val.parse() { *start = n; } }
                else if slot == 1 { if let Ok(n) = val.parse() { *count = n; } }
            }
            RenameAction::DateTime { mask, offset_secs, .. } => {
                if slot == 0 { *mask = val; } else if slot == 1 { if let Ok(n) = val.parse() { *offset_secs = n; } }
            }
            RenameAction::Mp3Tag { mask, .. } => if slot == 0 { *mask = val; },
            RenameAction::ExifInfo { mask, offset_secs, .. } => {
                if slot == 0 { *mask = val; } else if slot == 1 { if let Ok(n) = val.parse() { *offset_secs = n; } }
            }
            RenameAction::EpubInfo { mask, .. } => if slot == 0 { *mask = val; },
            RenameAction::ChangeCase { .. } => {}
        }
    }

    pub fn preview(&self) -> (Vec<(usize, String, Option<String>, bool)>, usize, usize, usize, usize, usize) {
        let mut out = Vec::new();
        let mut targets = Vec::new();
        let mut excluded = 0usize;
        let mut changed_files = 0usize;
        let mut changed_folders = 0usize;

        let sep_folders = self.steps.iter().any(|st| st.enabled && matches!(st.action, RenameAction::Renumber { sep_folders: true, .. }));
        let sep_filetypes = self.steps.iter().any(|st| st.enabled && matches!(st.action, RenameAction::Renumber { sep_filetypes: true, .. }));
        let mut active_idx = 0usize;
        let mut dir_counts: std::collections::HashMap<PathBuf, usize> = std::collections::HashMap::new();
        let mut ext_counts: std::collections::HashMap<(PathBuf, String), usize> = std::collections::HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            if (e.is_dir && !self.filter_folders) || (!e.is_dir && !self.filter_files) {
                excluded += 1;
                continue;
            }
            let old_name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = e.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.base_dir.clone());
            let dir_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let ext_key = e.path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let item_idx = if e.checked {
                let idx = if sep_filetypes {
                    let c = ext_counts.entry((dir.clone(), ext_key)).or_insert(0);
                    let v = *c;
                    *c += 1;
                    v
                } else if sep_folders {
                    let c = dir_counts.entry(dir.clone()).or_insert(0);
                    let v = *c;
                    *c += 1;
                    v
                } else {
                    let v = active_idx;
                    active_idx += 1;
                    v
                };
                idx
            } else {
                active_idx
            };
            let (id3_title, id3_artist, id3_album, id3_year, id3_track) = e.id3.clone().unwrap_or_default();
            let (exif_datetime, exif_model) = e.exif.clone().unwrap_or_default();
            let (epub_title, epub_author, epub_year) = e.epub.clone().unwrap_or_default();
            let mut ctx = TagContext {
                index: item_idx,
                size: e.size,
                is_dir: e.is_dir,
                dir_name,
                modified_epoch: e.modified_epoch,
                created_epoch: e.created_epoch,
                id3_title,
                id3_artist,
                id3_album,
                id3_year,
                id3_track,
                exif_datetime,
                exif_model,
                epub_title,
                epub_author,
                epub_year,
                ..Default::default()
            };
            let new_name = if e.checked {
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

    pub fn export_preview_csv(&mut self) {
        let (rows, _, _, _, _, _) = self.preview();
        let mut csv = String::from("OldName,NewName,Status,Folder\n");
        let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        for (idx, new_name, err, changed) in rows {
            let en = &self.entries[idx];
            let old = en.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = en.path.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let status = if let Some(e) = err { e } else if changed { "Changed".into() } else { "Same".into() };
            csv.push_str(&format!("{},{},{},{}\n", esc(&old), esc(&new_name), esc(&status), esc(&dir)));
        }
        let out = self.base_dir.join("adv_rename_preview.csv");
        match std::fs::write(&out, csv) {
            Ok(()) => self.notice = Some(format!("Exported preview to {}", out.display())),
            Err(e) => self.notice = Some(format!("Export failed: {e}")),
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
        .child({
            let cb_af = on_mut.clone();
            div()
                .id("ar-add-files")
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let cb = cb_af.clone();
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: true,
                        prompt: Some("Add files to Advanced Bulk Rename".into()),
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            let _ = this.update(cx, |v, cx| {
                                cb(v, Box::new(move |s| {
                                    for p in paths {
                                        if !s.entries.iter().any(|e| e.path == p) {
                                            s.entries.push(entry_from_path(p));
                                        }
                                    }
                                }), cx);
                            });
                        }
                    })
                    .detach();
                }))
                .child("+ Files…")
        })
        .child({
            let cb_ad = on_mut.clone();
            div()
                .id("ar-add-dir")
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let cb = cb_ad.clone();
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: true,
                        prompt: Some("Add folder(s) to Advanced Bulk Rename".into()),
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            let _ = this.update(cx, |v, cx| {
                                cb(v, Box::new(move |s| {
                                    for dir in paths {
                                        if let Ok(rd) = std::fs::read_dir(&dir) {
                                            for ent in rd.flatten().take(500) {
                                                let ep = ent.path();
                                                if !s.entries.iter().any(|e| e.path == ep) {
                                                    s.entries.push(entry_from_path(ep));
                                                }
                                            }
                                        }
                                    }
                                }), cx);
                            });
                        }
                    })
                    .detach();
                }))
                .child("+ Folder…")
        })
        .child(btn("ar-chk-all", "All".into(), false, Box::new(|s| { for e in &mut s.entries { e.checked = true; } }), cx))
        .child(btn("ar-chk-none", "None".into(), false, Box::new(|s| { for e in &mut s.entries { e.checked = false; } }), cx))
        .child(btn("ar-clr-unchk", "Clear Unchecked".into(), false, Box::new(|s| { s.entries.retain(|e| e.checked); }), cx))
        .child(div().flex_1())
        .child(btn("ar-prof-s", "★ Save Profile".into(), false, Box::new(|s| s.save_profile()), cx))
        .child(btn("ar-prof-l", "Load Profile".into(), false, Box::new(|s| s.load_profile()), cx))
        .child(btn("ar-exp-csv", "Export CSV".into(), false, Box::new(|s| s.export_preview_csv()), cx))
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
                rf_ui::scrollbar::Scrollbar::vertical("ar-preview-scroll", &state.table_scroll, ScrollbarMode::Always),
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
        .w(px(state.left_w))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .p_2()
        .gap_1p5()
        .border_r_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .flex_shrink_0()
                .gap_1()
                .items_center()
                .flex_wrap()
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Actions:"))
                .child(div().flex_1())
                .child(btn("ar-bh-dn", "−".into(), false, Box::new(|s| s.bottom_h = (s.bottom_h - 40.0).clamp(180.0, 500.0)), cx))
                .child(btn("ar-bh-up", "+".into(), false, Box::new(|s| s.bottom_h = (s.bottom_h + 40.0).clamp(180.0, 500.0)), cx))
                .child(btn("ar-lw-tg", "↔".into(), state.left_w > 340.0, Box::new(|s| s.left_w = if s.left_w > 340.0 { 310.0 } else { 420.0 }), cx))
                .child({
                    let weak = cx.entity().downgrade();
                    let cb = on_mut.clone();
                    div()
                        .id("ar-add-toggle")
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
                        .on_click(cx.listener(move |_, _, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use rf_ui::IconName as L;
                            let mk = |label: &'static str, key: &'static str, icon: L| {
                                let w = weak.clone();
                                let cb_i = cb.clone();
                                Item::action(label, MenuIcon::Lucide(icon), move |_, cx| {
                                    let cb_inner = cb_i.clone();
                                    let _ = w.update(cx, |v, cx| {
                                        cb_inner(v, Box::new(move |s| {
                                            s.steps.push(ActionStep { enabled: true, action: RenameAction::default_of(key) });
                                            s.selected_step = s.steps.len().saturating_sub(1);
                                            s.inputs_synced_step = None;
                                            s.show_add_menu = false;
                                        }), cx);
                                    });
                                })
                            };
                            let items = vec![
                                mk("New Name (Tags)", "NewName", L::PencilLine),
                                mk("New Case", "ChangeCase", L::WandSparkles),
                                mk("From List", "FromList", L::FileText),
                                mk("Change Extension", "ChangeExt", L::Copy),
                                Item::Separator,
                                mk("Replace / Regex", "Replace", L::GitCompareArrows),
                                mk("List Replace", "ListReplace", L::HardDrive),
                                mk("Add / Insert", "Add", L::FolderPlus),
                                mk("Move Part", "MovePart", L::Activity),
                                mk("Swap", "Swap", L::GitCompareArrows),
                                Item::Separator,
                                mk("Remove / Crop", "Remove", L::Scissors),
                                mk("Remove Pattern", "RemovePattern", L::Trash),
                                mk("Trim", "Trim", L::Folder),
                                Item::Separator,
                                mk("Renumber", "Renumber", L::Hash),
                                mk("Random", "Random", L::ShieldAlert),
                                mk("Capture <Temp>", "CaptureTemp", L::ClipboardCopy),
                                Item::Separator,
                                mk("Use Date & Time", "DateTime", L::CalendarClock),
                                mk("Use MP3 / ID3 Tag", "Mp3Tag", L::Clock),
                                mk("Use EXIF Info", "ExifInfo", L::Activity),
                                mk("Use EPUB Info", "EpubInfo", L::FileText),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child("+ Add Action ▾")
                })
                .child(btn("ar-st-up", "↑".into(), false, Box::new(|s| {
                    if s.selected_step > 0 && s.selected_step < s.steps.len() {
                        s.steps.swap(s.selected_step, s.selected_step - 1);
                        s.selected_step -= 1;
                        s.inputs_synced_step = None;
                    }
                }), cx))
                .child(btn("ar-st-dn", "↓".into(), false, Box::new(|s| {
                    if s.selected_step + 1 < s.steps.len() {
                        s.steps.swap(s.selected_step, s.selected_step + 1);
                        s.selected_step += 1;
                        s.inputs_synced_step = None;
                    }
                }), cx))
                .child(btn("ar-dup-st", "⧉".into(), false, Box::new(|s| {
                    if let Some(cur) = s.steps.get(s.selected_step).cloned() {
                        s.steps.insert(s.selected_step + 1, cur);
                        s.selected_step += 1;
                        s.inputs_synced_step = None;
                    }
                }), cx))
                .child(btn("ar-del-st", "×".into(), false, Box::new(|s| {
                    if !s.steps.is_empty() && s.selected_step < s.steps.len() {
                        s.steps.remove(s.selected_step);
                        s.selected_step = s.selected_step.saturating_sub(1);
                        s.inputs_synced_step = None;
                    }
                }), cx)),
        )
        .child(act_list);

    // Bottom-right Action Settings (What to replace? | What to replace with?)
    let cur_step = state.steps.get(state.selected_step);
    let sel_idx = state.selected_step;
    let bot_right = if let Some(st) = cur_step {
        let right_controls: AnyElement = match &st.action {
            RenameAction::Renumber { num_type, step, pad, sep_folders, sep_filetypes, replace_whole, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(80.)).text_xs().text_color(p.text_secondary).child("Prefix:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(80.)).text_xs().text_color(p.text_secondary).child("Suffix:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .when_some(state.input_c.clone(), |d, c| d.child(h_flex().gap_2().items_center().child(div().w(px(80.)).text_xs().text_color(p.text_secondary).child("Initial val:")).child(div().w(px(100.)).child(crate::text_menu::input(&c)))))
                .child(
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
                        .items_center()
                        .child(btn("ar-nt", format!("Type: {}", num_type.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { num_type, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *num_type = num_type.next();
                            }
                        }), cx))
                        .child(btn("ar-st-dn", "Step −".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { step, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *step = (*step - 1).max(1);
                            }
                        }), cx))
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("Step: {step}")))
                        .child(btn("ar-st-up2", "Step +".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { step, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *step += 1;
                            }
                        }), cx))
                        .child(btn("ar-pd-dn", "Pad −".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { pad, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *pad = pad.saturating_sub(1);
                            }
                        }), cx))
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("Pad: {pad}")))
                        .child(btn("ar-pd-up", "Pad +".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { pad, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *pad = (*pad + 1).min(10);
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
                        }), cx))
                        .child(btn("ar-rw", format!("[{}] Replace whole name", if *replace_whole { "✓" } else { " " }), *replace_whole, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Renumber { replace_whole, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *replace_whole = !*replace_whole;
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
                .child(
                    h_flex().gap_1p5().items_center().child(
                        btn("ar-cc-tgt", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ChangeCase { target, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *target = target.next();
                            }
                        }), cx),
                    ),
                )
                .into_any_element(),
            RenameAction::Replace { case_sensitive, regex, all, target, wildcards, position, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Search for:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Replace by:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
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
                        .child(btn("ar-rep-wc", format!("[{}] Wildcards (*,?)", if *wildcards { "✓" } else { " " }), *wildcards, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { wildcards, regex, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *wildcards = !*wildcards;
                                if *wildcards { *regex = false; }
                            }
                        }), cx))
                        .child(btn("ar-rep-re", format!("[{}] Use regex", if *regex { "✓" } else { " " }), *regex, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { regex, wildcards, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *regex = !*regex;
                                if *regex { *wildcards = false; }
                            }
                        }), cx))
                        .child(btn("ar-rep-tgt", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx))
                        .child(btn("ar-rep-pos", format!("Match: {}", position.label()), *position != MatchPos::Anywhere, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Replace { position, .. }, .. }) = s.steps.get_mut(sel_idx) { *position = position.next(); }
                        }), cx)),
                )
                .into_any_element(),
            RenameAction::NewName { keep_ext, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Template:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(btn("ar-nn-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                    if let Some(ActionStep { action: RenameAction::NewName { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                }), cx))
                .child(div().text_xs().text_color(p.text_tertiary).child("Notes: <Name>, <Ext>, <Inc Nr:1>, <DirName>, <Temp>, <Env:VAR>"))
                .into_any_element(),
            RenameAction::Remove { backwards, crop, target, mode, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child(if *mode == DeleteMode::FromPosition { "Position:" } else { "Offset:" })).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Count:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .when(*mode != DeleteMode::FromPosition, |d| {
                    d.when_some(state.input_c.clone(), |d2, c| d2.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("String:")).child(div().flex_1().child(crate::text_menu::input(&c)))))
                })
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-rm-md", format!("Mode: {}", mode.label()), *mode != DeleteMode::FromPosition, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Remove { mode, .. }, .. }) = s.steps.get_mut(sel_idx) { *mode = mode.next(); }
                        }), cx))
                        .when(*mode == DeleteMode::FromPosition, |d| {
                            d.child(btn("ar-rm-bk", format!("[{}] From end", if *backwards { "✓" } else { " " }), *backwards, Box::new(move |s| {
                                if let Some(ActionStep { action: RenameAction::Remove { backwards, .. }, .. }) = s.steps.get_mut(sel_idx) { *backwards = !*backwards; }
                            }), cx))
                        })
                        .child(btn("ar-rm-cr", format!("[{}] Crop (keep slice)", if *crop { "✓" } else { " " }), *crop, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Remove { crop, .. }, .. }) = s.steps.get_mut(sel_idx) { *crop = !*crop; }
                        }), cx))
                        .child(btn("ar-rm-tg", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Remove { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .into_any_element(),
            RenameAction::RemovePattern { case_sensitive, all, target, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Pattern:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-rp-cs", format!("[{}] Case sensitive", if *case_sensitive { "✓" } else { " " }), *case_sensitive, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::RemovePattern { case_sensitive, .. }, .. }) = s.steps.get_mut(sel_idx) { *case_sensitive = !*case_sensitive; }
                        }), cx))
                        .child(btn("ar-rp-al", format!("[{}] Remove all", if *all { "✓" } else { " " }), *all, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::RemovePattern { all, .. }, .. }) = s.steps.get_mut(sel_idx) { *all = !*all; }
                        }), cx))
                        .child(btn("ar-rp-tg", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::RemovePattern { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Supports wildcards: * (any text), ? (single char)"))
                .into_any_element(),
            RenameAction::Add { backwards, target, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Insert text:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("At position:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-ad-bk", format!("[{}] From end", if *backwards { "✓" } else { " " }), *backwards, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Add { backwards, .. }, .. }) = s.steps.get_mut(sel_idx) { *backwards = !*backwards; }
                        }), cx))
                        .child(btn("ar-ad-tg", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Add { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Notes: %name%, %ext%, %folder1%, <Temp>"))
                .into_any_element(),
            RenameAction::MovePart { backwards, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("From pos:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Count:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .when_some(state.input_c.clone(), |d, c| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("To pos:")).child(div().flex_1().child(crate::text_menu::input(&c)))))
                .child(btn("ar-mv-bk", format!("[{}] From end", if *backwards { "✓" } else { " " }), *backwards, Box::new(move |s| {
                    if let Some(ActionStep { action: RenameAction::MovePart { backwards, .. }, .. }) = s.steps.get_mut(sel_idx) { *backwards = !*backwards; }
                }), cx))
                .into_any_element(),
            RenameAction::FromList { keep_ext, lines } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Names list:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(
                    h_flex().gap_1p5().flex_wrap().items_center()
                        .child(btn("ar-fl-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::FromList { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                        }), cx))
                        .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} line(s)", lines.len()))),
                )
                .into_any_element(),
            RenameAction::ListReplace { case_sensitive, target, pairs, repair_utf8 } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("old=new; ...:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when(!pairs.is_empty(), |d| {
                    let mut tbl = v_flex().id("ar-lr-tbl").rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.window_bg).max_h(px(92.)).overflow_hidden().overflow_y_scroll();
                    tbl = tbl.child(
                        h_flex().px_2().py_0p5().gap_2().border_b_1().border_color(p.divider).bg(p.pressed).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary)
                            .child(div().flex_1().child("Search for:"))
                            .child(div().flex_1().child("Replace by:")),
                    );
                    for (old, new) in pairs.iter().take(20) {
                        tbl = tbl.child(
                            h_flex().px_2().py_0p5().gap_2().border_b_1().border_color(p.divider).text_xs().text_color(p.text)
                                .child(div().flex_1().overflow_hidden().text_ellipsis().whitespace_nowrap().child(if old == " " { "␣ (space)".to_string() } else { old.clone() }))
                                .child(div().flex_1().overflow_hidden().text_ellipsis().whitespace_nowrap().child(new.clone())),
                        );
                    }
                    d.child(tbl)
                })
                .child(
                    h_flex().gap_1p5().flex_wrap().items_center()
                        .child(btn("ar-lr-clr", "Clear Table".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { pairs, .. }, .. }) = s.steps.get_mut(sel_idx) { pairs.clear(); }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-lr-p1", "Preset: Spaces→_".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { pairs, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *pairs = vec![(" ".into(), "_".into()), ("__".into(), "_".into())];
                            }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-lr-p2", "Preset: Web Safe".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { pairs, .. }, .. }) = s.steps.get_mut(sel_idx) {
                                *pairs = vec![(" ".into(), "-".into()), ("&".into(), "and".into()), ("%20".into(), "-".into())];
                            }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-lr-cs", format!("[{}] Case sensitive", if *case_sensitive { "✓" } else { " " }), *case_sensitive, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { case_sensitive, .. }, .. }) = s.steps.get_mut(sel_idx) { *case_sensitive = !*case_sensitive; }
                        }), cx))
                        .child(btn("ar-lr-u8", format!("[{}] Repair UTF-8 (CafÃ©→Café)", if *repair_utf8 { "✓" } else { " " }), *repair_utf8, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { repair_utf8, .. }, .. }) = s.steps.get_mut(sel_idx) { *repair_utf8 = !*repair_utf8; }
                        }), cx))
                        .child(btn("ar-lr-tg", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ListReplace { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Format: old1=new1; old2=new2"))
                .into_any_element(),
            RenameAction::Trim { collapse_spaces, target, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Trim chars:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-tr-cs", format!("[{}] Collapse spaces", if *collapse_spaces { "✓" } else { " " }), *collapse_spaces, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Trim { collapse_spaces, .. }, .. }) = s.steps.get_mut(sel_idx) { *collapse_spaces = !*collapse_spaces; }
                        }), cx))
                        .child(btn("ar-tr-tg", format!("Apply to: {}", target.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Trim { target, .. }, .. }) = s.steps.get_mut(sel_idx) { *target = target.next(); }
                        }), cx)),
                )
                .into_any_element(),
            RenameAction::Swap { last, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Separator:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(btn("ar-sw-ls", format!("[{}] Use last occurrence", if *last { "✓" } else { " " }), *last, Box::new(move |s| {
                    if let Some(ActionStep { action: RenameAction::Swap { last, .. }, .. }) = s.steps.get_mut(sel_idx) { *last = !*last; }
                }), cx))
                .into_any_element(),
            RenameAction::ChangeExt { .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("New ext:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(div().text_xs().text_color(p.text_tertiary).child("Leave empty to strip extension (no leading dot needed)."))
                .into_any_element(),
            RenameAction::Random { digits_only, keep_ext, method, use_digits, use_lower, use_upper, exclude_lookalikes, .. } => v_flex()
                .gap_1p5()
                .child(
                    h_flex().gap_1p5().flex_wrap().items_center()
                        .child(btn("ar-rn-mth", format!("Method: {}", method.label()), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Random { method, .. }, .. }) = s.steps.get_mut(sel_idx) { *method = method.next(); }
                        }), cx))
                        .child(btn("ar-rn-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Random { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                        }), cx)),
                )
                .when(*method == RandomMethod::CharSet, |d| {
                    d.when_some(state.input_a.clone(), |d2, a| d2.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Length:")).child(div().w(px(100.)).child(crate::text_menu::input(&a)))))
                        .child(
                            h_flex().gap_1p5().flex_wrap()
                                .child(btn("ar-rn-dg", format!("[{}] Digits only", if *digits_only { "✓" } else { " " }), *digits_only, Box::new(move |s| {
                                    if let Some(ActionStep { action: RenameAction::Random { digits_only, .. }, .. }) = s.steps.get_mut(sel_idx) { *digits_only = !*digits_only; }
                                }), cx))
                                .child(btn("ar-rn-ud", format!("[{}] 0-9", if *use_digits { "✓" } else { " " }), *use_digits, Box::new(move |s| {
                                    if let Some(ActionStep { action: RenameAction::Random { use_digits, .. }, .. }) = s.steps.get_mut(sel_idx) { *use_digits = !*use_digits; }
                                }), cx))
                                .child(btn("ar-rn-ul", format!("[{}] a-z", if *use_lower { "✓" } else { " " }), *use_lower, Box::new(move |s| {
                                    if let Some(ActionStep { action: RenameAction::Random { use_lower, .. }, .. }) = s.steps.get_mut(sel_idx) { *use_lower = !*use_lower; }
                                }), cx))
                                .child(btn("ar-rn-uu", format!("[{}] A-Z", if *use_upper { "✓" } else { " " }), *use_upper, Box::new(move |s| {
                                    if let Some(ActionStep { action: RenameAction::Random { use_upper, .. }, .. }) = s.steps.get_mut(sel_idx) { *use_upper = !*use_upper; }
                                }), cx))
                                .child(btn("ar-rn-la", format!("[{}] No look-alikes", if *exclude_lookalikes { "✓" } else { " " }), *exclude_lookalikes, Box::new(move |s| {
                                    if let Some(ActionStep { action: RenameAction::Random { exclude_lookalikes, .. }, .. }) = s.steps.get_mut(sel_idx) { *exclude_lookalikes = !*exclude_lookalikes; }
                                }), cx)),
                        )
                })
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Text before:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .when_some(state.input_c.clone(), |d, c| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Text after:")).child(div().flex_1().child(crate::text_menu::input(&c)))))
                .into_any_element(),
            RenameAction::CaptureTemp { backwards, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Start pos:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Length:")).child(div().flex_1().child(crate::text_menu::input(&b)))))
                .child(btn("ar-ct-bk", format!("[{}] From end", if *backwards { "✓" } else { " " }), *backwards, Box::new(move |s| {
                    if let Some(ActionStep { action: RenameAction::CaptureTemp { backwards, .. }, .. }) = s.steps.get_mut(sel_idx) { *backwards = !*backwards; }
                }), cx))
                .child(div().text_xs().text_color(p.text_tertiary).child("Stores slice in <Temp> for use in later steps."))
                .into_any_element(),
            RenameAction::DateTime { use_created, replace_whole, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Mask:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Offset (s):")).child(div().w(px(120.)).child(crate::text_menu::input(&b)))))
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-dt-src", if *use_created { "Date: Creation".into() } else { "Date: Modified".into() }, *use_created, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::DateTime { use_created, .. }, .. }) = s.steps.get_mut(sel_idx) { *use_created = !*use_created; }
                        }), cx))
                        .child(btn("ar-dt-rw", format!("[{}] Replace whole name", if *replace_whole { "✓" } else { " " }), *replace_whole, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::DateTime { replace_whole, .. }, .. }) = s.steps.get_mut(sel_idx) { *replace_whole = !*replace_whole; }
                        }), cx)),
                )
                .child(
                    h_flex().gap_1().flex_wrap().items_center()
                        .child(div().text_xs().text_color(p.text_secondary).child("Presets:"))
                        .child(btn("ar-dt-p1", "yyyy-mm-dd".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::DateTime { mask, .. }, .. }) = s.steps.get_mut(sel_idx) { *mask = "yyyy-mm-dd".into(); }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-dt-p2", "yyyy-mm-dd_HH-nn-ss".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::DateTime { mask, .. }, .. }) = s.steps.get_mut(sel_idx) { *mask = "yyyy-mm-dd_HH-nn-ss".into(); }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-dt-p3", "yyyymmdd_f".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::DateTime { mask, replace_whole, .. }, .. }) = s.steps.get_mut(sel_idx) { *mask = "yyyymmdd_f".into(); *replace_whole = true; }
                            s.inputs_synced_step = None;
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Tokens: yyyy, yy, mm, m, dd, d, HH, nn, ss, f (stem), e (.ext), 'literal'"))
                .into_any_element(),
            RenameAction::Mp3Tag { pad_track, keep_ext, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Mask:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(
                    h_flex().gap_1p5().flex_wrap()
                        .child(btn("ar-mp-pt", format!("[{}] Two-digit track#", if *pad_track { "✓" } else { " " }), *pad_track, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Mp3Tag { pad_track, .. }, .. }) = s.steps.get_mut(sel_idx) { *pad_track = !*pad_track; }
                        }), cx))
                        .child(btn("ar-mp-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::Mp3Tag { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Tokens: %author%, %title%, %album%, %year%, %track%, %name%, %ext%"))
                .into_any_element(),
            RenameAction::ExifInfo { keep_ext, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Mask:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .when_some(state.input_b.clone(), |d, b| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Offset (s):")).child(div().w(px(120.)).child(crate::text_menu::input(&b)))))
                .child(
                    h_flex().gap_1().flex_wrap().items_center()
                        .child(btn("ar-ex-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ExifInfo { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                        }), cx))
                        .child(div().text_xs().text_color(p.text_secondary).child("Presets:"))
                        .child(btn("ar-ex-p1", "%datetime%".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ExifInfo { mask, .. }, .. }) = s.steps.get_mut(sel_idx) { *mask = "%datetime%".into(); }
                            s.inputs_synced_step = None;
                        }), cx))
                        .child(btn("ar-ex-p2", "%datetime%_%name%".into(), false, Box::new(move |s| {
                            if let Some(ActionStep { action: RenameAction::ExifInfo { mask, .. }, .. }) = s.steps.get_mut(sel_idx) { *mask = "%datetime%_%name%".into(); }
                            s.inputs_synced_step = None;
                        }), cx)),
                )
                .child(div().text_xs().text_color(p.text_tertiary).child("Tokens: %datetime%, %datetimeoriginal%, %model%, %name%, %ext%"))
                .into_any_element(),
            RenameAction::EpubInfo { keep_ext, .. } => v_flex()
                .gap_1p5()
                .when_some(state.input_a.clone(), |d, a| d.child(h_flex().gap_2().items_center().child(div().w(px(90.)).text_xs().text_color(p.text_secondary).child("Mask:")).child(div().flex_1().child(crate::text_menu::input(&a)))))
                .child(btn("ar-ep-ke", format!("[{}] Keep extension", if *keep_ext { "✓" } else { " " }), *keep_ext, Box::new(move |s| {
                    if let Some(ActionStep { action: RenameAction::EpubInfo { keep_ext, .. }, .. }) = s.steps.get_mut(sel_idx) { *keep_ext = !*keep_ext; }
                }), cx))
                .child(div().text_xs().text_color(p.text_tertiary).child("Tokens: %author%, %title%, %year%, %name%, %ext%"))
                .into_any_element(),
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
                    .id("ar-right-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .overflow_y_scroll()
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
        .child(h_flex().h(px(state.bottom_h)).flex_shrink_0().w_full().overflow_hidden().child(bot_left).child(bot_right))
        .when_some(meta_bar, |d, mb| d.child(mb))
        .child(status_bar)
        .into_any_element()
}
