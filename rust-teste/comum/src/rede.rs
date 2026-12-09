//! GET por HTTPS com o WinHTTP (o mesmo que os apps em C++ usam: Relógio, Clima, Setup).

use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

use crate::{pc, wz};

/// GET https://<host><path>; None se falhar. Limite de `max` bytes.
pub fn get(host: &str, path: &str, agente: &str, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let ag = wz(agente);
        let ses = WinHttpOpen(pc(&ag), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if ses.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(ses, 5000, 5000, 8000, 8000);
        let h = wz(host);
        let con = WinHttpConnect(ses, pc(&h), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let mut body = Vec::new();
        let mut ok = false;
        if !con.is_null() {
            let verb = wz("GET");
            let p = wz(path);
            let req = WinHttpOpenRequest(con, pc(&verb), pc(&p), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            if !req.is_null() {
                if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok() {
                    ok = true;
                    let mut avail = 0u32;
                    while WinHttpQueryDataAvailable(req, &mut avail).is_ok() && avail > 0 && body.len() < max {
                        let mut chunk = vec![0u8; avail as usize];
                        let mut got = 0u32;
                        if WinHttpReadData(req, chunk.as_mut_ptr() as *mut _, avail, &mut got).is_err() || got == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..got as usize]);
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(con);
        }
        let _ = WinHttpCloseHandle(ses);
        ok.then_some(body)
    }
}

/// %XX de tudo que não é letra, número, - ou . (como os apps em C++)
pub fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// "chave":"valor" (a primeira ocorrência; JSON simples, como o JsonField do C++)
pub fn json_field(j: &str, chave: &str) -> String {
    let k = format!("\"{chave}\":\"");
    let Some(p) = j.find(&k) else { return String::new() };
    let p = p + k.len();
    j[p..].find('"').map(|e| j[p..p + e].to_string()).unwrap_or_default()
}

/// "chave":número (a primeira ocorrência a partir de `de`)
pub fn json_num(j: &str, chave: &str, de: usize) -> Option<f64> {
    let k = format!("\"{chave}\":");
    let p = j[de..].find(&k)? + de + k.len();
    let s = &j[p..];
    let fim = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == 'E' || c == '+')).unwrap_or(s.len());
    s[..fim].parse().ok()
}


// Exact title and artist only: different versions of a song can have different lengths.
// Apple Search API: https://performance-partners.apple.com/search-api
fn normalized_music_name(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}
fn matched_music_duration(body: &[u8], title: &str, artist: &str) -> Option<f64> {
    let title = normalized_music_name(title);
    let artist = normalized_music_name(artist);
    if title.is_empty() || artist.is_empty() { return None; }
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let mut values: Vec<u64> = json["results"].as_array()?.iter().filter_map(|row| {
        if row["kind"].as_str()? != "song" || normalized_music_name(row["trackName"].as_str()?) != title
            || normalized_music_name(row["artistName"].as_str()?) != artist { return None; }
        let millis = row["trackTimeMillis"].as_u64()?;
        (1000..=7_200_000).contains(&millis).then_some(millis)
    }).collect();
    values.sort_unstable();
    let first = *values.first()?;
    if *values.last()? - first > 2000 { return None; }
    Some(values[values.len() / 2] as f64 / 1000.0)
}
pub fn music_duration(title: &str, artist: &str) -> Option<f64> {
    if title.is_empty() || artist.is_empty() || title.len() + artist.len() > 800 { return None; }
    let term = url_encode(&format!("{artist} {title}"));
    let body = get("itunes.apple.com", &format!("/search?entity=song&limit=12&term={term}"), "WacOS/1.0", 256 * 1024)?;
    matched_music_duration(&body, title, artist)
}

#[cfg(test)]
mod music_duration_tests {
    use super::*;
    #[test] fn exact_match_and_ambiguity() {
        let song = br#"{"results":[{"kind":"song","trackName":"Song","artistName":"Band","trackTimeMillis":203000},{"kind":"song","trackName":"Song (Live)","artistName":"Band","trackTimeMillis":333000},{"kind":"song","trackName":"Song","artistName":"Other","trackTimeMillis":400000}]}"#;
        assert_eq!(matched_music_duration(song, " song ", "BAND"), Some(203.0));
        assert_eq!(matched_music_duration(song, "Song", ""), None);
        let ambiguous = br#"{"results":[{"kind":"song","trackName":"Song","artistName":"Band","trackTimeMillis":203000},{"kind":"song","trackName":"Song","artistName":"Band","trackTimeMillis":233000}]}"#;
        assert_eq!(matched_music_duration(ambiguous, "Song", "Band"), None);
    }
}
