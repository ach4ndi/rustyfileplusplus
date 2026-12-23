//! Pure-Rust NVMe spec binary decoders modeled after `linux-nvme/nvme-cli`.
//!
//! All functions operate on raw little-endian byte buffers returned by Windows'
//! read-only `IOCTL_STORAGE_QUERY_PROPERTY` (`ProtocolTypeNvme = 3`).
//! Strictly read-only — no write/format/sanitize/firmware-download commands.

/// Decoded NVMe Identify Controller (`CNS = 0x01`, 4096 bytes).
#[derive(Clone, Debug, Default)]
pub struct NvmeControllerInfo {
    pub vid: u16,
    pub ssvid: u16,
    pub ieee_oui: [u8; 3],
    pub serial: String,
    pub model: String,
    pub firmware: String,
    pub spec_version: u32,
    pub controller_id: u16,
    pub mdts: u8,
    pub wctemp_c: i32,
    pub cctemp_c: i32,
    pub oacs: u16,
    pub oncs: u16,
    pub sqes: u8,
    pub cqes: u8,
    pub num_namespaces: u32,
    pub total_nvm_cap_bytes: u128,
    pub unalloc_nvm_cap_bytes: u128,
    pub power_states: Vec<NvmePowerState>,
}

/// NVMe Power State Descriptor (`PSD0`..`PSD31`, 32 bytes each at offset 2048).
#[derive(Clone, Debug, Default)]
pub struct NvmePowerState {
    pub index: usize,
    pub max_power_mw: u32,
    pub non_operational: bool,
    pub entry_lat_us: u32,
    pub exit_lat_us: u32,
    pub rel_read_tput: u8,
    pub rel_write_tput: u8,
}

/// Decoded NVMe Identify Namespace (`CNS = 0x00`, 4096 bytes).
#[derive(Clone, Debug, Default)]
pub struct NvmeNamespaceInfo {
    pub nsid: u32,
    pub nsze: u64,
    pub ncap: u64,
    pub nuse: u64,
    pub active_lbaf: usize,
    pub lba_formats: Vec<NvmeLbaFormat>,
}

#[derive(Clone, Debug, Default)]
pub struct NvmeLbaFormat {
    pub index: usize,
    pub data_size_bytes: u32,
    pub metadata_bytes: u16,
    pub relative_perf: u8,
    pub active: bool,
}

/// Single entry from NVMe Error Information Log (`Log Page 0x01`, 64 bytes per entry).
#[derive(Clone, Debug, Default)]
pub struct NvmeErrorEntry {
    pub error_count: u64,
    pub sqid: u16,
    pub cid: u16,
    pub status_field: u16,
    pub param_error_loc: u16,
    pub lba: u64,
    pub nsid: u32,
    pub vendor_specific_info: u8,
}

/// Firmware Slot Information Log (`Log Page 0x03`, 512 bytes).
#[derive(Clone, Debug, Default)]
pub struct NvmeFwSlots {
    pub active_slot: u8,
    pub pending_slot: u8,
    pub slots: Vec<(u8, String)>,
}

/// Device Self-Test Log (`Log Page 0x06`, 564 bytes).
#[derive(Clone, Debug, Default)]
pub struct NvmeSelfTestLog {
    pub current_op: u8,
    pub completion_pct: u8,
    pub results: Vec<NvmeSelfTestResult>,
}

#[derive(Clone, Debug, Default)]
pub struct NvmeSelfTestResult {
    pub test_type: u8,
    pub result_code: u8,
    pub power_on_hours: u64,
    pub segment: u8,
    pub failing_lba: Option<u64>,
}

/// Extended fields decoded from `Log Page 0x02` (bytes 200..232).
#[derive(Clone, Debug, Default)]
pub struct NvmeExtendedHealth {
    /// Temperature sensors 1..=8 in Celsius (`None` when controller reports 0 K / unsupported).
    pub temp_sensors_c: [Option<i32>; 8],
    pub tmt1_transitions: u32,
    pub tmt2_transitions: u32,
    pub tmt1_time_secs: u32,
    pub tmt2_time_secs: u32,
}

#[inline]
fn u16_le(b: &[u8], off: usize) -> u16 {
    if off + 2 <= b.len() { u16::from_le_bytes([b[off], b[off + 1]]) } else { 0 }
}

#[inline]
fn u32_le(b: &[u8], off: usize) -> u32 {
    if off + 4 <= b.len() {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    } else {
        0
    }
}

#[inline]
fn u64_le(b: &[u8], off: usize) -> u64 {
    if off + 8 <= b.len() {
        u64::from_le_bytes(b[off..off + 8].try_into().unwrap_or([0; 8]))
    } else {
        0
    }
}

#[inline]
fn u128_le(b: &[u8], off: usize) -> u128 {
    if off + 16 <= b.len() {
        u128::from_le_bytes(b[off..off + 16].try_into().unwrap_or([0; 16]))
    } else {
        0
    }
}

fn ascii_field(b: &[u8], off: usize, len: usize) -> String {
    if off + len > b.len() {
        return String::new();
    }
    String::from_utf8_lossy(&b[off..off + len])
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace())
        .to_string()
}

/// Format an NVMe version register (e.g. `0x0001_0400` -> `"1.4"`, `0x0002_0000` -> `"2.0"`).
pub fn nvme_version_str(ver: u32) -> String {
    if ver == 0 {
        return "—".into();
    }
    let maj = (ver >> 16) & 0xFFFF;
    let min = (ver >> 8) & 0xFF;
    let ter = ver & 0xFF;
    if ter != 0 {
        format!("{maj}.{min}.{ter}")
    } else {
        format!("{maj}.{min}")
    }
}

/// Convert Kelvin raw sensor reading to Celsius (`None` for 0 K / unsupported).
pub fn kelvin_to_c(k: u16) -> Option<i32> {
    (k != 0).then_some(i32::from(k) - 273)
}

/// Format temperature in Celsius or Fahrenheit.
pub fn format_temp(c: i32, fahrenheit: bool) -> String {
    if fahrenheit {
        format!("{} °F", (c * 9 / 5) + 32)
    } else {
        format!("{c} °C")
    }
}

/// Decode NVMe Critical Warning bitfield (`Log Page 0x02` byte 0).
pub fn decode_critical_warning(cw: u8) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if cw & 0x01 != 0 { flags.push("Available Spare Low"); }
    if cw & 0x02 != 0 { flags.push("Temperature Threshold"); }
    if cw & 0x04 != 0 { flags.push("Reliability Degraded"); }
    if cw & 0x08 != 0 { flags.push("Read-Only Mode"); }
    if cw & 0x10 != 0 { flags.push("Volatile Backup Failed"); }
    if cw & 0x20 != 0 { flags.push("Persistent Memory Read-Only"); }
    flags
}

/// Decode OACS (Optional Admin Command Support) flags.
pub fn decode_oacs(oacs: u16) -> Vec<&'static str> {
    let mut v = Vec::new();
    if oacs & (1 << 0) != 0 { v.push("Security Send/Recv"); }
    if oacs & (1 << 1) != 0 { v.push("Format NVM"); }
    if oacs & (1 << 2) != 0 { v.push("FW Commit/Download"); }
    if oacs & (1 << 3) != 0 { v.push("Namespace Mgmt"); }
    if oacs & (1 << 4) != 0 { v.push("Device Self-Test"); }
    if oacs & (1 << 5) != 0 { v.push("Directives"); }
    if oacs & (1 << 6) != 0 { v.push("NVMe-MI"); }
    if oacs & (1 << 7) != 0 { v.push("Virtualization Mgmt"); }
    if oacs & (1 << 8) != 0 { v.push("Doorbell Buffer"); }
    v
}

/// Decode ONCS (Optional NVM Command Support) flags.
pub fn decode_oncs(oncs: u16) -> Vec<&'static str> {
    let mut v = Vec::new();
    if oncs & (1 << 0) != 0 { v.push("Compare"); }
    if oncs & (1 << 1) != 0 { v.push("Write Uncorrectable"); }
    if oncs & (1 << 2) != 0 { v.push("Dataset Mgmt (TRIM)"); }
    if oncs & (1 << 3) != 0 { v.push("Write Zeroes"); }
    if oncs & (1 << 4) != 0 { v.push("Save/Select Features"); }
    if oncs & (1 << 5) != 0 { v.push("Reservations"); }
    if oncs & (1 << 6) != 0 { v.push("Timestamp"); }
    if oncs & (1 << 7) != 0 { v.push("Verify"); }
    v
}

/// Decode extended fields from `Log Page 0x02` (bytes 200..232).
pub fn parse_extended_health(b: &[u8]) -> NvmeExtendedHealth {
    let mut temp_sensors_c = [None; 8];
    for (i, slot) in temp_sensors_c.iter_mut().enumerate() {
        let off = 200 + i * 2;
        if off + 2 <= b.len() {
            *slot = kelvin_to_c(u16_le(b, off));
        }
    }
    NvmeExtendedHealth {
        temp_sensors_c,
        tmt1_transitions: u32_le(b, 216),
        tmt2_transitions: u32_le(b, 220),
        tmt1_time_secs: u32_le(b, 224),
        tmt2_time_secs: u32_le(b, 228),
    }
}

/// Parse NVMe Identify Controller (`CNS = 0x01`).
pub fn parse_identify_controller(b: &[u8]) -> Option<NvmeControllerInfo> {
    if b.len() < 520 {
        return None;
    }
    let npss = if b.len() > 263 { b[263] as usize } else { 0 };
    let mut power_states = Vec::new();
    let max_ps = (npss + 1).min(32);
    if b.len() >= 2048 + max_ps * 32 {
        for idx in 0..max_ps {
            let off = 2048 + idx * 32;
            let raw_mp = u16_le(b, off) as u32;
            let flags = b[off + 3];
            let mps_0_0001 = flags & 0x01 != 0;
            let non_op = flags & 0x02 != 0;
            let max_power_mw = if mps_0_0001 { raw_mp / 10 } else { raw_mp * 10 };
            let entry_lat_us = u32_le(b, off + 4);
            let exit_lat_us = u32_le(b, off + 8);
            let rel_read_tput = b[off + 12] & 0x1F;
            let rel_write_tput = b[off + 14] & 0x1F;
            power_states.push(NvmePowerState {
                index: idx,
                max_power_mw,
                non_operational: non_op,
                entry_lat_us,
                exit_lat_us,
                rel_read_tput,
                rel_write_tput,
            });
        }
    }
    Some(NvmeControllerInfo {
        vid: u16_le(b, 0),
        ssvid: u16_le(b, 2),
        serial: ascii_field(b, 4, 20),
        model: ascii_field(b, 24, 40),
        firmware: ascii_field(b, 64, 8),
        ieee_oui: [b[73], b[74], b[75]],
        mdts: b[77],
        controller_id: u16_le(b, 78),
        spec_version: u32_le(b, 80),
        oacs: u16_le(b, 256),
        wctemp_c: kelvin_to_c(u16_le(b, 266)).unwrap_or(0),
        cctemp_c: kelvin_to_c(u16_le(b, 268)).unwrap_or(0),
        total_nvm_cap_bytes: u128_le(b, 280),
        unalloc_nvm_cap_bytes: u128_le(b, 296),
        sqes: b[512],
        cqes: b[513],
        num_namespaces: u32_le(b, 516),
        oncs: u16_le(b, 520),
        power_states,
    })
}

/// Parse NVMe Identify Namespace (`CNS = 0x00`).
pub fn parse_identify_namespace(nsid: u32, b: &[u8]) -> Option<NvmeNamespaceInfo> {
    if b.len() < 132 {
        return None;
    }
    let nsze = u64_le(b, 0);
    if nsze == 0 {
        return None;
    }
    let ncap = u64_le(b, 8);
    let nuse = u64_le(b, 16);
    let nlbaf = (b[25] as usize).min(15);
    let active_lbaf = (b[26] & 0x0F) as usize;
    let mut lba_formats = Vec::new();
    for i in 0..=nlbaf {
        let off = 128 + i * 4;
        if off + 4 > b.len() {
            break;
        }
        let raw = u32_le(b, off);
        let ms = (raw & 0xFFFF) as u16;
        let lbads = ((raw >> 16) & 0xFF) as u32;
        let rp = ((raw >> 24) & 0x03) as u8;
        let data_size_bytes = if lbads > 0 && lbads < 32 { 1u32 << lbads } else { 0 };
        lba_formats.push(NvmeLbaFormat {
            index: i,
            data_size_bytes,
            metadata_bytes: ms,
            relative_perf: rp,
            active: i == active_lbaf,
        });
    }
    Some(NvmeNamespaceInfo {
        nsid,
        nsze,
        ncap,
        nuse,
        active_lbaf,
        lba_formats,
    })
}

/// Parse NVMe Error Information Log (`Log Page 0x01`, 64 bytes per entry).
pub fn parse_error_log(b: &[u8], max_entries: usize) -> Vec<NvmeErrorEntry> {
    let mut out = Vec::new();
    let count = (b.len() / 64).min(max_entries);
    for i in 0..count {
        let off = i * 64;
        let ec = u64_le(b, off);
        if ec == 0 {
            continue;
        }
        out.push(NvmeErrorEntry {
            error_count: ec,
            sqid: u16_le(b, off + 8),
            cid: u16_le(b, off + 10),
            status_field: u16_le(b, off + 12),
            param_error_loc: u16_le(b, off + 14),
            lba: u64_le(b, off + 16),
            nsid: u32_le(b, off + 24),
            vendor_specific_info: b[off + 28],
        });
    }
    out
}

/// Parse NVMe Firmware Slot Information Log (`Log Page 0x03`, 512 bytes).
pub fn parse_fw_slot_log(b: &[u8]) -> Option<NvmeFwSlots> {
    if b.len() < 64 {
        return None;
    }
    let afi = b[0];
    let active_slot = afi & 0x07;
    let pending_slot = (afi >> 4) & 0x07;
    let mut slots = Vec::new();
    for slot in 1..=7u8 {
        let off = 8 + (slot as usize - 1) * 8;
        if off + 8 <= b.len() {
            let rev = ascii_field(b, off, 8);
            if !rev.is_empty() {
                slots.push((slot, rev));
            }
        }
    }
    Some(NvmeFwSlots { active_slot, pending_slot, slots })
}

/// Parse NVMe Device Self-Test Log (`Log Page 0x06`, 564 bytes).
pub fn parse_self_test_log(b: &[u8]) -> Option<NvmeSelfTestLog> {
    if b.len() < 32 {
        return None;
    }
    let current_op = b[0] & 0x0F;
    let completion_pct = b[1] & 0x7F;
    let mut results = Vec::new();
    for i in 0..20usize {
        let off = 4 + i * 28;
        if off + 28 > b.len() {
            break;
        }
        let dstr = b[off];
        let result_code = dstr & 0x0F;
        let test_type = (dstr >> 4) & 0x0F;
        if result_code == 0x0F {
            // Entry not used.
            continue;
        }
        let segment = b[off + 1];
        let valid_diag = b[off + 2];
        let power_on_hours = u64_le(b, off + 4);
        let failing_lba = (valid_diag & 0x02 != 0).then(|| u64_le(b, off + 12));
        results.push(NvmeSelfTestResult {
            test_type,
            result_code,
            power_on_hours,
            segment,
            failing_lba,
        });
    }
    Some(NvmeSelfTestLog { current_op, completion_pct, results })
}

/// Human-readable label for NVMe self-test result code.
pub fn self_test_result_label(code: u8) -> &'static str {
    match code {
        0x0 => "Completed without error",
        0x1 => "Aborted by Command",
        0x2 => "Aborted by Controller Reset",
        0x3 => "Aborted by Namespace Removal",
        0x4 => "Aborted by Format NVM",
        0x5 => "Fatal / Unknown Error",
        0x6 => "Completed with Unknown Failed Segment",
        0x7 => "Completed with Known Failed Segment",
        0x8 => "Aborted (Unknown Reason)",
        0x9 => "Aborted by Sanitize",
        _ => "Unknown",
    }
}

/// Human-readable label for NVMe self-test type.
pub fn self_test_type_label(t: u8) -> &'static str {
    match t {
        0x1 => "Short",
        0x2 => "Extended",
        0xE => "Vendor Specific",
        _ => "Reserved",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_version_and_critical_warning() {
        assert_eq!(nvme_version_str(0x0001_0400), "1.4");
        assert_eq!(nvme_version_str(0x0002_0001), "2.0.1");
        assert_eq!(nvme_version_str(0), "—");
        assert_eq!(decode_critical_warning(0), Vec::<&str>::new());
        assert_eq!(decode_critical_warning(0b0000_0101), vec!["Available Spare Low", "Reliability Degraded"]);
    }

    #[test]
    fn parses_identify_controller_fixture() {
        let mut buf = vec![0u8; 4096];
        buf[0..2].copy_from_slice(&0x144Du16.to_le_bytes()); // Samsung VID
        buf[2..4].copy_from_slice(&0x144Du16.to_le_bytes());
        buf[4..12].copy_from_slice(b"S5GXNX0R");
        buf[24..37].copy_from_slice(b"SSD 980 PRO  ");
        buf[64..72].copy_from_slice(b"5B2QGXA7");
        buf[73..76].copy_from_slice(&[0x00, 0x25, 0x38]);
        buf[77] = 9; // MDTS
        buf[80..84].copy_from_slice(&0x0001_0300u32.to_le_bytes()); // NVMe 1.3
        buf[256..258].copy_from_slice(&0x001Fu16.to_le_bytes()); // OACS
        buf[263] = 1; // NPSS => 2 power states
        buf[266..268].copy_from_slice(&355u16.to_le_bytes()); // WCTEMP = 82 C
        buf[268..270].copy_from_slice(&358u16.to_le_bytes()); // CCTEMP = 85 C
        buf[516..520].copy_from_slice(&1u32.to_le_bytes()); // NN = 1
        // PSD0: 650 (6.5 W), operational
        buf[2048..2050].copy_from_slice(&650u16.to_le_bytes());
        let c = parse_identify_controller(&buf).unwrap();
        assert_eq!(c.vid, 0x144D);
        assert_eq!(c.model, "SSD 980 PRO");
        assert_eq!(c.serial, "S5GXNX0R");
        assert_eq!(c.firmware, "5B2QGXA7");
        assert_eq!(nvme_version_str(c.spec_version), "1.3");
        assert_eq!(c.wctemp_c, 82);
        assert_eq!(c.cctemp_c, 85);
        assert_eq!(c.power_states.len(), 2);
        assert_eq!(c.power_states[0].max_power_mw, 6500);
    }

    #[test]
    fn parses_identify_namespace_fixture() {
        let mut buf = vec![0u8; 4096];
        buf[0..8].copy_from_slice(&1000u64.to_le_bytes());
        buf[8..16].copy_from_slice(&1000u64.to_le_bytes());
        buf[16..24].copy_from_slice(&500u64.to_le_bytes());
        buf[25] = 1; // 2 LBA formats
        buf[26] = 1; // active = LBAF1
        // LBAF0: 512 B (lbads=9), LBAF1: 4096 B (lbads=12)
        buf[128..132].copy_from_slice(&(9u32 << 16).to_le_bytes());
        buf[132..136].copy_from_slice(&(12u32 << 16).to_le_bytes());
        let ns = parse_identify_namespace(1, &buf).unwrap();
        assert_eq!(ns.nsze, 1000);
        assert_eq!(ns.lba_formats.len(), 2);
        assert_eq!(ns.lba_formats[0].data_size_bytes, 512);
        assert!(!ns.lba_formats[0].active);
        assert_eq!(ns.lba_formats[1].data_size_bytes, 4096);
        assert!(ns.lba_formats[1].active);
    }

    #[test]
    fn parses_error_fw_and_selftest_logs() {
        let mut err_buf = vec![0u8; 128];
        err_buf[0..8].copy_from_slice(&42u64.to_le_bytes());
        err_buf[8..10].copy_from_slice(&1u16.to_le_bytes());
        err_buf[16..24].copy_from_slice(&9999u64.to_le_bytes());
        let errs = parse_error_log(&err_buf, 16);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].error_count, 42);
        assert_eq!(errs[0].lba, 9999);

        let mut fw_buf = vec![0u8; 64];
        fw_buf[0] = 0x21; // active = 1, pending = 2
        fw_buf[8..16].copy_from_slice(b"FW100   ");
        fw_buf[16..24].copy_from_slice(b"FW200   ");
        let fw = parse_fw_slot_log(&fw_buf).unwrap();
        assert_eq!(fw.active_slot, 1);
        assert_eq!(fw.pending_slot, 2);
        assert_eq!(fw.slots.len(), 2);

        let mut st_buf = vec![0u8; 564];
        st_buf[0] = 0x0; // idle
        st_buf[4] = (0x1u8 << 4) | 0x0; // short, passed
        st_buf[8..16].copy_from_slice(&123u64.to_le_bytes());
        // mark remaining slots unused (0x0F)
        for i in 1..20 {
            st_buf[4 + i * 28] = 0x0F;
        }
        let st = parse_self_test_log(&st_buf).unwrap();
        assert_eq!(st.results.len(), 1);
        assert_eq!(st.results[0].test_type, 1);
        assert_eq!(st.results[0].power_on_hours, 123);
    }
}
