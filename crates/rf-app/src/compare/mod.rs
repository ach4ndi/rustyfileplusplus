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
    let mut map = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return map;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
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

    let col_head = h_flex()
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
                .gap_2()
                .child(div().flex_1().child("Name"))
                .child(div().w(px(78.)).text_right().child("Size"))
                .child(div().w(px(128.)).text_right().child("Modified")),
        )
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider))
        .child(
            h_flex()
                .flex_1()
                .gap_2()
                .child(div().flex_1().child("Name"))
                .child(div().w(px(78.)).text_right().child("Size"))
                .child(div().w(px(128.)).text_right().child("Modified")),
        );

    let (mut l_files, mut l_bytes) = (0usize, 0u64);
    let (mut r_files, mut r_bytes) = (0usize, 0u64);
    let (mut n_lo, mut n_ro, mut n_diff, mut n_same) = (0usize, 0usize, 0usize, 0usize);
    for row in &state.rows {
        if let Some(a) = &row.left {
            if !a.is_dir { l_files += 1; l_bytes += a.size; }
        }
        if let Some(b) = &row.right {
            if !b.is_dir { r_files += 1; r_bytes += b.size; }
        }
        match row.diff {
            RowDiff::LeftOnly => n_lo += 1,
            RowDiff::RightOnly => n_ro += 1,
            RowDiff::Different => n_diff += 1,
            RowDiff::Same => n_same += 1,
        }
    }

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
        let col: Hsla = match row.diff {
            RowDiff::Same => p.text_tertiary,
            RowDiff::Different => rgb(0xf97316).into(), // orange mismatch/newer
            RowDiff::LeftOnly | RowDiff::RightOnly => rgb(0x60a5fa).into(), // blue orphan
        };
        let side_el = |s: &Option<CompareSide>| -> AnyElement {
            match s {
                Some(it) => h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(col).child(format!("{} {}", if it.is_dir { "📁" } else { "▪" }, it.name)))
                    .child(div().w(px(78.)).text_right().text_xs().text_color(col).child(if it.is_dir { String::new() } else { format::size(it.size) }))
                    .child(div().w(px(128.)).text_right().text_xs().text_color(if row.diff == RowDiff::Same { p.text_tertiary } else { col }).child(it.modified.clone()))
                    .into_any_element(),
                None => h_flex().flex_1().into_any_element(),
            }
        };
        list = list.child(
            h_flex()
                .id(("cmp-r", i))
                .h(px(23.))
                .px_1()
                .gap_2()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .hover(|s| s.bg(p.hover))
                .child(side_el(&row.left))
                .child(div().w(px(1.)).h(px(16.)).bg(p.divider))
                .child(side_el(&row.right)),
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
                .child(div().flex_1().text_center().child(format!("{l_files} files, {}", format::size(l_bytes))))
                .child(div().w(px(1.)).h(px(14.)).bg(p.divider))
                .child(div().flex_1().text_center().child(format!("{r_files} files, {}", format::size(r_bytes)))),
        )
        .child(
            h_flex()
                .px_3()
                .py_1()
                .gap_3()
                .border_t_1()
                .border_color(p.divider)
                .child(dot(0x60a5fa, format!("{n_lo} left orphan, {n_ro} right orphan")))
                .child(dot(0xf97316, format!("{n_diff} mismatch")))
                .child(dot(0x9ca3af, format!("{n_same} same"))),
        );

    if state.left_path.is_file() && state.right_path.is_file() {
        return render_file_diff(state, p, toolbar, path_bar);
    }

    v_flex().size_full().overflow_hidden().child(toolbar).child(path_bar).child(col_head).child(
        div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(
            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                .id("cmp-rows-scroll")
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
        ),
    ).child(summary_bar).into_any_element()
}

fn render_file_diff(state: &CompareState, p: &Palette, toolbar: impl IntoElement, path_bar: impl IntoElement) -> AnyElement {
    let prefs = crate::settings::app_dir()
        .as_deref()
        .map(crate::folderanalyze::settings_page::ComparePrefs::load)
        .unwrap_or_default();
    let l_bytes = std::fs::read(&state.left_path).unwrap_or_default();
    let r_bytes = std::fs::read(&state.right_path).unwrap_or_default();
    let same_raw = l_bytes == r_bytes;

    let mut body = v_flex().id("cmp-file-diff").track_scroll(&state.scroll).size_full().overflow_hidden().overflow_y_scroll().px_2().py_1().font_family("Consolas");
    let mode_label;

    if let (Ok(lt), Ok(rt)) = (std::str::from_utf8(&l_bytes), std::str::from_utf8(&r_bytes)) {
        mode_label = "Text Diff (UTF-8)";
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
        let mut diffs = 0usize;
        for i in 0..max_n {
            let ls = l_lines.get(i).copied();
            let rs = r_lines.get(i).copied();
            let eq = match (ls, rs) {
                (Some(a), Some(b)) => norm(a) == norm(b),
                (None, None) => true,
                _ => false,
            };
            if eq && matches!(state.filter, CompareFilter::Diffs | CompareFilter::OnlyOrphans) {
                continue;
            }
            if !eq && matches!(state.filter, CompareFilter::Same) {
                continue;
            }
            if !eq {
                diffs += 1;
            }
            let bg_l = if !eq && ls.is_some() { rgba(0xf9731622) } else { rgba(0x00000000) };
            let bg_r = if !eq && rs.is_some() { rgba(0x60a5fa22) } else { rgba(0x00000000) };
            body = body.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .text_xs()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .bg(bg_l)
                            .child(div().w(px(36.)).flex_shrink_0().text_right().text_color(p.text_tertiary).child(format!("{}", i + 1)))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(if eq { p.text_secondary } else { p.text }).child(ls.unwrap_or("").to_string())),
                    )
                    .child(div().w(px(1.)).h(px(16.)).bg(p.divider))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .bg(bg_r)
                            .child(div().w(px(36.)).flex_shrink_0().text_right().text_color(p.text_tertiary).child(format!("{}", i + 1)))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(if eq { p.text_secondary } else { p.text }).child(rs.unwrap_or("").to_string())),
                    ),
            );
        }
        body = body.child(div().pt_2().text_xs().text_color(p.text_tertiary).child(format!("Compared {max_n} line(s) · {diffs} differing line(s)")));
    } else {
        mode_label = "Binary Hex Diff";
        let max_b = l_bytes.len().max(r_bytes.len()).min(16 * 256);
        let hex_row = |slice: &[u8]| -> String {
            slice.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
        };
        for off in (0..max_b).step_by(16) {
            let ls = l_bytes.get(off..(off + 16).min(l_bytes.len())).unwrap_or(&[]);
            let rs = r_bytes.get(off..(off + 16).min(r_bytes.len())).unwrap_or(&[]);
            let eq = ls == rs;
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
                    .text_xs()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().w(px(64.)).text_color(p.text_tertiary).child(format!("{off:06X}")))
                    .child(div().flex_1().text_color(if eq { p.text_secondary } else { rgb(0xf97316).into() }).child(hex_row(ls)))
                    .child(div().w(px(1.)).h(px(14.)).bg(p.divider))
                    .child(div().flex_1().text_color(if eq { p.text_secondary } else { rgb(0x60a5fa).into() }).child(hex_row(rs))),
            );
        }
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
        .child(div().flex_1())
        .child(if same_raw { "Files are byte-identical" } else { "Files differ" })
        .child(format!("L: {} · R: {}", format::size(l_bytes.len() as u64), format::size(r_bytes.len() as u64)));

    v_flex().size_full().overflow_hidden().child(toolbar).child(path_bar).child(
        div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(body).child(
            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                .id("cmp-diff-scroll")
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
        ),
    ).child(status).into_any_element()
}
