//! Dedicated host view for `Location::Tool(ToolKind, PathBuf)` tabs:
//! Empty Folder Removal, Folder Compare, Drive Health, Font Viewer, Comic Viewer,
//! EPUB Reader, Image Viewer, Git Log / Graph, and Git File History.
//! Keeping these here leaves `disk_usage.rs` strictly for Disk Usage analysis.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as L;
use gpui_kit::*;
use rf_core::ToolKind;

use crate::theme::Palette;

pub fn tab_icon(kind: ToolKind) -> L {
    match kind {
        ToolKind::EmptyFolders => L::FolderMinus,
        ToolKind::Compare => L::GitCompareArrows,
        ToolKind::DriveHealth => L::HeartPulse,
        ToolKind::Duplicates => L::Copy,
        ToolKind::FontViewer => L::Type,
        ToolKind::ComicViewer => L::BookOpen,
        ToolKind::EpubViewer => L::BookText,
        ToolKind::ImageViewer => L::Image,
        ToolKind::GitLog => L::GitBranch,
        ToolKind::GitHistory => L::Clock,
        ToolKind::AdvancedSearch => L::SlidersHorizontal,
        ToolKind::BatchHash => L::Hash,
        ToolKind::TimeAttrs => L::CalendarClock,
        ToolKind::PermissionsReporter => L::ShieldAlert,
        ToolKind::FolderMonitor => L::Activity,
        ToolKind::FileOrganizer => L::WandSparkles,
        ToolKind::BulkCreate => L::FolderPlus,
        ToolKind::AdvancedRename => L::PencilLine,
        ToolKind::ClipboardCatcher => L::Clipboard,
        ToolKind::SplitCombine => L::Scissors,
        ToolKind::NtfsTools => L::Database,
        ToolKind::TimeMachine => L::Clock,
        ToolKind::HexViewer => L::Binary,
        ToolKind::Timeline => L::CalendarDays,
        ToolKind::QuickTriage => L::ScanSearch,
        ToolKind::FileLocker => L::Lock,
    }
}

pub fn title(kind: ToolKind, target: &Path) -> String {
    kind.format_title(target)
}

pub struct ToolTabView {
    kind: ToolKind,
    target: PathBuf,
    initial_target: PathBuf,
    health_reports: Vec<rf_win::folderanalyze::health::DriveHealthReport>,
    health_show_all: bool,
    health_tab: crate::folderanalyze::health_view::HealthTab,
    dupes_host: Option<Entity<crate::disk_usage::DiskUsageView>>,
    empty_state: Option<crate::folderanalyze::empty_dirs_view::EmptyDirsState>,
    compare_state: Option<crate::compare::CompareState>,
    font_state: Option<crate::folderanalyze::font_view::FontViewState>,
    _font_input_sub: Option<Subscription>,
    comic_state: Option<crate::folderanalyze::comic_view::ComicViewState>,
    epub_state: Option<crate::folderanalyze::epub_view::EpubViewState>,
    image_state: Option<crate::folderanalyze::image_view::ImageTabState>,
    _img_anim_task: Option<Task<()>>,
    git_state: Option<crate::folderanalyze::git_view::GitViewState>,
    adv_search_state: Option<crate::folderanalyze::adv_search_view::AdvSearchState>,
    _adv_subs: Vec<Subscription>,
    hash_state: Option<crate::folderanalyze::hash_view::BatchHashState>,
    _hash_poll_task: Option<Task<()>>,
    _hash_verify_sub: Option<Subscription>,
    ta_state: Option<crate::folderanalyze::time_attrs_view::TimeAttrsState>,
    _ta_subs: Vec<Subscription>,
    perm_state: Option<crate::folderanalyze::perm_view::PermReporterState>,
    _perm_poll_task: Option<Task<()>>,
    _perm_filter_sub: Option<Subscription>,
    monitor_state: Option<crate::folderanalyze::monitor_view::FolderMonitorState>,
    _mon_poll_task: Option<Task<()>>,
    _mon_search_sub: Option<Subscription>,
    org_state: Option<crate::folderanalyze::smart_organizer_view::SmartOrganizerState>,
    _org_poll_task: Option<Task<()>>,
    bc_state: Option<crate::folderanalyze::bulk_create_view::BulkCreateState>,
    adv_rename_state: Option<crate::folderanalyze::adv_rename_view::AdvRenameState>,
    _ar_subs: Vec<Subscription>,
    cc_state: Option<crate::folderanalyze::clipboard_catcher_view::ClipboardCatcherState>,
    _cc_subs: Vec<Subscription>,
    _bc_sub: Option<Subscription>,
    sc_state: Option<crate::folderanalyze::split_combine_view::SplitCombineState>,
    _sc_poll_task: Option<Task<()>>,
    _sc_prefix_sub: Option<Subscription>,
    ntfs_state: Option<crate::folderanalyze::ntfs_tools_view::NtfsToolsState>,
    tm_state: Option<crate::folderanalyze::time_machine_view::TimeMachineState>,
    hex_state: Option<crate::folderanalyze::hex_view::HexViewState>,
    tl_state: Option<crate::folderanalyze::timeline_view::TimelineState>,
    qt_state: Option<crate::folderanalyze::triage_view::QuickTriageState>,
    fl_state: Option<crate::folderanalyze::file_locker_view::FileLockerState>,
    focus_handle: FocusHandle,
    focus_on_open: bool,
}

impl Focusable for ToolTabView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ToolTabView {
    pub fn new(kind: ToolKind, target: PathBuf, cx: &mut Context<Self>) -> Self {
        let cfg_dir = crate::settings::app_dir();
        let dupes_host = (kind == ToolKind::Duplicates).then(|| {
            if let Some(dir) = &cfg_dir {
                let mut opts = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(dir);
                opts.scan_folders = vec![target.to_string_lossy().into_owned()];
                opts.save(dir);
            }
            crate::disk_usage::set_next_tab(crate::disk_usage::Tab::Duplicates);
            cx.new(|cx| crate::disk_usage::DiskUsageView::new(target.clone(), cx))
        });
        let empty_state = (kind == ToolKind::EmptyFolders)
            .then(|| crate::folderanalyze::empty_dirs_view::EmptyDirsState::new(cfg_dir.clone()));
        let compare_state = (kind == ToolKind::Compare)
            .then(|| crate::compare::CompareState::new(target.clone(), target.clone()));
        let font_state = (kind == ToolKind::FontViewer)
            .then(|| crate::folderanalyze::font_view::FontViewState::new(target.clone(), cfg_dir.as_deref()));
        let comic_state = (kind == ToolKind::ComicViewer)
            .then(|| crate::folderanalyze::comic_view::ComicViewState::new(target.clone(), cfg_dir.clone()));
        let epub_state = (kind == ToolKind::EpubViewer)
            .then(|| crate::folderanalyze::epub_view::EpubViewState::new(target.clone(), cfg_dir.clone()));
        let image_state = (kind == ToolKind::ImageViewer)
            .then(|| crate::folderanalyze::image_view::ImageTabState::new(target.clone(), cfg_dir.as_deref()));
        let git_state = matches!(kind, ToolKind::GitLog | ToolKind::GitHistory)
            .then(|| crate::folderanalyze::git_view::GitViewState::new(target.clone(), kind == ToolKind::GitHistory));
        let adv_search_state = (kind == ToolKind::AdvancedSearch)
            .then(|| crate::folderanalyze::adv_search_view::AdvSearchState::new(target.clone()));
        let hash_state = (kind == ToolKind::BatchHash).then(|| {
            let queued = crate::folderanalyze::hash_view::take_next_inputs();
            crate::folderanalyze::hash_view::BatchHashState::new(target.clone(), queued, cfg_dir.clone())
        });
        let ta_state = (kind == ToolKind::TimeAttrs).then(|| {
            let queued = crate::folderanalyze::time_attrs_view::take_next_inputs();
            crate::folderanalyze::time_attrs_view::TimeAttrsState::new(target.clone(), queued, cfg_dir.clone())
        });
        let perm_state = (kind == ToolKind::PermissionsReporter).then(|| {
            let queued = crate::folderanalyze::perm_view::take_next_dirs();
            crate::folderanalyze::perm_view::PermReporterState::new(target.clone(), queued, cfg_dir.clone())
        });
        let monitor_state = (kind == ToolKind::FolderMonitor).then(|| {
            let queued = crate::folderanalyze::monitor_view::take_next_dirs();
            crate::folderanalyze::monitor_view::FolderMonitorState::new(target.clone(), queued, cfg_dir.clone())
        });
        let org_state = (kind == ToolKind::FileOrganizer).then(|| {
            let queued = crate::folderanalyze::smart_organizer_view::take_next_inputs();
            crate::folderanalyze::smart_organizer_view::SmartOrganizerState::new(target.clone(), queued, cfg_dir.clone())
        });
        let bc_state = (kind == ToolKind::BulkCreate)
            .then(|| crate::folderanalyze::bulk_create_view::BulkCreateState::new(target.clone()));
        let adv_rename_state = (kind == ToolKind::AdvancedRename)
            .then(|| crate::folderanalyze::adv_rename_view::AdvRenameState::new(target.clone()));
        let cc_state = (kind == ToolKind::ClipboardCatcher)
            .then(|| crate::folderanalyze::clipboard_catcher_view::ClipboardCatcherState::new(cfg_dir.clone()));
        let sc_state = (kind == ToolKind::SplitCombine).then(|| {
            let queued = crate::folderanalyze::split_combine_view::take_next_inputs();
            crate::folderanalyze::split_combine_view::SplitCombineState::new(target.clone(), queued, cfg_dir.clone())
        });
        let ntfs_state = (kind == ToolKind::NtfsTools)
            .then(|| crate::folderanalyze::ntfs_tools_view::NtfsToolsState::new(target.clone(), cfg_dir.clone()));
        let tm_state = (kind == ToolKind::TimeMachine)
            .then(|| crate::folderanalyze::time_machine_view::TimeMachineState::new(target.clone(), cfg_dir.clone()));
        let hex_state = (kind == ToolKind::HexViewer)
            .then(|| crate::folderanalyze::hex_view::HexViewState::new(target.clone(), cfg_dir.as_deref()));
        let tl_state = (kind == ToolKind::Timeline)
            .then(|| crate::folderanalyze::timeline_view::TimelineState::new(target.clone()));
        let qt_state = (kind == ToolKind::QuickTriage)
            .then(|| crate::folderanalyze::triage_view::QuickTriageState::new(target.clone(), cfg_dir.clone()));
        let fl_state = (kind == ToolKind::FileLocker)
            .then(|| crate::folderanalyze::file_locker_view::FileLockerState::new(target.clone()));

        let ret = Self {
            kind,
            target: target.clone(),
            initial_target: target,
            health_reports: Vec::new(),
            health_show_all: false,
            health_tab: crate::folderanalyze::health_view::HealthTab::General,
            dupes_host,
            empty_state,
            compare_state,
            font_state,
            _font_input_sub: None,
            comic_state,
            epub_state,
            image_state,
            _img_anim_task: None,
            git_state,
            adv_search_state,
            _adv_subs: Vec::new(),
            hash_state,
            _hash_poll_task: None,
            _hash_verify_sub: None,
            ta_state,
            _ta_subs: Vec::new(),
            perm_state,
            _perm_poll_task: None,
            _perm_filter_sub: None,
            monitor_state,
            _mon_poll_task: None,
            _mon_search_sub: None,
            org_state,
            _org_poll_task: None,
            bc_state,
            _bc_sub: None,
            sc_state,
            _sc_poll_task: None,
            _sc_prefix_sub: None,
            ntfs_state,
            tm_state,
            hex_state,
            tl_state,
            qt_state,
            fl_state,
            adv_rename_state,
            _ar_subs: Vec::new(),
            cc_state,
            _cc_subs: Vec::new(),
            focus_handle: cx.focus_handle(),
            focus_on_open: matches!(kind, ToolKind::ComicViewer | ToolKind::EpubViewer | ToolKind::ImageViewer),
        };
        if kind == ToolKind::ClipboardCatcher {
            let weak = cx.entity().downgrade();
            cx.spawn(async move |_, cx| {
                loop {
                    let delay_ms = weak
                        .read_with(cx, |v, _| v.cc_state.as_ref().map(|s| s.prefs.poll_interval_ms.clamp(200, 5000)))
                        .ok()
                        .flatten();
                    let Some(ms) = delay_ms else { break };
                    cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
                    let check = weak
                        .read_with(cx, |v, _| {
                            let st = v.cc_state.as_ref()?;
                            if !st.prefs.enabled {
                                return None;
                            }
                            let seq = rf_win::clipboard::sequence();
                            if seq == st.last_seq {
                                return None;
                            }
                            Some((seq, st.skip_next_seq, st.prefs.clone(), st.cfg_dir.clone()))
                        })
                        .ok()
                        .flatten();
                    let Some((seq, skip, prefs, cfg_dir)) = check else { continue };
                    if skip {
                        let _ = weak.update(cx, |v, _| {
                            if let Some(st) = v.cc_state.as_mut() {
                                st.last_seq = seq;
                                st.skip_next_seq = false;
                            }
                        });
                        continue;
                    }
                    let src_app = rf_win::clipboard::foreground_exe_name();
                    if prefs.is_app_ignored(&src_app) {
                        let _ = weak.update(cx, |v, _| {
                            if let Some(st) = v.cc_state.as_mut() {
                                st.last_seq = seq;
                            }
                        });
                        continue;
                    }
                    let (tx, rx) = futures::channel::oneshot::channel();
                    let cap_files = prefs.capture_files;
                    let cap_text = prefs.capture_text;
                    let cap_images = prefs.capture_images;
                    rf_win::sta::run_clipboard(move |owner| {
                        let files = if cap_files {
                            rf_win::clipboard::get_files(owner).ok().flatten().map(|(p, _)| p)
                        } else {
                            None
                        };
                        if let Some(paths) = files {
                            let _ = tx.send(Some((true, None, paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))));
                            return;
                        }
                        if cap_text || cap_images {
                            if let Ok(Some(c)) = rf_win::clipboard::get_content(owner) {
                                match c {
                                    rf_win::clipboard::Content::Text(t) if cap_text => {
                                        let _ = tx.send(Some((false, None, t)));
                                        return;
                                    }
                                    rf_win::clipboard::Content::Png(b) if cap_images => {
                                        let _ = tx.send(Some((false, Some(b), String::new())));
                                        return;
                                    }
                                    rf_win::clipboard::Content::Rgba { w, h, rgba } if cap_images => {
                                        let mut out = Vec::new();
                                        if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                                            let _ = image::DynamicImage::ImageRgba8(img)
                                                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
                                        }
                                        if !out.is_empty() {
                                            let _ = tx.send(Some((false, Some(out), format!("{w}×{h}"))));
                                            return;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        let _ = tx.send(None);
                    });
                    let captured = rx.await.ok().flatten();
                    let entry = captured.map(|(is_files, img_bytes, text)| {
                        use rf_core::folderanalyze::clipboard_catcher as cc;
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let id = format!("{now}_{seq}");
                        if let Some(bytes) = img_bytes {
                            let hash = cc::fnv1a_hash(&bytes);
                            let fname = format!("{id}.png");
                            if let Some(dir) = &cfg_dir {
                                let cdir = cc::image_cache_dir(dir);
                                let _ = std::fs::create_dir_all(&cdir);
                                let _ = std::fs::write(cdir.join(&fname), &bytes);
                            }
                            let label = if text.is_empty() { format!("{} bytes", bytes.len()) } else { text };
                            cc::ClipboardEntry {
                                id,
                                kind: cc::ClipKind::Image,
                                text: label,
                                image_file: Some(fname),
                                captured_at: now,
                                source_app: src_app,
                                pinned: false,
                                tags: Vec::new(),
                                is_secret: false,
                                hash,
                            }
                        } else if is_files {
                            let hash = cc::fnv1a_hash(text.as_bytes());
                            cc::ClipboardEntry {
                                id,
                                kind: cc::ClipKind::FileList,
                                text,
                                image_file: None,
                                captured_at: now,
                                source_app: src_app,
                                pinned: false,
                                tags: Vec::new(),
                                is_secret: false,
                                hash,
                            }
                        } else {
                            let kind = cc::detect_text_kind(&text);
                            let is_secret = cc::looks_like_secret(&text);
                            let hash = cc::fnv1a_hash(text.as_bytes());
                            cc::ClipboardEntry {
                                id,
                                kind,
                                text,
                                image_file: None,
                                captured_at: now,
                                source_app: src_app,
                                pinned: false,
                                tags: Vec::new(),
                                is_secret,
                                hash,
                            }
                        }
                    });
                    let _ = weak.update(cx, |v, cx| {
                        if let Some(st) = v.cc_state.as_mut() {
                            st.last_seq = seq;
                            if let Some(e) = entry {
                                st.push_captured(e);
                                cx.notify();
                            }
                        }
                    });
                }
            }).detach();
        }
        ret
    }

    pub fn handle_comic_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.comic_state.as_mut() else { return false };
        let key = ev.keystroke.key.as_str();
        let m = &ev.keystroke.modifiers;
        if m.alt || m.platform {
            return false;
        }
        use rf_core::folderanalyze::media_config::{ComicFitMode, ComicLayoutMode, ReadingDirection};
        let mut handled = true;
        match key {
            "right" | "d" if !m.control => s.step_visual(1),
            "left" | "a" if !m.control => s.step_visual(-1),
            "pagedown" => s.step_page(1),
            "pageup" | "backspace" => s.step_page(-1),
            "space" => s.step_page(if m.shift { -1 } else { 1 }),
            "home" => s.set_page(0),
            "end" => s.set_page(s.pages.len().saturating_sub(1)),
            "b" if !m.control => s.toggle_bookmark(),
            "g" if !m.control => { s.show_sidebar = !s.show_sidebar; s.save_prefs(); }
            "s" | "p" if !m.control => {
                s.layout_mode = if s.layout_mode == ComicLayoutMode::SinglePage { ComicLayoutMode::DoublePage } else { ComicLayoutMode::SinglePage };
                s.loaded_key = None;
                s.save_prefs();
            }
            "r" if !m.control => {
                s.direction = if s.direction == ReadingDirection::LeftToRight { ReadingDirection::RightToLeft } else { ReadingDirection::LeftToRight };
                s.save_prefs();
            }
            "1" => { s.fit_mode = ComicFitMode::FitPage; s.save_prefs(); }
            "2" => { s.fit_mode = ComicFitMode::FitWidth; s.save_prefs(); }
            "3" => { s.fit_mode = ComicFitMode::FitHeight; s.save_prefs(); }
            "0" => { s.fit_mode = ComicFitMode::Actual; s.save_prefs(); }
            "+" | "=" => { s.zoom = (s.zoom * 1.15).clamp(0.25, 4.0); }
            "-" | "_" => { s.zoom = (s.zoom / 1.15).clamp(0.25, 4.0); }
            _ => handled = false,
        }
        if handled {
            cx.notify();
        }
        handled
    }

    pub fn handle_epub_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.epub_state.as_mut() else { return false };
        let key = ev.keystroke.key.as_str();
        let m = &ev.keystroke.modifiers;
        if m.alt || m.platform {
            return false;
        }
        let mut handled = true;
        match key {
            "right" | "]" if !m.control => s.set_chapter(s.chapter_index.saturating_add(1)),
            "left" | "[" if !m.control => s.set_chapter(s.chapter_index.saturating_sub(1)),
            "pagedown" => s.scroll_by(-420.0),
            "pageup" => s.scroll_by(420.0),
            "space" => s.scroll_by(if m.shift { 420.0 } else { -420.0 }),
            "down" => s.scroll_by(-80.0),
            "up" => s.scroll_by(80.0),
            "home" => s.scroll_to_top(),
            "end" => s.scroll_to_bottom(),
            "t" if !m.control => { s.show_sidebar = !s.show_sidebar; s.save_prefs(); }
            "b" if !m.control => s.toggle_bookmark(),
            "+" | "=" if m.control => { s.font_size = (s.font_size + 2).min(36); s.save_prefs(); }
            "-" | "_" if m.control => { s.font_size = s.font_size.saturating_sub(2).max(10); s.save_prefs(); }
            _ => handled = false,
        }
        if handled {
            cx.notify();
        }
        handled
    }

    fn on_comic_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.comic_state.as_mut() else { return };
        let key = ev.keystroke.key.as_str();
        let m = &ev.keystroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        use rf_core::folderanalyze::media_config::{ComicFitMode, ComicLayoutMode, ReadingDirection};
        let mut handled = true;
        match key {
            "right" | "d" if !m.control => s.step_visual(1),
            "left" | "a" if !m.control => s.step_visual(-1),
            "pagedown" => s.step_page(1),
            "pageup" | "backspace" => s.step_page(-1),
            "space" => s.step_page(if m.shift { -1 } else { 1 }),
            "home" => s.set_page(0),
            "end" => {
                let last = s.pages.len().saturating_sub(1);
                s.set_page(last);
            }
            "1" => s.fit_mode = ComicFitMode::FitPage,
            "2" => s.fit_mode = ComicFitMode::FitWidth,
            "3" => s.fit_mode = ComicFitMode::FitHeight,
            "4" | "0" => {
                s.fit_mode = ComicFitMode::Actual;
                s.zoom = 1.0;
            }
            "+" | "=" => {
                s.fit_mode = ComicFitMode::Actual;
                s.zoom = (s.zoom * 1.2).min(4.0);
            }
            "-" => {
                s.fit_mode = ComicFitMode::Actual;
                s.zoom = (s.zoom / 1.2).max(0.25);
            }
            "s" if !m.control => {
                s.layout_mode = if s.layout_mode == ComicLayoutMode::SinglePage {
                    ComicLayoutMode::DoublePage
                } else {
                    ComicLayoutMode::SinglePage
                };
                s.loaded_key = None;
            }
            "r" if !m.control => {
                s.direction = if s.direction == ReadingDirection::LeftToRight {
                    ReadingDirection::RightToLeft
                } else {
                    ReadingDirection::LeftToRight
                };
            }
            "b" if !m.control => s.toggle_bookmark(),
            "t" | "[" if !m.control => s.show_sidebar = !s.show_sidebar,
            _ => handled = false,
        }
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_epub_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.epub_state.as_mut() else { return };
        let key = ev.keystroke.key.as_str();
        let m = &ev.keystroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        let mut handled = true;
        match key {
            "right" | "]" if !m.control => s.set_chapter(s.chapter_index + 1),
            "left" | "[" if !m.control => s.set_chapter(s.chapter_index.saturating_sub(1)),
            "pagedown" => s.scroll_by(-420.0),
            "pageup" => s.scroll_by(420.0),
            "space" => s.scroll_by(if m.shift { 420.0 } else { -420.0 }),
            "down" => s.scroll_by(-64.0),
            "up" => s.scroll_by(64.0),
            "home" if m.control => s.set_chapter(0),
            "home" => s.scroll_to_top(),
            "end" if m.control => {
                let last = s.chapters.len().saturating_sub(1);
                s.set_chapter(last);
            }
            "end" => s.scroll_to_bottom(),
            "+" | "=" => s.font_size = (s.font_size + 2).min(32),
            "-" => s.font_size = s.font_size.saturating_sub(2).max(12),
            "b" if !m.control => s.toggle_bookmark(),
            "t" if !m.control => s.show_sidebar = !s.show_sidebar,
            _ => handled = false,
        }
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_image_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.handle_image_key(ev, cx) {
            cx.stop_propagation();
        }
    }

    /// Handles Image Viewer keyboard navigation, panning, zoom, and transform shortcuts.
    /// Returns `true` when the keystroke was consumed.
    pub fn handle_image_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.image_state.as_mut() else { return false };
        let key = ev.keystroke.key.as_str();
        let kc = ev.keystroke.key_char.as_deref();
        let m = &ev.keystroke.modifiers;
        if m.alt || m.platform {
            return false;
        }
        let mut handled = true;
        let zoomed = s.zoom.is_some();
        let shift_pan = zoomed && m.shift && !m.control;
        let pan_step = s.pan_step_px as f32 * 2.0;
        match key {
            "right" | "d" if shift_pan => s.pan_by(-pan_step, 0.0),
            "left" | "a" if shift_pan => s.pan_by(pan_step, 0.0),
            "up" | "w" if shift_pan => s.pan_by(0.0, pan_step),
            "down" | "s" if shift_pan => s.pan_by(0.0, -pan_step),
            "right" | "d" | "pagedown" | "]" | ">" | "." => {
                s.step_sibling(1);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            "left" | "a" | "pageup" | "backspace" | "[" | "<" | "," => {
                s.step_sibling(-1);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            _ if matches!(kc, Some(">") | Some(".")) => {
                s.step_sibling(1);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            _ if matches!(kc, Some("<") | Some(",")) => {
                s.step_sibling(-1);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            "home" => {
                s.set_index(0);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            "end" => {
                let last = s.siblings.len().saturating_sub(1);
                s.set_index(last);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            "g" if !m.control => s.show_gallery_strip = !s.show_gallery_strip,
            "c" if m.control => {
                cx.write_to_clipboard(ClipboardItem::new_string(s.path.to_string_lossy().into_owned()));
                s.status_note = Some("Path copied.".into());
            }
            "c" if !m.control => s.show_checkerboard = !s.show_checkerboard,
            "l" if !m.control => s.rotate_by(-90),
            "r" if m.shift && !m.control => s.rotate_by(90),
            "r" if !m.control => s.offset = (0.0, 0.0),
            "h" if !m.control => s.toggle_flip_h(),
            "v" if !m.control => s.toggle_flip_v(),
            "delete" => {
                let del_path = s.path.clone();
                crate::status_center::delete(cx, vec![del_path], false);
                s.step_sibling(1);
                self.target = s.path.clone();
                cx.refresh_windows();
            }
            "escape" if zoomed => s.set_zoom(None),
            "space" => {
                if s.frames.len() > 1 {
                    s.play_anim = !s.play_anim;
                    s.last_tick = std::time::Instant::now();
                } else {
                    s.step_sibling(if m.shift { -1 } else { 1 });
                    self.target = s.path.clone();
                    cx.refresh_windows();
                }
            }
            "0" | "f" if !m.control => s.set_zoom(None),
            "1" if !m.control => s.set_zoom(Some(1.0)),
            "2" if !m.control => s.set_zoom(Some(2.0)),
            "3" if !m.control => s.set_zoom(Some(3.0)),
            "+" | "=" => s.set_zoom(Some(s.zoom.unwrap_or(1.0) * 1.25)),
            "-" => s.set_zoom(Some(s.zoom.unwrap_or(1.0) / 1.25)),
            _ => handled = false,
        }
        if handled {
            cx.notify();
        }
        handled
    }

    pub fn kind(&self) -> ToolKind {
        self.kind
    }

    pub fn target(&self) -> &Path {
        &self.target
    }

    pub fn initial_target(&self) -> &Path {
        &self.initial_target
    }

    pub fn is_compare(&self) -> bool {
        self.kind == ToolKind::Compare
    }

    pub fn compare_label(&self) -> String {
        self.compare_state.as_ref().map(|c| c.label()).unwrap_or_default()
    }

    pub fn set_compare_left(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(c) = self.compare_state.as_mut() {
            c.set_left(path);
            cx.notify();
        }
    }

    pub fn set_compare_right(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(c) = self.compare_state.as_mut() {
            c.set_right(path);
            cx.notify();
        }
    }

    fn browse_compare_side(&mut self, left: bool, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some((if left { "Choose Left folder" } else { "Choose Right folder" }).into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |v, cx| {
                    if let Some(c) = v.compare_state.as_mut() {
                        if left {
                            c.set_left(dir);
                        } else {
                            c.set_right(dir);
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

impl Render for ToolTabView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        match self.kind {
            ToolKind::DriveHealth => {
                if self.health_reports.is_empty() {
                    let mut letters = Vec::new();
                    for ch in b'A'..=b'Z' {
                        let letter = format!("{}:", ch as char);
                        if Path::new(&format!("{letter}\\")).exists() {
                            letters.push(letter);
                        }
                    }
                    self.health_reports = letters.iter().map(|l| rf_win::folderanalyze::health::query_drive(l)).collect();
                }
                let cur_drive = self
                    .target
                    .to_string_lossy()
                    .chars()
                    .next()
                    .filter(|c| c.is_ascii_alphabetic())
                    .map(|c| format!("{}:", c.to_ascii_uppercase()))
                    .unwrap_or_else(|| "C:".into());
                crate::folderanalyze::health_view::render_health(
                    &self.health_reports,
                    &cur_drive,
                    self.health_show_all,
                    self.health_tab,
                    &p,
                    cx,
                    |v: &mut Self, show_all, cx| {
                        v.health_show_all = show_all;
                        cx.notify();
                    },
                    |v: &mut Self, tab, cx| {
                        v.health_tab = tab;
                        cx.notify();
                    },
                )
            }
            ToolKind::Duplicates => {
                div().size_full().child(self.dupes_host.as_ref().unwrap().clone()).into_any_element()
            }
            ToolKind::EmptyFolders => {
                let root_for_scan = self.target.clone();
                let st = self.empty_state.as_ref().unwrap();
                crate::folderanalyze::empty_dirs_view::render_empty_dirs(
                    st,
                    &self.target,
                    &p,
                    cx,
                    move |v: &mut Self, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.run_scan_sync(root_for_scan.clone());
                            cx.notify();
                        }
                    },
                    |v: &mut Self, permanent, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.delete_selected(permanent);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.sub_tab = tab;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, vm, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.view_mode = vm;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.toggle_select(idx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, all, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            if all {
                                s.select_all();
                            } else {
                                s.select_none();
                            }
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: true,
                            prompt: Some("Add folders to Empty Folder Scan List".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.empty_state.as_mut() {
                                        s.reload_settings();
                                        for p in paths {
                                            let ps = p.to_string_lossy().into_owned();
                                            if !s.settings.scan_folders.contains(&ps) {
                                                s.settings.scan_folders.push(ps);
                                            }
                                        }
                                        s.save_settings();
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            if idx < s.settings.scan_folders.len() {
                                s.settings.scan_folders.remove(idx);
                                s.save_settings();
                                cx.notify();
                            }
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.empty_state.as_mut() {
                            s.settings.scan_folders.clear();
                            s.save_settings();
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::Compare => {
                let cs = self.compare_state.as_ref().unwrap();
                crate::compare::render_compare(
                    cs,
                    &p,
                    cx,
                    |v: &mut Self, f, cx| {
                        if let Some(c) = v.compare_state.as_mut() {
                            c.filter = f;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(c) = v.compare_state.as_mut() {
                            c.swap();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(c) = v.compare_state.as_mut() {
                            c.refresh();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| v.browse_compare_side(true, cx),
                    |v: &mut Self, cx| v.browse_compare_side(false, cx),
                    |v: &mut Self, lp, rp, cx| {
                        if let Some(c) = v.compare_state.as_mut() {
                            c.set_left(lp);
                            c.set_right(rp);
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::FontViewer => {
                let need_input = self.font_state.as_ref().is_some_and(|fs| fs.custom_input.is_none());
                if need_input {
                    let initial = self.font_state.as_ref().map(|fs| fs.custom_text.clone()).unwrap_or_default();
                    let input = cx.new(|cx| {
                        gpui_kit::component::input::InputState::new(window, cx)
                            .placeholder("Type custom preview text…")
                            .default_value(initial)
                    });
                    let sub = cx.subscribe_in(&input, window, |v: &mut Self, inp, ev: &gpui_kit::component::input::InputEvent, _, cx| {
                        use gpui_kit::component::input::InputEvent;
                        match ev {
                            InputEvent::Change => {
                                let val = inp.read(cx).value().to_string();
                                if let Some(s) = v.font_state.as_mut() {
                                    s.custom_text = val;
                                    cx.notify();
                                }
                            }
                            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                                if let (Some(dir), Some(s)) = (crate::settings::app_dir(), v.font_state.as_ref()) {
                                    let mut cfg = rf_core::folderanalyze::font_config::FontViewerConfig::load(&dir);
                                    cfg.custom_text = s.custom_text.clone();
                                    cfg.save(&dir);
                                }
                            }
                            _ => {}
                        }
                    });
                    if let Some(fs) = self.font_state.as_mut() {
                        fs.custom_input = Some(input);
                    }
                    self._font_input_sub = Some(sub);
                }
                if let Some(fs) = self.font_state.as_mut() {
                    fs.ensure_loaded(cx);
                }
                let fs = self.font_state.as_ref().unwrap();
                crate::folderanalyze::font_view::render_font_view(
                    fs,
                    &p,
                    cx,
                    |v: &mut Self, sub, cx| {
                        if let Some(s) = v.font_state.as_mut() {
                            s.sub_tab = sub;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, tpl, cx| {
                        if let Some(s) = v.font_state.as_mut() {
                            s.template = tpl;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, sz, cx| {
                        if let Some(s) = v.font_state.as_mut() {
                            s.font_size = sz;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, w, cx| {
                        if let Some(s) = v.font_state.as_mut() {
                            s.var_weight = Some(w);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, it, cx| {
                        if let Some(s) = v.font_state.as_mut() {
                            s.var_italic = it;
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::ComicViewer => {
                if self.focus_on_open {
                    self.focus_on_open = false;
                    let fh_init = self.focus_handle.clone();
                    cx.defer_in(window, move |_, window, cx| {
                        fh_init.focus(window, cx);
                    });
                }
                if let Some(cs) = self.comic_state.as_mut() {
                    cs.ensure_loaded();
                }
                let fh = self.focus_handle.clone();
                let cs = self.comic_state.as_ref().unwrap();
                let inner = crate::folderanalyze::comic_view::render_comic_view(
                    cs,
                    &p,
                    cx,
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.set_page(idx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, mode, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.fit_mode = mode;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, lm, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.layout_mode = lm;
                            s.loaded_key = None;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.direction = if s.direction == rf_core::folderanalyze::media_config::ReadingDirection::LeftToRight {
                                rf_core::folderanalyze::media_config::ReadingDirection::RightToLeft
                            } else {
                                rf_core::folderanalyze::media_config::ReadingDirection::LeftToRight
                            };
                            cx.notify();
                        }
                    },
                    |v: &mut Self, z, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.zoom = z;
                            s.fit_mode = rf_core::folderanalyze::media_config::ComicFitMode::Actual;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.toggle_bookmark();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.show_sidebar = !s.show_sidebar;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, lt, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.left_tab = lt;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            f(s);
                            cx.notify();
                        }
                    },
                );
                div()
                    .size_full()
                    .track_focus(&fh)
                    .on_key_down(cx.listener(Self::on_comic_key))
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _, window, cx| {
                        v.focus_handle.focus(window, cx);
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.step_page(-1);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.comic_state.as_mut() {
                            s.step_page(1);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(inner)
                    .into_any_element()
            }
            ToolKind::EpubViewer => {
                if self.focus_on_open {
                    self.focus_on_open = false;
                    let fh_init = self.focus_handle.clone();
                    cx.defer_in(window, move |_, window, cx| {
                        fh_init.focus(window, cx);
                    });
                }
                if let Some(es) = self.epub_state.as_mut() {
                    es.ensure_loaded();
                }
                if self.epub_state.as_ref().is_some_and(|es| es.search_input.is_none()) {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let si = cx.new(|cx| InputState::new(window, cx).placeholder("Search in chapter…"));
                    let ni = cx.new(|cx| InputState::new(window, cx).placeholder("Add note…"));
                    let sub_s = cx.subscribe_in(&si, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.epub_state.as_mut() {
                                s.search_query = val;
                                s.run_search();
                                cx.notify();
                            }
                        }
                    });
                    let sub_n = cx.subscribe_in(&ni, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.epub_state.as_mut() {
                                s.note_draft = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.epub_state.as_mut() {
                        s.search_input = Some(si);
                        s.note_input = Some(ni);
                    }
                    sub_s.detach();
                    sub_n.detach();
                }
                let fh = self.focus_handle.clone();
                let es = self.epub_state.as_ref().unwrap();
                let inner = crate::folderanalyze::epub_view::render_epub_view(
                    es,
                    &p,
                    cx,
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.set_chapter(idx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, sz, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.font_size = sz;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, th, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.theme = th;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.toggle_bookmark();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.show_sidebar = !s.show_sidebar;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, lt, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.left_tab = lt;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            f(s);
                            cx.notify();
                        }
                    },
                );
                div()
                    .size_full()
                    .track_focus(&fh)
                    .on_key_down(cx.listener(Self::on_epub_key))
                    .on_mouse_down(MouseButton::Left, cx.listener(|v, _, window, cx| {
                        v.focus_handle.focus(window, cx);
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.set_chapter(s.chapter_index.saturating_sub(1));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.epub_state.as_mut() {
                            s.set_chapter(s.chapter_index + 1);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(inner)
                    .into_any_element()
            }
            ToolKind::ImageViewer => {
                if self.focus_on_open {
                    self.focus_on_open = false;
                    let fh_init = self.focus_handle.clone();
                    cx.defer_in(window, move |_, window, cx| {
                        fh_init.focus(window, cx);
                    });
                }
                let next_wait = if let Some(is) = self.image_state.as_mut() {
                    is.ensure_loaded();
                    is.tick_animation()
                } else {
                    None
                };
                if let Some(wait) = next_wait {
                    self._img_anim_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let fh = self.focus_handle.clone();
                let is = self.image_state.as_ref().unwrap();
                let inner = crate::folderanalyze::image_view::render_image_tab(
                    is,
                    &p,
                    cx,
                    |v: &mut Self, delta, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.step_sibling(delta);
                            v.target = s.path.clone();
                            cx.refresh_windows();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, z, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.set_zoom(z);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.play_anim = !s.play_anim;
                            s.last_tick = std::time::Instant::now();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, drag, offset, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.drag = drag;
                            if let Some(off) = offset {
                                s.offset = off;
                            }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.set_index(idx);
                            v.target = s.path.clone();
                            cx.refresh_windows();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.show_gallery_strip = !s.show_gallery_strip;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.show_checkerboard = !s.show_checkerboard;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, act, window, cx| {
                        use crate::folderanalyze::image_view::ImageAction;
                        match act {
                            ImageAction::RotateLeft => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.rotate_by(-90);
                                    cx.notify();
                                }
                            }
                            ImageAction::RotateRight => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.rotate_by(90);
                                    cx.notify();
                                }
                            }
                            ImageAction::FlipH => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.toggle_flip_h();
                                    cx.notify();
                                }
                            }
                            ImageAction::FlipV => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.toggle_flip_v();
                                    cx.notify();
                                }
                            }
                            ImageAction::ResetEdits => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.reset_edits();
                                    cx.notify();
                                }
                            }
                            ImageAction::SaveAs => {
                                let Some(s) = v.image_state.as_ref() else { return };
                                let src = s.path.clone();
                                let rot = s.rot_deg;
                                let fh = s.flip_h;
                                let fv = s.flip_v;
                                let stem = src.file_stem().and_then(|x| x.to_str()).unwrap_or("image");
                                let ext = src.extension().and_then(|x| x.to_str()).unwrap_or("png");
                                let def_name = format!("{stem}_edited.{ext}");
                                let dir = src.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
                                let rx = cx.prompt_for_new_path(&dir, Some(&def_name));
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(dest))) = rx.await {
                                        let res = cx
                                            .background_spawn(async move {
                                                let mut dyn_img = image::open(&src).map_err(|e| e.to_string())?;
                                                match rot {
                                                    90 => dyn_img = dyn_img.rotate90(),
                                                    180 => dyn_img = dyn_img.rotate180(),
                                                    270 => dyn_img = dyn_img.rotate270(),
                                                    _ => {}
                                                }
                                                if fh { dyn_img = dyn_img.fliph(); }
                                                if fv { dyn_img = dyn_img.flipv(); }
                                                dyn_img.save(&dest).map_err(|e| e.to_string()).map(|_| dest)
                                            })
                                            .await;
                                        let _ = this.update(cx, |v, cx| {
                                            if let Some(s) = v.image_state.as_mut() {
                                                s.status_note = Some(match res {
                                                    Ok(p) => format!("Saved copy to {}", p.display()),
                                                    Err(e) => format!("Save failed: {e}"),
                                                });
                                            }
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            }
                            ImageAction::RunOcr => {
                                let Some(s) = v.image_state.as_mut() else { return };
                                let img_path = s.path.clone();
                                let lang = s.ocr_lang.clone();
                                s.status_note = Some("Running OCR…".into());
                                cx.notify();
                                let wh = window.window_handle();
                                cx.spawn(async move |this, cx| {
                                    let res = cx
                                        .background_spawn(async move {
                                            rf_win::folderanalyze::ext_search::run_tesseract(&img_path, &lang)
                                        })
                                        .await;
                                    let _ = this.update(cx, |v, cx| {
                                        if let Some(s) = v.image_state.as_mut() {
                                            s.status_note = Some(if res.is_ok() { "OCR finished.".into() } else { "OCR unavailable.".into() });
                                        }
                                        cx.notify();
                                    });
                                    let _ = wh.update(cx, |_, window, cx| match res {
                                        Ok(text) => {
                                            let cp = text.clone();
                                            crate::prompt::show(
                                                "OCR Extracted Text",
                                                Some(if text.trim().is_empty() { "(No text detected)".into() } else { text }),
                                                None,
                                                vec![
                                                    crate::prompt::Button::new("Copy Text", crate::prompt::Kind::Primary, move |_, _, cx| {
                                                        cx.write_to_clipboard(ClipboardItem::new_string(cp.clone()));
                                                        Ok(())
                                                    }),
                                                    crate::prompt::Button::cancel(),
                                                ],
                                                window,
                                                cx,
                                            );
                                        }
                                        Err(e) => {
                                            crate::prompt::show(
                                                "OCR Unavailable",
                                                Some(format!("{e}\n\nPlace tesseract.exe in <app>\\tools\\ or install it in Settings › Extra Feature › Additional Tools.")),
                                                None,
                                                vec![crate::prompt::Button::cancel()],
                                                window,
                                                cx,
                                            );
                                        }
                                    });
                                })
                                .detach();
                            }
                            ImageAction::ToggleMetadata => {
                                if let Some(s) = v.image_state.as_mut() {
                                    s.show_metadata_panel = !s.show_metadata_panel;
                                    cx.notify();
                                }
                            }
                            ImageAction::ShowShortcuts => {
                                crate::prompt::show(
                                    "Image Viewer Shortcuts",
                                    Some(
                                        "Navigation: ←/→ (or A/D), PageUp/PageDown, [/], Space, Backspace, Home/End, Mouse Back/Forward\n\
                                         Zoom: Wheel (or Ctrl+Wheel), +/-, 0/F/Escape (Fit), 1/2/3 (100/200/300%), Double-click (Fit ↔ 1:1)\n\
                                         Pan: Click & Drag when zoomed, Arrow/WASD when zoomed (Shift = 3×), Shift+Wheel, R (re-center)\n\
                                         Tools: L (rotate left), Shift+R (rotate right), H/V (flip), G (gallery), C (checker), ,/. (anim frames)\n\
                                         File: Ctrl+C (copy path), Delete (Recycle Bin & next)"
                                            .into(),
                                    ),
                                    None,
                                    vec![crate::prompt::Button::cancel()],
                                    window,
                                    cx,
                                );
                            }
                        }
                    },
                );
                div()
                    .id("iv-root")
                    .key_context("ImageViewer")
                    .size_full()
                    .track_focus(&fh)
                    .on_key_down(cx.listener(Self::on_image_key))
                    .capture_any_mouse_down(cx.listener(|v, _, window, cx| {
                        v.focus_handle.focus(window, cx);
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.step_sibling(-1);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|v, _, _, cx| {
                        if let Some(s) = v.image_state.as_mut() {
                            s.step_sibling(1);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(inner)
                    .into_any_element()
            }
            ToolKind::GitLog | ToolKind::GitHistory => {
                if let Some(gs) = self.git_state.as_mut() {
                    gs.ensure_loaded();
                }
                let gs = self.git_state.as_ref().unwrap();
                crate::folderanalyze::git_view::render_git_view(
                    gs,
                    &p,
                    cx,
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.git_state.as_mut() {
                            s.select_commit(idx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, fidx, cx| {
                        if let Some(s) = v.git_state.as_mut() {
                            s.select_changed_file(fidx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, mode, cx| {
                        if let Some(s) = v.git_state.as_mut() {
                            s.history_mode = mode;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.git_state.as_mut() {
                            s.reset_to_selected_revision();
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::AdvancedSearch => {
                let need_inputs = self.adv_search_state.as_ref().is_some_and(|s| s.name_input.is_none());
                if need_inputs {
                    use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
                    let n_inp = cx.new(|cx| InputState::new(window, cx).placeholder("Name, *.pdf, or ext:pdf size:>10mb dm:last7d jpg|png !draft…"));
                    let smi_inp = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
                    let sma_inp = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
                    let c_inp = cx.new(|cx| TextareaState::new(window, cx).rows(4).auto_grow(3, 12).placeholder("Text, multiple lines/patterns, or hex bytes (e.g. 89 50 4E 47)…"));
                    let t_inp = cx.new(|cx| InputState::new(window, cx).placeholder("Comma-separated tags…"));
                    let e_init = self.adv_search_state.as_ref().map(|s| s.query.excluded_patterns.clone()).unwrap_or_default();
                    let e_inp = cx.new(|cx| InputState::new(window, cx).placeholder(".git;node_modules;target;*.tmp").default_value(e_init));
                    let q_init = self.adv_search_state.as_ref().map(|s| s.query_text.clone()).unwrap_or_default();
                    let q_inp = cx.new(|cx| TextareaState::new(window, cx).rows(3).auto_grow(2, 8).placeholder("size > 10mb AND ext IN ('mp4', 'mkv') ORDER BY size DESC LIMIT 50").default_value(q_init));
                    let d_inp = cx.new(|cx| InputState::new(window, cx).placeholder("Search inside PDF, DOCX, XLSX, PPTX, EPUB, HTML, MD, code… (supports \"phrase\" !exclude)"));
                    let s1 = cx.subscribe_in(&n_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.name_text = val;
                                cx.notify();
                            }
                        }
                    });
                    let s_min = cx.subscribe_in(&smi_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let n = inp.read(cx).value().trim().parse::<u64>().unwrap_or(0);
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.size_min = n;
                                s.query.use_size = n > 0 || s.query.size_max > 0;
                                cx.notify();
                            }
                        }
                    });
                    let s_max = cx.subscribe_in(&sma_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let n = inp.read(cx).value().trim().parse::<u64>().unwrap_or(0);
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.size_max = n;
                                s.query.use_size = n > 0 || s.query.size_min > 0;
                                cx.notify();
                            }
                        }
                    });
                    let s2 = cx.subscribe_in(&c_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.use_contents = !val.is_empty();
                                s.query.content_text = val;
                                cx.notify();
                            }
                        }
                    });
                    let s3 = cx.subscribe_in(&t_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.use_tags = !val.is_empty();
                                s.query.tags_text = val;
                                cx.notify();
                            }
                        }
                    });
                    let s4 = cx.subscribe_in(&e_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query.use_excluded = !val.is_empty();
                                s.query.excluded_patterns = val;
                                cx.notify();
                            }
                        }
                    });
                    let s_q = cx.subscribe_in(&q_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.query_text = val;
                                cx.notify();
                            }
                        }
                    });
                    let s_d = cx.subscribe_in(&d_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.adv_search_state.as_mut() {
                                s.doc_query_text = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.adv_search_state.as_mut() {
                        s.name_input = Some(n_inp);
                        s.size_min_input = Some(smi_inp);
                        s.size_max_input = Some(sma_inp);
                        s.content_input = Some(c_inp);
                        s.tags_input = Some(t_inp);
                        s.excluded_input = Some(e_inp);
                        s.query_input = Some(q_inp);
                        s.doc_input = Some(d_inp);
                    }
                    self._adv_subs = vec![s1, s_min, s_max, s2, s3, s4, s_q, s_d];
                }
                let s = self.adv_search_state.as_ref().unwrap();
                crate::folderanalyze::adv_search_view::render_adv_search(
                    s,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.active_tab = tab;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.run();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            f(&mut st.query);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, vm, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.view_mode = vm;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, um, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.ui_mode = um;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, dc, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.doc_category = dc;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, hits, status, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.results = hits;
                            st.searched = true;
                            st.status = status;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.options_collapsed = !st.options_collapsed;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, method, dist, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            st.image_method = method;
                            st.image_max_distance = dist;
                            st.save_last();
                            if let Some(dir) = crate::settings::app_dir() {
                                let mut prefs = crate::folderanalyze::settings_page::AdvSearchPrefs::load(&dir);
                                prefs.default_image_method = format!("{method:?}");
                                prefs.image_max_distance = dist;
                                prefs.save(&dir);
                            }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(st) = v.adv_search_state.as_mut() {
                            f(st);
                            st.save_last();
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::BatchHash => {
                let need_verify = self.hash_state.as_ref().is_some_and(|s| s.verify_input.is_none());
                if need_verify {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Paste expected hash to verify…"));
                    let sub = cx.subscribe_in(&inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.hash_state.as_mut() {
                                s.verify_text = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.hash_state.as_mut() {
                        s.verify_input = Some(inp);
                    }
                    self._hash_verify_sub = Some(sub);
                }
                let still_running = self.hash_state.as_mut().is_some_and(|s| s.poll());
                if still_running {
                    self._hash_poll_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let hs = self.hash_state.as_ref().unwrap();
                crate::folderanalyze::hash_view::render_batch_hash(
                    hs,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.sub_tab = tab;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.sub_tab = crate::folderanalyze::hash_view::HashSubTab::Results;
                            s.start();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.toggle_pause();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.cancel();
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: true,
                            prompt: Some("Add files to Batch Hash".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.hash_state.as_mut() {
                                        for p in paths {
                                            if !s.inputs.contains(&p) {
                                                s.inputs.push(p);
                                            }
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: true,
                            prompt: Some("Add folders to Batch Hash".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.hash_state.as_mut() {
                                        for p in paths {
                                            if !s.inputs.contains(&p) {
                                                s.inputs.push(p);
                                            }
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    },
                    |v: &mut Self, cx| {
                        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            if let Some(s) = v.hash_state.as_mut() {
                                s.add_paths_from_text(&text);
                                cx.notify();
                            }
                        } else if let Some(s) = v.hash_state.as_mut() {
                            s.notice = Some("Clipboard has no text to import.".into());
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Import file list (.txt, .lst, .csv)".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await
                                && let Some(list_file) = paths.into_iter().next()
                            {
                                let content = std::fs::read_to_string(&list_file);
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.hash_state.as_mut() {
                                        match content {
                                            Ok(text) => s.add_paths_from_text(&text),
                                            Err(e) => s.notice = Some(format!("Failed to read list file: {e}")),
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            if idx < s.inputs.len() {
                                s.inputs.remove(idx);
                                cx.notify();
                            }
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.inputs.clear();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, algo, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.cfg.toggle_algo(algo);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, algos, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.cfg.algos = algos;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            f(&mut s.cfg);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.save_defaults();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, ext, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            s.export_file(ext);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.hash_state.as_mut() {
                            let txt = s.copy_all_text();
                            cx.write_to_clipboard(ClipboardItem::new_string(txt));
                            s.notice = Some("Copied all hashes to clipboard.".into());
                            cx.notify();
                        }
                    },
                    |v: &mut Self, val, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(val));
                        if let Some(s) = v.hash_state.as_mut() {
                            s.notice = Some("Copied hash to clipboard.".into());
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::TimeAttrs => {
                let need_inps = self.ta_state.as_ref().is_some_and(|s| s.modified_input.is_none());
                if need_inps {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let (m_init, c_init, a_init, sh_init) = self
                        .ta_state
                        .as_ref()
                        .map(|s| (s.modified_text.clone(), s.created_text.clone(), s.accessed_text.clone(), s.shift_text.clone()))
                        .unwrap_or_default();
                    let m_inp = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD HH:MM:SS").default_value(m_init));
                    let c_inp = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD HH:MM:SS").default_value(c_init));
                    let a_inp = cx.new(|cx| InputState::new(window, cx).placeholder("YYYY-MM-DD HH:MM:SS").default_value(a_init));
                    let sh_inp = cx.new(|cx| InputState::new(window, cx).placeholder("1").default_value(sh_init));
                    let s1 = cx.subscribe_in(&m_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.ta_state.as_mut() { s.modified_text = val; }
                        }
                    });
                    let s2 = cx.subscribe_in(&c_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.ta_state.as_mut() { s.created_text = val; }
                        }
                    });
                    let s3 = cx.subscribe_in(&a_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.ta_state.as_mut() { s.accessed_text = val; }
                        }
                    });
                    let s4 = cx.subscribe_in(&sh_inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.ta_state.as_mut() { s.shift_text = val; }
                        }
                    });
                    if let Some(s) = self.ta_state.as_mut() {
                        s.modified_input = Some(m_inp);
                        s.created_input = Some(c_inp);
                        s.accessed_input = Some(a_inp);
                        s.shift_input = Some(sh_inp);
                    }
                    self._ta_subs = vec![s1, s2, s3, s4];
                }
                let ts = self.ta_state.as_ref().unwrap();
                crate::folderanalyze::time_attrs_view::render_time_attrs(
                    ts,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.ta_state.as_mut() { s.sub_tab = tab; cx.notify(); }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.ta_state.as_mut() { f(s); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.ta_state.as_mut() { s.apply_all(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.ta_state.as_mut() { s.save_defaults(); cx.notify(); }
                    },
                    |v: &mut Self, window, cx| {
                        if let Some(s) = v.ta_state.as_mut() {
                            s.set_now_all();
                            let val = s.modified_text.clone();
                            if let Some(i) = s.modified_input.clone() { i.update(cx, |inp, cx| inp.set_value(val.clone(), window, cx)); }
                            if let Some(i) = s.created_input.clone() { i.update(cx, |inp, cx| inp.set_value(val.clone(), window, cx)); }
                            if let Some(i) = s.accessed_input.clone() { i.update(cx, |inp, cx| inp.set_value(val, window, cx)); }
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true, directories: false, multiple: true,
                            prompt: Some("Add files to Timestamps & Attributes".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.ta_state.as_mut() {
                                        for p in paths { if !s.inputs.contains(&p) { s.inputs.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false, directories: true, multiple: true,
                            prompt: Some("Add folders to Timestamps & Attributes".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.ta_state.as_mut() {
                                        for p in paths { if !s.inputs.contains(&p) { s.inputs.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                )
            }
            ToolKind::PermissionsReporter => {
                let need_f = self.perm_state.as_ref().is_some_and(|s| s.filter_input.is_none());
                if need_f {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Filter path / account / owner…"));
                    let sub = cx.subscribe_in(&inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.perm_state.as_mut() {
                                s.filter_text = val;
                                s.page = 0;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.perm_state.as_mut() {
                        s.filter_input = Some(inp);
                    }
                    self._perm_filter_sub = Some(sub);
                }
                let running = self.perm_state.as_mut().is_some_and(|s| s.poll());
                if running {
                    self._perm_poll_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let ps = self.perm_state.as_ref().unwrap();
                crate::folderanalyze::perm_view::render_perm_reporter(
                    ps,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.active_tab = tab; cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.start(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.cancel(); cx.notify(); }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false, directories: true, multiple: true,
                            prompt: Some("Add folders to Permissions Reporter".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.perm_state.as_mut() {
                                        for p in paths { if !s.dirs.contains(&p) { s.dirs.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.perm_state.as_mut() {
                            if idx < s.dirs.len() { s.dirs.remove(idx); cx.notify(); }
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.dirs.clear(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.export_csv(); cx.notify(); }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.selected_node = idx; cx.notify(); }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.perm_state.as_mut() {
                            if !s.expanded.remove(&idx) { s.expanded.insert(idx); }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, pg, cx| {
                        if let Some(s) = v.perm_state.as_mut() { s.page = pg; cx.notify(); }
                    },
                )
            }
            ToolKind::FolderMonitor => {
                let need_s = self.monitor_state.as_ref().is_some_and(|s| s.search_input.is_none());
                if need_s {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Filter events by path…"));
                    let sub = cx.subscribe_in(&inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.monitor_state.as_mut() {
                                s.search_text = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.monitor_state.as_mut() {
                        s.search_input = Some(inp);
                    }
                    self._mon_search_sub = Some(sub);
                }
                let running = self.monitor_state.as_mut().is_some_and(|s| s.poll());
                if running {
                    self._mon_poll_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let ms = self.monitor_state.as_ref().unwrap();
                crate::folderanalyze::monitor_view::render_folder_monitor(
                    ms,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.monitor_state.as_mut() { s.sub_tab = tab; cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.monitor_state.as_mut() {
                            if s.is_running() { s.stop(); } else { s.start(); }
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false, directories: true, multiple: true,
                            prompt: Some("Add folders to Folder Monitor".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.monitor_state.as_mut() {
                                        s.add_dirs(paths);
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.monitor_state.as_mut() { s.remove_dir(idx); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.monitor_state.as_mut() {
                            s.stop();
                            s.dirs.clear();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.monitor_state.as_mut() { s.events.clear(); cx.notify(); }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.monitor_state.as_mut() { s.filter = f; cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.monitor_state.as_mut() { s.export_csv(); cx.notify(); }
                    },
                )
            }
            ToolKind::FileOrganizer => {
                let busy = self.org_state.as_mut().is_some_and(|s| s.poll());
                if busy {
                    self._org_poll_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(160)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let os = self.org_state.as_ref().unwrap();
                crate::folderanalyze::smart_organizer_view::render_smart_organizer(
                    os,
                    &p,
                    cx,
                    |v: &mut Self, st, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.step = st; cx.notify(); }
                    },
                    |v: &mut Self, m, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.mode = m; cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.run_scan(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.run_analyze(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.apply_changes(); cx.notify(); }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true, directories: false, multiple: true,
                            prompt: Some("Add files to File Organizer".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.org_state.as_mut() {
                                        for p in paths { if !s.inputs.contains(&p) { s.inputs.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: false, directories: true, multiple: true,
                            prompt: Some("Add folders to File Organizer".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.org_state.as_mut() {
                                        for p in paths { if !s.inputs.contains(&p) { s.inputs.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.org_state.as_mut() {
                            if idx < s.inputs.len() { s.inputs.remove(idx); cx.notify(); }
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.org_state.as_mut() { s.inputs.clear(); cx.notify(); }
                    },
                    |v: &mut Self, key, cx| {
                        if let Some(s) = v.org_state.as_mut() {
                            if !s.expanded.remove(&key) { s.expanded.insert(key); }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.org_state.as_mut() {
                            if let Some(it) = s.items.get_mut(idx) { it.approved = !it.approved; cx.notify(); }
                        }
                    },
                    |v: &mut Self, val, cx| {
                        if let Some(s) = v.org_state.as_mut() {
                            for it in &mut s.items { it.approved = val; }
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::BulkCreate => {
                let need_inp = self.bc_state.as_ref().is_some_and(|s| s.input.is_none());
                if need_inp {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let inp = cx.new(|cx| InputState::new(window, cx).placeholder("Paste lines via button, or enter path (e.g. docs/ or notes/todo.txt)…"));
                    let sub = cx.subscribe_in(&inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.bc_state.as_mut() {
                                s.raw_text = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.bc_state.as_mut() {
                        s.input = Some(inp);
                    }
                    self._bc_sub = Some(sub);
                }
                let bs = self.bc_state.as_ref().unwrap();
                crate::folderanalyze::bulk_create_view::render_bulk_create(
                    bs,
                    &p,
                    cx,
                    |v: &mut Self, m, cx| {
                        if let Some(s) = v.bc_state.as_mut() { s.mode = m; cx.notify(); }
                    },
                    |v: &mut Self, window, cx| {
                        if let Some(txt) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            if let Some(s) = v.bc_state.as_mut() {
                                s.raw_text = txt.clone();
                                if let Some(inp) = s.input.clone() {
                                    inp.update(cx, |i, cx| i.set_value(txt, window, cx));
                                }
                                cx.notify();
                            }
                        }
                    },
                    |v: &mut Self, window, cx| {
                        if let Some(s) = v.bc_state.as_mut() {
                            s.raw_text.clear();
                            if let Some(inp) = s.input.clone() {
                                inp.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                            }
                            s.notice = None;
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.bc_state.as_mut() { s.create_all(); cx.notify(); }
                    },
                )
            }
            ToolKind::SplitCombine => {
                let need_p = self.sc_state.as_ref().is_some_and(|s| s.prefix_input.is_none());
                if need_p {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let init = self.sc_state.as_ref().map(|s| s.prefix_text.clone()).unwrap_or_default();
                    let inp = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. part_").default_value(init));
                    let sub = cx.subscribe_in(&inp, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(s) = v.sc_state.as_mut() {
                                s.prefix_text = val;
                                cx.notify();
                            }
                        }
                    });
                    if let Some(s) = self.sc_state.as_mut() {
                        s.prefix_input = Some(inp);
                    }
                    self._sc_prefix_sub = Some(sub);
                }
                let running = self.sc_state.as_mut().is_some_and(|s| s.poll());
                if running {
                    self._sc_poll_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }));
                }
                let ss = self.sc_state.as_ref().unwrap();
                crate::folderanalyze::split_combine_view::render_split_combine(
                    ss,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.sc_state.as_mut() { s.active_tab = tab; cx.notify(); }
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true, directories: false, multiple: false,
                            prompt: Some("Choose file to split".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await
                                && let Some(p) = paths.into_iter().next()
                            {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.sc_state.as_mut() { s.set_source(p); cx.notify(); }
                                });
                            }
                        }).detach();
                    },
                    |_v: &mut Self, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true, directories: false, multiple: true,
                            prompt: Some("Add part files to combine".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |v, cx| {
                                    if let Some(s) = v.sc_state.as_mut() {
                                        for p in paths { if !s.parts.contains(&p) { s.parts.push(p); } }
                                        cx.notify();
                                    }
                                });
                            }
                        }).detach();
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.sc_state.as_mut() { f(s); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.sc_state.as_mut() {
                            if s.active_tab == crate::folderanalyze::split_combine_view::SplitCombineTab::Split {
                                s.start_split();
                            } else {
                                s.start_combine();
                            }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.sc_state.as_mut() { s.cancel(); cx.notify(); }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.sc_state.as_mut() { s.save_defaults(); cx.notify(); }
                    },
                )
            }
            ToolKind::NtfsTools => {
                if let Some(ns) = self.ntfs_state.as_mut() {
                    ns.ensure_loaded();
                }
                if self.ntfs_state.as_ref().is_some_and(|ns| ns.scanning) {
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(180)).await;
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                let ns = self.ntfs_state.as_ref().unwrap();
                crate::folderanalyze::ntfs_tools_view::render_ntfs_tools(
                    ns,
                    &p,
                    cx,
                    |v: &mut Self, tab, cx| {
                        if let Some(s) = v.ntfs_state.as_mut() {
                            s.active_tab = tab;
                            s.ensure_loaded();
                            cx.notify();
                        }
                    },
                    |v: &mut Self, cx| {
                        if let Some(s) = v.ntfs_state.as_mut() {
                            match s.active_tab {
                                crate::folderanalyze::ntfs_tools_view::NtfsTab::Streams => s.reload_streams(),
                                crate::folderanalyze::ntfs_tools_view::NtfsTab::UsnJournal => s.reload_usn(),
                                crate::folderanalyze::ntfs_tools_view::NtfsTab::VolumeInfo => s.reload_volume(),
                                crate::folderanalyze::ntfs_tools_view::NtfsTab::Fragmentation => s.start_frag_scan(),
                                crate::folderanalyze::ntfs_tools_view::NtfsTab::BadSectors => s.start_bad_sector_scan(),
                            }
                            cx.notify();
                        }
                    },
                    |v: &mut Self, idx, cx| {
                        if let Some(s) = v.ntfs_state.as_mut() {
                            s.unblock_at(idx);
                            cx.notify();
                        }
                    },
                    |v: &mut Self, f, cx| {
                        if let Some(s) = v.ntfs_state.as_mut() {
                            f(s);
                            cx.notify();
                        }
                    },
                    |_v: &mut Self, pick_dir, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: !pick_dir,
                            directories: pick_dir,
                            multiple: !pick_dir,
                            prompt: Some(if pick_dir { "Pick folder to scan".into() } else { "Pick file(s) to scan".into() }),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                if !paths.is_empty() {
                                    let _ = this.update(cx, |v, cx| {
                                        if let Some(s) = v.ntfs_state.as_mut() {
                                            s.target = paths[0].clone();
                                            s.batch_targets = paths;
                                            s.frag_loaded = false;
                                            s.bad_loaded = false;
                                            s.ensure_loaded();
                                            cx.notify();
                                        }
                                    });
                                }
                            }
                        })
                        .detach();
                    },
                )
            }
            ToolKind::TimeMachine => {
                if let Some(ts) = self.tm_state.as_mut() { ts.ensure_loaded(); }
                let ts = self.tm_state.as_ref().unwrap();
                crate::folderanalyze::time_machine_view::render_time_machine(
                    ts, &p, cx,
                    |v: &mut Self, cx| { if let Some(s) = v.tm_state.as_mut() { s.refresh(); cx.notify(); } },
                    |v: &mut Self, idx, cx| { if let Some(s) = v.tm_state.as_mut() { s.select(idx); cx.notify(); } },
                    |v: &mut Self, idx, cx| { if let Some(s) = v.tm_state.as_mut() { s.restore_beside(idx); cx.notify(); } },
                )
            }
            ToolKind::HexViewer => {
                if let Some(hs) = self.hex_state.as_mut() { hs.ensure_loaded(); }
                let hs = self.hex_state.as_ref().unwrap();
                crate::folderanalyze::hex_view::render_hex_view(
                    hs, &p, cx,
                    |v: &mut Self, pg, cx| { if let Some(s) = v.hex_state.as_mut() { s.set_page(pg); cx.notify(); } },
                )
            }
            ToolKind::Timeline => {
                if let Some(ts) = self.tl_state.as_mut() { ts.ensure_loaded(); }
                let ts = self.tl_state.as_ref().unwrap();
                crate::folderanalyze::timeline_view::render_timeline(
                    ts, &p, cx,
                    |v: &mut Self, f, cx| { if let Some(s) = v.tl_state.as_mut() { s.filter_kind = f; cx.notify(); } },
                    |v: &mut Self, cx| { if let Some(s) = v.tl_state.as_mut() { s.reload(); cx.notify(); } },
                    |v: &mut Self, cx| { if let Some(s) = v.tl_state.as_mut() { s.export_csv(); cx.notify(); } },
                )
            }
            ToolKind::QuickTriage => {
                if let Some(qs) = self.qt_state.as_mut() { qs.ensure_loaded(); }
                let qs = self.qt_state.as_ref().unwrap();
                crate::folderanalyze::triage_view::render_quick_triage(qs, &p, cx)
            }
            ToolKind::FileLocker => {
                if let Some(fs) = self.fl_state.as_mut() { fs.ensure_loaded(); }
                let fs = self.fl_state.as_ref().unwrap();
                crate::folderanalyze::file_locker_view::render_file_locker(
                    fs, &p, cx,
                    |v: &mut Self, cx| { if let Some(s) = v.fl_state.as_mut() { s.scan(); cx.notify(); } },
                    |v: &mut Self, pid, cx| { if let Some(s) = v.fl_state.as_mut() { s.end_pid(pid); cx.notify(); } },
                )
            }
            ToolKind::AdvancedRename => {
                let need_inputs = self.adv_rename_state.as_ref().is_some_and(|s| s.input_a.is_none());
                if need_inputs {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let ia = cx.new(|cx| InputState::new(window, cx));
                    let ib = cx.new(|cx| InputState::new(window, cx));
                    let ic = cx.new(|cx| InputState::new(window, cx));
                    let sub_a = cx.subscribe_in(&ia, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(st) = v.adv_rename_state.as_mut() {
                                st.apply_input_edit(0, val);
                                cx.notify();
                            }
                        }
                    });
                    let sub_b = cx.subscribe_in(&ib, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(st) = v.adv_rename_state.as_mut() {
                                st.apply_input_edit(1, val);
                                cx.notify();
                            }
                        }
                    });
                    let sub_c = cx.subscribe_in(&ic, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(st) = v.adv_rename_state.as_mut() {
                                st.apply_input_edit(2, val);
                                cx.notify();
                            }
                        }
                    });
                    self._ar_subs = vec![sub_a, sub_b, sub_c];
                    if let Some(st) = self.adv_rename_state.as_mut() {
                        st.input_a = Some(ia);
                        st.input_b = Some(ib);
                        st.input_c = Some(ic);
                    }
                }
                let need_sync = self.adv_rename_state.as_ref().is_some_and(|s| s.inputs_synced_step != Some(s.selected_step));
                if need_sync {
                    if let Some(st) = self.adv_rename_state.as_mut() {
                        let (va, vb, vc) = st.input_values_for_selected();
                        let (ia, ib, ic) = (st.input_a.clone(), st.input_b.clone(), st.input_c.clone());
                        st.inputs_synced_step = Some(st.selected_step);
                        if let Some(a) = ia { a.update(cx, |s, cx| s.set_value(va, window, cx)); }
                        if let Some(b) = ib { b.update(cx, |s, cx| s.set_value(vb, window, cx)); }
                        if let Some(c) = ic { c.update(cx, |s, cx| s.set_value(vc, window, cx)); }
                    }
                }
                let s = self.adv_rename_state.as_ref().unwrap();
                crate::folderanalyze::adv_rename_view::render_adv_rename(
                    s, &p, cx,
                    |v: &mut Self, f, cx| {
                        if let Some(st) = v.adv_rename_state.as_mut() {
                            f(st);
                            cx.notify();
                        }
                    },
                )
            }
            ToolKind::ClipboardCatcher => {
                let need_inputs = self.cc_state.as_ref().is_some_and(|s| s.search_input.is_none());
                if need_inputs {
                    use gpui_kit::component::input::{InputEvent, InputState};
                    let si = cx.new(|cx| InputState::new(window, cx).placeholder("Search history, tag, app…"));
                    let ti = cx.new(|cx| InputState::new(window, cx).placeholder("tag1, tag2"));
                    let sub_s = cx.subscribe_in(&si, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(st) = v.cc_state.as_mut() {
                                st.search = val;
                                cx.notify();
                            }
                        }
                    });
                    let sub_t = cx.subscribe_in(&ti, window, |v: &mut Self, inp, ev: &InputEvent, _, cx| {
                        if matches!(ev, InputEvent::Change) {
                            let val = inp.read(cx).value().to_string();
                            if let Some(st) = v.cc_state.as_mut() {
                                st.set_active_tags(&val);
                                cx.notify();
                            }
                        }
                    });
                    if let Some(st) = self.cc_state.as_mut() {
                        st.search_input = Some(si);
                        st.tag_input = Some(ti);
                    }
                    self._cc_subs.extend([sub_s, sub_t]);
                }
                let need_sync = self.cc_state.as_ref().is_some_and(|s| s.tag_synced_id != s.active_id);
                if need_sync {
                    if let Some(st) = self.cc_state.as_mut() {
                        let tags_s = st
                            .active_id
                            .as_ref()
                            .and_then(|aid| st.entries.iter().find(|e| &e.id == aid))
                            .map(|e| e.tags.join(", "))
                            .unwrap_or_default();
                        let ti = st.tag_input.clone();
                        st.tag_synced_id = st.active_id.clone();
                        if let Some(t) = ti {
                            t.update(cx, |s, cx| s.set_value(tags_s, window, cx));
                        }
                    }
                }
                let s = self.cc_state.as_ref().unwrap();
                crate::folderanalyze::clipboard_catcher_view::render_clipboard_catcher(
                    s,
                    &p,
                    cx,
                    |v: &mut Self, f, cx| {
                        if let Some(st) = v.cc_state.as_mut() {
                            f(st);
                            cx.notify();
                        }
                    },
                )
            }
        }
    }
}
