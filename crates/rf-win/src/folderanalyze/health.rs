//! Read-only NVMe SMART / Health log query (ported from DiskRoot `session/src/health.rs`).
//!
//! Opens the volume handle with **no access rights (`dwDesiredAccess = 0`)**:
//! cannot read or write a single sector, works on Windows 10/11 without administrator rights.

use std::ffi::c_void;

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const DATA_UNIT: u128 = 512_000;

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sa: *mut c_void,
        disp: u32,
        flags: u32,
        tmpl: *mut c_void,
    ) -> *mut c_void;
    fn DeviceIoControl(
        h: *mut c_void,
        code: u32,
        inb: *const c_void,
        inl: u32,
        outb: *mut c_void,
        outl: u32,
        ret: *mut u32,
        ov: *mut c_void,
    ) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}

struct Dev(*mut c_void);

impl Dev {
    fn open(path: &str) -> Option<Self> {
        let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let h = unsafe { CreateFileW(w.as_ptr(), 0, 3, std::ptr::null_mut(), 3, 0, std::ptr::null_mut()) };
        (h as isize != -1 && !h.is_null()).then_some(Self(h))
    }

    fn ioctl(&self, code: u32, input: &[u8], out_len: usize) -> Option<Vec<u8>> {
        let mut out = vec![0u8; out_len];
        let mut got = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                input.as_ptr().cast(),
                input.len() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        out.truncate(got as usize);
        Some(out)
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Clone, Debug, Default)]
pub struct NvmeHealth {
    pub critical_warning: u8,
    pub temp_c: i32,
    pub spare: u8,
    pub spare_threshold: u8,
    pub used_pct: u8,
    pub read_bytes: u128,
    pub written_bytes: u128,
    pub power_on_hours: u128,
    pub media_errors: u128,
    pub unsafe_shutdowns: u128,
}

#[derive(Clone, Debug)]
pub struct DriveHealthReport {
    pub drive_letter: String,
    pub bus_type: String,
    pub model: String,
    pub status: String,
    pub note: String,
    pub nvme: Option<NvmeHealth>,
}

fn read_cstr(buf: &[u8], off: usize) -> String {
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    let slice = &buf[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

/// Query read-only storage metadata and (for NVMe) SMART/Health log page 2 for a drive like `"C:"`.
pub fn query_drive(letter: &str) -> DriveHealthReport {
    let clean = letter.trim_end_matches('\\').to_uppercase();
    let dev_path = format!(r"\\.\{}", clean);
    let Some(dev) = Dev::open(&dev_path) else {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type: "Unknown".into(),
            model: String::new(),
            status: "Unavailable".into(),
            note: "Could not open volume handle for metadata query.".into(),
            nvme: None,
        };
    };

    // StorageDeviceProperty = 0
    let q = [0u8; 12];
    let (bus_type, model, is_nvme) = match dev.ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &q, 1024) {
        Some(buf) if buf.len() >= 32 => {
            let bus = u32::from_le_bytes(buf[28..32].try_into().unwrap_or([0; 4]));
            let (name, nvme) = match bus {
                1 => ("SCSI", false),
                7 => ("USB", false),
                8 => ("RAID", false),
                11 => ("SATA", false),
                14 => ("Virtual", false),
                17 => ("NVMe", true),
                _ => ("Standard", false),
            };
            let vendor_off = u32::from_le_bytes(buf[12..16].try_into().unwrap_or([0; 4])) as usize;
            let prod_off = u32::from_le_bytes(buf[16..20].try_into().unwrap_or([0; 4])) as usize;
            let v = read_cstr(&buf, vendor_off);
            let p = read_cstr(&buf, prod_off);
            let m = if !v.is_empty() && !p.to_lowercase().contains(&v.to_lowercase()) {
                format!("{v} {p}")
            } else {
                p
            };
            (name.to_string(), m.trim().to_string(), nvme)
        }
        _ => ("Unknown".into(), String::new(), false),
    };

    if !is_nvme {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type: bus_type.clone(),
            model,
            status: format!("{bus_type} drive"),
            note: "Read-only SMART without admin is available for NVMe SSDs. SATA/USB SMART requires admin pass-through.".into(),
            nvme: None,
        };
    }

    // StorageAdapterProtocolSpecificProperty = 49, ProtocolTypeNvme = 3, LogPage = 2, Health Log = 0x02
    let mut in_buf = vec![0u8; 48 + 512];
    in_buf[0..4].copy_from_slice(&49u32.to_le_bytes()); // StorageAdapterProtocolSpecificProperty
    in_buf[4..8].copy_from_slice(&0u32.to_le_bytes());  // PropertyStandardQuery
    in_buf[8..12].copy_from_slice(&3u32.to_le_bytes()); // ProtocolTypeNvme
    in_buf[12..16].copy_from_slice(&2u32.to_le_bytes()); // NVMeDataTypeLogPage
    in_buf[16..20].copy_from_slice(&2u32.to_le_bytes()); // NVME_LOG_PAGE_HEALTH_INFO
    in_buf[24..28].copy_from_slice(&40u32.to_le_bytes()); // ProtocolDataOffset
    in_buf[28..32].copy_from_slice(&512u32.to_le_bytes()); // ProtocolDataLength

    let Some(out) = dev.ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &in_buf, in_buf.len()) else {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type,
            model,
            status: "NVMe (SMART restricted)".into(),
            note: "Controller did not return NVMe SMART/Health log page on zero-access handle.".into(),
            nvme: None,
        };
    };

    let data_off = 48;
    if out.len() < data_off + 200 {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type,
            model,
            status: "NVMe detected".into(),
            note: "Returned log buffer was shorter than expected.".into(),
            nvme: None,
        };
    }

    let b = &out[data_off..];
    let u128_at = |o: usize| -> u128 {
        if o + 16 <= b.len() {
            u128::from_le_bytes(b[o..o + 16].try_into().unwrap_or([0; 16]))
        } else {
            0
        }
    };
    let kelvin = i32::from(u16::from_le_bytes([b[1], b[2]]));
    let nvme = NvmeHealth {
        critical_warning: b[0],
        temp_c: if kelvin == 0 { 0 } else { kelvin - 273 },
        spare: b[3],
        spare_threshold: b[4],
        used_pct: b[5],
        read_bytes: u128_at(32).saturating_mul(DATA_UNIT),
        written_bytes: u128_at(48).saturating_mul(DATA_UNIT),
        power_on_hours: u128_at(128),
        unsafe_shutdowns: u128_at(144),
        media_errors: u128_at(160),
    };

    let status = if nvme.critical_warning != 0 || nvme.media_errors > 0 || nvme.used_pct >= 95 {
        "Warning — check SSD health"
    } else if nvme.used_pct >= 80 {
        "Good (high wear)"
    } else {
        "Healthy"
    };

    DriveHealthReport {
        drive_letter: clean,
        bus_type,
        model,
        status: status.to_string(),
        note: "Read-only NVMe SMART/Health log page (no admin required).".into(),
        nvme: Some(nvme),
    }
}
