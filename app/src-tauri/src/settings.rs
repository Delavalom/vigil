//! User settings, saved as JSON next to the history database.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use vigil_history::AlertConfig;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Seconds between live samples: 1 (very often), 2 (often) or 5 (normally).
    pub update_interval_s: f64,
    pub history_days: f64,
    pub menu_bar_extra: bool,
    pub launch_at_login: bool,
    pub notifications: bool,
    /// Look for a new version on GitHub every few hours.
    pub auto_update: bool,
    pub alerts: AlertConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            update_interval_s: 2.0,
            history_days: 7.0,
            menu_bar_extra: true,
            launch_at_login: false,
            notifications: true,
            auto_update: true,
            alerts: AlertConfig::default(),
        }
    }
}

impl Settings {
    pub fn sanitized(mut self) -> Self {
        if ![1.0, 2.0, 5.0].contains(&self.update_interval_s) {
            self.update_interval_s = 2.0;
        }
        self.history_days = self.history_days.clamp(1.0, 30.0);
        // 0.1 saved the old default of 10^9 bytes, which the form showed as 0.93 GB.
        if self.alerts.leak_growth_bytes == 1_000_000_000 {
            self.alerts.leak_growth_bytes = 1 << 30;
        }
        self
    }
}

pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join("Library/Application Support/com.delavalom.vigil")
}

fn path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .unwrap_or_default()
        .sanitized()
}

pub fn save(s: &Settings) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    let tmp = path().with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(tmp, path())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_values_are_fixed() {
        let s = Settings { update_interval_s: 3.0, history_days: 900.0, ..Default::default() }.sanitized();
        assert_eq!(s.update_interval_s, 2.0);
        assert_eq!(s.history_days, 30.0);
        let parsed: Settings = serde_json::from_str(r#"{"updateIntervalS":5}"#).unwrap();
        assert_eq!(parsed.update_interval_s, 5.0);
        assert!(parsed.alerts.enabled);
        assert!(parsed.auto_update);
    }
}
