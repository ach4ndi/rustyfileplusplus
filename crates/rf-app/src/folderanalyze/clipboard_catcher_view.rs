//! Clipboard Catcher tool tab UI.
//! Opt-in (disabled by default via `ClipboardPrefs::enabled == false`).
//! Features: background sequence-number capture (text/URL/code/files/images), search & filter chips,
//! multi-select save to folder, copy back to Windows clipboard, pin/tags, secret masking,
//! offline text transforms, and Clear Unpinned / Clear All.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::clipboard_catcher::{
    self, ClipKind, ClipboardEntry, ClipboardPrefs, PasteSpecialPrefs, TextTransform,
};

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipFilter {
    #[default]
    All,
    Text,
    Url,
    Code,
    Files,
    Image,
    Pinned,
    Tagged,
}

pub struct ClipboardCatcherState {
    pub cfg_dir: Option<PathBuf>,
    pub prefs: ClipboardPrefs,
    pub ps_prefs: PasteSpecialPrefs,
    pub entries: Vec<ClipboardEntry>,
    pub selected_ids: BTreeSet<String>,
    pub active_id: Option<String>,
    pub filter: ClipFilter,
    pub search: String,
    pub search_input: Option<Entity<InputState>>,
    pub tag_input: Option<Entity<InputState>>,
    pub tag_synced_id: Option<String>,
    pub revealed_ids: BTreeSet<String>,
    pub last_seq: u32,
    pub skip_next_seq: bool,
    pub status: String,
    pub list_scroll: ScrollHandle,
    pub preview_scroll: ScrollHandle,
}

impl ClipboardCatcherState {
    pub fn new(cfg_dir: Option<PathBuf>) -> Self {
        let prefs = cfg_dir.as_deref().map(ClipboardPrefs::load).unwrap_or_default();
        let ps_prefs = cfg_dir.as_deref().map(PasteSpecialPrefs::load).unwrap_or_default();
        let entries = if prefs.persist_history {
            cfg_dir.as_deref().map(clipboard_catcher::load_history).unwrap_or_default()
        } else {
            Vec::new()
        };
        let active_id = entries.first().map(|e| e.id.clone());
        let status = if prefs.enabled {
            format!("Ready · {} item(s)", entries.len())
        } else {
            "Clipboard Catcher is disabled (toggle Enabled above or in Settings)".into()
        };
        Self {
            cfg_dir,
            prefs,
            ps_prefs,
            entries,
            selected_ids: BTreeSet::new(),
            active_id,
            filter: ClipFilter::All,
            search: String::new(),
            search_input: None,
            tag_input: None,
            tag_synced_id: None,
            revealed_ids: BTreeSet::new(),
            last_seq: rf_win::clipboard::sequence(),
            skip_next_seq: false,
            status,
            list_scroll: ScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
        }
    }

    pub fn reload_prefs(&mut self) {
        if let Some(dir) = &self.cfg_dir {
            self.prefs = ClipboardPrefs::load(dir);
            self.ps_prefs = PasteSpecialPrefs::load(dir);
        }
    }

    pub fn save_prefs(&self) {
        if let Some(dir) = &self.cfg_dir {
            let _ = self.prefs.save(dir);
        }
        crate::background::refresh_tray_labels();
    }

    pub fn persist_history(&self) {
        if self.prefs.persist_history {
            if let Some(dir) = &self.cfg_dir {
                let _ = clipboard_catcher::save_history(dir, &self.entries);
            }
        }
    }

    pub fn push_captured(&mut self, entry: ClipboardEntry) {
        let id = entry.id.clone();
        clipboard_catcher::push_entry(&mut self.entries, entry, self.prefs.max_items, self.prefs.dedupe_consecutive);
        if self.active_id.is_none() {
            self.active_id = Some(id);
        }
        self.persist_history();
        self.status = format!("Captured · {} item(s)", self.entries.len());
    }

    pub fn filtered_entries(&self) -> Vec<&ClipboardEntry> {
        let q = self.search.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|e| match self.filter {
                ClipFilter::All => true,
                ClipFilter::Text => e.kind == ClipKind::Text,
                ClipFilter::Url => e.kind == ClipKind::Url,
                ClipFilter::Code => e.kind == ClipKind::Code,
                ClipFilter::Files => e.kind == ClipKind::FileList,
                ClipFilter::Image => e.kind == ClipKind::Image,
                ClipFilter::Pinned => e.pinned,
                ClipFilter::Tagged => !e.tags.is_empty(),
            })
            .filter(|e| {
                if q.is_empty() {
                    return true;
                }
                e.text.to_ascii_lowercase().contains(&q)
                    || e.source_app.to_ascii_lowercase().contains(&q)
                    || e.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn clear_unpinned(&mut self) {
        let removed_imgs: Vec<String> = self
            .entries
            .iter()
            .filter(|e| !e.pinned)
            .filter_map(|e| e.image_file.clone())
            .collect();
        self.entries.retain(|e| e.pinned);
        self.selected_ids.retain(|id| self.entries.iter().any(|e| &e.id == id));
        if let Some(aid) = &self.active_id {
            if !self.entries.iter().any(|e| &e.id == aid) {
                self.active_id = self.entries.first().map(|e| e.id.clone());
            }
        }
        if let Some(dir) = &self.cfg_dir {
            let img_dir = clipboard_catcher::image_cache_dir(dir);
            for f in removed_imgs {
                let _ = std::fs::remove_file(img_dir.join(f));
            }
        }
        self.persist_history();
        self.status = format!("Cleared unpinned · {} pinned item(s) kept", self.entries.len());
    }

    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.selected_ids.clear();
        self.active_id = None;
        self.revealed_ids.clear();
        if let Some(dir) = &self.cfg_dir {
            let _ = std::fs::remove_file(clipboard_catcher::history_path(dir));
            let _ = std::fs::remove_dir_all(clipboard_catcher::image_cache_dir(dir));
        }
        self.status = "Cleared all clipboard history & cached images".into();
    }

    pub fn apply_transform(&mut self, op: TextTransform) {
        let Some(aid) = self.active_id.clone() else { return };
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == aid) {
            if e.kind == ClipKind::Image {
                return;
            }
            e.text = clipboard_catcher::transform_text(&e.text, op);
            e.hash = clipboard_catcher::fnv1a_hash(e.text.as_bytes());
            self.persist_history();
            self.status = "Applied text transform".into();
        }
    }

    pub fn set_active_tags(&mut self, raw: &str) {
        let Some(aid) = self.active_id.clone() else { return };
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == aid) {
            e.tags = raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            self.persist_history();
        }
    }
}

pub fn render_clipboard_catcher<V: 'static>(
    state: &ClipboardCatcherState,
    p: &Palette,
    cx: &mut Context<V>,
    mutate: impl Fn(&mut V, Box<dyn FnOnce(&mut ClipboardCatcherState)>, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let mut_toggle = mutate.clone();
    let enable_chip = div()
        .id("cc-toggle-en")
        .px_2p5()
        .py_0p5()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(if state.prefs.enabled { rgb(0x22c55e).into() } else { p.divider })
        .bg(if state.prefs.enabled { rgba(0x22c55e22).into() } else { p.pressed })
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(if state.prefs.enabled { rgb(0x22c55e).into() } else { p.text_secondary })
        .cursor_pointer()
        .on_click(cx.listener(move |v, _, _, cx| {
            mut_toggle(
                v,
                Box::new(|st| {
                    st.prefs.enabled = !st.prefs.enabled;
                    st.save_prefs();
                    st.last_seq = rf_win::clipboard::sequence();
                    st.status = if st.prefs.enabled {
                        "Enabled · watching clipboard".into()
                    } else {
                        "Disabled · not capturing".into()
                    };
                }),
                cx,
            );
        }))
        .child(if state.prefs.enabled { "● Enabled" } else { "○ Disabled" });

    let chip = |id: &'static str, label: &'static str, val: ClipFilter, cx: &mut Context<V>| {
        let on = state.filter == val;
        let m = mutate.clone();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| m(v, Box::new(move |st| st.filter = val), cx)))
            .child(label)
    };

    let toolbar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .flex_wrap()
        .border_b_1()
        .border_color(p.divider)
        .child(enable_chip)
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
        .when_some(state.search_input.clone(), |d, inp| {
            d.child(div().w(px(200.)).child(Input::new(&inp).cleanable(true)))
        })
        .child(chip("cc-f-all", "All", ClipFilter::All, cx))
        .child(chip("cc-f-txt", "Text", ClipFilter::Text, cx))
        .child(chip("cc-f-url", "URL", ClipFilter::Url, cx))
        .child(chip("cc-f-code", "Code", ClipFilter::Code, cx))
        .child(chip("cc-f-files", "Files", ClipFilter::Files, cx))
        .child(chip("cc-f-img", "Images", ClipFilter::Image, cx))
        .child(chip("cc-f-pin", "Pinned", ClipFilter::Pinned, cx))
        .child(chip("cc-f-tag", "Tagged", ClipFilter::Tagged, cx));

    let btn = |id: &'static str, label: String, enabled: bool, on_click: Box<dyn Fn(&mut V, &mut Context<V>)>, cx: &mut Context<V>| {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(if enabled { p.text } else { p.text_tertiary })
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| {
                if enabled {
                    on_click(v, cx);
                }
            }))
            .child(label)
    };

    let filtered = state.filtered_entries();
    let sel_count = state.selected_ids.len();
    let active_entry = state.active_id.as_ref().and_then(|aid| state.entries.iter().find(|e| &e.id == aid)).cloned();
    let has_active = active_entry.is_some();

    let m_copy = mutate.clone();
    let active_for_copy = active_entry.clone();
    let cfg_for_copy = state.cfg_dir.clone();
    let copy_btn = btn(
        "cc-act-copy",
        "Copy to Clipboard".into(),
        has_active,
        Box::new(move |v, cx| {
            let Some(entry) = active_for_copy.clone() else { return };
            match entry.kind {
                ClipKind::FileList => {
                    let paths: Vec<PathBuf> = entry.text.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect();
                    rf_win::sta::run_clipboard(move |owner| {
                        let _ = rf_win::clipboard::set_files(owner, &paths, rf_win::fileops::Transfer::Copy);
                    });
                }
                ClipKind::Image => {
                    if let (Some(dir), Some(fname)) = (&cfg_for_copy, &entry.image_file) {
                        let full = clipboard_catcher::image_cache_dir(dir).join(fname);
                        if let Ok(bytes) = std::fs::read(full) {
                            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::PNG, bytes)));
                        }
                    }
                }
                _ => {
                    cx.write_to_clipboard(ClipboardItem::new_string(entry.text.clone()));
                }
            }
            m_copy(
                v,
                Box::new(|st| {
                    st.skip_next_seq = true;
                    st.status = "Copied selected item to Windows clipboard".into();
                }),
                cx,
            );
        }),
        cx,
    );

    let m_save = mutate.clone();
    let entries_to_save: Vec<ClipboardEntry> = if !state.selected_ids.is_empty() {
        state.entries.iter().filter(|e| state.selected_ids.contains(&e.id)).cloned().collect()
    } else if let Some(ae) = &active_entry {
        vec![ae.clone()]
    } else {
        Vec::new()
    };
    let can_save = !entries_to_save.is_empty();
    let save_label = if !state.selected_ids.is_empty() {
        format!("Save Selected ({sel_count}) to Folder…")
    } else {
        "Save to Folder…".into()
    };
    let cfg_for_save = state.cfg_dir.clone();
    let ask_folder = state.prefs.save_ask_folder;
    let default_dir = state.prefs.save_default_dir.clone();
    let text_ext = state.prefs.save_text_ext.clone();
    let image_ext = if state.ps_prefs.share_image_format_with_catcher {
        state.ps_prefs.normalized_image_ext().to_string()
    } else {
        "png".into()
    };
    let image_quality = state.ps_prefs.image_quality.clamp(50, 100);

    let save_btn = btn(
        "cc-act-save",
        save_label,
        can_save,
        Box::new(move |v, cx| {
            let items = entries_to_save.clone();
            let cfg_c = cfg_for_save.clone();
            let txt_e = text_ext.clone();
            let img_e = image_ext.clone();
            let m_done = m_save.clone();
            let do_write = move |dest_dir: PathBuf, items: Vec<ClipboardEntry>, cfg_c: Option<PathBuf>, txt_e: String, img_e: String, q: u8| -> usize {
                let mut saved = 0usize;
                let _ = std::fs::create_dir_all(&dest_dir);
                for (i, item) in items.iter().enumerate() {
                    let fname = clipboard_catcher::save_filename(item, i, &txt_e, &img_e);
                    let dst = clipboard_catcher::unique_dest(&dest_dir, &fname);
                    match item.kind {
                        ClipKind::Image => {
                            if let (Some(cdir), Some(img_f)) = (&cfg_c, &item.image_file) {
                                let src = clipboard_catcher::image_cache_dir(cdir).join(img_f);
                                if let Ok(bytes) = std::fs::read(&src) {
                                    if img_e == "png" {
                                        if std::fs::write(&dst, bytes).is_ok() { saved += 1; }
                                    } else if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                        if img_e == "jpg" {
                                            if let Ok(mut f) = std::fs::File::create(&dst) {
                                                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, q);
                                                if enc.encode_image(&dyn_img.to_rgb8()).is_ok() { saved += 1; }
                                            }
                                        } else if dyn_img.save_with_format(&dst, image::ImageFormat::WebP).is_ok() {
                                            saved += 1;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {
                            if std::fs::write(&dst, &item.text).is_ok() { saved += 1; }
                        }
                    }
                }
                saved
            };

            if ask_folder || default_dir.trim().is_empty() {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(format!("Choose folder to save {} clipboard item(s)", items.len()).into()),
                });
                let m_done_c = m_done.clone();
                let v_weak = cx.entity().downgrade();
                cx.spawn(async move |_, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await {
                        if let Some(dir) = paths.into_iter().next() {
                            let dir_lbl = dir.display().to_string();
                            let n = cx.background_spawn(async move { do_write(dir, items, cfg_c, txt_e, img_e, image_quality) }).await;
                            let _ = v_weak.update(cx, |v, cx| {
                                m_done_c(v, Box::new(move |st| st.status = format!("Saved {n} item(s) to {dir_lbl}")), cx);
                            });
                        }
                    }
                }).detach();
            } else {
                let dir = PathBuf::from(default_dir.trim());
                let dir_lbl = dir.display().to_string();
                let v_weak = cx.entity().downgrade();
                let _ = v;
                cx.spawn(async move |_, cx| {
                    let n = cx.background_spawn(async move { do_write(dir, items, cfg_c, txt_e, img_e, image_quality) }).await;
                    let _ = v_weak.update(cx, |v, cx| {
                        m_done(v, Box::new(move |st| st.status = format!("Saved {n} item(s) to {dir_lbl}")), cx);
                    });
                }).detach();
            }
        }),
        cx,
    );

    let m_sel_all = mutate.clone();
    let all_ids: Vec<String> = filtered.iter().map(|e| e.id.clone()).collect();
    let sel_all_btn = btn(
        "cc-act-selall",
        "Select All".into(),
        !all_ids.is_empty(),
        Box::new(move |v, cx| {
            let ids = all_ids.clone();
            m_sel_all(v, Box::new(move |st| { for id in ids { st.selected_ids.insert(id); } }), cx);
        }),
        cx,
    );

    let m_sel_none = mutate.clone();
    let sel_none_btn = btn(
        "cc-act-selnone",
        "Clear Sel".into(),
        sel_count > 0,
        Box::new(move |v, cx| m_sel_none(v, Box::new(|st| st.selected_ids.clear()), cx)),
        cx,
    );

    let m_clr_unp = mutate.clone();
    let clr_unp_btn = btn(
        "cc-act-clrunp",
        "Clear Unpinned".into(),
        !state.entries.is_empty(),
        Box::new(move |v, cx| m_clr_unp(v, Box::new(|st| st.clear_unpinned()), cx)),
        cx,
    );

    let m_clr_all = mutate.clone();
    let clr_all_btn = btn(
        "cc-act-clrall",
        "Clear All".into(),
        !state.entries.is_empty(),
        Box::new(move |v, cx| m_clr_all(v, Box::new(|st| st.clear_all()), cx)),
        cx,
    );

    let action_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_1p5()
        .items_center()
        .flex_wrap()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(copy_btn)
        .child(save_btn)
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
        .child(sel_all_btn)
        .child(sel_none_btn)
        .child({
            let rows_csv: Vec<(String, String, String, String, bool)> = state
                .entries
                .iter()
                .map(|e| (e.kind.label().to_string(), e.source_app.clone(), e.tags.join(";"), e.text.clone(), e.pinned))
                .collect();
            let dir_csv = state.prefs.save_default_dir.clone();
            div()
                .id("cc-exp-csv")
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
                .on_click(cx.listener(move |_, _, _, _| {
                    let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
                    let mut csv = String::from("Kind,SourceApp,Tags,Pinned,Text\n");
                    for (k, app, tags, txt, pin) in &rows_csv {
                        csv.push_str(&format!("{},{},{},{pin},{}\n", esc(k), esc(app), esc(tags), esc(txt)));
                    }
                    let base = if !dir_csv.trim().is_empty() {
                        PathBuf::from(dir_csv.trim())
                    } else {
                        crate::settings::app_dir().unwrap_or_default()
                    };
                    let _ = std::fs::write(base.join("clipboard_history.csv"), csv);
                }))
                .child("Export CSV")
        })
        .child(div().flex_1())
        .child(clr_unp_btn)
        .child(clr_all_btn);

    let mut list = v_flex()
        .id("cc-list")
        .track_scroll(&state.list_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .p_1p5()
        .gap_1();

    for (i, e) in filtered.iter().enumerate() {
        let is_active = state.active_id.as_deref() == Some(e.id.as_str());
        let is_checked = state.selected_ids.contains(&e.id);
        let is_masked = e.is_secret && state.prefs.mask_secrets && !state.revealed_ids.contains(&e.id);
        let preview = if e.kind == ClipKind::Image {
            format!("[Image] {}", e.text)
        } else if is_masked {
            clipboard_catcher::mask_preview(&e.text, 28)
        } else {
            let line = e.text.lines().next().unwrap_or("");
            let chars: String = line.chars().take(90).collect();
            if line.chars().count() > 90 || e.text.contains('\n') {
                format!("{chars}…")
            } else {
                chars
            }
        };
        let badge_col = match e.kind {
            ClipKind::Url => rgb(0x60a5fa),
            ClipKind::Code => rgb(0xa855f7),
            ClipKind::FileList => rgb(0xf59e0b),
            ClipKind::Image => rgb(0x22c55e),
            ClipKind::Text => rgb(0x9ca3af),
        };
        let id_sel = e.id.clone();
        let id_chk = e.id.clone();
        let id_pin = e.id.clone();
        let id_ctx_pin = e.id.clone();
        let id_ctx_del = e.id.clone();
        let ctx_text = e.text.clone();
        let ctx_pinned = e.pinned;
        let weak_cc = cx.entity().downgrade();
        let m_row = mutate.clone();
        let m_chk = mutate.clone();
        let m_pin = mutate.clone();
        let m_ctx_pin = mutate.clone();
        let m_ctx_del = mutate.clone();
        let stamp = clipboard_catcher::format_timestamp_readable(e.captured_at);

        list = list.child(
            h_flex()
                .id(("cc-row", i))
                .w_full()
                .px_2()
                .py_1p5()
                .gap_2()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if is_active { p.accent } else { rgba(0x00000000).into() })
                .bg(if is_active { p.selection } else if is_checked { rgba(0x3b82f618).into() } else { p.pressed })
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                    use gpui_kit::assets::IconName as L;
                    let cp = ctx_text.clone();
                    let w1 = weak_cc.clone();
                    let w2 = weak_cc.clone();
                    let p1 = m_ctx_pin.clone();
                    let d1 = m_ctx_del.clone();
                    let idp = id_ctx_pin.clone();
                    let idd = id_ctx_del.clone();
                    let items = vec![
                        Item::action("Copy Text", MenuIcon::Lucide(L::Copy), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(cp.clone()));
                        }),
                        Item::action(if ctx_pinned { "Unpin" } else { "Pin" }, MenuIcon::Lucide(L::Pin), move |_, cx| {
                            let p_fn = p1.clone();
                            let id = idp.clone();
                            let _ = w1.update(cx, |v, cx| {
                                p_fn(v, Box::new(move |st| {
                                    if let Some(it) = st.entries.iter_mut().find(|x| x.id == id) {
                                        it.pinned = !it.pinned;
                                    }
                                    st.persist_history();
                                }), cx);
                            });
                        }),
                        Item::Separator,
                        Item::action("Delete", MenuIcon::Lucide(L::Trash), move |_, cx| {
                            let d_fn = d1.clone();
                            let id = idd.clone();
                            let _ = w2.update(cx, |v, cx| {
                                d_fn(v, Box::new(move |st| {
                                    st.entries.retain(|x| x.id != id);
                                    st.selected_ids.remove(&id);
                                    if st.active_id.as_deref() == Some(id.as_str()) {
                                        st.active_id = None;
                                    }
                                    st.persist_history();
                                }), cx);
                            });
                        }),
                    ];
                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                }))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let id = id_sel.clone();
                    m_row(v, Box::new(move |st| st.active_id = Some(id)), cx);
                }))
                .child(
                    div()
                        .id(("cc-chk", i))
                        .w(px(14.))
                        .h(px(14.))
                        .flex_shrink_0()
                        .rounded(px(3.))
                        .border_1()
                        .border_color(if is_checked { p.accent } else { p.divider })
                        .bg(if is_checked { p.accent } else { rgba(0x00000000).into() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.))
                        .text_color(rgb(0xffffff))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            let id = id_chk.clone();
                            m_chk(
                                v,
                                Box::new(move |st| {
                                    if !st.selected_ids.remove(&id) {
                                        st.selected_ids.insert(id);
                                    }
                                }),
                                cx,
                            );
                        }))
                        .child(if is_checked { "✓" } else { "" }),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .bg(rgba(0x00000033))
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(badge_col)
                        .flex_shrink_0()
                        .child(e.kind.label()),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(preview),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .text_size(px(10.))
                                .text_color(p.text_tertiary)
                                .child(stamp)
                                .when(!e.source_app.is_empty(), |d| d.child(e.source_app.clone()))
                                .when(!e.tags.is_empty(), |d| d.child(format!("#{}", e.tags.join(" #")))),
                        ),
                )
                .child(
                    div()
                        .id(("cc-pin", i))
                        .px_1()
                        .text_xs()
                        .text_color(if e.pinned { rgb(0xf59e0b).into() } else { p.text_tertiary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            let id = id_pin.clone();
                            m_pin(
                                v,
                                Box::new(move |st| {
                                    if let Some(it) = st.entries.iter_mut().find(|x| x.id == id) {
                                        it.pinned = !it.pinned;
                                    }
                                    st.persist_history();
                                }),
                                cx,
                            );
                        }))
                        .child(if e.pinned { "★" } else { "☆" }),
                ),
        );
    }

    let left_pane = div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .h_full()
        .overflow_hidden()
        .child(list)
        .child(
            gpui_kit::component::scroll::Scrollbar::vertical(&state.list_scroll)
                .id("cc-list-scroll")
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
        );

    let right_pane = if state.prefs.show_preview_pane {
        let content: AnyElement = if let Some(e) = &active_entry {
            let is_masked = e.is_secret && state.prefs.mask_secrets && !state.revealed_ids.contains(&e.id);
            let m_rev = mutate.clone();
            let id_rev = e.id.clone();

            let tf_btn = |id: &'static str, lbl: &'static str, op: TextTransform, cx: &mut Context<V>| {
                let m = mutate.clone();
                div()
                    .id(id)
                    .px_1p5()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .text_size(px(11.))
                    .text_color(p.text_secondary)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .on_click(cx.listener(move |v, _, _, cx| m(v, Box::new(move |st| st.apply_transform(op)), cx)))
                    .child(lbl)
            };

            let body_el: AnyElement = if e.kind == ClipKind::Image {
                if let (Some(dir), Some(fname)) = (&state.cfg_dir, &e.image_file) {
                    let full = clipboard_catcher::image_cache_dir(dir).join(fname);
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_2()
                        .child(img(full).size_full().object_fit(ObjectFit::Contain))
                        .into_any_element()
                } else {
                    div().p_3().text_xs().text_color(p.text_tertiary).child("Image file missing from cache").into_any_element()
                }
            } else {
                let shown = if is_masked { clipboard_catcher::mask_preview(&e.text, 64) } else { e.text.clone() };
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("cc-prev-txt")
                            .track_scroll(&state.preview_scroll)
                            .size_full()
                            .overflow_hidden()
                            .overflow_y_scroll()
                            .p_2()
                            .font_family("Consolas")
                            .text_xs()
                            .text_color(p.text)
                            .child(shown),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.preview_scroll)
                            .id("cc-prev-scroll")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    )
                    .into_any_element()
            };

            v_flex()
                .size_full()
                .overflow_hidden()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_2()
                        .py_1()
                        .gap_2()
                        .border_b_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(e.kind.label()))
                        .when(!e.source_app.is_empty(), |d| d.child(div().text_color(p.text_tertiary).child(e.source_app.clone())))
                        .child(div().flex_1())
                        .when(e.is_secret && state.prefs.mask_secrets, |d| {
                            d.child(
                                div()
                                    .id("cc-reveal")
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(theme::RADIUS_SM)
                                    .border_1()
                                    .border_color(p.divider)
                                    .cursor_pointer()
                                    .text_color(p.text)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        let id = id_rev.clone();
                                        m_rev(
                                            v,
                                            Box::new(move |st| {
                                                if !st.revealed_ids.remove(&id) {
                                                    st.revealed_ids.insert(id);
                                                }
                                            }),
                                            cx,
                                        );
                                    }))
                                    .child(if is_masked { "Reveal" } else { "Hide" }),
                            )
                        }),
                )
                .child(body_el)
                .when(e.kind != ClipKind::Image, |d| {
                    d.child(
                        h_flex()
                            .flex_shrink_0()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .flex_wrap()
                            .border_t_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(tf_btn("cc-tf-trim", "Trim", TextTransform::Trim, cx))
                            .child(tf_btn("cc-tf-ded", "Dedupe Lines", TextTransform::DedupeLines, cx))
                            .child(tf_btn("cc-tf-sort", "Sort A–Z", TextTransform::SortLines, cx))
                            .child(tf_btn("cc-tf-up", "UPPER", TextTransform::Uppercase, cx))
                            .child(tf_btn("cc-tf-lo", "lower", TextTransform::Lowercase, cx))
                            .child(tf_btn("cc-tf-bl", "Strip Blank", TextTransform::StripBlankLines, cx)),
                    )
                })
                .when_some(state.tag_input.clone(), |d, tinp| {
                    d.child(
                        h_flex()
                            .flex_shrink_0()
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .border_t_1()
                            .border_color(p.divider)
                            .child(div().text_xs().text_color(p.text_secondary).child("Tags:"))
                            .child(div().flex_1().child(Input::new(&tinp).cleanable(true))),
                    )
                })
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.text_tertiary)
                .child("Select a clipboard item to preview")
                .into_any_element()
        };

        Some(
            div()
                .w(px(360.))
                .flex_shrink_0()
                .h_full()
                .overflow_hidden()
                .border_l_1()
                .border_color(p.divider)
                .child(content),
        )
    } else {
        None
    };

    let status_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_3()
        .border_t_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .text_xs()
        .text_color(p.text_secondary)
        .child(state.status.clone())
        .child(div().flex_1())
        .child(format!("{} shown / {} total", filtered.len(), state.entries.len()))
        .when(sel_count > 0, |d| d.child(format!("{sel_count} selected")));

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(toolbar)
        .child(action_bar)
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(left_pane)
                .when_some(right_pane, |d, rp| d.child(rp)),
        )
        .child(status_bar)
        .into_any_element()
}
