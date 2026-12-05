//! Small, dependency-free settings store.
//!
//! The app writes a single JSON file next to the platform's per-user config
//! directory so a restart resumes the same page, window mode, sampling cadence,
//! worker count and alert thresholds. Every field is optional on read: a missing
//! or corrupt file silently falls back to the built-in defaults, so a bad config
//! can never stop the app from starting.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Display unit for temperature readings across the UI.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TempUnit {
    #[serde(rename = "f")]
    Fahrenheit,
    #[serde(rename = "both")]
    Both,
    #[default]
    #[serde(rename = "c", other)]
    Celsius,
}

impl TempUnit {
    pub fn to_fahrenheit(c: f32) -> f32 {
        c * 9.0 / 5.0 + 32.0
    }

    pub fn format_reading(self, c: f32, with_unit: bool) -> String {
        match (self, with_unit) {
            (Self::Celsius, true) => format!("{c:.1} °C"),
            (Self::Celsius, false) => format!("{c:.1}"),
            (Self::Fahrenheit, true) => format!("{:.1} °F", Self::to_fahrenheit(c)),
            (Self::Fahrenheit, false) => format!("{:.1}", Self::to_fahrenheit(c)),
            (Self::Both, true) => format!("{c:.1} °C ({:.0} °F)", Self::to_fahrenheit(c)),
            (Self::Both, false) => format!("{c:.1}"),
        }
    }

    pub fn format_headline(self, c: f32) -> String {
        match self {
            Self::Celsius => format!("{c:.0} °C"),
            Self::Fahrenheit => format!("{:.0} °F", Self::to_fahrenheit(c)),
            Self::Both => format!("{c:.0} °C ({:.0}°F)", Self::to_fahrenheit(c)),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    #[serde(rename = "zh-Hant")]
    TraditionalChinese,
    #[serde(rename = "zh-Hans")]
    SimplifiedChinese,
    #[default]
    #[serde(rename = "en", other)]
    English,
}

impl Locale {
    pub const ALL: [Self; 3] = [
        Self::English,
        Self::TraditionalChinese,
        Self::SimplifiedChinese,
    ];

    pub fn text<'a>(self, english: &'a str, traditional: &'a str, simplified: &'a str) -> &'a str {
        match self {
            Self::English => english,
            Self::TraditionalChinese => traditional,
            Self::SimplifiedChinese => simplified,
        }
    }

    pub fn name(self) -> &'static str {
        self.text("English", "繁體中文", "简体中文")
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Self::English),
            "zh-hant" | "zh-tw" | "zh-hk" | "zh_tw" | "zh_hk" => Some(Self::TraditionalChinese),
            "zh-hans" | "zh-cn" | "zh_cn" => Some(Self::SimplifiedChinese),
            _ => None,
        }
    }
}

/// Which Overview sections are expanded. Every section can be folded away so a
/// smaller window can show the parts a person actually watches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct OverviewOpen {
    pub activity: bool,
    pub cores: bool,
    pub sensors: bool,
    pub graphics: bool,
    pub storage: bool,
    pub log: bool,
}

impl Default for OverviewOpen {
    fn default() -> Self {
        Self {
            // The first screen shows the live picture: load, liquid core tiles,
            // the chart and the hardware-grouped sensor tree.
            activity: true,
            cores: true,
            sensors: true,
            graphics: false,
            storage: false,
            log: false,
        }
    }
}

/// Everything worth remembering between runs. Kept deliberately small and
/// scalar so it can never hold a value that would be unsafe to restore.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Language-independent page identifier. Unknown identifiers fall back to Overview.
    pub page: String,
    /// Language used for navigation and the main application controls.
    pub locale: Locale,
    /// Compact narrow window mode (~440px wide) vs Expanded Workspace.
    pub compact_mode: bool,
    /// Last non-fullscreen expanded window dimensions (logical points).
    pub window_width: f32,
    pub window_height: f32,
    /// High-density telemetry mode vs calm default mode.
    pub pro_density: bool,
    /// Temperature display unit (`°C`, `°F`, or dual `°C (°F)`).
    pub temp_unit: TempUnit,
    /// Disable eased animations when enabled.
    pub reduce_motion: bool,
    /// Telemetry sampling interval in milliseconds.
    pub poll_ms: u64,
    pub libre_monitor_enabled: bool,
    pub libre_monitor_port: u16,
    pub hwinfo_gadget_enabled: bool,
    /// Worker threads for the software checks.
    pub workers: usize,
    /// Default duration for a timed check, in seconds.
    pub seconds: u64,
    /// Stress run mode: "timed", "continuous", or "passes".
    pub stress_mode: String,
    /// Target pass count when `stress_mode == "passes"`.
    pub stress_passes: u64,
    /// Default memory working set, in MiB.
    pub mib: usize,
    /// Disk scratch-file write cap, in MiB.
    pub disk_write_limit_mib: u64,
    /// Scratch directory used by the file I/O check.
    pub directory: String,
    /// Advisory alert threshold in Celsius.
    pub alert_celsius: f32,
    /// An empty key watches the hottest available temperature.
    pub alert_sensor_key: String,
    /// Seconds a reading must stay above the threshold before it fires.
    pub alert_hold_secs: u64,
    /// Opt-in: stop the software check when fresh samples meet the heat limit for the hold time.
    pub auto_stop_on_heat: bool,
    /// Sensor keys pinned to the Floating Monitor HUD.
    pub pinned_sensors: Vec<String>,
    /// Default export paths.
    pub history_path: String,
    pub log_path: String,
    pub sensor_log_path: String,
    pub report: String,
    /// Expanded/collapsed state of the Overview cards.
    pub overview: OverviewOpen,
}

impl Default for Settings {
    fn default() -> Self {
        let logical = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            page: "Overview".into(),
            locale: Locale::default(),
            compact_mode: true,
            window_width: 1120.0,
            window_height: 720.0,
            pro_density: false,
            temp_unit: TempUnit::default(),
            reduce_motion: false,
            poll_ms: 1000,
            libre_monitor_enabled: false,
            libre_monitor_port: 8085,
            hwinfo_gadget_enabled: false,
            workers: logical,
            seconds: 1800,
            stress_mode: "timed".into(),
            stress_passes: 4,
            mib: 256,
            disk_write_limit_mib: 256,
            directory: std::env::temp_dir().to_string_lossy().into_owned(),
            alert_celsius: 85.0,
            alert_sensor_key: String::new(),
            alert_hold_secs: 5,
            auto_stop_on_heat: false,
            pinned_sensors: Vec::new(),
            history_path: "monitor-hub-history.csv".into(),
            log_path: "monitor-hub-session.csv".into(),
            sensor_log_path: "monitor-hub-sensor.csv".into(),
            report: "monitor-hub-report.txt".into(),
            overview: OverviewOpen::default(),
        }
    }
}

impl Settings {
    /// Directory that holds the settings file for the current user.
    pub fn config_dir() -> Option<PathBuf> {
        Self::config_base().map(|base| base.join("monitor-hub"))
    }

    fn config_base() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("APPDATA").map(PathBuf::from)
        }
        #[cfg(not(target_os = "windows"))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                if !xdg.is_empty() {
                    return Some(PathBuf::from(xdg));
                }
            }
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
        }
    }

    /// Use legacy settings when no new file exists; never overwrite the old file.
    fn load_from(base: &std::path::Path) -> Self {
        let current = base.join("monitor-hub").join("settings.json");
        let text = match std::fs::read_to_string(current) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                std::fs::read_to_string(base.join("hardware-hub").join("settings.json"))
            }
            result => result,
        };
        text.ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Full path of the JSON settings file, if a config directory is known.
    pub fn path() -> Option<PathBuf> {
        Self::config_dir().map(|dir| dir.join("settings.json"))
    }

    /// Full path of the cached hardware inventory, which lets the next launch
    /// show the Details page before the slow OS collection finishes.
    pub fn inventory_path() -> Option<PathBuf> {
        Self::config_dir().map(|dir| dir.join("inventory.json"))
    }

    /// Read settings from disk. Any failure (missing file, bad JSON, no config
    /// directory) yields the defaults so startup is never blocked.
    pub fn load() -> Self {
        Self::config_base()
            .map(|base| Self::load_from(&base))
            .unwrap_or_default()
    }

    /// Write settings to disk, creating the config directory if needed. The
    /// write goes through a temporary file and an atomic rename so a crash
    /// mid-write cannot leave a truncated file behind.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "no config directory available".to_owned())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("serialise: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("replace {}: {e}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_legacy_settings_only_until_a_new_file_exists() {
        let base = std::env::temp_dir().join(format!(
            "monitor-hub-settings-migration-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let legacy = base.join("hardware-hub");
        let current = base.join("monitor-hub");
        for dir in [&legacy, &current] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let old_text = r#"{"report":"old-custom.txt"}"#;
        std::fs::write(legacy.join("settings.json"), old_text).unwrap();
        assert_eq!(Settings::load_from(&base).report, "old-custom.txt");
        std::fs::write(
            current.join("settings.json"),
            r#"{"report":"new-custom.txt"}"#,
        )
        .unwrap();
        assert_eq!(Settings::load_from(&base).report, "new-custom.txt");
        assert_eq!(
            std::fs::read_to_string(legacy.join("settings.json")).unwrap(),
            old_text
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert!(s.poll_ms >= 250);
        assert!(s.workers >= 1);
        assert!(s.alert_celsius > 0.0);
        assert!(!s.page.is_empty());
        assert!(s.compact_mode);
        assert!(!s.auto_stop_on_heat);
        assert!(s.window_width >= 880.0 && s.window_height >= 560.0);
    }

    #[test]
    fn missing_fields_fall_back() {
        // An older or hand-edited file that only carries a few keys still loads.
        let partial = r#"{"page":"CPU","poll_ms":500}"#;
        let s: Settings = serde_json::from_str(partial).unwrap();
        assert_eq!(s.page, "CPU");
        assert_eq!(s.locale, Locale::English);
        assert_eq!(s.poll_ms, 500);
        assert_eq!(s.workers, Settings::default().workers);
        assert_eq!(s.window_width, Settings::default().window_width);
        assert_eq!(s.stress_mode, "timed");
        assert!(s.alert_sensor_key.is_empty());
    }

    #[test]
    fn roundtrips_through_json() {
        let s = Settings {
            page: "Reports".into(),
            locale: Locale::TraditionalChinese,
            compact_mode: true,
            window_width: 440.0,
            window_height: 700.0,
            pro_density: false,
            poll_ms: 750,
            alert_celsius: 90.0,
            alert_sensor_key: "TZ01".into(),
            stress_mode: "continuous".into(),
            pinned_sensors: vec!["TZ01".into()],
            ..Settings::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""locale":"zh-Hant""#));
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn unknown_locale_falls_back_without_resetting_other_settings() {
        let settings: Settings =
            serde_json::from_str(r#"{"locale":"future","page":"CPU"}"#).unwrap();
        assert_eq!(settings.locale, Locale::English);
        assert_eq!(settings.page, "CPU");
    }

    #[test]
    fn temp_unit_formats_celsius_fahrenheit_and_dual_and_roundtrips() {
        assert_eq!(TempUnit::Celsius.format_reading(50.0, true), "50.0 °C");
        assert_eq!(TempUnit::Fahrenheit.format_reading(50.0, true), "122.0 °F");
        assert_eq!(
            TempUnit::Both.format_reading(50.0, true),
            "50.0 °C (122 °F)"
        );
        let s = Settings {
            temp_unit: TempUnit::Both,
            ..Settings::default()
        };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.temp_unit, TempUnit::Both);
    }
}
