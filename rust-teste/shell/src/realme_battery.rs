//! Read-only battery query for the realme Buds Air 7 Pro (OPPO/TL RFCOMM).
//! Protocol references: https://github.com/MageshwarSV/QuickBuds/blob/main/docs/PROTOCOL.md
//! No pairing, settings changes, or unsolicited control commands.
use crate::central::BtBatteryPart;
use std::{collections::HashMap, sync::{Mutex, OnceLock}, time::{Duration, Instant}};
use comum::windows::Win32::Networking::WinSock::WSADATA;

const INVALID: usize = usize::MAX;
#[repr(C)] struct FdSet { count: u32, sockets: [usize; 64] }
#[repr(C)] struct Timeval { seconds: i32, micros: i32 }
impl FdSet { fn one(s: usize) -> Self { let mut sockets = [0; 64]; sockets[0] = s; Self { count: 1, sockets } } }
#[link(name = "ws2_32")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut WSADATA) -> i32;
    fn WSACleanup() -> i32;
    fn WSAGetLastError() -> i32;
    #[link_name = "socket"] fn bt_socket(af: i32, kind: i32, protocol: i32) -> usize;
    #[link_name = "closesocket"] fn bt_close(s: usize) -> i32;
    #[link_name = "ioctlsocket"] fn bt_ioctl(s: usize, cmd: i32, arg: *mut u32) -> i32;
    #[link_name = "connect"] fn bt_connect(s: usize, addr: *const u8, len: i32) -> i32;
    #[link_name = "getsockopt"] fn bt_getopt(s: usize, level: i32, name: i32, value: *mut i32, len: *mut i32) -> i32;
    #[link_name = "select"] fn bt_select(n: i32, r: *mut FdSet, w: *mut FdSet, e: *mut FdSet, timeout: *const Timeval) -> i32;
    #[link_name = "send"] fn bt_send(s: usize, data: *const u8, len: i32, flags: i32) -> i32;
    #[link_name = "recv"] fn bt_recv(s: usize, data: *mut u8, len: i32, flags: i32) -> i32;
}
struct Session;
impl Drop for Session { fn drop(&mut self) { unsafe { WSACleanup(); } } }
struct Socket(usize);
impl Drop for Socket { fn drop(&mut self) { unsafe { bt_close(self.0); } } }

fn ready(s: usize, write: bool, deadline: Instant) -> bool {
    let Some(left) = deadline.checked_duration_since(Instant::now()) else { return false };
    let us = left.as_micros().min(2_000_000) as i32;
    let tv = Timeval { seconds: us / 1_000_000, micros: us % 1_000_000 };
    let mut set = FdSet::one(s); let mut err = FdSet::one(s);
    let p = &mut set as *mut FdSet;
    let n = unsafe { bt_select(0, if write { std::ptr::null_mut() } else { p }, if write { p } else { std::ptr::null_mut() }, &mut err, &tv) };
    n > 0 && err.count == 0 && set.count > 0
}

fn query(address: u64, uuid: [u8;16]) -> Option<Vec<BtBatteryPart>> {
    let mut data = WSADATA::default();
    if unsafe { WSAStartup(0x0202, &mut data) } != 0 { return None }
    let _session = Session;
    let s = Socket(unsafe { bt_socket(32, 1, 3) });
    if s.0 == INVALID { std::mem::forget(s); return None }
    let mut nonblocking = 1u32;
    if unsafe { bt_ioctl(s.0, 0x8004667eu32 as i32, &mut nonblocking) } != 0 { return None }
    // Packed SOCKADDR_BTH; service UUID is encoded in Windows GUID byte order.
    let mut addr = [0u8; 30];
    addr[..2].copy_from_slice(&32u16.to_le_bytes());
    addr[2..10].copy_from_slice(&address.to_le_bytes());
    addr[10..26].copy_from_slice(&uuid);
    let rc = unsafe { bt_connect(s.0, addr.as_ptr(), addr.len() as i32) };
    if rc != 0 {
        if !matches!(unsafe { WSAGetLastError() }, 10035 | 10036 | 10037) { return None }
        if !ready(s.0, true, Instant::now()+Duration::from_secs(2)) { return None }
        let mut err = 0i32; let mut len = 4;
        if unsafe { bt_getopt(s.0, 0xffff, 0x1007, &mut err, &mut len) } != 0 || err != 0 { return None }
    }
    let battery = request(s.0, 6, 1)?;
    let wearing = request(s.0, 9, 2).and_then(|p| parse_wearing(&p));
    active_components(&battery, wearing)
}

// If the model doesn't return wearing status, a single reported noncharging
// bud with no reported case can be the outside bud. Two battery readings alone
// are NOT proof that both earbuds are available.
fn active_components(battery: &[u8], wearing: Option<[Option<u8>; 3]>) -> Option<Vec<BtBatteryPart>> {
    let mut parts = parse_payload(battery)?;
    let ear_count = parts.iter().filter(|p| p.label == "Left" || p.label == "Right").count();
    let case_reported = parts.iter().any(|p| p.label == "Case");
    let explicit = wearing.as_ref().is_some_and(|w| w[0].is_some() || w[1].is_some());
    parts.retain(|p| match p.label.as_str() {
        "Left" | "Right" => {
            let index = if p.label == "Left" { 0 } else { 1 };
            match wearing.as_ref().and_then(|w| w[index]) {
                Some(1 | 3 | 5 | 7) => true,
                Some(0 | 4) => false,
                _ => !explicit && ear_count == 1 && !case_reported
                    && battery_raw(battery, index + 1).is_some_and(|v| v & 0x80 == 0),
            }
        }
        "Case" => wearing.as_ref().and_then(|w| w[2]) != Some(0),
        _ => false,
    });
    if parts.is_empty() && !explicit && ear_count > 0 { None } else { Some(parts) }
}

fn request(s: usize, cmd: u8, seq: u8) -> Option<Vec<u8>> {
    let deadline = Instant::now()+Duration::from_secs(2);
    let packet = [0xaa, 7, 0, 0, cmd, 1, seq, 0, 0];
    let mut sent = 0;
    while sent < packet.len() {
        if !ready(s, true, deadline) { return None }
        let n = unsafe { bt_send(s, packet[sent..].as_ptr(), (packet.len()-sent) as i32, 0) };
        if n <= 0 { return None } sent += n as usize;
    }
    let mut bytes = Vec::new(); let mut chunk = [0u8; 512];
    while bytes.len() < 8192 && ready(s, false, deadline) {
        let n = unsafe { bt_recv(s, chunk.as_mut_ptr(), chunk.len() as i32, 0) };
        if n <= 0 { break }
        bytes.extend_from_slice(&chunk[..n as usize]);
        if let Some(payload) = frame_payload(&bytes, cmd, seq) { return Some(payload) }
    }
    None
}

fn component_pairs(payload: &[u8]) -> Option<&[u8]> {
    for skip in [0, 1] {
        let p = payload.get(skip..)?;
        let Some(&count) = p.first() else { continue; };
        if skip == 1 && payload.first() != Some(&0) { continue; }
        if !(1..=3).contains(&count) || p.len() != 1 + 2 * count as usize { continue; }
        let mut seen = [false; 3];
        if p[1..].chunks_exact(2).all(|pair| {
            if !(1..=3).contains(&pair[0]) { return false; }
            let i = (pair[0] - 1) as usize;
            if seen[i] { return false; }
            seen[i] = true;
            true
        }) { return Some(&p[1..]); }
    }
    None
}
fn battery_raw(payload: &[u8], index: usize) -> Option<u8> {
    component_pairs(payload)?.chunks_exact(2).find(|p| p[0] as usize == index).map(|p| p[1])
}
fn parse_wearing(payload: &[u8]) -> Option<[Option<u8>; 3]> {
    let mut out = [None; 3];
    for p in component_pairs(payload)?.chunks_exact(2) {
        if matches!(p[1], 0 | 1 | 3 | 4 | 5 | 7) { out[(p[0] - 1) as usize] = Some(p[1]); }
    }
    Some(out)
}
fn parse_payload(payload: &[u8]) -> Option<Vec<BtBatteryPart>> {
    let p = if payload.first() == Some(&0) && payload.len() >= 2 { &payload[1..] } else { payload };
    let count = *p.first()? as usize;
    if !(1..=3).contains(&count) || p.len() != 1+2*count { return None }
    let mut seen = [false; 3]; let mut levels = [None; 3];
    for pair in p[1..].chunks_exact(2) {
        if !(1..=3).contains(&pair[0]) { return None }
        let i = (pair[0]-1) as usize;
        if seen[i] { return None } seen[i] = true;
        let level = pair[1] & 0x7f;
        if level > 100 { return None }
        // Zero with no charging flag can mean unknown (closed case).
        if level != 0 { levels[i] = Some(level); }
    }
    Some(levels.iter().zip(["Left", "Right", "Case"]).filter_map(|(level, label)| level.map(|v| BtBatteryPart { label: label.to_string(), level: v as i32 })).collect())
}
fn frame_payload(bytes: &[u8], cmd: u8, seq: u8) -> Option<Vec<u8>> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != 0xaa { i+=1; continue }
        let mut pos=i+1; let mut len=0usize; let mut done=false;
        for shift in [0,7,14] {
            let b=*bytes.get(pos)?; pos+=1; len |= ((b&127) as usize)<<shift;
            if b&128==0 { done=true; break }
        }
        if !done || !(7..=4096).contains(&len) { i+=1; continue }
        let f=bytes.get(pos..pos+len)?;
        if f[..2]==[0,0] && f[2..4]==[cmd,0x81] && f[4]==seq && u16::from_le_bytes([f[5],f[6]]) as usize==len-7 {
            return Some(f[7..].to_vec())
        }
        i=pos+len;
    }
    None
}
type Cache = HashMap<u64,(Instant,Option<Vec<BtBatteryPart>>)>;
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
pub fn supported(name: &str) -> bool {
    let model: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    matches!(model.as_str(), "realmebudsair7pro" | "realmeair7pro" | "realmebudsair7" | "realmebudsair6pro" | "realmebudsair6" | "realmebudsair5pro" | "realmebudsair5" | "realmebudsair8" | "realmebudsair8pro")
}
pub fn read(name: &str, address: u64) -> Option<Vec<BtBatteryPart>> {
    if !supported(name) { return None }
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((at, parts))=cache.lock().unwrap().get(&address) {
        if at.elapsed() < Duration::from_secs(if parts.is_some() {8} else {20}) { return parts.clone() }
    }
    // GUIDs 0000079A-D102-11E1-9B23-00025B00A5A5, 00001107-D102-11E1-9B23-00025B00A5A5.
    let ids=[
        [0x9a,0x07,0,0,0x02,0xd1,0xe1,0x11,0x9b,0x23,0,2,0x5b,0,0xa5,0xa5],
        [0x07,0x11,0,0,0x02,0xd1,0xe1,0x11,0x9b,0x23,0,2,0x5b,0,0xa5,0xa5],
        [0x01,0x11,0,0,0,0,0,0x10,0x80,0,0,0x80,0x5f,0x9b,0x34,0xfb],
    ];
    let parts=ids.into_iter().find_map(|uuid| query(address,uuid));
    let mut c=cache.lock().unwrap(); c.retain(|_,(t,_)| t.elapsed()<Duration::from_secs(600));
    c.insert(address,(Instant::now(),parts.clone())); parts
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn component_order_and_unknown() {
        let parts=parse_payload(&[3,2,84,1,0x80|70,3,0]).unwrap();
        assert_eq!(parts.len(),2); assert_eq!(parts[0].label,"Left"); assert_eq!(parts[0].level,70); assert_eq!(parts[1].level,84);
        assert!(parse_payload(&[2,1,50,1,80]).is_none());
        assert!(parse_payload(&[1,2,127]).is_none());
    }
    #[test] fn only_active_buds_and_known_case() {
        let data = [3, 1, 84, 2, 70, 3, 92];
        let parts = active_components(&data, Some([Some(3), Some(4), Some(4)])).unwrap();
        assert_eq!(parts.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), vec!["Left", "Case"]);
        assert_eq!(active_components(&data, Some([Some(1), Some(7), Some(4)])).unwrap().len(), 3);
        assert!(active_components(&[2,1,80,2,70], None).is_none());
        assert_eq!(active_components(&[1,2,81], None).unwrap()[0].label, "Right");
        assert!(active_components(&[2,1,80,2,70], Some([Some(0), Some(4), None])).unwrap().is_empty());
    }
    #[test] fn frame_and_status_variant() {
        let packet=[0xaa,11,0,0,6,0x81,1,4,0,0,1,2,91];
        assert!(frame_payload(&packet[..8], 6, 1).is_none());
        assert_eq!(parse_payload(&frame_payload(&packet, 6, 1).unwrap()).unwrap()[0].level,91);
        assert_eq!(parse_wearing(&[0,3,1,3,2,4,3,4]), Some([Some(3), Some(4), Some(4)]));
        assert_eq!(parse_wearing(&[1,1,5]), Some([Some(5), None, None]));
        assert!(parse_payload(&[1,3,0x80]).unwrap().is_empty());
    }
}
