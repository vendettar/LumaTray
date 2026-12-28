#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ddc;
mod quirks;
mod ui;

use crate::ddc::{list_monitors, set_brightness, set_power, step_all};
use crate::quirks::AppConfig;

#[cfg(windows)]
fn attach_parent_console_if_needed() {
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
        if out.is_invalid() || out.0.is_null() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

#[cfg(windows)]
fn enable_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(not(windows))]
fn enable_dpi_awareness() {}

#[cfg(windows)]
struct InstanceGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn acquire_single_instance() -> Option<InstanceGuard> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        let handle = CreateMutexW(None, true, w!("Local\\LumaTraySingleInstanceMutex")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard(handle))
    }
}

#[cfg(not(windows))]
fn acquire_single_instance() -> Option<()> {
    Some(())
}

fn run_cli(args: &[String], cfg: &AppConfig) -> i32 {
    attach_parent_console_if_needed();
    match args[0].to_ascii_lowercase().as_str() {
        "--list" | "--get" => {
            let mons = list_monitors(cfg);
            if mons.is_empty() {
                println!("NO_DDC_MONITORS");
                return 2;
            }
            for m in mons {
                println!(
                    "[{}] {} | LOGICAL={}% | RAW_VCP={} (max={}) | QUIRK={} | ID={}",
                    m.index,
                    m.display_name,
                    m.logical_pct,
                    m.raw_val,
                    m.reported_max,
                    m.curve.is_quirk(),
                    m.device_id
                );
            }
            0
        }
        "--set" => {
            let Some(val_str) = args.get(1) else {
                eprintln!("Usage: LumaTray.exe --set <0..100>");
                return 1;
            };
            let Ok(pct) = val_str.parse::<u32>() else {
                eprintln!("Invalid brightness value: {val_str}");
                return 1;
            };
            let target_idx = args
                .windows(2)
                .find(|w| w[0] == "--monitor")
                .and_then(|w| w[1].parse::<usize>().ok());
            let updated = set_brightness(cfg, target_idx, pct);
            if updated.is_empty() {
                println!("NO_MATCHING_DDC_MONITORS");
                return 2;
            }
            for m in updated {
                println!(
                    "SET [{}] {} -> {}% (RAW_VCP={})",
                    m.index, m.display_name, m.logical_pct, m.raw_val
                );
            }
            0
        }
        "--delta" => {
            let Some(delta_str) = args.get(1) else {
                eprintln!("Usage: LumaTray.exe --delta <+/-N>");
                return 1;
            };
            let Ok(delta) = delta_str.parse::<i32>() else {
                eprintln!("Invalid delta: {delta_str}");
                return 1;
            };
            let updated = step_all(cfg, delta);
            if updated.is_empty() {
                println!("NO_DDC_MONITORS");
                return 2;
            }
            for m in updated {
                println!(
                    "DELTA [{}] {} -> {}% (RAW_VCP={})",
                    m.index, m.display_name, m.logical_pct, m.raw_val
                );
            }
            0
        }
        "--power" => {
            let on = match args.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
                Some("on") | Some("1") | Some("wake") => true,
                Some("off") | Some("0") | Some("standby") => false,
                _ => {
                    eprintln!("Usage: LumaTray.exe --power <on|off> [--monitor N]");
                    return 1;
                }
            };
            let target_idx = args
                .windows(2)
                .find(|w| w[0] == "--monitor")
                .and_then(|w| w[1].parse::<usize>().ok());
            let count = set_power(cfg, target_idx, on);
            println!("POWER {} (monitors={count})", if on { "ON" } else { "STANDBY" });
            0
        }
        _ => {
            println!("LumaTray - Native Rust DDC/CI Brightness Controller");
            println!("Usage: LumaTray.exe [--list | --get | --set 0..100 [--monitor N] | --delta +/-N | --power on|off [--monitor N]]");
            0
        }
    }
}

fn main() {
    enable_dpi_awareness();
    let cfg = AppConfig::load();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let code = run_cli(&args, &cfg);
        std::process::exit(code);
    }

    let Some(_guard) = acquire_single_instance() else {
        std::process::exit(0);
    };
    let code = ui::run_tray(cfg);
    std::process::exit(code);
}
