//! Full-featured Font Viewer tab (AKFont + FontDrop style).
//! Sub-tabs: `View font` (templates, size controls, live rendering) | `Table of characters` (cmap grid) | `Info` (metadata + OpenType features).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::font_config::{FontTemplate, FontViewerConfig};
use rf_core::format;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum FontSubTab {
    #[default]
    Preview,
    Chars,
    Info,
    Languages,
    Validation,
}

#[derive(Clone, Debug)]
pub struct VariationAxisInfo {
    pub tag: String,
    pub min: f32,
    pub default: f32,
    pub max: f32,
    pub hidden: bool,
}

#[derive(Clone, Debug)]
pub struct FontMeta {
    pub family: SharedString,
    pub style: String,
    pub full_name: String,
    pub postscript_name: String,
    pub version: String,
    pub designer: String,
    pub manufacturer: String,
    pub copyright: String,
    pub license: String,
    pub glyph_count: u16,
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    pub is_italic: bool,
    pub is_bold: bool,
    pub is_monospace: bool,
    pub ot_features: Vec<String>,
    pub var_axes: Vec<VariationAxisInfo>,
    pub chars: Vec<char>,
    pub file_size: u64,
}

pub struct FontViewState {
    pub path: PathBuf,
    pub sub_tab: FontSubTab,
    pub template: FontTemplate,
    pub font_size: u32,
    pub show_hex: bool,
    pub custom_text: String,
    pub custom_input: Option<Entity<InputState>>,
    pub var_weight: Option<f32>,
    pub var_italic: bool,
    pub meta: Option<FontMeta>,
    pub error: Option<String>,
    pub loaded: bool,
    pub scroll: ScrollHandle,
}

impl FontViewState {
    pub fn new(path: PathBuf, config_dir: Option<&Path>) -> Self {
        let cfg = config_dir.map(FontViewerConfig::load).unwrap_or_default();
        Self {
            path,
            sub_tab: FontSubTab::Preview,
            template: cfg.default_template,
            font_size: cfg.default_size_px.clamp(12, 144),
            show_hex: cfg.show_unicode_hex,
            custom_text: cfg.custom_text,
            custom_input: None,
            var_weight: None,
            var_italic: false,
            meta: None,
            error: None,
            loaded: false,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn ensure_loaded(&mut self, cx: &mut App) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let raw = match std::fs::read(&self.path) {
            Ok(d) => d,
            Err(e) => {
                self.error = Some(format!("Failed to read font file: {e}"));
                return;
            }
        };
        let file_size = raw.len() as u64;
        let ext = self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        let data = if ext == "woff2" {
            match wuff::decompress_woff2(&raw) {
                Ok(d) => d,
                Err(e) => {
                    self.error = Some(format!("Failed to decode WOFF2 font: {e:?}"));
                    return;
                }
            }
        } else if ext == "woff" {
            match wuff::decompress_woff1(&raw) {
                Ok(d) => d,
                Err(e) => {
                    self.error = Some(format!("Failed to decode WOFF font: {e:?}"));
                    return;
                }
            }
        } else {
            raw
        };

        let Some(meta) = parse_font_meta(&data, file_size) else {
            self.error = Some("Could not parse font tables (file may be corrupted or unsupported).".to_string());
            return;
        };

        if let Err(e) = cx.text_system().add_fonts(vec![Cow::Owned(data)]) {
            self.error = Some(format!("Font could not be loaded by renderer: {e}"));
            return;
        }
        if self.var_weight.is_none() {
            self.var_weight = meta
                .var_axes
                .iter()
                .find(|a| a.tag == "wght")
                .map(|a| a.default);
        }
        self.meta = Some(meta);
    }
}

fn parse_font_meta(data: &[u8], file_size: u64) -> Option<FontMeta> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    let pick = |ids: &[u16]| -> String {
        for id in ids {
            let mut fallback = None;
            for n in face.names().into_iter().filter(|n| n.name_id == *id) {
                if let Some(s) = n.to_string() {
                    if n.language_id == 0x0409 {
                        return s;
                    }
                    fallback.get_or_insert(s);
                }
            }
            if let Some(s) = fallback {
                return s;
            }
        }
        String::new()
    };

    let family = pick(&[ttf_parser::name_id::TYPOGRAPHIC_FAMILY, ttf_parser::name_id::FAMILY]);
    if family.is_empty() {
        return None;
    }

    // Collect mapped Unicode code points from cmap (capped for crisp UI performance).
    let mut char_set = BTreeSet::new();
    if let Some(cmap) = face.tables().cmap {
        for sub in cmap.subtables {
            if sub.is_unicode() {
                sub.codepoints(|cp| {
                    if cp >= 0x20 && char_set.len() < 1200 {
                        if let Some(ch) = char::from_u32(cp) {
                            char_set.insert(ch);
                        }
                    }
                });
            }
        }
    }

    // Collect OpenType GSUB / GPOS feature tags (FontDrop-style).
    let mut feat_set = BTreeSet::new();
    if let Some(gsub) = face.tables().gsub {
        for f in gsub.features {
            feat_set.insert(f.tag.to_string());
        }
    }
    if let Some(gpos) = face.tables().gpos {
        for f in gpos.features {
            feat_set.insert(f.tag.to_string());
        }
    }

    let var_axes: Vec<VariationAxisInfo> = if face.is_variable() {
        face.variation_axes()
            .into_iter()
            .map(|a| VariationAxisInfo {
                tag: a.tag.to_string(),
                min: a.min_value,
                default: a.def_value,
                max: a.max_value,
                hidden: a.hidden,
            })
            .collect()
    } else {
        Vec::new()
    };

    Some(FontMeta {
        family: family.into(),
        style: pick(&[ttf_parser::name_id::TYPOGRAPHIC_SUBFAMILY, ttf_parser::name_id::SUBFAMILY]),
        full_name: pick(&[ttf_parser::name_id::FULL_NAME]),
        postscript_name: pick(&[ttf_parser::name_id::POST_SCRIPT_NAME]),
        version: pick(&[ttf_parser::name_id::VERSION]),
        designer: pick(&[ttf_parser::name_id::DESIGNER]),
        manufacturer: pick(&[ttf_parser::name_id::MANUFACTURER]),
        copyright: pick(&[ttf_parser::name_id::COPYRIGHT_NOTICE]),
        license: pick(&[ttf_parser::name_id::LICENSE]),
        glyph_count: face.number_of_glyphs(),
        units_per_em: face.units_per_em(),
        ascender: face.ascender(),
        descender: face.descender(),
        line_gap: face.line_gap(),
        is_italic: face.is_italic(),
        is_bold: face.is_bold(),
        is_monospace: face.is_monospaced(),
        ot_features: feat_set.into_iter().collect(),
        var_axes,
        chars: char_set.into_iter().collect(),
        file_size,
    })
}

pub fn render_font_view<V: 'static>(
    state: &FontViewState,
    p: &Palette,
    cx: &mut Context<V>,
    on_subtab: impl Fn(&mut V, FontSubTab, &mut Context<V>) + 'static + Clone,
    on_template: impl Fn(&mut V, FontTemplate, &mut Context<V>) + 'static + Clone,
    on_size: impl Fn(&mut V, u32, &mut Context<V>) + 'static + Clone,
    on_weight: impl Fn(&mut V, f32, &mut Context<V>) + 'static + Clone,
    on_italic: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let sub_btn = |id: &'static str, label: &'static str, which: FontSubTab, cx: &mut Context<V>| {
        let on = state.sub_tab == which;
        let cb = on_subtab.clone();
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .text_xs()
            .cursor_pointer()
            .when(on, |d| d.bg(p.selection).text_color(p.text).font_weight(FontWeight::MEDIUM))
            .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, which, cx)))
            .child(label)
    };

    let header = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(sub_btn("fv-preview", "View font", FontSubTab::Preview, cx))
        .child(sub_btn("fv-chars", "Table of characters", FontSubTab::Chars, cx))
        .child(sub_btn("fv-info", "Info (Tables)", FontSubTab::Info, cx))
        .child(sub_btn("fv-langs", "Languages & OT", FontSubTab::Languages, cx))
        .child(sub_btn("fv-valid", "Validation", FontSubTab::Validation, cx))
        .child(div().flex_1())
        .child({
            let f_path = state.path.clone();
            let f_fam = state.meta.as_ref().map(|m| m.family.clone()).unwrap_or_default();
            div()
                .id("fv-path-lbl")
                .text_xs()
                .text_color(p.text_tertiary)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                    use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                    use gpui_kit::assets::IconName as L;
                    let pt = f_path.clone();
                    let pc = f_path.display().to_string();
                    let pf = f_fam.clone();
                    let items = vec![
                        Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                            crate::workspace::open_path_select_in_tab(pt.clone(), window, cx);
                        }),
                        Item::action("Copy File Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(pc.clone()));
                        }),
                        Item::action("Copy Font Family", MenuIcon::Lucide(L::FileText), move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(pf.to_string()));
                        }),
                    ];
                    fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                }))
                .child(state.path.display().to_string())
        });

    let Some(meta) = &state.meta else {
        return v_flex()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .p_6()
                    .text_sm()
                    .text_color(p.text_secondary)
                    .child(state.error.clone().unwrap_or_else(|| "Loading font…".into())),
            )
            .into_any_element();
    };

    let body: AnyElement = match state.sub_tab {
        FontSubTab::Preview => {
            let mut tpl_row = h_flex().gap_1().flex_wrap();
            for (i, tpl) in FontTemplate::ALL.into_iter().enumerate() {
                let on = state.template == tpl;
                let cb = on_template.clone();
                tpl_row = tpl_row.child(
                    div()
                        .id(("fv-tpl", i))
                        .px_2()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, tpl, cx)))
                        .child(tpl.label()),
                );
            }
            let mut sz_row = h_flex().gap_1().items_center();
            for sz in [16u32, 24, 36, 48, 64, 72, 96] {
                let on = state.font_size == sz;
                let cb = on_size.clone();
                sz_row = sz_row.child(
                    div()
                        .id(("fv-sz", sz as usize))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| cb(v, sz, cx)))
                        .child(format!("{sz}")),
                );
            }
            let wght_axis = meta.var_axes.iter().find(|a| a.tag == "wght");
            let has_slant_axis = meta.var_axes.iter().any(|a| a.tag == "ital" || a.tag == "slnt");
            let var_bar = (!meta.var_axes.is_empty()).then(|| {
                let mut bar = h_flex().gap_2().items_center().flex_wrap();
                bar = bar.child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child("Variable:"));
                if let Some(ax) = wght_axis {
                    let cur_w = state.var_weight.unwrap_or(ax.default);
                    let mut w_row = h_flex().gap_1().items_center().flex_wrap();
                    w_row = w_row.child(div().text_xs().text_color(p.text_tertiary).child("wght"));
                    for (i, w) in [100.0_f32, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0]
                        .into_iter()
                        .filter(|w| *w >= ax.min - 0.1 && *w <= ax.max + 0.1)
                        .enumerate()
                    {
                        let on = (cur_w - w).abs() < 25.0;
                        let cb = on_weight.clone();
                        w_row = w_row.child(
                            div()
                                .id(("fv-wght", i))
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(if on { p.accent } else { p.divider })
                                .bg(if on { p.selection } else { p.pressed })
                                .text_xs()
                                .text_color(if on { p.text } else { p.text_secondary })
                                .cursor_pointer()
                                .on_click(cx.listener(move |v, _, _, cx| cb(v, w, cx)))
                                .child(format!("{w:.0}")),
                        );
                    }
                    let def_w = ax.default;
                    let cb_reset = on_weight.clone();
                    w_row = w_row.child(
                        div()
                            .id("fv-wght-reset")
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb_reset(v, def_w, cx)))
                            .child(format!("Reset ({def_w:.0})")),
                    );
                    bar = bar.child(w_row);
                }
                if has_slant_axis {
                    let on = state.var_italic;
                    let cb = on_italic.clone();
                    bar = bar.child(
                        div()
                            .id("fv-var-italic")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb(v, !on, cx)))
                            .child("Italic / Slant"),
                    );
                }
                let extra_axes: Vec<String> = meta
                    .var_axes
                    .iter()
                    .filter(|a| !a.hidden && a.tag != "wght" && a.tag != "ital" && a.tag != "slnt")
                    .map(|a| format!("{} {:.0}–{:.0}", a.tag, a.min, a.max))
                    .collect();
                if !extra_axes.is_empty() {
                    bar = bar.child(
                        div()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .child(format!("Other axes: {}", extra_axes.join(", "))),
                    );
                }
                bar
            });

            let sample = state.template.text(&state.custom_text);
            let active_weight = FontWeight(state.var_weight.unwrap_or(400.0).clamp(100.0, 900.0));
            let custom_box = (state.template == FontTemplate::Custom)
                .then(|| state.custom_input.as_ref())
                .flatten()
                .map(|input| {
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(div().text_xs().text_color(p.text_secondary).flex_shrink_0().child("Preview text:"))
                        .child(div().flex_1().min_w_0().child(crate::text_menu::input(input)))
                });

            v_flex()
                .id("fv-body")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_5()
                .gap_4()
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(tpl_row)
                        .child(sz_row),
                )
                .when_some(var_bar, |d, bar| d.child(bar))
                .when_some(custom_box, |d, box_el| d.child(box_el))
                .child(
                    v_flex()
                        .gap_1()
                        .child(div().text_xs().text_color(p.text_tertiary).child(format!("{} — {} · {} glyphs · {} px", meta.family, meta.style, meta.glyph_count, state.font_size)))
                        .child(
                            v_flex()
                                .p_4()
                                .gap_2()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .bg(p.pressed)
                                .children(sample.lines().map(|line| {
                                    div()
                                        .font_family(meta.family.clone())
                                        .font_weight(active_weight)
                                        .when(state.var_italic, |d| d.italic())
                                        .text_size(px(state.font_size as f32))
                                        .text_color(p.text)
                                        .child(line.to_string())
                                })),
                        )
                        .child(div().pt_3().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text_secondary).child("Waterfall Preview"))
                        .child(
                            v_flex()
                                .p_3()
                                .gap_1p5()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .bg(p.pressed)
                                .children([12u32, 14, 16, 20, 24, 32, 48, 64].into_iter().map(|sz| {
                                    let first_line = sample.lines().next().unwrap_or("The quick brown fox jumps over the lazy dog");
                                    h_flex()
                                        .gap_3()
                                        .items_baseline()
                                        .overflow_hidden()
                                        .child(div().w(px(36.)).flex_shrink_0().text_xs().text_color(p.text_tertiary).child(format!("{sz}px")))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .font_family(meta.family.clone())
                                                .font_weight(active_weight)
                                                .when(state.var_italic, |d| d.italic())
                                                .text_size(px(sz as f32))
                                                .text_color(p.text)
                                                .child(first_line.to_string()),
                                        )
                                })),
                        ),
                )
                .into_any_element()
        }
        FontSubTab::Chars => {
            let mut grid = h_flex().flex_wrap().gap_1p5();
            for (i, &ch) in meta.chars.iter().take(480).enumerate() {
                grid = grid.child(
                    v_flex()
                        .id(("fv-ch", i))
                        .w(px(58.))
                        .h(px(62.))
                        .items_center()
                        .justify_center()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .hover(|s| s.bg(p.hover))
                        .child(div().font_family(meta.family.clone()).text_size(px(24.)).text_color(p.text).child(ch.to_string()))
                        .when(state.show_hex, |d| {
                            d.child(div().text_xs().text_color(p.text_tertiary).child(format!("U+{:04X}", ch as u32)))
                        }),
                );
            }
            v_flex()
                .id("fv-chars-body")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .child(div().text_xs().text_color(p.text_secondary).child(format!("Showing {} of {} mapped Unicode characters (total glyphs: {})", meta.chars.len().min(480), meta.chars.len(), meta.glyph_count)))
                .child(grid)
                .into_any_element()
        }
        FontSubTab::Info => {
            let row = |k: &'static str, v: String| -> AnyElement {
                h_flex()
                    .py_1()
                    .px_2()
                    .gap_3()
                    .border_b_1()
                    .border_color(p.divider)
                    .child(div().w(px(140.)).flex_shrink_0().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_tertiary).child(k))
                    .child(div().flex_1().min_w_0().text_xs().font_family("Consolas").text_color(p.text).child(if v.is_empty() { "—".into() } else { v }))
                    .into_any_element()
            };
            let tbl_hdr = |title: &'static str| -> AnyElement {
                div()
                    .w_full()
                    .px_2()
                    .py_1()
                    .bg(p.text)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .font_family("Consolas")
                    .text_color(p.window_bg)
                    .child(title)
                    .into_any_element()
            };
            let left_col = v_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(
                    v_flex()
                        .w_full()
                        .border_1()
                        .border_color(p.divider)
                        .child(tbl_hdr("name — Naming Table"))
                        .child(row("fontFamily", meta.family.to_string()))
                        .child(row("fontSubfamily", meta.style.clone()))
                        .child(row("fullName", meta.full_name.clone()))
                        .child(row("postScriptName", meta.postscript_name.clone()))
                        .child(row("version", meta.version.clone()))
                        .child(row("designer", meta.designer.clone()))
                        .child(row("manufacturer", meta.manufacturer.clone()))
                        .child(row("copyright", meta.copyright.clone()))
                        .child(row("license", meta.license.clone())),
                )
                .child(
                    v_flex()
                        .w_full()
                        .border_1()
                        .border_color(p.divider)
                        .child(tbl_hdr("head — Font Header Table"))
                        .child(row("unitsPerEm", format!("{}", meta.units_per_em)))
                        .child(row("glyphCount", format!("{}", meta.glyph_count)))
                        .child(row("fileSize", format::size(meta.file_size))),
                );
            let right_col = v_flex()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(
                    v_flex()
                        .w_full()
                        .border_1()
                        .border_color(p.divider)
                        .child(tbl_hdr("OS/2 — Metrics & Flags Table"))
                        .child(row("sTypoAscender", format!("{}", meta.ascender)))
                        .child(row("sTypoDescender", format!("{}", meta.descender)))
                        .child(row("sTypoLineGap", format!("{}", meta.line_gap)))
                        .child(row("fsItalic", format!("{}", meta.is_italic)))
                        .child(row("fsBold", format!("{}", meta.is_bold)))
                        .child(row("isFixedPitch", format!("{}", meta.is_monospace)))
                        .child(row("variableFont", if meta.var_axes.is_empty() { "No".into() } else { format!("Yes ({} axes)", meta.var_axes.len()) })),
                )
                .when(!meta.var_axes.is_empty(), |d| {
                    let mut tbl = v_flex().w_full().border_1().border_color(p.divider).child(tbl_hdr("fvar — Variation Axes"));
                    for a in &meta.var_axes {
                        tbl = tbl.child(row(
                            "axis",
                            format!("{}: {:.0}–{:.0} (default {:.0}){}", a.tag, a.min, a.max, a.default, if a.hidden { " [hidden]" } else { "" }),
                        ));
                    }
                    d.child(tbl)
                });
            v_flex()
                .id("fv-info-body")
                .track_scroll(&state.scroll)
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .overflow_y_scroll()
                .p_4()
                .child(h_flex().w_full().gap_4().items_start().child(left_col).child(right_col))
                .into_any_element()
        }
        FontSubTab::Languages => {
            let scripts: [(&'static str, fn(char) -> bool); 10] = [
                ("Basic Latin (ASCII)", |c| ('\u{0020}'..='\u{007E}').contains(&c)),
                ("Latin Extended / Accents", |c| ('\u{00C0}'..='\u{024F}').contains(&c)),
                ("Cyrillic", |c| ('\u{0400}'..='\u{04FF}').contains(&c)),
                ("Greek", |c| ('\u{0370}'..='\u{03FF}').contains(&c)),
                ("Arabic", |c| ('\u{0600}'..='\u{06FF}').contains(&c)),
                ("Hebrew", |c| ('\u{0590}'..='\u{05FF}').contains(&c)),
                ("Hiragana / Katakana (JP)", |c| ('\u{3040}'..='\u{30FF}').contains(&c)),
                ("CJK Unified Ideographs", |c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
                ("Hangul Syllables (KR)", |c| ('\u{AC00}'..='\u{D7AF}').contains(&c)),
                ("Thai", |c| ('\u{0E00}'..='\u{0E7F}').contains(&c)),
            ];
            let mut lang_rows = v_flex().w_full().gap_1();
            for (name, pred) in scripts {
                let count = meta.chars.iter().copied().filter(|&c| pred(c)).count();
                let color = if count > 0 { rgb(0x3eb258) } else { p.text_tertiary.into() };
                lang_rows = lang_rows.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().flex_1().text_xs().text_color(p.text).child(name))
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(color).child(if count > 0 { format!("Supported ({count} glyphs)") } else { "Not present".into() })),
                );
            }
            let mut feat_wrap = h_flex().gap_1p5().flex_wrap();
            if meta.ot_features.is_empty() {
                feat_wrap = feat_wrap.child(div().text_xs().text_color(p.text_tertiary).child("No OpenType layout features detected."));
            } else {
                for ft in &meta.ot_features {
                    feat_wrap = feat_wrap.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .text_xs()
                            .font_family("Consolas")
                            .text_color(p.text)
                            .child(ft.clone()),
                    );
                }
            }
            v_flex()
                .id("fv-langs-body")
                .track_scroll(&state.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_4()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Script & Language Coverage"))
                .child(lang_rows)
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("OpenType Features ({})", meta.ot_features.len())))
                .child(feat_wrap)
                .into_any_element()
        }
        FontSubTab::Validation => {
            let checks: Vec<(&'static str, bool, String)> = vec![
                ("Family name present", !meta.family.is_empty(), if meta.family.is_empty() { "Missing nameID 1".into() } else { meta.family.to_string() }),
                ("PostScript name present", !meta.postscript_name.is_empty(), if meta.postscript_name.is_empty() { "Missing nameID 6".into() } else { meta.postscript_name.clone() }),
                ("Version string present", !meta.version.is_empty(), if meta.version.is_empty() { "Missing nameID 5".into() } else { meta.version.clone() }),
                ("Glyph count > 0", meta.glyph_count > 0, format!("{} glyphs", meta.glyph_count)),
                ("Valid unitsPerEm (16..=16384)", (16..=16384).contains(&meta.units_per_em), format!("{} UPM", meta.units_per_em)),
                ("Positive vertical metrics", meta.ascender > meta.descender, format!("asc {} / desc {}", meta.ascender, meta.descender)),
                ("Unicode cmap populated", !meta.chars.is_empty(), format!("{} mapped codepoints", meta.chars.len())),
                ("Copyright / License metadata", !meta.copyright.is_empty() || !meta.license.is_empty(), if !meta.copyright.is_empty() { "Present".into() } else { "Missing (optional warning)".into() }),
            ];
            let mut list = v_flex().w_full().gap_1();
            let mut warns = 0usize;
            for (lbl, ok, detail) in checks {
                if !ok { warns += 1; }
                list = list.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1p5()
                        .gap_3()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.))
                                .bg(if ok { rgba(0x3eb25822) } else { rgba(0xf9731622) })
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if ok { rgb(0x3eb258) } else { rgb(0xf97316) })
                                .child(if ok { "PASS" } else { "WARN" }),
                        )
                        .child(div().w(px(220.)).text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).child(lbl))
                        .child(div().flex_1().text_xs().text_color(p.text_secondary).child(detail)),
                );
            }
            v_flex()
                .id("fv-valid-body")
                .track_scroll(&state.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .gap_3()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Font Validation — {}", if warns == 0 { "All checks passed".into() } else { format!("{warns} warning(s)") })))
                .child(list)
                .into_any_element()
        }
    };

    v_flex().size_full().overflow_hidden().child(header).child(
        div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(body).child(
            gpui_kit::component::scroll::Scrollbar::vertical(&state.scroll)
                .id("fv-body-scroll")
                .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
        ),
    ).into_any_element()
}
