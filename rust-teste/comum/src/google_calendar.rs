//! Google Calendar desktop integration. Read-only, opt-in and entirely per-user.
//! No application credentials or tokens are committed to the repository.
use crate::{pc, wz};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

type GResult<T> = Result<T, String>;
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";
const TASKS_SCOPE: &str = "https://www.googleapis.com/auth/tasks.readonly";
const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;
pub const GOOGLE_CAL_MAX: i32 = -10_000;
pub const GOOGLE_EVENT_MAX: i32 = -1_000_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Calendar {
    pub id: i32,
    pub name: String,
    pub color: i32,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Event {
    pub id: i32,
    pub calendar: i32,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: String,
    pub notes: String,
    pub color: i32,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub synced: u64,
    pub calendars: Vec<Calendar>,
    pub events: Vec<Event>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GoogleTask {
    pub title: String,
    /// Google Tasks due date in YYYY-MM-DD format.
    pub due_date: String,
    pub id: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct TasksSnapshot {
    synced: u64,
    tasks: Vec<GoogleTask>,
}
#[derive(Serialize, Deserialize)]
struct Credentials {
    client_id: String,
    client_secret: String,
    refresh_token: String,
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn directory() -> GResult<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty())
        .ok_or("LOCALAPPDATA is unavailable")?;
    let path = PathBuf::from(path).join("WacOS").join("GoogleCalendar");
    std::fs::create_dir_all(&path).map_err(|_| "Cannot create Google Calendar storage")?;
    Ok(path)
}
fn path(name: &str) -> GResult<PathBuf> { Ok(directory()?.join(name)) }
fn read_file(path: &Path) -> GResult<Vec<u8>> {
    let f = std::fs::File::open(path).map_err(|_| "Cannot read Google Calendar storage")?;
    if f.metadata().map_err(|_| "Cannot inspect Google Calendar storage")?.len() > MAX_FILE as u64 {
        return Err("Google Calendar storage exceeds the size limit".into());
    }
    let mut bytes = Vec::new();
    f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes).map_err(|_| "Cannot read Google Calendar storage")?;
    if bytes.len() > MAX_FILE { return Err("Google Calendar storage exceeds the size limit".into()); }
    Ok(bytes)
}
fn atomic_write(path: &Path, bytes: &[u8]) -> GResult<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let result = (|| -> GResult<()> {
        let mut f = std::fs::File::create(&temp).map_err(|_| "Cannot write Google Calendar storage")?;
        f.write_all(bytes).map_err(|_| "Cannot write Google Calendar storage")?;
        f.sync_all().map_err(|_| "Cannot flush Google Calendar storage")?;
        drop(f);
        let from = wz(&temp.to_string_lossy());
        let to = wz(&path.to_string_lossy());
        unsafe { MoveFileExW(pc(&from), pc(&to), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
            .map_err(|_| "Cannot replace Google Calendar storage")?;
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(temp); }
    result
}
fn protect(bytes: &[u8], encrypt: bool) -> GResult<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > MAX_FILE { return Err("Invalid encrypted storage size".into()); }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB::default();
        let result = if encrypt {
            CryptProtectData(&input, windows::core::w!("WacOS Google Calendar"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if result.is_err() { return Err("Windows could not protect or unlock Google Calendar storage".into()); }
        let bytes = if output.pbData.is_null() || output.cbData as usize > MAX_FILE {
            Err("Invalid encrypted storage size".into())
        } else {
            Ok(std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec())
        };
        if !output.pbData.is_null() { let _ = LocalFree(HLOCAL(output.pbData as *mut _)); }
        bytes
    }
}
fn load<T: serde::de::DeserializeOwned>(name: &str) -> GResult<T> {
    let bytes = protect(&read_file(&path(name)?)?, false)?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid Google Calendar storage".into())
}
fn store<T: Serialize>(name: &str, value: &T) -> GResult<()> {
    let bytes = serde_json::to_vec(value).map_err(|_| "Cannot encode Google Calendar storage")?;
    atomic_write(&path(name)?, &protect(&bytes, true)?)
}

// A named mutex serializes account changes across the Calendar app and the Shell.
struct AccountLock(HANDLE);
impl AccountLock {
    fn acquire() -> GResult<Self> {
        Self::acquire_for("GoogleCalendar")
    }
    fn acquire_for(namespace: &str) -> GResult<Self> {
        let digest = Sha256::digest(directory()?.to_string_lossy().as_bytes());
        let name = wz(&format!("Local\\WacOS.{namespace}.{}", base64url(&digest[..12])));
        unsafe {
            let handle = CreateMutexW(None, false, pc(&name)).map_err(|_| "Cannot lock Google Calendar storage")?;
            let result = WaitForSingleObject(handle, 0);
            if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED { Ok(Self(handle)) }
            else { let _ = CloseHandle(handle); Err("Google Calendar is already synchronizing".into()) }
        }
    }
}
impl Drop for AccountLock {
    fn drop(&mut self) { unsafe { let _ = ReleaseMutex(self.0); let _ = CloseHandle(self.0); } }
}

pub fn connected() -> bool { path("account.dpapi").is_ok_and(|p| p.is_file()) }

/// A per-user OAuth Desktop client takes precedence over the machine-wide installer copy.
pub fn provisioned_client_path() -> Option<PathBuf> {
    let personal = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty())
        .map(PathBuf::from).map(|p| p.join("WacOS").join("GoogleCalendar").join("oauth-client.json"));
    let machine = std::env::var_os("ProgramData").filter(|p| !p.is_empty())
        .map(PathBuf::from).map(|p| p.join("WacOS").join("GoogleCalendar").join("oauth-client.json"));
    personal.into_iter().chain(machine).find(|p| p.is_file())
}

/// Checks only whether either provisioned path is a regular file; never reads it.
pub fn has_provisioned_client() -> bool {
    provisioned_client_path().is_some_and(|p| p.is_file())
}
type SnapshotCache = Option<(SystemTime, u64, std::sync::Arc<Snapshot>)>;
static SNAPSHOT_CACHE: std::sync::Mutex<SnapshotCache> = std::sync::Mutex::new(None);

pub fn snapshot() -> std::sync::Arc<Snapshot> {
    let empty = || std::sync::Arc::new(Snapshot::default());
    let mut cache = SNAPSHOT_CACHE.lock().unwrap();
    if !connected() { *cache = None; return empty(); }
    let Ok(file) = path("events.dpapi") else { return empty(); };
    let Ok(metadata) = std::fs::metadata(&file) else { *cache = None; return empty(); };
    let Ok(modified) = metadata.modified() else { return empty(); };
    if let Some((at, len, data)) = cache.as_ref() {
        if *at == modified && *len == metadata.len() { return data.clone(); }
    }
    let Ok(data) = load::<Snapshot>("events.dpapi") else { return empty(); };
    let data = std::sync::Arc::new(data);
    *cache = Some((modified, metadata.len(), data.clone()));
    data
}
pub fn hidden_calendars() -> HashSet<i32> {
    if !connected() { return HashSet::new(); }
    load("hidden.dpapi").unwrap_or_default()
}
pub fn set_visible(id: i32, visible: bool) -> GResult<()> {
    if id > GOOGLE_CAL_MAX { return Err("Not a Google calendar".into()); }
    // A separate file is written only by explicit UI interactions.
    let _lock = AccountLock::acquire()?;
    if !connected() { return Err("Google account is not connected".into()); }
    let mut hidden = hidden_calendars();
    if visible { hidden.remove(&id); } else { hidden.insert(id); }
    store("hidden.dpapi", &hidden)
}
fn remove(name: &str) -> GResult<()> {
    match std::fs::remove_file(path(name)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Cannot remove Google Calendar storage".into()),
    }
}

fn base64url(bytes: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let x = ((c[0] as u32) << 16) | ((c.get(1).copied().unwrap_or(0) as u32) << 8) | c.get(2).copied().unwrap_or(0) as u32;
        out.push(CHARS[((x >> 18) & 63) as usize] as char);
        out.push(CHARS[((x >> 12) & 63) as usize] as char);
        if c.len() > 1 { out.push(CHARS[((x >> 6) & 63) as usize] as char); }
        if c.len() > 2 { out.push(CHARS[(x & 63) as usize] as char); }
    }
    out
}
fn random_token() -> GResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot generate a secure OAuth nonce")?;
    Ok(base64url(&bytes))
}
fn encode(value: &str) -> String { crate::rede::url_encode(value) }
fn form(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}
fn decode(value: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut it = value.bytes();
    while let Some(c) = it.next() {
        if c == b'%' {
            let h = (it.next()? as char).to_digit(16)?;
            let l = (it.next()? as char).to_digit(16)?;
            out.push((h * 16 + l) as u8);
        } else if c == b'+' { out.push(b' '); }
        else { out.push(c); }
    }
    String::from_utf8(out).ok()
}
fn query_value(query: &str, key: &str) -> Option<String> {
    let mut found = None;
    for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
        if decode(k).as_deref() == Some(key) {
            if found.is_some() { return None; }
            found = decode(v);
        }
    }
    found
}
fn callback(request: &str, state: &str) -> Option<GResult<String>> {
    let mut parts = request.lines().next()?.split_whitespace();
    if parts.next()? != "GET" { return None; }
    let target = parts.next()?;
    let query = target.strip_prefix("/?")?;
    if query_value(query, "state").as_deref() != Some(state) { return None; }
    if query_value(query, "error").is_some() { return Some(Err("Google authorization was declined".into())); }
    let code = query_value(query, "code")?;
    if code.is_empty() || code.len() > 4096 || code.chars().any(|c| c.is_control()) { return None; }
    Some(Ok(code))
}
fn browser(url: &str) -> GResult<()> {
    let u = wz(url);
    unsafe {
        let result = ShellExecuteW(HWND::default(), windows::core::w!("open"), pc(&u), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        if result.0 as isize <= 32 { Err("Cannot open the default browser".into()) } else { Ok(()) }
    }
}
fn reply(stream: &mut TcpStream, valid: bool) {
    let body = if valid { "You may close this tab and return to WacOS Calendar." } else { "Invalid request." };
    let status = if valid { "200 OK" } else { "400 Bad Request" };
    let _ = stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
}
fn authorize_scope(client: &Credentials, scope: &str) -> GResult<(String, String, String)> {
    let verifier = random_token()?;
    let state = random_token()?;
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Cannot open the local OAuth callback")?;
    listener.set_nonblocking(true).map_err(|_| "Cannot configure the local OAuth callback")?;
    let redirect = format!("http://127.0.0.1:{}/", listener.local_addr().map_err(|_| "Cannot inspect the local OAuth callback")?.port());
    let params = form(&[
        ("client_id", &client.client_id), ("redirect_uri", &redirect), ("response_type", "code"),
        ("scope", scope), ("state", &state), ("code_challenge", &challenge),
        ("code_challenge_method", "S256"), ("access_type", "offline"), ("prompt", "consent"),
    ]);
    browser(&format!("https://accounts.google.com/o/oauth2/v2/auth?{params}"))?;
    let deadline = Instant::now() + Duration::from_secs(180);
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, address)) if address.ip().is_loopback() => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                let mut data = Vec::new();
                let mut buf = [0u8; 1024];
                let end = (Instant::now() + Duration::from_secs(3)).min(deadline);
                while Instant::now() < end && data.len() < 8192 {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => { data.extend_from_slice(&buf[..n]); if data.windows(4).any(|x| x == b"\r\n\r\n") { break; } }
                    }
                }
                let result = std::str::from_utf8(&data).ok().and_then(|s| callback(s, &state));
                reply(&mut stream, result.is_some());
                if let Some(result) = result { return Ok((result?, verifier, redirect)); }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(60)),
            Err(_) => return Err("Local OAuth callback failed".into()),
        }
    }
    Err("Google authorization timed out".into())
}
fn authorize(client: &Credentials) -> GResult<(String, String, String)> {
    authorize_scope(client, SCOPE)
}

// Fixed HTTPS hosts, no redirects and bounded responses. Never log response bodies or tokens.
fn http(host: &str, method: &str, resource: &str, headers: &str, body: &[u8]) -> GResult<(u32, Vec<u8>)> {
    unsafe {
        let session = WinHttpOpen(windows::core::w!("WacOS-Calendar/1.0"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() { return Err("Cannot open HTTPS session".into()); }
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 10000, 15000);
        let con = WinHttpConnect(session, pc(&wz(host)), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let req = if con.is_null() { std::ptr::null_mut() } else { WinHttpOpenRequest(con, pc(&wz(method)), pc(&wz(resource)), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE) };
        let result = (|| -> GResult<(u32, Vec<u8>)> {
            if req.is_null() { return Err("Cannot connect to Google".into()); }
            let redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(Some(req), WINHTTP_OPTION_REDIRECT_POLICY, Some(&redirect.to_ne_bytes())).map_err(|_| "Cannot secure Google HTTPS request")?;
            let header: Vec<u16> = headers.encode_utf16().collect();
            WinHttpSendRequest(req, if header.is_empty() { None } else { Some(&header) }, if body.is_empty() { None } else { Some(body.as_ptr() as *const c_void) }, body.len() as u32, body.len() as u32, 0).map_err(|_| "Google network request failed")?;
            WinHttpReceiveResponse(req, std::ptr::null_mut()).map_err(|_| "Google network response failed")?;
            let mut status = 0u32;
            let mut len = 4u32;
            WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut _ as *mut c_void), &mut len, std::ptr::null_mut()).map_err(|_| "Cannot read Google response status")?;
            let mut out = Vec::new();
            loop {
                let mut available = 0u32;
                WinHttpQueryDataAvailable(req, &mut available).map_err(|_| "Google response was interrupted")?;
                if available == 0 { break; }
                if out.len() + available as usize > MAX_BODY { return Err("Google response exceeds the size limit".into()); }
                let mut chunk = vec![0u8; available as usize];
                let mut got = 0u32;
                WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, available, &mut got).map_err(|_| "Google response was interrupted")?;
                if got == 0 { return Err("Google response was interrupted".into()); }
                out.extend_from_slice(&chunk[..got as usize]);
            }
            Ok((status, out))
        })();
        for handle in [req, con, session] { if !handle.is_null() { let _ = WinHttpCloseHandle(handle); } }
        result
    }
}
fn has_google_error_reason(bytes: &[u8], expected: &[&str]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else { return false; };
    let error = &value["error"];
    let legacy = error["errors"].as_array().into_iter().flatten();
    let rpc = error["details"].as_array().into_iter().flatten();
    legacy.chain(rpc).filter_map(|entry| entry["reason"].as_str()).any(|reason| expected.contains(&reason))
}

fn http_error(status: u32, bytes: &[u8]) -> String {
    match status {
        400 | 401 => "Google rejected authorization; reconnect the account".into(),
        403 if has_google_error_reason(bytes, &["SERVICE_DISABLED", "serviceDisabled", "accessNotConfigured"]) =>
            "Google API is disabled for this OAuth client (SERVICE_DISABLED/accessNotConfigured). Enable the Calendar or Tasks API in its Google Cloud project and retry after the change propagates.".into(),
        403 if has_google_error_reason(bytes, &["ACCESS_TOKEN_SCOPE_INSUFFICIENT", "insufficientPermissions"]) =>
            "The Google OAuth token lacks the requested read-only permission (calendar.readonly or tasks.readonly). Reconnect and grant that scope.".into(),
        403 if has_google_error_reason(bytes, &["quotaExceeded", "userRateLimitExceeded", "rateLimitExceeded", "dailyLimitExceeded", "rateLimitExceededUnreg"]) =>
            "Google API quota was exceeded. Retry later or review the API quota.".into(),
        403 => "Google access denied (HTTP 403); the structured error reason is not recognized. Check account consent and API access.".into(),
        429 => "Google request limit reached".into(),
        _ => format!("Google Calendar HTTP error {status}"),
    }
}

fn json_response(status: u32, bytes: &[u8]) -> GResult<Value> {
    if !(200..300).contains(&status) {
        return Err(http_error(status, bytes));
    }
    serde_json::from_slice(bytes).map_err(|_| "Invalid Google JSON response".into())
}
fn token(fields: &[(&str, &str)]) -> GResult<Value> {
    let (status, body) = http("oauth2.googleapis.com", "POST", "/token", "Content-Type: application/x-www-form-urlencoded\r\n", form(fields).as_bytes())?;
    json_response(status, &body)
}
fn access_token(v: &Value) -> GResult<String> {
    let value = v["access_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 4096 && s.bytes().all(|b| b.is_ascii_graphic())).ok_or("Google did not provide a valid access token")?;
    Ok(value.to_string())
}
fn google_get(resource: &str, access: &str) -> GResult<Value> {
    let (status, body) = http("www.googleapis.com", "GET", resource, &format!("Authorization: Bearer {access}\r\nAccept: application/json\r\n"), &[])?;
    json_response(status, &body)
}

fn day_number(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}
fn date_parts(s: &str) -> Option<(i64, i64, i64)> {
    if s.len() < 10 || !s.is_ascii() || s.as_bytes()[4] != b'-' || s.as_bytes()[7] != b'-' { return None; }
    let y = s.get(..4)?.parse::<i64>().ok()?;
    let m = s.get(5..7)?.parse::<i64>().ok()?;
    let d = s.get(8..10)?.parse::<i64>().ok()?;
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) || civil(day_number(y, m, d)) != (y, m, d) { return None; }
    Some((y, m, d))
}
fn parse_datetime(s: &str) -> Option<i64> {
    let (y, m, d) = date_parts(s)?;
    if s.len() < 20 || s.as_bytes()[10] != b'T' || s.as_bytes()[13] != b':' || s.as_bytes()[16] != b':' { return None; }
    let h = s.get(11..13)?.parse::<i64>().ok()?;
    let min = s.get(14..16)?.parse::<i64>().ok()?;
    let sec = s.get(17..19)?.parse::<i64>().ok()?;
    if !(0..24).contains(&h) || !(0..60).contains(&min) || !(0..60).contains(&sec) { return None; }
    let mut suffix = s.get(19..)?;
    if let Some(fraction) = suffix.strip_prefix('.') {
        let n = fraction.bytes().take_while(|b| b.is_ascii_digit()).count();
        if n == 0 { return None; }
        suffix = fraction.get(n..)?;
    }
    let offset = if suffix == "Z" { 0 } else {
        if suffix.len() != 6 || suffix.as_bytes()[3] != b':' { return None; }
        let sign = match suffix.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
        let hh = suffix.get(1..3)?.parse::<i64>().ok()?;
        let mm = suffix.get(4..6)?.parse::<i64>().ok()?;
        if !(0..24).contains(&hh) || !(0..60).contains(&mm) { return None; }
        sign * (hh * 60 + mm)
    };
    Some(day_number(y, m, d) * 1440 + h * 60 + min - offset)
}
fn utc_bound(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}T00:00:00Z")
}
fn event_time(v: &Value) -> Option<(i64, bool)> {
    if let Some(s) = v["date"].as_str() {
        if s.len() != 10 { return None; }
        let (y, m, d) = date_parts(s)?;
        let local = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, ..Default::default() };
        Some((crate::app2d::to_min(&local), true))
    } else {
        Some((parse_datetime(v["dateTime"].as_str()?)?, false))
    }
}
fn stable_id(key: &str, maximum: i32, used: &mut HashSet<i32>) -> i32 {
    let hash = Sha256::digest(key.as_bytes());
    let raw = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let mut id = maximum - (raw % 1_000_000_000) as i32;
    while !used.insert(id) { id -= 1; }
    id
}
fn color(value: &str) -> i32 {
    let Some(hex) = value.strip_prefix('#') else { return 0; };
    let Ok(rgb) = u32::from_str_radix(hex, 16) else { return 0; };
    let palette = [0x0a84ffu32, 0xff453a, 0xff9f0a, 0x30d158, 0xbf5af2, 0xffd60a, 0xac8e68];
    let distance = |p: u32| -> i32 { [0, 8, 16].into_iter().map(|n| (((p >> n) & 255) as i32 - ((rgb >> n) & 255) as i32).pow(2)).sum() };
    palette.iter().enumerate().min_by_key(|(_, p)| distance(**p)).map(|(i, _)| i as i32).unwrap_or(0)
}
fn limited(s: &str, max: usize) -> String { s.chars().filter(|c| *c != '\0').take(max).collect() }

fn pages(resource: &str, access: &str, budget: &mut usize) -> GResult<Vec<Value>> {
    let mut result = Vec::new();
    let mut page = String::new();
    loop {
        if *budget == 0 { return Err("Google Calendar exceeds the sync page limit".into()); }
        *budget -= 1;
        let url = if page.is_empty() { resource.to_string() } else { format!("{resource}&pageToken={}", encode(&page)) };
        let v = google_get(&url, access)?;
        if !v.is_object() || v.get("items").is_some_and(|items| !items.is_array()) { return Err("Invalid Google Calendar page".into()); }
        if let Some(items) = v["items"].as_array() {
            if result.len() + items.len() > 20_000 { return Err("Google Calendar exceeds the sync event limit".into()); }
            result.extend(items.iter().cloned());
        }
        let next = v["nextPageToken"].as_str().unwrap_or("");
        if next.is_empty() { break; }
        if next == page || next.len() > 4096 { return Err("Invalid Google Calendar pagination".into()); }
        page = next.to_string();
    }
    Ok(result)
}
fn download(access: &str) -> GResult<Snapshot> {
    let mut budget = 200;
    let mut remote = pages("/calendar/v3/users/me/calendarList?maxResults=250&showHidden=false", access, &mut budget)?;
    remote.retain(|v| matches!(v["accessRole"].as_str(), Some("owner" | "writer" | "reader")));
    if remote.len() > 50 { return Err("Google Calendar exceeds the supported calendar limit".into()); }
    remote.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut snapshot = Snapshot::default();
    let mut calendar_ids = HashSet::new();
    let mut event_ids = HashSet::new();
    let mut seen = HashSet::new();
    let now_day = unix_seconds() as i64 / 86400;
    let (min, max) = (utc_bound(now_day - 31), utc_bound(now_day + 366));
    for cal in remote {
        let Some(remote_id) = cal["id"].as_str().filter(|s| !s.is_empty()) else { continue; };
        let id = stable_id(remote_id, GOOGLE_CAL_MAX, &mut calendar_ids);
        let name = limited(cal["summaryOverride"].as_str().or_else(|| cal["summary"].as_str()).unwrap_or("Google Calendar"), 120);
        let color = color(cal["backgroundColor"].as_str().unwrap_or(""));
        snapshot.calendars.push(Calendar { id, name, color });
        let resource = format!("/calendar/v3/calendars/{}/events?singleEvents=true&showDeleted=false&maxResults=2500&timeMin={}&timeMax={}", encode(remote_id), encode(&min), encode(&max));
        let mut events = pages(&resource, access, &mut budget)?;
        events.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        for e in events {
            if e["status"].as_str() == Some("cancelled") { continue; }
            let Some(remote_event) = e["id"].as_str() else { continue; };
            let key = format!("{remote_id}\0{remote_event}");
            if !seen.insert(key.clone()) { continue; }
            let (Some((start, all_day)), Some((end, end_all_day))) = (event_time(&e["start"]), event_time(&e["end"])) else { continue; };
            if all_day != end_all_day || end <= start { continue; }
            let mut notes = limited(e["description"].as_str().unwrap_or(""), 2048);
            for link in e["hangoutLink"].as_str().into_iter().chain(e["conferenceData"]["entryPoints"].as_array().into_iter().flatten().filter(|p| p["entryPointType"].as_str() == Some("video")).filter_map(|p| p["uri"].as_str())) {
                if link.starts_with("https://") && link.len() <= 2048 { notes.push('\n'); notes.push_str(link); }
            }
            snapshot.events.push(Event { id: stable_id(&key, GOOGLE_EVENT_MAX, &mut event_ids), calendar: id, start, end, all_day, title: limited(e["summary"].as_str().unwrap_or("Busy"), 240), notes, color });
            if snapshot.events.len() > 20_000 { return Err("Google Calendar exceeds the sync event limit".into()); }
        }
    }
    snapshot.synced = unix_seconds();
    Ok(snapshot)
}

fn task_pages(resource: &str, access: &str, budget: &mut usize, result: &mut Vec<Value>) -> GResult<()> {
    let mut page = String::new();
    loop {
        if *budget == 0 { return Err("Google Tasks exceeds the sync page limit".into()); }
        *budget -= 1;
        let url = if page.is_empty() { resource.to_string() } else { format!("{resource}&pageToken={}", encode(&page)) };
        let value = google_get(&url, access)?;
        if !value.is_object() || value.get("items").is_some_and(|items| !items.is_array()) {
            return Err("Invalid Google Tasks page".into());
        }
        if let Some(items) = value["items"].as_array() {
            if result.len() + items.len() > 10_000 { return Err("Google Tasks exceeds the 10000 item limit".into()); }
            result.extend(items.iter().cloned());
        }
        let next = value["nextPageToken"].as_str().unwrap_or("");
        if next.is_empty() { return Ok(()); }
        if next == page || next.len() > 4096 { return Err("Invalid Google Tasks pagination".into()); }
        page = next.to_string();
    }
}

fn task_from_value(task: &Value) -> Option<GoogleTask> {
    if task["status"].as_str() == Some("completed") { return None; }
    let id = task["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 512)?;
    let due = task["due"].as_str().and_then(|due| due.get(..10)).filter(|date| date_parts(date).is_some())?;
    Some(GoogleTask { title: limited(task["title"].as_str().unwrap_or(""), 240), due_date: due.to_owned(), id: id.to_owned() })
}

fn download_tasks(access: &str) -> GResult<TasksSnapshot> {
    let mut budget = 200usize;
    let mut lists = Vec::new();
    task_pages("/tasks/v1/users/@me/lists?maxResults=100", access, &mut budget, &mut lists)?;
    if lists.len() > 100 { return Err("Google Tasks exceeds the 100 task list limit".into()); }
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    for list in lists {
        let Some(list_id) = list["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 512) else { continue; };
        let mut remote = Vec::new();
        let resource = format!("/tasks/v1/lists/{}/tasks?showCompleted=false&showDeleted=false&showHidden=false&maxResults=100", encode(list_id));
        task_pages(&resource, access, &mut budget, &mut remote)?;
        for task in remote {
            let Some(parsed) = task_from_value(&task) else { continue; };
            if !seen.insert((list_id.to_owned(), parsed.id.clone())) { continue; }
            tasks.push(parsed);
            if tasks.len() > 10_000 { return Err("Google Tasks exceeds the 10000 task limit".into()); }
        }
    }
    tasks.sort_by(|a, b| a.due_date.cmp(&b.due_date).then_with(|| a.title.cmp(&b.title)).then_with(|| a.id.cmp(&b.id)));
    Ok(TasksSnapshot { synced: unix_seconds(), tasks })
}

pub fn connect(client_file: &Path) -> GResult<Snapshot> {
    connect_from_bytes(&read_file(client_file)?)
}

/// Connect using the OAuth Desktop client configured by the installer.
pub fn connect_provisioned() -> GResult<Snapshot> {
    let client_file = provisioned_client_path().ok_or("Google Calendar sign-in is not configured by this installation")?;
    connect_from_bytes(&read_file(&client_file)?)
}

fn connect_from_bytes(bytes: &[u8]) -> GResult<Snapshot> {
    let _lock = AccountLock::acquire()?;
    if connected() { return Err("Disconnect the current Google account before connecting another".into()); }
    let mut client = parse_client(bytes)?;
    let (code, verifier, redirect) = authorize(&client)?;
    let v = token(&[("client_id", &client.client_id), ("client_secret", &client.client_secret), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", &redirect), ("grant_type", "authorization_code")])?;
    let access = access_token(&v)?;
    client.refresh_token = v["refresh_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 4096).ok_or("Google did not provide offline access; reconnect and grant consent")?.into();
    // Never expose an old account's cache under a newly connected account.
    remove("events.dpapi")?;
    remove("hidden.dpapi")?;
    store("account.dpapi", &client)?;
    let snapshot = download(&access)?;
    store("events.dpapi", &snapshot)?;
    Ok(snapshot)
}

fn parse_client(bytes: &[u8]) -> GResult<Credentials> {
    let data: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid Google OAuth client JSON")?;
    let installed = &data["installed"];
    Ok(Credentials {
        client_id: installed["client_id"].as_str().filter(|s| s.ends_with(".apps.googleusercontent.com") && s.len() <= 512).ok_or("Choose a Google OAuth Desktop app client JSON")?.into(),
        client_secret: installed["client_secret"].as_str().filter(|s| !s.is_empty() && s.len() <= 512).ok_or("Google OAuth client secret missing")?.into(),
        refresh_token: String::new(),
    })
}
pub fn refresh() -> GResult<Snapshot> {
    let _lock = AccountLock::acquire()?;
    let mut client: Credentials = load("account.dpapi")?;
    let v = token(&[("client_id", &client.client_id), ("client_secret", &client.client_secret), ("refresh_token", &client.refresh_token), ("grant_type", "refresh_token")])?;
    let access = access_token(&v)?;
    if let Some(rotated) = v["refresh_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 4096) {
        client.refresh_token = rotated.into();
        store("account.dpapi", &client)?;
    }
    let snapshot = download(&access)?;
    // Replace the previous cache only after every calendar has been fetched successfully.
    store("events.dpapi", &snapshot)?;
    Ok(snapshot)
}
pub fn disconnect() -> GResult<()> {
    let _grant_lock = AccountLock::acquire_for("GoogleOAuthGrant")?;
    let _lock = AccountLock::acquire()?;
    let credentials = load::<Credentials>("account.dpapi").ok();
    // Local sign-out must succeed even if the network is down.
    remove("account.dpapi")?;
    remove("events.dpapi")?;
    remove("hidden.dpapi")?;
    // Google may revoke every scope for this user/client when one refresh token is revoked.
    // Keep the shared grant while Tasks is connected; local Calendar data is still removed.
    if let Some(client) = credentials.filter(|_| !tasks_connected()) {
        let result = http("oauth2.googleapis.com", "POST", "/revoke", "Content-Type: application/x-www-form-urlencoded\r\n", form(&[("token", &client.refresh_token)]).as_bytes());
        if !matches!(result, Ok((200, _))) {
            return Err("Disconnected locally. Revoke WacOS access in your Google account if the server could not be reached.".into());
        }
    }
    Ok(())
}

pub fn tasks_connected() -> bool { path("tasks-account.dpapi").is_ok_and(|p| p.is_file()) }

type TasksCache = Option<(SystemTime, u64, std::sync::Arc<TasksSnapshot>)>;
static TASKS_CACHE: std::sync::Mutex<TasksCache> = std::sync::Mutex::new(None);

fn tasks_snapshot() -> Option<std::sync::Arc<TasksSnapshot>> {
    let mut cache = TASKS_CACHE.lock().unwrap();
    if !tasks_connected() { *cache = None; return None; }
    let file = path("tasks.dpapi").ok()?;
    let metadata = std::fs::metadata(&file).ok()?;
    let modified = metadata.modified().ok()?;
    if let Some((at, len, data)) = cache.as_ref() {
        if *at == modified && *len == metadata.len() { return Some(data.clone()); }
    }
    let data = std::sync::Arc::new(load::<TasksSnapshot>("tasks.dpapi").ok()?);
    *cache = Some((modified, metadata.len(), data.clone()));
    Some(data)
}

/// Local-only read for the notch. It never waits on the network or on Calendar synchronization.
pub fn upcoming_tasks() -> Vec<GoogleTask> {
    tasks_snapshot().map(|snapshot| snapshot.tasks.clone()).unwrap_or_default()
}

fn connect_tasks_from_bytes(bytes: &[u8]) -> GResult<Vec<GoogleTask>> {
    let _grant_lock = AccountLock::acquire_for("GoogleOAuthGrant")?;
    let _lock = AccountLock::acquire_for("GoogleTasks")?;
    if tasks_connected() { return Err("Disconnect Google Tasks before connecting another account".into()); }
    let mut client = parse_client(bytes)?;
    let (code, verifier, redirect) = authorize_scope(&client, TASKS_SCOPE)?;
    let value = token(&[("client_id", &client.client_id), ("client_secret", &client.client_secret), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", &redirect), ("grant_type", "authorization_code")])?;
    let access = access_token(&value)?;
    client.refresh_token = value["refresh_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 4096).ok_or("Google did not provide offline access for Google Tasks")?.into();
    // Validate the Tasks scope and download completely before writing either Tasks file.
    let snapshot = download_tasks(&access)?;
    store("tasks.dpapi", &snapshot)?;
    if let Err(error) = store("tasks-account.dpapi", &client) {
        let _ = remove("tasks.dpapi");
        return Err(error);
    }
    *TASKS_CACHE.lock().unwrap() = None;
    let persisted = tasks_snapshot();
    if !persisted.as_ref().is_some_and(|saved| saved.synced > 0 && saved.tasks == snapshot.tasks) {
        let _ = remove("tasks-account.dpapi");
        let _ = remove("tasks.dpapi");
        *TASKS_CACHE.lock().unwrap() = None;
        return Err("Google Tasks cache could not be verified after synchronization".into());
    }
    Ok(persisted.expect("verified above").tasks.clone())
}

/// Ask for Tasks read-only consent using the installation's existing OAuth Desktop client.
/// Calendar credentials and cached events are never read or overwritten here.
pub fn connect_tasks_provisioned() -> GResult<Vec<GoogleTask>> {
    let client_file = provisioned_client_path().ok_or("Google Tasks sign-in is not configured by this installation")?;
    connect_tasks_from_bytes(&read_file(&client_file)?)
}

pub fn refresh_tasks() -> GResult<Vec<GoogleTask>> {
    let _lock = AccountLock::acquire_for("GoogleTasks")?;
    let mut client: Credentials = load("tasks-account.dpapi")?;
    let value = token(&[("client_id", &client.client_id), ("client_secret", &client.client_secret), ("refresh_token", &client.refresh_token), ("grant_type", "refresh_token")])?;
    let access = access_token(&value)?;
    if let Some(rotated) = value["refresh_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 4096) {
        client.refresh_token = rotated.into();
        store("tasks-account.dpapi", &client)?;
    }
    let snapshot = download_tasks(&access)?;
    store("tasks.dpapi", &snapshot)?;
    *TASKS_CACHE.lock().unwrap() = None;
    Ok(snapshot.tasks)
}

/// Local disconnect keeps Calendar authorization intact; revoking a shared Google OAuth grant could remove its scopes.
pub fn disconnect_tasks() -> GResult<()> {
    let _lock = AccountLock::acquire_for("GoogleTasks")?;
    remove("tasks-account.dpapi")?;
    remove("tasks.dpapi")?;
    *TASKS_CACHE.lock().unwrap() = None;
    Ok(())
}

pub fn refresh_tasks_if_due() {
    if !tasks_connected() { return; }
    let due = path("tasks.dpapi").ok().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok()).map_or(true, |age| age >= Duration::from_secs(900));
    if due { let _ = refresh_tasks(); }
}

pub fn start_background() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) { return; }
    std::thread::spawn(|| loop {
        refresh_if_due();
        std::thread::sleep(Duration::from_secs(300));
    });
    static TASKS_STARTED: AtomicBool = AtomicBool::new(false);
    if !TASKS_STARTED.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| loop {
            refresh_tasks_if_due();
            std::thread::sleep(Duration::from_secs(300));
        });
    }
}

pub fn refresh_if_due() {
    if !connected() { return; }
    let due = path("events.dpapi").ok().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok()).map_or(true, |age| age >= Duration::from_secs(900));
    if due { let _ = refresh(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn classifies_403_from_structured_google_reasons_only() {
        let disabled = br#"{"error":{"errors":[{"reason":"accessNotConfigured"}],"message":"secret response text"}}"#;
        let scope = br#"{"error":{"details":[{"reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#;
        let quota = br#"{"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}"#;
        assert!(http_error(403, disabled).contains("API is disabled"));
        assert!(!http_error(403, disabled).contains("secret response text"));
        assert!(http_error(403, scope).contains("lacks the requested read-only permission"));
        assert!(http_error(403, quota).contains("quota was exceeded"));
        assert!(http_error(403, br#"{"error":{"message":"accessNotConfigured"}}"#).contains("reason is not recognized"));
        assert!(http_error(403, br#"{"error":{"errors":[{"reason":"someNewReason"}]}}"#).contains("reason is not recognized"));
    }
    #[test] fn parses_installed_desktop_client_without_tokens() {
        let client = parse_client(br#"{"installed":{"client_id":"example.apps.googleusercontent.com","client_secret":"desktop-secret"}}"#).unwrap();
        assert_eq!(client.client_id, "example.apps.googleusercontent.com");
        assert_eq!(client.refresh_token, "");
    }
    #[test] fn rejects_web_client_config() {
        assert!(parse_client(br#"{"web":{"client_id":"example.apps.googleusercontent.com","client_secret":"x"}}"#).is_err());
    }
    #[test] fn google_tasks_cache_contains_only_incomplete_tasks_with_valid_due_dates() {
        let incomplete = serde_json::json!({"id":"t1", "title":"Submit report", "due":"2026-02-28T00:00:00.000Z", "status":"needsAction"});
        let completed = serde_json::json!({"id":"t2", "title":"Done", "due":"2026-02-28T00:00:00.000Z", "status":"completed"});
        let no_due = serde_json::json!({"id":"t3", "title":"Someday", "status":"needsAction"});
        let invalid_due = serde_json::json!({"id":"t4", "title":"Invalid", "due":"2026-02-30T00:00:00.000Z", "status":"needsAction"});
        assert_eq!(task_from_value(&incomplete), Some(GoogleTask { title: "Submit report".into(), due_date: "2026-02-28".into(), id: "t1".into() }));
        assert_eq!(task_from_value(&completed), None);
        assert_eq!(task_from_value(&no_due), None);
        assert_eq!(task_from_value(&invalid_due), None);
    }
    #[test] fn pkce_rfc7636() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(base64url(&Sha256::digest(verifier.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
    #[test] fn callback_checks_state_and_decodes() {
        assert_eq!(callback("GET /?code=a%2Bb&state=xyz HTTP/1.1\r\n", "xyz").unwrap().unwrap(), "a+b");
        assert!(callback("GET /?code=a&state=other HTTP/1.1", "xyz").is_none());
        assert!(callback("GET /?code=a&state=xyz&state=other HTTP/1.1", "xyz").is_none());
        assert!(callback("GET /other?code=a&state=xyz HTTP/1.1", "xyz").is_none());
    }
    #[test] fn timezone_and_dates() {
        assert_eq!(parse_datetime("2026-12-09T15:00:00+01:00"), parse_datetime("2026-12-09T14:00:00Z"));
        assert_eq!(parse_datetime("2026-12-09T14:00:00.123Z"), parse_datetime("2026-12-09T14:00:00Z"));
        assert_eq!(utc_bound(day_number(2026, 12, 9)), "2026-12-09T00:00:00Z");
        assert!(parse_datetime("2026-02-30T14:00:00Z").is_none());
        assert!(parse_datetime("2026-12-09T14:00:00").is_none());
    }
}
