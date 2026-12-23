//! Content-aware, binary-signature, visual-image, and media metadata analyzer
//! plus safe file mover for the 4-step File Organizer (`ToolKind::FileOrganizer`).

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use rf_core::folderanalyze::smart_organizer::{
    OrganizeMode, classify_by_extension, classify_by_filename, ext_lower, is_audio_ext,
    is_doc_ext, is_image_ext, is_media_ext, is_visual_image_ext,
};

#[derive(Debug, Clone)]
pub struct OrganizerItem {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub dest_folder: String, // relative folder under target root
    pub reason: String,
    pub approved: bool,
    pub applied: Option<Result<PathBuf, String>>,
}

/// Scans `inputs` (files or folders) into initial [`OrganizerItem`]s.
pub fn scan_inputs(inputs: &[PathBuf], recursive: bool, include_hidden: bool) -> Vec<OrganizerItem> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<PathBuf> = inputs.iter().cloned().rev().collect();
    while let Some(p) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
        if meta.is_dir() {
            if !recursive && !inputs.contains(&p) {
                continue;
            }
            if let Ok(rd) = std::fs::read_dir(&p) {
                let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                children.sort();
                for ch in children.into_iter().rev() {
                    if !include_hidden {
                        if let Some(n) = ch.file_name().map(|s| s.to_string_lossy()) {
                            if n.starts_with('.') {
                                continue;
                            }
                        }
                    }
                    let ch_dir = std::fs::symlink_metadata(&ch).is_ok_and(|m| m.is_dir());
                    if ch_dir && !recursive {
                        continue;
                    }
                    stack.push(ch);
                }
            }
        } else if meta.is_file() && seen.insert(p.clone()) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(OrganizerItem {
                path: p,
                name,
                size: meta.len(),
                dest_folder: "Uncategorized".into(),
                reason: "scanned".into(),
                approved: true,
                applied: None,
            });
        }
    }
    out
}

fn read_prefix(path: &Path, max_bytes: usize) -> Vec<u8> {
    let Ok(mut f) = File::open(path) else { return Vec::new() };
    let mut buf = vec![0u8; max_bytes];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    buf
}

/// Inspects file magic bytes to classify by binary signature.
pub fn detect_binary_category(path: &Path) -> (String, String) {
    let b = read_prefix(path, 64);
    if b.is_empty() {
        return ("Other/Empty".into(), "0 bytes".into());
    }
    if b.starts_with(b"%PDF") {
        return ("Binary/PDF Documents".into(), "magic %PDF".into());
    }
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return ("Binary/Images (PNG)".into(), "magic PNG".into());
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return ("Binary/Images (JPEG)".into(), "magic JPEG".into());
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return ("Binary/Images (GIF)".into(), "magic GIF".into());
    }
    if b.starts_with(b"BM") {
        return ("Binary/Images (BMP)".into(), "magic BMP".into());
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return ("Binary/Images (TIFF)".into(), "magic TIFF".into());
    }
    if b.starts_with(b"8BPS") {
        return ("Binary/Images (PSD)".into(), "magic PSD".into());
    }
    if b.starts_with(b"RIFF") && b.len() >= 12 {
        match &b[8..12] {
            b"WEBP" => return ("Binary/Images (WEBP)".into(), "magic RIFF/WEBP".into()),
            b"WAVE" => return ("Binary/Audio (WAV)".into(), "magic RIFF/WAVE".into()),
            b"AVI " => return ("Binary/Video (AVI)".into(), "magic RIFF/AVI".into()),
            _ => {}
        }
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        let brand = String::from_utf8_lossy(&b[8..12]);
        if matches!(brand.as_ref(), "heic" | "heix" | "hevc" | "mif1" | "avif") {
            return ("Binary/Images (HEIC-AVIF)".into(), format!("ftyp {brand}"));
        }
        return ("Binary/Video (MP4-MOV)".into(), format!("ftyp {brand}"));
    }
    if b.starts_with(b"fLaC") {
        return ("Binary/Audio (FLAC)".into(), "magic fLaC".into());
    }
    if b.starts_with(b"OggS") {
        return ("Binary/Audio (OGG)".into(), "magic OggS".into());
    }
    if b.starts_with(b"ID3") || (b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xE0) == 0xE0) {
        return ("Binary/Audio (MP3-AAC)".into(), "magic MP3/ID3".into());
    }
    if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return ("Binary/Video (MKV-WebM)".into(), "magic EBML".into());
    }
    if b.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
        let ext = ext_lower(path);
        if matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") {
            return ("Binary/Office Zip Docs".into(), format!("ZIP container (.{ext})"));
        }
        return ("Binary/Archives (ZIP)".into(), "magic PK\\x03\\x04".into());
    }
    if b.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return ("Binary/Archives (7z)".into(), "magic 7z".into());
    }
    if b.starts_with(b"Rar!") {
        return ("Binary/Archives (RAR)".into(), "magic RAR".into());
    }
    if b.starts_with(&[0x1F, 0x8B]) {
        return ("Binary/Archives (GZIP)".into(), "magic GZIP".into());
    }
    if b.starts_with(b"MZ") {
        return ("Binary/Executables (PE)".into(), "magic MZ/PE".into());
    }
    if b.starts_with(b"\x7FELF") {
        return ("Binary/Executables (ELF)".into(), "magic ELF".into());
    }
    if b.starts_with(b"SQLite format 3\0") {
        return ("Binary/Databases (SQLite)".into(), "magic SQLite3".into());
    }
    let printable = b.iter().all(|c| c.is_ascii_graphic() || c.is_ascii_whitespace());
    if printable {
        return ("Binary/Plain Text".into(), "ASCII/UTF-8 text".into());
    }
    ("Binary/Other".into(), "unknown magic".into())
}

fn strip_xml_tags(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len().min(4096));
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
        if out.len() >= 4096 {
            break;
        }
    }
    out
}

fn extract_doc_text(path: &Path, ext: &str) -> String {
    if matches!(ext, "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") {
        let Ok(f) = File::open(path) else { return String::new() };
        let Ok(mut zip) = zip::ZipArchive::new(f) else { return String::new() };
        let candidates: &[&str] = match ext {
            "docx" => &["word/document.xml"],
            "xlsx" => &["xl/sharedStrings.xml", "xl/worksheets/sheet1.xml"],
            "pptx" => &["ppt/slides/slide1.xml"],
            "odt" | "ods" | "odp" => &["content.xml"],
            _ => &[],
        };
        let mut combined = String::new();
        for name in candidates {
            if let Ok(entry) = zip.by_name(name) {
                let mut xml = String::new();
                let _ = entry.take(32 * 1024).read_to_string(&mut xml);
                combined.push_str(&strip_xml_tags(&xml));
                combined.push(' ');
            }
        }
        return combined;
    }
    let bytes = read_prefix(path, 16 * 1024);
    String::from_utf8_lossy(&bytes).into_owned()
}

fn classify_doc_text(ext: &str, text: &str) -> (String, String) {
    let low = text.to_ascii_lowercase();
    if low.contains("invoice") || low.contains("subtotal") || low.contains("total due") || low.contains("receipt") || low.contains("faktur") {
        return ("Documents/Finance & Invoices".into(), format!("content-aware .{ext} (finance terms)"));
    }
    if low.contains("agreement") || low.contains("whereas") || low.contains("confidential") || low.contains("terms and conditions") {
        return ("Documents/Legal & Contracts".into(), format!("content-aware .{ext} (legal terms)"));
    }
    if low.contains("resume") || low.contains("curriculum vitae") || low.contains("work experience") {
        return ("Documents/Career & Resumes".into(), format!("content-aware .{ext} (resume terms)"));
    }
    match ext {
        "csv" | "tsv" | "xlsx" | "ods" => ("Documents/Data & Spreadsheets".into(), format!("spreadsheet .{ext}")),
        "pptx" | "odp" => ("Documents/Presentations".into(), format!("presentation .{ext}")),
        "json" | "xml" | "yml" | "yaml" | "ini" | "cfg" | "conf" => ("Documents/Config & Structured Data".into(), format!("config .{ext}")),
        "html" | "htm" => ("Documents/Web Pages".into(), format!("markup .{ext}")),
        "log" => ("Documents/Logs".into(), "log file".into()),
        "md" | "markdown" | "rst" | "tex" | "txt" => ("Documents/Notes & Text".into(), format!("text .{ext}")),
        _ => ("Documents/General".into(), format!("document .{ext}")),
    }
}

fn analyze_visual_image(path: &Path, ext: &str) -> (String, String) {
    let Ok(img) = image::open(path) else {
        return (format!("Images/{}", ext.to_uppercase()), format!("image .{ext}"));
    };
    let (w, h) = (img.width(), img.height());
    let small = img.thumbnail(32, 32).to_rgb8();
    let mut sum_luma = 0f64;
    let mut count = 0f64;
    for px in small.pixels() {
        let l = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        sum_luma += l;
        count += 1.0;
    }
    let avg_luma = if count > 0.0 { sum_luma / count } else { 128.0 };
    let ratio = if h > 0 { w as f32 / h as f32 } else { 1.0 };

    if matches!((w, h), (1920, 1080) | (2560, 1440) | (3840, 2160) | (1280, 720) | (1366, 768)) {
        return ("Images/Wallpapers & Screenshots".into(), format!("visual {w}x{h} (screen aspect)"));
    }
    if avg_luma < 55.0 {
        return ("Images/Dark Visuals".into(), format!("visual {w}x{h}, dark luma {:.0}", avg_luma));
    }
    if ratio >= 1.2 {
        ("Images/Landscapes".into(), format!("visual {w}x{h}, landscape"))
    } else if ratio <= 0.85 {
        ("Images/Portraits".into(), format!("visual {w}x{h}, portrait"))
    } else {
        ("Images/Square".into(), format!("visual {w}x{h}, square"))
    }
}

pub fn analyze_content_aware(path: &Path) -> (String, String) {
    let ext = ext_lower(path);
    if is_doc_ext(&ext) {
        let text = extract_doc_text(path, &ext);
        return classify_doc_text(&ext, &text);
    }
    if is_visual_image_ext(&ext) {
        return analyze_visual_image(path, &ext);
    }
    if is_image_ext(&ext) {
        let dest = match ext.as_str() {
            "svg" => "Images/Vectors (SVG)",
            "ico" => "Images/Icons",
            "heic" | "heif" | "avif" => "Images/Modern (HEIC-AVIF)",
            "tif" | "tiff" => "Images/TIFF",
            _ => "Images/Other",
        };
        return (dest.into(), format!("image .{ext}"));
    }
    if is_audio_ext(&ext) {
        let dest = if matches!(ext.as_str(), "flac" | "alac" | "ape" | "wav" | "aif" | "aiff") {
            "Audio/Lossless"
        } else {
            "Audio/Music"
        };
        return (dest.into(), format!("audio .{ext}"));
    }
    if is_media_ext(&ext) {
        let dest = if matches!(ext.as_str(), "mkv" | "mp4" | "mov" | "avi" | "wmv" | "m4v") {
            "Video/Movies & Clips"
        } else {
            "Video/Other"
        };
        return (dest.into(), format!("video .{ext}"));
    }
    detect_binary_category(path)
}

/// Builds a compact metadata/content summary for AI classification prompts.
pub fn build_ai_summary(path: &Path) -> String {
    let ext = ext_lower(path);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if is_doc_ext(&ext) {
        let excerpt: String = extract_doc_text(path, &ext)
            .split_whitespace()
            .take(40)
            .collect::<Vec<_>>()
            .join(" ");
        format!("file={name}; size={size}; doc_excerpt={excerpt}")
    } else if is_visual_image_ext(&ext) {
        let (_, reason) = analyze_visual_image(path, &ext);
        format!("file={name}; size={size}; {reason}")
    } else {
        let (bin, reason) = detect_binary_category(path);
        format!("file={name}; size={size}; bin={bin} ({reason})")
    }
}

pub fn analyze_item(item: &mut OrganizerItem, mode: OrganizeMode) {
    let (dest, reason) = match mode {
        OrganizeMode::ByExtension => classify_by_extension(&item.path),
        OrganizeMode::ByBinary => detect_binary_category(&item.path),
        OrganizeMode::ByFilename => classify_by_filename(&item.path),
        OrganizeMode::ContentAware | OrganizeMode::ByAi => analyze_content_aware(&item.path),
    };
    item.dest_folder = dest;
    item.reason = reason;
}

fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(filename);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| filename.to_string());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 1..10_000 {
        let next = dir.join(format!("{stem} ({i}){ext}"));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

/// Applies all approved moves under `target_root`, creating folders as needed.
pub fn apply_moves(items: &mut [OrganizerItem], target_root: &Path) -> (usize, usize, usize) {
    let mut moved = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;
    for item in items.iter_mut() {
        if !item.approved {
            skipped += 1;
            continue;
        }
        let rel = item.dest_folder.replace('/', std::path::MAIN_SEPARATOR_STR);
        let dest_dir = target_root.join(rel);
        if let Err(e) = std::fs::create_dir_all(&dest_dir) {
            item.applied = Some(Err(e.to_string()));
            errors += 1;
            continue;
        }
        let target = unique_dest(&dest_dir, &item.name);
        if target == item.path {
            skipped += 1;
            continue;
        }
        let res = std::fs::rename(&item.path, &target).or_else(|_| {
            std::fs::copy(&item.path, &target).and_then(|_| std::fs::remove_file(&item.path))
        });
        match res {
            Ok(_) => {
                item.applied = Some(Ok(target));
                moved += 1;
            }
            Err(e) => {
                item.applied = Some(Err(e.to_string()));
                errors += 1;
            }
        }
    }
    (moved, skipped, errors)
}
