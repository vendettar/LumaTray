#[cfg(windows)]
mod win_ui {
    use crate::ddc::{list_monitors, DdcWorker, MonitorSnapshot};
    use crate::quirks::{hotkey_from_vk, parse_hotkey, AppConfig, ParsedHotkey};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
        D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1LinearGradientBrush,
        ID2D1SolidColorBrush, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES,
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
        D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateBitmap, CreateDIBSection, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetDC, ReleaseDC, ValidateRect, BITMAPINFO, PAINTSTRUCT,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, HOT_KEY_MODIFIERS,
        MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU,
        VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::UI::Shell::{
        ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
        NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
        GetMessageW, GetSystemMetrics, HideCaret, IsWindowVisible, KillTimer, LoadCursorW,
        PostQuitMessage, RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
        SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage, HICON,
        HWND_TOPMOST, ICONINFO, IDC_ARROW, IDC_HAND, LWA_ALPHA, MF_CHECKED, MF_SEPARATOR,
        MF_STRING, MF_UNCHECKED, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_COMMAND, WM_DESTROY,
        WM_DISPLAYCHANGE, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const WM_TRAYICON: u32 = WM_APP + 1;
    const WM_DDC_SYNCED: u32 = WM_APP + 2;
    const TIMER_HIDE_HUD: usize = 102;
    const HOTKEY_UP: i32 = 1;
    const HOTKEY_DOWN: i32 = 2;

    const CMD_SHOW: usize = 1001;
    const CMD_UP: usize = 1002;
    const CMD_DOWN: usize = 1003;
    const CMD_HOTKEY_SETTINGS: usize = 1004;
    const CMD_RELOAD_CFG: usize = 1005;
    const CMD_AUTOSTART: usize = 1006;
    const CMD_OPEN_CFG: usize = 1007;
    const CMD_EXIT: usize = 1008;

    const FLYOUT_W: f32 = 356.0;
    const HEADER_H: f32 = 44.0;
    const CARD_H: f32 = 84.0;
    const CARD_GAP: f32 = 10.0;
    const FOOTER_H: f32 = 52.0;
    const PAD_X: f32 = 14.0;

    const SETTINGS_W: f32 = 376.0;
    const SETTINGS_H: f32 = 272.0;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum HotkeySlot {
        Up,
        Down,
    }

    struct HotkeySettingsState {
        draft_up: String,
        draft_down: String,
        draft_enabled: bool,
        draft_step: i32,
        recording: Option<HotkeySlot>,
        hover_btn: Option<usize>,
        status_msg: String,
        status_is_err: bool,
    }

    const PRESETS: &[(u32, &str)] = &[(10, "10% 夜间"), (40, "40% 护眼"), (75, "75% 日常"), (100, "100% 最亮")];

    struct SharedState {
        cfg: AppConfig,
        monitors: Vec<MonitorSnapshot>,
        worker: Option<DdcWorker>,
        flyout_hwnd: HWND,
        hud_hwnd: HWND,
        settings_hwnd: HWND,
        blackout_hwnd: HWND,
        blackout_active: bool,
        host_hwnd: HWND,
        tray_icon: HICON,
        d2d_factory: ID2D1Factory,
        flyout_rt: Option<ID2D1HwndRenderTarget>,
        hud_rt: Option<ID2D1HwndRenderTarget>,
        settings_rt: Option<ID2D1HwndRenderTarget>,
        fmt_title: IDWriteTextFormat,
        fmt_label: IDWriteTextFormat,
        fmt_pct: IDWriteTextFormat,
        fmt_small: IDWriteTextFormat,
        fmt_badge: IDWriteTextFormat,
        dragging_card: Option<usize>,
        hover_preset: Option<usize>,
        last_sent_seq: u64,
        last_hotkey_id: Option<i32>,
        last_hotkey_at: Option<Instant>,
        hotkey_reg_ok: (bool, bool),
        settings_ui: HotkeySettingsState,
        hud_text: String,
        hud_sub: String,
        hud_pct: u32,
        dpi_scale: f32,
        last_deactivated_at: Option<Instant>,
        suppress_next_open: bool,
    }

    thread_local! {
        static APP: RefCell<Option<SharedState>> = const { RefCell::new(None) };
    }

    fn copy_wide(dst: &mut [u16], src: &str) {
        let mut i = 0usize;
        for ch in src.encode_utf16() {
            if i + 1 >= dst.len() {
                break;
            }
            dst[i] = ch;
            i += 1;
        }
        if !dst.is_empty() {
            dst[i.min(dst.len() - 1)] = 0;
        }
    }

    fn create_sun_tray_icon() -> HICON {
        unsafe {
            let size = 32i32;
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = size;
            bmi.bmiHeader.biHeight = -size;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bits: *mut c_void = std::ptr::null_mut();
            let hdc = GetDC(HWND::default());
            let color_bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .unwrap_or_default();
            let _ = ReleaseDC(HWND::default(), hdc);
            if color_bmp.is_invalid() || bits.is_null() {
                return HICON::default();
            }

            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
            let cx = 15.5f32;
            let cy = 15.5f32;
            for y in 0..size {
                for x in 0..size {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let angle = dy.atan2(dx);

                    // Core disc + 8 crisp rays
                    let mut alpha = 0.0f32;
                    if dist <= 6.2 {
                        alpha = 1.0;
                    } else if dist <= 7.2 {
                        alpha = (7.2 - dist).clamp(0.0, 1.0);
                    }

                    let ray_dist = dist;
                    if (8.5..=13.5).contains(&ray_dist) {
                        let sector = (angle * 4.0 / std::f32::consts::PI).round();
                        let ray_angle = sector * std::f32::consts::PI / 4.0;
                        let perp = (angle - ray_angle).sin().abs() * ray_dist;
                        if perp <= 1.35 {
                            let tip_fade = if ray_dist > 12.2 {
                                (13.5 - ray_dist) / 1.3
                            } else {
                                1.0
                            };
                            let edge = ((1.35 - perp) * 1.4).clamp(0.0, 1.0);
                            alpha = alpha.max((tip_fade * edge).clamp(0.0, 1.0));
                        }
                    }

                    let a = (alpha * 255.0).round() as u32;
                    // Gradient from warm gold core to amber rays
                    let t = (dist / 13.5).clamp(0.0, 1.0);
                    let r = (254.0 - t * 9.0) as u32;
                    let g = (224.0 - t * 66.0) as u32;
                    let b = (110.0 - t * 99.0) as u32;
                    let pr = (r * a) / 255;
                    let pg = (g * a) / 255;
                    let pb = (b * a) / 255;
                    pixels[(y * size + x) as usize] = (a << 24) | (pr << 16) | (pg << 8) | pb;
                }
            }

            let mask_bmp = CreateBitmap(size, size, 1, 1, None);
            let ii = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask_bmp,
                hbmColor: color_bmp,
            };
            let icon = CreateIconIndirect(&ii).unwrap_or_default();
            let _ = DeleteObject(color_bmp);
            let _ = DeleteObject(mask_bmp);
            icon
        }
    }

    fn enable_win11_glass(hwnd: HWND) {
        unsafe {
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );

            let corner: i32 = DWMWCP_ROUND.0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );

            // DWMSBT_TRANSIENTWINDOW (3) = Acrylic backdrop on Windows 11 22H2+
            let backdrop: i32 = 3;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    fn build_text_format(
        dw: &IDWriteFactory,
        size: f32,
        bold: bool,
        semi: bool,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
    ) -> IDWriteTextFormat {
        unsafe {
            let weight = if bold {
                DWRITE_FONT_WEIGHT_BOLD
            } else if semi {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            };
            let fmt = dw
                .CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("zh-CN"),
                )
                .unwrap();
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            fmt
        }
    }

    fn flyout_height(monitor_count: usize) -> f32 {
        let cards_h = if monitor_count == 0 {
            CARD_H
        } else {
            monitor_count as f32 * CARD_H + (monitor_count.saturating_sub(1)) as f32 * CARD_GAP
        };
        HEADER_H + cards_h + FOOTER_H + 12.0
    }

    fn card_rect(idx: usize) -> (f32, f32, f32, f32) {
        let top = HEADER_H + idx as f32 * (CARD_H + CARD_GAP);
        (PAD_X, top, FLYOUT_W - PAD_X, top + CARD_H)
    }

    fn track_bounds(card_idx: usize) -> (f32, f32, f32, f32) {
        let (l, t, r, _) = card_rect(card_idx);
        (l + 16.0, t + 48.0, r - 16.0, t + 68.0)
    }

    fn preset_rect(idx: usize, monitor_count: usize) -> (f32, f32, f32, f32) {
        let total_h = flyout_height(monitor_count);
        let top = total_h - FOOTER_H + 6.0;
        let bot = top + 30.0;
        let avail = FLYOUT_W - PAD_X * 2.0;
        let gap = 7.0;
        let w = (avail - gap * (PRESETS.len() as f32 - 1.0)) / PRESETS.len() as f32;
        let left = PAD_X + idx as f32 * (w + gap);
        (left, top, left + w, bot)
    }

    fn ensure_rt(
        factory: &ID2D1Factory,
        hwnd: HWND,
        rt_slot: &mut Option<ID2D1HwndRenderTarget>,
    ) -> Option<ID2D1HwndRenderTarget> {
        if let Some(rt) = rt_slot {
            return Some(rt.clone());
        }
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: w, height: h },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            if let Ok(rt) = factory.CreateHwndRenderTarget(&props, &hwnd_props) {
                *rt_slot = Some(rt.clone());
                return Some(rt);
            }
        }
        None
    }

    fn c(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r, g, b, a }
    }

    fn draw_sun_glyph(rt: &ID2D1HwndRenderTarget, brush: &ID2D1SolidColorBrush, cx: f32, cy: f32, r: f32) {
        unsafe {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r * 0.45,
                    radiusY: r * 0.45,
                },
                brush,
            );
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::PI / 4.0;
                let p1 = D2D_POINT_2F {
                    x: cx + a.cos() * r * 0.68,
                    y: cy + a.sin() * r * 0.68,
                };
                let p2 = D2D_POINT_2F {
                    x: cx + a.cos() * r * 0.96,
                    y: cy + a.sin() * r * 0.96,
                };
                rt.DrawLine(p1, p2, brush, 1.6, None);
            }
        }
    }

    fn draw_text(
        rt: &ID2D1HwndRenderTarget,
        text: &str,
        fmt: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            rt.DrawText(
                &wide,
                fmt,
                &rect,
                brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn make_amber_gradient(
        rt: &ID2D1HwndRenderTarget,
        x0: f32,
        x1: f32,
        y: f32,
    ) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: c(0.96, 0.62, 0.04, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: c(0.99, 0.90, 0.54, 1.0),
                },
            ];
            let coll = rt
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()?;
            rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: x0, y },
                    endPoint: D2D_POINT_2F { x: x1, y },
                },
                None,
                &coll,
            )
            .ok()
        }
    }

    fn hotkey_mods(h: &ParsedHotkey) -> HOT_KEY_MODIFIERS {
        let mut m = HOT_KEY_MODIFIERS(0);
        if h.ctrl {
            m |= MOD_CONTROL;
        }
        if h.alt {
            m |= MOD_ALT;
        }
        if h.shift {
            m |= MOD_SHIFT;
        }
        if h.win {
            m |= MOD_WIN;
        }
        // Intentionally omit MOD_NOREPEAT so holding the hotkey adjusts smoothly.
        m
    }

    fn unregister_hotkeys(host_hwnd: HWND) {
        unsafe {
            let _ = UnregisterHotKey(host_hwnd, HOTKEY_UP);
            let _ = UnregisterHotKey(host_hwnd, HOTKEY_DOWN);
        }
    }

    fn register_hotkeys(host_hwnd: HWND, cfg: &AppConfig) -> (bool, bool) {
        unregister_hotkeys(host_hwnd);
        if !cfg.hotkey_enabled {
            return (true, true);
        }
        let up_ok = if let Ok(h) = parse_hotkey(&cfg.hotkey_up) {
            unsafe { RegisterHotKey(host_hwnd, HOTKEY_UP, hotkey_mods(&h), h.vk).is_ok() }
        } else {
            false
        };
        let down_ok = if let Ok(h) = parse_hotkey(&cfg.hotkey_down) {
            unsafe { RegisterHotKey(host_hwnd, HOTKEY_DOWN, hotkey_mods(&h), h.vk).is_ok() }
        } else {
            false
        };
        (up_ok, down_ok)
    }

    fn hotkey_display_labels(cfg: &AppConfig) -> (String, String, String) {
        let up_disp = parse_hotkey(&cfg.hotkey_up)
            .map(|p| p.display)
            .unwrap_or_else(|_| cfg.hotkey_up.clone());
        let down_disp = parse_hotkey(&cfg.hotkey_down)
            .map(|p| p.display)
            .unwrap_or_else(|_| cfg.hotkey_down.clone());
        let summary = if !cfg.hotkey_enabled {
            "热键已禁用 (点击设置)".to_string()
        } else {
            let up_prefix = up_disp.rsplit_once('+');
            let down_prefix = down_disp.rsplit_once('+');
            match (up_prefix, down_prefix) {
                (Some((p1, k1)), Some((p2, k2))) if p1 == p2 => format!("{p1}+{k1}/{k2}"),
                _ => format!("{up_disp} / {down_disp}"),
            }
        };
        (up_disp, down_disp, summary)
    }

    fn render_flyout(st: &mut SharedState) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(st.flyout_hwnd, &mut rc);
        }
        let px_w = (rc.right - rc.left).max(1) as u32;
        let px_h = (rc.bottom - rc.top).max(1) as u32;
        let Some(rt) = ensure_rt(&st.d2d_factory, st.flyout_hwnd, &mut st.flyout_rt) else {
            return;
        };

        unsafe {
            let _ = rt.Resize(&D2D_SIZE_U {
                width: px_w,
                height: px_h,
            });
            rt.SetDpi(96.0 * st.dpi_scale, 96.0 * st.dpi_scale);
            rt.BeginDraw();
            // Translucent dark glass overlay matching Win11 Acrylic backdrop
            rt.Clear(Some(&c(0.10, 0.11, 0.14, 0.78)));

            let white = rt.CreateSolidColorBrush(&c(0.97, 0.98, 1.0, 1.0), None).unwrap();
            let muted = rt.CreateSolidColorBrush(&c(0.68, 0.72, 0.78, 1.0), None).unwrap();
            let gold = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 1.0), None).unwrap();
            let card_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.06), None).unwrap();
            let card_border = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.11), None).unwrap();
            let track_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.14), None).unwrap();
            let badge_quirk_bg = rt.CreateSolidColorBrush(&c(0.96, 0.62, 0.04, 0.22), None).unwrap();
            let badge_quirk_fg = rt.CreateSolidColorBrush(&c(0.99, 0.80, 0.30, 1.0), None).unwrap();
            let badge_std_bg = rt.CreateSolidColorBrush(&c(0.58, 0.64, 0.72, 0.18), None).unwrap();
            let thumb_halo = rt.CreateSolidColorBrush(&c(0.98, 0.76, 0.20, 0.32), None).unwrap();
            let pill_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.08), None).unwrap();
            let pill_hover = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 0.22), None).unwrap();

            // Header
            draw_sun_glyph(&rt, &gold, PAD_X + 10.0, 23.0, 9.0);
            draw_text(
                &rt,
                "LumaTray",
                &st.fmt_title,
                D2D_RECT_F {
                    left: PAD_X + 26.0,
                    top: 10.0,
                    right: 200.0,
                    bottom: 36.0,
                },
                &white,
            );
            let (_, _, hk_summary) = hotkey_display_labels(&st.cfg);
            draw_text(
                &rt,
                &hk_summary,
                &st.fmt_small,
                D2D_RECT_F {
                    left: 160.0,
                    top: 10.0,
                    right: FLYOUT_W - PAD_X,
                    bottom: 36.0,
                },
                &muted,
            );

            if st.monitors.is_empty() {
                let (l, t, r, b) = card_rect(0);
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b },
                    radiusX: 12.0,
                    radiusY: 12.0,
                };
                rt.FillRoundedRectangle(&rr, &card_bg);
                rt.DrawRoundedRectangle(&rr, &card_border, 1.0, None);
                draw_text(
                    &rt,
                    "未检测到支持 DDC/CI 的外接显示器",
                    &st.fmt_label,
                    D2D_RECT_F { left: l + 14.0, top: t + 14.0, right: r - 14.0, bottom: b - 14.0 },
                    &muted,
                );
            } else {
                for (i, mon) in st.monitors.iter().enumerate() {
                    let (l, t, r, b) = card_rect(i);
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b },
                        radiusX: 12.0,
                        radiusY: 12.0,
                    };
                    rt.FillRoundedRectangle(&rr, &card_bg);
                    rt.DrawRoundedRectangle(&rr, &card_border, 1.0, None);

                    // Monitor name + badge + percentage
                    let title_rect = D2D_RECT_F {
                        left: l + 16.0,
                        top: t + 11.0,
                        right: r - 115.0,
                        bottom: t + 33.0,
                    };
                    draw_text(&rt, &mon.display_name, &st.fmt_label, title_rect, &white);

                    let badge_txt = if mon.curve.is_quirk() {
                        "偏移校正"
                    } else {
                        "标准 DDC"
                    };
                    let badge_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: l + 16.0,
                            top: t + 32.0,
                            right: l + 74.0,
                            bottom: t + 47.0,
                        },
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    if mon.curve.is_quirk() {
                        rt.FillRoundedRectangle(&badge_rr, &badge_quirk_bg);
                        draw_text(&rt, badge_txt, &st.fmt_badge, badge_rr.rect, &badge_quirk_fg);
                    } else {
                        rt.FillRoundedRectangle(&badge_rr, &badge_std_bg);
                        draw_text(&rt, badge_txt, &st.fmt_badge, badge_rr.rect, &muted);
                    }

                    let raw_info = format!("VCP {}", mon.raw_val);
                    draw_text(
                        &rt,
                        &raw_info,
                        &st.fmt_small,
                        D2D_RECT_F {
                            left: l + 82.0,
                            top: t + 30.0,
                            right: l + 160.0,
                            bottom: t + 49.0,
                        },
                        &muted,
                    );

                    let pct_str = format!("{}%", mon.logical_pct);
                    draw_text(
                        &rt,
                        &pct_str,
                        &st.fmt_pct,
                        D2D_RECT_F {
                            left: r - 82.0,
                            top: t + 10.0,
                            right: r - 16.0,
                            bottom: t + 42.0,
                        },
                        &white,
                    );

                    // Capsule slider
                    let (tl, _tt, tr, _tb) = track_bounds(i);
                    let ty = t + 61.0;
                    let th = 7.0;
                    let track_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: tl,
                            top: ty - th / 2.0,
                            right: tr,
                            bottom: ty + th / 2.0,
                        },
                        radiusX: 3.5,
                        radiusY: 3.5,
                    };
                    rt.FillRoundedRectangle(&track_rr, &track_bg);

                    let frac = (mon.logical_pct as f32 / 100.0).clamp(0.0, 1.0);
                    let thumb_x = tl + frac * (tr - tl);
                    if thumb_x > tl + 2.0 {
                        let fill_rr = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: tl,
                                top: ty - th / 2.0,
                                right: thumb_x,
                                bottom: ty + th / 2.0,
                            },
                            radiusX: 3.5,
                            radiusY: 3.5,
                        };
                        if let Some(grad) = make_amber_gradient(&rt, tl, tr, ty) {
                            rt.FillRoundedRectangle(&fill_rr, &grad);
                        } else {
                            rt.FillRoundedRectangle(&fill_rr, &gold);
                        }
                    }

                    let halo_r = if st.dragging_card == Some(i) { 11.5 } else { 9.5 };
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: thumb_x, y: ty },
                            radiusX: halo_r,
                            radiusY: halo_r,
                        },
                        &thumb_halo,
                    );
                    let thumb_r = if st.dragging_card == Some(i) { 7.5 } else { 6.5 };
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: thumb_x, y: ty },
                            radiusX: thumb_r,
                            radiusY: thumb_r,
                        },
                        &white,
                    );
                }
            }

            // Bottom presets
            for (idx, (_, label)) in PRESETS.iter().enumerate() {
                let (pl, pt, pr, pb) = preset_rect(idx, st.monitors.len());
                let prr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: pl, top: pt, right: pr, bottom: pb },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                if st.hover_preset == Some(idx) {
                    rt.FillRoundedRectangle(&prr, &pill_hover);
                    rt.DrawRoundedRectangle(&prr, &gold, 1.0, None);
                } else {
                    rt.FillRoundedRectangle(&prr, &pill_bg);
                    rt.DrawRoundedRectangle(&prr, &card_border, 1.0, None);
                }
                draw_text(&rt, label, &st.fmt_badge, prr.rect, &white);
            }

            let _ = rt.EndDraw(None, None);
            let _ = ValidateRect(st.flyout_hwnd, None);
        }
    }

    fn render_hud(st: &mut SharedState) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(st.hud_hwnd, &mut rc);
        }
        let px_w = (rc.right - rc.left).max(1) as u32;
        let px_h = (rc.bottom - rc.top).max(1) as u32;
        let Some(rt) = ensure_rt(&st.d2d_factory, st.hud_hwnd, &mut st.hud_rt) else {
            return;
        };

        unsafe {
            let _ = rt.Resize(&D2D_SIZE_U {
                width: px_w,
                height: px_h,
            });
            rt.SetDpi(96.0 * st.dpi_scale, 96.0 * st.dpi_scale);
            rt.BeginDraw();
            rt.Clear(Some(&c(0.10, 0.11, 0.14, 0.84)));

            let white = rt.CreateSolidColorBrush(&c(0.97, 0.98, 1.0, 1.0), None).unwrap();
            let muted = rt.CreateSolidColorBrush(&c(0.72, 0.75, 0.82, 1.0), None).unwrap();
            let gold = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 1.0), None).unwrap();
            let track_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.16), None).unwrap();

            draw_sun_glyph(&rt, &gold, 24.0, 22.0, 9.0);
            draw_text(
                &rt,
                &st.hud_text,
                &st.fmt_label,
                D2D_RECT_F {
                    left: 42.0,
                    top: 9.0,
                    right: 196.0,
                    bottom: 32.0,
                },
                &white,
            );
            draw_text(
                &rt,
                &st.hud_sub,
                &st.fmt_small,
                D2D_RECT_F {
                    left: 170.0,
                    top: 9.0,
                    right: 244.0,
                    bottom: 32.0,
                },
                &muted,
            );

            let tl = 16.0f32;
            let tr = 244.0f32;
            let ty = 42.0f32;
            let track_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: tl, top: ty - 3.0, right: tr, bottom: ty + 3.0 },
                radiusX: 3.0,
                radiusY: 3.0,
            };
            rt.FillRoundedRectangle(&track_rr, &track_bg);

            let fill_x = tl + (st.hud_pct.min(100) as f32 / 100.0) * (tr - tl);
            if fill_x > tl + 1.0 {
                let fill_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: tl, top: ty - 3.0, right: fill_x, bottom: ty + 3.0 },
                    radiusX: 3.0,
                    radiusY: 3.0,
                };
                if let Some(grad) = make_amber_gradient(&rt, tl, tr, ty) {
                    rt.FillRoundedRectangle(&fill_rr, &grad);
                } else {
                    rt.FillRoundedRectangle(&fill_rr, &gold);
                }
            }

            let _ = rt.EndDraw(None, None);
            let _ = ValidateRect(st.hud_hwnd, None);
        }
    }

    fn settings_slot_rect(slot: HotkeySlot) -> (f32, f32, f32, f32) {
        let y = if slot == HotkeySlot::Up { 56.0 } else { 104.0 };
        (134.0, y, SETTINGS_W - 18.0, y + 36.0)
    }

    fn settings_toggle_rect() -> (f32, f32, f32, f32) {
        (18.0, 154.0, 184.0, 184.0)
    }

    fn settings_step_minus_rect() -> (f32, f32, f32, f32) {
        (258.0, 154.0, 286.0, 184.0)
    }

    fn settings_step_plus_rect() -> (f32, f32, f32, f32) {
        (330.0, 154.0, 358.0, 184.0)
    }

    fn settings_close_rect() -> (f32, f32, f32, f32) {
        (SETTINGS_W - 40.0, 10.0, SETTINGS_W - 12.0, 36.0)
    }

    fn settings_footer_btn_rect(idx: usize) -> (f32, f32, f32, f32) {
        match idx {
            0 => (18.0, 222.0, 114.0, 254.0),   // 恢复默认
            1 => (184.0, 222.0, 254.0, 254.0), // 取消
            _ => (264.0, 222.0, 358.0, 254.0), // 保存应用
        }
    }

    fn in_rect(x: f32, y: f32, r: (f32, f32, f32, f32)) -> bool {
        x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
    }

    fn render_settings(st: &mut SharedState) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(st.settings_hwnd, &mut rc);
        }
        let px_w = (rc.right - rc.left).max(1) as u32;
        let px_h = (rc.bottom - rc.top).max(1) as u32;
        let Some(rt) = ensure_rt(&st.d2d_factory, st.settings_hwnd, &mut st.settings_rt) else {
            return;
        };

        unsafe {
            let _ = rt.Resize(&D2D_SIZE_U {
                width: px_w,
                height: px_h,
            });
            rt.SetDpi(96.0 * st.dpi_scale, 96.0 * st.dpi_scale);
            rt.BeginDraw();
            rt.Clear(Some(&c(0.10, 0.11, 0.14, 0.86)));

            let white = rt.CreateSolidColorBrush(&c(0.97, 0.98, 1.0, 1.0), None).unwrap();
            let muted = rt.CreateSolidColorBrush(&c(0.68, 0.72, 0.78, 1.0), None).unwrap();
            let gold = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 1.0), None).unwrap();
            let err_brush = rt.CreateSolidColorBrush(&c(0.98, 0.44, 0.44, 1.0), None).unwrap();
            let box_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.07), None).unwrap();
            let box_border = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.14), None).unwrap();
            let rec_bg = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 0.16), None).unwrap();
            let pill_bg = rt.CreateSolidColorBrush(&c(1.0, 1.0, 1.0, 0.08), None).unwrap();
            let pill_hover = rt.CreateSolidColorBrush(&c(0.98, 0.75, 0.18, 0.24), None).unwrap();
            let primary_bg = rt.CreateSolidColorBrush(&c(0.96, 0.65, 0.08, 0.88), None).unwrap();
            let primary_fg = rt.CreateSolidColorBrush(&c(0.08, 0.09, 0.11, 1.0), None).unwrap();

            draw_sun_glyph(&rt, &gold, 28.0, 24.0, 8.5);
            draw_text(
                &rt,
                "快捷键与步长设置",
                &st.fmt_title,
                D2D_RECT_F {
                    left: 44.0,
                    top: 11.0,
                    right: SETTINGS_W - 44.0,
                    bottom: 37.0,
                },
                &white,
            );
            let cr = settings_close_rect();
            draw_text(
                &rt,
                "×",
                &st.fmt_title,
                D2D_RECT_F { left: cr.0, top: cr.1, right: cr.2, bottom: cr.3 },
                &muted,
            );

            for (slot, label, raw_spec) in [
                (HotkeySlot::Up, "增加亮度 (+)", &st.settings_ui.draft_up),
                (HotkeySlot::Down, "降低亮度 (-)", &st.settings_ui.draft_down),
            ] {
                let (l, t, r, b) = settings_slot_rect(slot);
                draw_text(
                    &rt,
                    label,
                    &st.fmt_label,
                    D2D_RECT_F { left: 18.0, top: t, right: l - 10.0, bottom: b },
                    &white,
                );
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: l, top: t, right: r, bottom: b },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                let is_rec = st.settings_ui.recording == Some(slot);
                rt.FillRoundedRectangle(&rr, if is_rec { &rec_bg } else { &box_bg });
                rt.DrawRoundedRectangle(
                    &rr,
                    if is_rec { &gold } else { &box_border },
                    if is_rec { 1.4 } else { 1.0 },
                    None,
                );
                let shown = if is_rec {
                    "请按下新组合键 (Esc 取消)".to_string()
                } else {
                    parse_hotkey(raw_spec)
                        .map(|p| p.display)
                        .unwrap_or_else(|_| raw_spec.clone())
                };
                draw_text(
                    &rt,
                    &shown,
                    &st.fmt_badge,
                    D2D_RECT_F { left: l + 8.0, top: t, right: r - 8.0, bottom: b },
                    if is_rec { &gold } else { &white },
                );
            }

            // Enable toggle & step size
            let tr = settings_toggle_rect();
            let toggle_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: tr.0, top: tr.1, right: tr.2, bottom: tr.3 },
                radiusX: 7.0,
                radiusY: 7.0,
            };
            rt.FillRoundedRectangle(
                &toggle_rr,
                if st.settings_ui.draft_enabled { &rec_bg } else { &pill_bg },
            );
            let toggle_txt = if st.settings_ui.draft_enabled {
                "全局快捷键：已启用"
            } else {
                "全局快捷键：已禁用"
            };
            draw_text(
                &rt,
                toggle_txt,
                &st.fmt_badge,
                toggle_rr.rect,
                if st.settings_ui.draft_enabled { &gold } else { &muted },
            );

            draw_text(
                &rt,
                "步长",
                &st.fmt_small,
                D2D_RECT_F { left: 204.0, top: 154.0, right: 252.0, bottom: 184.0 },
                &muted,
            );
            for (btn_idx, rect_tup, txt) in [
                (10usize, settings_step_minus_rect(), "-"),
                (11usize, settings_step_plus_rect(), "+"),
            ] {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: rect_tup.0, top: rect_tup.1, right: rect_tup.2, bottom: rect_tup.3 },
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                rt.FillRoundedRectangle(
                    &rr,
                    if st.settings_ui.hover_btn == Some(btn_idx) { &pill_hover } else { &pill_bg },
                );
                draw_text(&rt, txt, &st.fmt_badge, rr.rect, &white);
            }
            let step_txt = format!("{}%", st.settings_ui.draft_step);
            draw_text(
                &rt,
                &step_txt,
                &st.fmt_badge,
                D2D_RECT_F { left: 288.0, top: 154.0, right: 328.0, bottom: 184.0 },
                &white,
            );

            // Status / error hint
            draw_text(
                &rt,
                &st.settings_ui.status_msg,
                &st.fmt_badge,
                D2D_RECT_F { left: 16.0, top: 191.0, right: SETTINGS_W - 16.0, bottom: 215.0 },
                if st.settings_ui.status_is_err { &err_brush } else { &muted },
            );

            // Footer buttons
            for (idx, title) in [(0usize, "恢复默认"), (1usize, "取消"), (2usize, "保存并应用")] {
                let b = settings_footer_btn_rect(idx);
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: b.0, top: b.1, right: b.2, bottom: b.3 },
                    radiusX: 8.0,
                    radiusY: 8.0,
                };
                let hovered = st.settings_ui.hover_btn == Some(idx);
                if idx == 2 {
                    rt.FillRoundedRectangle(&rr, &primary_bg);
                    draw_text(&rt, title, &st.fmt_badge, rr.rect, &primary_fg);
                } else {
                    rt.FillRoundedRectangle(&rr, if hovered { &pill_hover } else { &pill_bg });
                    draw_text(&rt, title, &st.fmt_badge, rr.rect, &white);
                }
            }

            let _ = rt.EndDraw(None, None);
            let _ = ValidateRect(st.settings_hwnd, None);
        }
    }

    fn open_hotkey_settings() {
        let info = APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return None };
            // Pause active global hotkeys so recording any combo won't trigger or conflict with self.
            unregister_hotkeys(st.host_hwnd);
            st.settings_ui = HotkeySettingsState {
                draft_up: st.cfg.hotkey_up.clone(),
                draft_down: st.cfg.hotkey_down.clone(),
                draft_enabled: st.cfg.hotkey_enabled,
                draft_step: st.cfg.step_percent,
                recording: None,
                hover_btn: None,
                status_msg: "点击上方方框直接按键录制，也可编辑 config.json".to_string(),
                status_is_err: false,
            };

            let scale = unsafe {
                let d = GetDpiForWindow(st.settings_hwnd);
                if d == 0 { 1.0 } else { d as f32 / 96.0 }
            };
            st.dpi_scale = scale;
            let px_w = (SETTINGS_W * scale).round() as i32;
            let px_h = (SETTINGS_H * scale).round() as i32;
            Some((st.flyout_hwnd, st.settings_hwnd, px_w, px_h))
        });

        let Some((flyout_hwnd, settings_hwnd, px_w, px_h)) = info else { return };
        let mut wa = RECT::default();
        unsafe {
            let _ = ShowWindow(flyout_hwnd, SW_HIDE);
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut wa as *mut RECT as *mut c_void),
                Default::default(),
            );
            let x = wa.left + (wa.right - wa.left - px_w) / 2;
            let y = wa.top + (wa.bottom - wa.top - px_h) / 2;
            let _ = SetWindowPos(
                settings_hwnd,
                HWND_TOPMOST,
                x,
                y,
                px_w,
                px_h,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(settings_hwnd);
        }
        APP.with(|cell| {
            if let Some(st) = cell.borrow_mut().as_mut() {
                render_settings(st);
            }
        });
    }

    fn close_hotkey_settings(restore_existing: bool) {
        let hwnd_opt = APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return None };
            st.settings_ui.recording = None;
            if restore_existing {
                st.hotkey_reg_ok = register_hotkeys(st.host_hwnd, &st.cfg);
            }
            Some(st.settings_hwnd)
        });
        if let Some(hwnd) = hwnd_opt {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    fn save_hotkey_settings() {
        let mut hud_ok: Option<(String, HWND, Option<HWND>)> = None;
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };

            let Ok(up) = parse_hotkey(&st.settings_ui.draft_up) else {
                st.settings_ui.status_msg = "增加亮度快捷键格式无效".to_string();
                st.settings_ui.status_is_err = true;
                render_settings(st);
                return;
            };
            let Ok(down) = parse_hotkey(&st.settings_ui.draft_down) else {
                st.settings_ui.status_msg = "降低亮度快捷键格式无效".to_string();
                st.settings_ui.status_is_err = true;
                render_settings(st);
                return;
            };
            if up.canonical == down.canonical {
                st.settings_ui.status_msg = "增加与降低快捷键不能相同".to_string();
                st.settings_ui.status_is_err = true;
                render_settings(st);
                return;
            }

            let mut candidate = st.cfg.clone();
            candidate.hotkey_up = up.canonical;
            candidate.hotkey_down = down.canonical;
            candidate.hotkey_enabled = st.settings_ui.draft_enabled;
            candidate.step_percent = st.settings_ui.draft_step.clamp(1, 25);

            let (up_ok, down_ok) = register_hotkeys(st.host_hwnd, &candidate);
            if candidate.hotkey_enabled && (!up_ok || !down_ok) {
                st.hotkey_reg_ok = register_hotkeys(st.host_hwnd, &st.cfg);
                let which = match (up_ok, down_ok) {
                    (false, false) => "两组快捷键均被系统或其他软件占用",
                    (false, true) => "增加亮度快捷键已被占用，请更换组合",
                    _ => "降低亮度快捷键已被占用，请更换组合",
                };
                st.settings_ui.status_msg = which.to_string();
                st.settings_ui.status_is_err = true;
                render_settings(st);
                return;
            }

            st.cfg = candidate;
            st.hotkey_reg_ok = (up_ok, down_ok);
            if let Some(w) = st.worker.as_ref() {
                w.update_config(st.cfg.clone());
            }
            if let Err(e) = st.cfg.save() {
                st.settings_ui.status_msg = e;
                st.settings_ui.status_is_err = true;
                render_settings(st);
                return;
            }
            let (_, _, summary) = hotkey_display_labels(&st.cfg);
            let flyout_vis = unsafe { IsWindowVisible(st.flyout_hwnd).as_bool() };
            hud_ok = Some((summary, st.settings_hwnd, if flyout_vis { Some(st.flyout_hwnd) } else { None }));
        });
        if let Some((summary, settings_hwnd, flyout_vis)) = hud_ok {
            unsafe {
                let _ = ShowWindow(settings_hwnd, SW_HIDE);
            }
            if flyout_vis.is_some() {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        render_flyout(st);
                    }
                });
            }
            show_hud("快捷键已更新", &summary, 100);
        }
    }

    fn reload_config() {
        let mut msg_hud: Option<(String, String)> = None;
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            st.cfg = AppConfig::load();
            st.hotkey_reg_ok = register_hotkeys(st.host_hwnd, &st.cfg);
            if let Some(w) = st.worker.as_ref() {
                w.update_config(st.cfg.clone());
                st.last_sent_seq = w.request_refresh();
            }
            let (_, _, summary) = hotkey_display_labels(&st.cfg);
            let sub = if st.cfg.hotkey_enabled && (!st.hotkey_reg_ok.0 || !st.hotkey_reg_ok.1) {
                format!("{summary} (部分被占用)")
            } else {
                summary
            };
            msg_hud = Some(("配置已重载".to_string(), sub));
            if unsafe { IsWindowVisible(st.flyout_hwnd).as_bool() } {
                render_flyout(st);
            }
        });
        if let Some((t, s)) = msg_hud {
            show_hud(&t, &s, 100);
        }
    }

    fn update_tray_tooltip(st: &SharedState) {
        let tip = if st.monitors.is_empty() {
            "LumaTray - 未检测到 DDC/CI 显示器".to_string()
        } else if st.monitors.len() == 1 {
            let m = &st.monitors[0];
            format!("LumaTray · {}: {}% (VCP {})", m.display_name, m.logical_pct, m.raw_val)
        } else {
            let summary: Vec<String> = st
                .monitors
                .iter()
                .map(|m| format!("{} {}%", m.display_name, m.logical_pct))
                .collect();
            format!("LumaTray · {}", summary.join(" | "))
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: st.host_hwnd,
            uID: 1,
            uFlags: NIF_TIP,
            ..Default::default()
        };
        copy_wide(&mut nid.szTip, &tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn show_flyout() {
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            st.hover_preset = None;
            st.dragging_card = None;
            st.last_deactivated_at = None;
            st.suppress_next_open = false;
            if let Some(w) = st.worker.as_ref() {
                st.last_sent_seq = w.request_refresh();
            }
            update_tray_tooltip(st);

            let dip_h = flyout_height(st.monitors.len());
            let scale = unsafe {
                let d = GetDpiForWindow(st.flyout_hwnd);
                if d == 0 { 1.0 } else { d as f32 / 96.0 }
            };
            st.dpi_scale = scale;
            let px_w = (FLYOUT_W * scale).round() as i32;
            let px_h = (dip_h * scale).round() as i32;

            let mut wa = RECT::default();
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some(&mut wa as *mut RECT as *mut c_void),
                    Default::default(),
                );
                let x = wa.right - px_w - (14.0 * scale).round() as i32;
                let y = wa.bottom - px_h - (12.0 * scale).round() as i32;
                let _ = SetWindowPos(
                    st.flyout_hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    px_w,
                    px_h,
                    SWP_SHOWWINDOW,
                );
                let _ = SetForegroundWindow(st.flyout_hwnd);
            }
            render_flyout(st);
        });
    }

    fn on_tray_lbutton_down() {
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            let visible = unsafe { IsWindowVisible(st.flyout_hwnd).as_bool() };
            let just_deactivated = st
                .last_deactivated_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(250));
            if visible || just_deactivated {
                // Capture that this click began while closing the flyout so slow
                // mouse-button holds on the tray icon will not re-open on LBUTTONUP.
                st.suppress_next_open = true;
                st.last_deactivated_at = None;
            } else {
                st.suppress_next_open = false;
            }
        });
    }

    fn toggle_flyout() {
        enum Action {
            Show,
            Hide(HWND),
            Skip,
        }

        let action = APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else {
                return Action::Skip;
            };
            let visible = unsafe { IsWindowVisible(st.flyout_hwnd).as_bool() };
            if visible {
                st.dragging_card = None;
                st.hover_preset = None;
                st.last_deactivated_at = None;
                st.suppress_next_open = false;
                Action::Hide(st.flyout_hwnd)
            } else if st.suppress_next_open
                || st
                    .last_deactivated_at
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
            {
                st.suppress_next_open = false;
                st.last_deactivated_at = None;
                Action::Skip
            } else {
                Action::Show
            }
        });

        match action {
            Action::Show => show_flyout(),
            Action::Hide(hwnd) => unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            },
            Action::Skip => {}
        }
    }

    fn show_hud(title: &str, sub: &str, pct: u32) {
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            st.hud_text = title.to_string();
            st.hud_sub = sub.to_string();
            st.hud_pct = pct.min(100);

            let scale = unsafe {
                let d = GetDpiForWindow(st.hud_hwnd);
                if d == 0 { 1.0 } else { d as f32 / 96.0 }
            };
            st.dpi_scale = scale;
            let px_w = (260.0 * scale).round() as i32;
            let px_h = (56.0 * scale).round() as i32;

            let mut wa = RECT::default();
            unsafe {
                let _ = SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some(&mut wa as *mut RECT as *mut c_void),
                    Default::default(),
                );
                let x = wa.left + (wa.right - wa.left - px_w) / 2;
                let y = wa.bottom - px_h - (36.0 * scale).round() as i32;
                let _ = SetWindowPos(
                    st.hud_hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    px_w,
                    px_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = SetTimer(st.host_hwnd, TIMER_HIDE_HUD, 1350, None);
            }
            render_hud(st);
        });
    }

    fn set_blackout(st: &mut SharedState, on: bool) {
        if st.blackout_active == on {
            return;
        }
        st.blackout_active = on;
        unsafe {
            if on {
                let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
                let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
                let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
                let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
                let _ = ShowWindow(st.flyout_hwnd, SW_HIDE);
                let _ = ShowWindow(st.hud_hwnd, SW_HIDE);
                let _ = KillTimer(st.host_hwnd, TIMER_HIDE_HUD);
                let _ = SetWindowPos(
                    st.blackout_hwnd,
                    HWND_TOPMOST,
                    vx,
                    vy,
                    vw,
                    vh,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                let _ = ShowWindow(st.blackout_hwnd, SW_HIDE);
            }
        }
    }

    fn step_brightness(delta: i32) {
        let mut hud_payload: Option<(String, String, u32)> = None;
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            for m in &mut st.monitors {
                let next_pct = (m.logical_pct as i32 + delta).clamp(0, 100) as u32;
                m.logical_pct = next_pct;
                m.raw_val = m.curve.logical_to_raw(next_pct, m.reported_max);
            }
            if let Some(w) = st.worker.as_ref() {
                st.last_sent_seq = w.request_delta(delta);
            }
            let all_zero = !st.monitors.is_empty() && st.monitors.iter().all(|m| m.logical_pct == 0);
            if (st.cfg.blackout_at_zero || st.cfg.power_off_at_zero) && all_zero && delta < 0 {
                set_blackout(st, true);
                update_tray_tooltip(st);
                return;
            }
            if delta > 0 && st.blackout_active {
                set_blackout(st, false);
            }
            update_tray_tooltip(st);
            if unsafe { IsWindowVisible(st.flyout_hwnd).as_bool() } {
                render_flyout(st);
            }
            if let Some(m) = st.monitors.first() {
                hud_payload = Some((
                    format!("{}  {}%", m.display_name, m.logical_pct),
                    format!("VCP {}", m.raw_val),
                    m.logical_pct,
                ));
            } else {
                hud_payload = Some(("未检测到 DDC 显示器".to_string(), "".to_string(), 0));
            }
        });
        if let Some((t, s, p)) = hud_payload {
            show_hud(&t, &s, p);
        }
    }

    fn is_autostart_enabled() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let exists = RegQueryValueExW(hkey, w!("LumaTray"), None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            exists
        }
    }

    fn toggle_autostart() {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                0,
                KEY_SET_VALUE | KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return;
            }
            let exists = RegQueryValueExW(hkey, w!("LumaTray"), None, None, None, None).is_ok();
            if exists {
                let _ = RegDeleteValueW(hkey, w!("LumaTray"));
            } else if let Ok(exe) = std::env::current_exe() {
                let quoted = format!("\"{}\"", exe.display());
                let mut wide: Vec<u16> = quoted.encode_utf16().collect();
                wide.push(0);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, w!("LumaTray"), 0, REG_SZ, Some(bytes));
            }
            let _ = RegCloseKey(hkey);
        }
    }

    fn open_config_dir() {
        AppConfig::ensure_default_file();
        if let Some(dir) = AppConfig::config_path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            let mut wide: Vec<u16> = dir.to_string_lossy().encode_utf16().collect();
            wide.push(0);
            unsafe {
                let _ = ShellExecuteW(
                    HWND::default(),
                    w!("open"),
                    PCWSTR(wide.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOW,
                );
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        let mut w: Vec<u16> = s.encode_utf16().collect();
        w.push(0);
        w
    }

    fn show_tray_menu(hwnd: HWND) {
        let (step, up_disp, down_disp, enabled) = APP.with(|cell| {
            let borrow = cell.borrow();
            if let Some(st) = borrow.as_ref() {
                let (u, d, _) = hotkey_display_labels(&st.cfg);
                (st.cfg.step_percent, u, d, st.cfg.hotkey_enabled)
            } else {
                (5, "Ctrl+Win+↑".to_string(), "Ctrl+Win+↓".to_string(), true)
            }
        });
        let up_label = if enabled {
            format!("增加亮度 +{step}%  ({up_disp})")
        } else {
            format!("增加亮度 +{step}%")
        };
        let down_label = if enabled {
            format!("降低亮度 -{step}%  ({down_disp})")
        } else {
            format!("降低亮度 -{step}%")
        };
        let up_w = to_wide(&up_label);
        let down_w = to_wide(&down_label);

        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, w!("显示亮度滑块"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_UP, PCWSTR(up_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_DOWN, PCWSTR(down_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_HOTKEY_SETTINGS, w!("自定义快捷键与步长..."));
            let auto_flag = if is_autostart_enabled() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, auto_flag, CMD_AUTOSTART, w!("开机自启动"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_RELOAD_CFG, w!("重载配置 (config.json)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN_CFG, w!("打开配置目录 (config.json)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("退出 LumaTray"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
            let _ = DestroyMenu(menu);
        }
    }

    fn lparam_dip(lparam: LPARAM, scale: f32) -> (f32, f32) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
        (x, y)
    }

    unsafe extern "system" fn host_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAYICON => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONDOWN {
                    on_tray_lbutton_down();
                    return LRESULT(0);
                } else if ev == WM_LBUTTONUP {
                    toggle_flyout();
                    return LRESULT(0);
                } else if ev == WM_RBUTTONUP {
                    show_tray_menu(hwnd);
                    return LRESULT(0);
                }
            }
            WM_COMMAND => {
                let cmd = wparam.0 & 0xFFFF;
                match cmd {
                    CMD_SHOW => show_flyout(),
                    CMD_UP => step_brightness(APP.with(|c| c.borrow().as_ref().map(|s| s.cfg.step_percent).unwrap_or(5))),
                    CMD_DOWN => step_brightness(-APP.with(|c| c.borrow().as_ref().map(|s| s.cfg.step_percent).unwrap_or(5))),
                    CMD_HOTKEY_SETTINGS => open_hotkey_settings(),
                    CMD_RELOAD_CFG => reload_config(),
                    CMD_AUTOSTART => toggle_autostart(),
                    CMD_OPEN_CFG => open_config_dir(),
                    CMD_EXIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_HOTKEY => {
                let id = wparam.0 as i32;
                if id == HOTKEY_UP || id == HOTKEY_DOWN {
                    let now = Instant::now();
                    let delta_opt = APP.with(|cell| {
                        let mut borrow = cell.borrow_mut();
                        let Some(st) = borrow.as_mut() else { return None };
                        let same_dir = st.last_hotkey_id == Some(id);
                        let since_last = st.last_hotkey_at.map(|t| now.duration_since(t));
                        let is_repeat =
                            same_dir && since_last.is_some_and(|d| d < Duration::from_millis(260));
                        // Throttle OS key auto-repeat (~90ms) to align with the I2C worker cooldown.
                        if is_repeat && since_last.is_some_and(|d| d < Duration::from_millis(90)) {
                            return None;
                        }
                        st.last_hotkey_id = Some(id);
                        st.last_hotkey_at = Some(now);
                        let step = st.cfg.step_percent;
                        Some(if id == HOTKEY_UP { step } else { -step })
                    });
                    if let Some(delta) = delta_opt {
                        step_brightness(delta);
                    }
                    return LRESULT(0);
                }
            }
            WM_DDC_SYNCED => {
                let mut hud_refresh: Option<(String, String, u32)> = None;
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let synced = st.worker.as_ref().and_then(|w| w.take_latest());
                    let Some((done_seq, mons)) = synced else { return };
                    if done_seq == st.last_sent_seq {
                        st.monitors = mons;
                        update_tray_tooltip(st);
                        if IsWindowVisible(st.flyout_hwnd).as_bool() {
                            render_flyout(st);
                        }
                        if !st.blackout_active && IsWindowVisible(st.hud_hwnd).as_bool() {
                            if let Some(m) = st.monitors.first() {
                                hud_refresh = Some((
                                    format!("{}  {}%", m.display_name, m.logical_pct),
                                    format!("VCP {}", m.raw_val),
                                    m.logical_pct,
                                ));
                            }
                        }
                    }
                });
                if let Some((t, s, p)) = hud_refresh {
                    show_hud(&t, &s, p);
                }
                return LRESULT(0);
            }
            WM_DISPLAYCHANGE => {
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(st) = borrow.as_mut() {
                        if st.blackout_active {
                            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
                            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
                            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
                            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
                            let _ = SetWindowPos(
                                st.blackout_hwnd,
                                HWND_TOPMOST,
                                vx,
                                vy,
                                vw,
                                vh,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                        }
                        if let Some(w) = st.worker.as_ref() {
                            st.last_sent_seq = w.request_refresh();
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_TIMER => {
                if wparam.0 == TIMER_HIDE_HUD {
                    let _ = KillTimer(hwnd, TIMER_HIDE_HUD);
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            let _ = ShowWindow(st.hud_hwnd, SW_HIDE);
                        }
                    });
                    return LRESULT(0);
                }
            }
            WM_DESTROY => {
                unregister_hotkeys(hwnd);
                APP.with(|cell| {
                    if let Some(mut st) = cell.borrow_mut().take() {
                        let nid = NOTIFYICONDATAW {
                            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                            hWnd: hwnd,
                            uID: 1,
                            ..Default::default()
                        };
                        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                        set_blackout(&mut st, false);
                        if !st.tray_icon.is_invalid() {
                            let _ = DestroyIcon(st.tray_icon);
                        }
                        drop(st.worker.take());
                    }
                });
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn flyout_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        render_flyout(st);
                    }
                });
                return LRESULT(0);
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                    let was_visible = IsWindowVisible(hwnd).as_bool();
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            st.dragging_card = None;
                            if was_visible {
                                st.last_deactivated_at = Some(Instant::now());
                            }
                        }
                    });
                    if was_visible {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == VK_ESCAPE.0 {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    APP.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            st.last_deactivated_at = None;
            st.suppress_next_open = false;
                        }
                    });
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let mut open_settings = false;
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let (x, y) = lparam_dip(lparam, st.dpi_scale);

                    if x >= 160.0 && x <= FLYOUT_W - PAD_X && y >= 6.0 && y <= 38.0 {
                        open_settings = true;
                        return;
                    }

                    // Check monitor sliders
                    for i in 0..st.monitors.len() {
                        let (tl, tt, tr, tb) = track_bounds(i);
                        if x >= tl - 10.0 && x <= tr + 10.0 && y >= tt - 8.0 && y <= tb + 8.0 {
                            st.dragging_card = Some(i);
                            let pct = (((x - tl) / (tr - tl)).clamp(0.0, 1.0) * 100.0).round() as u32;
                            if let Some(m) = st.monitors.get_mut(i) {
                                m.logical_pct = pct;
                                m.raw_val = m.curve.logical_to_raw(pct, m.reported_max);
                            }
                            if let Some(w) = st.worker.as_ref() {
                                st.last_sent_seq = w.request_set(Some(i), pct);
                            }
                            let all_zero = !st.monitors.is_empty() && st.monitors.iter().all(|m| m.logical_pct == 0);
                            if (st.cfg.blackout_at_zero || st.cfg.power_off_at_zero) && all_zero {
                                set_blackout(st, true);
                                return;
                            }
                            if st.blackout_active {
                                set_blackout(st, false);
                            }
                            let _ = SetCapture(hwnd);
                            render_flyout(st);
                            return;
                        }
                    }

                    // Check preset pills
                    for (idx, (preset_pct, _)) in PRESETS.iter().enumerate() {
                        let (pl, pt, pr, pb) = preset_rect(idx, st.monitors.len());
                        if x >= pl && x <= pr && y >= pt && y <= pb {
                            for m in &mut st.monitors {
                                m.logical_pct = *preset_pct;
                                m.raw_val = m.curve.logical_to_raw(*preset_pct, m.reported_max);
                            }
                            if let Some(w) = st.worker.as_ref() {
                                st.last_sent_seq = w.request_set(None, *preset_pct);
                            }
                            if *preset_pct > 0 && st.blackout_active {
                                set_blackout(st, false);
                            } else if (st.cfg.blackout_at_zero || st.cfg.power_off_at_zero) && *preset_pct == 0 {
                                set_blackout(st, true);
                                return;
                            }
                            render_flyout(st);
                            return;
                        }
                    }
                });
                if open_settings {
                    open_hotkey_settings();
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let (x, y) = lparam_dip(lparam, st.dpi_scale);

                    if let Some(i) = st.dragging_card {
                        let (tl, _, tr, _) = track_bounds(i);
                        let pct = (((x - tl) / (tr - tl)).clamp(0.0, 1.0) * 100.0).round() as u32;
                        if let Some(m) = st.monitors.get_mut(i) {
                            if m.logical_pct != pct {
                                m.logical_pct = pct;
                                m.raw_val = m.curve.logical_to_raw(pct, m.reported_max);
                                if let Some(w) = st.worker.as_ref() {
                                    st.last_sent_seq = w.request_set(Some(i), pct);
                                }
                                let all_zero = !st.monitors.is_empty() && st.monitors.iter().all(|m| m.logical_pct == 0);
                                if (st.cfg.blackout_at_zero || st.cfg.power_off_at_zero) && all_zero {
                                    st.dragging_card = None;
                                    let _ = ReleaseCapture();
                                    set_blackout(st, true);
                                    return;
                                }
                                if st.blackout_active {
                                    set_blackout(st, false);
                                }
                                render_flyout(st);
                            }
                        }
                        return;
                    }

                    let mut new_hover = None;
                    for idx in 0..PRESETS.len() {
                        let (pl, pt, pr, pb) = preset_rect(idx, st.monitors.len());
                        if x >= pl && x <= pr && y >= pt && y <= pb {
                            new_hover = Some(idx);
                            break;
                        }
                    }
                    if new_hover != st.hover_preset {
                        st.hover_preset = new_hover;
                        render_flyout(st);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(st) = borrow.as_mut() {
                        if st.dragging_card.take().is_some() {
                            if let Some((idx, pct)) = st.monitors.first().map(|m| (m.index, m.logical_pct)) {
                                let _ = (idx, pct);
                            }
                            render_flyout(st);
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta_raw = ((wparam.0 >> 16) & 0xFFFF) as i16;
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let step = if delta_raw > 0 { st.cfg.step_percent } else { -st.cfg.step_percent };
                    if let Some(m) = st.monitors.first_mut() {
                        let next = (m.logical_pct as i32 + step).clamp(0, 100) as u32;
                        m.logical_pct = next;
                        m.raw_val = m.curve.logical_to_raw(next, m.reported_max);
                        let m_idx = m.index;
                        if let Some(w) = st.worker.as_ref() {
                            st.last_sent_seq = w.request_set(Some(m_idx), next);
                        }
                        if (st.cfg.blackout_at_zero || st.cfg.power_off_at_zero) && next == 0 && step < 0 {
                            set_blackout(st, true);
                            return;
                        }
                        if next > 0 && st.blackout_active {
                            set_blackout(st, false);
                        }
                        render_flyout(st);
                    }
                });
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn blackout_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let brush = CreateSolidBrush(COLORREF(0));
            let _ = FillRect(hdc, &ps.rcPaint, brush);
            let _ = DeleteObject(brush);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn hud_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            APP.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    render_hud(st);
                }
            });
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn settings_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                APP.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        render_settings(st);
                    }
                });
                return LRESULT(0);
            }
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && IsWindowVisible(hwnd).as_bool() {
                    close_hotkey_settings(true);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam.0 as u32;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let win = (GetKeyState(VK_LWIN.0 as i32) < 0) || (GetKeyState(VK_RWIN.0 as i32) < 0);

                // Ignore standalone modifier key presses while recording.
                if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                    return LRESULT(0);
                }

                let mut close_dlg = false;
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    if let Some(slot) = st.settings_ui.recording {
                        if !ctrl && !alt && !shift && !win && vk == VK_ESCAPE.0 as u32 {
                            st.settings_ui.recording = None;
                            st.settings_ui.status_msg = "已取消当前录制".to_string();
                            st.settings_ui.status_is_err = false;
                            render_settings(st);
                            return;
                        }
                        match hotkey_from_vk(ctrl, alt, shift, win, vk) {
                            Ok(parsed) => {
                                match slot {
                                    HotkeySlot::Up => st.settings_ui.draft_up = parsed.canonical.clone(),
                                    HotkeySlot::Down => st.settings_ui.draft_down = parsed.canonical.clone(),
                                }
                                st.settings_ui.recording = None;
                                st.settings_ui.status_msg = format!("已捕获 {}，点击「保存并应用」生效", parsed.display);
                                st.settings_ui.status_is_err = false;
                            }
                            Err(err) => {
                                st.settings_ui.status_msg = err;
                                st.settings_ui.status_is_err = true;
                            }
                        }
                        render_settings(st);
                    } else if vk == VK_ESCAPE.0 as u32 {
                        close_dlg = true;
                    }
                });
                if close_dlg {
                    close_hotkey_settings(true);
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let (x, y) = lparam_dip(lparam, st.dpi_scale);
                    let new_hover = if in_rect(x, y, settings_step_minus_rect()) {
                        Some(10)
                    } else if in_rect(x, y, settings_step_plus_rect()) {
                        Some(11)
                    } else if in_rect(x, y, settings_footer_btn_rect(0)) {
                        Some(0)
                    } else if in_rect(x, y, settings_footer_btn_rect(1)) {
                        Some(1)
                    } else if in_rect(x, y, settings_footer_btn_rect(2)) {
                        Some(2)
                    } else {
                        None
                    };
                    if new_hover != st.settings_ui.hover_btn {
                        st.settings_ui.hover_btn = new_hover;
                        render_settings(st);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                enum PostClick {
                    None,
                    Close,
                    Save,
                }
                let act = APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return PostClick::None };
                    let (x, y) = lparam_dip(lparam, st.dpi_scale);

                    if in_rect(x, y, settings_close_rect()) || in_rect(x, y, settings_footer_btn_rect(1)) {
                        return PostClick::Close;
                    }
                    if in_rect(x, y, settings_slot_rect(HotkeySlot::Up)) {
                        st.settings_ui.recording = Some(HotkeySlot::Up);
                        st.settings_ui.status_msg = "请按下「增加亮度」新快捷键组合...".to_string();
                        st.settings_ui.status_is_err = false;
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_slot_rect(HotkeySlot::Down)) {
                        st.settings_ui.recording = Some(HotkeySlot::Down);
                        st.settings_ui.status_msg = "请按下「降低亮度」新快捷键组合...".to_string();
                        st.settings_ui.status_is_err = false;
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_toggle_rect()) {
                        st.settings_ui.recording = None;
                        st.settings_ui.draft_enabled = !st.settings_ui.draft_enabled;
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_step_minus_rect()) {
                        st.settings_ui.recording = None;
                        st.settings_ui.draft_step = (st.settings_ui.draft_step - 1).max(1);
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_step_plus_rect()) {
                        st.settings_ui.recording = None;
                        st.settings_ui.draft_step = (st.settings_ui.draft_step + 1).min(25);
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_footer_btn_rect(0)) {
                        st.settings_ui.recording = None;
                        st.settings_ui.draft_up = "Ctrl+Win+Up".to_string();
                        st.settings_ui.draft_down = "Ctrl+Win+Down".to_string();
                        st.settings_ui.draft_enabled = true;
                        st.settings_ui.draft_step = 5;
                        st.settings_ui.status_msg = "已恢复默认预设，点击「保存并应用」生效".to_string();
                        st.settings_ui.status_is_err = false;
                        render_settings(st);
                        return PostClick::None;
                    }
                    if in_rect(x, y, settings_footer_btn_rect(2)) {
                        st.settings_ui.recording = None;
                        return PostClick::Save;
                    }
                    PostClick::None
                });
                match act {
                    PostClick::Close => close_hotkey_settings(true),
                    PostClick::Save => save_hotkey_settings(),
                    PostClick::None => {}
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn run_tray(cfg: AppConfig) -> i32 {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let hand = LoadCursorW(None, IDC_HAND).unwrap_or_default();
            let _ = &hand;

            let host_cls = w!("LumaTrayHostClass");
            let flyout_cls = w!("LumaTrayFlyoutClass");
            let hud_cls = w!("LumaTrayHudClass");
            let settings_cls = w!("LumaTraySettingsClass");
            let blackout_cls = w!("LumaTrayBlackoutClass");

            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(host_wndproc),
                hInstance: hinst.into(),
                lpszClassName: host_cls,
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(flyout_wndproc),
                hInstance: hinst.into(),
                hCursor: arrow,
                lpszClassName: flyout_cls,
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(hud_wndproc),
                hInstance: hinst.into(),
                hCursor: arrow,
                lpszClassName: hud_cls,
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(settings_wndproc),
                hInstance: hinst.into(),
                hCursor: arrow,
                lpszClassName: settings_cls,
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(blackout_wndproc),
                hInstance: hinst.into(),
                lpszClassName: blackout_cls,
                ..Default::default()
            });

            let host_hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                host_cls,
                w!("LumaTrayHost"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            )
            .unwrap();

            let flyout_hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                flyout_cls,
                w!("LumaTray"),
                WS_POPUP,
                0,
                0,
                356,
                180,
                None,
                None,
                hinst,
                None,
            )
            .unwrap();

            let hud_hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                hud_cls,
                w!("LumaTrayHud"),
                WS_POPUP,
                0,
                0,
                260,
                56,
                None,
                None,
                hinst,
                None,
            )
            .unwrap();

            let settings_hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                settings_cls,
                w!("LumaTray 快捷键设置"),
                WS_POPUP,
                0,
                0,
                376,
                272,
                None,
                None,
                hinst,
                None,
            )
            .unwrap();

            let blackout_hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                blackout_cls,
                w!("LumaTrayBlackout"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinst,
                None,
            )
            .unwrap();
            let _ = SetLayeredWindowAttributes(blackout_hwnd, COLORREF(0), 255, LWA_ALPHA);

            enable_win11_glass(flyout_hwnd);
            enable_win11_glass(hud_hwnd);
            enable_win11_glass(settings_hwnd);
            let _ = HideCaret(flyout_hwnd);

            let hotkey_reg_ok = register_hotkeys(host_hwnd, &cfg);

            let tray_icon = create_sun_tray_icon();
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();

            let monitors = list_monitors(&cfg);
            let worker = DdcWorker::spawn(
                cfg.clone(),
                monitors.clone(),
                host_hwnd.0 as isize,
                WM_DDC_SYNCED,
            );
            let settings_ui = HotkeySettingsState {
                draft_up: cfg.hotkey_up.clone(),
                draft_down: cfg.hotkey_down.clone(),
                draft_enabled: cfg.hotkey_enabled,
                draft_step: cfg.step_percent,
                recording: None,
                hover_btn: None,
                status_msg: String::new(),
                status_is_err: false,
            };
            let st = SharedState {
                cfg,
                monitors,
                worker: Some(worker),
                flyout_hwnd,
                hud_hwnd,
                settings_hwnd,
                blackout_hwnd,
                blackout_active: false,
                host_hwnd,
                tray_icon,
                fmt_title: build_text_format(&dwrite_factory, 14.5, true, false, DWRITE_TEXT_ALIGNMENT_LEADING),
                fmt_label: build_text_format(&dwrite_factory, 13.0, false, true, DWRITE_TEXT_ALIGNMENT_LEADING),
                fmt_pct: build_text_format(&dwrite_factory, 18.0, true, false, DWRITE_TEXT_ALIGNMENT_TRAILING),
                fmt_small: build_text_format(&dwrite_factory, 11.0, false, false, DWRITE_TEXT_ALIGNMENT_TRAILING),
                fmt_badge: build_text_format(&dwrite_factory, 10.5, false, true, DWRITE_TEXT_ALIGNMENT_CENTER),
                d2d_factory,
                flyout_rt: None,
                hud_rt: None,
                settings_rt: None,
                dragging_card: None,
                hover_preset: None,
                last_sent_seq: 0,
                last_hotkey_id: None,
                last_hotkey_at: None,
                hotkey_reg_ok,
                settings_ui,
                hud_text: String::new(),
                hud_sub: String::new(),
                hud_pct: 0,
                dpi_scale: 1.0,
                last_deactivated_at: None,
                suppress_next_open: false,
            };

            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: host_hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAYICON,
                hIcon: tray_icon,
                ..Default::default()
            };
            copy_wide(&mut nid.szTip, "LumaTray");
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            update_tray_tooltip(&st);

            APP.with(|cell| *cell.borrow_mut() = Some(st));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            0
        }
    }
}

#[cfg(not(windows))]
mod win_ui {
    use crate::quirks::AppConfig;

    pub fn run_tray(_cfg: AppConfig) -> i32 {
        eprintln!("LumaTray GUI only runs on Windows.");
        1
    }
}

pub use win_ui::run_tray;
