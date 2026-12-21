//! Leftovers of uninstalled programs (best-effort, read-only heuristic).
//! Checks top-level folders in `%LOCALAPPDATA%` / `%APPDATA%` / `%PROGRAMDATA%`
//! that don't match known running/installed Windows or Program Files names.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct OrphanCandidate {
    pub path: PathBuf,
    pub name: String,
    pub source: &'static str,
}

const KNOWN_KEEP: &[&str] = &[
    "microsoft", "windows", "packages", "temp", "programs", "google", "mozilla",
    "nvidia", "intel", "amd", "realtek", "adobe", "discord", "steam", "epicgameslauncher",
    "vscode", "code", "git", "rustup", "cargo", "npm", "pip", "cache", "connecteddevicesplatform",
    "d3dscache", "fontcache", "iconcache", "crashdumps", "squirreltemp", "velopack", "rustyfiles",
    "package cache", "usoprivate", "usoshared", "ssh", "softwareprotection", "regid", "onedrive",
];

/// Return candidate folders in AppData/ProgramData that may be leftovers of removed apps.
pub fn find_orphan_candidates() -> Vec<OrphanCandidate> {
    let mut known: HashSet<String> = KNOWN_KEEP.iter().map(|s| s.to_string()).collect();

    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(env_key) {
            if let Ok(rd) = std::fs::read_dir(pf) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                    for tok in n.split([' ', '-', '_', '.']).filter(|t| t.len() >= 3) {
                        known.insert(tok.to_string());
                    }
                    known.insert(n);
                }
            }
        }
    }

    let roots: [(&'static str, Option<PathBuf>); 3] = [
        ("AppData\\Local", std::env::var_os("LOCALAPPDATA").map(PathBuf::from)),
        ("AppData\\Roaming", std::env::var_os("APPDATA").map(PathBuf::from)),
        ("ProgramData", std::env::var_os("PROGRAMDATA").map(PathBuf::from)),
    ];

    let mut out = Vec::new();
    for (label, maybe_root) in roots {
        let Some(root) = maybe_root else { continue };
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let low = name.to_ascii_lowercase();
            if low.starts_with('.') || known.contains(&low) || is_partial_match(&low, &known) {
                continue;
            }
            out.push(OrphanCandidate {
                path: p,
                name,
                source: label,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

fn is_partial_match(name: &str, known: &HashSet<String>) -> bool {
    name.split([' ', '-', '_', '.'])
        .filter(|t| t.len() >= 4)
        .any(|tok| known.contains(tok))
}

#[allow(dead_code)]
fn _dir_exists(p: &Path) -> bool {
    p.is_dir()
}
