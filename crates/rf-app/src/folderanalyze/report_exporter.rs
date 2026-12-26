//! Multi-format Disk Analyze report exporter: CSV, XLSX (`rust_xlsxwriter`),
//! HTML (3 selectable templates with inline bar charts), and PDF (pure-Rust PDF 1.4).
//! Reads settings from `<exe_dir>\config\report_export.json` and optionally appends
//! root/subfolder NTFS permissions via `rf_win::folderanalyze::permissions`.

use std::path::{Path, PathBuf};

use rf_core::folderanalyze::report_export::{ExportFormat, HtmlTemplate, ReportExportConfig};
use rf_core::format;

use super::reporter::{BuiltReport, ReportKind, ReportRow};

#[derive(Debug, Clone)]
pub struct ExportPermRow {
    pub path: String,
    pub owner: String,
    pub ace_type: String,
    pub inherited: bool,
    pub account: String,
    pub basic_perms: String,
    pub scope: String,
}

fn gather_permissions(root: &Path) -> Vec<ExportPermRow> {
    let mut out = Vec::new();
    let mut targets = vec![root.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(root) {
        for ent in rd.flatten().take(40) {
            let p = ent.path();
            if p.is_dir() {
                targets.push(p);
            }
        }
    }
    for dir in targets {
        if let Ok((owner, _inh, aces)) = rf_win::folderanalyze::permissions::read_item_security(&dir) {
            let p_str = dir.to_string_lossy().into_owned();
            for a in aces {
                out.push(ExportPermRow {
                    path: p_str.clone(),
                    owner: owner.clone(),
                    ace_type: a.ace_type.to_string(),
                    inherited: a.inherited,
                    account: a.account,
                    basic_perms: a.basic_perms.to_string(),
                    scope: a.scope.to_string(),
                });
            }
        }
    }
    out
}

fn limited_rows<'a>(rows: &'a [ReportRow], cfg: &ReportExportConfig) -> &'a [ReportRow] {
    if cfg.max_rows == 0 || rows.len() <= cfg.max_rows {
        rows
    } else {
        &rows[..cfg.max_rows]
    }
}

fn generated_at() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn export_report(
    report: &BuiltReport,
    kind: ReportKind,
    root_path: &Path,
    fmt: ExportFormat,
) -> Result<PathBuf, String> {
    let app_dir = crate::settings::app_dir().ok_or_else(|| "Config directory unavailable.".to_string())?;
    let du_cfg = crate::folderanalyze::settings_page::load_disk_usage_config();
    let cfg = ReportExportConfig::load(&app_dir);
    let out_dir = if !du_cfg.default_report_dir.trim().is_empty() {
        PathBuf::from(du_cfg.default_report_dir.trim())
    } else {
        let subdir = if cfg.output_subdir.trim().is_empty() { "exports" } else { cfg.output_subdir.trim() };
        app_dir.join(subdir)
    };
    export_report_to_dir(report, kind, root_path, fmt, &out_dir)
}

pub fn export_report_to_dir(
    report: &BuiltReport,
    kind: ReportKind,
    root_path: &Path,
    fmt: ExportFormat,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let app_dir = crate::settings::app_dir().ok_or_else(|| "Config directory unavailable.".to_string())?;
    let cfg = ReportExportConfig::load(&app_dir);
    std::fs::create_dir_all(out_dir).map_err(|e| format!("Could not create export folder: {e}"))?;

    let path = out_dir.join(format!("report_{}.{}", kind.csv_name(), fmt.ext()));
    let rows = limited_rows(&report.rows, &cfg);
    let perms = if cfg.include_permissions {
        gather_permissions(root_path)
    } else {
        Vec::new()
    };

    match fmt {
        ExportFormat::Csv => {
            let csv = build_csv(rows, kind, root_path, &perms, &cfg);
            std::fs::write(&path, csv).map_err(|e| e.to_string())?;
        }
        ExportFormat::Xlsx => {
            write_xlsx(&path, rows, kind, root_path, &perms, &cfg)?;
        }
        ExportFormat::Html => {
            let html = build_html(rows, kind, root_path, &perms, &cfg);
            std::fs::write(&path, html).map_err(|e| e.to_string())?;
        }
        ExportFormat::Pdf => {
            let pdf = build_pdf(rows, kind, root_path, &perms, &cfg);
            std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
        }
        ExportFormat::Json => {
            let json = build_json(rows, kind, root_path, &cfg);
            std::fs::write(&path, json).map_err(|e| e.to_string())?;
        }
        ExportFormat::Markdown => {
            let md = build_markdown(rows, kind, root_path, &cfg);
            std::fs::write(&path, md).map_err(|e| e.to_string())?;
        }
    }
    Ok(path)
}

/// Export all 23 built-in `ReportKind`s as CSV + an `index.html` summary into `out_dir`.
pub fn export_all_reports_to_dir(
    t: &rf_win::diskusage::DiskTree,
    cur: u32,
    metric: rf_win::diskusage::Metric,
    classifier: &std::sync::Arc<rf_core::classify::Classifier>,
    excluded: &[PathBuf],
    root_path: &Path,
    out_dir: &Path,
) -> Result<PathBuf, String> {
    let app_dir = crate::settings::app_dir().ok_or_else(|| "Config directory unavailable.".to_string())?;
    let cfg = ReportExportConfig::load(&app_dir);
    let bundle_dir = out_dir.join(format!("bundle_{}", chrono::Local::now().format("%Y%m%d_%H%M%S")));
    std::fs::create_dir_all(&bundle_dir).map_err(|e| format!("Could not create bundle folder: {e}"))?;
    let mut index_rows = String::new();
    for kind in ReportKind::ALL {
        let rep = super::reporter::build_report(t, cur, metric, kind, classifier, excluded, None);
        let file = format!("report_{}.csv", kind.csv_name());
        let csv = build_csv(limited_rows(&rep.rows, &cfg), kind, root_path, &[], &cfg);
        let _ = std::fs::write(bundle_dir.join(&file), csv);
        index_rows.push_str(&format!(
            "<tr><td><a href=\"{file}\">{}</a></td><td>{}</td><td>{}</td></tr>\n",
            kind.label(),
            rep.rows.len(),
            format::size(rep.total_size),
        ));
    }
    let idx_html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{} — All Reports</title><style>body{{font-family:Segoe UI,sans-serif;background:#181a1f;color:#e5e7eb;padding:24px}}table{{border-collapse:collapse;width:100%;max-width:860px}}th,td{{padding:8px 12px;border-bottom:1px solid #2d323b;text-align:left}}a{{color:#60a5fa}}</style></head><body><h2>{} — All Reports Bundle</h2><p>Root: {} | Generated: {}</p><table><thead><tr><th>Report</th><th>Entries</th><th>Total Size</th></tr></thead><tbody>{}</tbody></table></body></html>",
        cfg.report_title,
        cfg.report_title,
        root_path.display(),
        generated_at(),
        index_rows
    );
    std::fs::write(bundle_dir.join("index.html"), idx_html).map_err(|e| e.to_string())?;
    Ok(bundle_dir)
}

pub fn build_json(rows: &[ReportRow], kind: ReportKind, root_path: &Path, cfg: &ReportExportConfig) -> String {
    let total_sz: u64 = rows.iter().map(|r| r.size).sum();
    let total_al: u64 = rows.iter().map(|r| r.allocated).sum();
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "name": r.name,
                "safety": r.safety,
                "size": r.size,
                "allocated": r.allocated,
                "detail": r.detail,
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "title": cfg.report_title,
        "report": kind.label(),
        "root": root_path.display().to_string(),
        "generated_at": generated_at(),
        "entries": rows.len(),
        "total_size": total_sz,
        "total_allocated": total_al,
        "rows": items,
    }))
    .unwrap_or_else(|_| "{}".into())
}

pub fn build_markdown(rows: &[ReportRow], kind: ReportKind, root_path: &Path, cfg: &ReportExportConfig) -> String {
    let total_sz: u64 = rows.iter().map(|r| r.size).sum();
    let mut out = format!(
        "# {} — {}\n\n- **Root:** `{}`\n- **Generated:** {}\n- **Entries:** {} ({})\n\n| Name | Safety | Size | Allocated | Detail |\n| :--- | :---: | ---: | ---: | :--- |\n",
        cfg.report_title,
        kind.label(),
        root_path.display(),
        generated_at(),
        rows.len(),
        format::size(total_sz),
    );
    for r in rows {
        let esc_md = |s: &str| s.replace('|', "\\|");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            esc_md(&r.name),
            r.safety,
            format::size(r.size),
            format::size(r.allocated),
            esc_md(&r.detail),
        ));
    }
    out
}

fn csv_esc(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub fn build_csv(
    rows: &[ReportRow],
    kind: ReportKind,
    root_path: &Path,
    perms: &[ExportPermRow],
    cfg: &ReportExportConfig,
) -> String {
    let d = cfg.delimiter();
    let mut out = String::new();
    if cfg.include_summary {
        out.push_str(&format!("# {} — {}\n", cfg.report_title, kind.label()));
        out.push_str(&format!("# Root: {}\n", root_path.display()));
        if cfg.include_timestamps {
            out.push_str(&format!("# Generated: {}\n", generated_at()));
        }
        out.push_str(&format!("# Rows: {}\n", rows.len()));
    }
    if cfg.include_space_analysis {
        let mut hdr = vec!["Name"];
        if cfg.include_safety_col { hdr.push("Safety"); }
        hdr.push("SizeBytes");
        if cfg.include_allocated_col { hdr.push("AllocatedBytes"); }
        hdr.push("Detail");
        out.push_str(&hdr.join(d));
        out.push('\n');
        for r in rows {
            let mut cols = vec![csv_esc(&r.name)];
            if cfg.include_safety_col { cols.push(csv_esc(r.safety)); }
            cols.push(r.size.to_string());
            if cfg.include_allocated_col { cols.push(r.allocated.to_string()); }
            cols.push(csv_esc(&r.detail));
            out.push_str(&cols.join(d));
            out.push('\n');
        }
    }
    if cfg.include_permissions && !perms.is_empty() {
        out.push_str("\n# Permissions (ACL & Owner)\n");
        out.push_str(&["Path", "Owner", "Type", "Inherited", "Account", "BasicPermissions", "Scope"].join(d));
        out.push('\n');
        for pr in perms {
            let cols = [
                csv_esc(&pr.path),
                csv_esc(&pr.owner),
                csv_esc(&pr.ace_type),
                csv_esc(if pr.inherited { "Yes" } else { "No" }),
                csv_esc(&pr.account),
                csv_esc(&pr.basic_perms),
                csv_esc(&pr.scope),
            ];
            out.push_str(&cols.join(d));
            out.push('\n');
        }
    }
    out
}

fn write_xlsx(
    path: &Path,
    rows: &[ReportRow],
    kind: ReportKind,
    root_path: &Path,
    perms: &[ExportPermRow],
    cfg: &ReportExportConfig,
) -> Result<(), String> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let hdr_fmt = Format::new().set_bold();

    if cfg.include_summary {
        let ws = wb.add_worksheet();
        let _ = ws.set_name("Summary");
        ws.write_with_format(0, 0, "Field", &hdr_fmt).map_err(|e| e.to_string())?;
        ws.write_with_format(0, 1, "Value", &hdr_fmt).map_err(|e| e.to_string())?;
        let total_size: u64 = rows.iter().map(|r| r.size).sum();
        let total_alloc: u64 = rows.iter().map(|r| r.allocated).sum();
        let mut r = 1u32;
        for (k, v) in [
            ("Title", cfg.report_title.clone()),
            ("Report", kind.label().to_string()),
            ("Root Path", root_path.display().to_string()),
            ("Total Rows", rows.len().to_string()),
            ("Total Size", format::size(total_size)),
            ("Total Allocated", format::size(total_alloc)),
            ("Permissions Included", if cfg.include_permissions { format!("Yes ({} ACEs)", perms.len()) } else { "No".into() }),
            ("Generated", if cfg.include_timestamps { generated_at() } else { "—".into() }),
        ] {
            ws.write(r, 0, k).map_err(|e| e.to_string())?;
            ws.write(r, 1, v).map_err(|e| e.to_string())?;
            r += 1;
        }
        let _ = ws.set_column_width(0, 24);
        let _ = ws.set_column_width(1, 60);
    }

    if cfg.include_space_analysis {
        let ws = wb.add_worksheet();
        let _ = ws.set_name("Space Analysis");
        let mut c = 0u16;
        ws.write_with_format(0, c, "Name", &hdr_fmt).map_err(|e| e.to_string())?; c += 1;
        if cfg.include_safety_col {
            ws.write_with_format(0, c, "Safety", &hdr_fmt).map_err(|e| e.to_string())?; c += 1;
        }
        ws.write_with_format(0, c, "Size (Bytes)", &hdr_fmt).map_err(|e| e.to_string())?; c += 1;
        ws.write_with_format(0, c, "Size", &hdr_fmt).map_err(|e| e.to_string())?; c += 1;
        if cfg.include_allocated_col {
            ws.write_with_format(0, c, "Allocated (Bytes)", &hdr_fmt).map_err(|e| e.to_string())?; c += 1;
        }
        ws.write_with_format(0, c, "Detail", &hdr_fmt).map_err(|e| e.to_string())?;

        for (i, row) in rows.iter().enumerate() {
            let ri = (i + 1) as u32;
            let mut cc = 0u16;
            ws.write(ri, cc, &row.name).map_err(|e| e.to_string())?; cc += 1;
            if cfg.include_safety_col {
                ws.write(ri, cc, row.safety).map_err(|e| e.to_string())?; cc += 1;
            }
            ws.write(ri, cc, row.size as f64).map_err(|e| e.to_string())?; cc += 1;
            ws.write(ri, cc, format::size(row.size)).map_err(|e| e.to_string())?; cc += 1;
            if cfg.include_allocated_col {
                ws.write(ri, cc, row.allocated as f64).map_err(|e| e.to_string())?; cc += 1;
            }
            ws.write(ri, cc, &row.detail).map_err(|e| e.to_string())?;
        }
        let _ = ws.set_column_width(0, 42);
    }

    if cfg.include_permissions && !perms.is_empty() {
        let ws = wb.add_worksheet();
        let _ = ws.set_name("Permissions");
        for (ci, h) in ["Path", "Owner", "Type", "Inherited", "Account", "Basic Permissions", "Scope"].into_iter().enumerate() {
            ws.write_with_format(0, ci as u16, h, &hdr_fmt).map_err(|e| e.to_string())?;
        }
        for (i, pr) in perms.iter().enumerate() {
            let ri = (i + 1) as u32;
            ws.write(ri, 0, &pr.path).map_err(|e| e.to_string())?;
            ws.write(ri, 1, &pr.owner).map_err(|e| e.to_string())?;
            ws.write(ri, 2, &pr.ace_type).map_err(|e| e.to_string())?;
            ws.write(ri, 3, if pr.inherited { "Yes" } else { "No" }).map_err(|e| e.to_string())?;
            ws.write(ri, 4, &pr.account).map_err(|e| e.to_string())?;
            ws.write(ri, 5, &pr.basic_perms).map_err(|e| e.to_string())?;
            ws.write(ri, 6, &pr.scope).map_err(|e| e.to_string())?;
        }
        let _ = ws.set_column_width(0, 46);
        let _ = ws.set_column_width(4, 28);
    }

    wb.save(path).map_err(|e| e.to_string())
}

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn build_html(
    rows: &[ReportRow],
    kind: ReportKind,
    root_path: &Path,
    perms: &[ExportPermRow],
    cfg: &ReportExportConfig,
) -> String {
    let (bg, card, fg, muted, border, accent, pad) = match cfg.html_template {
        HtmlTemplate::ModernDark => ("#0f1210", "#181d1a", "#ecf2ee", "#9aa89f", "#27302a", "#22c55e", "8px 10px"),
        HtmlTemplate::CleanLight => ("#f8fafc", "#ffffff", "#0f172a", "#475569", "#e2e8f0", "#0f766e", "8px 10px"),
        HtmlTemplate::CompactTable => ("#ffffff", "#f8fafc", "#111827", "#6b7280", "#d1d5db", "#2563eb", "3px 6px"),
    };
    let max_sz = rows.iter().map(|r| r.size).max().unwrap_or(1).max(1);
    let total_sz: u64 = rows.iter().map(|r| r.size).sum();

    let mut out = format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>{}</title><style>\
        body{{margin:0;padding:24px;background:{bg};color:{fg};font-family:Segoe UI,system-ui,sans-serif;}}\
        h1{{margin:0 0 6px;font-size:22px;}} h2{{margin:22px 0 8px;font-size:15px;color:{accent};}}\
        .meta{{color:{muted};font-size:12px;margin-bottom:16px;}}\
        .card{{background:{card};border:1px solid {border};border-radius:8px;padding:12px;margin-bottom:16px;}}\
        table{{width:100%;border-collapse:collapse;font-size:12px;background:{card};border:1px solid {border};}}\
        th,td{{padding:{pad};border-bottom:1px solid {border};text-align:left;}}\
        th{{color:{muted};font-weight:600;}}\
        .bar{{height:6px;background:{border};border-radius:99px;overflow:hidden;min-width:80px;}}\
        .bar>i{{display:block;height:100%;background:{accent};}}\
        </style></head><body>",
        html_esc(&cfg.report_title),
    );
    out.push_str(&format!("<h1>{} — {}</h1>", html_esc(&cfg.report_title), html_esc(kind.label())));
    if cfg.include_summary {
        let ts = if cfg.include_timestamps { format!(" · Generated {}", generated_at()) } else { String::new() };
        out.push_str(&format!(
            "<div class='meta'>Root: {}{ts}</div><div class='card'><b>{}</b> items · Total size: <b>{}</b></div>",
            html_esc(&root_path.display().to_string()),
            rows.len(),
            format::size(total_sz),
        ));
    }
    if cfg.include_space_analysis {
        out.push_str("<h2>Space Analysis</h2><table><thead><tr><th>Name</th>");
        if cfg.include_safety_col { out.push_str("<th>Safety</th>"); }
        out.push_str("<th>Size</th><th>Share</th>");
        if cfg.include_allocated_col { out.push_str("<th>Allocated</th>"); }
        out.push_str("<th>Detail</th></tr></thead><tbody>");
        for r in rows {
            let pct = (r.size as f64 / max_sz as f64 * 100.0).clamp(0.0, 100.0);
            out.push_str(&format!("<tr><td>{}</td>", html_esc(&r.name)));
            if cfg.include_safety_col { out.push_str(&format!("<td>{}</td>", html_esc(r.safety))); }
            out.push_str(&format!(
                "<td>{}</td><td><div class='bar'><i style='width:{pct:.1}%'></i></div></td>",
                format::size(r.size)
            ));
            if cfg.include_allocated_col { out.push_str(&format!("<td>{}</td>", format::size(r.allocated))); }
            out.push_str(&format!("<td>{}</td></tr>", html_esc(&r.detail)));
        }
        out.push_str("</tbody></table>");
    }
    if cfg.include_permissions && !perms.is_empty() {
        out.push_str("<h2>Permissions (ACL &amp; Owner)</h2><table><thead><tr><th>Path</th><th>Owner</th><th>Type</th><th>Inherited</th><th>Account</th><th>Basic Permissions</th><th>Scope</th></tr></thead><tbody>");
        for pr in perms {
            out.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_esc(&pr.path),
                html_esc(&pr.owner),
                html_esc(&pr.ace_type),
                if pr.inherited { "Yes" } else { "No" },
                html_esc(&pr.account),
                html_esc(&pr.basic_perms),
                html_esc(&pr.scope),
            ));
        }
        out.push_str("</tbody></table>");
    }
    out.push_str("</body></html>");
    out
}

fn pdf_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Minimal pure-Rust multi-page PDF 1.4 writer (Helvetica, Letter 612×792).
pub fn build_pdf(
    rows: &[ReportRow],
    kind: ReportKind,
    root_path: &Path,
    perms: &[ExportPermRow],
    cfg: &ReportExportConfig,
) -> Vec<u8> {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("{} - {}", cfg.report_title, kind.label()));
    lines.push(format!("Root: {}", root_path.display()));
    if cfg.include_timestamps {
        lines.push(format!("Generated: {}", generated_at()));
    }
    if cfg.include_summary {
        let total_sz: u64 = rows.iter().map(|r| r.size).sum();
        lines.push(format!("Summary: {} items | Total size: {}", rows.len(), format::size(total_sz)));
    }
    lines.push(String::new());
    if cfg.include_space_analysis {
        lines.push("=== Space Analysis ===".into());
        for r in rows.iter().take(400) {
            let name: String = r.name.chars().take(44).collect();
            let det: String = r.detail.chars().take(28).collect();
            lines.push(format!("{:<44} {:>10}  {}", name, format::size(r.size), det));
        }
        lines.push(String::new());
    }
    if cfg.include_permissions && !perms.is_empty() {
        lines.push("=== Permissions (ACL & Owner) ===".into());
        for pr in perms.iter().take(200) {
            let p: String = pr.path.chars().take(34).collect();
            let a: String = pr.account.chars().take(24).collect();
            lines.push(format!("{:<34} {:<5} {:<24} {}", p, pr.ace_type, a, pr.basic_perms));
        }
    }

    let per_page = 52usize;
    let chunks: Vec<&[String]> = if lines.is_empty() { vec![&[]] } else { lines.chunks(per_page).collect() };

    let mut objs: Vec<Vec<u8>> = Vec::new();
    // 1: Catalog, 2: Pages, 3: Font
    objs.push(Vec::new()); // placeholder
    objs.push(Vec::new()); // placeholder
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());

    let mut page_ids = Vec::new();
    for chunk in &chunks {
        let mut stream = String::from("BT\n/F1 8 Tf\n12 TL\n36 756 Td\n");
        for (i, line) in chunk.iter().enumerate() {
            if i == 0 {
                stream.push_str(&format!("({}) Tj\n", pdf_esc(line)));
            } else {
                stream.push_str(&format!("T* ({}) Tj\n", pdf_esc(line)));
            }
        }
        stream.push_str("ET\n");
        let content_id = objs.len() + 1;
        objs.push(format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), stream).into_bytes());
        let page_id = objs.len() + 1;
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        page_ids.push(page_id);
    }

    objs[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    let kids: String = page_ids.iter().map(|id| format!("{id} 0 R")).collect::<Vec<_>>().join(" ");
    objs[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", page_ids.len()).into_bytes();

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, body) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n", objs.len() + 1).as_bytes());
    pdf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_csv_html_and_pdf() {
        let rows = vec![ReportRow {
            name: "alpha.bin".into(),
            safety: "Safe",
            safety_color: None,
            size: 1024,
            allocated: 4096,
            detail: "test row".into(),
        }];
        let cfg = ReportExportConfig::default();
        let root = Path::new("C:\\test");
        let csv = build_csv(&rows, ReportKind::LargestFiles, root, &[], &cfg);
        assert!(csv.contains("alpha.bin"));
        let html = build_html(&rows, ReportKind::LargestFiles, root, &[], &cfg);
        assert!(html.contains("<table>") && html.contains("alpha.bin"));
        let pdf = build_pdf(&rows, ReportKind::LargestFiles, root, &[], &cfg);
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        let json = build_json(&rows, ReportKind::LargestFiles, root, &cfg);
        assert!(json.contains("\"alpha.bin\"") && json.contains("\"total_size\""));
        let md = build_markdown(&rows, ReportKind::LargestFiles, root, &cfg);
        assert!(md.contains("| alpha.bin |"));
    }
}
