//! Connected Bluetooth and 2.4 GHz USB peripherals, classified by type with earbud-side battery support.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, TryLockError};

use comum::windows::core::{GUID, PCWSTR};
use comum::windows::Win32::Devices::DeviceAndDriverInstallation::*;
use comum::windows::Win32::Devices::Properties::*;
use comum::windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use comum::windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use comum::windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use comum::windows::Win32::System::SystemInformation::GetTickCount64;
use comum::windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headphones,
    Earbuds,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EarSide {
    Both,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peripheral {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub battery: u8,
    pub ear_side: EarSide,
    pub is_24g: bool,
}

static LIST: Mutex<Vec<Peripheral>> = Mutex::new(Vec::new());
static HID_CACHE: Mutex<Option<HashMap<String, (Peripheral, u64, String)>>> = Mutex::new(None);
// Serializes worker ownership, invalidation, and publication without holding it during disk I/O.
static REFRESH_STATE: Mutex<bool> = Mutex::new(false);
static INVALIDATION: AtomicU64 = AtomicU64::new(0);
static PUBLISHED_GENERATION: AtomicU64 = AtomicU64::new(0);
static HID_MISSING_SINCE: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
static READ_AT: AtomicU64 = AtomicU64::new(0);

struct RefreshGuard(bool);

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        if self.0 {
            let mut state = REFRESH_STATE.lock().unwrap_or_else(|e| e.into_inner());
            *state = false;
            READ_AT.store(0, Ordering::Relaxed);
        }
    }
}

pub fn list() -> Vec<Peripheral> {
    let ocultos = crate::shell::setting("ilha_perifericos_ocultos", "");
    let guard = LIST.lock().unwrap_or_else(|e| e.into_inner());
    if ocultos.is_empty() {
        return guard.clone();
    }
    guard
        .iter()
        .filter(|p| !ocultos.contains(&format!("|{}|", p.id)))
        .cloned()
        .collect()
}

fn save_known(items: &[Peripheral]) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    if items.is_empty() {
        return None;
    }
    let Some(path) = comum::ajustes::caminho_padrao()
        .and_then(|p| p.parent().map(|d| d.join("perifericos_conhecidos.txt")))
    else {
        return None;
    };
    let mut map: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    if let Ok(prev) = std::fs::read_to_string(&path) {
        for line in prev.lines() {
            let mut parts = line.splitn(2, '|');
            if let (Some(id), Some(_)) = (parts.next(), parts.next()) {
                if !id.is_empty() {
                    map.insert(id.to_string(), line.to_string());
                }
            }
        }
    }
    for p in items {
        let kind = match p.kind {
            Kind::Mouse => "Mouse",
            Kind::Keyboard => "Keyboard",
            Kind::Headphones => "Headphones",
            Kind::Earbuds => "Earbuds",
        };
        let bus = if p.is_24g { "2.4 GHz USB" } else { "Bluetooth" };
        let clean_name = p.name.replace('|', " ").replace('\n', " ");
        map.insert(p.id.clone(), format!("{}|{}|{} · {}", p.id, clean_name, kind, bus));
    }
    let body: String = map.values().cloned().collect::<Vec<_>>().join("\n");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, &body).is_ok() {
            return Some((tmp, path));
        }
        let _ = std::fs::remove_file(tmp);
    }
    None
}

pub fn invalidate() {
    // Serialize invalidation with the worker's final check and notification.
    let _state = REFRESH_STATE.lock().unwrap_or_else(|e| e.into_inner());
    INVALIDATION.fetch_add(1, Ordering::SeqCst);
    READ_AT.store(0, Ordering::SeqCst);
}

pub fn refresh() {
    crate::central::refresh_bluetooth_batteries();
    let now = unsafe { GetTickCount64() };
    let mut state = match REFRESH_STATE.try_lock() {
        Ok(state) => state,
        Err(TryLockError::Poisoned(error)) => error.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    if *state {
        return;
    }
    let at = READ_AT.load(Ordering::Relaxed);
    let missing = match HID_MISSING_SINCE.try_lock() {
        Ok(missing) => missing,
        Err(TryLockError::Poisoned(error)) => error.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let has_missing = missing.as_ref().is_some_and(|missing| !missing.is_empty());
    drop(missing);
    let interval = if has_missing { 5_000 } else { 20_000 };
    if INVALIDATION.load(Ordering::SeqCst) == PUBLISHED_GENERATION.load(Ordering::SeqCst)
        && at != 0 && now.saturating_sub(at) < interval
    {
        return;
    }
    *state = true;
    READ_AT.store(now, Ordering::Relaxed);
    drop(state);
    let spawn = std::thread::Builder::new().spawn(|| {
        let mut refresh_guard = RefreshGuard(true);
        loop {
            let generation = INVALIDATION.load(Ordering::SeqCst);
            // Wait briefly for the Bluetooth collector to finish.
            let t0 = unsafe { GetTickCount64() };
            while crate::central::is_bt_loading() && unsafe { GetTickCount64() }.saturating_sub(t0) < 3_000 {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let (items, cache, missing) = collect_all();
            if INVALIDATION.load(Ordering::SeqCst) != generation {
                continue;
            }

            // Stage file contents without holding any publication locks.
            let provisional = save_known(&items);
            let mut state = REFRESH_STATE.lock().unwrap_or_else(|e| e.into_inner());
            let mut list = LIST.lock().unwrap_or_else(|e| e.into_inner());
            let mut old_cache = HID_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let mut old_missing = HID_MISSING_SINCE.lock().unwrap_or_else(|e| e.into_inner());
            if INVALIDATION.load(Ordering::SeqCst) != generation {
                drop(old_missing);
                drop(old_cache);
                drop(list);
                drop(state);
                if let Some((tmp, _)) = provisional { let _ = std::fs::remove_file(tmp); }
                continue;
            }
            let changed = *list != items;
            let dock_batteries = if changed {
                items.iter().map(|device| crate::dock::WirelessBatteryState {
                    details: String::new(),
                    id: device.id.clone(), name: device.name.clone(),
                    icon: match device.kind {
                        Kind::Keyboard => "tabler.keyboard",
                        Kind::Mouse => "tabler.mouse",
                        Kind::Headphones => "tabler.headphones",
                        Kind::Earbuds => "tabler.device-airpods",
                    }.to_string(),
                    level: device.battery as i32,
                }).collect()
            } else { Vec::new() };
            let previous_list = std::mem::replace(&mut *list, items);
            let previous_cache = std::mem::replace(&mut *old_cache, Some(cache));
            let previous_missing = std::mem::replace(&mut *old_missing, Some(missing));
            READ_AT.store(unsafe { GetTickCount64() }, Ordering::SeqCst);
            // Invalidation cannot cross this check and the notification while state is locked.
            if INVALIDATION.load(Ordering::SeqCst) != generation {
                *list = previous_list;
                *old_cache = previous_cache;
                *old_missing = previous_missing;
                READ_AT.store(0, Ordering::SeqCst);
                drop(old_missing);
                drop(old_cache);
                drop(list);
                drop(state);
                if let Some((tmp, _)) = provisional { let _ = std::fs::remove_file(tmp); }
                continue;
            }
            PUBLISHED_GENERATION.store(generation, Ordering::SeqCst);
            if changed { crate::ilha::notify_peripherals(); }
            drop(old_missing);
            drop(old_cache);
            drop(list);
            drop(state);

            if changed {
                crate::dock::update_wireless_battery_source("hid", dock_batteries);
            }

            // Keep worker ownership during file I/O so no other scan overlaps it.
            if let Some((tmp, path)) = provisional {
                if std::fs::rename(&tmp, &path).is_err() { let _ = std::fs::remove_file(tmp); }
            }
            let mut state = REFRESH_STATE.lock().unwrap_or_else(|e| e.into_inner());
            if INVALIDATION.load(Ordering::SeqCst) != generation {
                READ_AT.store(0, Ordering::SeqCst);
                drop(state);
                continue;
            }
            *state = false;
            refresh_guard.0 = false;
            drop(state);
            // Reclaim the slot if invalidation arrived after it was released, unless
            // another refresh has already started a worker.
            if INVALIDATION.load(Ordering::SeqCst) != generation {
                let mut state = REFRESH_STATE.lock().unwrap_or_else(|e| e.into_inner());
                if *state {
                    break;
                }
                *state = true;
                refresh_guard.0 = true;
                READ_AT.store(0, Ordering::SeqCst);
                drop(state);
                continue;
            }
            break;
        }
    });
    if spawn.is_err() {
        // No worker exists to release the scan slot or retry an invalidation.
        drop(RefreshGuard(true));
    }
}

fn from_w(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

const HAS_MOUSE: u8 = 1;
const HAS_KEYBOARD: u8 = 2;
const HAS_AUDIO: u8 = 4;

struct PnpIndex {
    container_flags: HashMap<u128, u8>,
    bt_containers: HashMap<u64, u128>,
}

fn guid_u128(g: &GUID) -> u128 {
    (g.data1 as u128)
        | ((g.data2 as u128) << 32)
        | ((g.data3 as u128) << 48)
        | ((u64::from_le_bytes(g.data4) as u128) << 64)
}

fn build_pnp_index() -> PnpIndex {
    let mut container_flags: HashMap<u128, u8> = HashMap::new();
    let mut bt_containers: HashMap<u64, u128> = HashMap::new();

    let class_key = DEVPROPKEY {
        fmtid: GUID::from_values(0xa45c254e, 0xdf1c, 0x4efd, [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0]),
        pid: 9,
    }; // DEVPKEY_Device_Class
    let container_key = DEVPROPKEY {
        fmtid: GUID::from_values(0x8c7ed206, 0x3f8a, 0x4827, [0xb3, 0xab, 0xae, 0x9e, 0x1f, 0xae, 0xfc, 0x6c]),
        pid: 2,
    }; // DEVPKEY_Device_ContainerId
    let bt_addr_key = DEVPROPKEY {
        fmtid: GUID::from_values(0x2bd67d8b, 0x8beb, 0x48d5, [0x87, 0xe0, 0x6c, 0xda, 0x34, 0x28, 0x04, 0x0a]),
        pid: 1,
    };

    let flags = CM_GETIDLIST_FILTER_PRESENT;
    unsafe {
        let mut count = 0u32;
        if CM_Get_Device_ID_List_SizeW(&mut count, PCWSTR::null(), flags) != CR_SUCCESS || count <= 1 {
            return PnpIndex { container_flags, bt_containers };
        }
        let mut ids = vec![0u16; count as usize];
        if CM_Get_Device_ID_ListW(PCWSTR::null(), &mut ids, flags) != CR_SUCCESS {
            return PnpIndex { container_flags, bt_containers };
        }
        for id in ids.split(|&c| c == 0).filter(|s| !s.is_empty()) {
            // Filtrar rápido por prefijo antes de abrir el nodo PnP
            let prefix_len = id.len().min(12);
            let pfx = String::from_utf16_lossy(&id[..prefix_len]);
            if !(pfx.starts_with("HID\\") || pfx.starts_with("BTH") || pfx.starts_with("USB\\")) {
                continue;
            }
            let idz: Vec<u16> = id.iter().copied().chain(std::iter::once(0)).collect();
            let mut node = 0u32;
            if CM_Locate_DevNodeW(&mut node, PCWSTR(idz.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
                continue;
            }
            let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
            if CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) != CR_SUCCESS
                || (status.0 & DN_STARTED.0) == 0
                || (status.0 & DN_DEVICE_DISCONNECTED.0) != 0
            {
                continue;
            }
            let mut ty = DEVPROPTYPE(0);
            let mut cid = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            if CM_Get_DevNode_PropertyW(node, &container_key, &mut ty, Some(&mut cid as *mut GUID as *mut u8), &mut size, 0) != CR_SUCCESS
                || ty != DEVPROP_TYPE_GUID
            {
                continue;
            }
            let ckey = guid_u128(&cid);

            let mut cls_buf = [0u16; 48];
            size = std::mem::size_of_val(&cls_buf) as u32;
            if CM_Get_DevNode_PropertyW(node, &class_key, &mut ty, Some(cls_buf.as_mut_ptr() as *mut u8), &mut size, 0) == CR_SUCCESS
                && ty == DEVPROP_TYPE_STRING
            {
                let cls = from_w(&cls_buf);
                let flag = if cls.eq_ignore_ascii_case("Mouse") {
                    HAS_MOUSE
                } else if cls.eq_ignore_ascii_case("Keyboard") {
                    HAS_KEYBOARD
                } else if cls.eq_ignore_ascii_case("MEDIA") || cls.eq_ignore_ascii_case("AudioEndpoint") {
                    HAS_AUDIO
                } else {
                    0
                };
                if flag != 0 {
                    *container_flags.entry(ckey).or_insert(0) |= flag;
                }
            }

            if pfx.starts_with("BTH") {
                let mut addr_buf = [0u16; 32];
                size = std::mem::size_of_val(&addr_buf) as u32;
                if CM_Get_DevNode_PropertyW(node, &bt_addr_key, &mut ty, Some(addr_buf.as_mut_ptr() as *mut u8), &mut size, 0) == CR_SUCCESS
                    && ty == DEVPROP_TYPE_STRING
                {
                    let s = from_w(&addr_buf);
                    if s.len() == 12 {
                        if let Ok(addr) = u64::from_str_radix(&s, 16) {
                            if addr != 0 {
                                bt_containers.entry(addr).or_insert(ckey);
                            }
                        }
                    }
                }
            }
        }
    }
    PnpIndex { container_flags, bt_containers }
}

fn is_excluded_name(lower: &str) -> bool {
    const EXCLUDE: &[&str] = &[
        "xbox", "controller", "gamepad", "dualsense", "dualshock", "joy-con",
        "iphone", "ipad", "tablet", "xiaomi pad", "galaxy s", "gt 6", "pixel ",
        "watch", "bamboo", "slate", "stylus", "pen ",
    ];
    EXCLUDE.iter().any(|k| lower.contains(k))
}

fn is_earbuds_name(lower: &str) -> bool {
    const BUDS: &[&str] = &[
        "airpods", "buds", "earbud", "pods", "tws", "wf-", "freebuds", "linkbuds", "ear (",
    ];
    BUDS.iter().any(|k| lower.contains(k))
}

fn part_level(d: &crate::central::BtDevice, side: &str) -> Option<i32> {
    d.parts.iter().find(|p| {
        let label = p.label.to_ascii_lowercase();
        label.contains(side) && (0..=100).contains(&p.level)
    }).map(|p| p.level)
}

fn has_component_batteries(d: &crate::central::BtDevice) -> bool {
    part_level(d, "left").is_some() || part_level(d, "right").is_some()
}

fn battery_level(d: &crate::central::BtDevice, kind: Kind) -> Option<u8> {
    let left = part_level(d, "left");
    let right = part_level(d, "right");
    if kind == Kind::Earbuds {
        if let (Some(left), Some(right)) = (left, right) {
            return Some(left.min(right) as u8);
        }
        if let Some(level) = left.or(right) {
            return Some(level as u8);
        }
        // A charging-case reading is not an earbud battery reading.
        if d.parts.iter().any(|p| p.label.to_ascii_lowercase().contains("case")) {
            return None;
        }
    }
    if let Some(level) = d.parts.iter()
        .filter(|p| !p.label.to_ascii_lowercase().contains("case") && (0..=100).contains(&p.level))
        .map(|p| p.level)
        .min()
    {
        return Some(level as u8);
    }
    (0..=100).contains(&d.battery).then_some(d.battery as u8)
}

fn classify_bt(d: &crate::central::BtDevice, pnp: &PnpIndex) -> Option<Kind> {
    let lower = d.name.to_lowercase();
    if is_excluded_name(&lower) {
        return None;
    }
    // 1. Capa PnP por ContainerId
    if let Some(&cid) = pnp.bt_containers.get(&d.address) {
        if let Some(&f) = pnp.container_flags.get(&cid) {
            if (f & HAS_AUDIO) != 0 {
                return Some(if is_earbuds_name(&lower) || has_component_batteries(d) {
                    Kind::Earbuds
                } else {
                    Kind::Headphones
                });
            }
            if (f & HAS_MOUSE) != 0 && (f & HAS_KEYBOARD) == 0 {
                return Some(Kind::Mouse);
            }
            if (f & HAS_KEYBOARD) != 0 && (f & HAS_MOUSE) == 0 {
                return Some(Kind::Keyboard);
            }
        }
    }
    // 2. Capa CoD (Bluetooth clásico) y Appearance (BLE)
    // Name heuristics when Windows does not expose a PnP class for the device.
    if is_earbuds_name(&lower) {
        return Some(Kind::Earbuds);
    }
    if ["headphone", "headset", "wh-", "quietcomfort", "qc35", "qc45", "w820", "live500", "arctis", "kraken", "barracuda", "momentum", "cloud "]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(Kind::Headphones);
    }
    if ["mouse", "mx master", "mx vertical", "mx anywhere", "superlight", "deathadder", "viper", "basilisk", "aerox", "trackpad"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(Kind::Mouse);
    }
    if ["keyboard", "kb", "keychron", "nuphy", "hhkb", "blackwidow", "huntsman", "mx keys", "mx mechanical", "g915"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some(Kind::Keyboard);
    }
    None
}

// --- Win32 HID (2.4 GHz USB dongles) ---

#[repr(C)]
struct HIDD_ATTRIBUTES {
    size: u32,
    vendor_id: u16,
    product_id: u16,
    version_number: u16,
}

#[repr(C)]
struct HIDP_CAPS {
    usage: u16,
    usage_page: u16,
    input_report_byte_length: u16,
    output_report_byte_length: u16,
    feature_report_byte_length: u16,
    reserved: [u16; 17],
    number_link_collection_nodes: u16,
    number_input_button_caps: u16,
    number_input_value_caps: u16,
    number_input_data_indices: u16,
    number_output_button_caps: u16,
    number_output_value_caps: u16,
    number_output_data_indices: u16,
    number_feature_button_caps: u16,
    number_feature_value_caps: u16,
    number_feature_data_indices: u16,
}

#[link(name = "hid")]
extern "system" {
    fn HidD_GetHidGuid(hid_guid: *mut GUID);
    fn HidD_GetAttributes(hid_device_object: HANDLE, attributes: *mut HIDD_ATTRIBUTES) -> u8;
    fn HidD_GetPreparsedData(hid_device_object: HANDLE, preparsed_data: *mut *mut c_void) -> u8;
    fn HidD_FreePreparsedData(preparsed_data: *mut c_void) -> u8;
    fn HidP_GetCaps(preparsed_data: *const c_void, capabilities: *mut HIDP_CAPS) -> i32;
}

const GENERIC_READ_FLAG: u32 = 0x8000_0000;
const GENERIC_WRITE_FLAG: u32 = 0x4000_0000;

unsafe fn open_hid(path: &[u16], rw: bool) -> HANDLE {
    let access = if rw { GENERIC_READ_FLAG | GENERIC_WRITE_FLAG } else { 0 };
    CreateFileW(
        PCWSTR(path.as_ptr()),
        access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
        None,
    )
    .unwrap_or(INVALID_HANDLE_VALUE)
}

unsafe fn cancel_hid_io_and_wait(h: HANDLE, overlapped: &OVERLAPPED) {
    // CancelIoEx requests cancellation but does not wait for it to finish. Keep the
    // OVERLAPPED and event alive until the operation has actually completed.
    let _ = CancelIoEx(h, Some(overlapped));
    let mut transferred = 0u32;
    let _ = GetOverlappedResult(h, overlapped, &mut transferred, true);
}

unsafe fn hid_write_read(h: HANDLE, out_rep: &[u8], in_len: usize, match_idx: u8, match_feat_or_sw: u8) -> Option<Vec<u8>> {
    if in_len == 0 || out_rep.is_empty() {
        return None;
    }
    let ev = CreateEventW(None, true, false, None).ok()?;
    let mut ov_w = OVERLAPPED { hEvent: ev, ..Default::default() };
    let mut written = 0u32;
    let ok_w = WriteFile(h, Some(out_rep), Some(&mut written), Some(&mut ov_w));
    if ok_w.is_err() {
        if GetLastError() != ERROR_IO_PENDING {
            let _ = CloseHandle(ev);
            return None;
        }
        if WaitForSingleObject(ev, 250) != WAIT_OBJECT_0 {
            cancel_hid_io_and_wait(h, &ov_w);
            let _ = CloseHandle(ev);
            return None;
        }
        let mut tr = 0u32;
        if GetOverlappedResult(h, &ov_w, &mut tr, false).is_err() {
            let _ = CloseHandle(ev);
            return None;
        }
    }

    for _ in 0..5 {
        let mut buf = vec![0u8; in_len];
        let mut ov_r = OVERLAPPED { hEvent: ev, ..Default::default() };
        let mut read_n = 0u32;
        let ok_r = ReadFile(h, Some(&mut buf), Some(&mut read_n), Some(&mut ov_r));
        if ok_r.is_err() {
            if GetLastError() != ERROR_IO_PENDING {
                break;
            }
            if WaitForSingleObject(ev, 250) != WAIT_OBJECT_0 {
                cancel_hid_io_and_wait(h, &ov_r);
                break;
            }
            if GetOverlappedResult(h, &ov_r, &mut read_n, false).is_err() {
                break;
            }
        }
        if read_n >= 5 && buf[1] == match_idx {
            // Error HID++ 2.0 (0xFF) o HID++ 1.0 (0x8F)
            if buf[2] == 0xFF || buf[2] == 0x8F {
                let _ = CloseHandle(ev);
                return None;
            }
            if buf[2] == match_feat_or_sw || (match_feat_or_sw == 0 && buf[3] == 0x00) {
                let _ = CloseHandle(ev);
                return Some(buf);
            }
        }
    }
    let _ = CloseHandle(ev);
    None
}

unsafe fn hidpp_get_feature(h: HANDLE, rep_id: u8, out_len: usize, in_len: usize, dev_idx: u8, feat: u16) -> Option<u8> {
    let mut pkt = vec![0u8; out_len];
    pkt[0] = rep_id;
    pkt[1] = dev_idx;
    pkt[2] = 0x00; // IRoot
    pkt[3] = 0x0A; // GetFeature + sw_id 0xA
    pkt[4] = (feat >> 8) as u8;
    pkt[5] = (feat & 0xFF) as u8;
    let resp = hid_write_read(h, &pkt, in_len, dev_idx, 0x00)?;
    let idx = *resp.get(4)?;
    if idx == 0 { None } else { Some(idx) }
}

unsafe fn hidpp_call(h: HANDLE, rep_id: u8, out_len: usize, in_len: usize, dev_idx: u8, feat_idx: u8, func: u8) -> Option<Vec<u8>> {
    let mut pkt = vec![0u8; out_len];
    pkt[0] = rep_id;
    pkt[1] = dev_idx;
    pkt[2] = feat_idx;
    pkt[3] = (func << 4) | 0x0A;
    hid_write_read(h, &pkt, in_len, dev_idx, feat_idx)
}

unsafe fn scan_logitech_hidpp(h: HANDLE, pid: u16, receiver_id: &str, caps: &HIDP_CAPS, out: &mut Vec<(Peripheral, String)>, seen_names: &mut HashSet<String>) {
    // Usar reporte largo (0x11, 20 bytes) si está disponible; si no, corto (0x10, 7 bytes)
    let (rep_id, out_len) = if caps.output_report_byte_length >= 20 {
        (0x11u8, caps.output_report_byte_length as usize)
    } else if caps.output_report_byte_length >= 7 {
        (0x10u8, caps.output_report_byte_length as usize)
    } else {
        return;
    };
    let in_len = caps.input_report_byte_length as usize;
    if in_len < 7 {
        return;
    }

    for dev_idx in [1u8, 2, 3, 4, 5, 6, 0xFF] {
        // Consultar batería: 0x1004 (UnifiedBattery) o 0x1000 (BatteryLevelStatus)
        let mut bat: Option<u8> = None;
        if let Some(f_idx) = hidpp_get_feature(h, rep_id, out_len, in_len, dev_idx, 0x1004) {
            if let Some(r) = hidpp_call(h, rep_id, out_len, in_len, dev_idx, f_idx, 1) {
                let pct = *r.get(4).unwrap_or(&255);
                if pct <= 100 {
                    bat = Some(pct);
                }
            }
        }
        if bat.is_none() {
            if let Some(f_idx) = hidpp_get_feature(h, rep_id, out_len, in_len, dev_idx, 0x1000) {
                if let Some(r) = hidpp_call(h, rep_id, out_len, in_len, dev_idx, f_idx, 0) {
                    let pct = *r.get(4).unwrap_or(&255);
                    if pct <= 100 {
                        bat = Some(pct);
                    }
                }
            }
        }
        let Some(battery) = bat else { continue };

        // Consultar tipo y nombre vía 0x0005 (DeviceTypeAndName)
        let mut kind = Kind::Mouse;
        let mut name = format!("Logitech 2.4G #{dev_idx}");
        if let Some(f_name) = hidpp_get_feature(h, rep_id, out_len, in_len, dev_idx, 0x0005) {
            if let Some(r_type) = hidpp_call(h, rep_id, out_len, in_len, dev_idx, f_name, 2) {
                match r_type.get(4).copied().unwrap_or(3) {
                    0 => kind = Kind::Keyboard,
                    3 | 4 | 5 => kind = Kind::Mouse,
                    8 => kind = Kind::Headphones,
                    _ => {}
                }
            }
            if let Some(r_len) = hidpp_call(h, rep_id, out_len, in_len, dev_idx, f_name, 0) {
                let len = (*r_len.get(4).unwrap_or(&0) as usize).min(32);
                if len > 0 {
                    let mut raw = Vec::with_capacity(len);
                    let mut off = 0usize;
                    while off < len {
                        let mut pkt = vec![0u8; out_len];
                        pkt[0] = rep_id;
                        pkt[1] = dev_idx;
                        pkt[2] = f_name;
                        pkt[3] = (1 << 4) | 0x0A;
                        pkt[4] = off as u8;
                        let Some(r_ch) = hid_write_read(h, &pkt, in_len, dev_idx, f_name) else { break };
                        let chunk = &r_ch[4..r_ch.len().min(4 + (len - off))];
                        raw.extend_from_slice(chunk);
                        off += chunk.len();
                        if chunk.is_empty() {
                            break;
                        }
                    }
                    let s = String::from_utf8_lossy(&raw).trim_matches('\0').trim().to_string();
                    if !s.is_empty() {
                        name = s;
                    }
                }
            }
        }
        let key = name.to_lowercase();
        if seen_names.insert(key) {
            out.push((Peripheral {
                id: format!("hidpp:{pid:04x}:{dev_idx}"),
                name,
                kind,
                battery,
                ear_side: EarSide::Both,
                is_24g: true,
            }, receiver_id.to_string()));
        }
    }
}

fn scan_24g_hid(seen_names: &mut HashSet<String>) -> (Vec<(Peripheral, String)>, HashSet<String>, bool) {
    let mut out = Vec::new();
    let mut present_interfaces = HashSet::new();
    let mut complete = true;
    unsafe {
        let mut hid_guid = GUID::zeroed();
        HidD_GetHidGuid(&mut hid_guid);
        let Ok(dev_info) = SetupDiGetClassDevsW(Some(&hid_guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else {
            return (out, present_interfaces, false);
        };
        let mut idx = 0u32;
        let mut did = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        loop {
            if SetupDiEnumDeviceInterfaces(dev_info, None, &hid_guid, idx, &mut did).is_err() {
                if GetLastError() != ERROR_NO_MORE_ITEMS { complete = false; }
                break;
            }
            idx += 1;
            let mut req = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(dev_info, &did, None, 0, Some(&mut req), None);
            if req < 8 {
                complete = false;
                continue;
            }
            let mut buf = vec![0u8; req as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(dev_info, &did, Some(detail), req, None, None).is_err() {
                complete = false;
                continue;
            }
            let path_ptr = (*detail).DevicePath.as_ptr();
            let mut path_len = 0usize;
            while *path_ptr.add(path_len) != 0 {
                path_len += 1;
            }
            let path_slice = std::slice::from_raw_parts(path_ptr, path_len + 1);
            let path_str = String::from_utf16_lossy(&path_slice[..path_len]).to_lowercase();
            // Ignorar dispositivos Bluetooth aquí (ya los cubre central.rs)
            if path_str.contains("bthle") || path_str.contains("bthenum") {
                continue;
            }
            // Record the enumerated interface before opening or querying it. This lets the cache distinguish a
            // temporary HID read/open failure from a receiver that has actually disappeared.
            present_interfaces.insert(path_str.clone());

            let h = open_hid(path_slice, true);
            if h == INVALID_HANDLE_VALUE {
                continue;
            }
            let mut attrs = HIDD_ATTRIBUTES {
                size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                vendor_id: 0,
                product_id: 0,
                version_number: 0,
            };
            let got_attr = HidD_GetAttributes(h, &mut attrs) != 0;
            let mut pp: *mut c_void = std::ptr::null_mut();
            let got_pp = HidD_GetPreparsedData(h, &mut pp) != 0;
            if got_attr && got_pp && !pp.is_null() {
                let mut caps: HIDP_CAPS = std::mem::zeroed();
                if HidP_GetCaps(pp, &mut caps) >= 0 {
                    // Logitech HID++ (Unifying, Bolt, Lightspeed): UsagePage 0xFF00
                    if attrs.vendor_id == 0x046D && caps.usage_page == 0xFF00 {
                        // Track each enumerated HID++ interface separately: cached battery data is valid only while
                        // the receiver that supplied it is still present in SetupAPI's device list.
                        let receiver_id = path_str.clone();
                        scan_logitech_hidpp(h, attrs.product_id, &receiver_id, &caps, &mut out, seen_names);
                    }
                }
                HidD_FreePreparsedData(pp);
            } else if got_pp && !pp.is_null() {
                HidD_FreePreparsedData(pp);
            }
            let _ = CloseHandle(h);
        }
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    (out, present_interfaces, complete)
}

fn collect_all() -> (Vec<Peripheral>, HashMap<String, (Peripheral, u64, String)>, HashMap<String, u64>) {
    let pnp = build_pnp_index();
    let mut out = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    // 1. Bluetooth conectados
    for d in crate::central::bluetooth_batteries() {
        if !d.connected {
            continue;
        }
        let Some(kind) = classify_bt(&d, &pnp) else { continue };
        let Some(battery) = battery_level(&d, kind) else { continue };
        let ear_side = if kind == Kind::Earbuds {
            match (part_level(&d, "left").is_some(), part_level(&d, "right").is_some()) {
                (true, false) => EarSide::Left,
                (false, true) => EarSide::Right,
                _ => EarSide::Both,
            }
        } else {
            EarSide::Both
        };
        let key = d.name.to_lowercase();
        seen_names.insert(key);
        out.push(Peripheral {
            id: format!("bt:{:012x}", d.address),
            name: d.name,
            kind,
            battery,
            ear_side,
            is_24g: false,
        });
    }

    // 2. 2.4 GHz USB (Logitech Bolt/Lightspeed/Unifying HID++) con retención breve ante timeouts puntuales
    let (scanned_24g, present_interfaces, complete) = scan_24g_hid(&mut seen_names);
    let now = unsafe { GetTickCount64() };
    let mut missing = HID_MISSING_SINCE.lock().unwrap_or_else(|e| e.into_inner())
        .clone().unwrap_or_default();
    let mut cache = HID_CACHE.lock().unwrap_or_else(|e| e.into_inner())
        .clone().unwrap_or_default();
    let mut active_ids = HashSet::new();
    for (p, receiver_id) in scanned_24g {
        let cache_id = format!("{receiver_id}|{}", p.id);
        active_ids.insert(cache_id.clone());
        missing.remove(&receiver_id);
        cache.insert(cache_id, (p.clone(), now, receiver_id));
        out.push(p);
    }
    cache.retain(|id, (p, ts, receiver_id)| {
        if active_ids.contains(id) {
            return true;
        }
        let present = present_interfaces.contains(receiver_id);
        if present {
            missing.remove(receiver_id);
        }
        let keep = if present {
            // A present receiver with failing HID++ reads retains the original 45-second limit.
            now.saturating_sub(*ts) < 45_000
        } else if !complete {
            // Incomplete enumeration cannot establish absence, but stale reads must expire.
            now.saturating_sub(*ts) < 45_000
        } else {
            let since = missing.entry(receiver_id.clone()).or_insert(now);
            now.saturating_sub(*since) < 10_000
        };
        if keep {
            let key = p.name.to_lowercase();
            if seen_names.insert(key) {
                out.push(p.clone());
            }
            true
        } else {
            false
        }
    });

    missing.retain(|receiver_id, _| cache.values().any(|(_, _, id)| id == receiver_id));

    // Orden consistente: auriculares -> ratón -> teclado
    out.sort_by_key(|p| match p.kind {
        Kind::Earbuds => 0,
        Kind::Headphones => 1,
        Kind::Mouse => 2,
        Kind::Keyboard => 3,
    });
    (out, cache, missing)
}
