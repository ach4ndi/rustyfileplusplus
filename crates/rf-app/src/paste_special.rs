//! "Paste Special" submenu actions for the folder right-click menu.
//! Covers all requested operations except "Edit Clipboard...".

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use futures::channel::oneshot;
use gpui_kit::assets::IconName as L;
use gpui_kit::*;
use rf_win::fileops::Transfer;

use crate::fluent_menu::{Item, MenuIcon};
use crate::folder_view::FolderView;

#[derive(Clone)]
enum PrevClip {
    Files(Vec<PathBuf>, Transfer),
    Text(String),
}

static PREV_CLIP: Mutex<Option<PrevClip>> = Mutex::new(None);

fn save_prev(clip: PrevClip) {
    if !load_ps_prefs().keep_prev_snapshot {
        return;
    }
    if let Ok(mut g) = PREV_CLIP.lock() {
        *g = Some(clip);
    }
}

pub fn has_prev_clip() -> bool {
    PREV_CLIP.lock().map(|g| g.is_some()).unwrap_or(false)
}

fn icon(i: L) -> MenuIcon {
    MenuIcon::Lucide(i)
}

fn act(me: WeakEntity<FolderView>, f: impl Fn(&mut FolderView, &mut Window, &mut Context<FolderView>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window: &mut Window, cx: &mut App| {
        let _ = me.update(cx, |v, cx| f(v, window, cx));
    }
}

fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let cand = dir.join(name);
    if !cand.exists() {
        return cand;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    for i in 2..10_000 {
        let next = if ext.is_empty() { format!("{stem} ({i})") } else { format!("{stem} ({i}).{ext}") };
        let c = dir.join(next);
        if !c.exists() {
            return c;
        }
    }
    dir.join(format!("{stem} (copy)"))
}

fn copy_entry(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for ent in std::fs::read_dir(src)? {
            let ent = ent?;
            let child_dst = dst.join(ent.file_name());
            copy_entry(&ent.path(), &child_dst)?;
        }
        Ok(())
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
        Ok(())
    }
}

fn move_entry(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_entry(src, dst)?;
    if src.is_dir() {
        std::fs::remove_dir_all(src)
    } else {
        std::fs::remove_file(src)
    }
}

fn copy_folder_structure(src: &Path, dst: &Path) -> std::io::Result<()> {
    if !src.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dst)?;
    for ent in std::fs::read_dir(src)? {
        let ent = ent?;
        if ent.file_type()?.is_dir() {
            copy_folder_structure(&ent.path(), &dst.join(ent.file_name()))?;
        }
    }
    Ok(())
}

fn load_ps_prefs() -> rf_core::folderanalyze::clipboard_catcher::PasteSpecialPrefs {
    crate::settings::app_dir()
        .as_deref()
        .map(rf_core::folderanalyze::clipboard_catcher::PasteSpecialPrefs::load)
        .unwrap_or_default()
}

fn backup_name(path: &Path) -> String {
    let prefs = load_ps_prefs();
    let stamp = chrono_like_stamp(prefs.backup_readable_time);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.is_empty() {
        format!("{stem}.{stamp}")
    } else {
        format!("{stem}.{stamp}.{ext}")
    }
}

fn chrono_like_stamp(readable: bool) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if readable {
        rf_core::folderanalyze::clipboard_catcher::format_timestamp_readable(secs)
    } else {
        format!("{secs}")
    }
}

fn run_files_op(
    v: &mut FolderView,
    cx: &mut Context<FolderView>,
    label: &'static str,
    worker: impl FnOnce(Vec<PathBuf>, PathBuf) -> Result<(), String> + Send + 'static,
) {
    let Some(dir) = v.current_dir() else { return };
    if rf_win::ftp::is_remote(&dir) {
        return;
    }
    let (tx, rx) = oneshot::channel();
    rf_win::sta::run_clipboard(move |owner| {
        let _ = tx.send(rf_win::clipboard::get_files(owner).ok().flatten());
    });
    cx.spawn(async move |this, cx| {
        let Ok(Some((paths, _kind))) = rx.await else { return };
        let res = cx.background_spawn(async move { worker(paths, dir) }).await;
        if let Err(e) = res {
            log::warn!("{label}: {e}");
        }
        let _ = this.update(cx, |v, cx| v.refresh(cx));
    })
    .detach();
}

/// Builds the "Paste Special" submenu (pic 2, excluding "Edit Clipboard...").
pub(crate) fn menu_items(me: WeakEntity<FolderView>, _dir: &Path) -> Vec<Item> {
    let has_files = rf_win::clipboard::has_files();
    let has_media_or_text = rf_win::clipboard::has_picture_or_text();
    let has_prev = has_prev_clip();

    vec![
        // Group 1: New Subfolder / Path / As
        Item::action("Paste Here to New Subfolder…", icon(L::FolderPlus), act(me.clone(), |v, w, cx| {
            let Some(dir) = v.current_dir() else { return };
            let me2 = cx.entity().downgrade();
            crate::prompt::show(
                "Paste Here to New Subfolder",
                Some("Enter the new subfolder name to paste into:".into()),
                Some(("Pasted".into(), "Subfolder name".into())),
                vec![
                    crate::prompt::Button::new("Paste", crate::prompt::Kind::Primary, move |val, _, cx| {
                        let name = val.as_deref().unwrap_or("").trim();
                        if name.is_empty() {
                            return Err("Folder name cannot be empty.".into());
                        }
                        let sub = unique_dest(&dir, name);
                        if let Err(e) = std::fs::create_dir_all(&sub) {
                            return Err(format!("Could not create folder: {e}"));
                        }
                        let sub_c = sub.clone();
                        let me3 = me2.clone();
                        let (tx, rx) = oneshot::channel();
                        rf_win::sta::run_clipboard(move |owner| {
                            let _ = tx.send(rf_win::clipboard::get_files(owner).ok().flatten());
                        });
                        cx.spawn(async move |cx| {
                            if let Ok(Some((paths, kind))) = rx.await {
                                let _ = cx.background_spawn(async move {
                                    for src in paths {
                                        if let Some(nm) = src.file_name() {
                                            let dst = unique_dest(&sub_c, &nm.to_string_lossy());
                                            let _ = if kind == Transfer::Move { move_entry(&src, &dst) } else { copy_entry(&src, &dst) };
                                        }
                                    }
                                }).await;
                                let _ = me3.update(cx, |v, cx| v.refresh(cx));
                            }
                        }).detach();
                        Ok(())
                    }),
                    crate::prompt::Button::cancel(),
                ],
                w,
                cx,
            );
        }))
        .hint("Ctrl+Shift+V")
        .enabled(has_files),
        Item::action("Paste Here with Path…", icon(L::FolderTree), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_with_path", |paths, dir| {
                for src in paths {
                    let rel = src.to_string_lossy().replace(':', "").trim_start_matches(['\\', '/']).to_string();
                    let dst = dir.join(rel);
                    copy_entry(&src, &dst).map_err(|e| e.to_string())?;
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste Here As…", icon(L::FilePen), act(me.clone(), |v, w, cx| {
            let Some(dir) = v.current_dir() else { return };
            let me2 = cx.entity().downgrade();
            crate::prompt::show(
                "Paste Here As",
                Some("Enter a destination name (for single item) or prefix:".into()),
                Some(("".into(), "New name".into())),
                vec![
                    crate::prompt::Button::new("Paste", crate::prompt::Kind::Primary, move |val, _, cx| {
                        let new_name = val.as_deref().unwrap_or("").trim().to_string();
                        if new_name.is_empty() {
                            return Err("Name cannot be empty.".into());
                        }
                        let dir_c = dir.clone();
                        let me3 = me2.clone();
                        let (tx, rx) = oneshot::channel();
                        rf_win::sta::run_clipboard(move |owner| {
                            let _ = tx.send(rf_win::clipboard::get_files(owner).ok().flatten());
                        });
                        cx.spawn(async move |cx| {
                            if let Ok(Some((paths, kind))) = rx.await {
                                let _ = cx.background_spawn(async move {
                                    if paths.len() == 1 {
                                        let src = &paths[0];
                                        let dst = unique_dest(&dir_c, &new_name);
                                        let _ = if kind == Transfer::Move { move_entry(src, &dst) } else { copy_entry(src, &dst) };
                                    } else {
                                        for src in paths {
                                            if let Some(nm) = src.file_name() {
                                                let dst = unique_dest(&dir_c, &format!("{new_name}{}", nm.to_string_lossy()));
                                                let _ = if kind == Transfer::Move { move_entry(&src, &dst) } else { copy_entry(&src, &dst) };
                                            }
                                        }
                                    }
                                }).await;
                                let _ = me3.update(cx, |v, cx| v.refresh(cx));
                            }
                        }).detach();
                        Ok(())
                    }),
                    crate::prompt::Button::cancel(),
                ],
                w,
                cx,
            );
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 2: Force Move / Copy / Backup
        Item::action("Paste (Move)", icon(L::MoveRight), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_move", |paths, dir| {
                for src in paths {
                    if let Some(nm) = src.file_name() {
                        let dst = unique_dest(&dir, &nm.to_string_lossy());
                        move_entry(&src, &dst).map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste (Copy)", icon(L::Copy), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_copy", |paths, dir| {
                for src in paths {
                    if let Some(nm) = src.file_name() {
                        let dst = unique_dest(&dir, &nm.to_string_lossy());
                        copy_entry(&src, &dst).map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste (Backup)", icon(L::Archive), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_backup", |paths, dir| {
                for src in paths {
                    let bname = backup_name(&src);
                    let dst = unique_dest(&dir, &bname);
                    copy_entry(&src, &dst).map_err(|e| e.to_string())?;
                }
                Ok(())
            });
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 3: Links
        Item::action("Paste As Shortcut(s)", icon(L::ExternalLink), act(me.clone(), |v, w, cx| v.paste_shortcuts(w, cx)))
            .enabled(has_files),
        Item::action("Paste As Hard Link(s)", icon(L::Link2), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_hardlink", |paths, dir| {
                for src in paths {
                    if src.is_file() {
                        if let Some(nm) = src.file_name() {
                            let dst = unique_dest(&dir, &nm.to_string_lossy());
                            std::fs::hard_link(&src, &dst).map_err(|e| e.to_string())?;
                        }
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste As Symbolic Link(s)", icon(L::Link), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_symlink", |paths, dir| {
                for src in paths {
                    if let Some(nm) = src.file_name() {
                        let dst = unique_dest(&dir, &nm.to_string_lossy());
                        let r = if src.is_dir() {
                            std::os::windows::fs::symlink_dir(&src, &dst)
                        } else {
                            std::os::windows::fs::symlink_file(&src, &dst)
                        };
                        r.map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste As Junction(s)", icon(L::FolderSymlink), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_junction", |paths, dir| {
                for src in paths {
                    if src.is_dir() {
                        if let Some(nm) = src.file_name() {
                            let dst = unique_dest(&dir, &nm.to_string_lossy());
                            let status = std::process::Command::new("cmd")
                                .args(["/C", "mklink", "/J", &dst.to_string_lossy(), &src.to_string_lossy()])
                                .status()
                                .map_err(|e| e.to_string())?;
                            if !status.success() {
                                return Err(format!("mklink /J failed for {}", src.display()));
                            }
                        }
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 4: Extracted / Zipped
        Item::action("Paste Extracted", icon(L::FolderOutput), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_extracted", |paths, dir| {
                for src in paths {
                    if src.is_file() {
                        let _ = rf_archive::extract(&src, &dir, &mut |_| {}, &|| false);
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),
        Item::action("Paste Zipped", icon(L::FileArchive), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_zipped", |paths, dir| {
                let prefs = load_ps_prefs();
                let zip_name = if paths.len() == 1 {
                    let s = paths[0].file_stem().and_then(|n| n.to_str()).unwrap_or("archive");
                    format!("{s}.zip")
                } else if !prefs.zip_default_name.trim().is_empty() {
                    prefs.zip_default_name.trim().to_string()
                } else {
                    "Pasted.zip".into()
                };
                let dest = unique_dest(&dir, &zip_name);
                rf_archive::compress(&paths, &dest, rf_archive::Format::Zip, prefs.zip_level.min(9) as u32, &mut |_| {}, &|| false)
                    .map_err(|e| e.to_string())?;
                Ok(())
            });
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 5: Folder Structure
        Item::action("Paste Folder Structure", icon(L::ListTree), act(me.clone(), |v, _, cx| {
            run_files_op(v, cx, "paste_structure", |paths, dir| {
                for src in paths {
                    if src.is_dir() {
                        if let Some(nm) = src.file_name() {
                            let dst = unique_dest(&dir, &nm.to_string_lossy());
                            copy_folder_structure(&src, &dst).map_err(|e| e.to_string())?;
                        }
                    }
                }
                Ok(())
            });
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 6: Text / Image
        Item::action("Paste Text As Item(s)", icon(L::FileText), act(me.clone(), |v, _, cx| {
            let Some(dir) = v.current_dir() else { return };
            let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
            cx.spawn(async move |this, cx| {
                cx.background_spawn(async move {
                    for raw in text.lines() {
                        let line = raw.trim();
                        if line.is_empty() {
                            continue;
                        }
                        if line.ends_with('/') || line.ends_with('\\') {
                            let clean = line.trim_end_matches(['/', '\\']);
                            if !clean.is_empty() {
                                let _ = std::fs::create_dir_all(dir.join(clean));
                            }
                        } else {
                            let p = unique_dest(&dir, line);
                            if let Some(parent) = p.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::File::create(p);
                        }
                    }
                }).await;
                let _ = this.update(cx, |v, cx| v.refresh(cx));
            }).detach();
        }))
        .enabled(has_media_or_text),
        Item::action("Paste Text Into New File", icon(L::FilePlus), act(me.clone(), |v, w, cx| {
            let Some(dir) = v.current_dir() else { return };
            let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
            let prefs = load_ps_prefs();
            let prefix = if prefs.text_prefix.trim().is_empty() { "pasted" } else { prefs.text_prefix.trim() };
            let ext = prefs.normalized_text_ext().to_string();
            let default_fname = format!("{prefix}.{ext}");
            if prefs.text_prompt_name {
                let me2 = cx.entity().downgrade();
                let dir_c = dir.clone();
                crate::prompt::show(
                    "Paste Text Into New File",
                    Some("Enter filename for pasted text:".into()),
                    Some((default_fname.clone().into(), "Filename".into())),
                    vec![
                        crate::prompt::Button::new("Save", crate::prompt::Kind::Primary, move |val, _, cx| {
                            let name = val.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&default_fname).to_string();
                            let d = dir_c.clone();
                            let t = text.clone();
                            let me3 = me2.clone();
                            cx.spawn(async move |cx| {
                                cx.background_spawn(async move {
                                    let dst = unique_dest(&d, &name);
                                    let _ = std::fs::write(dst, t);
                                }).await;
                                let _ = me3.update(cx, |v, cx| v.refresh(cx));
                            }).detach();
                            Ok(())
                        }),
                        crate::prompt::Button::cancel(),
                    ],
                    w,
                    cx,
                );
            } else {
                cx.spawn(async move |this, cx| {
                    cx.background_spawn(async move {
                        let dst = unique_dest(&dir, &default_fname);
                        let _ = std::fs::write(dst, text);
                    }).await;
                    let _ = this.update(cx, |v, cx| v.refresh(cx));
                }).detach();
            }
        }))
        .hint("Ctrl+Alt+V")
        .enabled(has_media_or_text),
        Item::action("Paste Image Into New File", icon(L::Image), act(me.clone(), |v, w, cx| {
            let Some(dir) = v.current_dir() else { return };
            let prefs = load_ps_prefs();
            let ext = prefs.normalized_image_ext();
            let quality = prefs.image_quality.clamp(50, 100);
            let prefix = if prefs.image_prefix.trim().is_empty() { "pasted".to_string() } else { prefs.image_prefix.trim().to_string() };
            let default_fname = if prefs.image_timestamp_suffix {
                let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                format!("{prefix}_{}.{ext}", rf_core::folderanalyze::clipboard_catcher::format_timestamp_compact(secs))
            } else {
                format!("{prefix}.{ext}")
            };
            let save_img = move |dir: PathBuf, fname: String, content: rf_win::clipboard::Content| {
                let dst = unique_dest(&dir, &fname);
                let write_img = |dyn_img: image::DynamicImage| {
                    match ext {
                        "jpg" => {
                            let rgb = dyn_img.to_rgb8();
                            if let Ok(mut f) = std::fs::File::create(&dst) {
                                let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, quality);
                                let _ = enc.encode_image(&rgb);
                            }
                        }
                        "webp" => {
                            let _ = dyn_img.save_with_format(&dst, image::ImageFormat::WebP);
                        }
                        _ => {
                            let _ = dyn_img.save_with_format(&dst, image::ImageFormat::Png);
                        }
                    }
                };
                match content {
                    rf_win::clipboard::Content::Png(bytes) => {
                        if ext == "png" {
                            let _ = std::fs::write(dst, bytes);
                        } else if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                            write_img(dyn_img);
                        }
                    }
                    rf_win::clipboard::Content::Rgba { w, h, rgba } => {
                        if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                            write_img(image::DynamicImage::ImageRgba8(img));
                        }
                    }
                    rf_win::clipboard::Content::Text(_) => {}
                }
            };
            if prefs.image_prompt_name {
                let me2 = cx.entity().downgrade();
                let dir_c = dir.clone();
                crate::prompt::show(
                    "Paste Image Into New File",
                    Some("Enter filename for pasted image:".into()),
                    Some((default_fname.clone().into(), "Filename".into())),
                    vec![
                        crate::prompt::Button::new("Save", crate::prompt::Kind::Primary, move |val, _, cx| {
                            let name = val.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&default_fname).to_string();
                            let d = dir_c.clone();
                            let me3 = me2.clone();
                            let (tx, rx) = oneshot::channel();
                            rf_win::sta::run_clipboard(move |owner| {
                                let _ = tx.send(rf_win::clipboard::get_content(owner).ok().flatten());
                            });
                            cx.spawn(async move |cx| {
                                let Ok(Some(content)) = rx.await else { return };
                                cx.background_spawn(async move { save_img(d, name, content); }).await;
                                let _ = me3.update(cx, |v, cx| v.refresh(cx));
                            }).detach();
                            Ok(())
                        }),
                        crate::prompt::Button::cancel(),
                    ],
                    w,
                    cx,
                );
            } else {
                let (tx, rx) = oneshot::channel();
                rf_win::sta::run_clipboard(move |owner| {
                    let _ = tx.send(rf_win::clipboard::get_content(owner).ok().flatten());
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Some(content)) = rx.await else { return };
                    cx.background_spawn(async move { save_img(dir, default_fname, content); }).await;
                    let _ = this.update(cx, |v, cx| v.refresh(cx));
                }).detach();
            }
        }))
        .hint("Ctrl+Shift+Alt+V")
        .enabled(has_media_or_text),

        Item::Separator,

        // Group 7: Mark clipboard files as Cut / Copied
        Item::action("Mark Files in Clipboard as 'Cut'", icon(L::Scissors), act(me.clone(), |_, _, _| {
            rf_win::sta::run_clipboard(|owner| {
                if let Ok(Some((paths, kind))) = rf_win::clipboard::get_files(owner) {
                    save_prev(PrevClip::Files(paths.clone(), kind));
                    let _ = rf_win::clipboard::set_files(owner, &paths, Transfer::Move);
                }
            });
        }))
        .enabled(has_files),
        Item::action("Mark Files in Clipboard as 'Copied'", icon(L::Copy), act(me.clone(), |_, _, _| {
            rf_win::sta::run_clipboard(|owner| {
                if let Ok(Some((paths, kind))) = rf_win::clipboard::get_files(owner) {
                    save_prev(PrevClip::Files(paths.clone(), kind));
                    let _ = rf_win::clipboard::set_files(owner, &paths, Transfer::Copy);
                }
            });
        }))
        .enabled(has_files),

        Item::Separator,

        // Group 8: Restore Previous / Clear Clipboard (Edit Clipboard excluded per request)
        Item::action("Restore Previous Clipboard", icon(L::RotateCcw), act(me.clone(), |_, _, cx| {
            let prev = PREV_CLIP.lock().ok().and_then(|mut g| g.take());
            match prev {
                Some(PrevClip::Files(paths, kind)) => {
                    rf_win::sta::run_clipboard(move |owner| {
                        let _ = rf_win::clipboard::set_files(owner, &paths, kind);
                    });
                }
                Some(PrevClip::Text(text)) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                None => {}
            }
        }))
        .enabled(has_prev),
        Item::action("Clear Clipboard", icon(L::Trash), act(me, |_, _, cx| {
            let text_prev = cx.read_from_clipboard().and_then(|c| c.text());
            rf_win::sta::run_clipboard(move |owner| {
                if let Ok(Some((paths, kind))) = rf_win::clipboard::get_files(owner) {
                    save_prev(PrevClip::Files(paths, kind));
                } else if let Some(t) = text_prev {
                    save_prev(PrevClip::Text(t));
                }
                let _ = rf_win::clipboard::clear(owner);
            });
        })),
    ]
}
