// Steam In-Game TopMost Overlay Toast Window
// Minimal black-and-white glassy achievement popup showing the official Steam
// achievement photo. Click-through and no-activate so it never interrupts gameplay.

use crate::achievements::steam_images::load_rgba;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Sender};
use std::sync::Once;
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct SteamOverlayData {
    pub game_name: String,
    pub title: String,
    pub description: String,
    pub icon_path: Option<String>,
}

static INIT_OVERLAY_ONCE: Once = Once::new();
static mut OVERLAY_TX: Option<Sender<SteamOverlayData>> = None;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn init_steam_overlay() {
    INIT_OVERLAY_ONCE.call_once(|| {
        let (tx, rx) = channel::<SteamOverlayData>();
        unsafe {
            OVERLAY_TX = Some(tx);

            let class_name = to_wide("SagerSteamAchievementOverlay");
            let hinstance = GetModuleHandleW(null());
            let wnd_class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wnd_class);
        }

        thread::spawn(move || {
            while let Ok(data) = rx.recv() {
                display_overlay_toast(data);
            }
        });
    });
}

pub fn show_steam_overlay(
    game_name: &str,
    title: &str,
    description: &str,
    icon_path: Option<&str>,
) {
    init_steam_overlay();
    unsafe {
        if let Some(ref tx) = OVERLAY_TX {
            let _ = tx.send(SteamOverlayData {
                game_name: game_name.to_string(),
                title: title.to_string(),
                description: description.to_string(),
                icon_path: icon_path.map(str::to_string),
            });
        }
    }
}

fn work_area_bottom_right(width: i32, height: i32) -> (i32, i32) {
    unsafe {
        let mut work = std::mem::zeroed::<RECT>();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut work as *mut RECT as *mut std::ffi::c_void,
            0,
        );
        if ok != 0 && work.right > work.left && work.bottom > work.top {
            (work.right - width - 20, work.bottom - height - 20)
        } else {
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            (screen_w - width - 20, screen_h - height - 56)
        }
    }
}

fn display_overlay_toast(data: SteamOverlayData) {
    unsafe {
        let class_name = to_wide("SagerSteamAchievementOverlay");
        let hinstance = GetModuleHandleW(null());

        let width = 396;
        let height = 98;
        let (x, y) = work_area_bottom_right(width, height);

        let title_wide = to_wide("Steam Achievement");
        let data_box = Box::new(data);
        let lparam = Box::into_raw(data_box) as isize;

        // Topmost, non-activating, click-through tool window so fullscreen
        // borderless games keep focus and input flows straight through.
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class_name.as_ptr(),
            title_wide.as_ptr(),
            WS_POPUP,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            hinstance,
            lparam as *const std::ffi::c_void,
        );

        if hwnd.is_null() {
            let _ = Box::from_raw(lparam as *mut SteamOverlayData);
            return;
        }

        // Subtle glass translucency and crisp rounded corners.
        SetLayeredWindowAttributes(hwnd, 0, 238, LWA_ALPHA);
        let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, 22, 22);
        if !rgn.is_null() {
            SetWindowRgn(hwnd, rgn, 1);
        }

        SetTimer(hwnd, 1, 5200, None);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        UpdateWindow(hwnd);

        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Paints a decoded Steam achievement photo into a crisp rounded square tile.
unsafe fn paint_icon(hdc: HDC, box_rect: &RECT, path: Option<&str>) {
    let bg = CreateSolidBrush(0x001A1A1A);
    FillRect(hdc, box_rect, bg);
    DeleteObject(bg);

    if let Some((w, h, rgba)) = path.and_then(|p| load_rgba(std::path::Path::new(p), 96)) {
        // BGRA, top-down DIB (negative biHeight).
        let mut bgra = Vec::with_capacity(rgba.len());
        for px in rgba.chunks_exact(4) {
            bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        let mut info = std::mem::zeroed::<BITMAPINFO>();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w as i32;
        info.bmiHeader.biHeight = -(h as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;

        let side = (box_rect.right - box_rect.left - 2).min(box_rect.bottom - box_rect.top - 2);
        let scale = side as f32 / w.max(h) as f32;
        let dw = (w as f32 * scale).round() as i32;
        let dh = (h as f32 * scale).round() as i32;
        let dx = box_rect.left + 1 + (side - dw) / 2;
        let dy = box_rect.top + 1 + (side - dh) / 2;
        StretchDIBits(
            hdc,
            dx,
            dy,
            dw,
            dh,
            0,
            0,
            w as i32,
            h as i32,
            bgra.as_ptr() as *const std::ffi::c_void,
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    } else {
        // Minimal monochrome fallback when no Steam photo is cached yet.
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, 0x00FFFFFF);
        let font = CreateFontW(
            28,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            to_wide("Segoe UI Symbol").as_ptr(),
        );
        let old = SelectObject(hdc, font);
        let mut r = *box_rect;
        DrawTextW(
            hdc,
            to_wide("★").as_ptr(),
            -1,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(hdc, old);
        DeleteObject(font);
    }

    let border = CreateSolidBrush(0x00787878);
    FrameRect(hdc, box_rect, border);
    DeleteObject(border);
}

unsafe fn draw_text(hdc: HDC, text: &str, rect: &mut RECT, size: i32, bold: bool, color: u32) {
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let font = CreateFontW(
        size,
        0,
        0,
        0,
        if bold {
            FW_BOLD as i32
        } else {
            FW_NORMAL as i32
        },
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        to_wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(hdc, font);
    DrawTextW(
        hdc,
        to_wide(text).as_ptr(),
        -1,
        rect,
        DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old);
    DeleteObject(font);
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = lparam as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            0
        }
        WM_PAINT => {
            let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
            let hdc = BeginPaint(hwnd, &mut ps);

            let p_data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SteamOverlayData;
            let (game_name, title, desc, icon) = if !p_data.is_null() {
                let d = &*p_data;
                (
                    d.game_name.as_str(),
                    d.title.as_str(),
                    d.description.as_str(),
                    d.icon_path.as_deref(),
                )
            } else {
                ("Steam Game", "Achievement Unlocked!", "", None)
            };

            let mut rect = std::mem::zeroed::<RECT>();
            GetClientRect(hwnd, &mut rect);

            // Obsidian glass background + crisp silver rounded outline + soft white rim line.
            let bg_brush = CreateSolidBrush(0x000D0D0F);
            FillRect(hdc, &rect, bg_brush);
            DeleteObject(bg_brush);

            let rim_pen = CreatePen(PS_SOLID, 1, 0x005E5E62);
            let old_pen = SelectObject(hdc, rim_pen);
            let null_brush = GetStockObject(NULL_BRUSH);
            let old_brush = SelectObject(hdc, null_brush);
            RoundRect(hdc, 0, 0, rect.right, rect.bottom, 22, 22);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            DeleteObject(rim_pen);

            // Specular white highlight along the top edge.
            let top_glow = RECT {
                left: 20,
                top: 1,
                right: rect.right - 20,
                bottom: 2,
            };
            let white_brush = CreateSolidBrush(0x00D8D8DC);
            FillRect(hdc, &top_glow, white_brush);
            DeleteObject(white_brush);

            // 64x64 Steam achievement photo.
            let icon_box = RECT {
                left: 16,
                top: 17,
                right: 80,
                bottom: 81,
            };
            paint_icon(hdc, &icon_box, icon);

            let mut header_rect = RECT {
                left: 94,
                top: 14,
                right: rect.right - 16,
                bottom: 30,
            };
            draw_text(
                hdc,
                "ACHIEVEMENT UNLOCKED",
                &mut header_rect,
                11,
                true,
                0x00A8A8AE,
            );

            let mut title_rect = RECT {
                left: 94,
                top: 31,
                right: rect.right - 16,
                bottom: 55,
            };
            draw_text(hdc, title, &mut title_rect, 18, true, 0x00FFFFFF);

            let meta = if desc.is_empty() {
                game_name.to_string()
            } else {
                format!("{game_name}  ·  {desc}")
            };
            let mut sub_rect = RECT {
                left: 94,
                top: 58,
                right: rect.right - 16,
                bottom: 78,
            };
            draw_text(hdc, &meta, &mut sub_rect, 13, false, 0x00C6C6CA);

            EndPaint(hwnd, &ps);
            0
        }
        WM_TIMER => {
            KillTimer(hwnd, 1);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let p_data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SteamOverlayData;
            if !p_data.is_null() {
                let _ = Box::from_raw(p_data);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
