//! Quick Triage tab (`ToolKind::QuickTriage`):
//! Extracts printable strings, URLs, emails, IPv4s, flags extension-vs-magic mismatches,
//! and runs optional `yara.exe` rule scans if installed in `tools\`.

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::glint_tools::{ExtractedIndicators, ForensicsConfig, extract_indicators};
use rf_win::folderanalyze::smart_organizer::detect_binary_category;

use crate::theme::{self, Palette};

pub struct QuickTriageState {
    pub path: PathBuf,
    pub magic: String,
    pub mismatch: Option<String>,
    pub indicators: ExtractedIndicators,
    pub loaded: bool,
    pub yara_available: bool,
    pub notice: Option<String>,
    pub scroll: ScrollHandle,
    config_dir: Option<PathBuf>,
}

impl QuickTriageState {
    pub fn new(path: PathBuf, config_dir: Option<PathBuf>) -> Self {
        let yara_available = rf_win::folderanalyze::ext_search::find_tool("yara.exe").is_some();
        Self {
            path,
            magic: String::new(),
            mismatch: None,
            indicators: ExtractedIndicators::default(),
            loaded: false,
            yara_available,
            notice: None,
            scroll: ScrollHandle::new(),
            config_dir,
        }
    }

    pub fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let cfg = self.config_dir.as_deref().map(ForensicsConfig::load).unwrap_or_default();
        let (cat, sig) = detect_binary_category(&self.path);
        self.magic = format!("{cat} ({sig})");
        let ext = self.path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !ext.is_empty() {
            let suspect = (cat.contains("Executables") && !matches!(ext.as_str(), "exe" | "dll" | "sys" | "scr" | "msi"))
                || (cat.contains("PDF") && ext != "pdf")
                || (cat.contains("JPEG") && !matches!(ext.as_str(), "jpg" | "jpeg"))
                || (cat.contains("PNG") && !matches!(ext.as_str(), "png" | "apng"));
            if suspect {
                self.mismatch = Some(format!("Extension is .{ext} but binary magic is {cat} ({sig})!"));
            }
        }
        if let Ok(bytes) = std::fs::read(&self.path) {
            let slice = &bytes[..bytes.len().min(2 * 1024 * 1024)];
            self.indicators = extract_indicators(slice, cfg.triage_min_string_len, 400);
        }
    }
}

pub fn render_quick_triage<V: 'static>(
    state: &QuickTriageState,
    p: &Palette,
    cx: &mut Context<V>,
) -> AnyElement {
    let section = |key: &'static str, title: &'static str, items: &[String], cx: &mut Context<V>| {
        let mut box_el = v_flex()
            .p_3()
            .gap_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(format!("{title} ({})", items.len())));
        if items.is_empty() {
            box_el = box_el.child(div().text_xs().text_color(p.text_tertiary).child("None detected."));
        } else {
            for (i, s) in items.iter().take(100).enumerate() {
                let s_cp = s.clone();
                box_el = box_el.child(
                    div()
                        .id((key, i))
                        .text_xs()
                        .font_family("Consolas")
                        .text_color(p.text)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .hover(|st| st.bg(p.hover))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                            use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                            use gpui_kit::assets::IconName as L;
                            let cp = s_cp.clone();
                            let items = vec![
                                Item::action("Copy Value", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cp.clone()));
                                }),
                            ];
                            fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                        }))
                        .child(s.clone()),
                );
            }
        }
        box_el
    };

    let body = v_flex()
        .id("qt-body")
        .track_scroll(&state.scroll)
        .size_full()
        .overflow_hidden()
        .overflow_y_scroll()
        .p_4()
        .gap_3()
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Quick Triage — {}", state.path.display())))
                .child(div().text_xs().text_color(p.accent).child(state.magic.clone())),
        )
        .when_some(state.mismatch.clone(), |d, m| {
            d.child(div().p_2p5().rounded(theme::RADIUS_SM).border_1().border_color(rgb(0xef4444)).bg(rgba(0xef444422)).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xef4444)).child(format!("⚠ Mismatch: {m}")))
        })
        .child(div().text_xs().text_color(p.text_tertiary).child(if state.yara_available { "yara.exe detected in tools\\ / PATH." } else { "Tip: place yara.exe in tools\\ (Settings › Extra Feature › Additional Tools) for YARA rule scanning." }))
        .child(section("qt-url", "URLs", &state.indicators.urls, cx))
        .child(section("qt-em", "Emails", &state.indicators.emails, cx))
        .child(section("qt-ip", "IPv4 Addresses", &state.indicators.ips, cx))
        .child(section("qt-str", "Extracted Strings", &state.indicators.strings, cx));
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(body)
        .child(
            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                .id("qt-scroll")
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
        )
        .into_any_element()
}
