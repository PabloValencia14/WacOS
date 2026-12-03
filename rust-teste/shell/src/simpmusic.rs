//! Lector local de SimpMusic (`%USERPROFILE%\.simpmusic\db\Music Database`) e integración por protocolo `simpmusic://`.
#![allow(dead_code)]

use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use comum::windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use comum::windows::Win32::UI::Shell::SHCreateMemStream;
use comum::windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

use crate::shell;

const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_OPEN_READONLY: i32 = 0x0000_0001;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimpKind {
    Album,
    Playlist,
    Song,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimpItem {
    pub kind: SimpKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumb_url: String,
}

#[derive(Clone)]
struct ThumbPixels {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

enum ThumbState {
    Pending,
    Ready(ThumbPixels),
    Failed,
}

static THUMBS: OnceLock<Mutex<HashMap<String, ThumbState>>> = OnceLock::new();
static NOTIFY_HWND: AtomicIsize = AtomicIsize::new(0);
static NOTIFY_MSG: AtomicU32 = AtomicU32::new(0);

fn thumbs() -> &'static Mutex<HashMap<String, ThumbState>> {
    THUMBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn set_notify(wnd: HWND, msg: u32) {
    NOTIFY_HWND.store(wnd.0 as isize, Ordering::Relaxed);
    NOTIFY_MSG.store(msg, Ordering::Relaxed);
}

#[derive(Clone, Default)]
struct Cache {
    items: Vec<SimpItem>,
    last_mtime_ns: u128,
    last_check_ms: u64,
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn cache() -> &'static Mutex<Cache> {
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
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
            })
        })
        .as_ref()
}

struct Db {
    api: &'static SqliteApi,
    raw: *mut c_void,
}

impl Db {
    fn open_ro(api: &'static SqliteApi, path: &std::path::Path) -> Option<Self> {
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
}

impl<'a> Drop for Stmt<'a> {
    fn drop(&mut self) {
        unsafe { (self.api.finalize)(self.raw) };
    }
}

fn db_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    let p = PathBuf::from(home).join(".simpmusic").join("db").join("Music Database");
    if p.exists() { Some(p) } else { None }
}

fn file_mtime_ns(p: &std::path::Path) -> u128 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn clean_artist(raw: &str) -> String {
    let t = raw.trim();
    if !t.starts_with('[') || !t.ends_with(']') {
        return t.to_string();
    }
    let inner = &t[1..t.len() - 1];
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    for ch in inner.chars() {
        if esc {
            cur.push(ch);
            esc = false;
        } else if ch == '\\' && in_str {
            esc = true;
        } else if ch == '"' {
            if in_str {
                let s = cur.trim().to_string();
                if !s.is_empty() {
                    parts.push(s);
                }
                cur.clear();
                in_str = false;
            } else {
                in_str = true;
            }
        } else if in_str {
            cur.push(ch);
        }
    }
    if parts.is_empty() {
        t.trim_matches(|c| c == '[' || c == ']' || c == '"' || c == ' ').to_string()
    } else {
        parts.join(", ")
    }
}

fn extract_thumb_url(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return t.split_whitespace().next().unwrap_or("").to_string();
    }
    let start = t.find("https://").or_else(|| t.find("http://"));
    let Some(i) = start else {
        return String::new();
    };
    let rest = &t[i..];
    let end = rest
        .find(|c: char| c == '"' || c == '\'' || c == ',' || c == '}' || c == ']' || c.is_whitespace())
        .unwrap_or(rest.len());
    rest[..end].replace("\\/", "/")
}

fn http_get(url: &str) -> Option<Vec<u8>> {
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let out = std::process::Command::new(format!("{sys}\\System32\\curl.exe"))
        .args(["-s", "-f", "-L", "--max-time", "8", url])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

fn decode_image(bytes: &[u8]) -> Option<ThumbPixels> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let res = (|| -> Option<ThumbPixels> {
            let stream = SHCreateMemStream(Some(bytes))?;
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let dec = factory
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                .ok()?;
            let frame = dec.GetFrame(0).ok()?;
            let conv = factory.CreateFormatConverter().ok()?;
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
            let (mut w, mut h) = (0, 0);
            conv.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 || w > 2048 || h > 2048 {
                return None;
            }
            let mut px = vec![0u8; (w * h * 4) as usize];
            conv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
            Some(ThumbPixels { w, h, px })
        })();
        if com {
            CoUninitialize();
        }
        res
    }
}

pub fn thumb_pixels(url: &str) -> Option<(u32, u32, Vec<u8>)> {
    if url.is_empty() {
        return None;
    }
    {
        let mut map = thumbs().lock().unwrap();
        match map.get(url) {
            Some(ThumbState::Ready(p)) => return Some((p.w, p.h, p.px.clone())),
            Some(ThumbState::Pending) | Some(ThumbState::Failed) => return None,
            None => {
                if map.len() >= 64 {
                    map.retain(|_, v| matches!(v, ThumbState::Pending));
                }
                map.insert(url.to_string(), ThumbState::Pending);
            }
        }
    }
    let url_owned = url.to_string();
    std::thread::spawn(move || {
        let decoded = http_get(&url_owned).and_then(|b| decode_image(&b));
        let ok = decoded.is_some();
        {
            let mut map = thumbs().lock().unwrap();
            map.insert(
                url_owned,
                match decoded {
                    Some(p) => ThumbState::Ready(p),
                    None => ThumbState::Failed,
                },
            );
        }
        if ok {
            let hwnd = NOTIFY_HWND.load(Ordering::Relaxed);
            let msg = NOTIFY_MSG.load(Ordering::Relaxed);
            if hwnd != 0 && msg != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(hwnd as *mut c_void), msg, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
    None
}

pub fn is_installed() -> bool {
    if let Some(loc) = std::env::var_os("LOCALAPPDATA") {
        let loc_p = PathBuf::from(&loc);
        let pkgs = loc_p.join("Packages");
        if let Ok(rd) = std::fs::read_dir(&pkgs) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("simpmusic_") {
                    return true;
                }
            }
        }
        let prog = loc_p.join("Programs").join("SimpMusic");
        if prog.exists() {
            return true;
        }
    }
    crate::apps::list()
        .iter()
        .any(|a| a.id.to_ascii_lowercase().contains("simpmusic") || a.name.eq_ignore_ascii_case("SimpMusic"))
}

pub fn has_items() -> bool {
    !cache().lock().unwrap().items.is_empty()
}

pub fn items() -> Vec<SimpItem> {
    let now = unsafe { comum::windows::Win32::System::SystemInformation::GetTickCount64() };
    let mut c = cache().lock().unwrap();
    if now.saturating_sub(c.last_check_ms) < 2500 {
        return c.items.clone();
    }
    c.last_check_ms = now;

    if !is_installed() {
        c.items.clear();
        return Vec::new();
    }

    let Some(dbp) = db_path() else {
        c.items.clear();
        return Vec::new();
    };
    let mut wal = dbp.as_os_str().to_os_string();
    wal.push("-wal");
    let mtime = file_mtime_ns(&dbp).max(file_mtime_ns(std::path::Path::new(&wal)));
    if mtime != 0 && mtime == c.last_mtime_ns && !c.items.is_empty() {
        return c.items.clone();
    }

    let Some(api) = sqlite_api() else {
        return c.items.clone();
    };
    let Some(db) = Db::open_ro(api, &dbp) else {
        return c.items.clone();
    };

    let mut out = Vec::new();
    // 1. Álbumes guardados
    if let Some(st) = db.prepare(
        "SELECT COALESCE(audioPlaylistId, ''), COALESCE(browseId, ''), COALESCE(title, ''), COALESCE(artistName, ''), COALESCE(thumbnails, '') \
         FROM album ORDER BY rowid DESC LIMIT 6",
    ) {
        while st.step_row() {
            let pid = st.col_str(0);
            let bid = st.col_str(1);
            let title = st.col_str(2);
            let artist = clean_artist(&st.col_str(3));
            let thumb_url = extract_thumb_url(&st.col_str(4));
            let id = if !pid.is_empty() { pid } else { bid };
            if !id.is_empty() && !title.is_empty() {
                out.push(SimpItem { kind: SimpKind::Album, id, title, subtitle: artist, thumb_url });
            }
        }
    }
    // 2. Playlists (remotas e locais com youtubePlaylistId)
    if let Some(st) = db.prepare(
        "SELECT COALESCE(id, ''), COALESCE(title, ''), COALESCE(author, ''), COALESCE(thumbnails, '') FROM playlist ORDER BY rowid DESC LIMIT 6",
    ) {
        while st.step_row() {
            let id = st.col_str(0);
            let title = st.col_str(1);
            let author = clean_artist(&st.col_str(2));
            let thumb_url = extract_thumb_url(&st.col_str(3));
            if !id.is_empty() && !title.is_empty() {
                out.push(SimpItem { kind: SimpKind::Playlist, id, title, subtitle: author, thumb_url });
            }
        }
    }
    if let Some(st) = db.prepare(
        "SELECT COALESCE(youtubePlaylistId, ''), COALESCE(title, ''), COALESCE(thumbnail, '') FROM local_playlist \
         WHERE youtubePlaylistId IS NOT NULL AND youtubePlaylistId != '' ORDER BY rowid DESC LIMIT 4",
    ) {
        while st.step_row() {
            let id = st.col_str(0);
            let title = st.col_str(1);
            let thumb_url = extract_thumb_url(&st.col_str(2));
            if !id.is_empty() && !title.is_empty() && !out.iter().any(|x| x.id == id) {
                out.push(SimpItem { kind: SimpKind::Playlist, id, title, subtitle: "Playlist".into(), thumb_url });
            }
        }
    }
    // 3. Canciones recientes / en biblioteca
    if let Some(st) = db.prepare(
        "SELECT COALESCE(videoId, ''), COALESCE(title, ''), COALESCE(artistName, ''), COALESCE(albumName, ''), COALESCE(thumbnails, '') \
         FROM song ORDER BY rowid DESC LIMIT 8",
    ) {
        while st.step_row() {
            let id = st.col_str(0);
            let title = st.col_str(1);
            let artist = clean_artist(&st.col_str(2));
            let album = st.col_str(3);
            let thumb_url = extract_thumb_url(&st.col_str(4));
            if !id.is_empty() && !title.is_empty() {
                let sub = if !artist.is_empty() { artist } else { album };
                out.push(SimpItem { kind: SimpKind::Song, id, title, subtitle: sub, thumb_url });
            }
        }
    }

    c.last_mtime_ns = mtime;
    c.items = out.clone();
    out
}

pub fn play_item(item: &SimpItem) {
    let url = match item.kind {
        SimpKind::Album | SimpKind::Playlist => format!("simpmusic://playlist?list={}", item.id),
        SimpKind::Song => format!("simpmusic://watch?v={}", item.id),
    };
    shell::abrir(Some("open"), &url, "", "", SW_SHOWNORMAL);
}
