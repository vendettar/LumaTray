#[cfg(windows)]
mod win_ui {
    use crate::ddc::{list_monitors, set_brightness, step_all, MonitorSnapshot};
    use crate::quirks::AppConfig;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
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
        CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, ValidateRect, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
    };
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, MOD_ALT, MOD_CONTROL,
        MOD_NOREPEAT, VK_DOWN, VK_ESCAPE, VK_UP,
    };
    use windows::Win32::UI::Shell::{
        ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
        NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
        GetMessageW, HideCaret, IsWindowVisible, KillTimer, LoadCursorW, PostQuitMessage,
        RegisterClassW,
        SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
        TrackPopupMenu, TranslateMessage, HICON, HWND_TOPMOST, ICONINFO, IDC_ARROW, IDC_HAND,
        MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SPI_GETWORKAREA, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WA_INACTIVE,
        WM_ACTIVATE, WM_APP, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_HOTKEY, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
        WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    const WM_TRAYICON: u32 = WM_APP + 1;
    const TIMER_APPLY_DDC: usize = 101;
    const TIMER_HIDE_HUD: usize = 102;
    const HOTKEY_UP: i32 = 1;
    const HOTKEY_DOWN: i32 = 2;

    const CMD_SHOW: usize = 1001;
    const CMD_UP: usize = 1002;
    const CMD_DOWN: usize = 1003;
    const CMD_AUTOSTART: usize = 1004;
    const CMD_OPEN_CFG: usize = 1005;
    const CMD_EXIT: usize = 1006;

    const FLYOUT_W: f32 = 356.0;
    const HEADER_H: f32 = 44.0;
    const CARD_H: f32 = 84.0;
    const CARD_GAP: f32 = 10.0;
    const FOOTER_H: f32 = 52.0;
    const PAD_X: f32 = 14.0;

    const PRESETS: &[(u32, &str)] = &[(10, "10% 夜间"), (40, "40% 护眼"), (75, "75% 日常"), (100, "100% 最亮")];

    struct SharedState {
        cfg: AppConfig,
        monitors: Vec<MonitorSnapshot>,
        flyout_hwnd: HWND,
        hud_hwnd: HWND,
        host_hwnd: HWND,
        tray_icon: HICON,
        d2d_factory: ID2D1Factory,
        flyout_rt: Option<ID2D1HwndRenderTarget>,
        hud_rt: Option<ID2D1HwndRenderTarget>,
        fmt_title: IDWriteTextFormat,
        fmt_label: IDWriteTextFormat,
        fmt_pct: IDWriteTextFormat,
        fmt_small: IDWriteTextFormat,
        fmt_badge: IDWriteTextFormat,
        dragging_card: Option<usize>,
        hover_preset: Option<usize>,
        pending_apply: Option<(Option<usize>, u32)>,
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
            draw_text(
                &rt,
                "Ctrl + Alt + ↑ / ↓",
                &st.fmt_small,
                D2D_RECT_F {
                    left: 190.0,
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
            st.monitors = list_monitors(&st.cfg);
            st.hover_preset = None;
            st.dragging_card = None;
            st.last_deactivated_at = None;
            st.suppress_next_open = false;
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

    fn step_brightness(delta: i32) {
        let mut hud_payload: Option<(String, String, u32)> = None;
        APP.with(|cell| {
            let mut borrow = cell.borrow_mut();
            let Some(st) = borrow.as_mut() else { return };
            let updated = step_all(&st.cfg, delta);
            st.monitors = updated;
            update_tray_tooltip(st);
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

    fn show_tray_menu(hwnd: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, w!("显示亮度滑块"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_UP, w!("增加亮度 +5%  (Ctrl+Alt+↑)"));
            let _ = AppendMenuW(menu, MF_STRING, CMD_DOWN, w!("降低亮度 -5%  (Ctrl+Alt+↓)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let auto_flag = if is_autostart_enabled() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let _ = AppendMenuW(menu, auto_flag, CMD_AUTOSTART, w!("开机自启动"));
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
                let step = APP.with(|c| c.borrow().as_ref().map(|s| s.cfg.step_percent).unwrap_or(5));
                if wparam.0 as i32 == HOTKEY_UP {
                    step_brightness(step);
                } else if wparam.0 as i32 == HOTKEY_DOWN {
                    step_brightness(-step);
                }
                return LRESULT(0);
            }
            WM_DISPLAYCHANGE => {
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(st) = borrow.as_mut() {
                        st.monitors = list_monitors(&st.cfg);
                        update_tray_tooltip(st);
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
                if wparam.0 == TIMER_APPLY_DDC {
                    let _ = KillTimer(hwnd, TIMER_APPLY_DDC);
                    APP.with(|cell| {
                        let mut borrow = cell.borrow_mut();
                        if let Some(st) = borrow.as_mut() {
                            if let Some((idx_opt, pct)) = st.pending_apply.take() {
                                let updated = set_brightness(&st.cfg, idx_opt, pct);
                                for u in updated {
                                    if let Some(slot) = st.monitors.iter_mut().find(|m| m.index == u.index) {
                                        *slot = u;
                                    }
                                }
                                update_tray_tooltip(st);
                                render_flyout(st);
                            }
                        }
                    });
                    return LRESULT(0);
                }
            }
            WM_DESTROY => {
                let _ = UnregisterHotKey(hwnd, HOTKEY_UP);
                let _ = UnregisterHotKey(hwnd, HOTKEY_DOWN);
                APP.with(|cell| {
                    if let Some(st) = cell.borrow().as_ref() {
                        let nid = NOTIFYICONDATAW {
                            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                            hWnd: hwnd,
                            uID: 1,
                            ..Default::default()
                        };
                        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                        if !st.tray_icon.is_invalid() {
                            let _ = DestroyIcon(st.tray_icon);
                        }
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
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    let (x, y) = lparam_dip(lparam, st.dpi_scale);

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
                            st.pending_apply = Some((Some(i), pct));
                            let _ = SetCapture(hwnd);
                            let _ = SetTimer(st.host_hwnd, TIMER_APPLY_DDC, 18, None);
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
                            st.pending_apply = Some((None, *preset_pct));
                            let _ = SetTimer(st.host_hwnd, TIMER_APPLY_DDC, 5, None);
                            render_flyout(st);
                            return;
                        }
                    }
                });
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
                                st.pending_apply = Some((Some(i), pct));
                                let _ = SetTimer(st.host_hwnd, TIMER_APPLY_DDC, 20, None);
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
                            let _ = SetTimer(st.host_hwnd, TIMER_APPLY_DDC, 1, None);
                            render_flyout(st);
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta_raw = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let step = if delta_raw > 0 { 5i32 } else { -5i32 };
                APP.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    let Some(st) = borrow.as_mut() else { return };
                    if let Some(m) = st.monitors.first_mut() {
                        let next = (m.logical_pct as i32 + step).clamp(0, 100) as u32;
                        m.logical_pct = next;
                        m.raw_val = m.curve.logical_to_raw(next, m.reported_max);
                        st.pending_apply = Some((Some(m.index), next));
                        let _ = SetTimer(st.host_hwnd, TIMER_APPLY_DDC, 15, None);
                        render_flyout(st);
                    }
                });
                return LRESULT(0);
            }
            _ => {}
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

    pub fn run_tray(cfg: AppConfig) -> i32 {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let hand = LoadCursorW(None, IDC_HAND).unwrap_or_default();
            let _ = &hand;

            let host_cls = w!("LumaTrayHostClass");
            let flyout_cls = w!("LumaTrayFlyoutClass");
            let hud_cls = w!("LumaTrayHudClass");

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

            enable_win11_glass(flyout_hwnd);
            enable_win11_glass(hud_hwnd);
            let _ = HideCaret(flyout_hwnd);

            if cfg.hotkey_enabled {
                let _ = RegisterHotKey(
                    host_hwnd,
                    HOTKEY_UP,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_UP.0 as u32,
                );
                let _ = RegisterHotKey(
                    host_hwnd,
                    HOTKEY_DOWN,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    VK_DOWN.0 as u32,
                );
            }

            let tray_icon = create_sun_tray_icon();
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();

            let monitors = list_monitors(&cfg);
            let st = SharedState {
                cfg,
                monitors,
                flyout_hwnd,
                hud_hwnd,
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
                dragging_card: None,
                hover_preset: None,
                pending_apply: None,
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
