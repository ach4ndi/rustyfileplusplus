//! FolderSizes-style File Reporter module (table columns, TOTALS row, bottom proportional bar,
//! and portable CSV export to `<exe_dir>\config\exports\`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::classify::{Classifier, Safety};
use rf_core::format;
use rf_win::diskusage::{DiskTree, Metric};

use crate::theme::{self, Palette};

const MAX_REPORT_FILES: usize = 40_000;
const MAX_ROWS: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    LargestFiles,
    OldestFiles,
    NewestFiles,
    TemporaryFiles,
    FileTypes,
    FileTypeGroups,
    FileSizes,
    FileNames,
    FileDepths,
    SimilarFolders,
    OrphanApps,
}

impl ReportKind {
    pub fn csv_name(self) -> &'static str {
        match self {
            ReportKind::LargestFiles => "largest_files",
            ReportKind::OldestFiles => "oldest_files",
            ReportKind::NewestFiles => "newest_files",
            ReportKind::TemporaryFiles => "temporary_files",
            ReportKind::FileTypes => "file_types",
            ReportKind::FileTypeGroups => "file_type_groups",
            ReportKind::FileSizes => "file_sizes",
            ReportKind::FileNames => "file_names",
            ReportKind::FileDepths => "file_depths",
            ReportKind::SimilarFolders => "similar_folders",
            ReportKind::OrphanApps => "app_leftovers",
        }
    }
}

#[derive(Clone)]
pub struct ReportRow {
    pub name: String,
    pub safety: &'static str,
    pub safety_color: Option<Rgba>,
    pub size: u64,
    pub allocated: u64,
    pub detail: String,
}

pub struct BuiltReport {
    pub rows: Vec<ReportRow>,
    pub total_size: u64,
    pub total_allocated: u64,
    pub capped: bool,
}

pub fn build_report(
    t: &DiskTree,
    cur: u32,
    metric: Metric,
    kind: ReportKind,
    classifier: &Arc<Classifier>,
) -> BuiltReport {
    let mut files: Vec<(u32, u64, u64, u32)> = Vec::new();
    let mut capped = false;
    let mut stack = vec![(cur, 0u32)];
    while let Some((nid, depth)) = stack.pop() {
        if t.is_dir(nid) {
            if depth < 20 && files.len() < MAX_REPORT_FILES {
                for ch in t.children(nid) {
                    stack.push((ch, depth + 1));
                }
            }
        } else {
            let logical = t.weight(nid, Metric::Logical);
            let alloc = t.weight(nid, Metric::OnDisk);
            files.push((nid, logical, alloc, depth));
            if files.len() >= MAX_REPORT_FILES {
                capped = true;
                break;
            }
        }
    }

    let mut rows: Vec<ReportRow> = Vec::new();
    match kind {
        ReportKind::LargestFiles | ReportKind::OldestFiles | ReportKind::NewestFiles => {
            if kind == ReportKind::LargestFiles {
                files.sort_by(|a, b| b.1.cmp(&a.1));
            } else if kind == ReportKind::OldestFiles {
                files.sort_by(|a, b| a.0.cmp(&b.0));
            } else {
                files.sort_by(|a, b| b.0.cmp(&a.0));
            }
            for (fid, logical, alloc, _) in files.into_iter().take(MAX_ROWS) {
                let fp = t.path(fid);
                let cls = classifier.classify(&fp, false);
                rows.push(ReportRow {
                    name: t.name(fid).to_string(),
                    safety: cls.safety.map(|s| s.short()).unwrap_or("—"),
                    safety_color: safety_rgb(cls.safety),
                    size: if metric == Metric::OnDisk { alloc } else { logical },
                    allocated: alloc,
                    detail: fp.to_string_lossy().into_owned(),
                });
            }
        }
        ReportKind::TemporaryFiles => {
            let mut temps: Vec<(u32, u64, u64, String)> = files
                .into_iter()
                .filter_map(|(fid, logical, alloc, _)| {
                    let cls = classifier.classify(&t.path(fid), false);
                    (cls.safety == Some(Safety::Green)).then_some((fid, logical, alloc, cls.subcategory))
                })
                .collect();
            temps.sort_by(|a, b| b.1.cmp(&a.1));
            for (fid, logical, alloc, sub) in temps.into_iter().take(MAX_ROWS) {
                rows.push(ReportRow {
                    name: t.name(fid).to_string(),
                    safety: "Safe",
                    safety_color: Some(rgb(0x3eb258)),
                    size: logical,
                    allocated: alloc,
                    detail: format!("{} · {}", sub, t.path(fid).to_string_lossy()),
                });
            }
        }
        ReportKind::FileTypes => {
            let mut map: HashMap<String, (u64, u64, u64)> = HashMap::new();
            for (fid, logical, alloc, _) in files {
                let ext = Path::new(t.name(fid))
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{}", e.to_ascii_lowercase()))
                    .unwrap_or_else(|| "(no ext)".into());
                let e = map.entry(ext).or_insert((0, 0, 0));
                e.0 += 1;
                e.1 += logical;
                e.2 += alloc;
            }
            let mut list: Vec<_> = map.into_iter().collect();
            list.sort_by(|a, b| b.1.1.cmp(&a.1.1));
            for (ext, (cnt, logical, alloc)) in list.into_iter().take(MAX_ROWS) {
                rows.push(ReportRow {
                    name: ext,
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                    detail: format!("{cnt} files"),
                });
            }
        }
        ReportKind::FileTypeGroups => {
            let mut map: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
            for (fid, logical, alloc, _) in files {
                let cls = classifier.classify(&t.path(fid), false);
                let e = map.entry(cls.category).or_insert((0, 0, 0));
                e.0 += 1;
                e.1 += logical;
                e.2 += alloc;
            }
            let mut list: Vec<_> = map.into_iter().collect();
            list.sort_by(|a, b| b.1.1.cmp(&a.1.1));
            for (cat, (cnt, logical, alloc)) in list {
                rows.push(ReportRow {
                    name: cat,
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                    detail: format!("{cnt} files"),
                });
            }
        }
        ReportKind::FileSizes => {
            let labels = ["< 100 KB", "100 KB – 1 MB", "1 MB – 10 MB", "10 MB – 100 MB", "100 MB – 1 GB", "> 1 GB"];
            let mut buckets = [(0u64, 0u64, 0u64); 6];
            for (_, logical, alloc, _) in files {
                let idx = if logical < 100 * 1024 { 0 } else if logical < 1024 * 1024 { 1 } else if logical < 10 * 1024 * 1024 { 2 } else if logical < 100 * 1024 * 1024 { 3 } else if logical < 1024 * 1024 * 1024 { 4 } else { 5 };
                buckets[idx].0 += 1;
                buckets[idx].1 += logical;
                buckets[idx].2 += alloc;
            }
            for ((cnt, logical, alloc), label) in buckets.into_iter().zip(labels) {
                rows.push(ReportRow {
                    name: label.to_string(),
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                    detail: format!("{cnt} files"),
                });
            }
        }
        ReportKind::FileNames => {
            files.sort_by(|a, b| t.name(b.0).len().cmp(&t.name(a.0).len()));
            for (fid, logical, alloc, _) in files.into_iter().take(MAX_ROWS) {
                let name = t.name(fid).to_string();
                rows.push(ReportRow {
                    detail: format!("{} chars · {}", name.len(), t.path(fid).to_string_lossy()),
                    name,
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                });
            }
        }
        ReportKind::FileDepths => {
            let mut map: BTreeMap<u32, (u64, u64, u64)> = BTreeMap::new();
            for (_, logical, alloc, depth) in files {
                let e = map.entry(depth).or_insert((0, 0, 0));
                e.0 += 1;
                e.1 += logical;
                e.2 += alloc;
            }
            for (depth, (cnt, logical, alloc)) in map {
                rows.push(ReportRow {
                    name: format!("Depth {depth}"),
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                    detail: format!("{cnt} files"),
                });
            }
        }
        ReportKind::SimilarFolders => {
            let mut cands = Vec::new();
            let mut dstack = vec![(cur, 0u32)];
            while let Some((nid, dp)) = dstack.pop() {
                if dp > 0 && t.is_dir(nid) {
                    cands.push(rf_core::folderanalyze::similar::FolderCandidate {
                        path: t.path(nid).to_string_lossy().into_owned(),
                        name: t.name(nid).to_string(),
                        bytes: t.weight(nid, metric),
                        files: t.files(nid),
                    });
                }
                if dp < 8 && cands.len() < 15_000 {
                    for ch in t.children(nid) {
                        if t.is_dir(ch) {
                            dstack.push((ch, dp + 1));
                        }
                    }
                }
            }
            let sim = rf_core::folderanalyze::similar::analyze_similar(cands);
            for g in sim.likely_copies.into_iter().chain(sim.similar_names.into_iter()).take(MAX_ROWS) {
                rows.push(ReportRow {
                    name: format!("{} ({} folders)", g.label, g.members.len()),
                    safety: if g.reclaim_bytes > 0 { "Check" } else { "—" },
                    safety_color: (g.reclaim_bytes > 0).then(|| rgb(0xe4ae30)),
                    size: g.total_bytes,
                    allocated: g.reclaim_bytes,
                    detail: g.members.iter().take(4).map(|m| m.path.as_str()).collect::<Vec<_>>().join(" · "),
                });
            }
        }
        ReportKind::OrphanApps => {
            for o in rf_win::folderanalyze::orphans::find_orphan_candidates().into_iter().take(MAX_ROWS) {
                rows.push(ReportRow {
                    name: o.name,
                    safety: "Check",
                    safety_color: Some(rgb(0xe4ae30)),
                    size: 0,
                    allocated: 0,
                    detail: format!("{} · {}", o.source, o.path.display()),
                });
            }
        }
    }

    let total_size = rows.iter().map(|r| r.size).sum();
    let total_allocated = rows.iter().map(|r| r.allocated).sum();
    BuiltReport {
        rows,
        total_size,
        total_allocated,
        capped,
    }
}

pub fn export_csv(report: &BuiltReport, kind: ReportKind) -> Option<String> {
    let dir = crate::settings::app_dir()?.join("exports");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("report_{}.csv", kind.csv_name()));
    let mut out = String::from("Name,Safety,SizeBytes,AllocatedBytes,Detail\n");
    for r in &report.rows {
        out.push_str(&format!(
            "\"{}\",{},{},{},\"{}\"\n",
            r.name.replace('"', "\"\""),
            r.safety,
            r.size,
            r.allocated,
            r.detail.replace('"', "\"\"")
        ));
    }
    std::fs::write(&path, out).ok()?;
    Some(path.display().to_string())
}

fn safety_rgb(s: Option<Safety>) -> Option<Rgba> {
    s.map(|v| match v {
        Safety::Green => rgb(0x3eb258),
        Safety::Yellow => rgb(0xe4ae30),
        Safety::Red => rgb(0xd64e48),
    })
}

pub fn render_reporter<V: 'static>(
    report: &BuiltReport,
    kind: ReportKind,
    root_path: &Path,
    export_status: Option<&str>,
    p: &Palette,
    cx: &mut Context<V>,
    on_kind: impl Fn(&mut V, ReportKind, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_dupes: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> AnyElement {
    let r_item = |id: &'static str, label: &'static str, k: ReportKind, cx: &mut Context<V>| {
        let on = kind == k;
        let cb = on_kind.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.accent).text_color(rgb(0xffffff)).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, k, cx)))
            .child(label)
    };

    let sidebar = v_flex()
        .id("rep-sb")
        .w(px(176.))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .p_2()
        .gap_0p5()
        .border_r_1()
        .border_color(p.divider)
        .child(r_item("rk-largest", "Largest Files", ReportKind::LargestFiles, cx))
        .child(r_item("rk-oldest", "Oldest Files", ReportKind::OldestFiles, cx))
        .child(r_item("rk-newest", "Newest Files", ReportKind::NewestFiles, cx))
        .child(r_item("rk-temp", "Temporary Files", ReportKind::TemporaryFiles, cx))
        .child(
            div()
                .id("rk-dupes")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| on_dupes(v, cx)))
                .child("Duplicate Files →"),
        )
        .child(r_item("rk-types", "File Types", ReportKind::FileTypes, cx))
        .child(r_item("rk-groups", "File Type Groups", ReportKind::FileTypeGroups, cx))
        .child(r_item("rk-sizes", "File Sizes", ReportKind::FileSizes, cx))
        .child(r_item("rk-names", "File Names", ReportKind::FileNames, cx))
        .child(r_item("rk-depths", "File Depths", ReportKind::FileDepths, cx))
        .child(div().h(px(1.)).my_1().bg(p.divider))
        .child(r_item("rk-similar", "Similar Folders", ReportKind::SimilarFolders, cx))
        .child(r_item("rk-orphans", "App Leftovers", ReportKind::OrphanApps, cx));

    let action_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(
            div()
                .id("rep-export")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .bg(p.accent)
                .text_xs()
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .on_click(cx.listener(move |v, _, _, cx| on_export(v, cx)))
                .child("Export CSV"),
        )
        .child(div().flex_1().min_w_0().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("{}", root_path.display())))
        .when_some(export_status.map(str::to_string), |d, msg| d.child(div().text_xs().text_color(rgb(0x3eb258)).child(msg)));

    let col_head = h_flex()
        .flex_shrink_0()
        .px_2()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(p.divider)
        .text_xs()
        .text_color(p.text_tertiary)
        .child(div().w(px(210.)).flex_shrink_0().child("Name"))
        .child(div().w(px(62.)).flex_shrink_0().text_right().child("Safety"))
        .child(div().w(px(82.)).flex_shrink_0().text_right().child("Size ▼"))
        .child(div().w(px(82.)).flex_shrink_0().text_right().child("Allocated"))
        .child(div().flex_1().min_w_0().child("Full Path / Info"));

    let mut table = v_flex()
        .id("rep-table")
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .overflow_y_scroll()
        .p_1()
        .gap_0p5();

    if report.capped {
        table = table.child(
            div()
                .flex_shrink_0()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(p.text_tertiary)
                .child(format!("Sampled first {} files for fast UI response.", MAX_REPORT_FILES)),
        );
    }

    for (i, r) in report.rows.iter().enumerate() {
        table = table.child(
            h_flex()
                .id(("rep-row", i))
                .h(px(24.))
                .flex_shrink_0()
                .overflow_hidden()
                .px_2()
                .gap_2()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .hover(|s| s.bg(p.hover))
                .child(div().w(px(210.)).flex_shrink_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(p.text).child(r.name.clone()))
                .child(div().w(px(62.)).flex_shrink_0().text_right().text_xs().text_color(r.safety_color.unwrap_or_else(|| p.text_tertiary.into())).child(r.safety))
                .child(div().w(px(82.)).flex_shrink_0().text_right().text_xs().text_color(p.text_secondary).child(format::size(r.size)))
                .child(div().w(px(82.)).flex_shrink_0().text_right().text_xs().text_color(p.text_tertiary).child(format::size(r.allocated)))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_xs().text_color(p.text_tertiary).child(r.detail.clone())),
        );
    }

    // TOTALS row (matching screenshot)
    let totals = h_flex()
        .flex_shrink_0()
        .px_2()
        .py_1()
        .gap_2()
        .border_t_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().w(px(210.)).flex_shrink_0().text_color(p.text).child("TOTALS:"))
        .child(div().w(px(62.)).flex_shrink_0())
        .child(div().w(px(82.)).flex_shrink_0().text_right().text_color(p.text).child(format::size(report.total_size)))
        .child(div().w(px(82.)).flex_shrink_0().text_right().text_color(p.text_secondary).child(format::size(report.total_allocated)))
        .child(div().flex_1().min_w_0().text_color(p.text_tertiary).child(format!("{} entries", report.rows.len())));

    // Bottom segmented proportional bar (matching screenshot)
    let bar_colors = [rgb(0x3a7bb8), rgb(0xe07e3c), rgb(0x52ba62), rgb(0x9b72e8), rgb(0x44aed6)];
    let mut seg_bar = h_flex().flex_1().h(px(30.)).rounded(theme::RADIUS_SM).overflow_hidden().bg(p.pressed);
    let denom = report.total_size.max(1) as f32;
    let shown: Vec<&ReportRow> = report.rows.iter().take(5).collect();
    if !shown.is_empty() {
        for (i, r) in shown.iter().enumerate() {
            let share = if report.total_size == 0 {
                1.0 / shown.len() as f32
            } else {
                (r.size as f32 / denom).max(0.05)
            };
            seg_bar = seg_bar.child(
                div()
                    .h_full()
                    .w(relative(share))
                    .bg(bar_colors[i % bar_colors.len()])
                    .border_r_1()
                    .border_color(rgb(0x1e2022))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .px_1()
                    .child(div().text_xs().text_color(rgb(0xffffff)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(r.name.clone())),
            );
        }
    }

    let bottom_strip = h_flex()
        .flex_shrink_0()
        .px_2()
        .py_1p5()
        .gap_3()
        .items_center()
        .border_t_1()
        .border_color(p.divider)
        .child(seg_bar)
        .child(div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(format!("Entries: {} (max {MAX_ROWS})", report.rows.len())));

    let foot = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1()
        .border_t_1()
        .border_color(p.divider)
        .text_xs()
        .text_color(p.text_tertiary)
        .justify_between()
        .child("Report generation complete.")
        .child("All file reports are enabled · Exported to config\\exports\\");

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(action_bar)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .child(sidebar)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(col_head)
                        .child(table)
                        .child(totals)
                        .child(bottom_strip),
                ),
        )
        .child(foot)
        .into_any_element()
}
