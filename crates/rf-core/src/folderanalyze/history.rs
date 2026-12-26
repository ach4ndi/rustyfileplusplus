//! Portable drive usage history and "full in X days" forecast
//! (stored in `<exe_dir>\config\disk_history.json`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

const MAX_SAMPLES: usize = 365;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DriveSample {
    pub epoch_secs: i64,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DiskHistory {
    pub drives: BTreeMap<String, Vec<DriveSample>>,
}

#[derive(Clone, Debug)]
pub struct DriveForecast {
    pub delta_used_bytes: i64,
    pub days_until_full: Option<u64>,
    pub sample_count: usize,
}

impl DiskHistory {
    pub fn load(config_dir: &Path) -> Self {
        let p = config_dir.join("disk_history.json");
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        let p = config_dir.join("disk_history.json");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }

    pub fn record(&mut self, letter: &str, total: u64, free: u64) -> bool {
        if total == 0 {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let key = letter.to_uppercase();
        let list = self.drives.entry(key).or_default();
        let should_add = match list.last() {
            None => true,
            Some(last) => (now - last.epoch_secs) >= 600 || last.free_bytes.abs_diff(free) >= (50 << 20),
        };
        if should_add {
            list.push(DriveSample {
                epoch_secs: now,
                total_bytes: total,
                free_bytes: free,
            });
            if list.len() > MAX_SAMPLES {
                let drop_n = list.len() - MAX_SAMPLES;
                list.drain(0..drop_n);
            }
            return true;
        }
        false
    }

    pub fn forecast(&self, letter: &str) -> Option<DriveForecast> {
        let list = self.drives.get(&letter.to_uppercase())?;
        if list.len() < 2 {
            return Some(DriveForecast {
                delta_used_bytes: 0,
                days_until_full: None,
                sample_count: list.len(),
            });
        }
        let first = list.first()?;
        let last = list.last()?;
        let first_used = first.total_bytes.saturating_sub(first.free_bytes) as i64;
        let last_used = last.total_bytes.saturating_sub(last.free_bytes) as i64;
        let delta = last_used - first_used;
        let elapsed_days = (last.epoch_secs - first.epoch_secs).max(1) as f64 / 86_400.0;
        let days_until_full = if delta > 0 && elapsed_days >= 0.01 {
            let per_day = delta as f64 / elapsed_days;
            if per_day > 1024.0 {
                Some((last.free_bytes as f64 / per_day).ceil() as u64)
            } else {
                None
            }
        } else {
            None
        };
        Some(DriveForecast {
            delta_used_bytes: delta,
            days_until_full,
            sample_count: list.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_forecast_work() {
        let mut h = DiskHistory::default();
        assert!(h.forecast("C:").is_none());
        let list = h.drives.entry("C:".into()).or_default();
        list.push(DriveSample { epoch_secs: 0, total_bytes: 1_000_000_000, free_bytes: 500_000_000 });
        list.push(DriveSample { epoch_secs: 86_400 * 5, total_bytes: 1_000_000_000, free_bytes: 400_000_000 });
        let fc = h.forecast("C:").unwrap();
        assert_eq!(fc.sample_count, 2);
        assert_eq!(fc.delta_used_bytes, 100_000_000);
        assert_eq!(fc.days_until_full, Some(20));
    }
}
