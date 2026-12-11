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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
    pub canonical: String,
    pub display: String,
}

fn key_name_from_vk(vk: u32) -> Option<(&'static str, &'static str)> {
    match vk {
        0x26 => Some(("Up", "↑")),
        0x28 => Some(("Down", "↓")),
        0x25 => Some(("Left", "←")),
        0x27 => Some(("Right", "→")),
        0x21 => Some(("PageUp", "PgUp")),
        0x22 => Some(("PageDown", "PgDn")),
        0x24 => Some(("Home", "Home")),
        0x23 => Some(("End", "End")),
        0x2D => Some(("Insert", "Ins")),
        0x2E => Some(("Delete", "Del")),
        0x20 => Some(("Space", "Space")),
        0xBB => Some(("=", "=")),
        0xBD => Some(("-", "-")),
        0xDB => Some(("[", "[")),
        0xDD => Some(("]", "]")),
        0xBC => Some((",", ",")),
        0xBE => Some((".", ".")),
        0x6B => Some(("NumpadAdd", "Num+")),
        0x6D => Some(("NumpadSubtract", "Num-")),
        0x41 => Some(("A", "A")),
        0x42 => Some(("B", "B")),
        0x43 => Some(("C", "C")),
        0x44 => Some(("D", "D")),
        0x45 => Some(("E", "E")),
        0x46 => Some(("F", "F")),
        0x47 => Some(("G", "G")),
        0x48 => Some(("H", "H")),
        0x49 => Some(("I", "I")),
        0x4A => Some(("J", "J")),
        0x4B => Some(("K", "K")),
        0x4C => Some(("L", "L")),
        0x4D => Some(("M", "M")),
        0x4E => Some(("N", "N")),
        0x4F => Some(("O", "O")),
        0x50 => Some(("P", "P")),
        0x51 => Some(("Q", "Q")),
        0x52 => Some(("R", "R")),
        0x53 => Some(("S", "S")),
        0x54 => Some(("T", "T")),
        0x55 => Some(("U", "U")),
        0x56 => Some(("V", "V")),
        0x57 => Some(("W", "W")),
        0x58 => Some(("X", "X")),
        0x59 => Some(("Y", "Y")),
        0x5A => Some(("Z", "Z")),
        0x30 => Some(("0", "0")),
        0x31 => Some(("1", "1")),
        0x32 => Some(("2", "2")),
        0x33 => Some(("3", "3")),
        0x34 => Some(("4", "4")),
        0x35 => Some(("5", "5")),
        0x36 => Some(("6", "6")),
        0x37 => Some(("7", "7")),
        0x38 => Some(("8", "8")),
        0x39 => Some(("9", "9")),
        0x60 => Some(("Numpad0", "Num0")),
        0x61 => Some(("Numpad1", "Num1")),
        0x62 => Some(("Numpad2", "Num2")),
        0x63 => Some(("Numpad3", "Num3")),
        0x64 => Some(("Numpad4", "Num4")),
        0x65 => Some(("Numpad5", "Num5")),
        0x66 => Some(("Numpad6", "Num6")),
        0x67 => Some(("Numpad7", "Num7")),
        0x68 => Some(("Numpad8", "Num8")),
        0x69 => Some(("Numpad9", "Num9")),
        0x70 => Some(("F1", "F1")),
        0x71 => Some(("F2", "F2")),
        0x72 => Some(("F3", "F3")),
        0x73 => Some(("F4", "F4")),
        0x74 => Some(("F5", "F5")),
        0x75 => Some(("F6", "F6")),
        0x76 => Some(("F7", "F7")),
        0x77 => Some(("F8", "F8")),
        0x78 => Some(("F9", "F9")),
        0x79 => Some(("F10", "F10")),
        0x7A => Some(("F11", "F11")),
        0x7B => Some(("F12", "F12")),
        0x7C => Some(("F13", "F13")),
        0x7D => Some(("F14", "F14")),
        0x7E => Some(("F15", "F15")),
        0x7F => Some(("F16", "F16")),
        0x80 => Some(("F17", "F17")),
        0x81 => Some(("F18", "F18")),
        0x82 => Some(("F19", "F19")),
        0x83 => Some(("F20", "F20")),
        0x84 => Some(("F21", "F21")),
        0x85 => Some(("F22", "F22")),
        0x86 => Some(("F23", "F23")),
        0x87 => Some(("F24", "F24")),
        _ => None,
    }
}

fn vk_from_key_token(tok: &str) -> Option<u32> {
    let up = tok.trim().to_ascii_uppercase();
    match up.as_str() {
        "UP" | "ARROWUP" | "↑" => Some(0x26),
        "DOWN" | "ARROWDOWN" | "↓" => Some(0x28),
        "LEFT" | "ARROWLEFT" | "←" => Some(0x25),
        "RIGHT" | "ARROWRIGHT" | "→" => Some(0x27),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "SPACE" => Some(0x20),
        "=" | "EQUAL" | "PLUS" => Some(0xBB),
        "-" | "MINUS" => Some(0xBD),
        "[" | "LBRACKET" => Some(0xDB),
        "]" | "RBRACKET" => Some(0xDD),
        "," | "COMMA" => Some(0xBC),
        "." | "PERIOD" => Some(0xBE),
        "NUMPADADD" | "NUM+" => Some(0x6B),
        "NUMPADSUBTRACT" | "NUM-" => Some(0x6D),
        _ => {
            if up.len() == 1 {
                let b = up.as_bytes()[0];
                if b.is_ascii_uppercase() || b.is_ascii_digit() {
                    return Some(b as u32);
                }
            }
            if let Some(num) = up.strip_prefix("NUMPAD").or_else(|| up.strip_prefix("NUM")) {
                if let Ok(d) = num.parse::<u32>() {
                    if d <= 9 {
                        return Some(0x60 + d);
                    }
                }
            }
            if let Some(num) = up.strip_prefix('F') {
                if let Ok(n) = num.parse::<u32>() {
                    if (1..=24).contains(&n) {
                        return Some(0x6F + n);
                    }
                }
            }
            None
        }
    }
}

pub fn hotkey_from_vk(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u32) -> Result<ParsedHotkey, String> {
    if !(ctrl || alt || shift || win) {
        return Err("必须包含至少一个修饰键 (Ctrl/Alt/Shift/Win)".to_string());
    }
    let Some((canon_key, disp_key)) = key_name_from_vk(vk) else {
        return Err(format!("不支持的主键代码: 0x{vk:X}"));
    };
    let mut parts_canon = Vec::new();
    let mut parts_disp = Vec::new();
    for (enabled, label) in [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (win, "Win")] {
        if enabled {
            parts_canon.push(label);
            parts_disp.push(label);
        }
    }
    parts_canon.push(canon_key);
    parts_disp.push(disp_key);
    Ok(ParsedHotkey {
        ctrl,
        alt,
        shift,
        win,
        vk,
        canonical: parts_canon.join("+"),
        display: parts_disp.join("+"),
    })
}

pub fn parse_hotkey(spec: &str) -> Result<ParsedHotkey, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("快捷键不能为空".to_string());
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut vk: Option<u32> = None;

    for raw_tok in trimmed.split('+') {
        let tok = raw_tok.trim();
        if tok.is_empty() {
            continue;
        }
        match tok.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => ctrl = true,
            "ALT" | "MENU" => alt = true,
            "SHIFT" => shift = true,
            "WIN" | "WINDOWS" | "SUPER" | "META" => win = true,
            _ => {
                if vk.is_some() {
                    return Err(format!("不能包含多个主键: {spec}"));
                }
                vk = Some(
                    vk_from_key_token(tok)
                        .ok_or_else(|| format!("无法识别的按键: {tok}"))?,
                );
            }
        }
    }

    let vk = vk.ok_or_else(|| format!("缺少主键: {spec}"))?;
    hotkey_from_vk(ctrl, alt, shift, win, vk)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_step")]
    pub step_percent: i32,
    #[serde(default = "default_true")]
    pub hotkey_enabled: bool,
    #[serde(default = "default_hotkey_up")]
    pub hotkey_up: String,
    #[serde(default = "default_hotkey_down")]
    pub hotkey_down: String,
    #[serde(default)]
    pub rules: Vec<MonitorRule>,
}

fn default_step() -> i32 {
    5
}

fn default_true() -> bool {
    true
}

fn default_hotkey_up() -> String {
    "Ctrl+Win+Up".to_string()
}

fn default_hotkey_down() -> String {
    "Ctrl+Win+Down".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            step_percent: 5,
            hotkey_enabled: true,
            hotkey_up: default_hotkey_up(),
            hotkey_down: default_hotkey_down(),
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
                let mut needs_save = false;
                if cfg.step_percent <= 0 || cfg.step_percent > 50 {
                    cfg.step_percent = 5;
                }
                if let Ok(parsed) = parse_hotkey(&cfg.hotkey_up) {
                    cfg.hotkey_up = parsed.canonical;
                } else {
                    cfg.hotkey_up = default_hotkey_up();
                }
                if let Ok(parsed) = parse_hotkey(&cfg.hotkey_down) {
                    cfg.hotkey_down = parsed.canonical;
                } else {
                    cfg.hotkey_down = default_hotkey_down();
                }
                if !raw.contains("\"hotkey_up\"") || !raw.contains("\"hotkey_down\"") {
                    needs_save = true;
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
                if needs_save {
                    let _ = cfg.save();
                }
                cfg
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::config_path() else {
            return Err("APPDATA 环境变量不可用".to_string());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化配置失败: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("写入配置文件失败: {e}"))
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

    #[test]
    fn hotkey_parser_accepts_custom_combos() {
        let up = parse_hotkey("ctrl + win + up").unwrap();
        assert_eq!(up.canonical, "Ctrl+Win+Up");
        assert_eq!(up.display, "Ctrl+Win+↑");
        assert!(up.ctrl && up.win && !up.alt && !up.shift);
        assert_eq!(up.vk, 0x26);

        let f12 = parse_hotkey("Ctrl+Alt+F12").unwrap();
        assert_eq!(f12.canonical, "Ctrl+Alt+F12");
        assert_eq!(f12.vk, 0x7B);

        let arrow_unicode = parse_hotkey("Ctrl+Win+↓").unwrap();
        assert_eq!(arrow_unicode.canonical, "Ctrl+Win+Down");

        assert!(parse_hotkey("Up").is_err());
        assert!(parse_hotkey("Ctrl+Win").is_err());
    }
}
