//! Win32 batch timestamp (`SetFileTime`) & attribute (`SetFileAttributesW`) helpers,
//! plus lightweight pure-Rust JPEG EXIF DateTime scanning.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use rf_core::folderanalyze::time_attrs::{AttrTri, DateTimeParts, ExifTimeKind, parse_datetime};
use windows::Win32::Foundation::{CloseHandle, FILETIME, SYSTEMTIME};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_WRITE_ATTRIBUTES, GetFileAttributesW, GetFileTime, OPEN_EXISTING, SetFileAttributesW,
    SetFileTime,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
use windows::core::PCWSTR;

fn wide(p: &Path) -> Vec<u16> {
    OsStr::new(p).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn now_parts() -> DateTimeParts {
    let st = unsafe { GetLocalTime() };
    DateTimeParts {
        year: st.wYear as i32,
        month: st.wMonth as u32,
        day: st.wDay as u32,
        hour: st.wHour as u32,
        minute: st.wMinute as u32,
        second: st.wSecond as u32,
    }
}

pub fn local_parts_to_filetime(dt: DateTimeParts) -> Option<FILETIME> {
    if !dt.valid() {
        return None;
    }
    let local = SYSTEMTIME {
        wYear: dt.year as u16,
        wMonth: dt.month as u16,
        wDayOfWeek: 0,
        wDay: dt.day as u16,
        wHour: dt.hour as u16,
        wMinute: dt.minute as u16,
        wSecond: dt.second as u16,
        wMilliseconds: 0,
    };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_err() {
            return None;
        }
        if SystemTimeToFileTime(&utc, &mut ft).is_err() {
            return None;
        }
    }
    Some(ft)
}

pub fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn u64_to_filetime(v: u64) -> FILETIME {
    FILETIME {
        dwLowDateTime: (v & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (v >> 32) as u32,
    }
}

pub fn shift_filetime(ft: FILETIME, delta_secs: i64) -> FILETIME {
    let ticks = filetime_to_u64(ft) as i128;
    let d = (delta_secs as i128) * 10_000_000;
    let next = (ticks + d).max(0) as u64;
    u64_to_filetime(next)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FileTimes {
    pub created: FILETIME,
    pub accessed: FILETIME,
    pub modified: FILETIME,
}

pub fn get_file_times(path: &Path) -> std::io::Result<FileTimes> {
    let w = wide(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            0x0080, // FILE_READ_ATTRIBUTES
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
    let mut t = FileTimes::default();
    let res = unsafe { GetFileTime(handle, Some(&mut t.created), Some(&mut t.accessed), Some(&mut t.modified)) };
    unsafe { let _ = CloseHandle(handle); }
    res.map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
    Ok(t)
}

pub fn set_file_times(
    path: &Path,
    created: Option<FILETIME>,
    accessed: Option<FILETIME>,
    modified: Option<FILETIME>,
) -> std::io::Result<()> {
    if created.is_none() && accessed.is_none() && modified.is_none() {
        return Ok(());
    }
    let w = wide(path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            FILE_WRITE_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
    let res = unsafe {
        SetFileTime(
            handle,
            created.as_ref().map(|x| x as *const FILETIME),
            accessed.as_ref().map(|x| x as *const FILETIME),
            modified.as_ref().map(|x| x as *const FILETIME),
        )
    };
    unsafe { let _ = CloseHandle(handle); }
    res.map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AttrChanges {
    pub readonly: AttrTri,
    pub archive: AttrTri,
    pub hidden: AttrTri,
    pub system: AttrTri,
}

impl AttrChanges {
    pub fn any(self) -> bool {
        self.readonly != AttrTri::Unchanged
            || self.archive != AttrTri::Unchanged
            || self.hidden != AttrTri::Unchanged
            || self.system != AttrTri::Unchanged
    }
}

pub fn apply_attr_changes(path: &Path, changes: AttrChanges) -> std::io::Result<()> {
    if !changes.any() {
        return Ok(());
    }
    let w = wide(path);
    let cur = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    if cur == u32::MAX {
        return Err(std::io::Error::last_os_error());
    }
    let mut next = cur;
    let mut apply = |bit: u32, tri: AttrTri| match tri {
        AttrTri::Unchanged => {}
        AttrTri::Set => next |= bit,
        AttrTri::Clear => next &= !bit,
    };
    apply(FILE_ATTRIBUTE_READONLY.0, changes.readonly);
    apply(FILE_ATTRIBUTE_ARCHIVE.0, changes.archive);
    apply(FILE_ATTRIBUTE_HIDDEN.0, changes.hidden);
    apply(FILE_ATTRIBUTE_SYSTEM.0, changes.system);
    if next == 0 {
        next = FILE_ATTRIBUTE_NORMAL.0;
    }
    if next != cur {
        unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(next)) }
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
    }
    Ok(())
}

/// Best-effort pure-Rust EXIF DateTime scan on the first 128 KB of a JPEG file.
pub fn read_jpeg_exif_time(path: &Path, kind: ExifTimeKind) -> Option<DateTimeParts> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg") {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let slice = &data[..data.len().min(128 * 1024)];
    // Locate EXIF ASCII timestamp `YYYY:MM:DD HH:MM:SS` in order of TIFF tag occurrence.
    // Standard JPEG EXIF puts ModifyDate (0x0132) first, then DateTimeOriginal (0x9003), DateTimeDigitized (0x9004).
    let mut found = Vec::new();
    let mut i = 0usize;
    while i + 19 <= slice.len() {
        let s = &slice[i..i + 19];
        if s[0..4].iter().all(|b| b.is_ascii_digit())
            && s[4] == b':'
            && s[5..7].iter().all(|b| b.is_ascii_digit())
            && s[7] == b':'
            && s[8..10].iter().all(|b| b.is_ascii_digit())
            && s[10] == b' '
            && s[11..13].iter().all(|b| b.is_ascii_digit())
            && s[13] == b':'
            && s[14..16].iter().all(|b| b.is_ascii_digit())
            && s[16] == b':'
            && s[17..19].iter().all(|b| b.is_ascii_digit())
        {
            if let Ok(text) = std::str::from_utf8(s) {
                if let Some(dt) = parse_datetime(text) {
                    found.push(dt);
                    i += 19;
                    continue;
                }
            }
        }
        i += 1;
    }
    if found.is_empty() {
        return None;
    }
    match kind {
        ExifTimeKind::Modified => found.first().copied(),
        ExifTimeKind::Generated => found.get(1).or_else(|| found.first()).copied(),
        ExifTimeKind::Stored => found.get(2).or_else(|| found.get(1)).or_else(|| found.first()).copied(),
    }
}
