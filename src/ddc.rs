use crate::quirks::{AppConfig, BrightnessCurve};

/// Represents a live physical DDC/CI monitor discovered on the desktop.
#[derive(Debug, Clone)]
pub struct MonitorSnapshot {
    pub index: usize,
    pub device_id: String,
    pub display_name: String,
    pub logical_pct: u32,
    pub raw_val: u32,
    pub reported_max: u32,
    pub curve: BrightnessCurve,
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use crate::quirks::parse_edid_model;
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitor, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
        PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::{BOOL, HANDLE, LPARAM, RECT, TRUE};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC,
        HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;

    const VCP_LUMINANCE: u8 = 0x10;

    fn utf16_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    struct PhysicalHandle {
        handle: HANDLE,
        device_id: String,
        display_name: String,
        curve: BrightnessCurve,
        reported_max: u32,
        cur_raw: u32,
    }

    struct EnumState<'a> {
        cfg: &'a AppConfig,
        items: Vec<PhysicalHandle>,
    }

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let state = &mut *(data.0 as *mut EnumState<'_>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut _).as_bool() {
            return TRUE;
        }

        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return TRUE;
        }

        let mut phys = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut phys).is_err() {
            return TRUE;
        }

        for (idx, pm) in phys.into_iter().enumerate() {
            let mut dd = DISPLAY_DEVICEW::default();
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            let got_dev = EnumDisplayDevicesW(
                PCWSTR(mi.szDevice.as_ptr()),
                idx as u32,
                &mut dd,
                EDD_GET_DEVICE_INTERFACE_NAME,
            )
            .as_bool();

            let device_id = if got_dev {
                utf16_to_string(&dd.DeviceID)
            } else {
                String::new()
            };
            let desc_buf = pm.szPhysicalMonitorDescription;
            let desc = utf16_to_string(&desc_buf);

            let mut cur_raw: u32 = 0;
            let mut max_raw: u32 = 0;
            let vcp_ok = GetVCPFeatureAndVCPFeatureReply(
                pm.hPhysicalMonitor,
                VCP_LUMINANCE,
                None,
                &mut cur_raw,
                Some(&mut max_raw),
            ) != 0;

            if !vcp_ok {
                let _ = DestroyPhysicalMonitor(pm.hPhysicalMonitor);
                continue;
            }

            let (curve, custom_label) = state.cfg.resolve_monitor(&device_id);
            let display_name =
                custom_label.unwrap_or_else(|| parse_edid_model(&device_id, &desc));

            state.items.push(PhysicalHandle {
                handle: pm.hPhysicalMonitor,
                device_id,
                display_name,
                curve,
                reported_max: if max_raw == 0 { 100 } else { max_raw },
                cur_raw,
            });
        }

        TRUE
    }

    fn collect_handles(cfg: &AppConfig) -> Vec<PhysicalHandle> {
        let mut state = EnumState {
            cfg,
            items: Vec::new(),
        };
        unsafe {
            let ptr = &mut state as *mut EnumState<'_> as *mut c_void;
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_proc), LPARAM(ptr as isize));
        }
        state.items
    }

    fn release_handles(items: Vec<PhysicalHandle>) {
        for item in items {
            unsafe {
                let _ = DestroyPhysicalMonitor(item.handle);
            }
        }
    }

    pub fn list_monitors(cfg: &AppConfig) -> Vec<MonitorSnapshot> {
        let handles = collect_handles(cfg);
        let out = handles
            .iter()
            .enumerate()
            .map(|(index, h)| MonitorSnapshot {
                index,
                device_id: h.device_id.clone(),
                display_name: h.display_name.clone(),
                logical_pct: h.curve.raw_to_logical(h.cur_raw, h.reported_max),
                raw_val: h.cur_raw,
                reported_max: h.reported_max,
                curve: h.curve.clone(),
            })
            .collect();
        release_handles(handles);
        out
    }

    pub fn set_brightness(
        cfg: &AppConfig,
        target_index: Option<usize>,
        logical_pct: u32,
    ) -> Vec<MonitorSnapshot> {
        let pct = logical_pct.min(100);
        let handles = collect_handles(cfg);
        let mut updated = Vec::new();
        for (index, h) in handles.iter().enumerate() {
            if target_index.is_some() && target_index != Some(index) {
                continue;
            }
            let raw = h.curve.logical_to_raw(pct, h.reported_max);
            let ok = unsafe { SetVCPFeature(h.handle, VCP_LUMINANCE, raw) != 0 };
            let final_raw = if ok { raw } else { h.cur_raw };
            let final_pct = if ok {
                pct
            } else {
                h.curve.raw_to_logical(h.cur_raw, h.reported_max)
            };
            updated.push(MonitorSnapshot {
                index,
                device_id: h.device_id.clone(),
                display_name: h.display_name.clone(),
                logical_pct: final_pct,
                raw_val: final_raw,
                reported_max: h.reported_max,
                curve: h.curve.clone(),
            });
        }
        release_handles(handles);
        updated
    }

    pub fn step_all(cfg: &AppConfig, delta: i32) -> Vec<MonitorSnapshot> {
        let handles = collect_handles(cfg);
        let mut updated = Vec::new();
        for (index, h) in handles.iter().enumerate() {
            let cur_pct = h.curve.raw_to_logical(h.cur_raw, h.reported_max) as i32;
            let next_pct = (cur_pct + delta).clamp(0, 100) as u32;
            let raw = h.curve.logical_to_raw(next_pct, h.reported_max);
            let ok = unsafe { SetVCPFeature(h.handle, VCP_LUMINANCE, raw) != 0 };
            let final_raw = if ok { raw } else { h.cur_raw };
            updated.push(MonitorSnapshot {
                index,
                device_id: h.device_id.clone(),
                display_name: h.display_name.clone(),
                logical_pct: next_pct,
                raw_val: final_raw,
                reported_max: h.reported_max,
                curve: h.curve.clone(),
            });
        }
        release_handles(handles);
        updated
    }
}

#[cfg(not(windows))]
mod win_impl {
    use super::*;

    pub fn list_monitors(_cfg: &AppConfig) -> Vec<MonitorSnapshot> {
        Vec::new()
    }

    pub fn set_brightness(
        _cfg: &AppConfig,
        _target_index: Option<usize>,
        _logical_pct: u32,
    ) -> Vec<MonitorSnapshot> {
        Vec::new()
    }

    pub fn step_all(_cfg: &AppConfig, _delta: i32) -> Vec<MonitorSnapshot> {
        Vec::new()
    }
}

pub use win_impl::{list_monitors, set_brightness, step_all};
