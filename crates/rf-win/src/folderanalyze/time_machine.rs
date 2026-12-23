//! Windows Volume Shadow Copy (VSS) Time Machine backend.
//! Uses `vssadmin list shadows` (`CREATE_NO_WINDOW`), gracefully reporting when admin rights are required.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use rf_core::folderanalyze::glint_tools::{VssShadow, map_to_shadow_path, parse_vssadmin_shadows};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn list_shadows() -> Result<Vec<VssShadow>, String> {
    let out = std::process::Command::new("vssadmin")
        .args(["list", "shadows"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run vssadmin: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let shadows = parse_vssadmin_shadows(&stdout);
    if shadows.is_empty() && !out.status.success() {
        let msg = if !stderr.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        return Err(format!("Shadow Copies unavailable (Administrator rights required): {msg}"));
    }
    Ok(shadows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotItemStatus {
    Same,
    Modified,
    DeletedFromLive,
}

#[derive(Debug, Clone)]
pub struct SnapshotItem {
    pub name: String,
    pub shadow_path: PathBuf,
    pub live_path: PathBuf,
    pub size: u64,
    pub status: SnapshotItemStatus,
}

pub fn list_snapshot_folder(live_dir: &Path, shadow: &VssShadow) -> Result<Vec<SnapshotItem>, String> {
    let shadow_dir = map_to_shadow_path(live_dir, &shadow.shadow_volume)
        .ok_or_else(|| "Only local drive paths can be mapped to Shadow Copies.".to_string())?;
    let rd = std::fs::read_dir(&shadow_dir)
        .map_err(|e| format!("Cannot read snapshot folder {}: {e}", shadow_dir.display()))?;
    let mut items = Vec::new();
    for ent in rd.flatten() {
        let sp = ent.path();
        let Ok(sm) = ent.metadata() else { continue };
        let name = ent.file_name().to_string_lossy().into_owned();
        let lp = live_dir.join(&name);
        let status = match std::fs::metadata(&lp) {
            Err(_) => SnapshotItemStatus::DeletedFromLive,
            Ok(lm) if sm.is_file() && lm.len() != sm.len() => SnapshotItemStatus::Modified,
            Ok(_) => SnapshotItemStatus::Same,
        };
        items.push(SnapshotItem {
            name,
            shadow_path: sp,
            live_path: lp,
            size: sm.len(),
            status,
        });
    }
    items.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    Ok(items)
}

pub fn restore_file(shadow_path: &Path, dest: &Path) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::copy(shadow_path, dest).map(|_| ()).map_err(|e| format!("Restore failed: {e}"))
}
