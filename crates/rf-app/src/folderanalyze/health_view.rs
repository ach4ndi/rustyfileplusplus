//! Drive Health panel modeled after GSmartControl:
//! Sub-tabs: `General` | `Attributes` | `Error Log` | `Temperature Log` | `Advanced`.
//! Uses `rf_win::folderanalyze::health` (zero-access handle, read-only, no admin required).

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::format;
use rf_win::folderanalyze::health::DriveHealthReport;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum HealthTab {
    #[default]
    General,
    Attributes,
    ErrorLog,
    TemperatureLog,
    Advanced,
}

impl HealthTab {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Attributes,
        Self::ErrorLog,
        Self::TemperatureLog,
        Self::Advanced,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Attributes => "Attributes",
            Self::ErrorLog => "Error Log",
            Self::TemperatureLog => "Temperature Log",
            Self::Advanced => "Advanced",
        }
    }
}

fn kv_row(k: &'static str, v: String, p: &Palette) -> AnyElement {
    h_flex()
        .w_full()
        .py_1()
        .px_2()
        .gap_3()
        .border_b_1()
        .border_color(p.divider)
        .child(div().w(px(210.)).flex_shrink_0().text_right().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child(k))
        .child(div().flex_1().min_w_0().text_xs().text_color(p.text).child(if v.is_empty() { "—".into() } else { v }))
        .into_any_element()
}

pub fn render_health<V: 'static>(
    reports: &[DriveHealthReport],
    current_drive: &str,
    show_all: bool,
    active_tab: HealthTab,
    p: &Palette,
    cx: &mut Context<V>,
    on_toggle_all: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
    on_tab: impl Fn(&mut V, HealthTab, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let chip = |id: &'static str, label: String, val: bool, cx: &mut Context<V>| {
        let on = show_all == val;
        let cb = on_toggle_all.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .on_click(cx.listener(move |v, _, _, cx| cb(v, val, cx)))
            .child(label)
    };

    let mut sub_bar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider);
    for (i, t) in HealthTab::ALL.into_iter().enumerate() {
        let on = active_tab == t;
        let cb = on_tab.clone();
        sub_bar = sub_bar.child(
            div()
                .id(("hl-tab", i))
                .px_3()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .text_xs()
                .cursor_pointer()
                .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .on_click(cx.listener(move |v, _, _, cx| cb(v, t, cx)))
                .child(t.label()),
        );
    }
    let export_json_data = {
        let mut s = String::from("[\n");
        for (idx, r) in reports.iter().enumerate() {
            if idx > 0 { s.push_str(",\n"); }
            let temp = r.nvme.as_ref().map(|n| n.temp_c).or_else(|| r.ata.as_ref().and_then(|a| a.temp_c)).unwrap_or(0);
            let used = r.nvme.as_ref().map(|n| n.used_pct).unwrap_or(0);
            let poh = r.nvme.as_ref().map(|n| n.power_on_hours as u64).or_else(|| r.ata.as_ref().and_then(|a| a.power_on_hours)).unwrap_or(0);
            let media_err = r.nvme.as_ref().map(|n| n.media_errors).unwrap_or(0);
            let spec = r.nvme_ctrl.as_ref().map(|c| rf_win::folderanalyze::nvme::nvme_version_str(c.spec_version)).unwrap_or_else(|| "—".into());
            s.push_str(&format!(
                "  {{\"drive\":\"{}\",\"bus\":\"{}\",\"model\":\"{}\",\"serial\":\"{}\",\"firmware\":\"{}\",\"status\":\"{}\",\"temp_c\":{},\"used_pct\":{},\"power_on_hours\":{},\"media_errors\":{},\"nvme_spec\":\"{}\"}}",
                r.drive_letter.replace('"', "\\\""),
                r.bus_type.replace('"', "\\\""),
                r.model.replace('"', "\\\""),
                r.serial.replace('"', "\\\""),
                r.firmware.replace('"', "\\\""),
                r.status.replace('"', "\\\""),
                temp, used, poh, media_err, spec
            ));
        }
        s.push_str("\n]\n");
        s
    };
    sub_bar = sub_bar
        .child(div().flex_1())
        .child(
            div()
                .id("hl-copy-json")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(export_json_data.clone()));
                }))
                .child("Copy JSON"),
        )
        .child(chip("hl-cur", format!("Current ({current_drive})"), false, cx))
        .child(chip("hl-all", "All Drives".into(), true, cx));

    let health_scroll = {
        thread_local! {
            static SCROLL: ScrollHandle = ScrollHandle::new();
        }
        SCROLL.with(|s| s.clone())
    };
    let mut body = v_flex()
        .id("fa-health")
        .track_scroll(&health_scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .p_4()
        .gap_3();

    let prefs = crate::settings::app_dir()
        .as_deref()
        .map(crate::folderanalyze::settings_page::DriveHealthPrefs::load)
        .unwrap_or_default();
    let fmt_temp = |c: i32| rf_win::folderanalyze::nvme::format_temp(c, prefs.temp_fahrenheit);
    let shown: Vec<&DriveHealthReport> = if show_all {
        reports.iter().collect()
    } else {
        reports.iter().filter(|r| r.drive_letter.eq_ignore_ascii_case(current_drive)).collect()
    };

    if shown.is_empty() {
        body = body.child(div().p_4().text_sm().text_color(p.text_tertiary).child(format!("No drive health report found for {current_drive}.")));
    } else {
        for (i, r) in shown.into_iter().enumerate() {
            let status_color = if r.status.starts_with("WARNING") {
                rgb(0xd64e48)
            } else if r.status.starts_with("PASSED") {
                rgb(0x3eb258)
            } else {
                p.text_secondary.into()
            };
            let mut card = v_flex()
                .id(("fa-hr", i))
                .p_3()
                .gap_2()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .pb_1()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Device: {} — {}", r.drive_letter, if r.model.is_empty() { "Disk" } else { &r.model })))
                        .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).text_xs().text_color(p.accent).child(r.bus_type.clone()))
                        .child(div().flex_1())
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(status_color).child(r.status.clone())),
                );

            match active_tab {
                HealthTab::General => {
                    let cap = if r.capacity_bytes > 0 { format!("{} ({} bytes)", format::size(r.capacity_bytes), r.capacity_bytes) } else { "—".into() };
                    card = card
                        .child(kv_row("Device Model", r.model.clone(), p))
                        .child(kv_row("Vendor", r.vendor.clone(), p))
                        .child(kv_row("Serial Number", r.serial.clone(), p))
                        .child(kv_row("Firmware Version", r.firmware.clone(), p))
                        .child(kv_row("Bus / Interface", r.bus_type.clone(), p))
                        .child(kv_row("Capacity", cap, p))
                        .child(kv_row("Removable Media", if r.removable { "Yes".into() } else { "No".into() }, p))
                        .child(kv_row("SMART Supported", if r.nvme.is_some() { "Yes (NVMe Log Page 02)".into() } else if r.ata.is_some() { "Yes (ATA SMART via smartctl)".into() } else { "Needs smartctl.exe + Admin".into() }, p));
                    if let Some(n) = &r.nvme {
                        let cw_flags = rf_win::folderanalyze::nvme::decode_critical_warning(n.critical_warning);
                        let cw_text = if cw_flags.is_empty() { "Healthy (0x00)".into() } else { format!("{} (0x{:02X})", cw_flags.join(", "), n.critical_warning) };
                        card = card
                            .child(kv_row("Critical Warning Flags", cw_text, p))
                            .child(kv_row("Number of Power Cycles", format!("{}", n.power_cycles), p))
                            .child(kv_row("Powered For", format!("{} hours", n.power_on_hours), p))
                            .child(kv_row("Current Temperature", fmt_temp(n.temp_c), p))
                            .child(kv_row("Overall Health Self-Assessment", r.status.clone(), p));
                        if let Some(ctrl) = &r.nvme_ctrl {
                            card = card
                                .child(kv_row("NVMe Spec Version", rf_win::folderanalyze::nvme::nvme_version_str(ctrl.spec_version), p))
                                .child(kv_row("PCI VID / SSVID", format!("0x{:04X} / 0x{:04X}", ctrl.vid, ctrl.ssvid), p))
                                .child(kv_row("IEEE OUI", format!("{:02X}:{:02X}:{:02X}", ctrl.ieee_oui[0], ctrl.ieee_oui[1], ctrl.ieee_oui[2]), p));
                        }
                        if prefs.query_fw_slots {
                            if let Some(fw) = &r.nvme_fw_slots {
                                let list = fw.slots.iter().map(|(s, rev)| {
                                    if *s == fw.active_slot { format!("Slot {s}: {rev} (Active)") } else { format!("Slot {s}: {rev}") }
                                }).collect::<Vec<_>>().join("  ·  ");
                                card = card.child(kv_row("Firmware Slots (Log 0x03)", if list.is_empty() { format!("Active slot {}", fw.active_slot) } else { list }, p));
                            }
                        }
                    } else if let Some(a) = &r.ata {
                        if let Some(rpm) = a.rotation_rate {
                            card = card.child(kv_row("Rotation Rate", format!("{rpm} RPM"), p));
                        }
                        if let Some(pc) = a.power_cycles {
                            card = card.child(kv_row("Number of Power Cycles", format!("{pc}"), p));
                        }
                        if let Some(h) = a.power_on_hours {
                            card = card.child(kv_row("Powered For", format!("{h} hours"), p));
                        }
                        if let Some(t) = a.temp_c {
                            card = card.child(kv_row("Current Temperature", format!("{t}° Celsius"), p));
                        }
                        card = card
                            .child(kv_row("Physical Device", a.physical_drive.clone(), p))
                            .child(kv_row("Overall Health Self-Assessment", r.status.clone(), p));
                    } else {
                        card = card.child(div().pt_1().text_xs().text_color(p.text_tertiary).child(r.note.clone()));
                    }
                }
                HealthTab::Attributes => {
                    if let Some(n) = &r.nvme {
                        let hdr = h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(p.divider)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_tertiary)
                            .child(div().w(px(52.)).child("ID"))
                            .child(div().flex_1().child("Attribute"))
                            .child(div().w(px(90.)).child("Failed"))
                            .child(div().w(px(90.)).child("Threshold"))
                            .child(div().w(px(150.)).text_right().child("Raw Value"))
                            .child(div().w(px(100.)).pl_3().child("Type"));
                        let attr_row = |id: &'static str, name: &'static str, failed: &'static str, thresh: String, raw: String, kind: &'static str| {
                            h_flex()
                                .w_full()
                                .px_2()
                                .py_1()
                                .border_b_1()
                                .border_color(p.divider)
                                .text_xs()
                                .child(div().w(px(52.)).font_family("Consolas").text_color(p.text_tertiary).child(id))
                                .child(div().flex_1().font_weight(FontWeight::MEDIUM).text_color(p.text).child(name))
                                .child(div().w(px(90.)).text_color(if failed == "never" { p.text_secondary } else { rgb(0xd64e48).into() }).child(failed))
                                .child(div().w(px(90.)).text_color(p.text_secondary).child(thresh))
                                .child(div().w(px(150.)).text_right().font_family("Consolas").text_color(p.text).child(raw))
                                .child(div().w(px(100.)).pl_3().text_color(p.text_tertiary).child(kind))
                        };
                        card = card
                            .child(hdr)
                            .child(attr_row("0x00", "Critical Warning", if n.critical_warning == 0 { "never" } else { "ACTIVE" }, "0".into(), format!("0x{:02X}", n.critical_warning), "pre-failure"))
                            .child(attr_row("0x01", "Composite Temperature", "never", "—".into(), format!("{} °C", n.temp_c), "old age"))
                            .child(attr_row("0x03", "Available Spare", if n.spare >= n.spare_threshold { "never" } else { "LOW" }, format!("{}%", n.spare_threshold), format!("{}%", n.spare), "pre-failure"))
                            .child(attr_row("0x05", "Percentage Used", if n.used_pct < 95 { "never" } else { "HIGH" }, "100%".into(), format!("{}%", n.used_pct), "old age"))
                            .child(attr_row("0x20", "Data Units Read", "never", "—".into(), format::size(n.read_bytes as u64), "old age"))
                            .child(attr_row("0x30", "Data Units Written", "never", "—".into(), format::size(n.written_bytes as u64), "old age"))
                            .child(attr_row("0x40", "Host Read Commands", "never", "—".into(), format!("{}", n.host_reads), "old age"))
                            .child(attr_row("0x50", "Host Write Commands", "never", "—".into(), format!("{}", n.host_writes), "old age"))
                            .child(attr_row("0x60", "Controller Busy Time", "never", "—".into(), format!("{} min", n.controller_busy_mins), "old age"))
                            .child(attr_row("0x70", "Power Cycles", "never", "—".into(), format!("{}", n.power_cycles), "old age"))
                            .child(attr_row("0x80", "Power-On Hours", "never", "—".into(), format!("{} h", n.power_on_hours), "old age"))
                            .child(attr_row("0x90", "Unsafe Shutdowns", "never", "—".into(), format!("{}", n.unsafe_shutdowns), "old age"))
                            .child(attr_row("0xA0", "Media & Data Integrity Errors", if n.media_errors == 0 { "never" } else { "ERRORS" }, "0".into(), format!("{}", n.media_errors), "pre-failure"))
                            .child(attr_row("0xB0", "Error Info Log Entries", "never", "—".into(), format!("{}", n.error_log_entries), "old age"));
                        // Extra nvme-cli thermal management & sensor attributes
                        if n.ext.tmt1_transitions > 0 || n.ext.tmt2_transitions > 0 {
                            card = card
                                .child(attr_row("0xD8", "Thermal Mgmt T1 Transitions", "never", "—".into(), format!("{} ({} s)", n.ext.tmt1_transitions, n.ext.tmt1_time_secs), "old age"))
                                .child(attr_row("0xDC", "Thermal Mgmt T2 Transitions", "never", "—".into(), format!("{} ({} s)", n.ext.tmt2_transitions, n.ext.tmt2_time_secs), "old age"));
                        }
                        if let Some(ctrl) = &r.nvme_ctrl {
                            if ctrl.wctemp_c > 0 || ctrl.cctemp_c > 0 {
                                card = card
                                    .child(attr_row("0x10A", "Warning Temp Threshold (WCTEMP)", "never", "—".into(), format!("{} °C", ctrl.wctemp_c), "info"))
                                    .child(attr_row("0x10C", "Critical Temp Threshold (CCTEMP)", "never", "—".into(), format!("{} °C", ctrl.cctemp_c), "info"));
                            }
                        }
                        for (si, st) in n.ext.temp_sensors_c.iter().enumerate() {
                            if let Some(c) = st {
                                card = card.child(attr_row(
                                    match si {
                                        0 => "0xC8",
                                        1 => "0xCA",
                                        2 => "0xCC",
                                        3 => "0xCE",
                                        4 => "0xD0",
                                        5 => "0xD2",
                                        6 => "0xD4",
                                        _ => "0xD6",
                                    },
                                    match si {
                                        0 => "Temperature Sensor 1",
                                        1 => "Temperature Sensor 2",
                                        2 => "Temperature Sensor 3",
                                        3 => "Temperature Sensor 4",
                                        4 => "Temperature Sensor 5",
                                        5 => "Temperature Sensor 6",
                                        6 => "Temperature Sensor 7",
                                        _ => "Temperature Sensor 8",
                                    },
                                    "never",
                                    "—".into(),
                                    format!("{c} °C"),
                                    "sensor",
                                ));
                            }
                        }
                    } else if let Some(a) = &r.ata {
                        let hdr = h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(p.divider)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_tertiary)
                            .child(div().w(px(40.)).child("ID"))
                            .child(div().flex_1().child("Name"))
                            .child(div().w(px(72.)).child("Failed"))
                            .child(div().w(px(64.)).text_right().child("Value"))
                            .child(div().w(px(64.)).text_right().child("Worst"))
                            .child(div().w(px(64.)).text_right().child("Thresh"))
                            .child(div().w(px(120.)).text_right().child("Raw"))
                            .child(div().w(px(88.)).pl_3().child("Type"))
                            .child(div().w(px(80.)).child("Flags"));
                        card = card.child(hdr);
                        for at in &a.attributes {
                            card = card.child(
                                h_flex()
                                    .w_full()
                                    .px_2()
                                    .py_0p5()
                                    .border_b_1()
                                    .border_color(p.divider)
                                    .text_xs()
                                    .child(div().w(px(40.)).font_family("Consolas").text_color(p.text_tertiary).child(format!("{}", at.id)))
                                    .child(div().flex_1().font_weight(FontWeight::MEDIUM).text_color(p.text).child(at.name.clone()))
                                    .child(div().w(px(72.)).text_color(if at.failed == "never" { p.text_secondary } else { rgb(0xd64e48).into() }).child(at.failed.clone()))
                                    .child(div().w(px(64.)).text_right().font_family("Consolas").text_color(p.text).child(format!("{}", at.normalized)))
                                    .child(div().w(px(64.)).text_right().font_family("Consolas").text_color(p.text_secondary).child(format!("{}", at.worst)))
                                    .child(div().w(px(64.)).text_right().font_family("Consolas").text_color(p.text_secondary).child(format!("{}", at.threshold)))
                                    .child(div().w(px(120.)).text_right().font_family("Consolas").text_color(p.text).child(at.raw.clone()))
                                    .child(div().w(px(88.)).pl_3().text_color(p.text_tertiary).child(at.attr_type.clone()))
                                    .child(div().w(px(80.)).font_family("Consolas").text_color(p.text_tertiary).child(at.flags.clone())),
                            );
                        }
                    } else {
                        card = card.child(div().text_xs().text_color(p.text_secondary).child(r.note.clone()));
                    }
                }
                HealthTab::ErrorLog => {
                    if let Some(n) = &r.nvme {
                        card = card
                            .child(kv_row("Media & Data Integrity Errors", format!("{}", n.media_errors), p))
                            .child(kv_row("Error Information Log Entries", format!("{}", n.error_log_entries), p));
                        if !prefs.query_error_log {
                            card = card.child(div().pt_2().text_xs().text_color(p.text_tertiary).child("Error Log Page 0x01 display is disabled in Settings › Extra Feature › Drive Health."));
                        } else if r.nvme_errors.is_empty() {
                            card = card.child(div().pt_2().text_xs().text_color(p.text_tertiary).child(if n.media_errors == 0 && n.error_log_entries == 0 {
                                "No errors recorded by the controller (Log Page 0x01)."
                            } else {
                                "Controller reported error count above, but Log Page 0x01 entries were empty or restricted on this handle."
                            }));
                        } else {
                            let hdr = h_flex()
                                .w_full()
                                .px_2()
                                .py_1()
                                .mt_1()
                                .border_b_1()
                                .border_color(p.divider)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_tertiary)
                                .child(div().w(px(72.)).child("Count"))
                                .child(div().w(px(56.)).child("SQID"))
                                .child(div().w(px(56.)).child("CID"))
                                .child(div().w(px(72.)).child("Status"))
                                .child(div().w(px(64.)).child("NSID"))
                                .child(div().flex_1().text_right().child("LBA"));
                            card = card.child(hdr);
                            for e in &r.nvme_errors {
                                card = card.child(
                                    h_flex()
                                        .w_full()
                                        .px_2()
                                        .py_0p5()
                                        .border_b_1()
                                        .border_color(p.divider)
                                        .text_xs()
                                        .font_family("Consolas")
                                        .child(div().w(px(72.)).text_color(p.text).child(format!("{}", e.error_count)))
                                        .child(div().w(px(56.)).text_color(p.text_secondary).child(format!("{}", e.sqid)))
                                        .child(div().w(px(56.)).text_color(p.text_secondary).child(format!("{}", e.cid)))
                                        .child(div().w(px(72.)).text_color(rgb(0xd64e48)).child(format!("0x{:04X}", e.status_field)))
                                        .child(div().w(px(64.)).text_color(p.text_secondary).child(format!("{}", e.nsid)))
                                        .child(div().flex_1().text_right().text_color(p.text).child(format!("{}", e.lba))),
                                );
                            }
                        }
                    } else if let Some(a) = &r.ata {
                        card = card
                            .child(kv_row("ATA Error Count", format!("{}", a.error_count), p))
                            .child(div().pt_2().text_xs().text_color(p.text_tertiary).child(if a.error_count == 0 {
                                "No ATA errors recorded."
                            } else {
                                "ATA errors detected. Consider backing up important data."
                            }));
                    } else {
                        card = card.child(div().text_xs().text_color(p.text_secondary).child(r.note.clone()));
                    }
                }
                HealthTab::TemperatureLog => {
                    if let Some(n) = &r.nvme {
                        card = card
                            .child(kv_row("Composite Temperature", format!("{}{}", fmt_temp(n.temp_c), if n.temp_c >= prefs.crit_temp_c { " [CRITICAL]" } else if n.temp_c >= prefs.warn_temp_c { " [WARM]" } else { "" }), p))
                            .child(kv_row("Warning Composite Temp Time", format!("{} min", n.warn_temp_time_mins), p))
                            .child(kv_row("Critical Composite Temp Time", format!("{} min", n.crit_temp_time_mins), p))
                            .child(kv_row("Thermal Mgmt T1 (Count / Time)", format!("{} / {} s", n.ext.tmt1_transitions, n.ext.tmt1_time_secs), p))
                            .child(kv_row("Thermal Mgmt T2 (Count / Time)", format!("{} / {} s", n.ext.tmt2_transitions, n.ext.tmt2_time_secs), p))
                            .child(kv_row("Thermal Status", if n.crit_temp_time_mins > 0 { "Overheated previously" } else if n.warn_temp_time_mins > 0 { "Reached warning temp" } else { "Normal" }.into(), p));
                        if let Some(ctrl) = &r.nvme_ctrl {
                            if ctrl.wctemp_c > 0 || ctrl.cctemp_c > 0 {
                                card = card
                                    .child(kv_row("Warning Threshold (WCTEMP)", format!("{}° Celsius", ctrl.wctemp_c), p))
                                    .child(kv_row("Critical Threshold (CCTEMP)", format!("{}° Celsius", ctrl.cctemp_c), p));
                            }
                        }
                        for (si, st) in n.ext.temp_sensors_c.iter().enumerate() {
                            if let Some(c) = st {
                                let label = match si {
                                    0 => "Temperature Sensor 1",
                                    1 => "Temperature Sensor 2",
                                    2 => "Temperature Sensor 3",
                                    3 => "Temperature Sensor 4",
                                    4 => "Temperature Sensor 5",
                                    5 => "Temperature Sensor 6",
                                    6 => "Temperature Sensor 7",
                                    _ => "Temperature Sensor 8",
                                };
                                card = card.child(kv_row(label, format!("{c}° Celsius"), p));
                            }
                        }
                    } else if let Some(a) = &r.ata {
                        card = card
                            .child(kv_row("Current Temperature", a.temp_c.map(|t| format!("{t}° Celsius")).unwrap_or_else(|| "—".into()), p))
                            .child(kv_row("Source", format!("smartctl ({})", a.physical_drive), p));
                    } else {
                        card = card.child(div().text_xs().text_color(p.text_secondary).child(r.note.clone()));
                    }
                }
                HealthTab::Advanced => {
                    card = card
                        .child(kv_row("Access Mode", "Zero-access read-only handle (dwDesiredAccess = 0)".into(), p))
                        .child(kv_row("Administrator Rights Required", "No".into(), p))
                        .child(kv_row("NVMe Log Page 0x02 Supported", if r.nvme.is_some() { "Yes".into() } else { "No".into() }, p))
                        .child(kv_row("Sector Read / Write Capable", "No (read-only metadata query)".into(), p));
                    if let Some(ctrl) = &r.nvme_ctrl {
                        let oacs = rf_win::folderanalyze::nvme::decode_oacs(ctrl.oacs);
                        let oncs = rf_win::folderanalyze::nvme::decode_oncs(ctrl.oncs);
                        card = card
                            .child(kv_row("Controller ID", format!("0x{:04X}", ctrl.controller_id), p))
                            .child(kv_row("MDTS (Max Data Transfer Shift)", format!("{} (2^{} pages)", ctrl.mdts, ctrl.mdts), p))
                            .child(kv_row("SQES / CQES", format!("0x{:02X} / 0x{:02X}", ctrl.sqes, ctrl.cqes), p))
                            .child(kv_row("Namespaces Reported", format!("{}", ctrl.num_namespaces), p))
                            .child(kv_row("Admin Capabilities (OACS)", if oacs.is_empty() { "—".into() } else { oacs.join(", ") }, p))
                            .child(kv_row("NVM Capabilities (ONCS)", if oncs.is_empty() { "—".into() } else { oncs.join(", ") }, p));
                        if !ctrl.power_states.is_empty() {
                            let ps_txt = ctrl
                                .power_states
                                .iter()
                                .take(8)
                                .map(|ps| {
                                    format!(
                                        "PS{}: {:.2}W{} (en {}µs / ex {}µs)",
                                        ps.index,
                                        ps.max_power_mw as f32 / 1000.0,
                                        if ps.non_operational { " non-op" } else { "" },
                                        ps.entry_lat_us,
                                        ps.exit_lat_us
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("  ·  ");
                            card = card.child(kv_row("Power States (PSD0..)", ps_txt, p));
                        }
                    }
                        if prefs.query_identify_ns {
                            if let Some(ns) = &r.nvme_ns {
                                let fmts = ns
                                    .lba_formats
                                    .iter()
                                    .map(|f| {
                                        if f.active {
                                            format!("LBAF{}: {}B (+{}B)*", f.index, f.data_size_bytes, f.metadata_bytes)
                                        } else {
                                            format!("LBAF{}: {}B (+{}B)", f.index, f.data_size_bytes, f.metadata_bytes)
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join("  ·  ");
                                card = card
                                    .child(kv_row("Namespace 1 (NSZE / NCAP / NUSE)", format!("{} / {} / {}", ns.nsze, ns.ncap, ns.nuse), p))
                                    .child(kv_row("LBA Formats (* = Active)", fmts, p));
                            }
                        }
                        if prefs.query_self_test {
                            if let Some(st) = &r.nvme_self_test {
                                let cur = if st.current_op == 0 { "Idle".into() } else { format!("Op {} ({}%)", st.current_op, st.completion_pct) };
                                card = card.child(kv_row("Device Self-Test (Log 0x06)", format!("{} · {} recorded result(s)", cur, st.results.len()), p));
                                for res in st.results.iter().take(5) {
                                    card = card.child(kv_row(
                                        "  Self-Test Result",
                                        format!(
                                            "{} — {} @ {} POH",
                                            rf_win::folderanalyze::nvme::self_test_type_label(res.test_type),
                                            rf_win::folderanalyze::nvme::self_test_result_label(res.result_code),
                                            res.power_on_hours
                                        ),
                                        p,
                                    ));
                                }
                            }
                        }
                }
            }

            body = body.child(card);
        }
    }

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(sub_bar)
        .child(
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(body).child(
                gpui_kit::component::scroll::Scrollbar::vertical(&health_scroll)
                    .id("fa-health-scroll")
                    .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
            ),
        )
        .into_any_element()
}
