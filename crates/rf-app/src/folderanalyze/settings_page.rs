//! Settings page for FolderAnalyze, Compare, Empty Folders, Drive Health, and Portable config.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::theme::{self, Palette};

pub fn page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_path = crate::settings::app_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "<exe_dir>\\config".to_string());

    let card = |title: &'static str, body: String| -> AnyElement {
        v_flex()
            .p_3()
            .gap_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
            .child(div().text_xs().text_color(p.text_secondary).child(body))
            .into_any_element()
    };

    vec![
        card(
            "Portable Configuration Directory",
            format!("All settings, rules, empty-folder options, and drive history are stored inside:\n{cfg_path}\n\nFiles: settings.toml · rules.json · empty_dirs.json · disk_history.json"),
        ),
        card(
            "Folder Analyze & Disk Report (Toolbar: Report)",
            "Opens Disk Usage with FolderSizes-style tabs: Details, Bar Graph, Pie Graph, Folder Map, Report (Largest, Temporary, File Types, File Sizes, File Depths, Similar Folders, App Leftovers), and Save Space.".into(),
        ),
        card(
            "Empty Folders Scanner (Toolbar: Empty)",
            "Opens a standalone RED-style tab with Scan, Settings, and About sub-tabs. Defaults to Move to Recycle Bin, 0 KB files count as empty, skips system folders, and saves rules to config\\empty_dirs.json.".into(),
        ),
        card(
            "Folder & File Compare (Toolbar: Compare)",
            "Opens a standalone Beyond Compare-style tab with dual aligned panes (Name | Size), All / Diffs / Same / Left Only / Right Only filters, Swap, Refresh, and a comparison log.".into(),
        ),
        card(
            "Drive Health — NVMe SMART (Toolbar: Health)",
            "Opens a standalone read-only device health tab. Uses a zero-access handle (dwDesiredAccess = 0) to inspect NVMe temperature, % life used, spare %, power-on hours, written/read bytes, and media errors without administrator rights.".into(),
        ),
    ]
}
