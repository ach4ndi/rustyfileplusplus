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
        };
        s.refresh();
        s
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
            .map(|d| format!("{}s", d.as_secs()))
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

pub fn render_compare<V: 'static>(
    state: &CompareState,
    p: &Palette,
    cx: &mut Context<V>,
    on_filter: impl Fn(&mut V, CompareFilter, &mut Context<V>) + 'static + Clone,
    on_swap: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static,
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
        .border_b_1()
        .border_color(p.divider)
        .child(chip("cmp-all", "All", CompareFilter::All, cx))
        .child(chip("cmp-diff", "Diffs", CompareFilter::Diffs, cx))
        .child(chip("cmp-same", "Same", CompareFilter::Same, cx))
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
        .px_3()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("Left: {}", state.left_path.display())))
        .child(div().flex_1().min_w_0().px_2().py_0p5().rounded(theme::RADIUS_SM).bg(p.pressed).text_xs().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("Right: {}", state.right_path.display())));

    let col_head = h_flex()
        .px_3()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .text_xs()
        .text_color(p.text_tertiary)
        .child(h_flex().flex_1().gap_2().child(div().flex_1().child("Name")).child(div().w(px(78.)).text_right().child("Size")))
        .child(div().w(px(1.)).h(px(14.)).bg(p.divider))
        .child(h_flex().flex_1().gap_2().child(div().flex_1().child("Name")).child(div().w(px(78.)).text_right().child("Size")));

    let mut list = v_flex().id("cmp-rows").flex_1().min_h_0().overflow_y_scroll().px_2().py_1().gap_0p5();
    for (i, row) in state.rows.iter().enumerate() {
        let show = match state.filter {
            CompareFilter::All => true,
            CompareFilter::Diffs => row.diff != RowDiff::Same,
            CompareFilter::Same => row.diff == RowDiff::Same,
            CompareFilter::LeftOnly => row.diff == RowDiff::LeftOnly,
            CompareFilter::RightOnly => row.diff == RowDiff::RightOnly,
        };
        if !show {
            continue;
        }
        let col = match row.diff {
            RowDiff::Same => p.text_tertiary,
            RowDiff::Different => rgb(0xe05d56).into(),
            RowDiff::LeftOnly | RowDiff::RightOnly => rgb(0x9b72e8).into(),
        };
        let side_el = |s: &Option<CompareSide>| -> AnyElement {
            match s {
                Some(it) => h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(col).child(format!("{} {}", if it.is_dir { "📁" } else { "▪" }, it.name)))
                    .child(div().w(px(78.)).text_right().text_xs().text_color(p.text_secondary).child(if it.is_dir { String::new() } else { format::size(it.size) }))
                    .into_any_element(),
                None => h_flex().flex_1().into_any_element(),
            }
        };
        list = list.child(
            h_flex()
                .id(("cmp-r", i))
                .h(px(22.))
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

    let mut log_box = v_flex().id("cmp-log").h(px(86.)).flex_shrink_0().overflow_y_scroll().px_3().py_1p5().border_t_1().border_color(p.divider).bg(p.pressed).gap_0p5();
    for line in state.log.iter().rev().take(6).rev() {
        log_box = log_box.child(div().text_xs().text_color(p.text_tertiary).child(line.clone()));
    }

    v_flex().size_full().child(toolbar).child(path_bar).child(col_head).child(list).child(log_box).into_any_element()
}
