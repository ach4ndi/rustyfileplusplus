//! Bulk Create Folders & Text Files from text lines (`ToolKind::BulkCreate`).
//! Opens in a new tab from the toolbar or folder background context menu.

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum BulkCreateMode {
    #[default]
    Auto,
    FoldersOnly,
    FilesOnly,
}

impl BulkCreateMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::FoldersOnly, Self::FilesOnly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (slash = folder)",
            Self::FoldersOnly => "Folders Only",
            Self::FilesOnly => "Text Files Only",
        }
    }
}

pub struct BulkCreateState {
    pub base_dir: PathBuf,
    pub mode: BulkCreateMode,
    pub raw_text: String,
    pub input: Option<Entity<InputState>>,
    pub notice: Option<String>,
    pub scroll: ScrollHandle,
}

impl BulkCreateState {
    pub fn new(base_dir: PathBuf) -> Self {
        let prefs = crate::settings::app_dir()
            .as_deref()
            .map(crate::folderanalyze::settings_page::BulkCreatePrefs::load)
            .unwrap_or_default();
        let mode = match prefs.default_mode.as_str() {
            "folders" => BulkCreateMode::FoldersOnly,
            "files" => BulkCreateMode::FilesOnly,
            _ => BulkCreateMode::Auto,
        };
        Self {
            base_dir,
            mode,
            raw_text: String::new(),
            input: None,
            notice: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn parsed_entries(&self) -> Vec<(bool, String)> {
        let mut out = Vec::new();
        for raw in self.raw_text.lines() {
            let line = raw.trim().trim_matches('"');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let is_dir = match self.mode {
                BulkCreateMode::FoldersOnly => true,
                BulkCreateMode::FilesOnly => false,
                BulkCreateMode::Auto => {
                    let has_slash_end = line.ends_with('/') || line.ends_with('\\');
                    let last = line.rsplit(['/', '\\']).next().unwrap_or(line);
                    has_slash_end || !last.contains('.')
                }
            };
            let clean = line.trim_end_matches(['/', '\\']).replace('/', std::path::MAIN_SEPARATOR_STR);
            if !clean.is_empty() {
                out.push((is_dir, clean));
            }
        }
        out
    }

    pub fn create_all(&mut self) {
        let entries = self.parsed_entries();
        if entries.is_empty() {
            self.notice = Some("Enter or paste at least one folder or filename line first.".into());
            return;
        }
        let mut folders = 0usize;
        let mut files = 0usize;
        let mut errors = 0usize;
        for (is_dir, rel) in entries {
            let target = self.base_dir.join(rel);
            if is_dir {
                match std::fs::create_dir_all(&target) {
                    Ok(_) => folders += 1,
                    Err(_) => errors += 1,
                }
            } else {
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if !Path::new(&target).exists() {
                    match std::fs::write(&target, b"") {
                        Ok(_) => files += 1,
                        Err(_) => errors += 1,
                    }
                }
            }
        }
        self.notice = Some(format!("Created {folders} folder(s), {files} file(s), {errors} error(s)."));
    }
}

pub fn render_bulk_create<V: 'static>(
    state: &BulkCreateState,
    p: &Palette,
    cx: &mut Context<V>,
    on_mode: impl Fn(&mut V, BulkCreateMode, &mut Context<V>) + 'static + Clone,
    on_paste: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static + Clone,
    on_clear: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static + Clone,
    on_create: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let entries = state.parsed_entries();
    let f_cnt = entries.iter().filter(|(d, _)| *d).count();
    let t_cnt = entries.len().saturating_sub(f_cnt);

    let mut mode_row = h_flex().gap_1p5().flex_wrap();
    for (i, m) in BulkCreateMode::ALL.into_iter().enumerate() {
        let on = state.mode == m;
        let cb = on_mode.clone();
        mode_row = mode_row.child(
            div()
                .id(("bc-md", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| cb(v, m, cx)))
                .child(m.label()),
        );
    }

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

    let cb_paste = on_paste.clone();
    let cb_clear = on_clear.clone();
    let cb_go = on_create.clone();

    let mut preview = v_flex().id("bc-prev").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().gap_0p5().p_2().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed);
    if entries.is_empty() {
        preview = preview.child(div().text_xs().text_color(p.text_tertiary).child("Example lines:\n  docs/\n  src/components/\n  README.md\n  notes/todo.txt"));
    } else {
        for (i, (is_dir, rel)) in entries.iter().enumerate() {
            preview = preview.child(
                h_flex()
                    .id(("bc-e", i))
                    .gap_2()
                    .text_xs()
                    .child(div().w(px(54.)).text_color(if *is_dir { p.accent } else { p.text_secondary }).child(if *is_dir { "[DIR]" } else { "[FILE]" }))
                    .child(div().text_color(p.text).child(rel.clone())),
            );
        }
    }

    v_flex()
        .size_full()
        .p_4()
        .gap_3()
        .overflow_hidden()
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Create Folders & Files in {}", state.base_dir.display())))
        .child(mode_row)
        .when_some(state.input.clone(), |d, inp| {
            let text = inp.read(cx).value().to_string();
            let line_count = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
            let mut gutter = v_flex()
                .flex_shrink_0()
                .w(px(36.))
                .py_1p5()
                .px_1()
                .items_end()
                .border_r_1()
                .border_color(p.divider)
                .bg(p.window_bg);
            for ln in 1..=line_count.min(200) {
                gutter = gutter.child(div().text_xs().text_color(p.text_tertiary).child(format!("{ln}")));
            }
            d.child(
                h_flex()
                    .id("bc-editor-scroll")
                    .w_full()
                    .min_h(px(160.))
                    .max_h(px(280.))
                    .overflow_hidden()
                    .overflow_y_scroll()
                    .items_start()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .child(gutter)
                    .child(div().flex_1().min_w_0().child(Input::new(&inp))),
            )
        })
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(btn("bc-paste", "Paste from Clipboard", false).on_click(cx.listener(move |v, _, w, cx| cb_paste(v, w, cx))))
                .child(btn("bc-clear", "Clear", false).on_click(cx.listener(move |v, _, w, cx| cb_clear(v, w, cx))))
                .child(div().flex_1())
                .child(div().text_xs().text_color(p.text_secondary).child(format!("{f_cnt} folder(s) · {t_cnt} file(s)")))
                .child(btn("bc-go", "Create All", true).on_click(cx.listener(move |v, _, _, cx| cb_go(v, cx)))),
        )
        .when_some(state.notice.clone(), |d, n| d.child(div().text_xs().text_color(p.accent).child(n)))
        .child(
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(preview).child(
                gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                    .id("bc-prev-scroll")
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
            ),
        )
        .into_any_element()
}
