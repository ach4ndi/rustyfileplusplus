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
    OwnerFiles,
    HiddenFiles,
    EmptyItems,
    ImageFiles,
    DocumentFiles,
    TextFiles,
    ArchiveFiles,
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
            ReportKind::OwnerFiles => "owner_files",
            ReportKind::HiddenFiles => "hidden_files",
            ReportKind::EmptyItems => "empty_files_folders",
            ReportKind::ImageFiles => "image_files",
            ReportKind::DocumentFiles => "document_files",
            ReportKind::TextFiles => "text_files",
            ReportKind::ArchiveFiles => "archive_files",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ReportKind::LargestFiles => "Largest Files",
            ReportKind::OldestFiles => "Oldest Files",
            ReportKind::NewestFiles => "Newest Files",
            ReportKind::TemporaryFiles => "Temporary Files",
            ReportKind::FileTypes => "File Types",
            ReportKind::FileTypeGroups => "File Type Groups",
            ReportKind::FileSizes => "File Sizes",
            ReportKind::FileNames => "File Names",
            ReportKind::FileDepths => "File Depths",
            ReportKind::SimilarFolders => "Similar Folders",
            ReportKind::OrphanApps => "App Leftovers",
            ReportKind::OwnerFiles => "Owner Files",
            ReportKind::HiddenFiles => "Hidden Files",
            ReportKind::EmptyItems => "Empty Files & Folders",
            ReportKind::ImageFiles => "Image Files",
            ReportKind::DocumentFiles => "Document Files",
            ReportKind::TextFiles => "Text Files",
            ReportKind::ArchiveFiles => "Archive Files",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportSortCol {
    Name,
    Safety,
    #[default]
    Size,
    Allocated,
    Detail,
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
    let cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
    let max_report_files = cfg.report_max_files;
    let max_rows = cfg.report_max_rows;
    let owner_limit = cfg.owner_sample_limit;
    let hidden_limit = cfg.hidden_scan_limit;
    let mut files: Vec<(u32, u64, u64, u32)> = Vec::new();
    let mut capped = false;
    let mut stack = vec![(cur, 0u32)];
    while let Some((nid, depth)) = stack.pop() {
        if t.is_dir(nid) {
            if depth < 20 && files.len() < max_report_files {
                for ch in t.children(nid) {
                    stack.push((ch, depth + 1));
                }
            }
        } else {
            let logical = t.weight(nid, Metric::Logical);
            let alloc = t.weight(nid, Metric::OnDisk);
            files.push((nid, logical, alloc, depth));
            if files.len() >= max_report_files {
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
            for (fid, logical, alloc, _) in files.into_iter().take(max_rows) {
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
            for (fid, logical, alloc, sub) in temps.into_iter().take(max_rows) {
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
            for (ext, (cnt, logical, alloc)) in list.into_iter().take(max_rows) {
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
            for (fid, logical, alloc, _) in files.into_iter().take(max_rows) {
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
            for g in sim.likely_copies.into_iter().chain(sim.similar_names.into_iter()).take(max_rows) {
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
            for o in rf_win::folderanalyze::orphans::find_orphan_candidates().into_iter().take(max_rows) {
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
        ReportKind::OwnerFiles => {
            let mut by_owner: HashMap<String, (u64, u64, u64)> = HashMap::new();
            for (fid, logical, alloc, _) in files.into_iter().take(owner_limit) {
                let fp = t.path(fid);
                let owner = rf_win::folderanalyze::permissions::read_item_security(&fp)
                    .map(|(o, _, _)| o)
                    .unwrap_or_else(|_| "Unknown".into());
                let e = by_owner.entry(owner).or_insert((0, 0, 0));
                e.0 += 1;
                e.1 += logical;
                e.2 += alloc;
            }
            let mut list: Vec<_> = by_owner.into_iter().collect();
            list.sort_by(|a, b| b.1.1.cmp(&a.1.1));
            for (owner, (cnt, logical, alloc)) in list.into_iter().take(max_rows) {
                rows.push(ReportRow {
                    name: owner,
                    safety: "—",
                    safety_color: None,
                    size: logical,
                    allocated: alloc,
                    detail: format!("{cnt} files (sampled up to 2,000)"),
                });
            }
        }
        ReportKind::HiddenFiles => {
            let mut hidden: Vec<(u32, u64, u64)> = Vec::new();
            for (fid, logical, alloc, _) in files {
                let fp = t.path(fid);
                #[cfg(windows)]
                let is_h = {
                    use std::os::windows::fs::MetadataExt;
                    std::fs::metadata(&fp).ok().is_some_and(|m| (m.file_attributes() & 0x0002) != 0)
                };
                #[cfg(not(windows))]
                let is_h = t.name(fid).starts_with('.');
                if is_h {
                    hidden.push((fid, logical, alloc));
                    if hidden.len() >= hidden_limit {
                        break;
                    }
                }
            }
            hidden.sort_by(|a, b| b.1.cmp(&a.1));
            for (fid, logical, alloc) in hidden.into_iter().take(max_rows) {
                rows.push(ReportRow {
                    name: t.name(fid).to_string(),
                    safety: "Check",
                    safety_color: Some(rgb(0xe4ae30)),
                    size: logical,
                    allocated: alloc,
                    detail: t.path(fid).to_string_lossy().into_owned(),
                });
            }
        }
        ReportKind::EmptyItems => {
            let mut stack2 = vec![cur];
            while let Some(nid) = stack2.pop() {
                if rows.len() >= max_rows {
                    break;
                }
                if t.is_dir(nid) {
                    let kids: Vec<u32> = t.children(nid).collect();
                    if kids.is_empty() && nid != cur {
                        rows.push(ReportRow {
                            name: t.name(nid).to_string(),
                            safety: "Safe",
                            safety_color: Some(rgb(0x3eb258)),
                            size: 0,
                            allocated: 0,
                            detail: format!("Empty folder · {}", t.path(nid).to_string_lossy()),
                        });
                    } else {
                        for cid in kids {
                            stack2.push(cid);
                        }
                    }
                } else if t.weight(nid, Metric::Logical) == 0 {
                    rows.push(ReportRow {
                        name: t.name(nid).to_string(),
                        safety: "Safe",
                        safety_color: Some(rgb(0x3eb258)),
                        size: 0,
                        allocated: 0,
                        detail: format!("Empty file · {}", t.path(nid).to_string_lossy()),
                    });
                }
            }
        }
        ReportKind::ImageFiles | ReportKind::DocumentFiles | ReportKind::TextFiles | ReportKind::ArchiveFiles => {
            let mut matched: Vec<(u32, u64, u64)> = files
                .into_iter()
                .filter_map(|(fid, logical, alloc, _)| {
                    let ext = Path::new(t.name(fid))
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default();
                    let ok = match kind {
                        ReportKind::ImageFiles => matches!(ext.as_str(), "png" | "apng" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "jxl" | "bmp" | "ico" | "tif" | "tiff" | "svg" | "heic" | "heif" | "psd" | "tga"),
                        ReportKind::DocumentFiles => matches!(ext.as_str(), "pdf" | "epub" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf"),
                        ReportKind::TextFiles => matches!(ext.as_str(), "txt" | "md" | "markdown" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "json" | "toml" | "yaml" | "yml" | "xml" | "rst" | "tex"),
                        ReportKind::ArchiveFiles => matches!(ext.as_str(), "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" | "bz2" | "cbz" | "cbr" | "cb7" | "iso"),
                        _ => false,
                    };
                    ok.then_some((fid, logical, alloc))
                })
                .collect();
            matched.sort_by(|a, b| b.1.cmp(&a.1));
            for (fid, logical, alloc) in matched.into_iter().take(max_rows) {
                rows.push(ReportRow {
                    name: t.name(fid).to_string(),
                    safety: "—",
                    safety_color: None,
                    size: if metric == Metric::OnDisk { alloc } else { logical },
                    allocated: alloc,
                    detail: t.path(fid).to_string_lossy().into_owned(),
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

pub fn sort_report(report: &mut BuiltReport, col: ReportSortCol, desc: bool) {
    report.rows.sort_by(|a, b| {
        let ord = match col {
            ReportSortCol::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            ReportSortCol::Safety => a.safety.cmp(b.safety),
            ReportSortCol::Size => a.size.cmp(&b.size),
            ReportSortCol::Allocated => a.allocated.cmp(&b.allocated),
            ReportSortCol::Detail => a.detail.to_ascii_lowercase().cmp(&b.detail.to_ascii_lowercase()),
        };
        if desc { ord.reverse() } else { ord }
    });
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
    sort_col: ReportSortCol,
    sort_desc: bool,
    root_path: &Path,
    export_status: Option<&str>,
    p: &Palette,
    cx: &mut Context<V>,
    on_kind: impl Fn(&mut V, ReportKind, &mut Context<V>) + 'static + Clone,
    on_sort: impl Fn(&mut V, ReportSortCol, &mut Context<V>) + 'static + Clone,
    on_export: impl Fn(&mut V, rf_core::folderanalyze::report_export::ExportFormat, &mut Context<V>) + 'static + Clone,
    on_dupes: impl Fn(&mut V, &mut Context<V>) + 'static,
    on_perms: impl Fn(&mut V, &mut Context<V>) + 'static,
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
        .child(r_item("rk-types", "File Types", ReportKind::FileTypes, cx))
        .child(r_item("rk-groups", "File Type Groups", ReportKind::FileTypeGroups, cx))
        .child(r_item("rk-sizes", "File Sizes", ReportKind::FileSizes, cx))
        .child(r_item("rk-names", "File Names", ReportKind::FileNames, cx))
        .child(r_item("rk-depths", "File Depths", ReportKind::FileDepths, cx))
        .child(div().h(px(1.)).my_1().bg(p.divider))
        .child(r_item("rk-similar", "Similar Folders", ReportKind::SimilarFolders, cx))
        .child(r_item("rk-orphans", "App Leftovers", ReportKind::OrphanApps, cx))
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
        .child(
            div()
                .id("rk-perms")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| on_perms(v, cx)))
                .child("Permission List →"),
        )
        .child(div().h(px(1.)).my_1().bg(p.divider))
        .child(r_item("rk-owner", "Owner Files", ReportKind::OwnerFiles, cx))
        .child(r_item("rk-hidden", "Hidden Files", ReportKind::HiddenFiles, cx))
        .child(r_item("rk-empty", "Empty Files & Folders", ReportKind::EmptyItems, cx))
        .child(r_item("rk-images", "Image Files", ReportKind::ImageFiles, cx))
        .child(r_item("rk-docs", "Document Files", ReportKind::DocumentFiles, cx))
        .child(r_item("rk-text", "Text Files", ReportKind::TextFiles, cx))
        .child(r_item("rk-archives", "Archive Files", ReportKind::ArchiveFiles, cx));

    let exp_btn = |id: &'static str, label: &'static str, fmt: rf_core::folderanalyze::report_export::ExportFormat, primary: bool, cx: &mut Context<V>| {
        let cb = on_export.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if primary { p.accent } else { p.divider })
            .bg(if primary { p.accent } else { p.pressed })
            .text_xs()
            .text_color(if primary { rgb(0xffffff).into() } else { p.text })
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, fmt, cx)))
            .child(label)
    };
    let action_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(exp_btn("rep-exp-csv", "CSV", rf_core::folderanalyze::report_export::ExportFormat::Csv, true, cx))
        .child(exp_btn("rep-exp-xlsx", "XLSX", rf_core::folderanalyze::report_export::ExportFormat::Xlsx, false, cx))
        .child(exp_btn("rep-exp-html", "HTML", rf_core::folderanalyze::report_export::ExportFormat::Html, false, cx))
        .child(exp_btn("rep-exp-pdf", "PDF", rf_core::folderanalyze::report_export::ExportFormat::Pdf, false, cx))
        .child(div().flex_1().min_w_0().text_xs().text_color(p.text_secondary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(format!("{}", root_path.display())))
        .when_some(export_status.map(str::to_string), |d, msg| d.child(div().text_xs().text_color(rgb(0x3eb258)).child(msg)));

    let sort_hdr = |id: &'static str, label: &'static str, col: ReportSortCol, width: Option<f32>, align_right: bool, cx: &mut Context<V>| {
        let active = sort_col == col;
        let text = if active {
            format!("{label} {}", if sort_desc { "▼" } else { "▲" })
        } else {
            label.to_string()
        };
        let cb = on_sort.clone();
        div()
            .id(id)
            .when_some(width, |d, w| d.w(px(w)).flex_shrink_0())
            .when(width.is_none(), |d| d.flex_1().min_w_0())
            .when(align_right, |d| d.text_right())
            .px_1()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .text_xs()
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(if active { p.text } else { p.text_secondary })
            .on_click(cx.listener(move |v, _, _, cx| cb(v, col, cx)))
            .child(text)
    };

    let col_head = h_flex()
        .h(px(26.))
        .flex_shrink_0()
        .px_2()
        .gap_2()
        .items_center()
        .bg(p.pressed)
        .border_b_1()
        .border_color(p.divider)
        .child(sort_hdr("rh-name", "Name", ReportSortCol::Name, Some(210.), false, cx))
        .child(sort_hdr("rh-safe", "Safety", ReportSortCol::Safety, Some(62.), true, cx))
        .child(sort_hdr("rh-size", "Size", ReportSortCol::Size, Some(82.), true, cx))
        .child(sort_hdr("rh-alloc", "Allocated", ReportSortCol::Allocated, Some(82.), true, cx))
        .child(sort_hdr("rh-detail", "Full Path / Info", ReportSortCol::Detail, None, false, cx));

    let mut table = v_flex()
        .id("rep-table")
        .size_full()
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
                .items_start()
                .overflow_hidden()
                .child(div().w(px(176.)).flex_shrink_0().h_full().overflow_hidden().child(sidebar))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_hidden()
                        .child(col_head)
                        .child(div().relative().flex_1().min_w_0().min_h_0().w_full().overflow_hidden().child(table))
                        .child(totals)
                        .child(bottom_strip),
                ),
        )
        .child(foot)
        .into_any_element()
}
