//! Real-time folder watcher using `notify` for the Folder Monitor tab.
//! Always runs on a dedicated background thread and streams events via `mpsc`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rf_core::folderanalyze::monitor_config::FolderMonitorConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorEventKind {
    Created,
    Modified,
    Removed,
    Renamed,
    Other,
}

impl MonitorEventKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Created => "Created",
            Self::Modified => "Modified",
            Self::Removed => "Removed",
            Self::Renamed => "Renamed",
            Self::Other => "Other",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitorEvent {
    pub time: String,
    pub kind: MonitorEventKind,
    pub path: String,
}

pub struct MonitorHandle {
    stop: Arc<AtomicBool>,
    rx: Receiver<MonitorEvent>,
}

impl MonitorHandle {
    pub fn start(dirs: Vec<PathBuf>, cfg: FolderMonitorConfig) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let (tx, rx) = mpsc::channel::<MonitorEvent>();

        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher: RecommendedWatcher = notify::recommended_watcher(move |res| {
            let _ = raw_tx.send(res);
        })
        .map_err(|e| format!("Failed to create watcher: {e}"))?;

        let mode = if cfg.recursive { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
        let mut watched_any = false;
        for d in &dirs {
            if d.exists() {
                if watcher.watch(d, mode).is_ok() {
                    watched_any = true;
                }
            }
        }
        if !watched_any {
            return Err("No existing folders could be watched.".into());
        }

        std::thread::spawn(move || {
            let _watcher = watcher; // keep alive while running
            while !stop_bg.load(Ordering::Relaxed) {
                match raw_rx.recv_timeout(Duration::from_millis(150)) {
                    Ok(Ok(ev)) => {
                        let kind = match ev.kind {
                            EventKind::Create(_) => MonitorEventKind::Created,
                            EventKind::Modify(notify::event::ModifyKind::Name(_)) => MonitorEventKind::Renamed,
                            EventKind::Modify(_) => MonitorEventKind::Modified,
                            EventKind::Remove(_) => MonitorEventKind::Removed,
                            _ => MonitorEventKind::Other,
                        };
                        let keep = match kind {
                            MonitorEventKind::Created => cfg.watch_create,
                            MonitorEventKind::Modified => cfg.watch_modify,
                            MonitorEventKind::Removed => cfg.watch_remove,
                            MonitorEventKind::Renamed => cfg.watch_rename,
                            MonitorEventKind::Other => false,
                        };
                        if !keep {
                            continue;
                        }
                        let ts = chrono::Local::now().format("%H:%M:%S").to_string();
                        for p in ev.paths {
                            if !cfg.include_hidden {
                                if let Some(n) = p.file_name().map(|s| s.to_string_lossy()) {
                                    if n.starts_with('.') {
                                        continue;
                                    }
                                }
                            }
                            let _ = tx.send(MonitorEvent {
                                time: ts.clone(),
                                kind,
                                path: p.to_string_lossy().into_owned(),
                            });
                        }
                    }
                    Ok(Err(_)) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self { stop, rx })
    }

    pub fn drain(&self, out: &mut Vec<MonitorEvent>, max_events: usize) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            out.insert(0, ev);
            changed = true;
        }
        if out.len() > max_events {
            out.truncate(max_events);
        }
        changed
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for MonitorHandle {
    fn drop(&mut self) {
        self.stop();
    }
}
