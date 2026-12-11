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
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};
    use windows::core::PCWSTR;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitor, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, SetVCPFeature,
        PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, RECT, TRUE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC,
        HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, EDD_GET_DEVICE_INTERFACE_NAME};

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

    struct WriteTarget {
        device_id: String,
        fallback_index: usize,
        raw_val: u32,
        logical_pct: u32,
    }

    struct RawMonitorSlot {
        handle: HANDLE,
        device_id: String,
    }

    struct RawEnumState {
        items: Vec<RawMonitorSlot>,
    }

    unsafe extern "system" fn raw_enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let state = &mut *(data.0 as *mut RawEnumState);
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
            state.items.push(RawMonitorSlot {
                handle: pm.hPhysicalMonitor,
                device_id,
            });
        }
        TRUE
    }

    /// Writes VCP 0x10 without issuing an extra GetVCPFeature I2C read per step.
    fn write_targets_fast(cached: &[MonitorSnapshot], writes: &[WriteTarget]) -> Vec<MonitorSnapshot> {
        let mut raw_state = RawEnumState { items: Vec::new() };
        unsafe {
            let ptr = &mut raw_state as *mut RawEnumState as *mut c_void;
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(raw_enum_proc), LPARAM(ptr as isize));
        }

        let mut next = cached.to_vec();
        for w in writes {
            let slot_opt = if !w.device_id.is_empty() {
                raw_state.items.iter().find(|s| s.device_id == w.device_id)
            } else {
                raw_state.items.get(w.fallback_index)
            };
            if let Some(slot) = slot_opt {
                let ok = unsafe { SetVCPFeature(slot.handle, VCP_LUMINANCE, w.raw_val) != 0 };
                if ok {
                    if let Some(m) = next.iter_mut().find(|m| m.index == w.fallback_index) {
                        m.logical_pct = w.logical_pct;
                        m.raw_val = w.raw_val;
                    }
                }
            }
        }

        for slot in raw_state.items {
            unsafe {
                let _ = DestroyPhysicalMonitor(slot.handle);
            }
        }
        next
    }

    struct Mailbox {
        quit: bool,
        refresh_requested: bool,
        pending_delta: i32,
        pending_set: Option<(Option<usize>, u32)>,
        latest_seq: u64,
        cfg: AppConfig,
    }

    pub struct DdcWorker {
        shared: Arc<(Mutex<Mailbox>, Condvar)>,
        synced_out: Arc<Mutex<Option<(u64, Vec<MonitorSnapshot>)>>>,
        thread: Option<JoinHandle<()>>,
    }

    impl DdcWorker {
        pub fn spawn(
            cfg: AppConfig,
            initial: Vec<MonitorSnapshot>,
            notify_hwnd: isize,
            notify_msg: u32,
        ) -> Self {
            let shared = Arc::new((
                Mutex::new(Mailbox {
                    quit: false,
                    refresh_requested: false,
                    pending_delta: 0,
                    pending_set: None,
                    latest_seq: 0,
                    cfg,
                }),
                Condvar::new(),
            ));
            let synced_out = Arc::new(Mutex::new(None));

            let shared_bg = Arc::clone(&shared);
            let out_bg = Arc::clone(&synced_out);
            let handle = thread::spawn(move || {
                const MIN_I2C_GAP: Duration = Duration::from_millis(85);
                const STALE_SYNC_AGE: Duration = Duration::from_secs(10);

                let mut cached = initial;
                let mut last_write_at: Option<Instant> = None;
                let mut last_sync_at = Instant::now();

                loop {
                    let (refresh, set_cmd, delta_cmd, seq, cfg) = {
                        let (lock, cvar) = &*shared_bg;
                        let mut mb = lock.lock().unwrap();
                        loop {
                            if mb.quit {
                                return;
                            }
                            let has_work = mb.refresh_requested
                                || mb.pending_set.is_some()
                                || mb.pending_delta != 0;
                            if !has_work {
                                mb = cvar.wait(mb).unwrap();
                                continue;
                            }
                            // Only throttle DDC writes (reads or post-idle first writes fire immediately).
                            if (mb.pending_set.is_some() || mb.pending_delta != 0) && !mb.refresh_requested {
                                if let Some(prev) = last_write_at {
                                    let elapsed = prev.elapsed();
                                    if elapsed < MIN_I2C_GAP {
                                        let (guard, _) = cvar.wait_timeout(mb, MIN_I2C_GAP - elapsed).unwrap();
                                        mb = guard;
                                        continue;
                                    }
                                }
                            }
                            let r = std::mem::take(&mut mb.refresh_requested);
                            let s = mb.pending_set.take();
                            let d = std::mem::take(&mut mb.pending_delta);
                            let q = mb.latest_seq;
                            let c = mb.cfg.clone();
                            break (r, s, d, q, c);
                        }
                    };

                    let mut did_update = false;
                    if refresh || cached.is_empty() || (delta_cmd != 0 && last_sync_at.elapsed() > STALE_SYNC_AGE) {
                        cached = list_monitors(&cfg);
                        last_sync_at = Instant::now();
                        did_update = true;
                    }

                    let writes: Vec<WriteTarget> = cached
                        .iter()
                        .filter_map(|m| {
                            let base_pct = match set_cmd {
                                Some((target_idx, pct))
                                    if target_idx.is_none() || target_idx == Some(m.index) =>
                                {
                                    pct.min(100)
                                }
                                _ => m.logical_pct,
                            };
                            let final_pct = (base_pct as i32 + delta_cmd).clamp(0, 100) as u32;
                            let changed = final_pct != m.logical_pct;
                            let targeted_refresh = refresh
                                && matches!(set_cmd, Some((ti, _)) if ti.is_none() || ti == Some(m.index));
                            if !(changed || targeted_refresh) {
                                return None;
                            }
                            Some(WriteTarget {
                                device_id: m.device_id.clone(),
                                fallback_index: m.index,
                                raw_val: m.curve.logical_to_raw(final_pct, m.reported_max),
                                logical_pct: final_pct,
                            })
                        })
                        .collect();

                    if !writes.is_empty() {
                        cached = write_targets_fast(&cached, &writes);
                        let now = Instant::now();
                        last_write_at = Some(now);
                        last_sync_at = now;
                        did_update = true;
                    }

                    if did_update {
                        *out_bg.lock().unwrap() = Some((seq, cached.clone()));
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut c_void),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            });

            Self {
                shared,
                synced_out,
                thread: Some(handle),
            }
        }

        pub fn request_set(&self, target_index: Option<usize>, pct: u32) -> u64 {
            let (lock, cvar) = &*self.shared;
            let mut mb = lock.lock().unwrap();
            mb.latest_seq += 1;
            mb.pending_delta = 0;
            mb.pending_set = Some((target_index, pct));
            let seq = mb.latest_seq;
            cvar.notify_one();
            seq
        }

        pub fn request_delta(&self, delta: i32) -> u64 {
            let (lock, cvar) = &*self.shared;
            let mut mb = lock.lock().unwrap();
            mb.latest_seq += 1;
            mb.pending_delta = (mb.pending_delta + delta).clamp(-100, 100);
            let seq = mb.latest_seq;
            cvar.notify_one();
            seq
        }

        pub fn request_refresh(&self) -> u64 {
            let (lock, cvar) = &*self.shared;
            let mut mb = lock.lock().unwrap();
            mb.latest_seq += 1;
            mb.refresh_requested = true;
            let seq = mb.latest_seq;
            cvar.notify_one();
            seq
        }

        pub fn update_config(&self, cfg: AppConfig) {
            let (lock, cvar) = &*self.shared;
            let mut mb = lock.lock().unwrap();
            mb.cfg = cfg;
            mb.refresh_requested = true;
            cvar.notify_one();
        }

        pub fn take_latest(&self) -> Option<(u64, Vec<MonitorSnapshot>)> {
            self.synced_out.lock().unwrap().take()
        }
    }

    impl Drop for DdcWorker {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.shared;
            {
                let mut mb = lock.lock().unwrap();
                mb.quit = true;
                cvar.notify_one();
            }
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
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

    #[allow(dead_code)]
    pub struct DdcWorker;
}

#[cfg_attr(not(windows), allow(unused_imports))]
pub use win_impl::{list_monitors, set_brightness, step_all, DdcWorker};
