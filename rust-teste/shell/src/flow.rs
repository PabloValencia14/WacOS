//! Lector e integración local de Flow (`%LOCALAPPDATA%\Flow\flow.db` y ventana de grabación).
#![allow(dead_code)]

use std::collections::VecDeque;
use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Storage::FileSystem::*;
use comum::windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use comum::windows::Win32::System::Diagnostics::ToolHelp::*;
use comum::windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
use comum::windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use comum::windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use comum::windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use comum::windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow,
    ShowWindowAsync, GA_ROOT, SW_RESTORE, SW_SHOWNORMAL,
};
use comum::{pc, wz};

use crate::shell;

const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_OPEN_READONLY: i32 = 0x0000_0001;

// `notch-state.json` is a heartbeat protocol: active states must be refreshed
// frequently, while a successful transcription may remain visible briefly.
const LIVE_HEARTBEAT_MAX_AGE_MS: u64 = 1_500;
const LIVE_SUCCESS_MAX_AGE_MS: u64 = 4_200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictationItem {
    pub id: i64,
    pub text: String,
    pub app_name: String,
    pub duration_secs: i64,
    pub word_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowNotice {
    pub text: String,
    pub word_count: i64,
    pub app_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LiveState {
    #[default]
    Idle,
    Recording,
    Processing,
    Success,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LiveBubble {
    pub state: LiveState,
    pub elapsed: String,
    pub preview: String,
    pub level_milli: u16,
    pub timestamp_ms: u64,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub available: bool,
    pub running: bool,
    pub recording: bool,
    pub live: LiveBubble,
    pub total_dictations: usize,
    pub recent: Vec<DictationItem>,
}

struct Shared {
    snapshot: Snapshot,
    notices: VecDeque<FlowNotice>,
}

static STATE: OnceLock<Mutex<Shared>> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);
static TARGET_WND: AtomicIsize = AtomicIsize::new(0);
static TARGET_MSG: AtomicIsize = AtomicIsize::new(0);

fn shared() -> &'static Mutex<Shared> {
    STATE.get_or_init(|| {
        Mutex::new(Shared {
            snapshot: Snapshot::default(),
            notices: VecDeque::new(),
        })
    })
}

pub fn snapshot() -> Snapshot {
    shared().lock().unwrap().snapshot.clone()
}

pub fn pop_notice() -> Option<FlowNotice> {
    shared().lock().unwrap().notices.pop_front()
}

pub fn start(hwnd: HWND, wm_msg: u32) {
    TARGET_WND.store(hwnd.0 as isize, Ordering::Relaxed);
    TARGET_MSG.store(wm_msg as isize, Ordering::Relaxed);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("flow-watch".into())
        .spawn(watcher_loop)
        .ok();
}

fn post_update() {
    let h = TARGET_WND.load(Ordering::Relaxed);
    let m = TARGET_MSG.load(Ordering::Relaxed) as u32;
    if h != 0 && m != 0 {
        unsafe {
            let _ = PostMessageW(HWND(h as *mut c_void), m, WPARAM(0), LPARAM(0));
        }
    }
}

struct SqliteApi {
    open_v2: unsafe extern "C" fn(*const i8, *mut *mut c_void, i32, *const i8) -> i32,
    close: unsafe extern "C" fn(*mut c_void) -> i32,
    busy_timeout: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    prepare_v2: unsafe extern "C" fn(*mut c_void, *const i8, i32, *mut *mut c_void, *mut *const i8) -> i32,
    step: unsafe extern "C" fn(*mut c_void) -> i32,
    finalize: unsafe extern "C" fn(*mut c_void) -> i32,
    column_text: unsafe extern "C" fn(*mut c_void, i32) -> *const u8,
    column_bytes: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    column_int64: unsafe extern "C" fn(*mut c_void, i32) -> i64,
}

static SQLITE: OnceLock<Option<SqliteApi>> = OnceLock::new();

fn sqlite_api() -> Option<&'static SqliteApi> {
    SQLITE
        .get_or_init(|| unsafe {
            let h = LoadLibraryW(w!("winsqlite3.dll")).ok()?;
            macro_rules! sym {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(h, PCSTR(concat!($name, "\0").as_ptr()))?)
                };
            }
            Some(SqliteApi {
                open_v2: sym!("sqlite3_open_v2"),
                close: sym!("sqlite3_close"),
                busy_timeout: sym!("sqlite3_busy_timeout"),
                prepare_v2: sym!("sqlite3_prepare_v2"),
                step: sym!("sqlite3_step"),
                finalize: sym!("sqlite3_finalize"),
                column_text: sym!("sqlite3_column_text"),
                column_bytes: sym!("sqlite3_column_bytes"),
                column_int64: sym!("sqlite3_column_int64"),
            })
        })
        .as_ref()
}

struct Db {
    api: &'static SqliteApi,
    raw: *mut c_void,
}

impl Db {
    fn open_ro(api: &'static SqliteApi, path: &Path) -> Option<Self> {
        let cpath = CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let mut raw = std::ptr::null_mut();
        let rc = unsafe { (api.open_v2)(cpath.as_ptr(), &mut raw, SQLITE_OPEN_READONLY, std::ptr::null()) };
        if rc != SQLITE_OK || raw.is_null() {
            if !raw.is_null() {
                unsafe { (api.close)(raw) };
            }
            return None;
        }
        unsafe { (api.busy_timeout)(raw, 150) };
        Some(Self { api, raw })
    }

    fn prepare(&self, sql: &str) -> Option<Stmt<'_>> {
        let csql = CString::new(sql).ok()?;
        let mut stmt = std::ptr::null_mut();
        let rc = unsafe { (self.api.prepare_v2)(self.raw, csql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) };
        if rc != SQLITE_OK || stmt.is_null() {
            return None;
        }
        Some(Stmt { api: self.api, raw: stmt, _db: self })
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.raw) };
    }
}

struct Stmt<'a> {
    api: &'static SqliteApi,
    raw: *mut c_void,
    _db: &'a Db,
}

impl<'a> Stmt<'a> {
    fn step_row(&self) -> bool {
        unsafe { (self.api.step)(self.raw) == SQLITE_ROW }
    }

    fn col_str(&self, idx: i32) -> String {
        unsafe {
            let p = (self.api.column_text)(self.raw, idx);
            if p.is_null() {
                return String::new();
            }
            let len = (self.api.column_bytes)(self.raw, idx).max(0) as usize;
            String::from_utf8_lossy(std::slice::from_raw_parts(p, len)).into_owned()
        }
    }

    fn col_i64(&self, idx: i32) -> i64 {
        unsafe { (self.api.column_int64)(self.raw, idx) }
    }
}

impl<'a> Drop for Stmt<'a> {
    fn drop(&mut self) {
        unsafe { (self.api.finalize)(self.raw) };
    }
}

fn flow_dir() -> Option<PathBuf> {
    let loc = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(loc).join("Flow"))
}

fn flow_pids() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        while ok {
            let n = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let name = String::from_utf16_lossy(&pe.szExeFile[..n]);
            if name.eq_ignore_ascii_case("Flow.exe") || name.eq_ignore_ascii_case("Flow.Windows.exe") {
                out.push(pe.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Detecta si la burbuja flotante (`RecordingIndicatorWindow`, ancho ~404 px, sin barra de tareas) de `Flow.exe` está visible.
fn detect_recording(pids: &[u32]) -> bool {
    if pids.is_empty() {
        return false;
    }
    struct Probe<'a> {
        pids: &'a [u32],
        found: bool,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let p = &mut *(l.0 as *mut Probe);
        if !IsWindowVisible(h).as_bool() {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !p.pids.contains(&pid) {
            return TRUE;
        }
        let mut r = RECT::default();
        if comum::windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r).is_ok() {
            let w = r.right - r.left;
            let h_ = r.bottom - r.top;
            // RecordingIndicatorWindow tiene 404x208 DIP (y nunca pasa de ~550 px de ancho)
            if (280..=620).contains(&w) && (45..=320).contains(&h_) {
                p.found = true;
                return FALSE;
            }
        }
        TRUE
    }
    let mut probe = Probe { pids, found: false };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut probe as *mut _ as isize));
    }
    probe.found
}

fn json_str_field(json: &str, key: &str) -> String {
    let pat = format!("\"{key}\":\"");
    let Some(i) = json.find(&pat) else { return String::new() };
    let rest = &json[i + pat.len()..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => {}
                Some('t') => out.push(' '),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
                Some(o) => out.push(o),
                None => break,
            }
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    out
}

fn json_num_field(json: &str, key: &str) -> f64 {
    let pat = format!("\"{key}\":");
    let Some(i) = json.find(&pat) else { return 0.0 };
    let rest = json[i + pat.len()..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().unwrap_or(0.0)
}

fn read_live_bubble(dir: &Path, running: bool) -> LiveBubble {
    if !running {
        return LiveBubble::default();
    }
    let Ok(raw) = std::fs::read_to_string(dir.join("notch-state.json")) else {
        return LiveBubble::default();
    };
    let state = match json_str_field(&raw, "state").as_str() {
        "recording" => LiveState::Recording,
        "processing" => LiveState::Processing,
        "success" => LiveState::Success,
        _ => return LiveBubble::default(),
    };
    let timestamp_ms = json_num_field(&raw, "ts").max(0.0) as u64;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let max_age_ms = if state == LiveState::Success {
        LIVE_SUCCESS_MAX_AGE_MS
    } else {
        LIVE_HEARTBEAT_MAX_AGE_MS
    };
    if timestamp_ms == 0
        || timestamp_ms > now_ms.saturating_add(1_000)
        || now_ms.saturating_sub(timestamp_ms) > max_age_ms
    {
        return LiveBubble::default();
    }
    let elapsed = json_str_field(&raw, "elapsed");
    let preview = json_str_field(&raw, "preview");
    let lvl = (json_num_field(&raw, "level").clamp(0.0, 1.0) * 1000.0).round() as u16;
    LiveBubble {
        state,
        elapsed,
        preview,
        level_milli: lvl,
        timestamp_ms,
    }
}

fn flow_exe_path() -> Option<PathBuf> {
    let loc = std::env::var_os("LOCALAPPDATA")?;
    let base = PathBuf::from(loc).join("Programs").join("Flow");
    for name in ["Flow.Windows.exe", "Flow.exe"] {
        let p = base.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn is_installed(running: bool) -> bool {
    running || flow_exe_path().is_some()
}

fn poll_once(dir: &Path, last_id: &mut i64) -> (Snapshot, Option<FlowNotice>) {
    let pids = flow_pids();
    let running = !pids.is_empty();
    if !is_installed(running) {
        return (Snapshot::default(), None);
    }
    let live = read_live_bubble(dir, running);
    let recording = live.state == LiveState::Recording || detect_recording(&pids);
    let db_path = dir.join("flow.db");
    if !db_path.exists() {
        return (
            Snapshot { available: false, running, recording, live, total_dictations: 0, recent: Vec::new() },
            None,
        );
    }
    let Some(api) = sqlite_api() else {
        return (
            Snapshot { available: false, running, recording, live, total_dictations: 0, recent: Vec::new() },
            None,
        );
    };
    let Some(db) = Db::open_ro(api, &db_path) else {
        return (
            Snapshot { available: true, running, recording, live, total_dictations: 0, recent: Vec::new() },
            None,
        );
    };

    let total_dictations = db
        .prepare("SELECT COUNT(*) FROM dictations_history")
        .and_then(|st| if st.step_row() { Some(st.col_i64(0).max(0) as usize) } else { None })
        .unwrap_or(0);

    let mut recent = Vec::new();
    if let Some(st) = db.prepare(
        "SELECT id, COALESCE(text, ''), COALESCE(app_name, ''), COALESCE(duration_seconds, 0), COALESCE(word_count, 0) \
         FROM dictations_history ORDER BY id DESC LIMIT 10",
    ) {
        while st.step_row() {
            let id = st.col_i64(0);
            let text = st.col_str(1);
            let app_name = st.col_str(2);
            let duration_secs = st.col_i64(3);
            let word_count = st.col_i64(4);
            if !text.trim().is_empty() {
                recent.push(DictationItem { id, text, app_name, duration_secs, word_count });
            }
        }
    }

    let mut notice = None;
    if let Some(first) = recent.first() {
        if *last_id < 0 {
            *last_id = first.id;
        } else if first.id > *last_id {
            *last_id = first.id;
            notice = Some(FlowNotice {
                text: first.text.clone(),
                word_count: first.word_count,
                app_name: first.app_name.clone(),
            });
        }
    } else if *last_id < 0 {
        *last_id = 0;
    }

    (
        Snapshot { available: true, running, recording, live, total_dictations, recent },
        notice,
    )
}

struct DirWatch {
    dir: HANDLE,
    ev: HANDLE,
    ov: Box<OVERLAPPED>,
    buf: Vec<u8>,
}

impl DirWatch {
    fn open(path: &Path) -> Option<Self> {
        let wp = wz(&path.to_string_lossy());
        let dir = unsafe {
            CreateFileW(
                pc(&wp),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
            .ok()?
        };
        let ev = unsafe { CreateEventW(None, true, false, None).ok()? };
        let mut w = Self {
            dir,
            ev,
            ov: Box::new(OVERLAPPED::default()),
            buf: vec![0u8; 8192],
        };
        if !w.arm() {
            return None;
        }
        Some(w)
    }

    fn arm(&mut self) -> bool {
        unsafe {
            let _ = ResetEvent(self.ev);
            *self.ov = OVERLAPPED { hEvent: self.ev, ..Default::default() };
            let r = ReadDirectoryChangesW(
                self.dir,
                self.buf.as_mut_ptr() as *mut c_void,
                self.buf.len() as u32,
                false,
                FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_FILE_NAME,
                None,
                Some(&mut *self.ov),
                None,
            );
            if r.is_err() {
                GetLastError() == ERROR_IO_PENDING
            } else {
                true
            }
        }
    }

    fn wait_change(&mut self, timeout_ms: u32) -> bool {
        let wr = unsafe { WaitForSingleObject(self.ev, timeout_ms) };
        if wr != WAIT_OBJECT_0 {
            return false;
        }
        let mut got = 0u32;
        let _ = unsafe { GetOverlappedResult(self.dir, &*self.ov, &mut got, false) };
        let _ = self.arm();
        true
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = CancelIo(self.dir);
            let _ = CloseHandle(self.ev);
            let _ = CloseHandle(self.dir);
        }
    }
}

fn watcher_loop() {
    let Some(dir) = flow_dir() else { return };
    let mut last_id = -1i64;
    let (mut last_snap, _) = poll_once(&dir, &mut last_id);
    {
        shared().lock().unwrap().snapshot = last_snap.clone();
    }
    post_update();

    let mut watch = DirWatch::open(&dir);
    loop {
        let live_active = last_snap.live.state != LiveState::Idle;
        let timeout = if live_active {
            60
        } else if last_snap.recording {
            500
        } else if last_snap.running {
            2000
        } else {
            10000
        };
        let changed = match &mut watch {
            Some(w) => w.wait_change(timeout),
            None => {
                std::thread::sleep(std::time::Duration::from_millis(timeout as u64));
                watch = DirWatch::open(&dir);
                false
            }
        };
        if changed {
            std::thread::sleep(std::time::Duration::from_millis(if live_active { 15 } else { 100 }));
        }
        let (snap, notice) = poll_once(&dir, &mut last_id);
        let snap_changed = snap != last_snap;
        let has_notice = notice.is_some();
        if snap_changed || has_notice {
            let mut sh = shared().lock().unwrap();
            if snap_changed {
                sh.snapshot = snap.clone();
                last_snap = snap;
            }
            if let Some(n) = notice {
                if sh.notices.len() >= 6 {
                    sh.notices.pop_front();
                }
                sh.notices.push_back(n);
            }
            drop(sh);
            post_update();
        }
    }
}

pub fn copy_text(text: &str) -> bool {
    let w_ = wz(text);
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let bytes = w_.len() * 2;
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(w_.as_ptr(), ptr, w_.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(13, HANDLE(hmem.0)); // CF_UNICODETEXT = 13
            }
        }
        let _ = CloseClipboard();
    }
    true
}

pub fn focus_app() {
    let pids = flow_pids();
    if !pids.is_empty() {
        struct Target<'a> {
            pids: &'a [u32],
            hwnd: HWND,
        }
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            let t = &mut *(l.0 as *mut Target);
            if !IsWindowVisible(h).as_bool() {
                return TRUE;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if !t.pids.contains(&pid) {
                return TRUE;
            }
            let mut r = RECT::default();
            if comum::windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r).is_ok() && (r.right - r.left) > 500 {
                t.hwnd = GetAncestor(h, GA_ROOT);
                return FALSE;
            }
            TRUE
        }
        let mut target = Target { pids: &pids, hwnd: HWND::default() };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut target as *mut _ as isize));
            if !target.hwnd.0.is_null() {
                if IsIconic(target.hwnd).as_bool() {
                    let _ = ShowWindowAsync(target.hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(target.hwnd);
                return;
            }
        }
    }
    if let Some(exe) = flow_exe_path() {
        shell::abrir(Some("open"), &exe.to_string_lossy(), "", "", SW_SHOWNORMAL);
    }
}
