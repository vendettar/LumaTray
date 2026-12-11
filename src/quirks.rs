use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Brightness mapping behavior for a physical monitor's DDC/CI VCP 0x10 register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BrightnessCurve {
    /// Standard monotonic mapping over `[min_raw, max_raw]`.
    /// When `max_raw` is 0, the monitor's live DDC/CI reported maximum is used.
    Standard {
        #[serde(default)]
        min_raw: u32,
        #[serde(default)]
        max_raw: u32,
    },
    /// Circular wraparound mapping for scaler firmware whose 0% starts at `zero_raw`
    /// and wraps modulo `modulus` through 0 up to `zero_raw - 1` (e.g. Realtek RTK1600:
    /// 84 -> 100 -> 0 -> 83 with modulus 101, zero_raw 84).
    WrapAround { modulus: u32, zero_raw: u32 },
}

impl Default for BrightnessCurve {
    fn default() -> Self {
        Self::Standard {
            min_raw: 0,
            max_raw: 0,
        }
    }
}

impl BrightnessCurve {
    /// Converts a logical brightness percentage `0..=100` to the raw VCP 0x10 value.
    pub fn logical_to_raw(&self, pct: u32, reported_max: u32) -> u32 {
        let pct = pct.min(100);
        match *self {
            Self::Standard { min_raw, max_raw } => {
                let hi = if max_raw > min_raw {
                    max_raw
                } else if reported_max > min_raw {
                    reported_max
                } else {
                    100
                };
                let span = (hi - min_raw) as f64;
                min_raw + ((pct as f64) * span / 100.0).round() as u32
            }
            Self::WrapAround { modulus, zero_raw } => {
                if modulus <= 1 {
                    return pct;
                }
                let scaled = if modulus == 101 {
                    pct
                } else {
                    ((pct as f64) * ((modulus - 1) as f64) / 100.0).round() as u32
                };
                (scaled + zero_raw) % modulus
            }
        }
    }

    /// Converts a raw VCP 0x10 value back into a logical percentage `0..=100`.
    pub fn raw_to_logical(&self, raw: u32, reported_max: u32) -> u32 {
        match *self {
            Self::Standard { min_raw, max_raw } => {
                let hi = if max_raw > min_raw {
                    max_raw
                } else if reported_max > min_raw {
                    reported_max
                } else {
                    100
                };
                let clamped = raw.clamp(min_raw, hi);
                let span = (hi - min_raw) as f64;
                (((clamped - min_raw) as f64) * 100.0 / span).round() as u32
            }
            Self::WrapAround { modulus, zero_raw } => {
                if modulus <= 1 {
                    return raw.min(100);
                }
                let r = raw % modulus;
                let unshifted = if r >= zero_raw {
                    r - zero_raw
                } else {
                    r + (modulus - zero_raw)
                };
                if modulus == 101 {
                    unshifted.min(100)
                } else {
                    ((unshifted as f64) * 100.0 / ((modulus - 1) as f64)).round() as u32
                }
            }
        }
    }

    pub fn is_quirk(&self) -> bool {
        matches!(self, Self::WrapAround { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorRule {
    /// Substring matched case-insensitively against the Win32 monitor DeviceID (e.g. "DISPLAY#RTK1600#").
    pub id_match: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub curve: BrightnessCurve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_step")]
    pub step_percent: i32,
    #[serde(default)]
    pub hotkey_enabled: bool,
    #[serde(default)]
    pub rules: Vec<MonitorRule>,
}

fn default_step() -> i32 {
    5
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            step_percent: 5,
            hotkey_enabled: true,
            rules: builtin_rules(),
        }
    }
}

/// Built-in hardware quirk rules applied automatically without external configuration.
pub fn builtin_rules() -> Vec<MonitorRule> {
    vec![MonitorRule {
        id_match: "DISPLAY#RTK1600#".to_string(),
        label: Some("RTK1600 (偏移校正)".to_string()),
        curve: BrightnessCurve::WrapAround {
            modulus: 101,
            zero_raw: 84,
        },
    }]
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("LumaTray").join("config.json"))
    }

    /// Loads config from `%APPDATA%\LumaTray\config.json` if present, merging built-in rules
    /// after any user-defined rules so custom overrides win while RTK1600 works zero-config.
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut cfg) => {
                if cfg.step_percent <= 0 || cfg.step_percent > 50 {
                    cfg.step_percent = 5;
                }
                for builtin in builtin_rules() {
                    let exists = cfg
                        .rules
                        .iter()
                        .any(|r| r.id_match.eq_ignore_ascii_case(&builtin.id_match));
                    if !exists {
                        cfg.rules.push(builtin);
                    }
                }
                cfg
            }
            Err(_) => Self::default(),
        }
    }

    /// Writes a default `%APPDATA%\LumaTray\config.json` if one does not already exist.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn ensure_default_file() {
        let Some(path) = Self::config_path() else {
            return;
        };
        if path.exists() {
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&Self::default()) {
            let _ = fs::write(path, json);
        }
    }

    /// Resolves the curve and optional badge label for a Win32 monitor DeviceID.
    pub fn resolve_monitor(&self, device_id: &str) -> (BrightnessCurve, Option<String>) {
        let upper = device_id.to_ascii_uppercase();
        for rule in &self.rules {
            if upper.contains(&rule.id_match.to_ascii_uppercase()) {
                return (rule.curve.clone(), rule.label.clone());
            }
        }
        (BrightnessCurve::default(), None)
    }
}

/// Extracts a concise display model token from a Win32 device interface path like
/// `\\?\DISPLAY#RTK1600#5&19e21fbe&0&UID516#{...}`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_edid_model(device_id: &str, fallback_desc: &str) -> String {
    if let Some(rest) = device_id.split('#').nth(1) {
        let trimmed = rest.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let fb = fallback_desc.trim();
    if fb.is_empty() {
        "DDC/CI Monitor".to_string()
    } else {
        fb.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtk1600_wraparound_roundtrip() {
        let cfg = AppConfig::default();
        let (curve, label) = cfg.resolve_monitor(
            r"\\?\DISPLAY#RTK1600#5&19e21fbe&0&UID516#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}",
        );
        assert!(curve.is_quirk());
        assert!(label.is_some());

        assert_eq!(curve.logical_to_raw(0, 100), 84);
        assert_eq!(curve.logical_to_raw(16, 100), 100);
        assert_eq!(curve.logical_to_raw(17, 100), 0);
        assert_eq!(curve.logical_to_raw(18, 100), 1);
        assert_eq!(curve.logical_to_raw(99, 100), 82);
        assert_eq!(curve.logical_to_raw(100, 100), 83);

        for pct in 0..=100 {
            let raw = curve.logical_to_raw(pct, 100);
            assert_eq!(curve.raw_to_logical(raw, 100), pct);
        }
    }

    #[test]
    fn normal_monitor_uses_standard_linear_curve() {
        let cfg = AppConfig::default();
        let (curve, label) = cfg.resolve_monitor(
            r"\\?\DISPLAY#DELA182#5&19e21fbe&0&UID516#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}",
        );
        assert!(!curve.is_quirk());
        assert!(label.is_none());
        assert_eq!(curve.logical_to_raw(0, 100), 0);
        assert_eq!(curve.logical_to_raw(50, 100), 50);
        assert_eq!(curve.logical_to_raw(100, 100), 100);
        assert_eq!(curve.raw_to_logical(50, 200), 25);
    }
}
