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
    pub host_reads: u128,
    pub host_writes: u128,
    pub controller_busy_mins: u128,
    pub power_cycles: u128,
    pub power_on_hours: u128,
    pub unsafe_shutdowns: u128,
    pub media_errors: u128,
    pub error_log_entries: u128,
    pub warn_temp_time_mins: u32,
    pub crit_temp_time_mins: u32,
    /// Extended `nvme-cli` fields from Log Page 0x02 bytes 200..232.
    pub ext: super::nvme::NvmeExtendedHealth,
}

#[derive(Clone, Debug)]
pub struct AtaAttribute {
    pub id: u32,
    pub name: String,
    pub failed: String,
    pub normalized: u32,
    pub worst: u32,
    pub threshold: u32,
    pub raw: String,
    pub attr_type: String,
    pub flags: String,
}

#[derive(Clone, Debug, Default)]
pub struct AtaSmartData {
    pub physical_drive: String,
    pub rotation_rate: Option<u32>,
    pub temp_c: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub passed: bool,
    pub error_count: u64,
    pub attributes: Vec<AtaAttribute>,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct DriveHealthReport {
    pub drive_letter: String,
    pub bus_type: String,
    pub vendor: String,
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub removable: bool,
    pub capacity_bytes: u64,
    pub status: String,
    pub note: String,
    pub nvme: Option<NvmeHealth>,
    pub nvme_ctrl: Option<super::nvme::NvmeControllerInfo>,
    pub nvme_ns: Option<super::nvme::NvmeNamespaceInfo>,
    pub nvme_errors: Vec<super::nvme::NvmeErrorEntry>,
    pub nvme_fw_slots: Option<super::nvme::NvmeFwSlots>,
    pub nvme_self_test: Option<super::nvme::NvmeSelfTestLog>,
    pub ata: Option<AtaSmartData>,
}

fn read_cstr(buf: &[u8], off: usize) -> String {
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    let slice = &buf[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

fn physical_disk_number(dev: &Dev) -> Option<u32> {
    // IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS = 0x0056_0000
    let out = dev.ioctl(0x0056_0000, &[], 64)?;
    if out.len() >= 12 {
        let count = u32::from_le_bytes(out[0..4].try_into().ok()?);
        if count > 0 {
            return Some(u32::from_le_bytes(out[8..12].try_into().ok()?));
        }
    }
    None
}

fn find_smartctl() -> Option<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("smartctl.exe"));
            candidates.push(dir.join("tools").join("smartctl.exe"));
            candidates.push(dir.join("config").join("smartctl.exe"));
        }
    }
    candidates.push(std::path::PathBuf::from("smartctl.exe"));
    candidates.push(std::path::PathBuf::from(r"C:\Program Files\GSmartControl\smartctl.exe"));
    candidates.push(std::path::PathBuf::from(r"C:\Program Files\smartmontools\bin\smartctl.exe"));
    candidates.push(std::path::PathBuf::from(r"C:\Program Files (x86)\GSmartControl\smartctl.exe"));
    for c in candidates {
        if c.is_absolute() && c.exists() {
            return Some(c);
        }
        if !c.is_absolute() {
            use std::os::windows::process::CommandExt;
            if std::process::Command::new(&c)
                .arg("-V")
                .creation_flags(0x0800_0000)
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Some(c);
            }
        }
    }
    None
}

fn json_u64(s: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\":");
    let pos = s.find(&pat)?;
    let rest = s[pos + pat.len()..].trim_start();
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    num.parse().ok()
}

fn json_str(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":");
    let pos = s.find(&pat)?;
    let rest = s[pos + pat.len()..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn query_smartctl_ata(disk_num: u32) -> Result<AtaSmartData, String> {
    let smartctl = find_smartctl().ok_or_else(|| {
        format!(
            "SATA/USB SMART needs smartctl.exe (from GSmartControl / smartmontools). Place it in tools\\smartctl.exe (or on PATH) and restart as Administrator to read /dev/pd{disk_num}."
        )
    })?;
    let dev_arg = format!("/dev/pd{disk_num}");
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(&smartctl)
        .args(["-a", "-j", &dev_arg])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("Failed to run smartctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        return Err(format!("smartctl returned no data for {dev_arg} (run rustyfiles as Administrator)."));
    }
    let passed = text.contains("\"passed\": true") || text.contains("\"passed\":true");
    let temp_c = text
        .find("\"temperature\"")
        .and_then(|i| json_u64(&text[i..], "current"))
        .map(|v| v as i32);
    let power_on_hours = text
        .find("\"power_on_time\"")
        .and_then(|i| json_u64(&text[i..], "hours"));
    let power_cycles = json_u64(&text, "power_cycle_count");
    let rotation_rate = json_u64(&text, "rotation_rate").map(|v| v as u32);
    let error_count = text
        .find("\"ata_smart_error_log\"")
        .and_then(|i| json_u64(&text[i..], "count"))
        .unwrap_or(0);

    let mut attributes = Vec::new();
    if let Some(table_pos) = text.find("\"table\": [").or_else(|| text.find("\"table\":[")) {
        let mut slice = &text[table_pos..];
        while let Some(obj_start) = slice.find('{') {
            let Some(obj_end) = slice[obj_start..].find("},").or_else(|| slice[obj_start..].find("}\n")) else {
                break;
            };
            let obj = &slice[obj_start..obj_start + obj_end + 1];
            if let (Some(id), Some(name)) = (json_u64(obj, "id"), json_str(obj, "name")) {
                let failed = json_str(obj, "when_failed").unwrap_or_else(|| "never".into());
                let normalized = json_u64(obj, "value").unwrap_or(0) as u32;
                let worst = json_u64(obj, "worst").unwrap_or(0) as u32;
                let threshold = json_u64(obj, "thresh").unwrap_or(0) as u32;
                let raw = obj
                    .find("\"raw\"")
                    .and_then(|i| json_str(&obj[i..], "string"))
                    .unwrap_or_default();
                let flags = obj
                    .find("\"flags\"")
                    .and_then(|i| json_str(&obj[i..], "string"))
                    .unwrap_or_default();
                let attr_type = if obj.contains("\"prefailure\": true") || obj.contains("\"prefailure\":true") {
                    "pre-failure"
                } else {
                    "old age"
                }
                .to_string();
                attributes.push(AtaAttribute {
                    id: id as u32,
                    name,
                    failed: if failed.is_empty() { "never".into() } else { failed },
                    normalized,
                    worst,
                    threshold,
                    raw,
                    attr_type,
                    flags,
                });
            }
            slice = &slice[obj_start + obj_end + 1..];
            if slice.trim_start().starts_with(']') {
                break;
            }
        }
    }

    Ok(AtaSmartData {
        physical_drive: dev_arg,
        rotation_rate,
        temp_c,
        power_on_hours,
        power_cycles,
        passed,
        error_count,
        attributes,
        source: smartctl.display().to_string(),
    })
}

fn nvme_proto_query(dev: &Dev, prop_id: u32, data_type: u32, req_val: u32, sub_val: u32, data_len: usize) -> Option<Vec<u8>> {
    // STORAGE_PROTOCOL_SPECIFIC_DATA starts at offset 8, data starts at offset 48 (40-byte protocol data header).
    let mut in_buf = vec![0u8; 48 + data_len];
    in_buf[0..4].copy_from_slice(&prop_id.to_le_bytes());
    in_buf[4..8].copy_from_slice(&0u32.to_le_bytes()); // PropertyStandardQuery
    in_buf[8..12].copy_from_slice(&3u32.to_le_bytes()); // ProtocolTypeNvme
    in_buf[12..16].copy_from_slice(&data_type.to_le_bytes());
    in_buf[16..20].copy_from_slice(&req_val.to_le_bytes());
    in_buf[20..24].copy_from_slice(&sub_val.to_le_bytes());
    in_buf[24..28].copy_from_slice(&40u32.to_le_bytes()); // ProtocolDataOffset
    in_buf[28..32].copy_from_slice(&(data_len as u32).to_le_bytes());
    let out = dev.ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &in_buf, in_buf.len())?;
    if out.len() <= 48 {
        return None;
    }
    Some(out[48..].to_vec())
}

/// Query read-only storage metadata and (for NVMe) SMART/Health log page 2 for a drive like `"C:"`.
pub fn query_drive(letter: &str) -> DriveHealthReport {
    let clean = letter.trim_end_matches('\\').to_uppercase();
    let dev_path = format!(r"\\.\{}", clean);
    let Some(dev) = Dev::open(&dev_path) else {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type: "Unknown".into(),
            vendor: String::new(),
            model: String::new(),
            firmware: String::new(),
            serial: String::new(),
            removable: false,
            capacity_bytes: 0,
            status: "Unavailable".into(),
            note: "Could not open volume handle for metadata query.".into(),
            nvme: None,
            nvme_ctrl: None,
            nvme_ns: None,
            nvme_errors: Vec::new(),
            nvme_fw_slots: None,
            nvme_self_test: None,
            ata: None,
        };
    };

    let capacity_bytes = {
        const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
        dev.ioctl(IOCTL_DISK_GET_LENGTH_INFO, &[], 8)
            .filter(|b| b.len() >= 8)
            .map(|b| u64::from_le_bytes(b[0..8].try_into().unwrap_or([0; 8])))
            .unwrap_or(0)
    };

    // StorageDeviceProperty = 0
    let q = [0u8; 12];
    let (bus_type, vendor, model, firmware, serial, removable, is_nvme) = match dev.ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &q, 1024) {
        Some(buf) if buf.len() >= 32 => {
            let removable = buf[11] != 0;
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
            let rev_off = u32::from_le_bytes(buf[20..24].try_into().unwrap_or([0; 4])) as usize;
            let ser_off = u32::from_le_bytes(buf[24..28].try_into().unwrap_or([0; 4])) as usize;
            let v = read_cstr(&buf, vendor_off);
            let p = read_cstr(&buf, prod_off);
            let rev = read_cstr(&buf, rev_off);
            let ser = read_cstr(&buf, ser_off);
            let m = if !v.is_empty() && !p.to_lowercase().contains(&v.to_lowercase()) {
                format!("{v} {p}")
            } else {
                p
            };
            (name.to_string(), v, m.trim().to_string(), rev, ser, removable, nvme)
        }
        _ => ("Unknown".into(), String::new(), String::new(), String::new(), String::new(), false, false),
    };

    if !is_nvme {
        let disk_num = physical_disk_number(&dev).unwrap_or(0);
        match query_smartctl_ata(disk_num) {
            Ok(ata) => {
                let status = if ata.passed { "PASSED" } else { "FAILED" }.to_string();
                return DriveHealthReport {
                    drive_letter: clean,
                    bus_type,
                    vendor,
                    model,
                    firmware,
                    serial,
                    removable,
                    capacity_bytes,
                    status,
                    note: format!("ATA SMART via {} ({})", ata.source, ata.physical_drive),
                    nvme: None,
                    nvme_ctrl: None,
                    nvme_ns: None,
                    nvme_errors: Vec::new(),
                    nvme_fw_slots: None,
                    nvme_self_test: None,
                    ata: Some(ata),
                };
            }
            Err(msg) => {
                return DriveHealthReport {
                    drive_letter: clean,
                    bus_type: bus_type.clone(),
                    vendor,
                    model,
                    firmware,
                    serial,
                    removable,
                    capacity_bytes,
                    status: format!("{bus_type} drive"),
                    note: msg,
                    nvme: None,
                    nvme_ctrl: None,
                    nvme_ns: None,
                    nvme_errors: Vec::new(),
                    nvme_fw_slots: None,
                    nvme_self_test: None,
                    ata: None,
                };
            }
        }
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
            vendor,
            model,
            firmware,
            serial,
            removable,
            capacity_bytes,
            status: "NVMe (SMART restricted)".into(),
            note: "Controller did not return NVMe SMART/Health log page on zero-access handle.".into(),
            nvme: None,
            nvme_ctrl: None,
            nvme_ns: None,
            nvme_errors: Vec::new(),
            nvme_fw_slots: None,
            nvme_self_test: None,
            ata: None,
        };
    };

    let data_off = 48;
    if out.len() < data_off + 200 {
        return DriveHealthReport {
            drive_letter: clean,
            bus_type,
            vendor,
            model,
            firmware,
            serial,
            removable,
            capacity_bytes,
            status: "NVMe detected".into(),
            note: "Returned log buffer was shorter than expected.".into(),
            nvme: None,
            nvme_ctrl: None,
            nvme_ns: None,
            nvme_errors: Vec::new(),
            nvme_fw_slots: None,
            nvme_self_test: None,
            ata: None,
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
    let u32_at = |o: usize| -> u32 {
        if o + 4 <= b.len() {
            u32::from_le_bytes(b[o..o + 4].try_into().unwrap_or([0; 4]))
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
        host_reads: u128_at(64),
        host_writes: u128_at(80),
        controller_busy_mins: u128_at(96),
        power_cycles: u128_at(112),
        power_on_hours: u128_at(128),
        unsafe_shutdowns: u128_at(144),
        media_errors: u128_at(160),
        error_log_entries: u128_at(176),
        warn_temp_time_mins: u32_at(192),
        crit_temp_time_mins: u32_at(196),
        ext: super::nvme::parse_extended_health(b),
    };

    // Optional pure-Rust nvme-cli style read-only queries (each fails gracefully independently).
    let nvme_ctrl = nvme_proto_query(&dev, 49, 1, 1, 0, 4096)
        .and_then(|buf| super::nvme::parse_identify_controller(&buf));
    let nvme_ns = nvme_proto_query(&dev, 50, 1, 0, 1, 4096)
        .and_then(|buf| super::nvme::parse_identify_namespace(1, &buf));
    let nvme_errors = nvme_proto_query(&dev, 49, 2, 1, 0, 64 * 16)
        .map(|buf| super::nvme::parse_error_log(&buf, 64))
        .unwrap_or_default();
    let nvme_fw_slots = nvme_proto_query(&dev, 49, 2, 3, 0, 512)
        .and_then(|buf| super::nvme::parse_fw_slot_log(&buf));
    let nvme_self_test = nvme_proto_query(&dev, 49, 2, 6, 0, 564)
        .and_then(|buf| super::nvme::parse_self_test_log(&buf));

    let status = if nvme.critical_warning != 0 || nvme.media_errors > 0 || nvme.used_pct >= 95 {
        "WARNING — check SSD health"
    } else if nvme.used_pct >= 80 {
        "GOOD (high wear)"
    } else {
        "PASSED"
    };

    DriveHealthReport {
        drive_letter: clean,
        bus_type,
        vendor,
        model,
        firmware,
        serial,
        removable,
        capacity_bytes,
        status: status.to_string(),
        note: "Read-only native NVMe queries (Identify / SMART / Error / FW / Self-Test, no admin required).".into(),
        nvme: Some(nvme),
        nvme_ctrl,
        nvme_ns,
        nvme_errors,
        nvme_fw_slots,
        nvme_self_test,
        ata: None,
    }
}
