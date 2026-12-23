//! Optional external CLI tool runners (`rg.exe`, `fd.exe`, `yara.exe`).
//! Always checks `<exe_dir>\tools\<name>` first, then `PATH`.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn find_tool(exe_name: &str) -> Option<PathBuf> {
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            let cand = dir.join("tools").join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct RgHit {
    pub path: PathBuf,
    pub line_number: usize,
    pub text: String,
}

pub fn run_ripgrep(root: &Path, pattern: &str, case_sensitive: bool, max_hits: usize) -> Result<Vec<RgHit>, String> {
    let exe = find_tool("rg.exe").ok_or_else(|| "rg.exe not found in tools\\ or PATH.".to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--line-number", "--no-heading", "--color=never", "--max-count=5"]);
    if !case_sensitive {
        cmd.arg("--ignore-case");
    }
    cmd.arg(pattern).arg(root).creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| format!("Failed to run rg.exe: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut hits = Vec::new();
    for line in stdout.lines() {
        if hits.len() >= max_hits {
            break;
        }
        // Format on Windows: `C:\path\file.txt:12:matching line`
        let mut parts = line.splitn(3, ':');
        let (Some(a), Some(b), Some(c)) = (parts.next(), parts.next(), parts.next()) else { continue };
        // Rejoin drive letter if present (e.g. `C` + `:\path...`)
        let (path_str, line_num, text) = if a.len() == 1 && a.as_bytes()[0].is_ascii_alphabetic() {
            let mut rest = c.splitn(2, ':');
            let ln = rest.next().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
            let tx = rest.next().unwrap_or("").to_string();
            (format!("{a}:{b}"), ln, tx)
        } else {
            (a.to_string(), b.parse::<usize>().unwrap_or(0), c.to_string())
        };
        hits.push(RgHit {
            path: PathBuf::from(path_str),
            line_number: line_num,
            text,
        });
    }
    Ok(hits)
}

pub fn run_fd(root: &Path, pattern: &str, include_hidden: bool, max_hits: usize) -> Result<Vec<PathBuf>, String> {
    let exe = find_tool("fd.exe").ok_or_else(|| "fd.exe not found in tools\\ or PATH.".to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--color=never", "--max-results", &max_hits.to_string()]);
    if include_hidden {
        cmd.arg("--hidden");
    }
    cmd.arg(pattern).arg(root).creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| format!("Failed to run fd.exe: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout.lines().map(|l| PathBuf::from(l.trim())).filter(|p| !p.as_os_str().is_empty()).collect())
}

#[derive(Debug, Clone)]
pub struct YaraHit {
    pub rule: String,
    pub path: String,
}

pub fn run_yara(rule_file: &Path, target: &Path) -> Result<Vec<YaraHit>, String> {
    let exe = find_tool("yara.exe").ok_or_else(|| "yara.exe not found in tools\\ or PATH.".to_string())?;
    let out = std::process::Command::new(exe)
        .arg("-r")
        .arg(rule_file)
        .arg(target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run yara.exe: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut hits = Vec::new();
    for line in stdout.lines() {
        if let Some((rule, path)) = line.split_once(' ') {
            hits.push(YaraHit { rule: rule.to_string(), path: path.trim().to_string() });
        }
    }
    Ok(hits)
}

/// Optional `fselect.exe` runner (returns matching file paths, one per line).
pub fn run_fselect(query: &str, root: &Path) -> Result<Vec<PathBuf>, String> {
    let exe = find_tool("fselect.exe").ok_or_else(|| "fselect.exe not found in tools\\ or PATH.".to_string())?;
    let trimmed = query.trim();
    let full = if trimmed.to_ascii_lowercase().contains(" from ") {
        trimmed.to_string()
    } else {
        format!("path FROM '{}' WHERE {}", root.display(), trimmed)
    };
    let out = std::process::Command::new(exe)
        .arg(full)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run fselect.exe: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "fselect.exe returned an error.".into() } else { err });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(stdout.lines().map(|l| PathBuf::from(l.trim())).filter(|p| !p.as_os_str().is_empty()).collect())
}

/// Optional `pdftotext.exe` (Poppler/Xpdf) extractor for layout-accurate PDF text.
pub fn run_pdftotext(pdf_path: &Path) -> Result<String, String> {
    let exe = find_tool("pdftotext.exe").ok_or_else(|| "pdftotext.exe not found in tools\\ or PATH.".to_string())?;
    let out = std::process::Command::new(exe)
        .args(["-enc", "UTF-8", "-nopgbrk"])
        .arg(pdf_path)
        .arg("-")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run pdftotext.exe: {e}"))?;
    if !out.status.success() {
        return Err("pdftotext.exe failed.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Optional `tesseract.exe` OCR extractor for screenshots and scanned images.
pub fn run_tesseract(img_path: &Path, lang: &str) -> Result<String, String> {
    let exe = find_tool("tesseract.exe").ok_or_else(|| "tesseract.exe not found in tools\\ or PATH.".to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(img_path).arg("stdout");
    if !lang.trim().is_empty() {
        cmd.args(["-l", lang.trim()]);
    }
    let out = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run tesseract.exe: {e}"))?;
    if !out.status.success() {
        return Err("tesseract.exe failed.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
