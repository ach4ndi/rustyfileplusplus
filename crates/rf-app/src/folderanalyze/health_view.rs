//! NVMe Drive Health panel (uses `rf_win::folderanalyze::health`, zero-access handle, no admin).

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use rf_core::format;
use rf_win::folderanalyze::health::DriveHealthReport;

use crate::theme::{self, Palette};

pub fn render_health(reports: &[DriveHealthReport], p: &Palette) -> AnyElement {
    let mut body = v_flex()
        .id("fa-health")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p_4()
        .gap_3();

    body = body.child(
        v_flex()
            .gap_0p5()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Drive Health (NVMe SMART — read-only, no admin)"))
            .child(div().text_xs().text_color(p.text_tertiary).child("Opens each drive with zero access rights (dwDesiredAccess = 0) so no sector can be read or written.")),
    );

    if reports.is_empty() {
        body = body.child(div().p_4().text_sm().text_color(p.text_tertiary).child("No drive health report loaded yet."));
    } else {
        for (i, r) in reports.iter().enumerate() {
            let mut card = v_flex()
                .id(("fa-hr", i))
                .p_3()
                .gap_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("{} — {}", r.drive_letter, if r.model.is_empty() { "Disk" } else { &r.model })))
                        .child(div().px_1p5().py_0p5().rounded(theme::RADIUS_SM).text_xs().text_color(p.accent).child(r.bus_type.clone()))
                        .child(div().flex_1())
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(rgb(0x3eb258)).child(r.status.clone())),
                )
                .child(div().text_xs().text_color(p.text_secondary).child(r.note.clone()));

            if let Some(n) = &r.nvme {
                let metric = |label: &'static str, val: String| {
                    v_flex()
                        .px_2p5()
                        .py_1p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .gap_0p5()
                        .child(div().text_xs().text_color(p.text_tertiary).child(label))
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(val))
                };
                card = card.child(
                    h_flex()
                        .gap_2()
                        .mt_1()
                        .flex_wrap()
                        .child(metric("Temperature", format!("{} °C", n.temp_c)))
                        .child(metric("Rated life used", format!("{}%", n.used_pct)))
                        .child(metric("Spare left", format!("{}%", n.spare)))
                        .child(metric("Power-on hours", format!("{}", n.power_on_hours)))
                        .child(metric("Data written", format::size(n.written_bytes as u64)))
                        .child(metric("Data read", format::size(n.read_bytes as u64)))
                        .child(metric("Media errors", format!("{}", n.media_errors)))
                        .child(metric("Unsafe shutdowns", format!("{}", n.unsafe_shutdowns))),
                );
            }
            body = body.child(card);
        }
    }

    body.into_any_element()
}
