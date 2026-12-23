//! File Lock Scanner & Process Unlocker using Windows Restart Manager (`rstrtmgr.dll`)
//! with safe `taskkill /F /PID` termination. No extra crate dependencies required.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
    pub service_name: String,
    pub app_type: &'static str,
    pub restartable: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FILETIME_RM {
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RM_UNIQUE_PROCESS {
    pid: u32,
    start_time: FILETIME_RM,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RM_PROCESS_INFO {
    process: RM_UNIQUE_PROCESS,
    str_app_name: [u16; 256],
    str_service_short_name: [u16; 64],
    application_type: i32,
    app_status: u32,
    ts_session_id: u32,
    restartable: i32,
}

impl Default for RM_PROCESS_INFO {
    fn default() -> Self {
        Self {
            process: RM_UNIQUE_PROCESS::default(),
            str_app_name: [0; 256],
            str_service_short_name: [0; 64],
            application_type: 0,
            app_status: 0,
            ts_session_id: 0,
            restartable: 0,
        }
    }
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(session_handle: *mut u32, session_flags: u32, session_key: *mut u16) -> u32;
    fn RmEndSession(session_handle: u32) -> u32;
    fn RmRegisterResources(
        session_handle: u32,
        n_files: u32,
        file_names: *const *const u16,
        n_applications: u32,
        applications: *const RM_UNIQUE_PROCESS,
        n_services: u32,
        service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        session_handle: u32,
        pn_proc_info_needed: *mut u32,
        pn_proc_info: *mut u32,
        rg_affected_apps: *mut RM_PROCESS_INFO,
        lpdw_reboot_reasons: *mut u32,
    ) -> u32;
}

fn wide_str(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn utf16_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Finds processes currently holding a lock on `target` (file, or top files inside a folder).
pub fn find_locking_processes(target: &Path) -> Result<Vec<LockingProcess>, String> {
    let mut paths_to_check: Vec<Vec<u16>> = Vec::new();
    if target.is_file() {
        paths_to_check.push(wide_str(target.as_os_str()));
    } else if target.is_dir() {
        if let Ok(rd) = std::fs::read_dir(target) {
            for ent in rd.flatten().take(200) {
                let p = ent.path();
                if p.is_file() {
                    paths_to_check.push(wide_str(p.as_os_str()));
                }
            }
        }
    }
    if paths_to_check.is_empty() {
        return Ok(Vec::new());
    }
    let ptrs: Vec<*const u16> = paths_to_check.iter().map(|v| v.as_ptr()).collect();

    let mut session = 0u32;
    let mut key = [0u16; 33];
    let rc = unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) };
    if rc != 0 {
        return Err(format!("RmStartSession failed (code {rc})"));
    }

    let reg = unsafe {
        RmRegisterResources(
            session,
            ptrs.len() as u32,
            ptrs.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    };
    if reg != 0 {
        unsafe { let _ = RmEndSession(session); }
        return Err(format!("RmRegisterResources failed (code {reg})"));
    }

    let mut needed = 0u32;
    let mut count = 0u32;
    let mut reboot_reason = 0u32;
    let mut rc = unsafe {
        RmGetList(session, &mut needed, &mut count, std::ptr::null_mut(), &mut reboot_reason)
    };
    let mut out = Vec::new();
    if rc == 234 /* ERROR_MORE_DATA */ && needed > 0 {
        let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
        count = needed;
        rc = unsafe {
            RmGetList(session, &mut needed, &mut count, infos.as_mut_ptr(), &mut reboot_reason)
        };
        if rc == 0 {
            for info in infos.into_iter().take(count as usize) {
                let app_type = match info.application_type {
                    1 => "Main Window",
                    2 => "Other Window",
                    3 => "Service",
                    4 => "Explorer",
                    5 => "Console",
                    1000 => "Critical",
                    _ => "Unknown",
                };
                out.push(LockingProcess {
                    pid: info.process.pid,
                    name: utf16_to_string(&info.str_app_name),
                    service_name: utf16_to_string(&info.str_service_short_name),
                    app_type,
                    restartable: info.restartable != 0,
                });
            }
        }
    }
    unsafe { let _ = RmEndSession(session); }
    Ok(out)
}

/// Terminates process `pid` using `taskkill /F /PID`.
pub fn end_process(pid: u32) -> Result<(), String> {
    let out = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run taskkill: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("Could not terminate PID {pid}: {}", err.trim()))
    }
}
