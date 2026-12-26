//! Git Log / Graph tab & Git File History tab (Fork / GitKraken style).
//! Runs read-only `git` commands with CREATE_NO_WINDOW so no console flashes.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

#[cfg(windows)]
fn git_cmd() -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new("git");
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

#[cfg(not(windows))]
fn git_cmd() -> Command {
    Command::new("git")
}

/// Find the enclosing `.git` repository root for a file or folder.
pub fn find_repo_root(path: &Path) -> Option<PathBuf> {
    let start = if path.is_dir() { path } else { path.parent()? };
    let mut cur = Some(start);
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

#[derive(Clone, Debug)]
pub struct CommitRow {
    pub graph: String,
    pub refs: String,
    pub sha: String,
    pub short_sha: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

#[derive(Clone, Debug)]
pub struct ChangedFile {
    pub status: String,
    pub path: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryMode {
    #[default]
    Change,
    Content,
}

pub struct GitViewState {
    pub target: PathBuf,
    pub repo_root: Option<PathBuf>,
    pub is_file_history: bool,
    pub commits: Vec<CommitRow>,
    pub selected_commit: usize,
    pub changed_files: Vec<ChangedFile>,
    pub selected_file: usize,
    pub diff_text: String,
    pub content_text: String,
    pub history_mode: HistoryMode,
    pub loaded: bool,
    pub status_msg: Option<String>,
    pub error: Option<String>,
    pub top_scroll: ScrollHandle,
    pub diff_scroll: ScrollHandle,
}

impl GitViewState {
    pub fn new(target: PathBuf, is_file_history: bool) -> Self {
        let repo_root = find_repo_root(&target);
        Self {
            target,
            repo_root,
            is_file_history,
            commits: Vec::new(),
            selected_commit: 0,
            changed_files: Vec::new(),
            selected_file: 0,
            diff_text: String::new(),
            content_text: String::new(),
            history_mode: HistoryMode::Change,
            loaded: false,
            status_msg: None,
            error: None,
            top_scroll: ScrollHandle::new(),
            diff_scroll: ScrollHandle::new(),
        }
    }

    fn rel_target(&self) -> Option<String> {
        let root = self.repo_root.as_ref()?;
        let rel = self.target.strip_prefix(root).ok()?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    }

    pub fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let Some(root) = self.repo_root.clone() else {
            self.error = Some("This path is not inside a Git repository.".into());
            return;
        };
        let mut cmd = git_cmd();
        cmd.current_dir(&root);
        let sep = "\x1f";
        let fmt = format!("%H{sep}%h{sep}%an{sep}%ad{sep}%D{sep}%s");
        if self.is_file_history {
            let Some(rel) = self.rel_target() else {
                self.error = Some("Could not compute repository-relative file path.".into());
                return;
            };
            cmd.args(["log", "--follow", "-n", "200", "--date=format:%Y/%m/%d %H:%M:%S", &format!("--pretty=format:{fmt}"), "--", &rel]);
        } else {
            let git_prefs = crate::settings::app_dir()
            .as_deref()
            .map(crate::folderanalyze::settings_page::GitToolsPrefs::load)
            .unwrap_or_default();
        let mut args: Vec<&str> = vec!["log"];
        if git_prefs.show_graph {
            args.push("--graph");
        }
        let max_n = git_prefs.max_commits.to_string();
        args.push("--all");
        if git_prefs.max_commits > 0 {
            args.extend(["-n", &max_n]);
        }
        args.push("--date=format:%Y/%m/%d %H:%M:%S");
        let pretty = format!("--pretty=format:{fmt}");
        args.push(&pretty);
        cmd.args(args);
        }
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                self.commits.clear();
                for line in text.lines() {
                    let parts: Vec<&str> = line.split(sep).collect();
                    if parts.len() >= 6 {
                        let first = parts[0];
                        let (graph, sha) = match first.rfind(|c: char| !c.is_ascii_hexdigit()) {
                            Some(pos) => (first[..=pos].to_string(), first[pos + 1..].to_string()),
                            None => (String::new(), first.to_string()),
                        };
                        if sha.is_empty() {
                            continue;
                        }
                        self.commits.push(CommitRow {
                            graph,
                            sha,
                            short_sha: parts[1].to_string(),
                            author: parts[2].to_string(),
                            date: parts[3].to_string(),
                            refs: parts[4].to_string(),
                            subject: parts[5..].join(sep),
                        });
                    }
                }
                if self.commits.is_empty() {
                    self.error = Some("No commits found.".into());
                } else {
                    self.select_commit(0);
                }
            }
            Ok(out) => {
                self.error = Some(format!("git log failed: {}", String::from_utf8_lossy(&out.stderr)));
            }
            Err(e) => {
                self.error = Some(format!("Could not run git: {e}"));
            }
        }
    }

    pub fn select_commit(&mut self, idx: usize) {
        let Some(root) = self.repo_root.clone() else { return };
        let Some(commit) = self.commits.get(idx).cloned() else { return };
        self.selected_commit = idx;
        self.selected_file = 0;
        self.status_msg = None;

        if self.is_file_history {
            if let Some(rel) = self.rel_target() {
                self.diff_text = git_cmd()
                    .current_dir(&root)
                    .args(["show", "--format=", &commit.sha, "--", &rel])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default();
                self.content_text = git_cmd()
                    .current_dir(&root)
                    .args(["show", &format!("{}:{rel}", commit.sha)])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default();
            }
        } else {
            let out = git_cmd()
                .current_dir(&root)
                .args(["show", "--name-status", "--format=", &commit.sha])
                .output();
            self.changed_files.clear();
            if let Ok(o) = out {
                for line in String::from_utf8_lossy(&o.stdout).lines() {
                    let mut it = line.split('\t');
                    if let (Some(st), Some(fp)) = (it.next(), it.next()) {
                        self.changed_files.push(ChangedFile {
                            status: st.trim().to_string(),
                            path: fp.trim().to_string(),
                        });
                    }
                }
            }
            self.select_changed_file(0);
        }
    }

    pub fn select_changed_file(&mut self, idx: usize) {
        let Some(root) = self.repo_root.clone() else { return };
        let Some(commit) = self.commits.get(self.selected_commit).cloned() else { return };
        self.selected_file = idx;
        if let Some(f) = self.changed_files.get(idx) {
            self.diff_text = git_cmd()
                .current_dir(&root)
                .args(["show", "--format=", &commit.sha, "--", &f.path])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
        } else {
            self.diff_text.clear();
        }
    }

    pub fn reset_to_selected_revision(&mut self) {
        let (Some(root), Some(rel), Some(commit)) = (
            self.repo_root.clone(),
            self.rel_target(),
            self.commits.get(self.selected_commit).cloned(),
        ) else {
            return;
        };
        match git_cmd().current_dir(&root).args(["checkout", &commit.sha, "--", &rel]).output() {
            Ok(o) if o.status.success() => {
                self.status_msg = Some(format!("Reset {rel} to {}", commit.short_sha));
            }
            Ok(o) => {
                self.status_msg = Some(format!("Reset failed: {}", String::from_utf8_lossy(&o.stderr)));
            }
            Err(e) => {
                self.status_msg = Some(format!("Could not run git: {e}"));
            }
        }
    }
}

fn render_diff_lines(text: &str, p: &Palette) -> Vec<AnyElement> {
    text.lines()
        .take(1500)
        .map(|line| {
            let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                (Some(rgba(0x1e462a88)), rgb(0x9be9a8))
            } else if line.starts_with('-') && !line.starts_with("---") {
                (Some(rgba(0x521d2388)), rgb(0xffa198))
            } else if line.starts_with("@@") {
                (Some(rgba(0x1f355266)), rgb(0x79c0ff))
            } else {
                (None, p.text_secondary.into())
            };
            div()
                .w_full()
                .px_2()
                .font_family("Consolas")
                .text_xs()
                .text_color(fg)
                .when_some(bg, |d, c| d.bg(c))
                .whitespace_nowrap()
                .child(line.to_string())
                .into_any_element()
        })
        .collect()
}

pub fn render_git_view<V: 'static>(
    state: &GitViewState,
    p: &Palette,
    cx: &mut Context<V>,
    on_commit: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_file: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_mode: impl Fn(&mut V, HistoryMode, &mut Context<V>) + 'static + Clone,
    on_reset: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    if let Some(err) = &state.error {
        return div().size_full().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element();
    }

    if state.is_file_history {
        // Pic 3: Left commit list | Right CHANGE/CONTENT toggle + diff/content + Reset button
        let mut left = v_flex()
            .id("gh-commits")
            .w(px(300.))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(p.divider)
            .p_1p5()
            .gap_1();
        for (i, c) in state.commits.iter().enumerate() {
            let on = i == state.selected_commit;
            let cb = on_commit.clone();
            left = left.child(
                v_flex()
                    .id(("gh-c", i))
                    .w_full()
                    .p_2()
                    .gap_0p5()
                    .rounded(theme::RADIUS_SM)
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.selection))
                    .when(!on, |d| d.hover(|s| s.bg(p.hover)))
                    .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                    .child(
                        h_flex()
                            .justify_between()
                            .text_xs()
                            .child(div().text_color(p.text_secondary).child(c.author.clone()))
                            .child(div().text_color(p.accent).child(c.short_sha.clone()))
                            .child(div().text_color(p.text_tertiary).child(c.date.clone())),
                    )
                    .child(div().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(c.subject.clone())),
            );
        }

        let cb_chg = on_mode.clone();
        let cb_cnt = on_mode.clone();
        let cb_rst = on_reset.clone();
        let mode_bar = h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1p5()
            .gap_2()
            .justify_center()
            .border_b_1()
            .border_color(p.divider)
            .child(
                div()
                    .id("gh-m-chg")
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .text_xs()
                    .cursor_pointer()
                    .when(state.history_mode == HistoryMode::Change, |d| d.bg(p.accent).text_color(rgb(0xffffff)))
                    .when(state.history_mode != HistoryMode::Change, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                    .on_click(cx.listener(move |v, _, _, cx| cb_chg(v, HistoryMode::Change, cx)))
                    .child("CHANGE"),
            )
            .child(
                div()
                    .id("gh-m-cnt")
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .text_xs()
                    .cursor_pointer()
                    .when(state.history_mode == HistoryMode::Content, |d| d.bg(p.accent).text_color(rgb(0xffffff)))
                    .when(state.history_mode != HistoryMode::Content, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                    .on_click(cx.listener(move |v, _, _, cx| cb_cnt(v, HistoryMode::Content, cx)))
                    .child("CONTENT"),
            );

        let right_body = v_flex()
            .id("gh-body")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .overflow_y_scroll()
            .p_2()
            .children(match state.history_mode {
                HistoryMode::Change => render_diff_lines(&state.diff_text, p),
                HistoryMode::Content => state
                    .content_text
                    .lines()
                    .enumerate()
                    .take(1500)
                    .map(|(ln, line)| {
                        h_flex()
                            .w_full()
                            .gap_2()
                            .px_2()
                            .font_family("Consolas")
                            .text_xs()
                            .child(div().w(px(38.)).flex_shrink_0().text_color(p.text_tertiary).child(format!("{}", ln + 1)))
                            .child(div().text_color(p.text).whitespace_nowrap().child(line.to_string()))
                            .into_any_element()
                    })
                    .collect(),
            });

        let footer = h_flex()
            .flex_shrink_0()
            .p_2()
            .gap_3()
            .items_center()
            .justify_center()
            .border_t_1()
            .border_color(p.divider)
            .child(
                div()
                    .id("gh-reset")
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.accent)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .on_click(cx.listener(move |v, _, _, cx| cb_rst(v, cx)))
                    .child("Reset to This Revision"),
            )
            .when_some(state.status_msg.clone(), |d, msg| d.child(div().text_xs().text_color(p.text_secondary).child(msg)));

        return h_flex()
            .size_full()
            .items_start()
            .overflow_hidden()
            .child(left)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(mode_bar)
                    .child(right_body)
                    .child(footer),
            )
            .into_any_element();
    }

    // Pic 2: Repo Git Log / Graph — Top commit graph table | Bottom split: changed files + diff
    let header = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .border_b_1()
        .border_color(p.divider)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_tertiary)
        .child(div().flex_1().child("GRAPH & SUBJECT"))
        .child(div().w(px(140.)).child("AUTHOR"))
        .child(div().w(px(90.)).child("SHA"))
        .child(div().w(px(150.)).child("COMMIT TIME"));

    let mut top_list = v_flex()
        .id("gl-commits")
        .track_scroll(&state.top_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll();
    for (i, c) in state.commits.iter().enumerate() {
        let on = i == state.selected_commit;
        let cb = on_commit.clone();
        let sha_cp = c.short_sha.clone();
        let subj_cp = c.subject.clone();
        top_list = top_list.child(
            h_flex()
                .id(("gl-c", i))
                .w_full()
                .px_3()
                .py_0p5()
                .gap_2()
                .items_center()
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection))
                .when(!on, |d| d.hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                    use gpui_kit::assets::IconName as L;
                    let s1 = sha_cp.clone();
                    let s2 = subj_cp.clone();
                    let items = vec![
                        Item::action("Copy Commit SHA", MenuIcon::Lucide(L::Hash), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(s1.clone()));
                        }),
                        Item::action("Copy Commit Message", MenuIcon::Lucide(L::Copy), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(s2.clone()));
                        }),
                    ];
                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                }))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .overflow_hidden()
                        .child(div().font_family("Consolas").text_color(p.accent).child(c.graph.clone()))
                        .when(!c.refs.is_empty(), |d| {
                            d.child(div().px_1().rounded(px(3.)).bg(p.accent).text_color(rgb(0xffffff)).child(c.refs.clone()))
                        })
                        .child(div().text_color(p.text).whitespace_nowrap().overflow_hidden().child(c.subject.clone())),
                )
                .child(div().w(px(140.)).text_color(p.text_secondary).whitespace_nowrap().overflow_hidden().child(c.author.clone()))
                .child(div().w(px(90.)).font_family("Consolas").text_color(p.text_tertiary).child(c.short_sha.clone()))
                .child(div().w(px(150.)).text_color(p.text_tertiary).child(c.date.clone())),
        );
    }

    let mut files_pane = v_flex()
        .id("gl-files")
        .w(px(290.))
        .flex_shrink_0()
        .h_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(p.divider)
        .p_1p5()
        .gap_0p5();
    for (i, f) in state.changed_files.iter().enumerate() {
        let on = i == state.selected_file;
        let cb = on_file.clone();
        let f_rel = f.path.clone();
        let f_full = state.repo_root.clone().unwrap_or_default().join(&f.path);
        files_pane = files_pane.child(
            h_flex()
                .id(("gl-f", i))
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .rounded(theme::RADIUS_SM)
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection))
                .when(!on, |d| d.hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| cb(v, i, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                    use gpui_kit::assets::IconName as L;
                    let p_tab = f_full.clone();
                    let p_cp = f_rel.clone();
                    let items = vec![
                        Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                            crate::workspace::open_path_select_in_tab(p_tab.clone(), window, cx);
                        }),
                        Item::action("Copy Relative Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                        }),
                    ];
                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                }))
                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).w(px(18.)).child(f.status.clone()))
                .child(div().text_xs().text_color(p.text).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(f.path.clone())),
        );
    }

    let diff_pane = v_flex()
        .id("gl-diff")
        .track_scroll(&state.diff_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .p_2()
        .children(render_diff_lines(&state.diff_text, p));

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_hidden()
                .child(top_list)
                .child(
                    gpui_kit::component::scroll::Scrollbar::vertical(&state.top_scroll)
                        .id("gl-commits-scroll")
                        .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                ),
        )
        .child(
            h_flex()
                .h(px(280.))
                .flex_shrink_0()
                .w_full()
                .items_start()
                .border_t_1()
                .border_color(p.divider)
                .overflow_hidden()
                .child(files_pane)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(diff_pane)
                        .child(
                            gpui_kit::component::scroll::Scrollbar::vertical(&state.diff_scroll)
                                .id("gl-diff-scroll")
                                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                        ),
                ),
        )
        .into_any_element()
}
