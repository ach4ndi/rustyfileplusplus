//! Document text extraction and offline full-text search backend for Advanced Search
//! `Document` mode (zero new Rust dependencies; uses existing `zip` crate + optional
//! `pdftotext.exe` / `tesseract.exe` from `<exe_dir>\tools\`).

use std::io::Read;
use std::path::Path;

use rf_core::folderanalyze::doc_search::{
    DocCategory, DocHit, DocQuery, DocSearchConfig, extract_pdf_strings_fallback, parse_doc_query, score_and_snippet,
    strip_markup,
};

use crate::folderanalyze::ext_search::{find_tool, run_pdftotext, run_tesseract};

fn read_zip_xml_text(path: &Path, match_entry: impl Fn(&str) -> bool) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{e}"))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{e}"))?;
    let mut combined = String::new();
    for i in 0..z.len() {
        let Ok(mut ent) = z.by_index(i) else { continue };
        let Ok(raw_name) = ent.name() else { continue };
        let name = raw_name.to_ascii_lowercase();
        if !match_entry(&name) {
            continue;
        }
        let mut buf = String::new();
        if ent.read_to_string(&mut buf).is_ok() {
            let stripped = strip_markup(&buf);
            if !stripped.is_empty() {
                if !combined.is_empty() {
                    combined.push(' ');
                }
                combined.push_str(&stripped);
                if combined.len() >= 1024 * 1024 {
                    break;
                }
            }
        }
    }
    Ok(combined)
}

/// Extract searchable plain text from a supported document, returning `(text, engine_label)`.
pub fn extract_document_text(path: &Path, cat: DocCategory, cfg: &DocSearchConfig) -> Result<(String, &'static str), String> {
    match cat {
        DocCategory::Pdf => {
            if find_tool("pdftotext.exe").is_some() {
                if let Ok(txt) = run_pdftotext(path) {
                    return Ok((txt, "pdftotext.exe"));
                }
            }
            let bytes = std::fs::read(path).map_err(|e| format!("{e}"))?;
            Ok((extract_pdf_strings_fallback(&bytes), "built-in-pdf"))
        }
        DocCategory::Office => {
            let txt = read_zip_xml_text(path, |n| {
                n == "word/document.xml"
                    || n.starts_with("word/header")
                    || n.starts_with("word/footer")
                    || n == "xl/sharedstrings.xml"
                    || n.starts_with("xl/worksheets/sheet")
                    || (n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
            })?;
            Ok((txt, "built-in-zip"))
        }
        DocCategory::Odf => {
            let txt = read_zip_xml_text(path, |n| n == "content.xml")?;
            Ok((txt, "built-in-zip"))
        }
        DocCategory::Epub => {
            let txt = read_zip_xml_text(path, |n| n.ends_with(".xhtml") || n.ends_with(".html") || n.ends_with(".htm"))?;
            Ok((txt, "built-in-zip"))
        }
        DocCategory::HtmlMdTxt => {
            let bytes = std::fs::read(path).map_err(|e| format!("{e}"))?;
            let raw = String::from_utf8_lossy(&bytes);
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let txt = if ext == "html" || ext == "htm" {
                strip_markup(&raw)
            } else {
                raw.into_owned()
            };
            Ok((txt, "built-in"))
        }
        DocCategory::Code => {
            let bytes = std::fs::read(path).map_err(|e| format!("{e}"))?;
            Ok((String::from_utf8_lossy(&bytes).into_owned(), "built-in"))
        }
        DocCategory::Images => {
            if !cfg.ocr_enabled {
                return Err("OCR disabled".into());
            }
            let txt = run_tesseract(path, &cfg.ocr_lang)?;
            Ok((txt, "tesseract.exe"))
        }
        DocCategory::All => Err("Unsupported".into()),
    }
}

fn is_cloud_placeholder(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_OFFLINE (0x1000) | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS (0x0040_0000)
        (meta.file_attributes() & (0x1000 | 0x0040_0000)) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// Search document contents under `root` (bounded to 8,000 scanned files / 500 hits).
pub fn search_documents(root: &Path, query_str: &str, filter_cat: DocCategory, cfg: &DocSearchConfig) -> Vec<DocHit> {
    let q: DocQuery = parse_doc_query(query_str);
    if q.is_empty() {
        return Vec::new();
    }
    let excl: Vec<String> = cfg
        .excluded_dirs
        .split([';', ','])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let max_bytes = if cfg.max_file_size_mb == 0 { u64::MAX } else { cfg.max_file_size_mb.saturating_mul(1024 * 1024) };

    let mut hits = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            visited += 1;
            if visited > 8_000 || hits.len() >= 500 {
                break;
            }
            let p = ent.path();
            let Ok(meta) = ent.metadata() else { continue };
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if meta.is_dir() {
                if !excl.iter().any(|e| name.eq_ignore_ascii_case(e)) {
                    stack.push(p);
                }
                continue;
            }
            if meta.len() > max_bytes || (cfg.skip_cloud_placeholders && is_cloud_placeholder(&meta)) {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !filter_cat.matches_ext(ext) {
                continue;
            }
            let Some(cat) = DocCategory::classify_ext(ext) else { continue };
            let allowed = match cat {
                DocCategory::Pdf => cfg.index_pdf,
                DocCategory::Office => cfg.index_office,
                DocCategory::Odf => cfg.index_odf,
                DocCategory::Epub => cfg.index_epub,
                DocCategory::HtmlMdTxt => cfg.index_html_md,
                DocCategory::Code => cfg.index_text_code,
                DocCategory::Images => cfg.ocr_enabled,
                DocCategory::All => false,
            };
            if !allowed {
                continue;
            }
            let Ok((text, engine)) = extract_document_text(&p, cat, cfg) else { continue };
            if let Some((score, match_count, snippet)) = score_and_snippet(&name, &text, &q, cfg.max_snippet_chars) {
                hits.push(DocHit {
                    path: p,
                    size: meta.len(),
                    category: cat,
                    match_count,
                    score,
                    snippet,
                    engine,
                });
            }
        }
        if visited > 8_000 || hits.len() >= 500 {
            break;
        }
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    hits
}
