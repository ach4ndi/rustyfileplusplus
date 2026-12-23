//! Real Win32 NTFS Permissions, Owner, and SMB Share scanner for Permissions Reporter.
//! Uses `GetNamedSecurityInfoW`, `LookupAccountSidW`, `ConvertSidToStringSidW`, and `NetShareEnum`.
//! Blocking: always call off the UI thread.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rf_core::folderanalyze::perm_config::PermReporterConfig;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACCESS_DENIED_ACE, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, GetAce, GetAclInformation,
    INHERIT_ONLY_ACE, INHERITED_ACE, LookupAccountSidW, OBJECT_INHERIT_ACE,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_APPEND_DATA, FILE_DELETE_CHILD, FILE_EXECUTE, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_READ_EA, FILE_WRITE_ATTRIBUTES,
    FILE_WRITE_DATA, FILE_WRITE_EA,
};
use windows::core::{PCWSTR, PWSTR};

const DELETE_RIGHT: u32 = 0x0001_0000;
const READ_CONTROL_RIGHT: u32 = 0x0002_0000;
const WRITE_DAC_RIGHT: u32 = 0x0004_0000;
const WRITE_OWNER_RIGHT: u32 = 0x0008_0000;
const GENERIC_ALL_RIGHT: u32 = 0x1000_0000;
const FULL_CONTROL_MASK: u32 = 0x001F_01FF;
const MODIFY_MASK: u32 = 0x0013_01BF;
const RX_MASK: u32 = 0x0012_00A9;

#[derive(Debug, Clone)]
pub struct AceEntry {
    pub ace_type: &'static str, // "Allow" or "Deny"
    pub inherited: bool,
    pub account_type: &'static str, // "User", "Group", "Unknown"
    pub account: String,
    pub sid: String,
    pub basic_perms: &'static str, // "Full control", "Modify", "Read and execute", "Read", "Write", "Special"
    pub scope: &'static str,
    pub advanced_perms: String,
    pub mask: u32,
}

#[derive(Debug, Clone)]
pub struct FolderNode {
    pub path: PathBuf,
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub owner: String,
    pub modified: String,
    pub inherited: bool,
    pub aces: Vec<AceEntry>,
    pub immediate_subfolders: usize,
    pub total_subfolders: usize,
    pub non_inheriting_subfolders: usize,
}

#[derive(Debug, Clone)]
pub struct FolderPermRow {
    pub path: String,
    pub owner: String,
    pub ace: AceEntry,
}

#[derive(Debug, Clone)]
pub struct FilePermRow {
    pub path: String,
    pub owner: String,
    pub inherited: bool,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct OwnerSummary {
    pub name: String,
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ShareRow {
    pub computer: String,
    pub share_name: String,
    pub path: String,
    pub remark: String,
    pub share_type: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct PermScanProgress {
    pub folders_scanned: usize,
    pub files_scanned: usize,
    pub events_count: usize,
    pub current_path: String,
    pub finished: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PermScanData {
    pub nodes: Vec<FolderNode>,
    pub folder_rows: Vec<FolderPermRow>,
    pub file_rows: Vec<FilePermRow>,
    pub owners: Vec<OwnerSummary>,
    pub shares: Vec<ShareRow>,
    pub events: Vec<String>,
    pub progress: PermScanProgress,
}

fn wide(p: &Path) -> Vec<u16> {
    OsStr::new(p).encode_wide().chain(std::iter::once(0)).collect()
}

fn format_sid(sid: PSID) -> String {
    let mut ptr = PWSTR::null();
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut ptr) };
    if ok.is_err() || ptr.is_null() {
        return "Unknown".into();
    }
    let s = unsafe { ptr.to_string().unwrap_or_else(|_| "Unknown".into()) };
    unsafe { let _ = LocalFree(Some(HLOCAL(ptr.0 as _))); }
    s
}

fn lookup_sid(sid: PSID) -> (String, &'static str, String) {
    let sid_str = format_sid(sid);
    let mut name_buf = [0u16; 256];
    let mut dom_buf = [0u16; 256];
    let mut name_len = name_buf.len() as u32;
    let mut dom_len = dom_buf.len() as u32;
    let mut use_kind = SID_NAME_USE(0);
    let ok = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name_buf.as_mut_ptr())),
            &mut name_len,
            Some(PWSTR(dom_buf.as_mut_ptr())),
            &mut dom_len,
            &mut use_kind,
        )
    };
    if ok.is_err() {
        return (sid_str.clone(), "Unknown", sid_str);
    }
    let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
    let dom = String::from_utf16_lossy(&dom_buf[..dom_len as usize]);
    let full = if dom.is_empty() { name } else { format!("{dom}\\{name}") };
    let kind = match use_kind.0 {
        1 => "User",
        2 | 4 | 5 => "Group",
        _ => "Unknown",
    };
    (full, kind, sid_str)
}

fn basic_label(mask: u32) -> &'static str {
    if (mask & GENERIC_ALL_RIGHT) != 0 || (mask & FULL_CONTROL_MASK) == FULL_CONTROL_MASK {
        "Full control"
    } else if (mask & MODIFY_MASK) == MODIFY_MASK {
        "Modify"
    } else if (mask & RX_MASK) == RX_MASK && (mask & FILE_WRITE_DATA.0) != 0 {
        "Read and execute, Write"
    } else if (mask & RX_MASK) == RX_MASK {
        "Read and execute"
    } else if (mask & FILE_GENERIC_READ.0) == FILE_GENERIC_READ.0 && (mask & FILE_WRITE_DATA.0) == 0 {
        "Read"
    } else if (mask & FILE_GENERIC_WRITE.0) == FILE_GENERIC_WRITE.0 {
        "Write"
    } else {
        "Special"
    }
}

fn advanced_labels(mask: u32) -> String {
    if (mask & GENERIC_ALL_RIGHT) != 0 || (mask & FULL_CONTROL_MASK) == FULL_CONTROL_MASK {
        return "Full control, Traverse folder / Execute file, List folder / Read data".into();
    }
    let mut parts = Vec::new();
    if (mask & FILE_EXECUTE.0) != 0 { parts.push("Traverse / Execute"); }
    if (mask & FILE_READ_DATA.0) != 0 { parts.push("List / Read data"); }
    if (mask & FILE_READ_ATTRIBUTES.0) != 0 { parts.push("Read attributes"); }
    if (mask & FILE_READ_EA.0) != 0 { parts.push("Read ext. attr"); }
    if (mask & FILE_WRITE_DATA.0) != 0 { parts.push("Create / Write data"); }
    if (mask & FILE_APPEND_DATA.0) != 0 { parts.push("Append data"); }
    if (mask & FILE_WRITE_ATTRIBUTES.0) != 0 { parts.push("Write attributes"); }
    if (mask & FILE_WRITE_EA.0) != 0 { parts.push("Write ext. attr"); }
    if (mask & FILE_DELETE_CHILD.0) != 0 { parts.push("Delete subfolders"); }
    if (mask & DELETE_RIGHT) != 0 { parts.push("Delete"); }
    if (mask & READ_CONTROL_RIGHT) != 0 { parts.push("Read permissions"); }
    if (mask & WRITE_DAC_RIGHT) != 0 { parts.push("Change permissions"); }
    if (mask & WRITE_OWNER_RIGHT) != 0 { parts.push("Take ownership"); }
    if parts.is_empty() && (mask & FILE_GENERIC_EXECUTE.0) != 0 {
        parts.push("Execute");
    }
    parts.join(", ")
}

fn scope_label(flags: u8) -> &'static str {
    let f = flags as u32;
    let oi = (f & OBJECT_INHERIT_ACE.0) != 0;
    let ci = (f & CONTAINER_INHERIT_ACE.0) != 0;
    let io = (f & INHERIT_ONLY_ACE.0) != 0;
    match (oi, ci, io) {
        (true, true, false) => "This folder, subfolders, and files",
        (true, true, true) => "Subfolders and files only",
        (false, true, false) => "This folder and subfolders",
        (false, true, true) => "Subfolders only",
        (true, false, false) => "This folder and files",
        (true, false, true) => "Files only",
        _ => "This folder only",
    }
}

pub fn read_item_security(path: &Path) -> Result<(String, bool, Vec<AceEntry>), String> {
    let w = wide(path);
    let mut owner_sid = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();

    let err = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(w.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner_sid),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    if err.0 != 0 {
        return Err(format!("Win32 error {}", err.0));
    }

    let owner = if !owner_sid.is_invalid() {
        lookup_sid(owner_sid).0
    } else {
        "Unknown".into()
    };

    let mut aces = Vec::new();
    let mut all_inherited = true;

    if !dacl.is_null() {
        let mut info = ACL_SIZE_INFORMATION::default();
        let ok = unsafe {
            GetAclInformation(
                dacl,
                &mut info as *mut _ as *mut _,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if ok.is_ok() {
            for idx in 0..info.AceCount {
                let mut ace_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
                if unsafe { GetAce(dacl, idx, &mut ace_ptr) }.is_err() || ace_ptr.is_null() {
                    continue;
                }
                let header = unsafe { &*(ace_ptr as *const windows::Win32::Security::ACE_HEADER) };
                let inherited = ((header.AceFlags as u32) & INHERITED_ACE.0) != 0;
                if !inherited {
                    all_inherited = false;
                }
                let (ace_type, mask, sid_ptr) = match header.AceType {
                    0 => {
                        let a = unsafe { &*(ace_ptr as *const ACCESS_ALLOWED_ACE) };
                        ("Allow", a.Mask, PSID(&a.SidStart as *const u32 as *mut std::ffi::c_void))
                    }
                    1 => {
                        let a = unsafe { &*(ace_ptr as *const ACCESS_DENIED_ACE) };
                        ("Deny", a.Mask, PSID(&a.SidStart as *const u32 as *mut std::ffi::c_void))
                    }
                    _ => continue,
                };
                let (account, account_type, sid) = lookup_sid(sid_ptr);
                aces.push(AceEntry {
                    ace_type,
                    inherited,
                    account_type,
                    account,
                    sid,
                    basic_perms: basic_label(mask),
                    scope: scope_label(header.AceFlags),
                    advanced_perms: advanced_labels(mask),
                    mask,
                });
            }
        }
    } else {
        all_inherited = false;
    }

    if !sd.is_invalid() {
        unsafe { let _ = LocalFree(Some(HLOCAL(sd.0 as _))); }
    }
    if aces.is_empty() {
        all_inherited = false;
    }
    Ok((owner, all_inherited, aces))
}

fn format_modified(path: &Path) -> String {
    let Ok(m) = std::fs::metadata(path) else { return "—".into() };
    let Ok(t) = m.modified() else { return "—".into() };
    let dt: chrono::DateTime<chrono::Local> = t.into();
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn enumerate_local_shares() -> Vec<ShareRow> {
    use std::os::windows::process::CommandExt;
    let Ok(out) = std::process::Command::new("net")
        .args(["share"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "LOCAL".into());
    let mut rows = Vec::new();
    let mut in_table = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("---") {
            in_table = true;
            continue;
        }
        if !in_table || trimmed.is_empty() || trimmed.starts_with("The command completed") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 2 {
            let share_name = cols[0].to_string();
            let path = if cols[1].contains(':') || cols[1].starts_with("\\\\") {
                cols[1].to_string()
            } else {
                String::new()
            };
            let remark = if cols.len() > 2 && !path.is_empty() {
                cols[2..].join(" ")
            } else if path.is_empty() {
                cols[1..].join(" ")
            } else {
                String::new()
            };
            let share_type = if share_name.eq_ignore_ascii_case("IPC$") {
                "IPC"
            } else if path.is_empty() {
                "Other"
            } else {
                "Disk"
            };
            rows.push(ShareRow {
                computer: computer.clone(),
                share_name,
                path,
                remark,
                share_type,
            });
        }
    }
    rows
}

/// Runs a recursive permissions scan across `roots`, updating `shared` as it goes.
pub fn run_scan(
    roots: Vec<PathBuf>,
    cfg: PermReporterConfig,
    cancel: Arc<AtomicBool>,
    shared: Arc<Mutex<PermScanData>>,
) {
    let mut owner_map: HashMap<String, (u64, u64)> = HashMap::new();
    let shares = enumerate_local_shares();
    if let Ok(mut s) = shared.lock() {
        s.shares = shares;
    }

    let mut stack: Vec<(PathBuf, Option<usize>, u32)> = roots
        .into_iter()
        .rev()
        .map(|r| (r, None, 0))
        .collect();

    while let Some((dir, parent_idx, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            if let Ok(mut s) = shared.lock() {
                s.progress.cancelled = true;
                s.progress.finished = true;
            }
            return;
        }
        let (owner, inherited, aces) = match read_item_security(&dir) {
            Ok(v) => v,
            Err(e) => {
                if let Ok(mut s) = shared.lock() {
                    s.events.push(format!("{}: {e}", dir.display()));
                    s.progress.events_count = s.events.len();
                }
                continue;
            }
        };
        let modified = format_modified(&dir);
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| dir.to_string_lossy().into_owned());
        let dir_str = dir.to_string_lossy().into_owned();

        let my_idx = {
            let Ok(mut s) = shared.lock() else { return };
            let idx = s.nodes.len();
            s.nodes.push(FolderNode {
                path: dir.clone(),
                name,
                parent: parent_idx,
                children: Vec::new(),
                owner: owner.clone(),
                modified,
                inherited,
                aces: aces.clone(),
                immediate_subfolders: 0,
                total_subfolders: 0,
                non_inheriting_subfolders: 0,
            });
            if let Some(pidx) = parent_idx {
                s.nodes[pidx].children.push(idx);
                s.nodes[pidx].immediate_subfolders += 1;
                if !inherited {
                    s.nodes[pidx].non_inheriting_subfolders += 1;
                }
                let mut cur = Some(pidx);
                while let Some(c) = cur {
                    s.nodes[c].total_subfolders += 1;
                    cur = s.nodes[c].parent;
                }
            }
            for ace in &aces {
                s.folder_rows.push(FolderPermRow {
                    path: dir_str.clone(),
                    owner: owner.clone(),
                    ace: ace.clone(),
                });
            }
            s.progress.folders_scanned += 1;
            s.progress.current_path = dir_str;
            idx
        };

        let mut sub_dirs = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            if let Ok(mut s) = shared.lock() {
                s.events.push(format!("{}: cannot list directory", dir.display()));
                s.progress.events_count = s.events.len();
            }
            continue;
        };

        let mut files_here = 0usize;
        for ent in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                if let Ok(mut s) = shared.lock() {
                    s.progress.cancelled = true;
                    s.progress.finished = true;
                }
                return;
            }
            let p = ent.path();
            if !cfg.include_hidden {
                if let Some(n) = p.file_name().map(|s| s.to_string_lossy()) {
                    if n.starts_with('.') {
                        continue;
                    }
                }
            }
            let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
            if meta.is_dir() {
                if cfg.max_depth == 0 || depth < cfg.max_depth {
                    sub_dirs.push(p);
                }
            } else if meta.is_file() {
                files_here += 1;
                let sz = meta.len();
                if cfg.include_files {
                    if let Ok((f_owner, f_inh, f_aces)) = read_item_security(&p) {
                        let e = owner_map.entry(f_owner.clone()).or_insert((0, 0));
                        e.0 += 1;
                        e.1 += sz;

                        let differs = f_aces.len() != aces.len()
                            || f_aces.iter().zip(aces.iter()).any(|(a, b)| a.sid != b.sid || a.mask != b.mask || a.ace_type != b.ace_type);
                        if !cfg.only_non_inheriting_files || !f_inh || differs {
                            let reason = match (!f_inh, differs) {
                                (true, true) => "Non-inheriting and permissions differ from parent".into(),
                                (true, false) => "Non-inheriting".into(),
                                (false, true) => "Permissions differ from parent folder".into(),
                                (false, false) => "Included".into(),
                            };
                            if let Ok(mut s) = shared.lock() {
                                s.file_rows.push(FilePermRow {
                                    path: p.to_string_lossy().into_owned(),
                                    owner: f_owner,
                                    inherited: f_inh,
                                    reason,
                                });
                            }
                        }
                    }
                }
            }
        }
        sub_dirs.sort();
        for sd in sub_dirs.into_iter().rev() {
            stack.push((sd, Some(my_idx), depth + 1));
        }

        if let Ok(mut s) = shared.lock() {
            s.progress.files_scanned += files_here;
            let mut owners: Vec<OwnerSummary> = owner_map
                .iter()
                .map(|(k, &(count, bytes))| OwnerSummary { name: k.clone(), count, bytes })
                .collect();
            owners.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| b.count.cmp(&a.count)));
            s.owners = owners;
        }
    }

    if let Ok(mut s) = shared.lock() {
        s.progress.finished = true;
        s.progress.current_path.clear();
    }
}
