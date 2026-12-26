//! 4-step File Organizer tab (`ToolKind::FileOrganizer`):
//! `1. Scan` -> `2. Analyze` -> `3. Review` -> `4. Apply Changes`
//! Displays proposed folders in Tree View mode, supporting Extension, Binary,
//! Filename, Content-Aware (Docs, Images w/ visual analysis, Audio/Video), and AI (Local LLM / API).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_core::folderanalyze::smart_organizer::{OrganizeMode, SmartOrganizerConfig};
use rf_core::format;
use rf_win::folderanalyze::smart_organizer as win_org;

use crate::theme::{self, Palette};

thread_local! {
    static NEXT_INPUTS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

pub fn set_next_inputs(paths: Vec<PathBuf>) {
    NEXT_INPUTS.with(|c| *c.borrow_mut() = paths);
}

pub fn take_next_inputs() -> Vec<PathBuf> {
    NEXT_INPUTS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum OrgStep {
    #[default]
    Scan,
    Analyze,
    Review,
    Apply,
}

impl OrgStep {
    pub const ALL: [Self; 4] = [Self::Scan, Self::Analyze, Self::Review, Self::Apply];

    pub fn label(self) -> &'static str {
        match self {
            Self::Scan => "1. Scan",
            Self::Analyze => "2. Analyze",
            Self::Review => "3. Review",
            Self::Apply => "4. Apply Changes",
        }
    }
}

#[derive(Default)]
struct BgResult {
    done: bool,
    items: Vec<win_org::OrganizerItem>,
    notice: Option<String>,
}

pub struct SmartOrganizerState {
    pub target_root: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub step: OrgStep,
    pub mode: OrganizeMode,
    pub items: Vec<win_org::OrganizerItem>,
    pub expanded: HashSet<String>,
    pub busy: bool,
    pub notice: Option<String>,
    pub applied_summary: Option<(usize, usize, usize)>, // (moved, skipped, errors)
    config_dir: Option<PathBuf>,
    bg: Arc<Mutex<BgResult>>,
}

impl SmartOrganizerState {
    pub fn new(target: PathBuf, inputs: Vec<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let cfg = config_dir.as_deref().map(SmartOrganizerConfig::load).unwrap_or_default();
        let target_root = if target.is_dir() {
            target.clone()
        } else {
            target.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| target.clone())
        };
        let initial_inputs = if inputs.is_empty() { vec![target] } else { inputs };
        let mut this = Self {
            target_root,
            inputs: initial_inputs,
            step: OrgStep::Scan,
            mode: cfg.default_mode,
            items: Vec::new(),
            expanded: HashSet::new(),
            busy: false,
            notice: None,
            applied_summary: None,
            config_dir,
            bg: Arc::new(Mutex::new(BgResult::default())),
        };
        if cfg.auto_scan_on_open && !this.inputs.is_empty() {
            this.run_scan();
        }
        this
    }

    pub fn run_scan(&mut self) {
        let cfg = self.config_dir.as_deref().map(SmartOrganizerConfig::load).unwrap_or_default();
        self.items = win_org::scan_inputs(&self.inputs, cfg.recursive, cfg.include_hidden);
        self.applied_summary = None;
        self.notice = Some(format!("Scanned {} file(s). Choose a strategy and click Analyze.", self.items.len()));
        self.step = OrgStep::Analyze;
    }

    pub fn run_analyze(&mut self) {
        if self.items.is_empty() {
            self.run_scan();
        }
        if self.items.is_empty() {
            self.notice = Some("No files to analyze.".into());
            return;
        }
        let cfg = self.config_dir.as_deref().map(SmartOrganizerConfig::load).unwrap_or_default();
        let mode = self.mode;
        let mut items = self.items.clone();
        let bg = Arc::new(Mutex::new(BgResult::default()));
        self.bg = bg.clone();
        self.busy = true;
        self.applied_summary = None;
        self.notice = Some(format!("Analyzing {} file(s) with {}…", items.len(), mode.label()));

        std::thread::spawn(move || {
            let mut ai_note = None;
            if mode == OrganizeMode::ByAi {
                let mut ai_ok = 0usize;
                let mut ai_fail = 0usize;
                for it in &mut items {
                    win_org::analyze_item(it, OrganizeMode::ContentAware);
                    if ai_fail < 2 {
                        let summary = win_org::build_ai_summary(&it.path);
                        match call_ai_classify(&cfg, &summary) {
                            Ok(folder) => {
                                it.dest_folder = folder;
                                it.reason = format!("AI ({})", cfg.ai_model);
                                ai_ok += 1;
                            }
                            Err(e) => {
                                ai_fail += 1;
                                if ai_note.is_none() {
                                    ai_note = Some(format!("AI fallback to Content-Aware ({e})"));
                                }
                            }
                        }
                    }
                }
                if ai_ok > 0 && ai_note.is_none() {
                    ai_note = Some(format!("AI classified {ai_ok} file(s)."));
                }
            } else {
                for it in &mut items {
                    win_org::analyze_item(it, mode);
                }
                ai_note = Some(format!("Analyzed {} file(s) using {}. Review the proposed tree below.", items.len(), mode.label()));
            }
            if let Ok(mut b) = bg.lock() {
                b.items = items;
                b.notice = ai_note;
                b.done = true;
            }
        });
    }

    pub fn poll(&mut self) -> bool {
        if !self.busy {
            return false;
        }
        if let Ok(b) = self.bg.lock() {
            if b.done {
                self.items = b.items.clone();
                self.expanded = self.items.iter().map(|i| i.dest_folder.clone()).collect();
                self.notice = b.notice.clone();
                self.busy = false;
                self.step = OrgStep::Review;
                return false;
            }
        }
        true
    }

    pub fn apply_changes(&mut self) {
        let res = win_org::apply_moves(&mut self.items, &self.target_root);
        self.applied_summary = Some(res);
        self.notice = Some(format!("Applied: {} moved, {} skipped, {} error(s).", res.0, res.1, res.2));
        self.step = OrgStep::Apply;
    }

    pub fn grouped_tree(&self) -> BTreeMap<String, Vec<usize>> {
        let mut map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, it) in self.items.iter().enumerate() {
            map.entry(it.dest_folder.clone()).or_default().push(i);
        }
        map
    }
}

fn call_ai_classify(cfg: &SmartOrganizerConfig, summary: &str) -> Result<String, String> {
    let endpoint = if cfg.ai_endpoint.trim().is_empty() {
        cfg.ai_provider.default_endpoint()
    } else {
        cfg.ai_endpoint.trim()
    };
    let payload = serde_json::json!({
        "model": cfg.ai_model,
        "temperature": 0.1,
        "messages": [
            {
                "role": "system",
                "content": "Respond with ONLY a short relative folder path (e.g. Documents/Invoices or Images/Screenshots) with no quotes or explanation."
            },
            {
                "role": "user",
                "content": summary
            }
        ]
    });
    let mut req = ureq::post(endpoint).header("Content-Type", "application/json");
    if !cfg.ai_api_key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", cfg.ai_api_key.trim()));
    }
    let body = req
        .send(payload.to_string())
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let raw = v["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "missing choices[0].message.content".to_string())?;
    let clean = raw
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '/' | '\\'));
    if clean.is_empty() {
        Err("empty AI folder response".into())
    } else {
        Ok(clean.replace('\\', "/"))
    }
}

pub fn render_smart_organizer<V: 'static>(
    state: &SmartOrganizerState,
    p: &Palette,
    cx: &mut Context<V>,
    on_step: impl Fn(&mut V, OrgStep, &mut Context<V>) + 'static + Clone,
    on_mode: impl Fn(&mut V, OrganizeMode, &mut Context<V>) + 'static + Clone,
    on_scan: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_analyze: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_apply: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_files: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_add_folder: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_remove_input: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_clear_inputs: impl Fn(&mut V, &mut Context<V>) + 'static + Clone,
    on_toggle_folder: impl Fn(&mut V, String, &mut Context<V>) + 'static + Clone,
    on_toggle_item: impl Fn(&mut V, usize, &mut Context<V>) + 'static + Clone,
    on_approve_all: impl Fn(&mut V, bool, &mut Context<V>) + 'static + Clone,
) -> AnyElement {
    let pill = |id: (&'static str, usize), label: &'static str, active: bool| {
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if active { p.accent } else { p.divider })
            .bg(if active { p.selection } else { p.pressed })
            .text_xs()
            .text_color(if active { p.text } else { p.text_secondary })
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(label)
    };

    let btn = |id: &'static str, label: &'static str, primary: bool| {
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if primary { p.accent } else { p.divider })
            .bg(if primary { p.accent } else { p.pressed })
            .text_xs()
            .text_color(if primary { rgb(0x0b120e).into() } else { p.text })
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(label)
    };

    let mut step_bar = h_flex().flex_shrink_0().px_3().py_1p5().gap_1p5().items_center().border_b_1().border_color(p.divider);
    for (i, st) in OrgStep::ALL.into_iter().enumerate() {
        let cb = on_step.clone();
        step_bar = step_bar.child(
            pill(("so-st", i), st.label(), state.step == st)
                .on_click(cx.listener(move |v, _, _, cx| cb(v, st, cx))),
        );
    }
    step_bar = step_bar
        .child(div().flex_1())
        .child(div().text_xs().text_color(p.text_tertiary).child(format!("Target: {}", state.target_root.display())));

    let mut mode_bar = h_flex().flex_shrink_0().px_3().py_1p5().gap_1p5().flex_wrap().items_center().border_b_1().border_color(p.divider).bg(p.pressed);
    mode_bar = mode_bar.child(div().text_xs().text_color(p.text_secondary).child("Mode:"));
    for (i, m) in OrganizeMode::ALL.into_iter().enumerate() {
        let cb = on_mode.clone();
        mode_bar = mode_bar.child(
            pill(("so-md", i), m.label(), state.mode == m)
                .on_click(cx.listener(move |v, _, _, cx| cb(v, m, cx))),
        );
    }

    let body: AnyElement = match state.step {
        OrgStep::Scan => {
            let cb_af = on_add_files.clone();
            let cb_ad = on_add_folder.clone();
            let cb_cl = on_clear_inputs.clone();
            let cb_sc = on_scan.clone();
            let fl_scroll = ScrollHandle::new();
            let mut list = v_flex().id("so-fl").track_scroll(&fl_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            if state.inputs.is_empty() {
                list = list.child(div().text_sm().text_color(p.text_tertiary).child("No files or folders queued."));
            } else {
                for (i, path) in state.inputs.iter().enumerate() {
                    let cb_rm = on_remove_input.clone();
                    list = list.child(
                        h_flex()
                            .id(("so-in", i))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded(theme::RADIUS_SM)
                            .border_1()
                            .border_color(p.divider)
                            .bg(p.pressed)
                            .child(div().flex_1().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(path.to_string_lossy().into_owned()))
                            .child(div().id(("so-rm", i)).px_1p5().text_xs().text_color(p.text_tertiary).cursor_pointer().on_click(cx.listener(move |v, _, _, cx| cb_rm(v, i, cx))).child("×")),
                    );
                }
            }
            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_3()
                        .py_1p5()
                        .gap_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(btn("so-af", "+ Add Files", false).on_click(cx.listener(move |v, _, _, cx| cb_af(v, cx))))
                        .child(btn("so-ad", "+ Add Folder", false).on_click(cx.listener(move |v, _, _, cx| cb_ad(v, cx))))
                        .child(btn("so-cl", "Clear", false).on_click(cx.listener(move |v, _, _, cx| cb_cl(v, cx))))
                        .child(btn("so-sc", "Scan Files →", true).on_click(cx.listener(move |v, _, _, cx| cb_sc(v, cx)))),
                )
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(list).child(Scrollbar::vertical(&fl_scroll).id("so-fl-scroll").mode(ScrollbarMode::Always)))
                .into_any_element()
        }
        OrgStep::Analyze | OrgStep::Review => {
            let cb_an = on_analyze.clone();
            let cb_ap = on_apply.clone();
            let cb_all = on_approve_all.clone();
            let cb_none = on_approve_all.clone();
            let approved_cnt = state.items.iter().filter(|i| i.approved).count();
            let tree = state.grouped_tree();
            let tree_scroll = ScrollHandle::new();
            let mut tree_el = v_flex().id("so-tree").track_scroll(&tree_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            if tree.is_empty() {
                tree_el = tree_el.child(div().text_sm().text_color(p.text_tertiary).child("No scanned files yet. Click Scan Files first."));
            } else {
                for (gi, (folder, idxs)) in tree.into_iter().enumerate() {
                    let is_exp = state.expanded.contains(&folder);
                    let f_key = folder.clone();
                    let cb_tf = on_toggle_folder.clone();
                    tree_el = tree_el.child(
                        h_flex()
                            .id(("so-grp", gi))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded(theme::RADIUS_SM)
                            .bg(p.pressed)
                            .border_1()
                            .border_color(p.divider)
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| cb_tf(v, f_key.clone(), cx)))
                            .child(div().text_xs().text_color(p.text_tertiary).child(if is_exp { "▾" } else { "▸" }))
                            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(folder))
                            .child(div().text_xs().text_color(p.text_tertiary).child(format!("({} files)", idxs.len()))),
                    );
                    if is_exp {
                        for idx in idxs {
                            let it = &state.items[idx];
                            let cb_ti = on_toggle_item.clone();
                            let it_src = it.path.clone();
                            let it_dst = it.dest_folder.clone();
                            tree_el = tree_el.child(
                                h_flex()
                                    .id(("so-it", idx))
                                    .pl_6()
                                    .pr_2()
                                    .py_0p5()
                                    .gap_2()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.hover))
                                    .on_click(cx.listener(move |v, _, _, cx| cb_ti(v, idx, cx)))
                                    .on_mouse_down(MouseButton::Right, cx.listener(move |_, _: &MouseDownEvent, window, cx| {
                                        use crate::fluent_menu::{self, Item, Menu, MenuIcon};
                                        use gpui_kit::assets::IconName as L;
                                        let p_open = it_src.clone();
                                        let p_tab = it_src.clone();
                                        let p_cp = it_src.display().to_string();
                                        let p_dst = it_dst.clone();
                                        let items = vec![
                                            Item::action("Open Source", MenuIcon::Lucide(L::SquareArrowOutUpRight), move |_, _| {
                                                let _ = std::process::Command::new("explorer.exe").arg(&p_open).spawn();
                                            }),
                                            Item::action("Open Folder in New Tab", MenuIcon::Lucide(L::FolderOpen), move |window, cx| {
                                                crate::workspace::open_path_select_in_tab(p_tab.clone(), window, cx);
                                            }),
                                            Item::Separator,
                                            Item::action("Copy Source Path", MenuIcon::Lucide(L::Copy), move |_, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(p_cp.clone()));
                                            }),
                                            Item::action("Copy Target Folder", MenuIcon::Lucide(L::FileText), move |_, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(p_dst.clone()));
                                            }),
                                        ];
                                        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(14.))
                                            .h(px(14.))
                                            .rounded(theme::RADIUS_SM)
                                            .border_1()
                                            .border_color(if it.approved { p.accent } else { p.divider })
                                            .bg(if it.approved { p.accent } else { p.pressed })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(rgb(0x0b120e))
                                            .child(if it.approved { "✓" } else { "" }),
                                    )
                                    .child(div().flex_1().min_w_0().text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(it.name.clone()))
                                    .child(div().w(px(74.)).text_xs().text_color(p.text_tertiary).child(format::size(it.size)))
                                    .child(div().w(px(210.)).text_xs().text_color(p.text_secondary).overflow_hidden().whitespace_nowrap().child(it.reason.clone())),
                            );
                        }
                    }
                }
            }
            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .px_3()
                        .py_1p5()
                        .gap_1p5()
                        .border_b_1()
                        .border_color(p.divider)
                        .child(btn("so-an", if state.busy { "Analyzing…" } else { "Analyze" }, state.step == OrgStep::Analyze).on_click(cx.listener(move |v, _, _, cx| cb_an(v, cx))))
                        .child(btn("so-all", "Approve All", false).on_click(cx.listener(move |v, _, _, cx| cb_all(v, true, cx))))
                        .child(btn("so-non", "Approve None", false).on_click(cx.listener(move |v, _, _, cx| cb_none(v, false, cx))))
                        .child(div().flex_1())
                        .child({
                            let rows: Vec<(String, String, String)> = state.items.iter().map(|it| (it.path.display().to_string(), it.dest_folder.clone(), it.reason.clone())).collect();
                            let base_csv = state.inputs.first().and_then(|p| if p.is_dir() { Some(p.clone()) } else { p.parent().map(|x| x.to_path_buf()) });
                            div()
                                .id("so-exp-csv")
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
                                .on_click(cx.listener(move |_, _, _, _| {
                                    let esc = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
                                    let mut o = String::from("SourcePath,TargetFolder,Reason\n");
                                    for (s, d, r) in &rows {
                                        o.push_str(&format!("{},{},{}\n", esc(s), esc(d), esc(r)));
                                    }
                                    if let Some(dir) = &base_csv {
                                        let _ = std::fs::write(dir.join("file_organizer_plan.csv"), o);
                                    }
                                }))
                                .child("Export CSV")
                        })
                        .child(div().text_xs().text_color(p.text_secondary).child(format!("{approved_cnt} / {} approved", state.items.len())))
                        .child(btn("so-ap", "Apply Changes →", state.step == OrgStep::Review && approved_cnt > 0).on_click(cx.listener(move |v, _, _, cx| cb_ap(v, cx)))),
                )
                .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(tree_el).child(Scrollbar::vertical(&tree_scroll).id("so-tree-scroll").mode(ScrollbarMode::Always)))
                .into_any_element()
        }
        OrgStep::Apply => {
            let summary = match state.applied_summary {
                Some((m, sk, er)) => format!("Moved: {m} · Skipped: {sk} · Errors: {er}"),
                None => "Review your changes first, then click Apply Changes.".into(),
            };
            let res_scroll = ScrollHandle::new();
            let mut rows = v_flex().id("so-res").track_scroll(&res_scroll).size_full().overflow_hidden().overflow_y_scroll().p_3().gap_1();
            rows = rows.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(summary));
            for (i, it) in state.items.iter().enumerate() {
                if let Some(res) = &it.applied {
                    let (ok, msg) = match res {
                        Ok(dest) => (true, format!("→ {}", dest.display())),
                        Err(e) => (false, format!("Error: {e}")),
                    };
                    rows = rows.child(
                        h_flex()
                            .id(("so-ar", i))
                            .gap_2()
                            .px_2()
                            .py_0p5()
                            .border_b_1()
                            .border_color(p.divider)
                            .child(div().w(px(220.)).text_xs().text_color(p.text).overflow_hidden().whitespace_nowrap().child(it.name.clone()))
                            .child(div().flex_1().text_xs().text_color(if ok { rgb(0x22c55e) } else { rgb(0xef4444) }).overflow_hidden().whitespace_nowrap().child(msg)),
                    );
                }
            }
            div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(rows).child(Scrollbar::vertical(&res_scroll).id("so-res-scroll").mode(ScrollbarMode::Always)).into_any_element()
        }
    };

    v_flex()
        .size_full()
        .overflow_hidden()
        .child(step_bar)
        .child(mode_bar)
        .when_some(state.notice.clone(), |d, n| {
            d.child(div().flex_shrink_0().px_3().py_1().text_xs().text_color(p.accent).border_b_1().border_color(p.divider).child(n))
        })
        .child(body)
        .into_any_element()
}
