//! Streaming 1 MiB chunk-buffered file split and combine engine.
//! Blocking: always call off the UI thread.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rf_core::folderanalyze::split_combine::{SplitCombineConfig, part_number};

const BUF_SIZE: usize = 1 << 20; // 1 MiB

/// Splits `src` into sequential parts inside `out_dir`, each up to `chunk_bytes`.
pub fn split_file(
    src: &Path,
    out_dir: &Path,
    chunk_bytes: u64,
    cfg: &SplitCombineConfig,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<PathBuf>, String> {
    if chunk_bytes == 0 {
        return Err("Chunk size must be greater than 0.".into());
    }
    let mut input = File::open(src).map_err(|e| format!("Failed to open source: {e}"))?;
    let total = input.metadata().map(|m| m.len()).unwrap_or(0);
    let orig_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| "Source has no filename.".to_string())?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("Failed to create output dir: {e}"))?;

    let mut buf = vec![0u8; BUF_SIZE];
    let mut created = Vec::new();
    let mut done = 0u64;
    let mut part_idx = 1usize;
    let mut part_written = 0u64;
    let mut cur_out: Option<File> = None;

    loop {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let max_read = if cur_out.is_some() {
            (chunk_bytes - part_written).min(BUF_SIZE as u64) as usize
        } else {
            chunk_bytes.min(BUF_SIZE as u64) as usize
        };
        let n = input.read(&mut buf[..max_read]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if cur_out.is_none() {
            let p = out_dir.join(cfg.part_filename(&orig_name, part_idx));
            let f = File::create(&p).map_err(|e| format!("Failed to create {}: {e}", p.display()))?;
            created.push(p);
            cur_out = Some(f);
            part_written = 0;
        }
        if let Some(out) = cur_out.as_mut() {
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        part_written += n as u64;
        done += n as u64;
        progress(done, total.max(done));

        if part_written >= chunk_bytes {
            cur_out = None;
            part_idx += 1;
        }
    }

    if cfg.delete_source_after_split && !created.is_empty() {
        let _ = std::fs::remove_file(src);
    }
    Ok(created)
}

/// Combines `parts` (sorted by numeric part suffix when present) into `dest`.
pub fn combine_files(
    mut parts: Vec<PathBuf>,
    dest: &Path,
    delete_parts_after: bool,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, String> {
    if parts.is_empty() {
        return Err("No part files selected to combine.".into());
    }
    parts.sort_by(|a, b| match (part_number(a), part_number(b)) {
        (Some(na), Some(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    });
    let total: u64 = parts
        .iter()
        .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum();
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = File::create(dest).map_err(|e| format!("Failed to create {}: {e}", dest.display()))?;
    let mut buf = vec![0u8; BUF_SIZE];
    let mut done = 0u64;

    for part in &parts {
        let mut input = File::open(part).map_err(|e| format!("Failed to open {}: {e}", part.display()))?;
        loop {
            if cancelled() {
                return Err("Cancelled".into());
            }
            let n = input.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as u64;
            progress(done, total.max(done));
        }
    }

    if delete_parts_after {
        for part in &parts {
            let _ = std::fs::remove_file(part);
        }
    }
    Ok(done)
}
