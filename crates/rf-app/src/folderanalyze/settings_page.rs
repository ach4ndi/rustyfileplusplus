//! Dedicated Settings pages for Disk Usage, Folder Analyze, Duplicate Search,
//! Empty Folders, and Compare & Drive Health. All configs live in `<exe_dir>\config\`.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

fn cfg_dir_text() -> String {
    crate::settings::app_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "<exe_dir>\\config".to_string())
}

fn info_card(p: &Palette, title: &'static str, body: String) -> AnyElement {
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
}

pub fn disk_usage_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg = cfg_dir_text();
    let mut out = vec![
        info_card(
            p,
            "Disk Usage View (Toolbar: Report)",
            "Displays folder sizes across Details, Bar Graph, Pie Graph (Sunburst & Pie), Folder Map, Report, and Save Space tabs.".into(),
        ),
        info_card(
            p,
            "Portable Storage & Safety Rules",
            format!("Config directory:\n{cfg}\n\nSafety classification rules are loaded from rules.json (Fresher-inspired Safe / Low / Medium / High danger zones) and limits from disk_usage.json."),
        ),
    ];
    out.extend(disk_usage_options_cards(p, false));
    out
}

pub fn folder_analyze_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let mut out = vec![
        info_card(
            p,
            "File Reporter (18 Reports + Quick Links)",
            "Includes Largest, Oldest, Newest, File Types, Type Groups, Sizes, Names, Depths, Similar Folders, App Leftovers, Temporary Files, Owner Files, Hidden Files, Empty Files & Folders, Image, Document, Text, and Archive Files, plus new-tab links to Duplicate Files and Permission List. Supports CSV, XLSX, HTML, and PDF exports.".into(),
        ),
    ];
    out.extend(disk_usage_options_cards(p, true));
    out
}

pub fn duplicate_search_page(p: &Palette, cx: &App) -> Vec<AnyElement> {
    let min_mb = cx.global::<crate::settings::Settings>().duplicates_min_mb;
    let cfg_dir = crate::settings::app_dir();
    let opts = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::dupes_config::DuplicateOptions::load)
        .unwrap_or_default();

    let sizes = [0u32, 1, 5, 10, 50, 100];
    let mut size_row = h_flex().gap_1p5().flex_wrap();
    for mb in sizes {
        let on = min_mb == mb;
        let label = if mb == 0 { "All files".to_string() } else { format!("{mb} MB") };
        size_row = size_row.child(
            div()
                .id(("dup-min-mb", mb as usize))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    cx.update_global::<crate::settings::Settings, _>(|s, _| s.duplicates_min_mb = mb);
                    let st = cx.global::<crate::settings::Settings>().clone();
                    st.save();
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(label),
        );
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::dupes_config::DuplicateOptions)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = &dir {
                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                    f(&mut o);
                    o.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let mut algo_row = h_flex().gap_1p5().flex_wrap();
    for (i, algo) in rf_core::folderanalyze::dupes_config::HashAlgo::ALL.into_iter().enumerate() {
        let on = opts.hash_algo == algo;
        let dir = cfg_dir.clone();
        algo_row = algo_row.child(
            div()
                .id(("dup-algo", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(d) = &dir {
                        let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                        o.hash_algo = algo;
                        o.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(algo.label()),
        );
    }

    vec![
        info_card(
            p,
            "Standalone Duplicate Search (Toolbar: Duplicates)",
            format!("Config file: {}\\duplicates.json · All toggles below save immediately.", cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Minimum File Size"))
            .child(size_row)
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("General Comparison Options"))
            .child(toggle("dg-name", "Compare file names", opts.compare_names, |o| o.compare_names = !o.compare_names))
            .child(toggle("dg-ws", "Ignore whitespace and special characters in names", opts.ignore_whitespace_special, |o| o.ignore_whitespace_special = !o.ignore_whitespace_special))
            .child(toggle("dg-num", "Ignore numeric characters (digits) in names", opts.ignore_digits, |o| o.ignore_digits = !o.ignore_digits))
            .child(toggle("dg-ext", "Compare file extensions", opts.compare_extensions, |o| o.compare_extensions = !o.compare_extensions))
            .child(toggle("dg-size", "Compare file sizes", opts.compare_sizes, |o| o.compare_sizes = !o.compare_sizes))
            .child(toggle("dg-cnt", "Compare file contents (see Hashing below)", opts.compare_contents, |o| o.compare_contents = !o.compare_contents))
            .child(toggle("dg-zip", "When hashing zip files, enumerate and hash files inside", opts.hash_inside_zip, |o| o.hash_inside_zip = !o.hash_inside_zip))
            .child(toggle("dg-b2b", "Byte-for-byte content match confirmation (slower)", opts.byte_for_byte_confirm, |o| o.byte_for_byte_confirm = !o.byte_for_byte_confirm))
            .child(toggle("dg-mod", "Compare last modified date and time", opts.compare_modified, |o| o.compare_modified = !o.compare_modified))
            .child(toggle("dg-notm", "Ignore times (compare date only)", opts.ignore_time, |o| o.ignore_time = !o.ignore_time))
            .child(toggle("dg-nosec", "Ignore seconds when comparing timestamps", opts.ignore_seconds, |o| o.ignore_seconds = !o.ignore_seconds))
            .child(toggle("dg-par", "Compare parent folders", opts.compare_parent_enabled, |o| o.compare_parent_enabled = !o.compare_parent_enabled))
            .when(opts.compare_parent_enabled, |d| {
                let mut row = h_flex().pl_6().gap_1().items_center().child(div().text_xs().text_color(p.text_secondary).child("Parent folder depth:"));
                for depth in [1u32, 2, 3, 4] {
                    let on = opts.compare_parent_depth == depth;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("dg-pardep", depth as usize))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.compare_parent_depth = depth;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{depth}")),
                    );
                }
                d.child(row)
            })
            .child(toggle("dg-mtag", "Compare music tags", opts.compare_music_tags, |o| o.compare_music_tags = !o.compare_music_tags))
            .child(toggle("dg-itag", "Compare image tags (dimensions, format, EXIF)", opts.compare_image_tags, |o| o.compare_image_tags = !o.compare_image_tags))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Hashing Algorithm"))
            .child(algo_row)
            .into_any_element(),
        {
            use rf_core::folderanalyze::dupes_config::{DuplicateOptions, ImageHashAlgo};
            let mut img_row = h_flex().gap_1p5().flex_wrap();
            for (i, ialgo) in ImageHashAlgo::ALL.into_iter().enumerate() {
                let on = opts.image_hash_algo == ialgo;
                let dir = cfg_dir.clone();
                img_row = img_row.child(
                    div()
                        .id(("dg-img-algo", i))
                        .px_2()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(if on { p.accent } else { p.divider })
                        .bg(if on { p.selection } else { p.pressed })
                        .text_xs()
                        .text_color(if on { p.text } else { p.text_secondary })
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            if let Some(d) = &dir {
                                let mut c = DuplicateOptions::load(d);
                                c.image_hash_algo = ialgo;
                                c.save(d);
                            }
                            window.refresh();
                            cx.refresh_windows();
                        })
                        .child(ialgo.label()),
                );
            }

            let adv_toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut DuplicateOptions)| -> AnyElement {
                let dir = cfg_dir.clone();
                h_flex()
                    .id(id)
                    .gap_1p5()
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        if let Some(d) = &dir {
                            let mut c = DuplicateOptions::load(d);
                            f(&mut c);
                            c.save(d);
                        }
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child(
                        div()
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if checked { p.accent } else { p.divider })
                            .when(checked, |d| d.bg(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .when(checked, |d| d.child("✓")),
                    )
                    .child(div().text_xs().text_color(p.text).child(label))
                    .into_any_element()
            };

            let adv_pill = |id: (&'static str, usize), label: &'static str, on: bool, f: fn(&mut DuplicateOptions)| -> AnyElement {
                let dir = cfg_dir.clone();
                div()
                    .id(id)
                    .px_2()
                    .py_0p5()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.selection } else { p.pressed })
                    .text_xs()
                    .text_color(if on { p.text } else { p.text_secondary })
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        if let Some(d) = &dir {
                            let mut c = DuplicateOptions::load(d);
                            f(&mut c);
                            c.save(d);
                        }
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child(label)
                    .into_any_element()
            };

            let adv_panel = (opts.image_hash_algo != ImageHashAlgo::FileHash).then(|| {
                let adv = &opts.image_adv;
                let max_d = adv.effective_max_distance(opts.image_hash_algo);
                let mut sim_row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Similarity:"));
                for (idx, (pct, lbl, f)) in [
                    (75u32, "75%", (|c: &mut DuplicateOptions| c.image_adv.similarity_pct = 75) as fn(&mut DuplicateOptions)),
                    (80, "80%", |c| c.image_adv.similarity_pct = 80),
                    (85, "85%", |c| c.image_adv.similarity_pct = 85),
                    (90, "90%", |c| c.image_adv.similarity_pct = 90),
                    (95, "95%", |c| c.image_adv.similarity_pct = 95),
                    (98, "98%", |c| c.image_adv.similarity_pct = 98),
                    (100, "100%", |c| c.image_adv.similarity_pct = 100),
                ]
                .into_iter()
                .enumerate()
                {
                    sim_row = sim_row.child(adv_pill(("ia-sim", idx), lbl, adv.similarity_pct == pct, f));
                }
                sim_row = sim_row.child(div().text_xs().text_color(p.text_tertiary).pl_1().child(format!("(max Hamming dist: {max_d})")));

                let ov_row = h_flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xs().text_color(p.text_secondary).child("Max distance override:"))
                    .child(adv_pill(("ia-ov", 0), "Auto", adv.max_distance_override.is_none(), |c| c.image_adv.max_distance_override = None))
                    .child(adv_pill(("ia-ov", 1), "2", adv.max_distance_override == Some(2), |c| c.image_adv.max_distance_override = Some(2)))
                    .child(adv_pill(("ia-ov", 2), "4", adv.max_distance_override == Some(4), |c| c.image_adv.max_distance_override = Some(4)))
                    .child(adv_pill(("ia-ov", 3), "8", adv.max_distance_override == Some(8), |c| c.image_adv.max_distance_override = Some(8)))
                    .child(adv_pill(("ia-ov", 4), "15", adv.max_distance_override == Some(15), |c| c.image_adv.max_distance_override = Some(15)))
                    .child(adv_pill(("ia-ov", 5), "31", adv.max_distance_override == Some(31), |c| c.image_adv.max_distance_override = Some(31)));

                let min_px_row = h_flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xs().text_color(p.text_secondary).child("Min image size:"))
                    .child(adv_pill(("ia-mpx", 0), "0 px", adv.min_image_px == 0, |c| c.image_adv.min_image_px = 0))
                    .child(adv_pill(("ia-mpx", 1), "64 px", adv.min_image_px == 64, |c| c.image_adv.min_image_px = 64))
                    .child(adv_pill(("ia-mpx", 2), "128 px", adv.min_image_px == 128, |c| c.image_adv.min_image_px = 128))
                    .child(adv_pill(("ia-mpx", 3), "256 px", adv.min_image_px == 256, |c| c.image_adv.min_image_px = 256));

                let keep_row = h_flex()
                    .gap_1()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xs().text_color(p.text_secondary).child("Keep rule:"))
                    .child(adv_pill(("ia-kp", 0), "Highest Resolution", adv.keep_rule == "resolution", |c| c.image_adv.keep_rule = "resolution".into()))
                    .child(adv_pill(("ia-kp", 1), "Largest File", adv.keep_rule == "size", |c| c.image_adv.keep_rule = "size".into()))
                    .child(adv_pill(("ia-kp", 2), "Newest", adv.keep_rule == "newest", |c| c.image_adv.keep_rule = "newest".into()))
                    .child(adv_pill(("ia-kp", 3), "Oldest", adv.keep_rule == "oldest", |c| c.image_adv.keep_rule = "oldest".into()));

                let algo_specific: AnyElement = match opts.image_hash_algo {
                    ImageHashAlgo::AHash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("aHash Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Hash size:"))
                                .child(adv_pill(("ia-ah-b", 0), "8×8 (64-bit)", adv.hash_bits == 64, |c| c.image_adv.hash_bits = 64))
                                .child(adv_pill(("ia-ah-b", 1), "16×16 (256-bit)", adv.hash_bits == 256, |c| c.image_adv.hash_bits = 256)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Grayscale:"))
                                .child(adv_pill(("ia-ah-g", 0), "BT.601 Luma", adv.gray_mode == "bt601", |c| c.image_adv.gray_mode = "bt601".into()))
                                .child(adv_pill(("ia-ah-g", 1), "BT.709 Luma", adv.gray_mode == "bt709", |c| c.image_adv.gray_mode = "bt709".into()))
                                .child(adv_pill(("ia-ah-g", 2), "Channel Avg", adv.gray_mode == "avg", |c| c.image_adv.gray_mode = "avg".into())),
                        )
                        .child(adv_toggle("ia-ah-med", "Use median instead of mean threshold", adv.ahash_median, |c| c.image_adv.ahash_median = !c.image_adv.ahash_median))
                        .into_any_element(),
                    ImageHashAlgo::DHash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("dHash Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Hash size:"))
                                .child(adv_pill(("ia-dh-b", 0), "8×8 (64-bit)", adv.hash_bits == 64, |c| c.image_adv.hash_bits = 64))
                                .child(adv_pill(("ia-dh-b", 1), "16×16 (256-bit)", adv.hash_bits == 256, |c| c.image_adv.hash_bits = 256)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Direction:"))
                                .child(adv_pill(("ia-dh-d", 0), "Horizontal", adv.dhash_direction == "horizontal", |c| c.image_adv.dhash_direction = "horizontal".into()))
                                .child(adv_pill(("ia-dh-d", 1), "Vertical", adv.dhash_direction == "vertical", |c| c.image_adv.dhash_direction = "vertical".into()))
                                .child(adv_pill(("ia-dh-d", 2), "Both", adv.dhash_direction == "both", |c| c.image_adv.dhash_direction = "both".into())),
                        )
                        .child(adv_toggle("ia-dh-lz", "Use Lanczos3 resize filter (slower, sharper)", adv.dhash_lanczos, |c| c.image_adv.dhash_lanczos = !c.image_adv.dhash_lanczos))
                        .into_any_element(),
                    ImageHashAlgo::PHash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("pHash (DCT) Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("DCT grid:"))
                                .child(adv_pill(("ia-ph-b", 0), "32×32 → 8×8", adv.hash_bits == 64, |c| c.image_adv.hash_bits = 64))
                                .child(adv_pill(("ia-ph-b", 1), "64×64 → 16×16", adv.hash_bits == 256, |c| c.image_adv.hash_bits = 256)),
                        )
                        .child(adv_toggle("ia-ph-dc", "Exclude DC component (recommended)", adv.phash_exclude_dc, |c| c.image_adv.phash_exclude_dc = !c.image_adv.phash_exclude_dc))
                        .into_any_element(),
                    ImageHashAlgo::WHash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("wHash (Haar Wavelet) Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Hash size:"))
                                .child(adv_pill(("ia-wh-b", 0), "8×8 (64-bit)", adv.hash_bits == 64, |c| c.image_adv.hash_bits = 64))
                                .child(adv_pill(("ia-wh-b", 1), "16×16 (256-bit)", adv.hash_bits == 256, |c| c.image_adv.hash_bits = 256)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Wavelet level:"))
                                .child(adv_pill(("ia-wh-l", 0), "Level 1", adv.whash_level == 1, |c| c.image_adv.whash_level = 1))
                                .child(adv_pill(("ia-wh-l", 1), "Level 2", adv.whash_level == 2, |c| c.image_adv.whash_level = 2))
                                .child(adv_pill(("ia-wh-l", 2), "Level 3", adv.whash_level == 3, |c| c.image_adv.whash_level = 3)),
                        )
                        .into_any_element(),
                    ImageHashAlgo::Pdq => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("PDQ (Meta 256-bit) Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Quality threshold:"))
                                .child(adv_pill(("ia-pq", 0), "30", adv.pdq_quality_min == 30, |c| c.image_adv.pdq_quality_min = 30))
                                .child(adv_pill(("ia-pq", 1), "50 (default)", adv.pdq_quality_min == 50, |c| c.image_adv.pdq_quality_min = 50))
                                .child(adv_pill(("ia-pq", 2), "70", adv.pdq_quality_min == 70, |c| c.image_adv.pdq_quality_min = 70)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("PDQ max dist:"))
                                .child(adv_pill(("ia-pd", 0), "15 (strict)", adv.pdq_max_dist == 15, |c| c.image_adv.pdq_max_dist = 15))
                                .child(adv_pill(("ia-pd", 1), "31 (Meta default)", adv.pdq_max_dist == 31, |c| c.image_adv.pdq_max_dist = 31))
                                .child(adv_pill(("ia-pd", 2), "47 (loose)", adv.pdq_max_dist == 47, |c| c.image_adv.pdq_max_dist = 47)),
                        )
                        .child(adv_toggle("ia-p-dih", "Check dihedral transforms (8 orientations)", adv.pdq_dihedral, |c| c.image_adv.pdq_dihedral = !c.image_adv.pdq_dihedral))
                        .into_any_element(),
                    ImageHashAlgo::ColorHash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("ColorHash / HSV Histogram Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Hue bins:"))
                                .child(adv_pill(("ia-ch-h", 0), "6", adv.hsv_hue_bins == 6, |c| c.image_adv.hsv_hue_bins = 6))
                                .child(adv_pill(("ia-ch-h", 1), "8", adv.hsv_hue_bins == 8, |c| c.image_adv.hsv_hue_bins = 8))
                                .child(adv_pill(("ia-ch-h", 2), "12", adv.hsv_hue_bins == 12, |c| c.image_adv.hsv_hue_bins = 12)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("S/V bins:"))
                                .child(adv_pill(("ia-ch-sv", 0), "3", adv.hsv_sv_bins == 3, |c| c.image_adv.hsv_sv_bins = 3))
                                .child(adv_pill(("ia-ch-sv", 1), "4", adv.hsv_sv_bins == 4, |c| c.image_adv.hsv_sv_bins = 4)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Metric:"))
                                .child(adv_pill(("ia-ch-m", 0), "Bhattacharyya", adv.hsv_metric == "bhattacharyya", |c| c.image_adv.hsv_metric = "bhattacharyya".into()))
                                .child(adv_pill(("ia-ch-m", 1), "Chi-Square", adv.hsv_metric == "chi_square", |c| c.image_adv.hsv_metric = "chi_square".into()))
                                .child(adv_pill(("ia-ch-m", 2), "Cosine", adv.hsv_metric == "cosine", |c| c.image_adv.hsv_metric = "cosine".into())),
                        )
                        .child(adv_toggle("ia-ch-pri", "Use as primary matcher (off = auxiliary filter)", adv.hsv_primary, |c| c.image_adv.hsv_primary = !c.image_adv.hsv_primary))
                        .into_any_element(),
                    ImageHashAlgo::Blockhash => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("Blockhash Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Grid:"))
                                .child(adv_pill(("ia-bh-b", 0), "8×8", adv.hash_bits == 64, |c| c.image_adv.hash_bits = 64))
                                .child(adv_pill(("ia-bh-b", 1), "16×16", adv.hash_bits == 256, |c| c.image_adv.hash_bits = 256)),
                        )
                        .child(adv_toggle("ia-bh-pr", "Precise mode (median per band; off = quick mean)", adv.blockhash_precise, |c| c.image_adv.blockhash_precise = !c.image_adv.blockhash_precise))
                        .into_any_element(),
                    ImageHashAlgo::TmkPdq => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("TMK / TMK+PDQ Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Sample rate:"))
                                .child(adv_pill(("ia-tmk-f", 0), "1 fps", adv.tmk_fps == 1, |c| c.image_adv.tmk_fps = 1))
                                .child(adv_pill(("ia-tmk-f", 1), "2 fps", adv.tmk_fps == 2, |c| c.image_adv.tmk_fps = 2))
                                .child(adv_pill(("ia-tmk-f", 2), "5 fps", adv.tmk_fps == 5, |c| c.image_adv.tmk_fps = 5)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("L1/L2 threshold:"))
                                .child(adv_pill(("ia-tmk-t", 0), "0.70", adv.tmk_threshold_pct == 70, |c| c.image_adv.tmk_threshold_pct = 70))
                                .child(adv_pill(("ia-tmk-t", 1), "0.85", adv.tmk_threshold_pct == 85, |c| c.image_adv.tmk_threshold_pct = 85))
                                .child(adv_pill(("ia-tmk-t", 2), "0.90", adv.tmk_threshold_pct == 90, |c| c.image_adv.tmk_threshold_pct = 90)),
                        )
                        .into_any_element(),
                    ImageHashAlgo::RadonPolar => v_flex()
                        .gap_1p5()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.accent).child("Radon / Polar / Log-polar Options"))
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Angle projections:"))
                                .child(adv_pill(("ia-rp-a", 0), "90", adv.radon_angles == 90, |c| c.image_adv.radon_angles = 90))
                                .child(adv_pill(("ia-rp-a", 1), "180", adv.radon_angles == 180, |c| c.image_adv.radon_angles = 180))
                                .child(adv_pill(("ia-rp-a", 2), "360", adv.radon_angles == 360, |c| c.image_adv.radon_angles = 360)),
                        )
                        .child(
                            h_flex().gap_1().items_center().flex_wrap()
                                .child(div().text_xs().text_color(p.text_secondary).child("Radial bins:"))
                                .child(adv_pill(("ia-rp-r", 0), "16", adv.radon_radial_bins == 16, |c| c.image_adv.radon_radial_bins = 16))
                                .child(adv_pill(("ia-rp-r", 1), "32", adv.radon_radial_bins == 32, |c| c.image_adv.radon_radial_bins = 32))
                                .child(adv_pill(("ia-rp-r", 2), "64", adv.radon_radial_bins == 64, |c| c.image_adv.radon_radial_bins = 64)),
                        )
                        .child(adv_toggle("ia-rp-fft", "Use FFT magnitude invariance (off = circular shift)", adv.radon_fft_magnitude, |c| c.image_adv.radon_fft_magnitude = !c.image_adv.radon_fft_magnitude))
                        .into_any_element(),
                    ImageHashAlgo::FileHash => div().into_any_element(),
                };

                v_flex()
                    .mt_2()
                    .pt_2()
                    .gap_2()
                    .border_t_1()
                    .border_color(p.divider)
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Shared Matching Options"))
                    .child(sim_row)
                    .child(ov_row)
                    .child(min_px_row)
                    .child(keep_row)
                    .child(
                        h_flex()
                            .gap_4()
                            .flex_wrap()
                            .child(adv_toggle("ia-rot", "Check 90°/180°/270° rotations", adv.check_rotations, |c| c.image_adv.check_rotations = !c.image_adv.check_rotations))
                            .child(adv_toggle("ia-flip", "Check horizontal flip", adv.check_flip_h, |c| c.image_adv.check_flip_h = !c.image_adv.check_flip_h))
                            .child(adv_toggle("ia-clr", "Require ColorHash / HSV agreement", adv.require_color_agreement, |c| c.image_adv.require_color_agreement = !c.image_adv.require_color_agreement))
                            .child(adv_toggle("ia-cache", "Cache perceptual hashes (config\\img_hash_cache.json)", adv.cache_hashes, |c| c.image_adv.cache_hashes = !c.image_adv.cache_hashes)),
                    )
                    .child(div().h(px(2.)))
                    .child(algo_specific)
            });

            v_flex()
                .p_3()
                .gap_2()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Image Deduplication Method"))
                .child(div().text_xs().text_color(p.text_tertiary).child("Defaults to File Hash (follows the main hashing algorithm above). Select a perceptual hash for visually similar images and advanced options."))
                .child(img_row)
                .when_some(adv_panel, |d, panel| d.child(panel))
                .into_any_element()
        },
        v_flex()
            .p_3()
            .gap_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Music & Image Tags"))
            .child(
                h_flex()
                    .gap_6()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child("Music Tags"))
                            .child(toggle("mt-title", "Title", opts.music_tags.title, |o| o.music_tags.title = !o.music_tags.title))
                            .child(toggle("mt-artist", "Artist", opts.music_tags.artist, |o| o.music_tags.artist = !o.music_tags.artist))
                            .child(toggle("mt-album", "Album", opts.music_tags.album, |o| o.music_tags.album = !o.music_tags.album))
                            .child(toggle("mt-track", "Track", opts.music_tags.track, |o| o.music_tags.track = !o.music_tags.track))
                            .child(toggle("mt-year", "Year", opts.music_tags.year, |o| o.music_tags.year = !o.music_tags.year))
                            .child(toggle("mt-genre", "Genre", opts.music_tags.genre, |o| o.music_tags.genre = !o.music_tags.genre))
                            .child(toggle("mt-dur", "Duration (seconds)", opts.music_tags.duration_secs, |o| o.music_tags.duration_secs = !o.music_tags.duration_secs))
                            .child(toggle("mt-br", "Bit rate", opts.music_tags.bitrate, |o| o.music_tags.bitrate = !o.music_tags.bitrate))
                            .child(toggle("mt-foe", "Fail match if tag is empty", opts.music_tags.fail_on_empty, |o| o.music_tags.fail_on_empty = !o.music_tags.fail_on_empty))
                            .child(toggle("mt-all", "Always extract tags", opts.music_tags.always_extract, |o| o.music_tags.always_extract = !o.music_tags.always_extract)),
                    )
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_secondary).child("Image Tags"))
                            .child(toggle("it-dim", "Dimensions (width × height)", opts.image_tags.dimensions, |o| o.image_tags.dimensions = !o.image_tags.dimensions))
                            .child(toggle("it-fmt", "Format (JPEG/PNG/WebP/RAW)", opts.image_tags.format, |o| o.image_tags.format = !o.image_tags.format))
                            .child(toggle("it-ar", "Aspect ratio", opts.image_tags.aspect_ratio, |o| o.image_tags.aspect_ratio = !o.image_tags.aspect_ratio))
                            .child(toggle("it-cam", "Camera model (EXIF)", opts.image_tags.camera_model, |o| o.image_tags.camera_model = !o.image_tags.camera_model))
                            .child(toggle("it-foe", "Fail match if image tag is empty", opts.image_tags.fail_on_empty, |o| o.image_tags.fail_on_empty = !o.image_tags.fail_on_empty)),
                    ),
            )
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Protection"))
            .child(toggle("pr-any", "Warn when deleting files of any type", opts.protection.warn_delete_any, |o| o.protection.warn_delete_any = !o.protection.warn_delete_any))
            .child(toggle("pr-all", "Warn if all entries of a duplicate group are marked", opts.protection.warn_all_marked, |o| o.protection.warn_all_marked = !o.protection.warn_all_marked))
            .child(toggle("pr-sys", "Warn when moving or deleting system files", opts.protection.warn_system_files, |o| o.protection.warn_system_files = !o.protection.warn_system_files))
            .child(toggle("pr-ro", "Warn when moving or deleting read-only files", opts.protection.warn_readonly_files, |o| o.protection.warn_readonly_files = !o.protection.warn_readonly_files))
            .child(toggle("pr-255", "Warn when path exceeds 255 characters", opts.protection.warn_long_path_255, |o| o.protection.warn_long_path_255 = !o.protection.warn_long_path_255))
            .child(toggle("pr-low", "Warn on low disk space before processing", opts.protection.warn_low_disk_space, |o| o.protection.warn_low_disk_space = !o.protection.warn_low_disk_space))
            .child(toggle("pr-ext", "Warn on protected file types", opts.protection.warn_protected_types, |o| o.protection.warn_protected_types = !o.protection.warn_protected_types))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xs().text_color(p.text_tertiary).child(format!("Protected extensions: {}", opts.protection.protected_extensions.join(", "))))
                    .child({
                        let dir = cfg_dir.clone();
                        div()
                            .id("pr-ext-rst")
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .text_xs()
                            .text_color(p.text_secondary)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.protection.protected_extensions = rf_core::folderanalyze::dupes_config::ProtectionOptions::default().protected_extensions;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("Reset defaults")
                    }),
            )
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Hash Caching"))
            .child(toggle("ch-en", "Enable file hash caching", opts.cache.enabled, |o| o.cache.enabled = !o.cache.enabled))
            .child(toggle("ch-pd", "Persist hash cache on disk between sessions", opts.cache.persist_on_disk, |o| o.cache.persist_on_disk = !o.cache.persist_on_disk))
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Max entries:"));
                for (i, n) in [1024usize, 4096, 16384, 65536].into_iter().enumerate() {
                    let on = opts.cache.max_entries == n;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("ch-max", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.cache.max_entries = n;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{n}")),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Min cached file size:"));
                for (i, kb) in [0u64, 50, 256, 1024].into_iter().enumerate() {
                    let on = opts.cache.min_file_kb == kb;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("ch-mkb", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.cache.min_file_kb = kb;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{kb} KB")),
                    );
                }
                row
            })
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Smart Select & Defaults"))
            .child(toggle("ds-one", "Ensure one unmarked file per duplicate group (safety)", opts.ensure_one_unmarked, |o| o.ensure_one_unmarked = !o.ensure_one_unmarked))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(format!("Exclude List ({} rules)", opts.exclude.total_rules())))
            .child(toggle("ex-sub", "Exclude subfolders recursively", opts.exclude.exclude_subfolders, |o| o.exclude.exclude_subfolders = !o.exclude.exclude_subfolders))
            .child(toggle("ex-cs", "Case-sensitive pattern matching", opts.exclude.case_sensitive_patterns, |o| o.exclude.case_sensitive_patterns = !o.exclude.case_sensitive_patterns))
            .child(toggle("ex-hid", "Exclude hidden files & folders", opts.exclude.exclude_hidden, |o| o.exclude.exclude_hidden = !o.exclude.exclude_hidden))
            .child(toggle("ex-sys", "Exclude system files & folders", opts.exclude.exclude_system, |o| o.exclude.exclude_system = !o.exclude.exclude_system))
            .child(toggle("ex-ro", "Exclude read-only files", opts.exclude.exclude_readonly, |o| o.exclude.exclude_readonly = !o.exclude.exclude_readonly))
            .child(toggle("ex-emp", "Exclude empty (0 byte) files", opts.exclude.exclude_empty_files, |o| o.exclude.exclude_empty_files = !o.exclude.exclude_empty_files))
            .child(toggle("ex-sym", "Exclude symbolic links / junctions", opts.exclude.exclude_symlinks, |o| o.exclude.exclude_symlinks = !o.exclude.exclude_symlinks))
            .child(toggle("ex-os", "Exclude Windows protected OS directories", opts.exclude.exclude_protected_os_dirs, |o| o.exclude.exclude_protected_os_dirs = !o.exclude.exclude_protected_os_dirs))
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Exclude larger than:"));
                for (i, (mb, lbl)) in [(0u64, "Unlimited"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB"), (4096, "4 GB")].into_iter().enumerate() {
                    let on = opts.exclude.max_file_size_mb == mb;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("ex-max", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.exclude.max_file_size_mb = mb;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lbl),
                    );
                }
                row
            })
            .child({
                let d1 = cfg_dir.clone();
                let d2 = cfg_dir.clone();
                let d3 = cfg_dir.clone();
                h_flex()
                    .gap_1p5()
                    .flex_wrap()
                    .child(div().id("ex-p-dev").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).cursor_pointer().on_click(move |_, window, cx| {
                        if let Some(d) = &d1 { let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d); o.exclude.add_dev_preset(); o.save(d); }
                        window.refresh(); cx.refresh_windows();
                    }).child("+ Dev Artifacts"))
                    .child(div().id("ex-p-tmp").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).cursor_pointer().on_click(move |_, window, cx| {
                        if let Some(d) = &d2 { let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d); o.exclude.add_temp_preset(); o.save(d); }
                        window.refresh(); cx.refresh_windows();
                    }).child("+ Temp & Cache"))
                    .child(div().id("ex-p-clr").px_2().py_0p5().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).text_xs().text_color(p.text_secondary).cursor_pointer().on_click(move |_, window, cx| {
                        if let Some(d) = &d3 { let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d); o.exclude.folders.clear(); o.exclude.patterns.clear(); o.exclude.extensions.clear(); o.save(d); }
                        window.refresh(); cx.refresh_windows();
                    }).child("Clear All Rules"))
            })
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Processing Options"))
            .child({
                use rf_core::folderanalyze::dupes_config::ProcessAction;
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Default action:"));
                for (i, act) in ProcessAction::ALL.into_iter().enumerate() {
                    let on = opts.processing.action == act;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("pr-act", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.processing.action = act;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(act.label()),
                    );
                }
                row
            })
            .child(toggle("po-s-zdel", "When zipping duplicates, delete originals after adding to zip", opts.processing.zip_delete_originals, |o| o.processing.zip_delete_originals = !o.processing.zip_delete_originals))
            .child(toggle("po-s-emp", "When deleting or moving, delete empty parent directories", opts.processing.delete_empty_parents, |o| o.processing.delete_empty_parents = !o.processing.delete_empty_parents))
            .child(toggle("po-s-bin", "Always delete to Windows Recycle Bin", opts.processing.always_recycle_bin, |o| o.processing.always_recycle_bin = !o.processing.always_recycle_bin))
            .child(toggle("po-s-ret", "When moving duplicates, retain folder structure", opts.processing.retain_folder_structure, |o| o.processing.retain_folder_structure = !o.processing.retain_folder_structure))
            .child(toggle("po-s-mk", "When moving or zipping, create destination folders", opts.processing.create_dest_folders, |o| o.processing.create_dest_folders = !o.processing.create_dest_folders))
            .child(toggle("po-s-ren", "When moving duplicates, rename files to avoid conflicts", opts.processing.rename_on_conflict, |o| o.processing.rename_on_conflict = !o.processing.rename_on_conflict))
            .child(toggle("po-s-lnk", "Replace moved or deleted duplicates with link to unmarked sibling", opts.processing.replace_with_link, |o| o.processing.replace_with_link = !o.processing.replace_with_link))
            .child({
                use rf_core::folderanalyze::dupes_config::LinkKind;
                let mut row = h_flex().pl_4().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Link type:"));
                for (i, lk) in LinkKind::ALL.into_iter().enumerate() {
                    let on = opts.processing.link_kind == lk;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("pr-lk", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.processing.link_kind = lk;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lk.label()),
                    );
                }
                row
            })
            .child(toggle("po-s-hlt", "Halt processing on first error", opts.processing.halt_on_first_error, |o| o.processing.halt_on_first_error = !o.processing.halt_on_first_error))
            .child(toggle("po-s-log", "Append file processing events to log", opts.processing.log_enabled, |o| o.processing.log_enabled = !o.processing.log_enabled))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Preview, Properties & Report"))
            .child(toggle("in-s-show", "Show bottom Inspector panel by default", opts.inspector.show_bottom_panel, |o| o.inspector.show_bottom_panel = !o.inspector.show_bottom_panel))
            .child(toggle("in-s-img", "Enable inline image preview", opts.inspector.preview_images, |o| o.inspector.preview_images = !o.inspector.preview_images))
            .child(toggle("in-s-txt", "Enable inline text snippet preview", opts.inspector.preview_text, |o| o.inspector.preview_text = !o.inspector.preview_text))
            .child(toggle("in-s-own", "Resolve Windows file owners in File Report", opts.inspector.report_resolve_owners, |o| o.inspector.report_resolve_owners = !o.inspector.report_resolve_owners))
            .child(toggle("in-s-opiv", "Click image preview to open in internal Image Viewer tab", opts.inspector.preview_open_in_image_viewer, |o| o.inspector.preview_open_in_image_viewer = !o.inspector.preview_open_in_image_viewer))
            .child(toggle("in-s-dims", "Show dimensions badge in File Preview", opts.inspector.preview_show_dimensions, |o| o.inspector.preview_show_dimensions = !o.inspector.preview_show_dimensions))
            .child(toggle("in-s-afoc", "Auto-focus & preview first duplicate after scan", opts.inspector.auto_focus_first_result, |o| o.inspector.auto_focus_first_result = !o.inspector.auto_focus_first_result))
            .child(toggle("in-s-arep", "Auto-compute File Report immediately after scan", opts.inspector.auto_compute_report, |o| o.inspector.auto_compute_report = !o.inspector.auto_compute_report))
            .child(toggle("in-s-dcp", "Always confirm before permanent delete", opts.inspector.delete_confirm_permanent, |o| o.inspector.delete_confirm_permanent = !o.inspector.delete_confirm_permanent))
            .child(toggle("fc-suf", "Use suffix / tail hash stage before full read (fclones-style)", opts.inspector.use_suffix_hash, |o| o.inspector.use_suffix_hash = !o.inspector.use_suffix_hash))
            .child(toggle("im-klk", "Enable Kept Lock on explicitly kept files", opts.inspector.kept_lock_enabled, |o| o.inspector.kept_lock_enabled = !o.inspector.kept_lock_enabled))
            .child(toggle("im-trn", "Group related similar images (transitive clustering)", opts.inspector.transitive_clustering, |o| o.inspector.transitive_clustering = !o.inspector.transitive_clustering))
            .child(toggle("im-pre", "Show quick similarity threshold presets on tab", opts.inspector.show_similarity_presets, |o| o.inspector.show_similarity_presets = !o.inspector.show_similarity_presets))
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Parallel threads (SSD):"));
                for (i, (val, lbl)) in [(0u32, "Auto"), (1, "1"), (2, "2"), (4, "4"), (8, "8"), (12, "12"), (16, "16")].into_iter().enumerate() {
                    let on = opts.inspector.parallel_threads == val;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("fc-thr", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.parallel_threads = val;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lbl),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Prefix / Buffer:"));
                for (i, kb) in [4u32, 16, 64, 256].into_iter().enumerate() {
                    let on = opts.inspector.prefix_kb == kb;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("fc-pkb", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.prefix_kb = kb;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{kb} KB")),
                    );
                }
                for (i, kb) in [256u32, 1024, 4096].into_iter().enumerate() {
                    let on = opts.inspector.read_buf_kb == kb;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("fc-bkb", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.read_buf_kb = kb;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{kb} KB buf")),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Default Smart Select after scan:"));
                for (i, (val, lbl)) in [
                    ("keep_newest", "Keep Newest"),
                    ("keep_oldest", "Keep Oldest"),
                    ("except_first", "Except First"),
                    ("except_last", "Except Last"),
                    ("none", "None"),
                ]
                .into_iter()
                .enumerate()
                {
                    let on = opts.inspector.default_smart_rule == val;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-dsr", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.default_smart_rule = val.into();
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lbl),
                    );
                }
                row
            })
            .child({
                use rf_core::folderanalyze::dupes_config::BottomTab;
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Default tab:"));
                for (i, bt) in BottomTab::ALL.into_iter().enumerate() {
                    let on = opts.inspector.default_bottom_tab == bt;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-bt", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.default_bottom_tab = bt;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(bt.label()),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Panel height:"));
                for (i, h) in [180u32, 240, 320].into_iter().enumerate() {
                    let on = opts.inspector.bottom_panel_height == h;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-ht", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.bottom_panel_height = h;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{h} px")),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Report top files / owners:"));
                for (i, n) in [10usize, 25, 50, 100].into_iter().enumerate() {
                    let on = opts.inspector.report_top_files_limit == n;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-tf", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.report_top_files_limit = n;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{n} files")),
                    );
                }
                for (i, n) in [5usize, 10, 25].into_iter().enumerate() {
                    let on = opts.inspector.report_top_owners_limit == n;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-to", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.report_top_owners_limit = n;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{n} owners")),
                    );
                }
                row
            })
            .child({
                let mut row = h_flex().gap_1().items_center().flex_wrap().child(div().text_xs().text_color(p.text_secondary).child("Text preview cap:"));
                for (i, kb) in [8u32, 16, 64].into_iter().enumerate() {
                    let on = opts.inspector.preview_text_kb == kb;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("in-tkb", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut o = rf_core::folderanalyze::dupes_config::DuplicateOptions::load(d);
                                    o.inspector.preview_text_kb = kb;
                                    o.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(format!("{kb} KB")),
                    );
                }
                row
            })
            .into_any_element(),
    ]
}

pub fn empty_folders_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let s = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::empty_dirs::EmptyDirSettings::load)
        .unwrap_or_default();

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::empty_dirs::EmptyDirSettings)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, _, _| {
                if let Some(d) = &dir {
                    let mut opts = rf_core::folderanalyze::empty_dirs::EmptyDirSettings::load(d);
                    f(&mut opts);
                    opts.save(d);
                }
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let dir_mode = cfg_dir.clone();
    let dir_reset = cfg_dir.clone();
    vec![
        info_card(
            p,
            "Empty Folders Scanner (Toolbar: Empty)",
            format!("Settings are saved portably to {}\\empty_dirs.json and take effect immediately.", cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("General Options"))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().text_color(p.text_secondary).child("Delete mode:"))
                    .child(
                        div()
                            .id("ef-mode")
                            .px_2p5()
                            .py_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.hover)
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(move |_, _, _| {
                                if let Some(d) = &dir_mode {
                                    let mut opts = rf_core::folderanalyze::empty_dirs::EmptyDirSettings::load(d);
                                    opts.delete_mode = match opts.delete_mode {
                                        rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::RecycleBin => rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::Permanent,
                                        rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::Permanent => rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::MoveToFolder,
                                        rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::MoveToFolder => rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::Simulate,
                                        rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::Simulate => rf_core::folderanalyze::empty_dirs::EmptyDeleteMode::RecycleBin,
                                    };
                                    opts.save(d);
                                }
                            })
                            .child(s.delete_mode.label()),
                    ),
            )
            .child(toggle("ef-0kb", "Directories with files that are 0 KB count as empty", s.zero_kb_counts_as_empty, |o| o.zero_kb_counts_as_empty = !o.zero_kb_counts_as_empty))
            .child(toggle("ef-clip", "Detect paths in the clipboard", s.detect_clipboard_paths, |o| o.detect_clipboard_paths = !o.detect_clipboard_paths))
            .child(toggle("ef-hid", "Ignore hidden folders", s.ignore_hidden_folders, |o| o.ignore_hidden_folders = !o.ignore_hidden_folders))
            .child(toggle("ef-sys", "Skip system directories (recommended)", s.skip_system_dirs, |o| o.skip_system_dirs = !o.skip_system_dirs))
            .child(toggle("ef-err", "Ignore errors during deletion", s.ignore_delete_errors, |o| o.ignore_delete_errors = !o.ignore_delete_errors))
            .child(toggle("ef-herr", "Hide scan errors", s.hide_scan_errors, |o| o.hide_scan_errors = !o.hide_scan_errors))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Patterns & Advanced"))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Ignore files: {}", s.ignore_file_patterns.join(", "))))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Skip directories: {}", s.skip_dir_names.join(", "))))
            .child(div().text_xs().text_color(p.text_tertiary).child(format!("Max depth (-1 = infinite): {} · Pause: {} ms · Loop error limit: {}", s.max_depth, s.delete_pause_ms, s.max_loop_errors)))
            .child(
                div()
                    .id("ef-reset")
                    .mt_1()
                    .px_2p5()
                    .py_1()
                    .w(px(170.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .text_xs()
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(|st| st.bg(p.hover))
                    .on_click(move |_, _, _| {
                        if let Some(d) = &dir_reset {
                            rf_core::folderanalyze::empty_dirs::EmptyDirSettings::default().save(d);
                        }
                    })
                    .child("Reset to default settings"),
            )
            .into_any_element(),
    ]
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ComparePrefs {
    pub ignore_whitespace: bool,
    pub ignore_case: bool,
    pub ignore_eol: bool,
    pub show_orphans: bool,
    pub default_file_mode: String, // "text" | "hex" | "image"
}

impl Default for ComparePrefs {
    fn default() -> Self {
        Self {
            ignore_whitespace: false,
            ignore_case: false,
            ignore_eol: true,
            show_orphans: true,
            default_file_mode: "text".into(),
        }
    }
}

impl ComparePrefs {
    pub fn load(dir: &std::path::Path) -> Self {
        std::fs::read_to_string(dir.join("compare.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &std::path::Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(j) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("compare.json"), j);
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DriveHealthPrefs {
    pub native_nvme: bool,
    pub temp_fahrenheit: bool,
    pub query_error_log: bool,
    pub query_fw_slots: bool,
    pub query_self_test: bool,
    pub query_identify_ns: bool,
    pub warn_temp_c: i32,
    pub crit_temp_c: i32,
    pub smartctl_fallback: bool,
}

impl Default for DriveHealthPrefs {
    fn default() -> Self {
        Self {
            native_nvme: true,
            temp_fahrenheit: false,
            query_error_log: true,
            query_fw_slots: true,
            query_self_test: true,
            query_identify_ns: true,
            warn_temp_c: 70,
            crit_temp_c: 80,
            smartctl_fallback: true,
        }
    }
}

impl DriveHealthPrefs {
    pub fn load(dir: &std::path::Path) -> Self {
        std::fs::read_to_string(dir.join("drive_health.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &std::path::Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(j) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("drive_health.json"), j);
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GitToolsPrefs {
    pub max_commits: usize,
    pub show_graph: bool,
    pub show_diff_stats: bool,
    pub show_untracked: bool,
    pub confirm_reset: bool,
}

impl Default for GitToolsPrefs {
    fn default() -> Self {
        Self {
            max_commits: 100,
            show_graph: true,
            show_diff_stats: true,
            show_untracked: false,
            confirm_reset: true,
        }
    }
}

impl GitToolsPrefs {
    pub fn load(dir: &std::path::Path) -> Self {
        std::fs::read_to_string(dir.join("git_tools.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &std::path::Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(j) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("git_tools.json"), j);
        }
    }
}

fn mini_toggle<F: Fn() + 'static>(id: &'static str, label: &'static str, on: bool, p: &Palette, on_click: F) -> AnyElement {
    h_flex()
        .id(id)
        .gap_2()
        .items_center()
        .cursor_pointer()
        .py_0p5()
        .on_click(move |_, window, cx| {
            on_click();
            window.refresh();
            cx.refresh_windows();
        })
        .child(
            div()
                .size(px(14.))
                .rounded(px(3.))
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .when(on, |d| d.bg(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(rgb(0xffffff))
                .when(on, |d| d.child("✓")),
        )
        .child(div().text_xs().text_color(p.text).child(label))
        .into_any_element()
}

pub fn compare_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir.as_deref().map(ComparePrefs::load).unwrap_or_default();
    let mk = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut ComparePrefs)| -> AnyElement {
        let d = cfg_dir.clone();
        mini_toggle(id, label, checked, p, move || {
            if let Some(dir) = &d {
                let mut c = ComparePrefs::load(dir);
                f(&mut c);
                c.save(dir);
            }
        })
    };
    let mut mode_row = h_flex().gap_1p5().flex_wrap();
    for (m, lbl) in [("text", "Text Diff"), ("hex", "Binary Hex"), ("image", "Image Info")] {
        let on = cfg.default_file_mode == m;
        let d = cfg_dir.clone();
        mode_row = mode_row.child(
            div()
                .id(("cmp-mode", m.len()))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(dir) = &d {
                        let mut c = ComparePrefs::load(dir);
                        c.default_file_mode = m.into();
                        c.save(dir);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(lbl),
        );
    }
    vec![
        info_card(
            p,
            "Folder & File Compare (VisualDiffer / WinMerge Reference)",
            "Dual aligned panes (Name | Size | Modified) with All / Only Mismatches / Only Matches / No Orphans / Only Orphans / Left Only / Right Only filters, color legend, and built-in File-to-File Text / Hex diff.".into(),
        ),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Comparison Rules (config\\compare.json)"))
            .child(mk("cmp-ws", "Ignore whitespace differences", cfg.ignore_whitespace, |c| c.ignore_whitespace = !c.ignore_whitespace))
            .child(mk("cmp-case", "Ignore letter case", cfg.ignore_case, |c| c.ignore_case = !c.ignore_case))
            .child(mk("cmp-eol", "Ignore line endings (CRLF vs LF)", cfg.ignore_eol, |c| c.ignore_eol = !c.ignore_eol))
            .child(mk("cmp-orph", "Show orphans by default", cfg.show_orphans, |c| c.show_orphans = !c.show_orphans))
            .child(div().pt_1().text_xs().text_color(p.text_secondary).child("Default File Diff Mode"))
            .child(mode_row)
            .into_any_element(),
    ]
}

pub fn drive_health_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir.as_deref().map(DriveHealthPrefs::load).unwrap_or_default();
    let mk = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut DriveHealthPrefs)| -> AnyElement {
        let d = cfg_dir.clone();
        mini_toggle(id, label, checked, p, move || {
            if let Some(dir) = &d {
                let mut c = DriveHealthPrefs::load(dir);
                f(&mut c);
                c.save(dir);
            }
        })
    };
    let mut warn_row = h_flex().gap_1p5().flex_wrap();
    for t in [60i32, 65, 70, 75, 80] {
        let on = cfg.warn_temp_c == t;
        let d = cfg_dir.clone();
        warn_row = warn_row.child(
            div()
                .id(("dh-warn", t as usize))
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(dir) = &d {
                        let mut c = DriveHealthPrefs::load(dir);
                        c.warn_temp_c = t;
                        c.save(dir);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(format!("{t}°C")),
        );
    }
    vec![
        info_card(
            p,
            "Pure-Rust NVMe Diagnostics (nvme-cli Reference)",
            "Built-in read-only NVMe queries via Windows IOCTL_STORAGE_QUERY_PROPERTY (zero-access handle, dwDesiredAccess = 0, no admin required). Destructive commands (format, sanitize, fw-download) are excluded.".into(),
        ),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("NVMe & SMART Options (config\\drive_health.json)"))
            .child(mk("dh-native", "Enable built-in pure-Rust NVMe IOCTL queries", cfg.native_nvme, |c| c.native_nvme = !c.native_nvme))
            .child(mk("dh-fah", "Display temperatures in Fahrenheit (°F)", cfg.temp_fahrenheit, |c| c.temp_fahrenheit = !c.temp_fahrenheit))
            .child(mk("dh-err", "Query NVMe Error Information Log (0x01)", cfg.query_error_log, |c| c.query_error_log = !c.query_error_log))
            .child(mk("dh-fw", "Query NVMe Firmware Slots Log (0x03)", cfg.query_fw_slots, |c| c.query_fw_slots = !c.query_fw_slots))
            .child(mk("dh-st", "Query NVMe Device Self-Test Log (0x06)", cfg.query_self_test, |c| c.query_self_test = !c.query_self_test))
            .child(mk("dh-ns", "Query NVMe Namespace / LBA Formats (CNS 0x00)", cfg.query_identify_ns, |c| c.query_identify_ns = !c.query_identify_ns))
            .child(mk("dh-sc", "Fall back to tools\\smartctl.exe for SATA / USB drives", cfg.smartctl_fallback, |c| c.smartctl_fallback = !c.smartctl_fallback))
            .child(div().pt_1().text_xs().text_color(p.text_secondary).child("Warning Temperature Highlight"))
            .child(warn_row)
            .into_any_element(),
    ]
}

pub fn font_viewer_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::font_config::FontViewerConfig::load)
        .unwrap_or_default();

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::font_config::FontViewerConfig)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, _, _| {
                if let Some(d) = &dir {
                    let mut c = rf_core::folderanalyze::font_config::FontViewerConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let mut sz_row = h_flex().gap_1p5().flex_wrap();
    for sz in [16u32, 24, 36, 48, 64, 72, 96] {
        let on = cfg.default_size_px == sz;
        let dir = cfg_dir.clone();
        sz_row = sz_row.child(
            div()
                .id(("fv-cfg-sz", sz as usize))
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    if let Some(d) = &dir {
                        let mut c = rf_core::folderanalyze::font_config::FontViewerConfig::load(d);
                        c.default_size_px = sz;
                        c.save(d);
                    }
                })
                .child(format!("{sz} px")),
        );
    }

    let mut tpl_row = h_flex().gap_1p5().flex_wrap();
    for (i, tpl) in rf_core::folderanalyze::font_config::FontTemplate::ALL.into_iter().enumerate() {
        let on = cfg.default_template == tpl;
        let dir = cfg_dir.clone();
        tpl_row = tpl_row.child(
            div()
                .id(("fv-cfg-tpl", i))
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    if let Some(d) = &dir {
                        let mut c = rf_core::folderanalyze::font_config::FontViewerConfig::load(d);
                        c.default_template = tpl;
                        c.save(d);
                    }
                })
                .child(tpl.label()),
        );
    }

    vec![
        info_card(
            p,
            "Font Viewer (OTF, TTF, TTC, WOFF, WOFF2)",
            format!("Double-clicking a font file opens it in a new tab with View font, Table of characters, and Info (OpenType features).\nConfig file: {}\\font_viewer.json", cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Behavior"))
            .child(toggle("fv-opt-dbl", "Open font files in a new tab on double-click", cfg.open_on_double_click, |c| c.open_on_double_click = !c.open_on_double_click))
            .child(toggle("fv-opt-hex", "Show Unicode hex code (U+XXXX) in character table", cfg.show_unicode_hex, |c| c.show_unicode_hex = !c.show_unicode_hex))
            .child(toggle("fv-opt-ot", "Show OpenType feature tags in Info tab", cfg.show_opentype_features, |c| c.show_opentype_features = !c.show_opentype_features))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Preview Size"))
            .child(sz_row)
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Text Template"))
            .child(tpl_row)
            .into_any_element(),
    ]
}

pub fn comic_viewer_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::media_config::ComicViewerConfig::load)
        .unwrap_or_default();

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::media_config::ComicViewerConfig)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, _, _| {
                if let Some(d) = &dir {
                    let mut c = rf_core::folderanalyze::media_config::ComicViewerConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let mut fit_row = h_flex().gap_1p5().flex_wrap();
    for (i, mode) in rf_core::folderanalyze::media_config::ComicFitMode::ALL.into_iter().enumerate() {
        let on = cfg.fit_mode == mode;
        let dir = cfg_dir.clone();
        fit_row = fit_row.child(
            div()
                .id(("cv-cfg-fit", i))
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    if let Some(d) = &dir {
                        let mut c = rf_core::folderanalyze::media_config::ComicViewerConfig::load(d);
                        c.fit_mode = mode;
                        c.save(d);
                    }
                })
                .child(mode.label()),
        );
    }

    vec![
        info_card(
            p,
            "Comic Viewer (CBZ, CBR, CB7, CBT)",
            format!("Opens comic archive containers in a dedicated tab with page navigation sidebar and fit controls. Supports all decoded image formats including PNG, JPG, WebP, APNG, AVIF, and JXL.\nConfig file: {}\\comic_viewer.json", cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Behavior"))
            .child(toggle("cv-opt-dbl", "Open comic files in a new tab on double-click", cfg.open_on_double_click, |c| c.open_on_double_click = !c.open_on_double_click))
            .child(toggle("cv-opt-sb", "Show left page navigation sidebar by default", cfg.show_page_sidebar, |c| c.show_page_sidebar = !c.show_page_sidebar))
            .child(toggle("cv-opt-nat", "Sort pages naturally (page2 before page10)", cfg.sort_pages_natural, |c| c.sort_pages_natural = !c.sort_pages_natural))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Fit Mode"))
            .child(fit_row)
            .into_any_element(),
    ]
}

pub fn epub_viewer_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::media_config::EpubViewerConfig::load)
        .unwrap_or_default();

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::media_config::EpubViewerConfig)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, _, _| {
                if let Some(d) = &dir {
                    let mut c = rf_core::folderanalyze::media_config::EpubViewerConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let mut sz_row = h_flex().gap_1p5().flex_wrap();
    for sz in [12u32, 14, 16, 18, 20, 24] {
        let on = cfg.font_size_px == sz;
        let dir = cfg_dir.clone();
        sz_row = sz_row.child(
            div()
                .id(("ep-cfg-sz", sz as usize))
                .px_2()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    if let Some(d) = &dir {
                        let mut c = rf_core::folderanalyze::media_config::EpubViewerConfig::load(d);
                        c.font_size_px = sz;
                        c.save(d);
                    }
                })
                .child(format!("{sz} px")),
        );
    }

    vec![
        info_card(
            p,
            "EPUB Reader",
            format!("Opens .epub ebooks in a dedicated reader tab with chapter navigation and portable bookmarks.\nConfig: {}\\epub_viewer.json · Bookmarks: {}\\epub_bookmarks.json", cfg_dir_text(), cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Behavior"))
            .child(toggle("ep-opt-dbl", "Open EPUB files in a new tab on double-click", cfg.open_on_double_click, |c| c.open_on_double_click = !c.open_on_double_click))
            .child(toggle("ep-opt-sb", "Show Table of Contents & Bookmarks sidebar by default", cfg.show_toc_sidebar, |c| c.show_toc_sidebar = !c.show_toc_sidebar))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Reading Font Size"))
            .child(sz_row)
            .into_any_element(),
    ]
}

pub fn image_viewer_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::media_config::ImageViewerConfig::load)
        .unwrap_or_default();

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut rf_core::folderanalyze::media_config::ImageViewerConfig)| -> AnyElement {
        let dir = cfg_dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = &dir {
                    let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .when(checked, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(checked, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
            .into_any_element()
    };

    let iv_pills = |id_pfx: &'static str, opts: &'static [usize], cur: usize, mutate: Box<dyn Fn(&mut rf_core::folderanalyze::media_config::ImageViewerConfig, usize) + 'static>| {
        let dir = cfg_dir.clone();
        let m_rc = std::rc::Rc::new(mutate);
        let mut row = h_flex().gap_1p5().flex_wrap();
        for (i, &val) in opts.iter().enumerate() {
            let on = cur == val;
            let dc = dir.clone();
            let mc = m_rc.clone();
            row = row.child(
                div()
                    .id((id_pfx, i))
                    .px_2p5()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.selection } else { p.pressed })
                    .text_xs()
                    .text_color(if on { p.text } else { p.text_secondary })
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        if let Some(d) = &dc {
                            let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                            mc(&mut c, val);
                            c.save(d);
                        }
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child(val.to_string()),
            );
        }
        row
    };

    let ext_dir = cfg_dir.clone();
    let clr_dir = cfg_dir.clone();
    let rst_dir = cfg_dir.clone();

    vec![
        info_card(
            p,
            "Image Viewer (PNG, APNG, JPG, WebP, AVIF, JXL, GIF, SVG, RAW…)",
            format!("By default, double-clicking an image opens it in an ImageGlass-style internal tab viewer with Prev/Next navigation, Fit/1:1/Zoom, checkerboard toggle, thumbnail gallery strip, metadata status bar, and animation playback.\nConfig file: {}\\image_viewer.json", cfg_dir_text()),
        ),
        v_flex()
            .p_3()
            .gap_1p5()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Behavior"))
            .child(toggle("iv-opt-int", "Open images in internal Image Viewer tab on double-click (off = external app)", cfg.open_in_internal_viewer, |c| c.open_in_internal_viewer = !c.open_in_internal_viewer))
            .child(toggle("iv-opt-anim", "Auto-play animations (APNG, animated WebP, GIF)", cfg.play_animations, |c| c.play_animations = !c.play_animations))
            .child(toggle("iv-opt-fit", "Fit images to window by default", cfg.default_fit, |c| c.default_fit = !c.default_fit))
            .child(toggle("iv-opt-wz", "Mouse wheel zooms image (off = navigates Prev/Next)", cfg.wheel_zoom, |c| c.wheel_zoom = !c.wheel_zoom))
            .child(toggle("iv-opt-lp", "Loop folder navigation (wrap from last image to first)", cfg.loop_folder, |c| c.loop_folder = !c.loop_folder))
            .child(toggle("iv-opt-ap", "Arrow / WASD keys pan image when zoomed in", cfg.arrow_pans_when_zoomed, |c| c.arrow_pans_when_zoomed = !c.arrow_pans_when_zoomed))
            .child(toggle("iv-opt-na", "Show floating ‹ / › edge navigation arrows on image", cfg.show_nav_arrows, |c| c.show_nav_arrows = !c.show_nav_arrows))
            .child(toggle("iv-opt-kz", "Keep zoom level when switching between images", cfg.keep_zoom_across_images, |c| c.keep_zoom_across_images = !c.keep_zoom_across_images))
            .child(toggle("iv-opt-mc", "Middle-click resets pan & fits image to window", cfg.middle_click_resets, |c| c.middle_click_resets = !c.middle_click_resets))
            .child(toggle("iv-opt-aloop", "Loop animated images (GIF, APNG, WebP, AVIF, JXL)", cfg.anim_loop, |c| c.anim_loop = !c.anim_loop))
            .child(toggle("iv-opt-exta", "Use tools\\ffmpeg.exe fallback for animated AVIF/JXL", cfg.allow_external_anim_decode, |c| c.allow_external_anim_decode = !c.allow_external_anim_decode))
            .child(toggle("iv-opt-mp", "Show Info / Metadata side panel by default", cfg.show_metadata_panel, |c| c.show_metadata_panel = !c.show_metadata_panel))
            .child(toggle("iv-opt-gps", "Show GPS coordinates in Metadata panel", cfg.metadata_show_gps, |c| c.metadata_show_gps = !c.metadata_show_gps))
            .child(toggle("iv-opt-ptx", "Show PNG embedded text chunks (tEXt/iTXt)", cfg.metadata_show_png_text, |c| c.metadata_show_png_text = !c.metadata_show_png_text))
            .child(toggle("iv-opt-rex", "Show raw EXIF tags in Metadata panel", cfg.metadata_show_raw_exif, |c| c.metadata_show_raw_exif = !c.metadata_show_raw_exif))
            .child(toggle("iv-opt-sbn", "Mouse Back / Forward side buttons navigate images", cfg.side_buttons_navigate, |c| c.side_buttons_navigate = !c.side_buttons_navigate))
            .child({
                use rf_core::folderanalyze::media_config::PanMode;
                let mut row = h_flex().gap_1p5().items_center().flex_wrap().pt_1().child(div().text_xs().text_color(p.text_secondary).child("Keyboard pan mode:"));
                for (i, pm) in PanMode::ALL.into_iter().enumerate() {
                    let on = cfg.pan_mode == pm;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("iv-pm", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                    c.pan_mode = pm;
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(pm.label()),
                    );
                }
                row
            })
            .child({
                use rf_core::folderanalyze::media_config::DblClickAction;
                let mut row = h_flex().gap_1p5().items_center().flex_wrap().pt_1().child(div().text_xs().text_color(p.text_secondary).child("Double-click action:"));
                for (i, da) in DblClickAction::ALL.into_iter().enumerate() {
                    let on = cfg.dbl_click_action == da;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("iv-dbl", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                    c.dbl_click_action = da;
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(da.label()),
                    );
                }
                row
            })
            .child({
                use rf_core::folderanalyze::media_config::WheelAction;
                let mut row = h_flex().gap_1p5().items_center().flex_wrap().pt_1().child(div().text_xs().text_color(p.text_secondary).child("Mouse wheel action:"));
                for (i, wa) in WheelAction::ALL.into_iter().enumerate() {
                    let on = cfg.wheel_action == wa;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("iv-whl", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                    c.wheel_action = wa;
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(wa.label()),
                    );
                }
                row
            })
            .child(div().text_xs().text_color(p.text_secondary).pt_1().child("Keyboard pan step (px):"))
            .child(iv_pills("iv-opt-ps", &[40, 60, 120], cfg.pan_step_px as usize, Box::new(|c, v| c.pan_step_px = v as u32)))
            .child({
                let mut row = h_flex().gap_1p5().items_center().flex_wrap().pt_1().child(div().text_xs().text_color(p.text_secondary).child("OCR language:"));
                for (i, (code, lbl)) in [("eng", "English (eng)"), ("jpn", "Japanese (jpn)"), ("chi_sim", "Chinese (chi_sim)"), ("ind", "Indonesian (ind)")].into_iter().enumerate() {
                    let on = cfg.ocr_lang == code;
                    let dir = cfg_dir.clone();
                    row = row.child(
                        div()
                            .id(("iv-ocr-l", i))
                            .px_2()
                            .py_0p5()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(if on { p.accent } else { p.divider })
                            .bg(if on { p.selection } else { p.pressed })
                            .text_xs()
                            .text_color(if on { p.text } else { p.text_secondary })
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir {
                                    let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                    c.ocr_lang = code.into();
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child(lbl),
                    );
                }
                row
            })
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Display & Gallery Strip"))
            .child(toggle("iv-opt-sb", "Show bottom metadata status bar (filename, pos, zoom, dims, size, format, date)", cfg.show_status_bar, |c| c.show_status_bar = !c.show_status_bar))
            .child(toggle("iv-opt-gal", "Show bottom thumbnail gallery strip (filmstrip)", cfg.show_gallery_strip, |c| c.show_gallery_strip = !c.show_gallery_strip))
            .child(toggle("iv-opt-chk", "Show checkerboard transparency background by default", cfg.show_checkerboard, |c| c.show_checkerboard = !c.show_checkerboard))
            .child(div().text_xs().text_color(p.text_secondary).child("Thumbnail size (px):"))
            .child(iv_pills("iv-opt-th", &[44, 56, 72, 88], cfg.gallery_thumb_size as usize, Box::new(|c, v| c.gallery_thumb_size = v as u32)))
            .child(div().text_xs().text_color(p.text_secondary).child("Gallery strip radius (images per side):"))
            .child(iv_pills("iv-opt-rad", &[6, 12, 20, 32], cfg.gallery_radius, Box::new(|c, v| c.gallery_radius = v)))
            .child(div().text_xs().text_color(p.text_secondary).child("Max decode resolution (px):"))
            .child(iv_pills("iv-opt-md", &[2048, 4096, 8192], cfg.max_decode_dim as usize, Box::new(|c, v| c.max_decode_dim = v as u32)))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("External App & Reset"))
            .child(div().text_xs().text_color(p.text_secondary).child(format!(
                "External viewer: {}",
                if cfg.external_app_path.trim().is_empty() {
                    "(System default app)".to_string()
                } else {
                    cfg.external_app_path.clone()
                }
            )))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("iv-opt-pick-exe")
                            .px_3()
                            .py_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.content_bg)
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some("Select external image viewer executable".into()),
                                });
                                let win = window.window_handle();
                                let d_async = ext_dir.clone();
                                cx.spawn(async move |cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await {
                                        if let Some(chosen) = paths.into_iter().next() {
                                            if let Some(d) = &d_async {
                                                let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                                c.external_app_path = chosen.to_string_lossy().into_owned();
                                                c.save(d);
                                            }
                                            let _ = cx.update_window(win, |_, w, cx| {
                                                w.refresh();
                                                cx.refresh_windows();
                                            });
                                        }
                                    }
                                })
                                .detach();
                            })
                            .child("Choose Executable…"),
                    )
                    .when(!cfg.external_app_path.trim().is_empty(), |d| {
                        d.child(
                            div()
                                .id("iv-opt-clr-exe")
                                .px_3()
                                .py_1()
                                .rounded(theme::RADIUS_SM)
                                .border_1()
                                .border_color(p.divider)
                                .bg(p.content_bg)
                                .text_xs()
                                .text_color(p.text_secondary)
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    if let Some(d) = &clr_dir {
                                        let mut c = rf_core::folderanalyze::media_config::ImageViewerConfig::load(d);
                                        c.external_app_path.clear();
                                        c.save(d);
                                    }
                                    window.refresh();
                                    cx.refresh_windows();
                                })
                                .child("Clear"),
                        )
                    })
                    .child(
                        div()
                            .id("iv-opt-reset")
                            .px_3()
                            .py_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.content_bg)
                            .text_xs()
                            .text_color(p.text_secondary)
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &rst_dir {
                                    rf_core::folderanalyze::media_config::ImageViewerConfig::default().save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("Reset Defaults"),
                    ),
            )
            .into_any_element(),
    ]
}

pub fn file_assoc_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir
        .as_deref()
        .map(rf_core::folderanalyze::file_assoc::FileAssocConfig::load)
        .unwrap_or_default();

    let dir_en = cfg_dir.clone();
    let en_toggle = h_flex()
        .id("fa-enable")
        .gap_2()
        .items_center()
        .cursor_pointer()
        .py_0p5()
        .on_click(move |_, window, cx| {
            if let Some(d) = &dir_en {
                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                c.enabled = !c.enabled;
                c.save(d);
            }
            window.refresh();
            cx.refresh_windows();
        })
        .child(
            div()
                .size(px(14.))
                .rounded(px(3.))
                .border_1()
                .border_color(if cfg.enabled { p.accent } else { p.divider })
                .when(cfg.enabled, |d| d.bg(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(rgb(0xffffff))
                .when(cfg.enabled, |d| d.child("✓")),
        )
        .child(div().text_xs().text_color(p.text).child("Enable Custom File Associations (override double-click app)"));

    let mut rules_list = v_flex().gap_1();
    for (i, rule) in cfg.rules.iter().enumerate() {
        let dir_t = cfg_dir.clone();
        let dir_u = cfg_dir.clone();
        let dir_dn = cfg_dir.clone();
        let dir_d = cfg_dir.clone();
        let is_hdr = rule.is_header();
        let can_up = i > 0;
        let can_dn = i + 1 < cfg.rules.len();
        rules_list = rules_list.child(
            h_flex()
                .id(("fa-r", i))
                .w_full()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .bg(if is_hdr { p.hover } else { p.pressed })
                .border_1()
                .border_color(p.divider)
                .when(!is_hdr, |d| {
                    d.child(
                        div()
                            .id(("fa-chk", i))
                            .size(px(14.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if rule.enabled { p.accent } else { p.divider })
                            .when(rule.enabled, |d| d.bg(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .when(rule.enabled, |d| d.child("✓"))
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir_t {
                                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                    if let Some(r) = c.rules.get_mut(i) {
                                        r.enabled = !r.enabled;
                                    }
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            }),
                    )
                })
                .child(
                    div()
                        .id(("fa-txt", i))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .text_xs()
                        .when(is_hdr, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(p.accent))
                        .when(!is_hdr, |d| d.font_family("Consolas").text_color(if rule.enabled { p.text } else { p.text_tertiary }))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .on_click({
                            let dir_e = cfg_dir.clone();
                            let initial = rule.display_line();
                            move |_, window, cx| {
                                let dir_s = dir_e.clone();
                                crate::prompt::show(
                                    "Edit File Association Line",
                                    Some("Format: +ext1;ext2>path\\to\\app.exe  or  ##Header##  (`+` = enabled)".into()),
                                    Some((initial.clone(), "+ext1;ext2>app.exe".into())),
                                    vec![
                                        crate::prompt::Button::cancel(),
                                        crate::prompt::Button::new("Save", crate::prompt::Kind::Primary, move |val, window, cx| {
                                            if let (Some(d), Some(line)) = (&dir_s, val) {
                                                if let Some(parsed) = rf_core::folderanalyze::file_assoc::AssocRule::parse_line(&line) {
                                                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                                    if i < c.rules.len() {
                                                        c.rules[i] = parsed;
                                                        c.save(d);
                                                    }
                                                }
                                            }
                                            window.refresh();
                                            cx.refresh_windows();
                                            Ok(())
                                        }),
                                    ],
                                    window,
                                    cx,
                                );
                            }
                        })
                        .child(rule.display_line()),
                )
                .when(can_up, |d| {
                    d.child(
                        div()
                            .id(("fa-up", i))
                            .px_1()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.text))
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir_u {
                                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                    if i > 0 && i < c.rules.len() {
                                        c.rules.swap(i - 1, i);
                                        c.save(d);
                                    }
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("↑"),
                    )
                })
                .when(can_dn, |d| {
                    d.child(
                        div()
                            .id(("fa-dn", i))
                            .px_1()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.text))
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir_dn {
                                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                    if i + 1 < c.rules.len() {
                                        c.rules.swap(i, i + 1);
                                        c.save(d);
                                    }
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("↓"),
                    )
                })
                .child(
                    div()
                        .id(("fa-del", i))
                        .px_1p5()
                        .py_0p5()
                        .rounded(theme::RADIUS_SM)
                        .text_xs()
                        .text_color(p.text_tertiary)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                        .on_click(move |_, window, cx| {
                            if let Some(d) = &dir_d {
                                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                if i < c.rules.len() {
                                    c.rules.remove(i);
                                }
                                c.save(d);
                            }
                            window.refresh();
                            cx.refresh_windows();
                        })
                        .child("×"),
                ),
        );
    }

    let action_btn = |id: &'static str, label: &'static str, primary: bool| {
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if primary { p.accent } else { p.divider })
            .bg(if primary { p.accent } else { p.pressed })
            .text_xs()
            .text_color(if primary { rgb(0xffffff).into() } else { p.text })
            .cursor_pointer()
            .hover(|s| if primary { s.opacity(0.9) } else { s.bg(p.hover) })
            .child(label)
    };

    let dir_paste = cfg_dir.clone();
    let dir_copy = cfg_dir.clone();
    let dir_open_txt = cfg_dir.clone();
    let dir_reload_txt = cfg_dir.clone();
    let dir_add = cfg_dir.clone();
    let dir_sort = cfg_dir.clone();
    let dir_clear = cfg_dir.clone();

    let dir_edit_all = cfg_dir.clone();
    let actions = h_flex()
        .gap_2()
        .flex_wrap()
        .child(action_btn("fa-edit-all", "Edit All Lines", true).on_click(move |_, window, cx| {
            let initial = dir_edit_all
                .as_deref()
                .map(|d| rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d).export_text())
                .unwrap_or_default();
            let dir_s = dir_edit_all.clone();
            crate::prompt::show_multiline(
                "Edit All File Associations (XYplorer format)",
                Some("One rule per line: `##Header##`, `+ext1;ext2>path\\to\\app.exe` (`+` = enabled), or `+|\"Label\" *>app.exe`.".into()),
                Some((initial, "##Common File##\n+txt>notepad.exe".into())),
                vec![
                    crate::prompt::Button::cancel(),
                    crate::prompt::Button::new("Save All", crate::prompt::Kind::Primary, move |val, window, cx| {
                        if let (Some(d), Some(text)) = (&dir_s, val) {
                            let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                            c.rules = text.lines().filter_map(rf_core::folderanalyze::file_assoc::AssocRule::parse_line).collect();
                            c.save(d);
                            let _ = std::fs::write(rf_core::folderanalyze::file_assoc::FileAssocConfig::txt_path(d), c.export_text());
                        }
                        window.refresh();
                        cx.refresh_windows();
                        Ok(())
                    }),
                ],
                window,
                cx,
            );
        }))
        .child(action_btn("fa-paste", "Paste Lines from Clipboard", false).on_click(move |_, window, cx| {
            if let (Some(d), Some(text)) = (&dir_paste, cx.read_from_clipboard().and_then(|item| item.text())) {
                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                c.import_text(&text);
                c.save(d);
                let _ = std::fs::write(rf_core::folderanalyze::file_assoc::FileAssocConfig::txt_path(d), c.export_text());
            }
            window.refresh();
            cx.refresh_windows();
        }))
        .child(action_btn("fa-edit-txt", "Open List (.txt)", false).on_click(move |_, _, _| {
            if let Some(d) = &dir_open_txt {
                let c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                let txt = rf_core::folderanalyze::file_assoc::FileAssocConfig::txt_path(d);
                let _ = std::fs::create_dir_all(d);
                let _ = std::fs::write(&txt, c.export_text());
                let _ = std::process::Command::new("notepad.exe").arg(&txt).spawn();
            }
        }))
        .child(action_btn("fa-reload-txt", "Reload from .txt", false).on_click(move |_, window, cx| {
            if let Some(d) = &dir_reload_txt {
                let txt = rf_core::folderanalyze::file_assoc::FileAssocConfig::txt_path(d);
                if let Ok(content) = std::fs::read_to_string(&txt) {
                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                    c.import_text(&content);
                    c.save(d);
                }
            }
            window.refresh();
            cx.refresh_windows();
        }))
        .child(action_btn("fa-copy", "Copy All", false).on_click(move |_, _, cx| {
            if let Some(d) = &dir_copy {
                let c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                cx.write_to_clipboard(ClipboardItem::new_string(c.export_text()));
            }
        }))
        .child(action_btn("fa-add", "+ Add Line", false).on_click(move |_, window, cx| {
            let dir_s = dir_add.clone();
            crate::prompt::show(
                "Add File Association Line",
                Some("Type a rule: `+ext1;ext2>path\\to\\app.exe` or `##Header##` (`+` = enabled).".into()),
                Some((String::new(), "+ttf;ttc;otf>C:\\Path\\To\\Viewer.exe".into())),
                vec![
                    crate::prompt::Button::cancel(),
                    crate::prompt::Button::new("Add", crate::prompt::Kind::Primary, move |val, window, cx| {
                        if let (Some(d), Some(line)) = (&dir_s, val) {
                            if let Some(parsed) = rf_core::folderanalyze::file_assoc::AssocRule::parse_line(&line) {
                                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                c.rules.push(parsed);
                                c.save(d);
                            }
                        }
                        window.refresh();
                        cx.refresh_windows();
                        Ok(())
                    }),
                ],
                window,
                cx,
            );
        }))
        .child(action_btn("fa-sort", "Sort A–Z", false).on_click(move |_, window, cx| {
            if let Some(d) = &dir_sort {
                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                c.rules.sort_by(|a, b| a.extensions.to_ascii_lowercase().cmp(&b.extensions.to_ascii_lowercase()));
                c.save(d);
            }
            window.refresh();
            cx.refresh_windows();
        }))
        .child(action_btn("fa-clear", "Clear", false).on_click(move |_, window, cx| {
            if let Some(d) = &dir_clear {
                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                c.rules.clear();
                c.save(d);
            }
            window.refresh();
            cx.refresh_windows();
        }));

    let mut icon_rows = v_flex().gap_1();
    if cfg.icon_rules.is_empty() {
        icon_rows = icon_rows.child(div().text_xs().text_color(p.text_tertiary).child("No custom extension icons configured yet. Format: ext>path\\to\\icon.ico (or .png / .exe)."));
    } else {
        for (ii, (ext_k, ico_v)) in cfg.icon_rules.iter().enumerate() {
            let ext_del = ext_k.clone();
            let dir_del = cfg_dir.clone();
            let ext_ed = ext_k.clone();
            let ico_ed = ico_v.clone();
            let dir_ed = cfg_dir.clone();
            icon_rows = icon_rows.child(
                h_flex()
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .bg(p.hover)
                    .border_1()
                    .border_color(p.divider)
                    .child(div().w(px(64.)).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(format!(".{ext_k}")))
                    .child(
                        div()
                            .id(("fa-ico-ed", ii))
                            .flex_1()
                            .min_w_0()
                            .font_family("Consolas")
                            .text_xs()
                            .text_color(p.text)
                            .cursor_pointer()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .on_click(move |_, window, cx| {
                                let dir_s = dir_ed.clone();
                                let initial = format!("{ext_ed}>{ico_ed}");
                                crate::prompt::show(
                                    "Edit Custom Extension Icon",
                                    Some("Format: ext>path\\to\\icon.ico (or .png / .exe).".into()),
                                    Some((initial, "otf>icons\\font.ico".into())),
                                    vec![
                                        crate::prompt::Button::cancel(),
                                        crate::prompt::Button::new("Save", crate::prompt::Kind::Primary, move |val, window, cx| {
                                            if let (Some(d), Some(line)) = (&dir_s, val) {
                                                if let Some((e, ip)) = line.split_once('>') {
                                                    let key = e.trim().trim_start_matches('.').to_ascii_lowercase();
                                                    let path = ip.trim().to_string();
                                                    if !key.is_empty() && !path.is_empty() {
                                                        let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                                        c.icon_rules.insert(key, path);
                                                        c.save(d);
                                                    }
                                                }
                                            }
                                            window.refresh();
                                            cx.refresh_windows();
                                            Ok(())
                                        }),
                                    ],
                                    window,
                                    cx,
                                );
                            })
                            .child(ico_v.clone()),
                    )
                    .child(
                        div()
                            .id(("fa-ico-del", ii))
                            .px_1p5()
                            .text_xs()
                            .text_color(p.text_tertiary)
                            .cursor_pointer()
                            .hover(|s| s.text_color(p.text))
                            .on_click(move |_, window, cx| {
                                if let Some(d) = &dir_del {
                                    let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                    c.icon_rules.remove(&ext_del);
                                    c.save(d);
                                }
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("×"),
                    ),
            );
        }
    }
    let dir_add_ico = cfg_dir.clone();

    vec![
        info_card(
            p,
            "Custom File Associations (XYplorer format)",
            format!(
                "Full support for `##Header##`, `+ext1;ext2>..\\..\\app.exe` (`+` = enabled), trailing `\\`, and `+|\"Label\" *>app.exe`.\nClick 'Edit All Lines' to paste/edit your entire list directly inside rustyfiles, or click any row to edit that line.\nStored in: {}\\file_associations.json ({} rules, {} icons)",
                cfg_dir_text(),
                cfg.rules.len(),
                cfg.icon_rules.len()
            ),
        ),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(en_toggle)
            .child(actions)
            .child(rules_list)
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Custom Extension Icons"))
                    .child(action_btn("fa-ico-add", "+ Add Icon", false).on_click(move |_, window, cx| {
                        let dir_s = dir_add_ico.clone();
                        crate::prompt::show(
                            "Add Custom Extension Icon",
                            Some("Format: ext>path\\to\\icon.ico (relative paths resolve against the app folder).".into()),
                            Some((String::new(), "otf;ttf>icons\\font.ico".into())),
                            vec![
                                crate::prompt::Button::cancel(),
                                crate::prompt::Button::new("Add", crate::prompt::Kind::Primary, move |val, window, cx| {
                                    if let (Some(d), Some(line)) = (&dir_s, val) {
                                        if let Some((exts, ip)) = line.split_once('>') {
                                            let path = ip.trim().to_string();
                                            if !path.is_empty() {
                                                let mut c = rf_core::folderanalyze::file_assoc::FileAssocConfig::load(d);
                                                for e in exts.split(';') {
                                                    let key = e.trim().trim_start_matches('.').to_ascii_lowercase();
                                                    if !key.is_empty() {
                                                        c.icon_rules.insert(key, path.clone());
                                                    }
                                                }
                                                c.save(d);
                                            }
                                        }
                                    }
                                    window.refresh();
                                    cx.refresh_windows();
                                    Ok(())
                                }),
                            ],
                            window,
                            cx,
                        );
                    })),
            )
            .child(icon_rows)
            .into_any_element(),
    ]
}

pub fn git_tools_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg_dir = crate::settings::app_dir();
    let cfg = cfg_dir.as_deref().map(GitToolsPrefs::load).unwrap_or_default();
    let mk = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut GitToolsPrefs)| -> AnyElement {
        let d = cfg_dir.clone();
        mini_toggle(id, label, checked, p, move || {
            if let Some(dir) = &d {
                let mut c = GitToolsPrefs::load(dir);
                f(&mut c);
                c.save(dir);
            }
        })
    };
    let mut lim_row = h_flex().gap_1p5().flex_wrap();
    for n in [50usize, 100, 250, 500] {
        let on = cfg.max_commits == n;
        let d = cfg_dir.clone();
        lim_row = lim_row.child(
            div()
                .id(("git-lim", n))
                .px_2()
                .py_0p5()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(dir) = &d {
                        let mut c = GitToolsPrefs::load(dir);
                        c.max_commits = n;
                        c.save(dir);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(format!("{n}")),
        );
    }
    vec![
        info_card(
            p,
            "Git Log & File History",
            "Right-click any folder inside a Git repository and choose 'Git Log / Graph' to open commit history with changed files and color-coded diffs in a new tab.\n\nRight-click any tracked file inside a Git repository and choose 'Git File History' to inspect its commit list, CHANGE / CONTENT view, and Reset to This Revision button.".to_string(),
        ),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.pressed)
            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Git Tools Options (config\\git_tools.json)"))
            .child(mk("git-graph", "Show branch graph column", cfg.show_graph, |c| c.show_graph = !c.show_graph))
            .child(mk("git-stats", "Show diff +/- stats per file", cfg.show_diff_stats, |c| c.show_diff_stats = !c.show_diff_stats))
            .child(mk("git-untrk", "Include untracked files in status", cfg.show_untracked, |c| c.show_untracked = !c.show_untracked))
            .child(mk("git-rst", "Confirm before resetting file to revision", cfg.confirm_reset, |c| c.confirm_reset = !c.confirm_reset))
            .child(div().pt_1().text_xs().text_color(p.text_secondary).child("Max Commits Loaded"))
            .child(lim_row)
            .into_any_element(),
    ]
}

fn tool_status(exe_name: &str) -> (&'static str, u32, String) {
    let tools_path = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("tools").join(exe_name)));
    if let Some(p) = &tools_path {
        if p.is_file() {
            return ("In tools\\", 0x3eb258, p.display().to_string());
        }
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(exe_name);
            if cand.is_file() {
                return ("On PATH", 0x3b8eea, cand.display().to_string());
            }
        }
    }
    (
        "Missing",
        0x888888,
        tools_path
            .map(|p| format!("Place at: {}", p.display()))
            .unwrap_or_else(|| format!("Place in tools\\{exe_name}")),
    )
}

fn open_url_in_browser(url: &'static str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = url;
    }
}

pub fn additional_tools_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let tools_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("tools")));
    let tools_dir_text = tools_dir
        .as_ref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "tools\\".into());

    let defs: [(&'static str, &'static str, &'static str, &'static str); 12] = [
        (
            "smartctl.exe",
            "SATA / USB HDD SMART attributes, Error Log & Temperature Log (GSmartControl / smartmontools).",
            "https://www.smartmontools.org/wiki/Download",
            "Download",
        ),
        (
            "git.exe",
            "Git Log / Graph and Git File History tabs with color-coded diffs and revision reset.",
            "https://git-scm.com/download/win",
            "Download",
        ),
        (
            "7z.exe",
            "Optional external 7-Zip CLI helper for extra archive formats.",
            "https://www.7-zip.org/download.html",
            "Download",
        ),
        (
            "ffmpeg.exe",
            "Optional media conversion and extended video/audio helper.",
            "https://www.gyan.dev/ffmpeg/builds/",
            "Download",
        ),
        (
            "rg.exe",
            "ripgrep — ultra-fast full-text content search with matching line snippets.",
            "https://github.com/BurntSushi/ripgrep/releases",
            "Download",
        ),
        (
            "fd.exe",
            "fd-find — fast streaming filename search fallback on non-indexed drives.",
            "https://github.com/sharkdp/fd/releases",
            "Download",
        ),
        (
            "yara.exe",
            "YARA — custom pattern/malware rule scanning inside Quick Triage.",
            "https://github.com/VirusTotal/yara/releases",
            "Download",
        ),
        (
            "uffs.exe",
            "UltraFastFileSearch — optional direct NTFS MFT CLI search helper (elevated).",
            "https://github.com/skyllc-ai/UltraFastFileSearch/releases",
            "Download",
        ),
        (
            "tv.exe",
            "Television — portable terminal fuzzy finder supporting custom TOML channels.",
            "https://github.com/alexpasmantier/television/releases",
            "Download",
        ),
        (
            "fselect.exe",
            "fselect — full SQL-like file query engine (EXIF, audio, hashes, GROUP BY, archives).",
            "https://github.com/jhspetersson/fselect/releases",
            "Download",
        ),
        (
            "pdftotext.exe",
            "Poppler / Xpdf pdftotext — layout-accurate PDF text extraction for Document Search.",
            "https://github.com/oschwartz10612/poppler-windows/releases",
            "Download",
        ),
        (
            "tesseract.exe",
            "Tesseract OCR — optional screenshot & scanned image text search in Document mode.",
            "https://github.com/UB-Mannheim/tesseract/wiki",
            "Download",
        ),
    ];

    let mut rows = v_flex().gap_2();
    for (i, (exe, desc, url, btn_lbl)) in defs.into_iter().enumerate() {
        let (badge, badge_hex, path_note) = tool_status(exe);
        rows = rows.child(
            h_flex()
                .id(("at-row", i))
                .w_full()
                .p_3()
                .gap_3()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(p.divider)
                .bg(p.pressed)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(exe))
                                .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(rgb(badge_hex)).child(badge)),
                        )
                        .child(div().text_xs().text_color(p.text_secondary).child(desc))
                        .child(div().text_xs().font_family("Consolas").text_color(p.text_tertiary).child(path_note)),
                )
                .child(
                    div()
                        .id(("at-dl", i))
                        .px_2p5()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.accent)
                        .text_xs()
                        .text_color(p.accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover))
                        .on_click(move |_, _, _| open_url_in_browser(url))
                        .child(btn_lbl),
                ),
        );
    }

    let td_open = tools_dir.clone();
    let header_actions = h_flex()
        .gap_2()
        .child(
            div()
                .id("at-open-dir")
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .bg(p.accent)
                .text_xs()
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .on_click(move |_, _, _| {
                    if let Some(d) = &td_open {
                        let _ = std::fs::create_dir_all(d);
                        let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                    }
                })
                .child("Open tools\\ folder"),
        )
        .child(
            div()
                .id("at-refresh")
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
                .on_click(|_, window, cx| {
                    window.refresh();
                    cx.refresh_windows();
                })
                .child("Refresh Status"),
        );

    vec![
        info_card(
            p,
            "Portable Mode & Shell Integration",
            format!(
                "Shell / File Explorer integration defaults are OFF (`catch_explorer_windows = false`, `dock_enabled = false`) so rustyfiles does not modify the Windows registry automatically.\nAll config files stay in `config\\` and optional helper executables live in:\n{tools_dir_text}"
            ),
        ),
        header_actions.into_any_element(),
        rows.into_any_element(),
    ]
}

pub fn batch_hash_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::hash_config::{BatchHashConfig, HashAlgo};
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(BatchHashConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| BatchHashConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\batch_hash.json".into());

    let mut algo_row = v_flex().gap_1p5();
    for cat in HashAlgo::CATEGORIES {
        let mut row = h_flex().gap_1p5().flex_wrap().items_center();
        row = row.child(div().w(px(76.)).flex_shrink_0().text_xs().font_weight(FontWeight::MEDIUM).text_color(p.text_tertiary).child(cat));
        for (i, a) in HashAlgo::ALL.into_iter().enumerate().filter(|(_, a)| a.category() == cat) {
            let on = cfg.is_enabled(a);
            let dir_c = dir.clone();
            row = row.child(
                div()
                    .id(("bh-set-alg", i))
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
                    .on_click(move |_, window, cx| {
                        if let Some(d) = dir_c.as_deref() {
                            let mut c = BatchHashConfig::load(d);
                            c.toggle_algo(a);
                            c.save(d);
                        }
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child(a.label()),
            );
        }
        algo_row = algo_row.child(row);
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut BatchHashConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = BatchHashConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Hash Methods"))
        .child(algo_row)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Advanced Options"))
        .child(toggle("bh-set-rec", "Recurse into subfolders", cfg.recursive_folders, |c| c.recursive_folders = !c.recursive_folders))
        .child(toggle("bh-set-hid", "Include hidden files & folders", cfg.include_hidden, |c| c.include_hidden = !c.include_hidden))
        .child(toggle("bh-set-sym", "Follow symlinks / junctions", cfg.follow_symlinks, |c| c.follow_symlinks = !c.follow_symlinks))
        .child(toggle("bh-set-up", "Uppercase hex output", cfg.uppercase, |c| c.uppercase = !c.uppercase))
        .child(toggle("bh-set-emp", "Skip empty (0-byte) files", cfg.skip_empty_files, |c| c.skip_empty_files = !c.skip_empty_files))
        .child(toggle("bh-set-rel", "Show relative paths", cfg.show_relative_paths, |c| c.show_relative_paths = !c.show_relative_paths))
        .child(toggle("bh-set-auto", "Auto-start hashing when tab opens", cfg.auto_start_on_open, |c| c.auto_start_on_open = !c.auto_start_on_open));

    vec![
        info_card(
            p,
            "Batch Hash",
            format!("Multi-file & folder hashing in a new tab with Pause/Cancel, verify-by-hash, and CSV/.sha256/.md5/.sfv export.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn time_attrs_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::time_attrs::{TimeAttrsConfig, TimeOpMode};
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(TimeAttrsConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| TimeAttrsConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\time_attrs.json".into());

    let mut modes = h_flex().gap_1p5().flex_wrap();
    for (i, m) in TimeOpMode::ALL.into_iter().enumerate() {
        let on = cfg.default_mode == m;
        let dir_c = dir.clone();
        modes = modes.child(
            div()
                .id(("ta-set-md", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = TimeAttrsConfig::load(d);
                        c.default_mode = m;
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(m.label()),
        );
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut TimeAttrsConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = TimeAttrsConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Operation Mode"))
        .child(modes)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Scope & Fields"))
        .child(toggle("ta-set-rec", "Change in all subfolders by default", cfg.recursive_subfolders, |c| c.recursive_subfolders = !c.recursive_subfolders))
        .child(toggle("ta-set-incf", "Include folders by default", cfg.include_folders, |c| c.include_folders = !c.include_folders))
        .child(toggle("ta-set-inch", "Include hidden items by default", cfg.include_hidden, |c| c.include_hidden = !c.include_hidden))
        .child(toggle("ta-set-fm", "Apply to Modified time by default", cfg.default_apply_modified, |c| c.default_apply_modified = !c.default_apply_modified))
        .child(toggle("ta-set-fc", "Apply to Created time by default", cfg.default_apply_created, |c| c.default_apply_created = !c.default_apply_created))
        .child(toggle("ta-set-fa", "Apply to Accessed time by default", cfg.default_apply_accessed, |c| c.default_apply_accessed = !c.default_apply_accessed));

    vec![
        info_card(
            p,
            "Timestamps & Attributes",
            format!("Batch set/shift timestamps, copy between Created/Modified/Accessed, read EXIF dates or filenames, and edit R/A/H/S attributes.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn perm_reporter_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::perm_config::PermReporterConfig;
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(PermReporterConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| PermReporterConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\permissions_reporter.json".into());

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut PermReporterConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = PermReporterConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Scan Options"))
        .child(toggle("pr-set-incf", "Inspect files (for File Owners & File Permissions tabs)", cfg.include_files, |c| c.include_files = !c.include_files))
        .child(toggle("pr-set-noninh", "Only list non-inheriting / differing files in File Permissions", cfg.only_non_inheriting_files, |c| c.only_non_inheriting_files = !c.only_non_inheriting_files))
        .child(toggle("pr-set-hid", "Include hidden files & folders", cfg.include_hidden, |c| c.include_hidden = !c.include_hidden))
        .child(toggle("pr-set-auto", "Auto-start scanning when tab opens", cfg.auto_start_on_open, |c| c.auto_start_on_open = !c.auto_start_on_open));

    vec![
        info_card(
            p,
            "Permissions Reporter",
            format!("NTFS ACL & Owner reporter with Folder Tree, Folder Permissions, File Permissions, File Owners, Share Permissions, and CSV export.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn folder_monitor_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::monitor_config::FolderMonitorConfig;
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(FolderMonitorConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| FolderMonitorConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\folder_monitor.json".into());

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut FolderMonitorConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = FolderMonitorConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Watch Options"))
        .child(toggle("fm-set-rec", "Watch subfolders recursively", cfg.recursive, |c| c.recursive = !c.recursive))
        .child(toggle("fm-set-auto", "Auto-start monitoring when tab opens", cfg.auto_start_on_open, |c| c.auto_start_on_open = !c.auto_start_on_open))
        .child(toggle("fm-set-hid", "Include hidden files & folders", cfg.include_hidden, |c| c.include_hidden = !c.include_hidden))
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Event Filters"))
        .child(toggle("fm-set-cr", "Created events", cfg.watch_create, |c| c.watch_create = !c.watch_create))
        .child(toggle("fm-set-mo", "Modified events", cfg.watch_modify, |c| c.watch_modify = !c.watch_modify))
        .child(toggle("fm-set-rm", "Removed events", cfg.watch_remove, |c| c.watch_remove = !c.watch_remove))
        .child(toggle("fm-set-rn", "Renamed events", cfg.watch_rename, |c| c.watch_rename = !c.watch_rename));

    vec![
        info_card(
            p,
            "Folder Monitor",
            format!("Live file-system watcher with event filters, multi-folder watch list, Start/Stop, and CSV export.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn report_export_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::report_export::{ExportFormat, HtmlTemplate, ReportExportConfig};
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(ReportExportConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| ReportExportConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\report_export.json".into());

    let mut fmt_row = h_flex().gap_1p5().flex_wrap();
    for (i, f) in ExportFormat::ALL.into_iter().enumerate() {
        let on = cfg.default_format == f;
        let dir_c = dir.clone();
        fmt_row = fmt_row.child(
            div()
                .id(("re-set-fmt", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = ReportExportConfig::load(d);
                        c.default_format = f;
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(f.label()),
        );
    }

    let mut tpl_row = h_flex().gap_1p5().flex_wrap();
    for (i, t) in HtmlTemplate::ALL.into_iter().enumerate() {
        let on = cfg.html_template == t;
        let dir_c = dir.clone();
        tpl_row = tpl_row.child(
            div()
                .id(("re-set-tpl", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = ReportExportConfig::load(d);
                        c.html_template = t;
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(t.label()),
        );
    }

    let mut delim_row = h_flex().gap_1p5();
    for (i, (val, lbl)) in [(",", "Comma (,)"), (";", "Semicolon (;)"), ("\t", "Tab (TSV)")].into_iter().enumerate() {
        let on = cfg.delimiter() == val;
        let dir_c = dir.clone();
        let val_s = val.to_string();
        delim_row = delim_row.child(
            div()
                .id(("re-set-del", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = ReportExportConfig::load(d);
                        c.csv_delimiter = val_s.clone();
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(lbl),
        );
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut ReportExportConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = ReportExportConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Export Format"))
        .child(fmt_row)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("HTML Report Template"))
        .child(tpl_row)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("CSV Delimiter"))
        .child(delim_row)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Report Structure & Sections"))
        .child(toggle("re-set-sum", "Include Summary section / sheet", cfg.include_summary, |c| c.include_summary = !c.include_summary))
        .child(toggle("re-set-spc", "Include Space Analysis section / sheet", cfg.include_space_analysis, |c| c.include_space_analysis = !c.include_space_analysis))
        .child(toggle("re-set-prm", "Include Permissions (ACL & Owner) section / sheet", cfg.include_permissions, |c| c.include_permissions = !c.include_permissions))
        .child(toggle("re-set-saf", "Include Safety column", cfg.include_safety_col, |c| c.include_safety_col = !c.include_safety_col))
        .child(toggle("re-set-all", "Include Allocated Size column", cfg.include_allocated_col, |c| c.include_allocated_col = !c.include_allocated_col))
        .child(toggle("re-set-ts", "Include generation timestamp", cfg.include_timestamps, |c| c.include_timestamps = !c.include_timestamps));

    vec![
        info_card(
            p,
            "Report Export",
            format!("Configure Disk Analyze report exports (CSV, XLSX, HTML templates, and PDF) including optional NTFS Permissions and Space Analysis sections.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn file_organizer_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::smart_organizer::{AiProvider, OrganizeMode, SmartOrganizerConfig};
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(SmartOrganizerConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| SmartOrganizerConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\smart_organizer.json".into());

    let mut modes = h_flex().gap_1p5().flex_wrap();
    for (i, m) in OrganizeMode::ALL.into_iter().enumerate() {
        let on = cfg.default_mode == m;
        let dir_c = dir.clone();
        modes = modes.child(
            div()
                .id(("so-set-md", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = SmartOrganizerConfig::load(d);
                        c.default_mode = m;
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(m.label()),
        );
    }

    let mut providers = h_flex().gap_1p5().flex_wrap();
    for (i, pr) in AiProvider::ALL.into_iter().enumerate() {
        let on = cfg.ai_provider == pr;
        let dir_c = dir.clone();
        providers = providers.child(
            div()
                .id(("so-set-pr", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = SmartOrganizerConfig::load(d);
                        c.ai_provider = pr;
                        c.ai_endpoint = pr.default_endpoint().into();
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(pr.label()),
        );
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut SmartOrganizerConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = SmartOrganizerConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Organize Mode"))
        .child(modes)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Scan Options"))
        .child(toggle("so-set-rec", "Recurse into subfolders", cfg.recursive, |c| c.recursive = !c.recursive))
        .child(toggle("so-set-hid", "Include hidden files & folders", cfg.include_hidden, |c| c.include_hidden = !c.include_hidden))
        .child(toggle("so-set-auto", "Auto-scan when tab opens", cfg.auto_scan_on_open, |c| c.auto_scan_on_open = !c.auto_scan_on_open))
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("AI Provider (Local LLM / API)"))
        .child(providers)
        .child(div().text_xs().text_color(p.text_secondary).child(format!("Endpoint: {}", cfg.ai_endpoint)))
        .child(div().text_xs().text_color(p.text_secondary).child(format!("Model: {} (edit endpoint / model / API key directly in smart_organizer.json)", cfg.ai_model)));

    vec![
        info_card(
            p,
            "File Organizer",
            format!("4-step organizer (Scan → Analyze → Review → Apply) with Tree View, Extension/Binary/Filename/Content-Aware/AI modes.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn split_combine_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::split_combine::SplitCombineConfig;
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(SplitCombineConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| SplitCombineConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\split_combine.json".into());

    let mut prefix_row = h_flex().gap_1p5().flex_wrap();
    for (i, (val, lbl)) in [("", "None"), ("part_", "part_"), ("split_", "split_"), ("chunk_", "chunk_")].into_iter().enumerate() {
        let on = cfg.split_prefix == val;
        let dir_c = dir.clone();
        let val_s = val.to_string();
        prefix_row = prefix_row.child(
            div()
                .id(("sc-set-pre", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = SplitCombineConfig::load(d);
                        c.split_prefix = val_s.clone();
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(lbl),
        );
    }

    let mut chunk_row = h_flex().gap_1p5().flex_wrap();
    for (i, (mb, lbl)) in [(10u64, "10 MB"), (50, "50 MB"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB"), (2048, "2 GB")].into_iter().enumerate() {
        let on = cfg.default_chunk_mb == mb;
        let dir_c = dir.clone();
        chunk_row = chunk_row.child(
            div()
                .id(("sc-set-mb", i))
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
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() {
                        let mut c = SplitCombineConfig::load(d);
                        c.default_chunk_mb = mb;
                        c.save(d);
                    }
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(lbl),
        );
    }

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut SplitCombineConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = SplitCombineConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let preview = cfg.part_filename("example.bin", 1);
    let combined = cfg.combined_filename(&preview);
    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Split File Prefix"))
        .child(prefix_row)
        .child(div().text_xs().text_color(p.text_tertiary).child(format!("Preview: example.bin → {preview} → {combined} (edit custom prefix in split_combine.json or inside the tab)")))
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Default Chunk Size"))
        .child(chunk_row)
        .child(div().pt_2().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Options"))
        .child(toggle("sc-set-rmp", "Remove prefix when combining files", cfg.remove_prefix_on_combine, |c| c.remove_prefix_on_combine = !c.remove_prefix_on_combine))
        .child(toggle("sc-set-dels", "Delete source file after split", cfg.delete_source_after_split, |c| c.delete_source_after_split = !c.delete_source_after_split))
        .child(toggle("sc-set-delp", "Delete part files after combine", cfg.delete_parts_after_combine, |c| c.delete_parts_after_combine = !c.delete_parts_after_combine));

    vec![
        info_card(
            p,
            "Split & Combine",
            format!("Stream-split large files with an optional prefix and recombine parts while automatically removing the prefix.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn ntfs_tools_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::ntfs_tools::NtfsToolsConfig;
    let dir = crate::settings::app_dir();
    let cfg = dir.as_deref().map(NtfsToolsConfig::load).unwrap_or_default();
    let path_note = dir
        .as_deref()
        .map(|d| NtfsToolsConfig::file_path(d).display().to_string())
        .unwrap_or_else(|| "config\\ntfs_tools.json".into());

    let toggle = |id: &'static str, label: &'static str, checked: bool, f: fn(&mut NtfsToolsConfig)| {
        let dir_c = dir.clone();
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() {
                    let mut c = NtfsToolsConfig::load(d);
                    f(&mut c);
                    c.save(d);
                }
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .w(px(16.))
                    .h(px(16.))
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if checked { p.accent } else { p.divider })
                    .bg(if checked { p.accent } else { p.pressed })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0x0b120e))
                    .child(if checked { "✓" } else { "" }),
            )
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let options_card = v_flex()
        .p_3()
        .gap_2()
        .rounded(theme::RADIUS_SM)
        .border_1()
        .border_color(p.divider)
        .bg(p.pressed)
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("ADS & Streams Options"))
        .child(toggle("nt-set-rec", "Scan subfolders recursively for ADS streams", cfg.recursive_streams, |c| c.recursive_streams = !c.recursive_streams))
        .child(toggle("nt-set-nd", "Hide default ::$DATA stream (show alternate streams only)", cfg.only_non_default_streams, |c| c.only_non_default_streams = !c.only_non_default_streams));

    vec![
        info_card(
            p,
            "NTFS Tools (Tier 1)",
            format!("Read-only Alternate Data Streams & Zone.Identifier inspector (+ Unblock), USN Change Journal viewer, and NTFS Volume Info.\nStored portably in: {path_note}"),
        ),
        options_card.into_any_element(),
    ]
}

pub fn glint_suite_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    use rf_core::folderanalyze::glint_tools::{
        ColorByMode, DiskAnalyzeUiConfig, FileLockerConfig, FolderSyncConfig, ForensicsConfig,
        SyncMode, TimeMachineConfig,
    };
    let dir = crate::settings::app_dir();
    let tm = dir.as_deref().map(TimeMachineConfig::load).unwrap_or_default();
    let fs = dir.as_deref().map(FolderSyncConfig::load).unwrap_or_default();
    let da = dir.as_deref().map(DiskAnalyzeUiConfig::load).unwrap_or_default();
    let fc = dir.as_deref().map(ForensicsConfig::load).unwrap_or_default();
    let fl = dir.as_deref().map(FileLockerConfig::load).unwrap_or_default();

    let card = |title: &'static str, note: &'static str| {
        v_flex().p_3().gap_2().rounded(theme::RADIUS_SM).border_1().border_color(p.divider).bg(p.pressed)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
            .child(div().text_xs().text_color(p.text_tertiary).child(note))
    };

    let chk_row = |id: &'static str, label: &'static str, checked: bool, on_toggle: Box<dyn Fn(&std::path::Path)>| {
        let dir_c = dir.clone();
        h_flex().id(id).gap_2().items_center().cursor_pointer().py_0p5()
            .on_click(move |_, window, cx| {
                if let Some(d) = dir_c.as_deref() { on_toggle(d); }
                window.refresh();
                cx.refresh_windows();
            })
            .child(div().w(px(16.)).h(px(16.)).rounded(theme::RADIUS_SM).border_1()
                .border_color(if checked { p.accent } else { p.divider })
                .bg(if checked { p.accent } else { p.pressed })
                .flex().items_center().justify_center().text_xs().text_color(rgb(0x0b120e))
                .child(if checked { "✓" } else { "" }))
            .child(div().text_sm().text_color(p.text).child(label))
    };

    let mut sync_pills = h_flex().gap_1p5().flex_wrap();
    for (i, m) in SyncMode::ALL.into_iter().enumerate() {
        let on = fs.default_mode == m;
        let dir_c = dir.clone();
        sync_pills = sync_pills.child(
            div().id(("gs-sy", i)).px_2p5().py_1().rounded(theme::RADIUS_SM).border_1()
                .border_color(if on { p.accent } else { p.divider }).bg(if on { p.selection } else { p.pressed })
                .text_xs().text_color(if on { p.text } else { p.text_secondary }).cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() { let mut c = FolderSyncConfig::load(d); c.default_mode = m; c.save(d); }
                    window.refresh(); cx.refresh_windows();
                })
                .child(m.label()),
        );
    }

    let mut color_pills = h_flex().gap_1p5().flex_wrap();
    for (i, m) in ColorByMode::ALL.into_iter().enumerate() {
        let on = da.color_by == m;
        let dir_c = dir.clone();
        color_pills = color_pills.child(
            div().id(("gs-cb", i)).px_2p5().py_1().rounded(theme::RADIUS_SM).border_1()
                .border_color(if on { p.accent } else { p.divider }).bg(if on { p.selection } else { p.pressed })
                .text_xs().text_color(if on { p.text } else { p.text_secondary }).cursor_pointer()
                .on_click(move |_, window, cx| {
                    if let Some(d) = dir_c.as_deref() { let mut c = DiskAnalyzeUiConfig::load(d); c.color_by = m; c.save(d); }
                    window.refresh(); cx.refresh_windows();
                })
                .child(m.label()),
        );
    }

    vec![
        card("Time Machine (VSS + USN)", "Stored in config\\time_machine.json")
            .child(chk_row("gs-tm-usn", "Show recent USN Journal events alongside snapshots", tm.show_usn_events, Box::new(|d| { let mut c = TimeMachineConfig::load(d); c.show_usn_events = !c.show_usn_events; c.save(d); })))
            .into_any_element(),
        card("Folder Compare & Sync", "Stored in config\\folder_sync.json")
            .child(sync_pills)
            .child(chk_row("gs-fs-cf", "Confirm before Mirror deletes extra files", fs.confirm_mirror_delete, Box::new(|d| { let mut c = FolderSyncConfig::load(d); c.confirm_mirror_delete = !c.confirm_mirror_delete; c.save(d); })))
            .child(chk_row("gs-fs-hd", "Skip hidden files during sync", fs.skip_hidden, Box::new(|d| { let mut c = FolderSyncConfig::load(d); c.skip_hidden = !c.skip_hidden; c.save(d); })))
            .into_any_element(),
        card("Disk Analyze (SpaceKnife Treemap UI)", "Stored in config\\disk_analyze_ui.json")
            .child(color_pills)
            .child(chk_row("gs-da-lv", "Live treemap redraw while scanning", da.live_treemap_updates, Box::new(|d| { let mut c = DiskAnalyzeUiConfig::load(d); c.live_treemap_updates = !c.live_treemap_updates; c.save(d); })))
            .child(chk_row("gs-da-hv", "Show rich hover-card inspector on treemap blocks", da.show_hover_card, Box::new(|d| { let mut c = DiskAnalyzeUiConfig::load(d); c.show_hover_card = !c.show_hover_card; c.save(d); })))
            .into_any_element(),
        card("Hex Viewer, Timeline & Quick Triage", "Stored in config\\forensics_tools.json")
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Hex bytes/row: {} · Min string length: {}", fc.hex_bytes_per_row, fc.triage_min_string_len)))
            .child(chk_row("gs-fc-usn", "Include USN Journal events in Timeline", fc.timeline_include_usn, Box::new(|d| { let mut c = ForensicsConfig::load(d); c.timeline_include_usn = !c.timeline_include_usn; c.save(d); })))
            .into_any_element(),
        card("File Locker / Process Unlocker", "Stored in config\\file_locker.json")
            .child(chk_row("gs-fl-cf", "Confirm before ending a locking process", fl.confirm_end_process, Box::new(|d| { let mut c = FileLockerConfig::load(d); c.confirm_end_process = !c.confirm_end_process; c.save(d); })))
            .child(chk_row("gs-fl-sy", "Show system processes in lock list", fl.show_system_processes, Box::new(|d| { let mut c = FileLockerConfig::load(d); c.show_system_processes = !c.show_system_processes; c.save(d); })))
            .child(chk_row("gs-fl-rb", "Allow Schedule Delete on Reboot option", fl.allow_delete_on_reboot, Box::new(|d| { let mut c = FileLockerConfig::load(d); c.allow_delete_on_reboot = !c.allow_delete_on_reboot; c.save(d); })))
            .into_any_element(),
    ]
}

pub fn load_doc_search_config() -> rf_core::folderanalyze::doc_search::DocSearchConfig {
    let Some(dir) = crate::settings::app_dir() else {
        return Default::default();
    };
    let path = dir.join("document_search.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_doc_search_config(cfg: &rf_core::folderanalyze::doc_search::DocSearchConfig) {
    if let Some(dir) = crate::settings::app_dir() {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(cfg) {
            let _ = std::fs::write(dir.join("document_search.json"), json);
        }
    }
}

pub(crate) fn doc_search_page(p: &Palette, _cx: &App) -> Vec<AnyElement> {
    let cfg = load_doc_search_config();
    let pdf_tool = rf_win::folderanalyze::ext_search::find_tool("pdftotext.exe").is_some();
    let ocr_tool = rf_win::folderanalyze::ext_search::find_tool("tesseract.exe").is_some();

    let toggle = |id: &'static str, label: &'static str, on: bool, mutate: Box<dyn Fn(&mut rf_core::folderanalyze::doc_search::DocSearchConfig) + 'static>| {
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                let mut c = load_doc_search_config();
                mutate(&mut c);
                save_doc_search_config(&c);
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .when(on, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(on, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
    };

    vec![
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.card_bg)
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child("Document Search Mode"))
            .child(div().text_xs().text_color(p.text_tertiary).child("Portable config stored in config\\document_search.json"))
            .child(toggle("ds-en", "Enable Document search mode in Advanced Search", cfg.enabled, Box::new(|c| c.enabled = !c.enabled)))
            .child(toggle("ds-cloud", "Skip cloud-only placeholders (OneDrive / Dropbox)", cfg.skip_cloud_placeholders, Box::new(|c| c.skip_cloud_placeholders = !c.skip_cloud_placeholders)))
            .child(div().text_xs().text_color(p.text_secondary).child(format!("Max file size: {} MB · Snippet length: {} chars", cfg.max_file_size_mb, cfg.max_snippet_chars)))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.card_bg)
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child("Document Formats"))
            .child(toggle("ds-pdf", "PDF documents (built-in fallback or pdftotext.exe)", cfg.index_pdf, Box::new(|c| c.index_pdf = !c.index_pdf)))
            .child(toggle("ds-off", "Microsoft Office (DOCX, XLSX, PPTX)", cfg.index_office, Box::new(|c| c.index_office = !c.index_office)))
            .child(toggle("ds-odf", "OpenDocument (ODT, ODS, ODP)", cfg.index_odf, Box::new(|c| c.index_odf = !c.index_odf)))
            .child(toggle("ds-epub", "EPUB eBooks", cfg.index_epub, Box::new(|c| c.index_epub = !c.index_epub)))
            .child(toggle("ds-html", "HTML, Markdown, TXT, CSV, RTF, Logs", cfg.index_html_md, Box::new(|c| c.index_html_md = !c.index_html_md)))
            .child(toggle("ds-code", "Source Code & Config files", cfg.index_text_code, Box::new(|c| c.index_text_code = !c.index_text_code)))
            .into_any_element(),
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.card_bg)
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child("OCR & Helper Status"))
            .child(toggle("ds-ocr", "Enable screenshot / scanned image OCR (requires tesseract.exe)", cfg.ocr_enabled, Box::new(|c| c.ocr_enabled = !c.ocr_enabled)))
            .child(div().text_xs().text_color(p.text_secondary).child(format!(
                "pdftotext.exe: {} · tesseract.exe: {} (lang: {})",
                if pdf_tool { "Detected" } else { "Not installed" },
                if ocr_tool { "Detected" } else { "Not installed" },
                cfg.ocr_lang
            )))
            .child(div().text_xs().text_color(p.text_tertiary).child("Place optional binaries inside <exe_dir>\\tools\\ (see Settings › Extra Feature › Additional Tools)."))
            .into_any_element(),
    ]
}

pub fn load_disk_usage_config() -> rf_core::folderanalyze::disk_usage_config::DiskUsageConfig {
    let Some(dir) = crate::settings::app_dir() else {
        return Default::default();
    };
    rf_core::folderanalyze::disk_usage_config::DiskUsageConfig::load(&dir)
}

pub fn save_disk_usage_config(cfg: &rf_core::folderanalyze::disk_usage_config::DiskUsageConfig) {
    if let Some(dir) = crate::settings::app_dir() {
        cfg.save(&dir);
    }
}

pub(crate) fn disk_usage_options_cards(p: &Palette, for_report_page: bool) -> Vec<AnyElement> {
    use rf_core::folderanalyze::disk_usage_config::{DefaultPieStyle, DefaultUsageView, DiskUsageConfig};
    let cfg = load_disk_usage_config();

    let usize_pills = |id_pfx: &'static str, opts: &'static [usize], cur: usize, mutate: Box<dyn Fn(&mut DiskUsageConfig, usize) + 'static>| {
        let m_rc = std::rc::Rc::new(mutate);
        let mut row = h_flex().gap_1p5().flex_wrap();
        for (i, &val) in opts.iter().enumerate() {
            let on = cur == val;
            let mc = m_rc.clone();
            row = row.child(
                div()
                    .id((id_pfx, i))
                    .px_2p5()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .bg(if on { p.selection } else { p.pressed })
                    .text_xs()
                    .text_color(if on { p.text } else { p.text_secondary })
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let mut c = load_disk_usage_config();
                        mc(&mut c, val);
                        save_disk_usage_config(&c);
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child(val.to_string()),
            );
        }
        row
    };

    let toggle = |id: &'static str, label: &'static str, on: bool, mutate: Box<dyn Fn(&mut DiskUsageConfig) + 'static>| {
        h_flex()
            .id(id)
            .gap_2()
            .items_center()
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                let mut c = load_disk_usage_config();
                mutate(&mut c);
                save_disk_usage_config(&c);
                window.refresh();
                cx.refresh_windows();
            })
            .child(
                div()
                    .size(px(14.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if on { p.accent } else { p.divider })
                    .when(on, |d| d.bg(p.accent))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(rgb(0xffffff))
                    .when(on, |d| d.child("✓")),
            )
            .child(div().text_xs().text_color(p.text).child(label))
    };

    let card = |title: &'static str| {
        v_flex()
            .p_3()
            .gap_2()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(p.divider)
            .bg(p.card_bg)
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).text_color(p.text).child(title))
    };

    let mut view_pills = h_flex().gap_1p5().flex_wrap();
    for (i, vm) in DefaultUsageView::ALL.into_iter().enumerate() {
        let on = cfg.default_usage_view == vm;
        view_pills = view_pills.child(
            div()
                .id(("du-opt-vw", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let mut c = load_disk_usage_config();
                    c.default_usage_view = vm;
                    save_disk_usage_config(&c);
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(vm.label()),
        );
    }

    let mut pie_pills = h_flex().gap_1p5().flex_wrap();
    for (i, ps) in DefaultPieStyle::ALL.into_iter().enumerate() {
        let on = cfg.default_pie_style == ps;
        pie_pills = pie_pills.child(
            div()
                .id(("du-opt-ps", i))
                .px_2p5()
                .py_1()
                .rounded(theme::RADIUS_SM)
                .border_1()
                .border_color(if on { p.accent } else { p.divider })
                .bg(if on { p.selection } else { p.pressed })
                .text_xs()
                .text_color(if on { p.text } else { p.text_secondary })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let mut c = load_disk_usage_config();
                    c.default_pie_style = ps;
                    save_disk_usage_config(&c);
                    window.refresh();
                    cx.refresh_windows();
                })
                .child(ps.label()),
        );
    }

    let report_limits_card = card("Report Limits (config\\disk_usage.json)")
        .child(div().text_xs().text_color(p.text_secondary).child("Max entries (rows) shown per report:"))
        .child(usize_pills("du-opt-rr", &[50, 100, 250, 500, 1000, 5000], cfg.report_max_rows, Box::new(|c, v| c.report_max_rows = v)))
        .child(div().text_xs().text_color(p.text_secondary).child("Max files scanned per report:"))
        .child(usize_pills("du-opt-rf", &[10_000, 40_000, 100_000, 250_000, 500_000], cfg.report_max_files, Box::new(|c, v| c.report_max_files = v)))
        .child(div().text_xs().text_color(p.text_secondary).child("Owner Files report sample limit:"))
        .child(usize_pills("du-opt-ow", &[500, 2_000, 5_000, 20_000], cfg.owner_sample_limit, Box::new(|c, v| c.owner_sample_limit = v)))
        .child(div().text_xs().text_color(p.text_secondary).child("Hidden Files report scan limit:"))
        .child(usize_pills("du-opt-hd", &[500, 1_000, 5_000, 20_000], cfg.hidden_scan_limit, Box::new(|c, v| c.hidden_scan_limit = v)))
        .into_any_element();

    let output_dir_card = card("Report Output Directory")
        .child(toggle("du-opt-ask", "Ask where to save each report (when unchecked, uses default directory below)", cfg.ask_report_save_path, Box::new(|c| c.ask_report_save_path = !c.ask_report_save_path)))
        .child(div().text_xs().text_color(p.text_secondary).child(format!(
            "Default directory: {}",
            if cfg.default_report_dir.trim().is_empty() {
                "<exe_dir>\\config\\exports\\".to_string()
            } else {
                cfg.default_report_dir.clone()
            }
        )))
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .id("du-opt-pick-dir")
                        .px_3()
                        .py_1()
                        .rounded(theme::RADIUS_SM)
                        .border_1()
                        .border_color(p.divider)
                        .bg(p.pressed)
                        .text_xs()
                        .text_color(p.text)
                        .cursor_pointer()
                        .on_click(|_, window, cx| {
                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("Select default report output directory".into()),
                            });
                            let win = window.window_handle();
                            cx.spawn(async move |cx| {
                                if let Ok(Ok(Some(paths))) = rx.await {
                                    if let Some(chosen) = paths.into_iter().next() {
                                        let mut c = load_disk_usage_config();
                                        c.default_report_dir = chosen.to_string_lossy().into_owned();
                                        save_disk_usage_config(&c);
                                        let _ = cx.update_window(win, |_, w, cx| {
                                            w.refresh();
                                            cx.refresh_windows();
                                        });
                                    }
                                }
                            })
                            .detach();
                        })
                        .child("Choose Folder…"),
                )
                .when(!cfg.default_report_dir.trim().is_empty(), |d| {
                    d.child(
                        div()
                            .id("du-opt-clr-dir")
                            .px_3()
                            .py_1()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .text_xs()
                            .text_color(p.text_secondary)
                            .cursor_pointer()
                            .on_click(|_, window, cx| {
                                let mut c = load_disk_usage_config();
                                c.default_report_dir.clear();
                                save_disk_usage_config(&c);
                                window.refresh();
                                cx.refresh_windows();
                            })
                            .child("Use Portable Default"),
                    )
                }),
        )
        .into_any_element();

    if for_report_page {
        return vec![report_limits_card, output_dir_card];
    }

    vec![
        card("List, Tree & Graph Limits")
            .child(div().text_xs().text_color(p.text_secondary).child("Details list max items:"))
            .child(usize_pills("du-opt-lm", &[200, 400, 1_000, 2_000, 5_000], cfg.list_max_items, Box::new(|c, v| c.list_max_items = v)))
            .child(div().text_xs().text_color(p.text_secondary).child("Tree view max rows:"))
            .child(usize_pills("du-opt-tm", &[500, 1_000, 2_500, 5_000, 10_000], cfg.tree_max_rows, Box::new(|c, v| c.tree_max_rows = v)))
            .child(div().text_xs().text_color(p.text_secondary).child("Bar Graph top items:"))
            .child(usize_pills("du-opt-bm", &[20, 40, 80, 150], cfg.bar_max_items, Box::new(|c, v| c.bar_max_items = v)))
            .child(div().text_xs().text_color(p.text_secondary).child("Classic Pie top slices:"))
            .child(usize_pills("du-opt-pm", &[6, 12, 20, 30], cfg.pie_max_slices, Box::new(|c, v| c.pie_max_slices = v)))
            .child(div().text_xs().text_color(p.text_secondary).child("Sunburst default ring depth:"))
            .child(usize_pills("du-opt-sd", &[2, 3, 4, 5, 6], cfg.sunburst_depth, Box::new(|c, v| c.sunburst_depth = v)))
            .into_any_element(),
        card("Defaults & Visuals")
            .child(div().text_xs().text_color(p.text_secondary).child("Default Details layout:"))
            .child(view_pills)
            .child(div().text_xs().text_color(p.text_secondary).child("Default Pie Graph chart:"))
            .child(pie_pills)
            .child(toggle("du-opt-od", "Default metric: Size on disk (allocated)", cfg.default_on_disk, Box::new(|c| c.default_on_disk = !c.default_on_disk)))
            .child(toggle("du-opt-an", "Animate Sunburst drill-in / drill-out", cfg.sunburst_animate, Box::new(|c| c.sunburst_animate = !c.sunburst_animate)))
            .child(toggle("du-opt-sb", "Always show scrollbars in Disk Usage lists", cfg.always_show_scrollbars, Box::new(|c| c.always_show_scrollbars = !c.always_show_scrollbars)))
            .child(
                div()
                    .id("du-opt-reset")
                    .mt_1()
                    .px_3()
                    .py_1()
                    .rounded(theme::RADIUS_SM)
                    .border_1()
                    .border_color(p.divider)
                    .bg(p.pressed)
                    .text_xs()
                    .text_color(p.text_secondary)
                    .cursor_pointer()
                    .on_click(|_, window, cx| {
                        save_disk_usage_config(&DiskUsageConfig::default());
                        window.refresh();
                        cx.refresh_windows();
                    })
                    .child("Reset Defaults"),
            )
            .into_any_element(),
    ]
}
