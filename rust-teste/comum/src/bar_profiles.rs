use windows::core::PCWSTR;
use windows::Win32::{Foundation::*, Graphics::Gdi::*};

pub struct Display {
    pub handle: isize,
    pub primary: bool,
    pub device: String,
    pub name: String,
    pub key: String,
}

fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

pub fn connected() -> Vec<Display> {
    unsafe extern "system" fn collect(mon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<Display>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(mon, &mut info.monitorInfo).as_bool() { return TRUE; }
        let mut device = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        let mut paths = Vec::new();
        let mut name = crate::from_w(&info.szDevice).replace("\\\\.\\", "");
        // EDD_GET_DEVICE_INTERFACE_NAME returns the monitor interface, independent of DISPLAYn.
        for index in 0..32 {
            if !EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), index, &mut device, 1).as_bool() { break; }
            if device.StateFlags & 1 == 0 { continue; }
            let path = crate::from_w(&device.DeviceID);
            if !path.is_empty() { paths.push(path.to_uppercase()); }
            let model = path.split('#').nth(1).filter(|v| !v.is_empty());
            let description = crate::from_w(&device.DeviceString);
            name.push_str(&format!(" · {}", model.unwrap_or(&description)));
        }
        paths.sort();
        list.push(Display { handle: mon.0 as isize, primary: info.monitorInfo.dwFlags & windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY != 0,
            device: crate::from_w(&info.szDevice), name, key: paths.join("|") });
        TRUE
    }
    let mut list: Vec<Display> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut list as *mut _ as isize)); }
    list.sort_by(|a,b| b.primary.cmp(&a.primary).then(a.key.cmp(&b.key)));
    let known = list.iter().all(|d| !d.key.is_empty());
    let group = fingerprint(&list.iter().map(|d| format!("{}:{}", d.primary, d.key)).collect::<Vec<_>>().join(";"));
    for d in &mut list {
        d.key = if known { format!("bar_{group:016x}_{:016x}", fingerprint(&d.key)) } else { String::new() };
    }
    list
}
