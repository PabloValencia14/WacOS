//! Cantos arredondados do monitor. Máscaras em camadas cobrem de preto o exterior do arco e deixam a área interna
//! transparente; os nomes de dispositivo usados nos ajustes vêm de MONITORINFOEXW.szDevice.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::shell;

const CLASS: PCWSTR = w!("WacOSCantosTelaArredondados");
static ACTIVE: AtomicBool = AtomicBool::new(false);
static REFRESH_PENDING: AtomicBool = AtomicBool::new(false);
static REFRESH_MESSAGE: OnceLock<u32> = OnceLock::new();
// HWND é thread-affine e não implementa Send; o shell só acessa estes valores no próprio thread de UI.
static WINDOWS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

const MAX_RADIUS: i32 = 256;
const AA_SAMPLES: i32 = 4;

#[derive(Clone)]
struct Monitor {
    device: String,
    rect: RECT,
}

pub fn refresh_message() -> u32 {
    *REFRESH_MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("WacOSCantosTelaRefresh")) })
}

fn parse_overrides(raw: &str) -> Vec<(String, i32)> {
    raw.split(';')
        .filter_map(|pair| {
            let (device, value) = pair.split_once('=')?;
            let device = device.trim();
            if device.is_empty() {
                return None;
            }
            Some((device.to_string(), value.trim().parse::<i32>().ok()?.clamp(0, MAX_RADIUS)))
        })
        .collect()
}

fn effective_radius(device: &str, default: i32, overrides: &[(String, i32)]) -> i32 {
    overrides.iter().find(|(name, _)| name.eq_ignore_ascii_case(device)).map(|(_, r)| *r).unwrap_or(default)
}

unsafe extern "system" fn monitor_cb(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let monitors = &mut *(data.0 as *mut Vec<Monitor>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hm, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
        monitors.push(Monitor { device: from_w(&info.szDevice), rect: info.monitorInfo.rcMonitor });
    }
    TRUE
}

fn connected_monitors() -> Vec<Monitor> {
    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_cb), LPARAM(&mut monitors as *mut _ as isize));
    }
    monitors
}

fn corner_pixels(radius: i32, corner: usize) -> Vec<u32> {
    let mut pixels = vec![0u32; (radius * radius) as usize];
    let total = AA_SAMPLES * AA_SAMPLES;
    let rr = (radius * radius) as f32;
    for y in 0..radius {
        for x in 0..radius {
            let mut inside = 0;
            for sy in 0..AA_SAMPLES {
                for sx in 0..AA_SAMPLES {
                    let px = x as f32 + (sx as f32 + 0.5) / AA_SAMPLES as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / AA_SAMPLES as f32;
                    let dx = if corner & 1 == 0 { radius as f32 - px } else { px };
                    let dy = if corner & 2 == 0 { radius as f32 - py } else { py };
                    if dx * dx + dy * dy <= rr {
                        inside += 1;
                    }
                }
            }
            // DIB BGRA pré-multiplicada: RGB é preto e o alfa representa a cobertura do exterior do arco.
            let outside = total - inside;
            let alpha = ((outside * 255 + total / 2) / total) as u32;
            pixels[(y * radius + x) as usize] = alpha << 24;
        }
    }
    pixels
}

unsafe fn create_mask(x: i32, y: i32, radius: i32, corner: usize) -> Option<HWND> {
    let wnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        CLASS,
        w!(""),
        WS_POPUP,
        x,
        y,
        radius,
        radius,
        None,
        None,
        shell::inst(),
        None,
    )
    .ok()?;

    let mem = CreateCompatibleDC(None);
    if mem.0.is_null() {
        let _ = DestroyWindow(wnd);
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: radius,
            biHeight: -radius,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let Ok(bitmap) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem);
        let _ = DestroyWindow(wnd);
        return None;
    };
    if bits.is_null() {
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem);
        let _ = DestroyWindow(wnd);
        return None;
    }
    let old = SelectObject(mem, bitmap);
    let pixels = corner_pixels(radius, corner);
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());

    let pos = POINT { x, y };
    let source = POINT::default();
    let size = SIZE { cx: radius, cy: radius };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let shown = UpdateLayeredWindow(wnd, None, Some(&pos), Some(&size), mem, Some(&source), COLORREF(0), Some(&blend), ULW_ALPHA).is_ok();

    let _ = SelectObject(mem, old);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(mem);
    if !shown {
        let _ = DestroyWindow(wnd);
        return None;
    }
    let _ = SetWindowPos(wnd, HWND_TOPMOST, x, y, radius, radius, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE);
    Some(wnd)
}

unsafe extern "system" fn mask_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => {
            request_refresh();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

pub fn start() {
    if shell::foto() {
        return;
    }
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(mask_proc), hInstance: shell::inst(), lpszClassName: CLASS, ..Default::default() });
    }
    ACTIVE.store(true, Ordering::Release);
    refresh();
}

/// Refaz as máscaras depois de uma alteração em ajustes.txt.
pub fn settings_changed() {
    refresh();
}

/// Agenda uma atualização na thread do Shell (WM_DISPLAYCHANGE ou WM_DPICHANGED).
pub fn request_refresh() {
    if !ACTIVE.load(Ordering::Acquire) || REFRESH_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    let target = shell::msg_wnd();
    if target.0.is_null() || unsafe { PostMessageW(target, refresh_message(), WPARAM(0), LPARAM(0)).is_err() } {
        REFRESH_PENDING.store(false, Ordering::Release);
    }
}

/// Destino da mensagem agendada por `request_refresh`, chamado pelo WndProc do Shell.
pub fn handle_refresh_message() {
    REFRESH_PENDING.store(false, Ordering::Release);
    refresh();
}

fn refresh() {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    REFRESH_PENDING.store(false, Ordering::Release);
    let previous = std::mem::take(&mut *WINDOWS.lock().unwrap());
    unsafe {
        for raw in previous {
            let wnd = HWND(raw as *mut c_void);
            if !wnd.0.is_null() {
                let _ = DestroyWindow(wnd);
            }
        }
    }

    if shell::setting("cantos_tela", "0") != "1" {
        return;
    }
    let default = shell::setting("cantos_tela_raio", "16").trim().parse::<i32>().unwrap_or(16).clamp(0, MAX_RADIUS);
    let overrides = parse_overrides(&shell::setting("cantos_tela_raios", ""));
    let mut created = Vec::new();
    for monitor in connected_monitors() {
        let width = monitor.rect.right - monitor.rect.left;
        let height = monitor.rect.bottom - monitor.rect.top;
        let radius = effective_radius(&monitor.device, default, &overrides).min(width / 2).min(height / 2);
        if radius <= 0 {
            continue;
        }
        let x = [monitor.rect.left, monitor.rect.right - radius, monitor.rect.left, monitor.rect.right - radius];
        let y = [monitor.rect.top, monitor.rect.top, monitor.rect.bottom - radius, monitor.rect.bottom - radius];
        unsafe {
            for corner in 0..4 {
                if let Some(wnd) = create_mask(x[corner], y[corner], radius, corner) {
                    created.push(wnd.0 as isize);
                }
            }
        }
    }
    *WINDOWS.lock().unwrap() = created;
}

/// Destrói todas as máscaras ao encerrar o shell.
pub fn stop() {
    ACTIVE.store(false, Ordering::Release);
    REFRESH_PENDING.store(false, Ordering::Release);
    let previous = std::mem::take(&mut *WINDOWS.lock().unwrap());
    unsafe {
        for raw in previous {
            let wnd = HWND(raw as *mut c_void);
            if !wnd.0.is_null() {
                let _ = DestroyWindow(wnd);
            }
        }
    }
}
