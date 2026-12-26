//! Internal Image Viewer tab with Prev/Next folder navigation, Fit / 1:1 / Zoom-to-cursor,
//! smooth clamped click-drag panning, keyboard panning, Rotate/Flip/Crop/Save As, OCR,
//! and multi-frame animation playback (APNG, animated WebP, GIF, plus still/codec JXL & AVIF via `rf_win::look::decode`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::media_config::{ImageViewerConfig, filmstrip_window, is_image_file, natural_cmp};
use rf_core::format;

use crate::theme::{self, Palette};

/// Action emitted by Image Viewer toolbar buttons to `ToolTab`.
#[derive(Clone, Copy, Debug)]
pub enum ImageAction {
    RotateLeft,
    RotateRight,
    FlipH,
    FlipV,
    ResetEdits,
    SaveAs,
    RunOcr,
    ToggleMetadata,
    ShowShortcuts,
}

/// Pure helper: keep pan offset within sensible bounds so the image never disappears off-screen.
pub fn clamp_offset(offset: (f32, f32), zoom: f32, dims: (u32, u32), stage: (f32, f32)) -> (f32, f32) {
    let max_x = ((dims.0 as f32 * zoom - stage.0) * 0.5).max(0.0) + stage.0 * 0.25;
    let max_y = ((dims.1 as f32 * zoom - stage.1) * 0.5).max(0.0) + stage.1 * 0.25;
    (offset.0.clamp(-max_x, max_x), offset.1.clamp(-max_y, max_y))
}

/// Pure helper: compute new pan offset when zooming around a pointer offset from stage center.
pub fn zoom_to_cursor_offset(old_zoom: f32, new_zoom: f32, cur_offset: (f32, f32), cursor_from_center: (f32, f32)) -> (f32, f32) {
    if old_zoom <= 0.0 || !old_zoom.is_finite() || !new_zoom.is_finite() {
        return cur_offset;
    }
    let ratio = new_zoom / old_zoom;
    (
        cursor_from_center.0 - (cursor_from_center.0 - cur_offset.0) * ratio,
        cursor_from_center.1 - (cursor_from_center.1 - cur_offset.1) * ratio,
    )
}

pub struct ImageTabState {
    pub path: PathBuf,
    pub siblings: Vec<PathBuf>,
    pub cur_idx: usize,
    pub frames: Vec<Arc<RenderImage>>,
    pub delays: Vec<u32>,
    pub frame_idx: usize,
    pub last_tick: Instant,
    pub dims: Option<(u32, u32)>,
    pub file_size: u64,
    pub modified_text: String,
    pub zoom: Option<f32>, // None = fit
    pub offset: (f32, f32),
    pub drag: Option<((f32, f32), (f32, f32))>,
    /// Stage size hint updated from bounds during render for accurate pan clamping.
    pub stage_size: (f32, f32),
    /// Pending non-destructive transforms applied on display & Save As.
    pub rot_deg: u16, // 0, 90, 180, 270
    pub flip_h: bool,
    pub flip_v: bool,
    pub play_anim: bool,
    pub show_checkerboard: bool,
    pub show_status_bar: bool,
    pub show_gallery_strip: bool,
    pub show_metadata_panel: bool,
    pub meta_scroll: ScrollHandle,
    pub exif: Vec<(String, String)>,
    pub gallery_thumb_size: u32,
    pub gallery_radius: usize,
    pub max_decode_dim: u32,
    pub wheel_zoom: bool,
    pub loop_folder: bool,
    pub arrow_pans_when_zoomed: bool,
    pub show_nav_arrows: bool,
    pub keep_zoom_across_images: bool,
    pub pan_step_px: u32,
    pub middle_click_resets: bool,
    pub ocr_lang: String,
    pub allow_external_anim_decode: bool,
    pub anim_default_delay_ms: u32,
    pub status_note: Option<String>,
    pub loaded: bool,
    pub error: Option<String>,
}

impl ImageTabState {
    pub fn new(path: PathBuf, config_dir: Option<&Path>) -> Self {
        let cfg = config_dir.map(ImageViewerConfig::load).unwrap_or_default();
        let mut siblings = Vec::new();
        if let Some(parent) = path.parent() {
            if let Ok(rd) = std::fs::read_dir(parent) {
                for ent in rd.flatten() {
                    let p = ent.path();
                    if p.is_file() && is_image_file(&p) {
                        siblings.push(p);
                    }
                }
            }
        }
        siblings.sort_by(|a, b| {
            let na = a.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
            let nb = b.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
            natural_cmp(&na, &nb)
        });
        let cur_idx = siblings.iter().position(|p| p == &path).unwrap_or(0);
        Self {
            path,
            siblings,
            cur_idx,
            frames: Vec::new(),
            delays: Vec::new(),
            frame_idx: 0,
            last_tick: Instant::now(),
            dims: None,
            file_size: 0,
            modified_text: String::new(),
            zoom: (!cfg.default_fit).then_some(1.0),
            offset: (0.0, 0.0),
            drag: None,
            stage_size: (1200.0, 800.0),
            rot_deg: 0,
            flip_h: false,
            flip_v: false,
            play_anim: cfg.play_animations,
            show_checkerboard: cfg.show_checkerboard,
            show_status_bar: cfg.show_status_bar,
            show_gallery_strip: cfg.show_gallery_strip,
            show_metadata_panel: cfg.show_metadata_panel,
            meta_scroll: ScrollHandle::new(),
            exif: Vec::new(),
            gallery_thumb_size: cfg.gallery_thumb_size.clamp(40, 88),
            gallery_radius: cfg.gallery_radius.clamp(3, 40),
            max_decode_dim: cfg.max_decode_dim.clamp(1024, 16_384),
            wheel_zoom: cfg.wheel_zoom,
            loop_folder: cfg.loop_folder,
            arrow_pans_when_zoomed: cfg.arrow_pans_when_zoomed,
            show_nav_arrows: cfg.show_nav_arrows,
            keep_zoom_across_images: cfg.keep_zoom_across_images,
            pan_step_px: cfg.pan_step_px.clamp(20, 300),
            middle_click_resets: cfg.middle_click_resets,
            ocr_lang: if cfg.ocr_lang.trim().is_empty() { "eng".into() } else { cfg.ocr_lang },
            allow_external_anim_decode: cfg.allow_external_anim_decode,
            anim_default_delay_ms: cfg.anim_default_delay_ms.clamp(16, 1000),
            status_note: None,
            loaded: false,
            error: None,
        }
    }

    pub fn has_edits(&self) -> bool {
        self.rot_deg != 0 || self.flip_h || self.flip_v
    }

    pub fn reset_edits(&mut self) {
        self.rot_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.loaded = false;
        self.status_note = Some("Edits reset.".into());
    }

    pub fn rotate_by(&mut self, delta: i32) {
        let next = (self.rot_deg as i32 + delta).rem_euclid(360) as u16;
        self.rot_deg = next;
        self.loaded = false;
        self.status_note = Some(format!("Rotated {next}° (Save As to write copy)"));
    }

    pub fn toggle_flip_h(&mut self) {
        self.flip_h = !self.flip_h;
        self.loaded = false;
        self.status_note = Some("Flipped horizontally (Save As to write copy)".into());
    }

    pub fn toggle_flip_v(&mut self) {
        self.flip_v = !self.flip_v;
        self.loaded = false;
        self.status_note = Some("Flipped vertically (Save As to write copy)".into());
    }

    pub fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(meta) = std::fs::metadata(&self.path) {
            self.file_size = meta.len();
            self.modified_text = meta
                .modified()
                .ok()
                .map(|st| {
                    let dt: chrono::DateTime<chrono::Local> = st.into();
                    dt.format("%Y-%m-%d %H:%M").to_string()
                })
                .unwrap_or_default();
        } else {
            self.file_size = 0;
            self.modified_text.clear();
        }
        // Animated/transparent AVIF fallback via tools\ffmpeg.exe (or PATH) when enabled.
        let is_avif = self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("avif"));
        if is_avif && self.allow_external_anim_decode {
            if let Some((ff_frames, ff_w, ff_h)) = decode_avif_with_ffmpeg(&self.path, self.max_decode_dim) {
                self.frames.clear();
                self.delays.clear();
                let mut out_w = ff_w;
                let mut out_h = ff_h;
                for mut buf in ff_frames {
                    if self.has_edits() {
                        let mut dyn_img = image::DynamicImage::ImageRgba8(buf);
                        match self.rot_deg {
                            90 => dyn_img = dyn_img.rotate90(),
                            180 => dyn_img = dyn_img.rotate180(),
                            270 => dyn_img = dyn_img.rotate270(),
                            _ => {}
                        }
                        if self.flip_h { dyn_img = dyn_img.fliph(); }
                        if self.flip_v { dyn_img = dyn_img.flipv(); }
                        buf = dyn_img.to_rgba8();
                        out_w = buf.width();
                        out_h = buf.height();
                    }
                    // RenderImage expects BGRA byte order.
                    for px in buf.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                    self.frames.push(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])));
                    self.delays.push(self.anim_default_delay_ms.max(16));
                }
                self.dims = Some((out_w, out_h));
                self.frame_idx = 0;
                self.last_tick = Instant::now();
                self.error = None;
                self.status_note = Some(format!("AVIF decoded via ffmpeg ({} frame(s))", self.frames.len()));
                return;
            }
        }
        if is_avif && !self.allow_external_anim_decode {
            self.status_note = Some("AVIF via Windows WIC (enable ffmpeg fallback in Settings for alpha/animation)".into());
        }
        match rf_win::look::decode::decode_full(&self.path, self.max_decode_dim) {
            Ok(dec) => {
                self.dims = Some((dec.width, dec.height));
                self.exif = dec.exif;
                self.frames.clear();
                self.delays.clear();
                let mut out_w = dec.width;
                let mut out_h = dec.height;
                for (bgra, delay_ms) in dec.frames {
                    if let Some(buf) = image::RgbaImage::from_raw(bgra.width, bgra.height, bgra.data) {
                        let transformed = if self.has_edits() {
                            let mut dyn_img = image::DynamicImage::ImageRgba8(buf);
                            match self.rot_deg {
                                90 => dyn_img = dyn_img.rotate90(),
                                180 => dyn_img = dyn_img.rotate180(),
                                270 => dyn_img = dyn_img.rotate270(),
                                _ => {}
                            }
                            if self.flip_h {
                                dyn_img = dyn_img.fliph();
                            }
                            if self.flip_v {
                                dyn_img = dyn_img.flipv();
                            }
                            let rgba = dyn_img.to_rgba8();
                            out_w = rgba.width();
                            out_h = rgba.height();
                            rgba
                        } else {
                            buf
                        };
                        self.frames.push(Arc::new(RenderImage::new(vec![image::Frame::new(transformed)])));
                        self.delays.push(delay_ms.max(16));
                    }
                }
                self.dims = Some((out_w, out_h));
                self.frame_idx = 0;
                self.last_tick = Instant::now();
                if self.frames.is_empty() {
                    self.error = Some("No frames decoded for this image.".into());
                } else {
                    self.error = None;
                }
            }
            Err(e) => {
                self.frames.clear();
                self.delays.clear();
                self.error = Some(format!("Failed to decode image: {e}"));
            }
        }
    }

    pub fn step_sibling(&mut self, delta: isize) {
        if self.siblings.is_empty() {
            return;
        }
        let len = self.siblings.len() as isize;
        let next = if self.loop_folder {
            (self.cur_idx as isize + delta).rem_euclid(len) as usize
        } else {
            (self.cur_idx as isize + delta).clamp(0, len - 1) as usize
        };
        if next != self.cur_idx {
            self.cur_idx = next;
            self.path = self.siblings[next].clone();
            self.offset = (0.0, 0.0);
            self.drag = None;
            self.rot_deg = 0;
            self.flip_h = false;
            self.flip_v = false;
            if !self.keep_zoom_across_images {
                self.zoom = None;
            }
            self.status_note = None;
            self.loaded = false;
        }
    }

    pub fn set_index(&mut self, idx: usize) {
        if self.siblings.is_empty() {
            return;
        }
        let next = idx.min(self.siblings.len() - 1);
        if next != self.cur_idx {
            self.cur_idx = next;
            self.path = self.siblings[next].clone();
            self.offset = (0.0, 0.0);
            self.drag = None;
            self.rot_deg = 0;
            self.flip_h = false;
            self.flip_v = false;
            if !self.keep_zoom_across_images {
                self.zoom = None;
            }
            self.status_note = None;
            self.loaded = false;
        }
    }

    pub fn set_zoom(&mut self, z: Option<f32>) {
        let clamped = z.map(|v| v.clamp(0.1, 8.0));
        self.zoom = clamped;
        if let (Some(zf), Some(dims)) = (clamped, self.dims) {
            self.offset = clamp_offset(self.offset, zf, dims, self.stage_size);
        } else {
            self.offset = (0.0, 0.0);
            self.drag = None;
        }
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if let (Some(zf), Some(dims)) = (self.zoom, self.dims) {
            self.offset = clamp_offset((self.offset.0 + dx, self.offset.1 + dy), zf, dims, self.stage_size);
        }
    }

    pub fn step_frame(&mut self, delta: isize) {
        if self.frames.len() <= 1 {
            return;
        }
        self.play_anim = false;
        let len = self.frames.len() as isize;
        self.frame_idx = (self.frame_idx as isize + delta).rem_euclid(len) as usize;
    }

    /// Advances animation frame if elapsed; returns wait duration when a redraw is needed.
    pub fn tick_animation(&mut self) -> Option<Duration> {
        if !self.play_anim || self.frames.len() <= 1 {
            return None;
        }
        let delay_ms = *self.delays.get(self.frame_idx).unwrap_or(&100);
        let wait = Duration::from_millis(delay_ms as u64);
        let elapsed = self.last_tick.elapsed();
        if elapsed >= wait {
            self.frame_idx = (self.frame_idx + 1) % self.frames.len();
            self.last_tick = Instant::now();
            Some(Duration::from_millis(*self.delays.get(self.frame_idx).unwrap_or(&100) as u64))
        } else {
            Some(wait - elapsed)
        }
    }
}

pub fn render_image_tab<V: 'static>(
    state: &ImageTabState,
    p: &Palette,
    cx: &mut Context<V>,
    on_step: impl Fn(&mut V, isize, &mut Context<V>) + 'static + Clone,
    on_zoom: impl Fn(&mut V, Option<f32>, &mut Context<V>) + 'static + Clone,
    on_toggle_play: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_drag: impl Fn(&mut V, Option<((f32, f32), (f32, f32))>, Option<(f32, f32)>, &mut Context<V>) + 'static + Clone,
    on_set_idx: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_toggle_gallery: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_toggle_checker: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_action: impl Fn(&mut V, ImageAction, &mut Window, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let can_prev = state.loop_folder && state.siblings.len() > 1 || state.cur_idx > 0;
    let can_next = state.loop_folder && state.siblings.len() > 1 || (!state.siblings.is_empty() && state.cur_idx + 1 < state.siblings.len());
    let is_anim = state.frames.len() > 1;
    let cb_prev = on_step.clone();
    let cb_next = on_step.clone();
    let cb_fit = on_zoom.clone();
    let cb_one = on_zoom.clone();
    let cb_zi = on_zoom.clone();
    let cb_zo = on_zoom.clone();
    let cb_play = on_toggle_play.clone();
    let next_in = (state.zoom.unwrap_or(1.0) * 1.25).min(8.0);
    let next_out = (state.zoom.unwrap_or(1.0) / 1.25).max(0.1);
    let zoom_badge = match state.zoom {
        None => "Fit".to_string(),
        Some(z) => format!("{:.0}%", z * 100.0),
    };

    let btn = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if active { p.accent } else { p.divider })
            .bg(if active { p.selection } else { p.pressed })
            .text_xs()
            .text_color(p.text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(label)
    };

    let name = state.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext_upper = state
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase())
        .unwrap_or_else(|| "IMG".into());
    let copy_path_tb = state.path.to_string_lossy().into_owned();
    let del_path = state.path.clone();
    let cb_gal = on_toggle_gallery.clone();
    let cb_chk = on_toggle_checker.clone();
    let cb_del_next = on_step.clone();

    let act_btn = |id: &'static str, label: &'static str, active: bool, act: ImageAction| {
        let cb = on_action.clone();
        btn(id, label, active).on_click(cx.listener(move |v, _, window, cx| cb(v, act, window, cx)))
    };

    let toolbar = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1()
        .items_center()
        .flex_wrap()
        .border_b_1()
        .border_color(p.divider)
        .child(
            btn("iv-prev", "< Prev", false)
                .when(!can_prev, |d| d.text_color(p.text_tertiary))
                .when(can_prev, |d| d.on_click(cx.listener(move |v, _, _, cx| cb_prev(v, -1, cx)))),
        )
        .child(
            btn("iv-next", "Next >", false)
                .when(!can_next, |d| d.text_color(p.text_tertiary))
                .when(can_next, |d| d.on_click(cx.listener(move |v, _, _, cx| cb_next(v, 1, cx)))),
        )
        .child(div().w(px(1.)).h(px(16.)).bg(p.divider).mx_0p5())
        .child(btn("iv-zo", "-", false).on_click(cx.listener(move |v, _, _, cx| cb_zo(v, Some(next_out), cx))))
        .child(btn("iv-fit", "Fit", state.zoom.is_none()).on_click(cx.listener(move |v, _, _, cx| cb_fit(v, None, cx))))
        .child(btn("iv-one", "1:1", state.zoom == Some(1.0)).on_click(cx.listener(move |v, _, _, cx| cb_one(v, Some(1.0), cx))))
        .child(btn("iv-zi", "+", false).on_click(cx.listener(move |v, _, _, cx| cb_zi(v, Some(next_in), cx))))
        .child(div().px_1p5().text_xs().text_color(p.text_secondary).child(zoom_badge))
        .child(div().w(px(1.)).h(px(16.)).bg(p.divider).mx_0p5())
        .child(act_btn("iv-rotl", "↺", false, ImageAction::RotateLeft))
        .child(act_btn("iv-rotr", "↻", false, ImageAction::RotateRight))
        .child(act_btn("iv-fh", "⇆", state.flip_h, ImageAction::FlipH))
        .child(act_btn("iv-fv", "⇅", state.flip_v, ImageAction::FlipV))
        .when(state.has_edits(), |d| {
            d.child(act_btn("iv-rst", "Reset", false, ImageAction::ResetEdits))
                .child(act_btn("iv-save", "Save As", false, ImageAction::SaveAs))
        })
        .child(div().w(px(1.)).h(px(16.)).bg(p.divider).mx_0p5())
        .child(btn("iv-chk", "Checker", state.show_checkerboard).on_click(cx.listener(move |v, _, _, cx| cb_chk(v, cx))))
        .child(btn("iv-gal", "Gallery", state.show_gallery_strip).on_click(cx.listener(move |v, _, _, cx| cb_gal(v, cx))))
        .child(act_btn("iv-info", "Info", state.show_metadata_panel, ImageAction::ToggleMetadata))
        .child(act_btn("iv-ocr", "OCR", false, ImageAction::RunOcr))
        .when(is_anim, |d| {
            d.child(
                btn("iv-play", if state.play_anim { "Pause" } else { "Play" }, state.play_anim)
                    .on_click(cx.listener(move |v, _, _, cx| cb_play(v, cx))),
            )
            .child(div().text_xs().text_color(p.text_tertiary).child(format!("Frame {}/{}", state.frame_idx + 1, state.frames.len())))
        })
        .child(div().flex_1())
        .child(act_btn("iv-help", "?", false, ImageAction::ShowShortcuts))
        .child(btn("iv-cp", "Copy Path", false).on_click(cx.listener(move |_, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy_path_tb.clone()));
        })))
        .child(btn("iv-del", "Delete", false).on_click(cx.listener(move |v, _, _, cx| {
            crate::status_center::delete(cx, vec![del_path.clone()], false);
            cb_del_next(v, 1, cx);
        })));

    let stage: AnyElement = if let Some(frame) = state.frames.get(state.frame_idx).cloned() {
        let (ox, oy) = state.offset;
        let cur_zoom = state.zoom;
        let cur_offset = state.offset;
        let drag_state = state.drag;
        let cb_wheel_z = on_zoom.clone();
        let cb_wheel_step = on_step.clone();
        let wheel_zoom = state.wheel_zoom;
        let mid_reset = state.middle_click_resets;
        let cb_dbl_z = on_zoom.clone();
        let cb_mid_z = on_zoom.clone();
        let cb_scroll_pan = on_drag.clone();
        let cb_down = on_drag.clone();
        let cb_up = on_drag.clone();
        let cb_move = on_drag.clone();
        let cb_back = on_step.clone();
        let cb_fwd = on_step.clone();
        let cb_edge_prev = on_step.clone();
        let cb_edge_next = on_step.clone();
        let show_arrows = state.show_nav_arrows;
        let cur_dims = state.dims;
        let cur_stage = state.stage_size;

        let el = match (state.zoom, state.dims) {
            (None, _) => img(frame).max_w_full().max_h_full().object_fit(ObjectFit::Contain),
            (Some(z), Some((w, h))) => img(frame).w(px(w as f32 * z)).h(px(h as f32 * z)).flex_shrink_0(),
            (Some(_), None) => img(frame),
        };
        let checker_dark = p.dark;
        let show_chk = state.show_checkerboard;
        div()
            .id("iv-stage")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .p_3()
            .when(show_chk, |d| {
                d.child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds, _, window, _| {
                            let sq = 16.0_f32;
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let bw = f32::from(bounds.size.width);
                            let bh = f32::from(bounds.size.height);
                            let c1: Hsla = if checker_dark { hsla(0.0, 0.0, 0.16, 1.0) } else { hsla(0.0, 0.0, 0.90, 1.0) };
                            let c2: Hsla = if checker_dark { hsla(0.0, 0.0, 0.22, 1.0) } else { hsla(0.0, 0.0, 0.98, 1.0) };
                            let cols = (bw / sq).ceil() as usize;
                            let rows = (bh / sq).ceil() as usize;
                            for r in 0..rows.min(120) {
                                for c in 0..cols.min(200) {
                                    let col = if (r + c) % 2 == 0 { c1 } else { c2 };
                                    window.paint_quad(fill(
                                        Bounds {
                                            origin: point(px(ox + c as f32 * sq), px(oy + r as f32 * sq)),
                                            size: size(px(sq), px(sq)),
                                        },
                                        col,
                                    ));
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .when(drag_state.is_some(), |d| d.cursor_grabbing())
            .when(drag_state.is_none(), |d| d.cursor_grab())
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 100.0,
                    ScrollDelta::Lines(l) => l.y / 3.0,
                };
                if dy == 0.0 {
                    return;
                }
                if ev.modifiers.shift {
                    let pan_dx = dy * 60.0;
                    cb_scroll_pan(v, None, Some((cur_offset.0 + pan_dx, cur_offset.1)), cx);
                    cx.stop_propagation();
                    return;
                }
                if wheel_zoom || ev.modifiers.control {
                    let base = cur_zoom.unwrap_or(1.0);
                    let factor = 1.15_f32.powf(dy.clamp(-3.0, 3.0));
                    let next = (base * factor).clamp(0.1, 8.0);
                    cb_wheel_z(v, Some(next), cx);
                } else {
                    cb_wheel_step(v, if dy < 0.0 { 1 } else { -1 }, cx);
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                cb_back(v, -1, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                cb_fwd(v, 1, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                if mid_reset {
                    cb_mid_z(v, None, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, ev: &MouseDownEvent, _, cx| {
                if ev.click_count == 2 {
                    let next = if cur_zoom.is_none() { Some(1.0) } else { None };
                    cb_dbl_z(v, next, cx);
                    return;
                }
                cb_down(v, Some(((f32::from(ev.position.x), f32::from(ev.position.y)), cur_offset)), None, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, _: &MouseUpEvent, _, cx| {
                if drag_state.is_some() {
                    cb_up(v, None, None, cx);
                }
            }))
            .on_mouse_move(cx.listener(move |v, ev: &MouseMoveEvent, _, cx| {
                if let Some((start, from)) = drag_state {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        cb_move(v, None, None, cx);
                        return;
                    }
                    let raw = (
                        from.0 + f32::from(ev.position.x) - start.0,
                        from.1 + f32::from(ev.position.y) - start.1,
                    );
                    let next = match (cur_zoom, cur_dims) {
                        (Some(z), Some(d)) => clamp_offset(raw, z, d, cur_stage),
                        _ => raw,
                    };
                    cb_move(v, Some((start, from)), Some(next), cx);
                }
            }))
            .child(div().relative().left(px(ox)).top(px(oy)).child(el))
            .when(show_arrows && can_prev, |d| {
                d.child(
                    div()
                        .id("iv-edge-prev")
                        .absolute()
                        .left_2()
                        .top(relative(0.5))
                        .mt(px(-22.))
                        .w(px(34.))
                        .h(px(44.))
                        .rounded(theme::RADIUS_SM)
                        .bg(rgba(0x00000044))
                        .hover(|s| s.bg(rgba(0x00000088)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xl()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            cb_edge_prev(v, -1, cx);
                        }))
                        .child("‹"),
                )
            })
            .when(show_arrows && can_next, |d| {
                d.child(
                    div()
                        .id("iv-edge-next")
                        .absolute()
                        .right_2()
                        .top(relative(0.5))
                        .mt(px(-22.))
                        .w(px(34.))
                        .h(px(44.))
                        .rounded(theme::RADIUS_SM)
                        .bg(rgba(0x00000044))
                        .hover(|s| s.bg(rgba(0x00000088)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xl()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            cb_edge_next(v, 1, cx);
                        }))
                        .child("›"),
                )
            })
            .into_any_element()
    } else {
        div()
            .flex_1()
            .p_6()
            .text_sm()
            .text_color(p.text_secondary)
            .child(state.error.clone().unwrap_or_else(|| "Loading image…".into()))
            .into_any_element()
    };

    // Bottom scrollable thumbnail gallery filmstrip (ImageGlass style)
    let gallery_strip = state.show_gallery_strip.then(|| {
        let th = state.gallery_thumb_size as f32;
        let win = filmstrip_window(state.cur_idx, state.siblings.len(), state.gallery_radius);
        let cb_gal_step = on_step.clone();
        let mut strip = h_flex()
            .id("iv-gallery")
            .flex_shrink_0()
            .w_full()
            .px_2()
            .py_1p5()
            .gap_1p5()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .border_t_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .on_scroll(cx.listener(move |v, ev: &ScrollEvent, _, cx| {
                // Wheel on the filmstrip steps exactly 1 file: scroll-up / right -> +1, scroll-down / left -> -1.
                let (dx, dy) = match ev.delta {
                    ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
                    ScrollDelta::Lines(l) => (l.x, l.y),
                };
                let delta = if dy.abs() >= 0.01 {
                    if dy > 0.0 { 1 } else { -1 }
                } else if dx.abs() >= 0.01 {
                    if dx < 0.0 { 1 } else { -1 }
                } else {
                    return;
                };
                cb_gal_step(v, delta, cx);
                cx.stop_propagation();
            }));
        for idx in win {
            let pth = state.siblings[idx].clone();
            let active = idx == state.cur_idx;
            let short = pth.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let cb_idx = on_set_idx.clone();
            strip = strip.child(
                v_flex()
                    .id(("iv-th", idx))
                    .w(px(th + 14.0))
                    .flex_shrink_0()
                    .p_1()
                    .gap_0p5()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if active { p.accent } else { p.divider })
                    .bg(if active { p.selection } else { p.card_bg })
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .on_click(cx.listener(move |v, _, _, cx| cb_idx(v, idx, cx)))
                    .child(if active {
                        if let Some(fr) = state.frames.first() {
                            img(fr.clone()).w(px(th)).h(px(th * 0.78)).object_fit(ObjectFit::Contain).rounded(px(2.))
                        } else {
                            img(pth).w(px(th)).h(px(th * 0.78)).object_fit(ObjectFit::Cover).rounded(px(2.))
                        }
                    } else {
                        img(pth).w(px(th)).h(px(th * 0.78)).object_fit(ObjectFit::Cover).rounded(px(2.))
                    })
                    .child(div().w_full().text_xs().text_center().text_color(if active { p.text } else { p.text_tertiary }).overflow_hidden().text_ellipsis().whitespace_nowrap().child(short)),
            );
        }
        strip
    });

    // Rich ImageGlass-style metadata status bar pinned to the bottom
    let status_bar = state.show_status_bar.then(|| {
        let zoom_txt = match state.zoom {
            None => "Fit".to_string(),
            Some(z) => format!("{:.0}%", z * 100.0),
        };
        let dims_txt = match state.dims {
            Some((w, h)) => format!("{w}×{h}"),
            None => "—".to_string(),
        };
        let pos_txt = if state.siblings.is_empty() {
            "—".to_string()
        } else {
            format!("{}/{} file(s)", state.cur_idx + 1, state.siblings.len())
        };
        let fmt_txt = if is_anim {
            format!("{ext_upper} (Animated)")
        } else {
            ext_upper.clone()
        };
        let copy_path_sb = state.path.to_string_lossy().into_owned();
        h_flex()
            .id("iv-status-bar")
            .flex_shrink_0()
            .w_full()
            .px_3()
            .py_1()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .bg(p.window_bg)
            .text_xs()
            .text_color(p.text_secondary)
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_path_sb.clone()));
            }))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(
                if let Some(note) = &state.status_note {
                    format!("{name}  ·  {note}")
                } else {
                    name.clone()
                },
            ))
            .child(div().text_color(p.text_tertiary).child("|"))
            .child(pos_txt)
            .child(div().text_color(p.text_tertiary).child("|"))
            .child(zoom_txt)
            .child(div().text_color(p.text_tertiary).child("|"))
            .child(dims_txt)
            .child(div().text_color(p.text_tertiary).child("|"))
            .child(format::size(state.file_size))
            .child(div().text_color(p.text_tertiary).child("|"))
            .child(fmt_txt)
            .when(!state.modified_text.is_empty(), |d| {
                d.child(div().text_color(p.text_tertiary).child("|")).child(state.modified_text.clone())
            })
    });

    let meta_panel = state.show_metadata_panel.then(|| {
        let mut rows = v_flex()
            .id("iv-meta-scroll")
            .track_scroll(&state.meta_scroll)
            .size_full()
            .p_2p5()
            .gap_1()
            .overflow_hidden()
            .overflow_y_scroll()
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Image Metadata"))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("File: {name}")))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Size: {}", format::size(state.file_size))))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Format: {ext_upper}{}", if is_anim { format!(" ({} frames)", state.frames.len()) } else { String::new() })))
            .when_some(state.dims, |d, (w, h)| {
                let mp = (w as f64 * h as f64) / 1_000_000.0;
                d.child(div().text_xs().text_color(p.text_secondary).child(format!("Dimensions: {w}×{h} ({mp:.2} MP)")))
            })
            .when(!state.modified_text.is_empty(), |d| d.child(div().text_xs().text_color(p.text_secondary).child(format!("Modified: {}", state.modified_text))));
        if !state.exif.is_empty() {
            rows = rows.child(div().pt_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("EXIF / Tags ({})", state.exif.len())));
            for (i, (k, v)) in state.exif.iter().enumerate() {
                let v_cp = v.clone();
                rows = rows.child(
                    h_flex()
                        .id(("iv-ex", i))
                        .gap_1p5()
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(v_cp.clone()));
                        }))
                        .child(div().w(px(100.)).flex_shrink_0().text_color(p.text_tertiary).overflow_hidden().text_ellipsis().whitespace_nowrap().child(k.clone()))
                        .child(div().flex_1().min_w_0().text_color(p.text).overflow_hidden().text_ellipsis().whitespace_nowrap().child(v.clone())),
                );
            }
        }
        v_flex()
            .w(px(280.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(p.divider)
            .bg(p.window_bg)
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(rows)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&state.meta_scroll)
                            .id("iv-meta-scrollbar")
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always),
                    ),
            )
    });

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(toolbar)
        .child(h_flex().flex_1().min_h_0().w_full().overflow_hidden().child(stage).when_some(meta_panel, |d, mp| d.child(mp)))
        .when_some(gallery_strip, |d, gs| d.child(gs))
        .when_some(status_bar, |d, sb| d.child(sb))
        .into_any_element()
}

fn find_ffmpeg_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local = dir.join("tools").join("ffmpeg.exe");
            if local.is_file() {
                return Some(local);
            }
        }
    }
    Some(PathBuf::from("ffmpeg"))
}

/// Decode animated and/or transparent AVIF frames via `ffmpeg` (preserving RGBA alpha).
fn decode_avif_with_ffmpeg(path: &Path, max_dim: u32) -> Option<(Vec<image::RgbaImage>, u32, u32)> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ffmpeg = find_ffmpeg_exe()?;
    let tmp = std::env::temp_dir().join(format!(
        "rf_avif_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp).ok()?;
    let pattern = tmp.join("f_%04d.png");
    let scale = format!("scale='min({max_dim},iw)':'min({max_dim},ih)':force_original_aspect_ratio=decrease");
    let status = std::process::Command::new(&ffmpeg)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-y", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vf", &scale, "-pix_fmt", "rgba", "-frames:v", "120"])
        .arg(&pattern)
        .status();
    let ok = status.map(|s| s.success()).unwrap_or(false);
    let mut frames = Vec::new();
    let (mut w, mut h) = (0u32, 0u32);
    if ok {
        if let Ok(rd) = std::fs::read_dir(&tmp) {
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
            files.sort();
            for fp in files {
                if let Ok(im) = image::open(&fp) {
                    let rgba = im.to_rgba8();
                    if w == 0 {
                        w = rgba.width();
                        h = rgba.height();
                    }
                    frames.push(rgba);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if frames.is_empty() { None } else { Some((frames, w, h)) }
}

#[cfg(test)]
mod tests {
    use super::{clamp_offset, zoom_to_cursor_offset};

    #[test]
    fn clamp_offset_keeps_image_visible() {
        let clamped = clamp_offset((5000.0, -5000.0), 2.0, (1000, 800), (800.0, 600.0));
        assert!(clamped.0 < 5000.0 && clamped.0 > 0.0);
        assert!(clamped.1 > -5000.0 && clamped.1 < 0.0);
    }

    #[test]
    fn zoom_to_cursor_preserves_anchor_at_center() {
        let next = zoom_to_cursor_offset(1.0, 2.0, (0.0, 0.0), (0.0, 0.0));
        assert_eq!(next, (0.0, 0.0));
        let shifted = zoom_to_cursor_offset(1.0, 2.0, (0.0, 0.0), (100.0, 50.0));
        assert_eq!(shifted, (-100.0, -50.0));
    }
}
