//! Core config, query parsing, ranking, and snippet extraction for Advanced Search
//! `Document` mode (inspired by `prash-p/anything`, `alrece/pivotsearch`, and `ltspace/dowse`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSearchConfig {
    pub enabled: bool,
    pub max_file_size_mb: u64,
    pub max_snippet_chars: usize,
    pub index_pdf: bool,
    pub index_office: bool,
    pub index_odf: bool,
    pub index_epub: bool,
    pub index_text_code: bool,
    pub index_html_md: bool,
    pub ocr_enabled: bool,
    pub ocr_lang: String,
    pub skip_cloud_placeholders: bool,
    pub excluded_dirs: String,
}

impl Default for DocSearchConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_file_size_mb: 25,
            max_snippet_chars: 180,
            index_pdf: true,
            index_office: true,
            index_odf: true,
            index_epub: true,
            index_text_code: true,
            index_html_md: true,
            ocr_enabled: false,
            ocr_lang: "eng".into(),
            skip_cloud_placeholders: true,
            excluded_dirs: ".git;node_modules;target;dist;build;.cache".into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum DocCategory {
    #[default]
    All,
    Pdf,
    Office,
    Odf,
    Epub,
    HtmlMdTxt,
    Code,
    Images,
}

impl DocCategory {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Pdf,
        Self::Office,
        Self::Odf,
        Self::Epub,
        Self::HtmlMdTxt,
        Self::Code,
        Self::Images,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Docs",
            Self::Pdf => "PDF",
            Self::Office => "Office",
            Self::Odf => "ODF",
            Self::Epub => "EPUB",
            Self::HtmlMdTxt => "HTML/MD/TXT",
            Self::Code => "Code",
            Self::Images => "Images (OCR)",
        }
    }

    pub fn classify_ext(ext: &str) -> Option<Self> {
        let e = ext.to_ascii_lowercase();
        match e.as_str() {
            "pdf" => Some(Self::Pdf),
            "docx" | "xlsx" | "pptx" | "docm" | "xlsm" | "pptm" => Some(Self::Office),
            "odt" | "ods" | "odp" => Some(Self::Odf),
            "epub" => Some(Self::Epub),
            "html" | "htm" | "md" | "markdown" | "txt" | "rtf" | "csv" | "tsv" | "log" | "rst" | "tex" | "nfo" => {
                Some(Self::HtmlMdTxt)
            }
            "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "cs" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
            | "json" | "toml" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf" | "sql" | "sh" | "ps1"
            | "css" => Some(Self::Code),
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => Some(Self::Images),
            _ => None,
        }
    }

    pub fn matches_ext(self, ext: &str) -> bool {
        match (self, Self::classify_ext(ext)) {
            (Self::All, Some(Self::Images)) => false, // OCR images only when explicitly enabled/chosen
            (Self::All, Some(_)) => true,
            (want, Some(got)) => want == got,
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DocHit {
    pub path: PathBuf,
    pub size: u64,
    pub category: DocCategory,
    pub match_count: usize,
    pub score: i32,
    pub snippet: String,
    pub engine: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocQuery {
    pub terms: Vec<String>,
    pub phrases: Vec<String>,
    pub excludes: Vec<String>,
}

/// Parse a document search query supporting `"exact phrase"`, `!exclude`, and AND terms.
pub fn parse_doc_query(input: &str) -> DocQuery {
    let mut q = DocQuery::default();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] == '"' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            let phrase: String = chars[start..i].iter().collect::<String>().trim().to_lowercase();
            if !phrase.is_empty() {
                q.phrases.push(phrase);
            }
            if i < chars.len() {
                i += 1;
            }
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let tok: String = chars[start..i].iter().collect::<String>().trim().to_lowercase();
            if let Some(neg) = tok.strip_prefix('!') {
                if !neg.is_empty() {
                    q.excludes.push(neg.to_string());
                }
            } else if !tok.is_empty() {
                q.terms.push(tok);
            }
        }
    }
    q
}

impl DocQuery {
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.phrases.is_empty()
    }
}

/// Lightweight HTML/XML tag stripper with basic entity decoding.
pub fn strip_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    let mut in_skip = false;
    let mut tag_buf = String::new();
    for c in input.chars() {
        if in_tag {
            if c == '>' {
                in_tag = false;
                let tl = tag_buf.trim().to_ascii_lowercase();
                if tl.starts_with("script") || tl.starts_with("style") {
                    in_skip = true;
                } else if tl.starts_with("/script") || tl.starts_with("/style") {
                    in_skip = false;
                }
                tag_buf.clear();
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            } else {
                tag_buf.push(c);
            }
            continue;
        }
        if c == '<' {
            in_tag = true;
            tag_buf.clear();
            continue;
        }
        if !in_skip {
            out.push(c);
        }
    }
    let decoded = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Score a document's filename + extracted text against `q`, returning `(score, match_count, snippet)`.
pub fn score_and_snippet(name: &str, text: &str, q: &DocQuery, max_snippet_chars: usize) -> Option<(i32, usize, String)> {
    if q.is_empty() {
        return None;
    }
    let name_l = name.to_lowercase();
    let text_l = text.to_lowercase();

    for neg in &q.excludes {
        if name_l.contains(neg) || text_l.contains(neg) {
            return None;
        }
    }

    let mut total_hits = 0usize;
    let mut score = 0i32;
    let mut first_pos: Option<usize> = None;

    for phrase in &q.phrases {
        let in_name = name_l.contains(phrase);
        let cnt = text_l.matches(phrase).count();
        if !in_name && cnt == 0 {
            return None;
        }
        if in_name {
            score += 40;
        }
        score += 25 + (cnt.min(20) as i32 * 3);
        total_hits += cnt + usize::from(in_name);
        if first_pos.is_none() {
            first_pos = text_l.find(phrase);
        }
    }

    for term in &q.terms {
        let in_name = name_l.contains(term);
        let cnt = text_l.matches(term).count();
        if !in_name && cnt == 0 {
            return None;
        }
        if in_name {
            score += 20;
        }
        score += 10 + (cnt.min(20) as i32 * 2);
        total_hits += cnt + usize::from(in_name);
        if first_pos.is_none() {
            first_pos = text_l.find(term);
        }
    }

    let snippet = extract_snippet(text, first_pos.unwrap_or(0), max_snippet_chars);
    Some((score, total_hits, snippet))
}

fn extract_snippet(text: &str, byte_pos: usize, max_chars: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let max_c = max_chars.max(40);
    let safe_pos = text.floor_char_boundary(byte_pos.min(text.len()));
    let before = &text[..safe_pos];
    let back_chars = max_c / 3;
    let start_char = before.chars().count().saturating_sub(back_chars);
    let start_byte = before.char_indices().nth(start_char).map(|(i, _)| i).unwrap_or(0);
    let slice: String = text[start_byte..].chars().take(max_c).collect();
    let compact = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    let prefix = if start_byte > 0 { "…" } else { "" };
    let suffix = if start_byte + slice.len() < text.len() { "…" } else { "" };
    format!("{prefix}{compact}{suffix}")
}

/// Lightweight fallback PDF text extractor for uncompressed/literal string streams.
pub fn extract_pdf_strings_fallback(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            i += 1;
            let mut cur = Vec::new();
            let mut escaped = false;
            while i < bytes.len() {
                let b = bytes[i];
                i += 1;
                if escaped {
                    cur.push(b);
                    escaped = false;
                    continue;
                }
                if b == b'\\' {
                    escaped = true;
                    continue;
                }
                if b == b')' {
                    break;
                }
                if (0x20..=0x7e).contains(&b) {
                    cur.push(b);
                }
            }
            if cur.len() >= 3 && cur.iter().any(|b| b.is_ascii_alphabetic()) {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&String::from_utf8_lossy(&cur));
                if out.len() >= 512 * 1024 {
                    break;
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_and_xml_markup() {
        let html = "<html><head><style>body{color:red}</style></head><body><h1>Hello &amp; Welcome</h1><p>World</p></body></html>";
        assert_eq!(strip_markup(html), "Hello & Welcome World");
    }

    #[test]
    fn parses_phrases_terms_and_excludes() {
        let q = parse_doc_query("\"quarterly report\" finance !draft");
        assert_eq!(q.phrases, vec!["quarterly report"]);
        assert_eq!(q.terms, vec!["finance"]);
        assert_eq!(q.excludes, vec!["draft"]);
    }

    #[test]
    fn scores_and_extracts_snippet() {
        let q = parse_doc_query("\"rust search\" desktop");
        let text = "This is a local desktop utility built with rust search indexing for offline documents.";
        let (score, hits, snip) = score_and_snippet("notes.md", text, &q, 60).unwrap();
        assert!(score > 0);
        assert!(hits >= 2);
        assert!(snip.contains("rust search") || snip.contains("desktop"));

        let q_excl = parse_doc_query("desktop !offline");
        assert!(score_and_snippet("notes.md", text, &q_excl, 60).is_none());
    }
}
