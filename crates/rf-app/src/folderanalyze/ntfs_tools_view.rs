//! Tier 1 NTFS Tools tab (`ToolKind::NtfsTools`):
//! - `Streams & Zone.ID`: Alternate Data Streams + Mark-of-the-Web inspection & Unblock (no admin needed)
//! - `USN Journal`: Recent NTFS Change Journal entries (read-only, admin usually required)
//! - `Volume Info`: NTFS Volume metadata via `FSCTL_GET_NTFS_VOLUME_DATA`

use std::path::PathBuf;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::ntfs_tools::NtfsToolsConfig;
use rf_core::format;
use rf_win::folderanalyze::ntfs_tools as win_ntfs;

use crate::theme::{self, Palette};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum NtfsTab {
    #[default]
    Streams,
    UsnJournal,
    VolumeInfo,
}

pub struct NtfsToolsState {
    pub target: PathBuf,
    pub active_tab: NtfsTab,
    pub streams: Vec<win_ntfs::StreamEntry>,
    pub streams_loaded: bool,
    pub usn_entries: Vec<win_ntfs::UsnEntry>,
    pub usn_error: Option<String>,
    pub usn_loaded: bool,
    pub volume_info: Option<win_ntfs::VolumeInfo>,
    pub volume_error: Option<String>,
    pub volume_loaded: bool,
    pub notice: Option<String>,
    config_dir: Option<PathBuf>,
}

impl NtfsToolsState {
    pub fn new(target: PathBuf, config_dir: Option<PathBuf>) -> Self {
        Self {
            target,
            active_tab: NtfsTab::Streams,
            streams: Vec::new(),
            streams_loaded: false,
            usn_entries: Vec::new(),
            usn_error: None,
            usn_loaded: false,
            volume_info: None,
            volume_error: None,
            volume_loaded: false,
            notice: None,
            config_dir,
        }
    }

    pub fn ensure_loaded(&mut self) {
        match self.active_tab {
            NtfsTab::Streams if !self.streams_loaded => self.reload_streams(),
            NtfsTab::UsnJournal if !self.usn_loaded => self.reload_usn(),
            NtfsTab::VolumeInfo if !self.volume_loaded => self.reload_volume(),
            _ => {}
        }
    }

    pub fn reload_streams(&mut self) {
        let cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        self.streams = win_ntfs::scan_streams(&self.target, &cfg);
        self.streams_loaded = true;
    }

    pub fn unblock_at(&mut self, idx: usize) {
        if let Some(s) = self.streams.get(idx) {
            let p = s.path.clone();
            match win_ntfs::remove_zone_identifier(&p) {
                Ok(_) => {
                    self.notice = Some(format!("Unblocked {}", p.display()));
                    self.reload_streams();
                }
                Err(e) => self.notice = Some(e),
            }
        }
    }

    pub fn reload_usn(&mut self) {
        let cfg = self.config_dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
        match win_ntfs::read_usn_journal(&self.target, cfg.usn_max_entries.max(50)) {
            Ok(v) => {
                self.usn_entries = v;
                self.usn_error = None;
            }
            Err(e) => {
                self.usn_entries.clear();
                self.usn_error = Some(e);
            }
        }
        self.usn_loaded = true;
    }

    pub fn reload_volume(&mut self) {
        match win_ntfs::query_volume_info(&self.target) {
            Ok(v) => {
                self.volume_info = Some(v);
                self.volume_error = None;
            }
            Err(e) => {
                self.volume_info = None;
                self.volume_error = Some(e);
            }
        }
        self.volume_loaded = true;
    }
}

pub fn render_ntfs_tools<V: 'static>(
    state: &NtfsToolsState,
    p: &Palette,
    cx: &mut Context<V>,
    on_tab: impl Fn(&mut V, NtfsTab, &mut Context<V>) + 'static + Clone,
    on_refresh: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_unblock: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let tab_btn = |id: usize, label: String, tab: NtfsTab, cx: &mut Context<V>| {
        let on = state.active_tab == tab;
        let cb = on_tab.clone();
        div()
            .id(("nt-tb", id))
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.divider })
            .bg(if on { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if on { p.text } else { p.text_secondary })
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .on_click(cx.listener(move |v, _, _, cx| cb(v, tab, cx)))
            .child(label)
    };

    let cb_ref = on_refresh.clone();
    let header = h_flex()
        .flex_shrink_0()
        .px_3()
        .py_1p5()
        .gap_1p5()
        .items_center()
        .border_b_1()
        .border_color(p.divider)
        .child(tab_btn(0, format!("Streams & Zone.ID ({})", state.streams.len()), NtfsTab::Streams, cx))
        .child(tab_btn(1, format!("USN Journal ({})", state.usn_entries.len()), NtfsTab::UsnJournal, cx))
        .child(tab_btn(2, "Volume Info".into(), NtfsTab::VolumeInfo, cx))
        .child(div().flex_1())
        .child(
            div()
                .id("nt-ref")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .text_xs()
                .text_color(p.text)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover))
                .on_click(cx.listener(move |v, _, _, cx| cb_ref(v, cx)))
                .child("Refresh"),
        );

    let body: AnyElement = match state.active_tab {
        NtfsTab::Streams => {
            let mut list = v_flex().id("nt-str").flex_1().min_h_0().overflow_y_scroll().p_3().gap_1p5();
            if state.streams.is_empty() {
                list = list.child(div().text_sm().text_color(p.text_tertiary).child("No alternate data streams found on this target."));
            } else {
                for (i, st) in state.streams.iter().enumerate() {
                    let is_zone = st.zone.is_some();
                    let cb_ub = on_unblock.clone();
                    list = list.child(
                        v_flex()
                            .id(("nt-se", i))
                            .p_2p5()
                            .gap_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().flex_1().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text).overflow_hidden().whitespace_nowrap().child(format!("{}{}", st.path.display(), st.stream_name)))
                                    .child(div().text_xs().text_color(p.text_tertiary).child(format::size(st.size)))
                                    .when(is_zone, |d| {
                                        d.child(
                                            div()
                                                .id(("nt-ub", i))
                                                .px_2()
                                                .py_0p5()
                                                .rounded(theme::RADIUS_SM)
                                                .bg(p.accent)
                                                .text_xs()
                                                .text_color(rgb(0x0b120e))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |v, _, _, cx| cb_ub(v, i, cx)))
                                                .child("Unblock"),
                                        )
                                    }),
                            )
                            .when_some(st.zone.as_ref(), |d, z| {
                                d.child(div().text_xs().text_color(p.text_secondary).child(format!("Zone: {}", z.zone_label())))
                                    .when_some(z.host_url.as_ref(), |d, u| d.child(div().text_xs().text_color(p.text_tertiary).child(format!("HostUrl: {u}"))))
                                    .when_some(z.referrer_url.as_ref(), |d, u| d.child(div().text_xs().text_color(p.text_tertiary).child(format!("ReferrerUrl: {u}"))))
                            }),
                    );
                }
            }
            list.into_any_element()
        }
        NtfsTab::UsnJournal => {
            if let Some(err) = &state.usn_error {
                div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
            } else {
                let mut list = v_flex().id("nt-usn").flex_1().min_h_0().overflow_y_scroll();
                if state.usn_entries.is_empty() {
                    list = list.child(div().p_6().text_sm().text_color(p.text_tertiary).child("No USN journal records returned."));
                } else {
                    for (i, e) in state.usn_entries.iter().enumerate() {
                        list = list.child(
                            h_flex()
                                .id(("nt-ue", i))
                                .px_3()
                                .py_1()
                                .gap_2()
                                .border_b_1()
                                .border_color(p.divider)
                                .child(div().w(px(110.)).text_xs().text_color(p.text_tertiary).child(format!("{}", e.usn)))
                                .child(div().w(px(220.)).text_xs().text_color(p.accent).overflow_hidden().whitespace_nowrap().child(e.reason.clone()))
                                .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(e.file_name.clone())),
                        );
                    }
                }
                list.into_any_element()
            }
        }
        NtfsTab::VolumeInfo => {
            if let Some(err) = &state.volume_error {
                div().flex_1().p_6().text_sm().text_color(p.text_secondary).child(err.clone()).into_any_element()
            } else if let Some(v) = &state.volume_info {
                let row = |k: &'static str, val: String| {
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(div().w(px(220.)).text_xs().text_color(p.text_secondary).child(k))
                        .child(div().text_xs().font_family("Consolas").text_color(p.text).child(val))
                };
                v_flex()
                    .p_4()
                    .child(
                        v_flex()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(row("Drive", v.drive.clone()))
                            .child(row("Volume Serial", v.serial.clone()))
                            .child(row("Bytes / Sector", format!("{}", v.bytes_per_sector)))
                            .child(row("Bytes / Cluster", format!("{}", v.bytes_per_cluster)))
                            .child(row("Bytes / File Record", format!("{}", v.bytes_per_file_record)))
                            .child(row("Total Sectors", format!("{}", v.total_sectors)))
                            .child(row("Total Clusters", format!("{}", v.total_clusters)))
                            .child(row("Free Clusters", format!("{}", v.free_clusters)))
                            .child(row("Reserved Clusters", format!("{}", v.total_reserved)))
                            .child(row("MFT Valid Data Length", format::size(v.mft_valid_data_length)))
                            .child(row("MFT Start LCN", format!("{}", v.mft_start_lcn)))
                            .child(row("MFT Mirror Start LCN", format!("{}", v.mft2_start_lcn))),
                    )
                    .into_any_element()
            } else {
                div().flex_1().p_6().text_sm().text_color(p.text_tertiary).child("Loading NTFS volume metadata…").into_any_element()
            }
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(header)
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
