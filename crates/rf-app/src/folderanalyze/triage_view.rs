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
    _cx: &mut Context<V>,
) -> AnyElement {
    let section = |title: &'static str, items: &[String]| {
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
            for s in items.iter().take(100) {
                box_el = box_el.child(div().text_xs().font_family("Consolas").text_color(p.text).overflow_hidden().whitespace_nowrap().child(s.clone()));
            }
        }
        box_el
    };

    v_flex()
        .id("qt-body")
        .size_full()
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
        .child(section("URLs", &state.indicators.urls))
        .child(section("Emails", &state.indicators.emails))
        .child(section("IPv4 Addresses", &state.indicators.ips))
        .child(section("Extracted Strings", &state.indicators.strings))
        .into_any_element()
}
