//! Tier 1 Win32 NTFS tools:
//! 1. Alternate Data Streams (ADS) & `Zone.Identifier` inspector + unblock (no admin required)
//! 2. USN Change Journal reader (`FSCTL_QUERY_USN_JOURNAL` / `FSCTL_READ_USN_JOURNAL`)
//! 3. NTFS Volume Data summary (`FSCTL_GET_NTFS_VOLUME_DATA`)

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rf_core::folderanalyze::ntfs_tools::{NtfsToolsConfig, ZoneIdentifier, parse_zone_identifier};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard, OPEN_EXISTING,
    WIN32_FIND_STREAM_DATA,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_GET_NTFS_VOLUME_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL,
    NTFS_VOLUME_DATA_BUFFER, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0,
};
use windows::core::PCWSTR;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn drive_root_of(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| format!("{}:", c.to_ascii_uppercase()))
        .unwrap_or_else(|| "C:".into())
}

#[derive(Debug, Clone)]
pub struct StreamEntry {
    pub path: PathBuf,
    pub stream_name: String,
    pub size: u64,
    pub zone: Option<ZoneIdentifier>,
}

/// Enumerates ADS streams on a single file (no admin needed).
pub fn list_file_streams(path: &Path, only_non_default: bool) -> Vec<StreamEntry> {
    let w = wide(path.as_os_str());
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let handle = unsafe {
        FindFirstStreamW(
            PCWSTR(w.as_ptr()),
            FindStreamInfoStandard,
            &mut data as *mut _ as *mut _,
            None,
        )
    };
    let Ok(handle) = handle else {
        return Vec::new();
    };
    let mut out = Vec::new();
    loop {
        let end = data.cStreamName.iter().position(|&c| c == 0).unwrap_or(data.cStreamName.len());
        let name = String::from_utf16_lossy(&data.cStreamName[..end]);
        let is_default = name.eq_ignore_ascii_case("::$DATA");
        if !only_non_default || !is_default {
            let zone = if name.to_ascii_lowercase().starts_with(":zone.identifier") {
                read_zone_identifier(path)
            } else {
                None
            };
            out.push(StreamEntry {
                path: path.to_path_buf(),
                stream_name: name,
                size: data.StreamSize.max(0) as u64,
                zone,
            });
        }
        if unsafe { FindNextStreamW(handle, &mut data as *mut _ as *mut _) }.is_err() {
            break;
        }
    }
    unsafe { let _ = FindClose(handle); }
    out
}

/// Reads and parses `:Zone.Identifier` stream on `path`.
pub fn read_zone_identifier(path: &Path) -> Option<ZoneIdentifier> {
    let ads_path = format!("{}:Zone.Identifier", path.display());
    let txt = std::fs::read_to_string(ads_path).ok()?;
    Some(parse_zone_identifier(&txt))
}

/// Removes `:Zone.Identifier` (Mark-of-the-Web) stream from `path`.
pub fn remove_zone_identifier(path: &Path) -> Result<(), String> {
    let ads_path = format!("{}:Zone.Identifier", path.display());
    std::fs::remove_file(ads_path).map_err(|e| format!("Failed to remove Zone.Identifier: {e}"))
}

/// Scans ADS streams across a file or folder (bounded by `cfg.max_stream_files`).
pub fn scan_streams(target: &Path, cfg: &NtfsToolsConfig) -> Vec<StreamEntry> {
    if target.is_file() {
        return list_file_streams(target, cfg.only_non_default_streams);
    }
    let mut out = Vec::new();
    let mut seen = 0usize;
    let mut stack = vec![target.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for ent in rd.flatten() {
            if seen >= cfg.max_stream_files.max(10) {
                return out;
            }
            let p = ent.path();
            if p.is_dir() {
                if cfg.recursive_streams {
                    stack.push(p);
                }
            } else if p.is_file() {
                seen += 1;
                out.extend(list_file_streams(&p, cfg.only_non_default_streams));
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct VolumeInfo {
    pub drive: String,
    pub serial: String,
    pub bytes_per_sector: u32,
    pub bytes_per_cluster: u32,
    pub bytes_per_file_record: u32,
    pub total_sectors: u64,
    pub total_clusters: u64,
    pub free_clusters: u64,
    pub total_reserved: u64,
    pub mft_valid_data_length: u64,
    pub mft_start_lcn: u64,
    pub mft2_start_lcn: u64,
}

pub fn query_volume_info(target: &Path) -> Result<VolumeInfo, String> {
    let drive = drive_root_of(target);
    let vol_path = format!(r"\\.\{drive}");
    let w = wide(OsStr::new(&vol_path));
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| format!("Cannot open {vol_path} (run as Administrator for raw volume info): {e}"))?;

    let mut data = NTFS_VOLUME_DATA_BUFFER::default();
    let mut returned = 0u32;
    let res = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_GET_NTFS_VOLUME_DATA,
            None,
            0,
            Some(&mut data as *mut _ as *mut _),
            std::mem::size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe { let _ = CloseHandle(handle); }
    res.map_err(|e| format!("FSCTL_GET_NTFS_VOLUME_DATA failed: {e}"))?;

    Ok(VolumeInfo {
        drive,
        serial: format!("{:016X}", data.VolumeSerialNumber),
        bytes_per_sector: data.BytesPerSector,
        bytes_per_cluster: data.BytesPerCluster,
        bytes_per_file_record: data.BytesPerFileRecordSegment,
        total_sectors: data.NumberSectors.max(0) as u64,
        total_clusters: data.TotalClusters.max(0) as u64,
        free_clusters: data.FreeClusters.max(0) as u64,
        total_reserved: data.TotalReserved.max(0) as u64,
        mft_valid_data_length: data.MftValidDataLength.max(0) as u64,
        mft_start_lcn: data.MftStartLcn.max(0) as u64,
        mft2_start_lcn: data.Mft2StartLcn.max(0) as u64,
    })
}

#[derive(Debug, Clone)]
pub struct UsnEntry {
    pub usn: i64,
    pub reason: String,
    pub file_name: String,
}

fn usn_reason_label(r: u32) -> String {
    let mut parts = Vec::new();
    if (r & 0x0000_0001) != 0 { parts.push("DataOverwrite"); }
    if (r & 0x0000_0002) != 0 { parts.push("DataExtend"); }
    if (r & 0x0000_0004) != 0 { parts.push("DataTruncate"); }
    if (r & 0x0000_0100) != 0 { parts.push("Create"); }
    if (r & 0x0000_0200) != 0 { parts.push("Delete"); }
    if (r & 0x0000_1000) != 0 { parts.push("RenameOld"); }
    if (r & 0x0000_2000) != 0 { parts.push("RenameNew"); }
    if (r & 0x0000_8000) != 0 { parts.push("BasicInfo"); }
    if (r & 0x8000_0000) != 0 { parts.push("Close"); }
    if parts.is_empty() { format!("0x{r:X}") } else { parts.join(", ") }
}

/// Reads recent USN Change Journal entries from the volume of `target` (usually requires admin).
pub fn read_usn_journal(target: &Path, max_entries: usize) -> Result<Vec<UsnEntry>, String> {
    let drive = drive_root_of(target);
    let vol_path = format!(r"\\.\{drive}");
    let w = wide(OsStr::new(&vol_path));
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| format!("Cannot open {vol_path} (USN Journal usually requires Administrator): {e}"))?;

    let mut jd = USN_JOURNAL_DATA_V0::default();
    let mut returned = 0u32;
    let q_res = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some(&mut jd as *mut _ as *mut _),
            std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut returned),
            None,
        )
    };
    if let Err(e) = q_res {
        unsafe { let _ = CloseHandle(handle); }
        return Err(format!("FSCTL_QUERY_USN_JOURNAL failed: {e}"));
    }

    let read_data = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: jd.FirstUsn,
        ReasonMask: u32::MAX,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: jd.UsnJournalID,
    };
    let mut buf = vec![0u8; 64 * 1024];
    let mut out = Vec::new();
    let r_res = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_READ_USN_JOURNAL,
            Some(&read_data as *const _ as *const _),
            std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            buf.len() as u32,
            Some(&mut returned),
            None,
        )
    };
    unsafe { let _ = CloseHandle(handle); }
    r_res.map_err(|e| format!("FSCTL_READ_USN_JOURNAL failed: {e}"))?;

    let len = returned as usize;
    let mut offset = 8usize; // skip leading next-USN i64
    while offset + 60 <= len && out.len() < max_entries {
        let rec_len = u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
        if rec_len < 60 || offset + rec_len > len {
            break;
        }
        let usn = i64::from_le_bytes(buf[offset + 24..offset + 32].try_into().unwrap_or([0; 8]));
        let reason = u32::from_le_bytes(buf[offset + 40..offset + 44].try_into().unwrap_or([0; 4]));
        let name_len = u16::from_le_bytes(buf[offset + 56..offset + 58].try_into().unwrap_or([0; 2])) as usize;
        let name_off = u16::from_le_bytes(buf[offset + 58..offset + 60].try_into().unwrap_or([0; 2])) as usize;
        let name_start = offset + name_off;
        let name_end = (name_start + name_len).min(offset + rec_len);
        let u16s: Vec<u16> = buf[name_start..name_end]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        out.push(UsnEntry {
            usn,
            reason: usn_reason_label(reason),
            file_name: String::from_utf16_lossy(&u16s),
        });
        offset += rec_len;
    }
    Ok(out)
}
