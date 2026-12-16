use std::{ffi::{c_void,CString},path::Path,sync::OnceLock};
use comum::windows::{core::{s,w},Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW}};
const SQLITE_OK: i32 = 0;
const SQLITE_ROW: i32 = 100;
const SQLITE_DONE: i32 = 101;
const SQLITE_OPEN_READONLY: i32 = 1;
// ================= winsqlite3.dll dinâmica

type FnOpenV2 = unsafe extern "C" fn(*const u8, *mut *mut c_void, i32, *const u8) -> i32;
type FnCloseV2 = unsafe extern "C" fn(*mut c_void) -> i32;
type FnBusyTimeout = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type FnPrepareV2 = unsafe extern "C" fn(*mut c_void, *const u8, i32, *mut *mut c_void, *mut *const u8) -> i32;
type FnStep = unsafe extern "C" fn(*mut c_void) -> i32;
type FnReset = unsafe extern "C" fn(*mut c_void) -> i32;
type FnFinalize = unsafe extern "C" fn(*mut c_void) -> i32;
type FnBindInt64 = unsafe extern "C" fn(*mut c_void, i32, i64) -> i32;
type FnBindText = unsafe extern "C" fn(*mut c_void, i32, *const u8, i32, isize) -> i32;
type FnColText = unsafe extern "C" fn(*mut c_void, i32) -> *const u8;
type FnColBytes = unsafe extern "C" fn(*mut c_void, i32) -> i32;
type FnColInt64 = unsafe extern "C" fn(*mut c_void, i32) -> i64;

pub(crate) struct SqliteApi {
    _lib: usize,
    open_v2: FnOpenV2,
    close_v2: FnCloseV2,
    busy_timeout: FnBusyTimeout,
    prepare_v2: FnPrepareV2,
    step: FnStep,
    reset: FnReset,
    finalize: FnFinalize,
    bind_int64: FnBindInt64,
    bind_text: FnBindText,
    col_text: FnColText,
    col_bytes: FnColBytes,
    col_int64: FnColInt64,
}

static SQLITE: OnceLock<Option<SqliteApi>> = OnceLock::new();

pub(crate) fn sqlite_api() -> Option<&'static SqliteApi> {
    SQLITE
        .get_or_init(|| unsafe {
            let lib = LoadLibraryW(w!("winsqlite3.dll"))
                .or_else(|_| LoadLibraryW(w!("C:\\Windows\\System32\\winsqlite3.dll")))
                .ok()?;
            let open_v2: FnOpenV2 = std::mem::transmute(GetProcAddress(lib, s!("sqlite3_open_v2"))?);
            let close_v2: FnCloseV2 = std::mem::transmute(
                GetProcAddress(lib, s!("sqlite3_close_v2"))
                    .or_else(|| GetProcAddress(lib, s!("sqlite3_close")))?,
            );
            let busy_timeout: FnBusyTimeout =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_busy_timeout"))?);
            let prepare_v2: FnPrepareV2 =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_prepare_v2"))?);
            let step: FnStep = std::mem::transmute(GetProcAddress(lib, s!("sqlite3_step"))?);
            let reset: FnReset = std::mem::transmute(GetProcAddress(lib, s!("sqlite3_reset"))?);
            let finalize: FnFinalize =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_finalize"))?);
            let bind_int64: FnBindInt64 =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_bind_int64"))?);
            let bind_text: FnBindText =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_bind_text"))?);
            let col_text: FnColText =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_column_text"))?);
            let col_bytes: FnColBytes =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_column_bytes"))?);
            let col_int64: FnColInt64 =
                std::mem::transmute(GetProcAddress(lib, s!("sqlite3_column_int64"))?);
            Some(SqliteApi {
                _lib: lib.0 as usize,
                open_v2,
                close_v2,
                busy_timeout,
                prepare_v2,
                step,
                reset,
                finalize,
                bind_int64,
                bind_text,
                col_text,
                col_bytes,
                col_int64,
            })
        })
        .as_ref()
}

pub(crate) struct Db<'a> {
    api: &'a SqliteApi,
    raw: *mut c_void,
}

impl<'a> Db<'a> {
    pub(crate) fn open_ro(api: &'a SqliteApi, path: &Path) -> Option<Self> {
        let s = path.to_str()?;
        let c = CString::new(s).ok()?;
        let mut raw = std::ptr::null_mut();
        let rc = unsafe { (api.open_v2)(c.as_ptr() as *const u8, &mut raw, SQLITE_OPEN_READONLY, std::ptr::null()) };
        if rc != SQLITE_OK || raw.is_null() {
            if !raw.is_null() {
                unsafe { (api.close_v2)(raw) };
            }
            return None;
        }
        unsafe {
            (api.busy_timeout)(raw, 200);
        }
        Some(Db { api, raw })
    }

    pub(crate) fn prepare(&self, sql: &str) -> Option<Stmt<'a>> {
        let mut raw = std::ptr::null_mut();
        let bytes = sql.as_bytes();
        let rc = unsafe {
            (self.api.prepare_v2)(
                self.raw,
                bytes.as_ptr(),
                bytes.len() as i32,
                &mut raw,
                std::ptr::null_mut(),
            )
        };
        if rc != SQLITE_OK || raw.is_null() {
            return None;
        }
        Some(Stmt { api: self.api, raw })
    }
}

impl Drop for Db<'_> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                (self.api.close_v2)(self.raw);
            }
        }
    }
}

pub(crate) struct Stmt<'a> {
    api: &'a SqliteApi,
    raw: *mut c_void,
}

impl Stmt<'_> {
    pub(crate) fn bind_i64(&self, idx: i32, v: i64) -> bool {
        unsafe { (self.api.bind_int64)(self.raw, idx, v) == SQLITE_OK }
    }

    pub(crate) fn bind_str(&self, idx: i32, v: &str) -> bool {
        unsafe { (self.api.bind_text)(self.raw, idx, v.as_ptr(), v.len() as i32, -1) == SQLITE_OK }
    }

    pub(crate) fn execute(&self) -> bool {
        unsafe { (self.api.step)(self.raw) == SQLITE_DONE }
    }
    pub(crate) fn step_row(&self) -> bool {
        unsafe { (self.api.step)(self.raw) == SQLITE_ROW }
    }

    pub(crate) fn reset(&self) {
        unsafe { (self.api.reset)(self.raw) };
    }

    pub(crate) fn col_i64(&self, col: i32) -> i64 {
        unsafe { (self.api.col_int64)(self.raw, col) }
    }

    pub(crate) fn col_str(&self, col: i32) -> String {
        unsafe {
            let p = (self.api.col_text)(self.raw, col);
            let n = (self.api.col_bytes)(self.raw, col);
            if p.is_null() || n <= 0 {
                return String::new();
            }
            let slice = std::slice::from_raw_parts(p, n as usize);
            String::from_utf8_lossy(slice).into_owned()
        }
    }
}

impl Drop for Stmt<'_> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                (self.api.finalize)(self.raw);
            }
        }
    }
}
