//! Beyond Compare-style Folder & File Compare tab.
//! Dual aligned panes (Left: Name | Size | Modified ↔ Right: Name | Size | Modified),
//! filter chips (All | Diffs | Same | Left Only | Right Only), swap, refresh, and bottom log panel.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::format;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CompareFilter {
    #[default]
    All,
    Diffs,
    Same,
    NoOrphans,
    OnlyOrphans,
    LeftOnly,
    RightOnly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowDiff {
    Same,
    Different,
    LeftOnly,
    RightOnly,
}

#[derive(Clone, Debug)]
pub struct CompareSide {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub modified: String,
}

#[derive(Clone, Debug)]
pub struct CompareRow {
    pub rel_name: String,
    pub left: Option<CompareSide>,
    pub right: Option<CompareSide>,
    pub diff: RowDiff,
}

pub struct CompareState {
    pub left_path: PathBuf,
    pub right_path: PathBuf,
    pub filter: CompareFilter,
    pub rows: Vec<CompareRow>,
    pub log: Vec<String>,
    pub scroll: ScrollHandle,
}

impl CompareState {
    pub fn new(left: PathBuf, right: PathBuf) -> Self {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "User".into());
        let mut s = Self {
            left_path: left,
            right_path: right,
            filter: CompareFilter::All,
            rows: Vec::new(),
            log: vec![format!("Session started · User: {user}")],
            scroll: ScrollHandle::new(),
        };
        s.refresh();
        s
    }

    pub fn set_left(&mut self, path: PathBuf) {
        self.left_path = path;
        self.log.push(format!("Left set to: {}", self.left_path.display()));
        self.refresh();
    }

    pub fn set_right(&mut self, path: PathBuf) {
        self.right_path = path;
        self.log.push(format!("Right set to: {}", self.right_path.display()));
        self.refresh();
    }

    pub fn label(&self) -> String {
        let l = self.left_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.left_path.display().to_string());
        let r = self.right_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.right_path.display().to_string());
        format!("{l} ↔ {r}")
    }

    pub fn swap(&mut self) {
        std::mem::swap(&mut self.left_path, &mut self.right_path);
        self.log.push(format!(
            "Swap panes: {} <-> {}",
            self.left_path.display(),
            self.right_path.display()
        ));
        self.refresh();
    }

    pub fn refresh(&mut self) {
        let l_map = read_dir_map(&self.left_path);
        let r_map = read_dir_map(&self.right_path);
        let mut keys: Vec<String> = l_map.keys().chain(r_map.keys()).cloned().collect();
        keys.sort();
        keys.dedup();

        let mut rows = Vec::with_capacity(keys.len());
        for k in keys {
            let l = l_map.get(&k).cloned();
            let r = r_map.get(&k).cloned();
            let diff = match (&l, &r) {
                (Some(_), None) => RowDiff::LeftOnly,
                (None, Some(_)) => RowDiff::RightOnly,
                (Some(a), Some(b)) => {
                    if a.is_dir == b.is_dir && (a.is_dir || a.size == b.size) {
                        RowDiff::Same
                    } else {
                        RowDiff::Different
                    }
                }
                (None, None) => continue,
            };
            rows.push(CompareRow {
                rel_name: l.as_ref().or(r.as_ref()).map(|x| x.name.clone()).unwrap_or(k),
                left: l,
                right: r,
                diff,
            });
        }
        self.log.push(format!(
            "Load comparison: {} <-> {} ({} items)",
            self.left_path.display(),
            self.right_path.display(),
            rows.len()
        ));
        if self.log.len() > 200 {
            let drop_n = self.log.len() - 200;
            self.log.drain(0..drop_n);
        }
        self.rows = rows;
    }
}

fn read_dir_map(dir: &Path) -> BTreeMap<String, CompareSide> {
    let prefs = crate::settings::app_dir()
        .as_deref()
        .map(crate::folderanalyze::settings_page::ComparePrefs::load)
        .unwrap_or_default();
    let mut map = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return map;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !prefs.compare_hidden && name.starts_with('.') {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| fmt_unix_secs(d.as_secs()))
            .unwrap_or_default();
        map.insert(
            name.to_ascii_lowercase(),
            CompareSide {
                name,
                size,
                is_dir,
                modified,
            },
        );
    }
    map
}

fn fmt_unix_secs(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let h = sod / 3600;
    let m = (sod % 3600) / 60;
    // Howard Hinnant's civil_from_days algorithm (UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

pub fn render_compare<V: 'static>(
    state: &CompareState,
    p: &Palette,
    cx: &mut Context<V>,
    on_filter: impl Fn(&mut V, CompareFilter, &mut Context<V>) + 'static + Clone,
    on_swap: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_browse_left: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_browse_right: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_open_pair: impl Fn(&mut V, PathBuf, PathBuf, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let chip = |id: &'static str, label: &'static str, val: CompareFilter, cx: &mut Context<V>| {
        let on = state.filter == val;
        let cb = on_filter.clone();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, val, cx)))
            .child(label)
    };

    let export_btn = |id: &'static str, fmt: &'static str, cx: &mut Context<V>| {
        let rows_c = state.rows.clone();
        let left_s = state.left_path.display().to_string();
        let right_s = state.right_path.display().to_string();
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |_, _, _, cx| {
                let prefs = crate::settings::app_dir()
                    .as_deref()
                    .map(crate::folderanalyze::settings_page::ComparePrefs::load)
                    .unwrap_or_default();
                let data = build_compare_report(fmt, &left_s, &right_s, &rows_c, prefs.export_include_same);
                let ext = if fmt == "xlsx" { "xlsx" } else { fmt };
                let fname = format!("compare_report.{ext}");
                if prefs.export_ask_path {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some(format!("Choose folder to save {fname}").into()),
                    });
                    cx.spawn(async move |_, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            if let Some(dir) = paths.into_iter().next() {
                                let dest = dir.join(&fname);
                                let _ = cx.background_spawn(async move { std::fs::write(&dest, data) }).await;
                            }
                        }
                    }).detach();
                } else {
                    let dir = if !prefs.export_default_dir.is_empty() {
                        PathBuf::from(&prefs.export_default_dir)
                    } else {
                        std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Desktop")).unwrap_or_else(|| PathBuf::from("."))
                    };
                    let dest = dir.join(&fname);
                    cx.background_spawn(async move {
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::fs::write(&dest, data);
                    }).detach();
                }
            }))
            .child(fmt.to_ascii_uppercase())
    };

    let toolbar = h_flex()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .flex_wrap()
        .border_b_1()
        .border_color(p.divider)
        .child(chip("cmp-all", "All", CompareFilter::All, cx))
        .child(chip("cmp-diff", "Only Mismatches", CompareFilter::Diffs, cx))
        .child(chip("cmp-same", "Only Matches", CompareFilter::Same, cx))
        .child(chip("cmp-no", "No Orphans", CompareFilter::NoOrphans, cx))
        .child(chip("cmp-oo", "Only Orphans", CompareFilter::OnlyOrphans, cx))
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
        .child(chip("cmp-lo", "Left Only", CompareFilter::LeftOnly, cx))
        .child(chip("cmp-ro", "Right Only", CompareFilter::RightOnly, cx))
        .child(div().flex_1())
        .child(export_btn("cmp-exp-csv", "csv", cx))
        .child(export_btn("cmp-exp-xlsx", "xlsx", cx))
        .child(export_btn("cmp-exp-html", "html", cx))
        .child(export_btn("cmp-exp-pdf", "pdf", cx))
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider).mx_0p5())
        .child(
            div()
                .id("cmp-swap")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| on_swap(v, cx)))
                .child("⇄ Swap"),
        )
        .child(
            div()
                .id("cmp-ref")
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| on_refresh(v, cx)))
                .child("↻ Refresh"),
        );

    let path_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("Left: {}", state.left_path.display())))
                .child(
                    div()
                        .id("cmp-br-left")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| on_browse_left(v, cx)))
                        .child("Browse…"),
                ),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("Right: {}", state.right_path.display())))
                .child(
                    div()
                        .id("cmp-br-right")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |v, _, _, cx| on_browse_right(v, cx)))
                        .child("Browse…"),
                ),
        );

    let prefs = crate::settings::app_dir()
        .as_deref()
        .map(crate::folderanalyze::settings_page::ComparePrefs::load)
        .unwrap_or_default();

    let (mut l_files, mut l_dirs, mut l_bytes) = (0usize, 0usize, 0u64);
    let (mut r_files, mut r_dirs, mut r_bytes) = (0usize, 0usize, 0u64);
    let (mut n_lo, mut n_ro, mut n_diff, mut n_same) = (0usize, 0usize, 0usize, 0usize);
    for row in &state.rows {
        if let Some(a) = &row.left {
            if a.is_dir { l_dirs += 1; } else { l_files += 1; l_bytes += a.size; }
        }
        if let Some(b) = &row.right {
            if b.is_dir { r_dirs += 1; } else { r_files += 1; r_bytes += b.size; }
        }
        match row.diff {
            RowDiff::LeftOnly => n_lo += 1,
            RowDiff::RightOnly => n_ro += 1,
            RowDiff::Different => n_diff += 1,
            RowDiff::Same => n_same += 1,
        }
    }

    let totals_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_0p5()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .text_xs()
        .text_color(p.text_secondary)
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!(
            "{}, {l_files} files and {l_dirs} folders",
            format::size(l_bytes)
        )))
        .child(div().w(px(46.)).flex_shrink_0())
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!(
            "{}, {r_files} files and {r_dirs} folders",
            format::size(r_bytes)
        )));

    let col_head = if prefs.mirrored_layout {
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text_secondary)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().child("Name"))
                    .child(div().w(px(78.)).text_right().child("Size"))
                    .child(div().w(px(120.)).text_right().child("Date")),
            )
            .child(div().w(px(46.)).flex_shrink_0().text_center().child("> = <"))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().w(px(120.)).text_left().child("Date"))
                    .child(div().w(px(78.)).text_left().child("Size"))
                    .child(div().flex_1().text_right().child("Name")),
            )
    } else {
        h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text_secondary)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().child("Name"))
                    .child(div().w(px(78.)).text_right().child("Size"))
                    .child(div().w(px(120.)).text_right().child("Modified")),
            )
            .child(div().w(px(46.)).flex_shrink_0().text_center().child("> = <"))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().child("Name"))
                    .child(div().w(px(78.)).text_right().child("Size"))
                    .child(div().w(px(120.)).text_right().child("Modified")),
            )
    };

    let mut list = v_flex().id("cmp-rows").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().px_2().py_1().gap_0p5();
    for (i, row) in state.rows.iter().enumerate() {
        let show = match state.filter {
            CompareFilter::All => true,
            CompareFilter::Diffs => row.diff != RowDiff::Same,
            CompareFilter::Same => row.diff == RowDiff::Same,
            CompareFilter::NoOrphans => matches!(row.diff, RowDiff::Same | RowDiff::Different),
            CompareFilter::OnlyOrphans => matches!(row.diff, RowDiff::LeftOnly | RowDiff::RightOnly),
            CompareFilter::LeftOnly => row.diff == RowDiff::LeftOnly,
            CompareFilter::RightOnly => row.diff == RowDiff::RightOnly,
        };
        if !show {
            continue;
        }
        let (glyph, glyph_col, row_bg) = match row.diff {
            RowDiff::Same => ("≈", rgb(0x22c55e), rgba(0x00000000)),
            RowDiff::Different => ("≠", rgb(0xef4444), rgba(0xf9731618)),
            RowDiff::LeftOnly => ("←", rgb(0x60a5fa), rgba(0x60a5fa1f)),
            RowDiff::RightOnly => ("→", rgb(0xa855f7), rgba(0xa855f71f)),
        };
        let col: Hsla = match row.diff {
            RowDiff::Same => p.text_secondary,
            RowDiff::Different => rgb(0xf97316).into(),
            RowDiff::LeftOnly => rgb(0x60a5fa).into(),
            RowDiff::RightOnly => rgb(0xa855f7).into(),
        };
        let left_el = match &row.left {
            Some(it) => h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(col).child(format!("{} {}", if it.is_dir { "📁" } else { "▪" }, it.name)))
                .child(div().w(px(78.)).text_right().text_xs().text_color(col).child(if it.is_dir { String::new() } else { format::size(it.size) }))
                .child(div().w(px(120.)).text_right().text_xs().text_color(if row.diff == RowDiff::Same { p.text_tertiary } else { col }).child(it.modified.clone()))
                .into_any_element(),
            None => h_flex().flex_1().into_any_element(),
        };
        let right_el = match &row.right {
            Some(it) if prefs.mirrored_layout => h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().w(px(120.)).text_left().text_xs().text_color(if row.diff == RowDiff::Same { p.text_tertiary } else { col }).child(it.modified.clone()))
                .child(div().w(px(78.)).text_left().text_xs().text_color(col).child(if it.is_dir { String::new() } else { format::size(it.size) }))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_right().text_xs().text_color(col).child(format!("{} {}", it.name, if it.is_dir { "📁" } else { "▪" })))
                .into_any_element(),
            Some(it) => h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(col).child(format!("{} {}", if it.is_dir { "📁" } else { "▪" }, it.name)))
                .child(div().w(px(78.)).text_right().text_xs().text_color(col).child(if it.is_dir { String::new() } else { format::size(it.size) }))
                .child(div().w(px(120.)).text_right().text_xs().text_color(if row.diff == RowDiff::Same { p.text_tertiary } else { col }).child(it.modified.clone()))
                .into_any_element(),
            None => h_flex().flex_1().into_any_element(),
        };
        let open_pair_opt = match (&row.left, &row.right) {
            (Some(a), Some(b)) if !a.is_dir && !b.is_dir => {
                Some((state.left_path.join(&a.name), state.right_path.join(&b.name)))
            }
            _ => None,
        };
        let cb_pair = on_open_pair.clone();
        list = list.child(
            h_flex()
                .id(("cmp-r", i))
                .h(px(23.))
                .px_1()
                .gap_2()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .when(prefs.show_color_highlights, |d| d.bg(row_bg))
                .when(open_pair_opt.is_some(), |d| d.cursor_pointer())
                .hover(|s| s.bg(p.hover))
                .when_some(open_pair_opt, |d, (lp, rp)| {
                    d.on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            cb_pair(v, lp.clone(), rp.clone(), cx);
                        }
                    }))
                })
                .child(left_el)
                .child(
                    div()
                        .w(px(46.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(glyph_col)
                        .child(glyph),
                )
                .child(right_el),
        );
    }

    let dot = |color: u32, text: String| {
        h_flex()
            .gap_1()
            .items_center()
            .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
            .child(div().text_xs().text_color(p.text_secondary).child(text))
    };

    let summary_bar = v_flex()
        .flex_shrink_0()
        .border_t_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(
            h_flex()
                .px_3()
                .py_1()
                .gap_2()
                .text_xs()
                .text_color(p.text_secondary)
                .child(div().flex_1().text_center().child(format!("{l_files} files, {l_dirs} folders, {}", format::size(l_bytes))))
                .child(div().w(px(46.)).flex_shrink_0())
                .child(div().flex_1().text_center().child(format!("{r_files} files, {r_dirs} folders, {}", format::size(r_bytes)))),
        )
        .child(
            h_flex()
                .px_3()
                .py_1()
                .gap_3()
                .border_t_1()
                .border_color(p.divider)
                .child(dot(0x60a5fa, format!("{n_lo} left orphan")))
                .child(dot(0xa855f7, format!("{n_ro} right orphan")))
                .child(dot(0xef4444, format!("{n_diff} mismatch")))
                .child(dot(0x22c55e, format!("{n_same} same"))),
        );

    if state.left_path.is_file() && state.right_path.is_file() {
        return render_file_diff(state, p, &prefs, toolbar, path_bar);
    }

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(toolbar)
        .child(path_bar)
        .when(prefs.show_inline_totals, |d| d.child(totals_bar))
        .child(col_head)
        .child(
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(
                gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                    .id("cmp-rows-scroll")
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
            ),
        )
        .child(summary_bar)
        .into_any_element()
}

fn render_file_diff(
    state: &CompareState,
    p: &Palette,
    prefs: &crate::folderanalyze::settings_page::ComparePrefs,
    toolbar: impl IntoElement,
    path_bar: impl IntoElement,
) -> AnyElement {
    let l_bytes = std::fs::read(&state.left_path).unwrap_or_default();
    let r_bytes = std::fs::read(&state.right_path).unwrap_or_default();
    let same_raw = l_bytes == r_bytes;

    let both_img = rf_core::folderanalyze::media_config::is_image_file(&state.left_path)
        && rf_core::folderanalyze::media_config::is_image_file(&state.right_path);
    let both_utf8 = !l_bytes.contains(&0)
        && !r_bytes.contains(&0)
        && std::str::from_utf8(&l_bytes).is_ok()
        && std::str::from_utf8(&r_bytes).is_ok();

    let mode = if prefs.auto_detect_file_mode {
        if both_img {
            "image"
        } else if both_utf8 {
            "text"
        } else {
            "hex"
        }
    } else {
        match prefs.default_file_mode.as_str() {
            "image" => "image",
            "hex" => "hex",
            _ if both_utf8 => "text",
            _ => "hex",
        }
    };

    let mode_chip = |id: &'static str, lbl: &'static str, auto: bool, m: &'static str| {
        let on = if auto { prefs.auto_detect_file_mode } else { !prefs.auto_detect_file_mode && prefs.default_file_mode == m };
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                if let Some(dir) = crate::settings::app_dir() {
                    let mut c = crate::folderanalyze::settings_page::ComparePrefs::load(&dir);
                    c.auto_detect_file_mode = auto;
                    if !auto {
                        c.default_file_mode = m.into();
                    }
                    c.save(&dir);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(lbl)
    };
    let file_mode_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_xs().text_color(p.text_secondary).child("Compare Mode:"))
        .child(mode_chip("cmp-fm-auto", "Auto", true, "text"))
        .child(mode_chip("cmp-fm-txt", "Text", false, "text"))
        .child(mode_chip("cmp-fm-hex", "Hex", false, "hex"))
        .child(mode_chip("cmp-fm-img", "Image", false, "image"));

    if mode == "image" {
        let meta_strip = |path: &Path, len: usize| {
            let dims = image::image_dimensions(path)
                .map(|(w, h)| format!("{w} × {h}"))
                .unwrap_or_else(|_| "—".into());
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_uppercase())
                .unwrap_or_else(|| "IMG".into());
            h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_3()
                .border_t_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text_secondary)
                .child(format!("Format: {ext}"))
                .child(format!("Dimensions: {dims}"))
                .child(format!("Size: {}", format::size(len as u64)))
        };
        let pane = |badge: &'static str, path: &Path, len: usize| {
            v_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .h_full()
                .border_1()
                .border_color(p.divider)
                .rounded(theme::RADIUS_SM)
                .overflow_hidden()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_2()
                        .py_1()
                        .gap_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .child(div().px_1p5().rounded(theme::RADIUS_SM).bg(rgb(0x6366f1)).text_color(rgb(0xffffff)).font_weight(FontWeight::BOLD).child(badge))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(path.display().to_string())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .p_2()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(img(path.to_path_buf()).size_full().object_fit(ObjectFit::Contain)),
                )
                .child(meta_strip(path, len))
        };
        let status = h_flex()
            .flex_shrink_0()
            .px_3()
            .py_1()
            .gap_3()
            .border_t_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .text_xs()
            .text_color(p.text_secondary)
            .child("Image Compare")
            .child(div().flex_1())
            .child(if same_raw { "Files are byte-identical" } else { "Images differ (bytes)" });
        return v_flex()
            .size_full()
            .overflow_hidden()
            .child(toolbar)
            .child(path_bar)
            .child(file_mode_bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .overflow_hidden()
                    .child(pane("A", &state.left_path, l_bytes.len()))
                    .child(pane("B", &state.right_path, r_bytes.len())),
            )
            .child(status)
            .into_any_element();
    }

    let font_px = prefs.text_diff_font_size.clamp(10, 24) as f32;
    let header_bar: Option<AnyElement>;
    let mut body = v_flex()
        .id("cmp-file-diff")
        .track_scroll(&state.scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .px_2()
        .py_1()
        .font_family("Consolas")
        .text_size(px(font_px));
    let mode_label;
    let summary_extra: String;

    if mode == "text" {
        mode_label = "Text Diff (UTF-8)";
        let lt = std::str::from_utf8(&l_bytes).unwrap_or("");
        let rt = std::str::from_utf8(&r_bytes).unwrap_or("");
        let l_lines: Vec<&str> = lt.lines().collect();
        let r_lines: Vec<&str> = rt.lines().collect();
        let max_n = l_lines.len().max(r_lines.len()).min(2000);
        let norm = |s: &str| -> String {
            let mut out = if prefs.ignore_whitespace { s.split_whitespace().collect::<Vec<_>>().join(" ") } else { s.to_string() };
            if prefs.ignore_eol {
                out = out.trim_end_matches('\r').to_string();
            }
            if prefs.ignore_case {
                out = out.to_lowercase();
            }
            out
        };
        let (mut adds, mut changes, mut removals) = (0usize, 0usize, 0usize);
        for i in 0..max_n {
            let ls = l_lines.get(i).copied();
            let rs = r_lines.get(i).copied();
            let (kind, eq) = match (ls, rs) {
                (Some(a), Some(b)) if norm(a) == norm(b) => (0u8, true),
                (Some(_), Some(_)) => (1u8, false), // changed
                (None, Some(_)) => (2u8, false),    // added
                (Some(_), None) => (3u8, false),    // removed
                (None, None) => (0u8, true),
            };
            match kind {
                1 => changes += 1,
                2 => adds += 1,
                3 => removals += 1,
                _ => {}
            }
            if eq && matches!(state.filter, CompareFilter::Diffs | CompareFilter::OnlyOrphans) {
                continue;
            }
            if !eq && matches!(state.filter, CompareFilter::Same) {
                continue;
            }
            if kind != 3 && state.filter == CompareFilter::LeftOnly {
                continue;
            }
            if kind != 2 && state.filter == CompareFilter::RightOnly {
                continue;
            }
            let (marker, marker_col, tint_l, tint_r) = match kind {
                1 => ("~", rgb(0x3b82f6), rgba(0x3b82f624), rgba(0x3b82f624)),
                2 => ("+", rgb(0x22c55e), rgba(0x00000000), rgba(0x22c55e24)),
                3 => ("-", rgb(0xef4444), rgba(0xef444424), rgba(0x00000000)),
                _ => (" ", rgb(0x6b7280), rgba(0x00000000), rgba(0x00000000)),
            };
            body = body.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .when(prefs.show_color_highlights, |d| d.bg(tint_l))
                            .child(div().w(px(36.)).flex_shrink_0().text_right().text_color(p.text_tertiary).child(ls.map(|_| format!("{}", i + 1)).unwrap_or_default()))
                            .child(div().w(px(14.)).flex_shrink_0().text_center().font_weight(FontWeight::BOLD).text_color(marker_col).child(if matches!(kind, 1 | 3) { marker } else { "" }))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(if eq { p.text_secondary } else { p.text }).child(ls.unwrap_or("").to_string())),
                    )
                    .child(div().w(px(1.)).h(px(font_px + 6.)).bg(p.divider))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .when(prefs.show_color_highlights, |d| d.bg(tint_r))
                            .child(div().w(px(36.)).flex_shrink_0().text_right().text_color(p.text_tertiary).child(rs.map(|_| format!("{}", i + 1)).unwrap_or_default()))
                            .child(div().w(px(14.)).flex_shrink_0().text_center().font_weight(FontWeight::BOLD).text_color(marker_col).child(if matches!(kind, 1 | 2) { marker } else { "" }))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(if eq { p.text_secondary } else { p.text }).child(rs.unwrap_or("").to_string())),
                    ),
            );
        }
        summary_extra = format!("{adds} Additions, {changes} Changes, {removals} Removals");
        header_bar = Some(
            h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_2()
                .border_b_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1p5()
                        .child(div().px_1p5().rounded(theme::RADIUS_SM).bg(rgb(0x6366f1)).text_color(rgb(0xffffff)).font_weight(FontWeight::BOLD).child("A"))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(state.left_path.display().to_string())),
                )
                .child(div().px_2().text_color(p.text_secondary).child(summary_extra.clone()))
                .child({
                    let patch_text = format!(
                        "--- {}\n+++ {}\n{}",
                        state.left_path.display(),
                        state.right_path.display(),
                        l_lines
                            .iter()
                            .zip(r_lines.iter().chain(std::iter::repeat(&"")))
                            .take(max_n)
                            .enumerate()
                            .filter_map(|(i, (a, b))| if a == b { None } else { Some(format!("@@ line {} @@\n-{a}\n+{b}", i + 1)) })
                            .collect::<Vec<_>>()
                            .join("\n")
                    );
                    div()
                        .id("cmp-copy-diff")
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.window_bg)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(patch_text.clone()));
                        })
                        .child("Copy Diff")
                })
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1p5()
                        .child(div().px_1p5().rounded(theme::RADIUS_SM).bg(rgb(0x6366f1)).text_color(rgb(0xffffff)).font_weight(FontWeight::BOLD).child("B"))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text).child(state.right_path.display().to_string())),
                )
                .into_any_element(),
        );
        body = body.child(div().pt_2().text_xs().text_color(p.text_tertiary).child(format!("Compared {max_n} line(s) · {summary_extra}")));
    } else {
        mode_label = "Binary Hex Diff";
        let max_b = l_bytes.len().max(r_bytes.len()).min(16 * 256);
        let hex_row = |slice: &[u8]| -> String {
            slice.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
        };
        let ascii_row = |slice: &[u8]| -> String {
            slice.iter().map(|&b| if (0x20..=0x7E).contains(&b) { b as char } else { '.' }).collect()
        };
        let mut diff_rows = 0usize;
        header_bar = Some(
            h_flex()
                .flex_shrink_0()
                .px_3()
                .py_1()
                .gap_2()
                .border_b_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .font_family("Consolas")
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_secondary)
                .child(div().w(px(64.)).flex_shrink_0().child("Offset"))
                .child(div().flex_1().min_w_0().child("Left Hex (16 B)"))
                .child(div().w(px(1.)).h(px(14.)).bg(p.divider))
                .child(div().flex_1().min_w_0().child("Right Hex (16 B)"))
                .when(prefs.show_ascii_in_hex, |d| {
                    d.child(div().w(px(1.)).h(px(14.)).bg(p.divider))
                        .child(div().w(px(130.)).flex_shrink_0().child("ASCII (L)"))
                        .child(div().w(px(130.)).flex_shrink_0().child("ASCII (R)"))
                })
                .into_any_element(),
        );
        for off in (0..max_b).step_by(16) {
            let ls = l_bytes.get(off..(off + 16).min(l_bytes.len())).unwrap_or(&[]);
            let rs = r_bytes.get(off..(off + 16).min(r_bytes.len())).unwrap_or(&[]);
            let eq = ls == rs;
            if !eq {
                diff_rows += 1;
            }
            if eq && state.filter == CompareFilter::Diffs {
                continue;
            }
            if !eq && state.filter == CompareFilter::Same {
                continue;
            }
            body = body.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.divider)
                    .when(!eq && prefs.show_color_highlights, |d| d.bg(rgba(0xf9731618)))
                    .child(div().w(px(64.)).flex_shrink_0().text_color(p.text_tertiary).child(format!("{off:06X}")))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(if eq { p.text_secondary } else { rgb(0xf97316).into() }).child(hex_row(ls)))
                    .child(div().w(px(1.)).h(px(font_px + 4.)).bg(p.divider))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(if eq { p.text_secondary } else { rgb(0x60a5fa).into() }).child(hex_row(rs)))
                    .when(prefs.show_ascii_in_hex, |d| {
                        d.child(div().w(px(1.)).h(px(font_px + 4.)).bg(p.divider))
                            .child(div().w(px(130.)).flex_shrink_0().overflow_hidden().whitespace_nowrap().text_color(if eq { p.text_tertiary } else { rgb(0xf97316).into() }).child(ascii_row(ls)))
                            .child(div().w(px(130.)).flex_shrink_0().overflow_hidden().whitespace_nowrap().text_color(if eq { p.text_tertiary } else { rgb(0x60a5fa).into() }).child(ascii_row(rs)))
                    }),
            );
        }
        summary_extra = format!("{diff_rows} differing row(s)");
    }

    let status = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .gap_3()
        .border_t_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .text_xs()
        .text_color(p.text_secondary)
        .child(mode_label)
        .when(!summary_extra.is_empty(), |d| d.child("·").child(summary_extra))
        .child(div().flex_1())
        .child(if same_raw { "Files are byte-identical" } else { "Files differ" })
        .child(format!("L: {} · R: {}", format::size(l_bytes.len() as u64), format::size(r_bytes.len() as u64)));

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(toolbar)
        .child(path_bar)
        .child(file_mode_bar)
        .when_some(header_bar, |d, h| d.child(h))
        .child(
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(body).child(
                gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                    .id("cmp-diff-scroll")
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
            ),
        )
        .child(status)
        .into_any_element()
}

fn diff_label(d: RowDiff) -> &'static str {
    match d {
        RowDiff::Same => "Same",
        RowDiff::Different => "Mismatch",
        RowDiff::LeftOnly => "Left Orphan",
        RowDiff::RightOnly => "Right Orphan",
    }
}

fn csv_esc(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn build_compare_report(fmt: &str, left: &str, right: &str, rows: &[CompareRow], include_same: bool) -> Vec<u8> {
    let filtered: Vec<&CompareRow> = rows.iter().filter(|r| include_same || r.diff != RowDiff::Same).collect();
    match fmt {
        "csv" => {
            let mut out = String::from("Status,Name,Left Size,Left Modified,Right Size,Right Modified\n");
            for r in filtered {
                let ls = r.left.as_ref().map(|x| x.size.to_string()).unwrap_or_default();
                let lm = r.left.as_ref().map(|x| x.modified.as_str()).unwrap_or("");
                let rs = r.right.as_ref().map(|x| x.size.to_string()).unwrap_or_default();
                let rm = r.right.as_ref().map(|x| x.modified.as_str()).unwrap_or("");
                out.push_str(&format!(
                    "{},{},{},{},{},{}\n",
                    diff_label(r.diff),
                    csv_esc(&r.rel_name),
                    ls,
                    csv_esc(lm),
                    rs,
                    csv_esc(rm),
                ));
            }
            out.into_bytes()
        }
        "xlsx" => {
            // Excel-compatible SpreadsheetML XML (zero new crate dependencies).
            let mut out = String::from(
                "<?xml version=\"1.0\"?><?mso-application progid=\"Excel.Sheet\"?>\
                 <Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\
                 <Worksheet ss:Name=\"Compare\"><Table>\
                 <Row><Cell><Data ss:Type=\"String\">Status</Data></Cell><Cell><Data ss:Type=\"String\">Name</Data></Cell>\
                 <Cell><Data ss:Type=\"String\">Left Size</Data></Cell><Cell><Data ss:Type=\"String\">Left Modified</Data></Cell>\
                 <Cell><Data ss:Type=\"String\">Right Size</Data></Cell><Cell><Data ss:Type=\"String\">Right Modified</Data></Cell></Row>",
            );
            for r in filtered {
                let ls = r.left.as_ref().map(|x| x.size.to_string()).unwrap_or_default();
                let lm = r.left.as_ref().map(|x| xml_esc(&x.modified)).unwrap_or_default();
                let rs = r.right.as_ref().map(|x| x.size.to_string()).unwrap_or_default();
                let rm = r.right.as_ref().map(|x| xml_esc(&x.modified)).unwrap_or_default();
                out.push_str(&format!(
                    "<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell>\
                     <Cell><Data ss:Type=\"String\">{ls}</Data></Cell><Cell><Data ss:Type=\"String\">{lm}</Data></Cell>\
                     <Cell><Data ss:Type=\"String\">{rs}</Data></Cell><Cell><Data ss:Type=\"String\">{rm}</Data></Cell></Row>",
                    diff_label(r.diff),
                    xml_esc(&r.rel_name),
                ));
            }
            out.push_str("</Table></Worksheet></Workbook>");
            out.into_bytes()
        }
        "html" => {
            let mut out = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>Folder Compare Report</title>\
                 <style>body{{font-family:Segoe UI,sans-serif;background:#18181b;color:#e4e4e7;padding:24px}}\
                 table{{border-collapse:collapse;width:100%;font-size:13px}}th,td{{border-bottom:1px solid #2e2e33;padding:6px 10px;text-align:left}}\
                 .Mismatch{{color:#f97316}}.Orphan{{color:#60a5fa}}.Same{{color:#9ca3af}}</style></head>\
                 <body><h2>Folder Compare Report</h2><p><b>Left:</b> {}<br><b>Right:</b> {}</p>\
                 <table><tr><th>Status</th><th>Name</th><th>Left Size</th><th>Left Modified</th><th>Right Size</th><th>Right Modified</th></tr>",
                xml_esc(left),
                xml_esc(right),
            );
            for r in filtered {
                let cls = match r.diff { RowDiff::Same => "Same", RowDiff::Different => "Mismatch", _ => "Orphan" };
                let ls = r.left.as_ref().map(|x| format::size(x.size)).unwrap_or_default();
                let lm = r.left.as_ref().map(|x| xml_esc(&x.modified)).unwrap_or_default();
                let rs = r.right.as_ref().map(|x| format::size(x.size)).unwrap_or_default();
                let rm = r.right.as_ref().map(|x| xml_esc(&x.modified)).unwrap_or_default();
                out.push_str(&format!(
                    "<tr class=\"{cls}\"><td>{}</td><td>{}</td><td>{ls}</td><td>{lm}</td><td>{rs}</td><td>{rm}</td></tr>",
                    diff_label(r.diff),
                    xml_esc(&r.rel_name),
                ));
            }
            out.push_str("</table></body></html>");
            out.into_bytes()
        }
        _ => {
            // Minimal valid PDF 1.4 summary report.
            let pdf_esc = |s: &str| s.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)").chars().filter(|c| c.is_ascii()).collect::<String>();
            let mut lines = vec![
                format!("Folder Compare Report"),
                format!("Left: {}", pdf_esc(left)),
                format!("Right: {}", pdf_esc(right)),
                String::new(),
            ];
            for r in filtered.iter().take(45) {
                lines.push(format!("[{}] {}", diff_label(r.diff), pdf_esc(&r.rel_name)));
            }
            let mut stream = String::from("BT /F1 9 Tf 40 760 Td 14 TL ");
            for l in lines {
                stream.push_str(&format!("({}) Tj T* ", l));
            }
            stream.push_str("ET");
            let objs = [
                "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n".to_string(),
                "2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n".to_string(),
                "3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj\n".to_string(),
                format!("4 0 obj << /Length {} >> stream\n{stream}\nendstream endobj\n", stream.len()),
                "5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n".to_string(),
            ];
            let mut pdf = String::from("%PDF-1.4\n");
            let mut offs = Vec::new();
            for o in &objs {
                offs.push(pdf.len());
                pdf.push_str(o);
            }
            let xref = pdf.len();
            pdf.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
            for off in offs {
                pdf.push_str(&format!("{off:010} 00000 n \n"));
            }
            pdf.push_str(&format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1));
            pdf.into_bytes()
        }
    }
}
