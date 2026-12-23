//! "New › Folders from a list…": a box for names, one per line, that makes a folder of each (issue 2428: "create multiple folders
//! ... one name per line, that way you can create folder names with spacing").

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rf_core::rename::RenameError;

use crate::prompt::{Body, Button, Kind};
use crate::t;
use crate::theme::{self, Palette};

/// Why a list of lines makes no folders.
#[derive(Debug, PartialEq)]
pub(crate) enum ListError {
    /// No line has a name in it.
    Empty,
    /// This line (as typed, without its edges) is no folder name Windows takes.
    Bad(String, RenameError),
}

/// The folder names a text stands for: one per line, a line's edges trimmed, empty lines left out, and a name given twice (Windows'
/// names ignore case) made once. The first line that is no name stops it, so that nothing is made from a list with a mistake in it.
/// Pure.
pub(crate) fn names_from_text(text: &str) -> Result<Vec<String>, ListError> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        rf_core::rename::validate(name).map_err(|e| ListError::Bad(name.to_string(), e))?;
        let key = name.to_lowercase();
        if !names.iter().any(|n| n.to_lowercase() == key) {
            names.push(name.to_string());
        }
    }
    if names.is_empty() { Err(ListError::Empty) } else { Ok(names) }
}

fn say(e: &ListError) -> String {
    match e {
        ListError::Empty => t!("Her satıra bir klasör adı yazın.").to_string(),
        ListError::Bad(name, why) => format!("{name}: {why}"),
    }
}

/// The dialog's own box: a code-editor style multi-line text area with line numbers and import buttons.
struct Names {
    names: Entity<TextareaState>,
    note: Option<String>,
}

impl Render for Names {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let focused = self.names.read(cx).focus_handle(cx).is_focused(window);
        let text = self.names.read(cx).value().to_string();
        let line_count = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
        let display_lines = line_count.max(8).min(500);

        let btn = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.border)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .child(label)
        };

        let mut gutter = v_flex()
            .flex_shrink_0()
            .w(px(40.))
            .py_1p5()
            .pr_2()
            .pl_1()
            .items_end()
            .border_r_1()
            .border_color(p.divider)
            .bg(p.window_bg);
        for ln in 1..=display_lines {
            gutter = gutter.child(
                div()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .text_xs()
                    .text_color(p.text_tertiary)
                    .child(format!("{ln}")),
            );
        }

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .items_center()
                    .child(btn("nf-import-txt", "Import from .txt…").on_click(cx.listener(|this, _, window, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Select a .txt file with folder names".into()),
                        });
                        let inp = this.names.clone();
                        let me = cx.entity().downgrade();
                        cx.spawn_in(window, async move |_, cx| {
                            let Ok(Ok(Some(paths))) = rx.await else { return };
                            let Some(path) = paths.into_iter().next() else { return };
                            let path_read = path.clone();
                            let read = cx.background_executor().spawn(async move { std::fs::read_to_string(&path_read) }).await;
                            match read {
                                Ok(content) => {
                                    let count = content.lines().filter(|l| !l.trim().is_empty()).count();
                                    let _ = cx.update(|window, cx| {
                                        inp.update(cx, |s, cx| s.set_value(content, window, cx));
                                        let _ = me.update(cx, |this, cx| {
                                            this.note = Some(format!("Imported {count} line(s) from {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                                            cx.notify();
                                        });
                                    });
                                }
                                Err(e) => {
                                    let _ = me.update(cx, |this, cx| {
                                        this.note = Some(format!("Could not read file: {e}"));
                                        cx.notify();
                                    });
                                }
                            }
                        }).detach();
                    })))
                    .child(btn("nf-import-clip", "Import from Clipboard").on_click(cx.listener(|this, _, window, cx| {
                        let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) else {
                            this.note = Some("Clipboard has no text.".into());
                            cx.notify();
                            return;
                        };
                        let count = clip.lines().filter(|l| !l.trim().is_empty()).count();
                        this.names.update(cx, |s, cx| s.set_value(clip, window, cx));
                        this.note = Some(format!("Imported {count} line(s) from clipboard."));
                        cx.notify();
                    })))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .child(format!("{line_count} line(s)")),
                    ),
            )
            .child(
                h_flex()
                    .id("nf-editor-scroll")
                    .w_full()
                    .h(px(200.))
                    .overflow_hidden()
                    .overflow_y_scroll()
                    .items_start()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.content_bg)
                    .border_1()
                    .border_color(if focused { p.accent } else { p.border })
                    .child(gutter)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .child(crate::text_menu::textarea(&self.names).appearance(false)),
                    ),
            )
            .when_some(self.note.clone(), |d, msg| {
                d.child(div().text_xs().text_color(p.text_secondary).child(msg))
            })
    }
}

/// Opens the dialog for the folder `dir`; `done` is told when the folders are made (the list is read again).
pub(crate) fn show(dir: PathBuf, done: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) {
    let names: Rc<std::cell::RefCell<Option<Entity<TextareaState>>>> = Rc::default();
    let made = names.clone();
    let body: crate::prompt::MakeBody = Box::new(move |_submit, window, cx| {
        let state = cx.new(|cx| TextareaState::new(window, cx).rows(8).placeholder(t!("Her satıra bir ad")));
        let handle = state.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        *made.borrow_mut() = Some(state.clone());
        let view = cx.new(|_| Names { names: state.clone(), note: None });
        let (keys, enter) = (state.clone(), state);
        Body {
            view: view.into(),
            has_keys: Rc::new(move |window: &Window, cx: &App| keys.read(cx).focus_handle(cx).is_focused(window)),
            enter: Rc::new(move |_first: bool, window: &mut Window, cx: &mut App| {
                let handle = enter.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }),
        }
    });
    let shown = rf_core::history::display_name(&dir);
    let create = Button::new(t!("Oluştur"), Kind::Primary, move |_, _, cx| {
        let Some(state) = names.borrow().clone() else { return Ok(()) };
        let text = state.read(cx).value().to_string();
        let list = names_from_text(&text).map_err(|e| say(&e))?;
        make(dir.clone(), list, done.clone(), cx);
        Ok(())
    });
    crate::prompt::show_form(t!("Listeden klasörler"), Some(t!("Klasörler burada oluşturulur: {dir}").replace("{dir}", &shown)), body, vec![create, Button::cancel()], window, cx);
}

/// Makes the folders in `dir` on a worker (a name already taken gets " (2)", as New folder does), then one Ctrl+Z takes them all away.
fn make(dir: PathBuf, list: Vec<String>, done: Rc<dyn Fn(&mut App)>, cx: &mut App) {
    let made: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let (work_made, end_made) = (made.clone(), made);
    crate::status_center::start_with(
        cx,
        t!("Yeni klasörler").to_string(),
        move |_| {
            for name in &list {
                let path = rf_win::fileops::new_folder(&dir, name)?;
                work_made.lock().unwrap().push(path);
            }
            Ok(true)
        },
        Some(Box::new(move |_, cx| {
            let paths = std::mem::take(&mut *end_made.lock().unwrap());
            if !paths.is_empty() {
                crate::undo::push(crate::undo::UndoOp::CreatedAll { paths });
            }
            done(cx);
        })),
    );
}

#[cfg(test)]
mod tests {
    use super::{ListError, names_from_text};
    use rf_core::rename::RenameError;

    /// Issue 2428: one name per line, so a name may have spaces; the edges of a line and empty lines are no part of a name.
    #[test]
    fn each_line_is_a_name_with_its_spaces_and_without_its_edges() {
        assert_eq!(names_from_text("Photos 2026\n  Tax papers  \r\n\n\nReceipts\n"), Ok(vec!["Photos 2026".into(), "Tax papers".into(), "Receipts".into()]));
        assert_eq!(names_from_text("one"), Ok(vec!["one".into()]));
    }

    /// A name given twice is made once, whatever the case (Windows' names ignore it); the first spelling stays.
    #[test]
    fn a_name_given_twice_is_made_once() {
        assert_eq!(names_from_text("Music\nmusic\nMUSIC\nVideos"), Ok(vec!["Music".into(), "Videos".into()]));
    }

    /// Nothing is made from a list with a name Windows refuses; the answer names the line.
    #[test]
    fn a_list_with_a_bad_name_makes_nothing() {
        assert_eq!(names_from_text("fine\na/b\nalso fine"), Err(ListError::Bad("a/b".into(), RenameError::InvalidChars)));
        assert_eq!(names_from_text("CON"), Err(ListError::Bad("CON".into(), RenameError::Reserved)));
        assert_eq!(names_from_text("dots..."), Err(ListError::Bad("dots...".into(), RenameError::TrailingDotSpace)));
    }

    #[test]
    fn a_list_without_a_name_is_empty() {
        assert_eq!(names_from_text(""), Err(ListError::Empty));
        assert_eq!(names_from_text("  \n\t\n"), Err(ListError::Empty));
    }
}
