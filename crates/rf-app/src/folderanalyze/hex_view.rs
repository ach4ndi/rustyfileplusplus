//! Built-in Hex Viewer tab (`ToolKind::HexViewer`).
//! Displays offset, hex bytes, and ASCII side-by-side in 4 KiB pages with magic signature detection.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use rf_core::folderanalyze::glint_tools::{ForensicsConfig, format_hex_row};
use rf_core::format;
use rf_win::folderanalyze::smart_organizer::detect_binary_category;

use crate::theme::{self, Palette};

thread_local! {
    static HEX_SCROLL: ScrollHandle = ScrollHandle::new();
}

const PAGE_BYTES: u64 = 4096;

pub struct HexViewState {
    pub path: PathBuf,
    pub file_size: u64,
    pub page: u64,
    pub bytes_per_row: usize,
    pub chunk: Vec<u8>,
    pub magic_badge: String,
    pub loaded_page: Option<u64>,
    pub error: Option<String>,
}

impl HexViewState {
    pub fn new(path: PathBuf, config_dir: Option<&std::path::Path>) -> Self {
        let cfg = config_dir.map(ForensicsConfig::load).unwrap_or_default();
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let (cat, sig) = detect_binary_category(&path);
        Self {
            path,
            file_size,
            page: 0,
            bytes_per_row: cfg.hex_bytes_per_row.clamp(8, 32),
            chunk: Vec::new(),
            magic_badge: format!("{cat} ({sig})"),
            loaded_page: None,
            error: None,
        }
    }

    pub fn total_pages(&self) -> u64 {
        if self.file_size == 0 { 1 } else { (self.file_size + PAGE_BYTES - 1) / PAGE_BYTES }
    }

    pub fn ensure_loaded(&mut self) {
        if self.loaded_page == Some(self.page) {
            return;
        }
        self.loaded_page = Some(self.page);
        let offset = self.page * PAGE_BYTES;
        match File::open(&self.path) {
            Ok(mut f) => {
                if f.seek(SeekFrom::Start(offset)).is_ok() {
                    let mut buf = vec![0u8; PAGE_BYTES as usize];
                    match f.read(&mut buf) {
                        Ok(n) => {
                            buf.truncate(n);
                            self.chunk = buf;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn set_page(&mut self, p: u64) {
        let next = p.min(self.total_pages().saturating_sub(1));
        if next != self.page {
            self.page = next;
            self.loaded_page = None;
        }
    }
}

pub fn render_hex_view<V: 'static>(
    state: &HexViewState,
    p: &Palette,
    cx: &mut Context<V>,
    on_page: impl Fn(&mut V, u64, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let total = state.total_pages();
    let cur = state.page;
    let cb_f = on_page.clone();
    let cb_p = on_page.clone();
    let cb_n = on_page.clone();
    let cb_l = on_page.clone();

    let btn = |id: &'static str, lbl: &'static str| {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .text_xs()
            .text_color(p.text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(lbl)
    };

    let toolbar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(btn("hx-f", "«").on_click(cx.listener(move |v, _, _, cx| cb_f(v, 0, cx))))
        .child(btn("hx-p", "‹").on_click(cx.listener(move |v, _, _, cx| cb_p(v, cur.saturating_sub(1), cx))))
        .child(div().text_xs().text_color(p.text).child(format!("Page {} / {}", cur + 1, total)))
        .child(btn("hx-n", "›").on_click(cx.listener(move |v, _, _, cx| cb_n(v, cur + 1, cx))))
        .child(btn("hx-l", "»").on_click(cx.listener(move |v, _, _, cx| cb_l(v, total.saturating_sub(1), cx))))
        .child(div().text_xs().text_color(p.accent).pl_2().child(state.magic_badge.clone()))
        .child(div().flex_1())
        .child(div().text_xs().text_color(p.text_tertiary).child(format::size(state.file_size)));

    let base_off = cur * PAGE_BYTES;
    let bpr = state.bytes_per_row.max(8);
    let hex_scroll = HEX_SCROLL.with(Clone::clone);
    let mut rows = v_flex().id("hx-rows").track_scroll(&hex_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_0p5();
    if let Some(err) = &state.error {
        rows = rows.child(div().text_sm().text_color(rgb(0xef4444)).child(err.clone()));
    } else if state.chunk.is_empty() {
        rows = rows.child(div().text_sm().text_color(p.text_tertiary).child("Empty file (0 bytes)."));
    } else {
        for (i, slice) in state.chunk.chunks(bpr).enumerate() {
            let (off, hex, asc) = format_hex_row(base_off + (i * bpr) as u64, slice);
            rows = rows.child(
                h_flex()
                    .gap_4()
                    .font_family("Consolas")
                    .text_xs()
                    .child(div().w(px(72.)).text_color(p.accent).child(off))
                    .child(div().flex_1().text_color(p.text).whitespace_nowrap().child(hex))
                    .child(div().w(px(150.)).text_color(p.text_secondary).whitespace_nowrap().child(asc)),
            );
        }
    }

    let body = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(rows)
        .child(Scrollbar::vertical(&hex_scroll).id("hx-rows-scroll").mode(ScrollbarMode::Always));

    v_flex().size_full().overflow_hidden().child(toolbar).child(body).into_any_element()
}
