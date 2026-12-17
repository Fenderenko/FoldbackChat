//! Local HTTP server on 127.0.0.1 (plain std, one thread per connection) and a small WinHTTP client.
//! Routes: the pages (embedded in release, read from web/ in debug; /obs — the chat as an OBS browser source),
//! /dock — the chat as an OBS dock), /events (SSE fan-out of /push, used by the OBS scenes and the /obs page),
//! /api/* (the local API, api.rs), /store (settings and sound files), /proxy (requests the pages can't make
//! themselves: YouTube with a consent cookie, Kick, Donatello), /cmd and /state (host).

use std::{
    ffi::c_void,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Mutex, OnceLock},
    thread,
    time::Duration,
};

use windows::{
    Win32::Foundation::LPARAM,
    Win32::Graphics::Gdi::{DEFAULT_CHARSET, EnumFontFamiliesExW, GetDC, LOGFONTW, ReleaseDC, TEXTMETRICW},
    Win32::Networking::WinHttp::{
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    },
    core::{HSTRING, PCWSTR},
};

pub const PORT: u16 = 8792;
/// A client that stops reading is dropped after this: a broadcast never waits on it with the client list locked.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// SSE subscribers (OBS scenes); a write error drops the client.
static CLIENTS: Mutex<Vec<TcpStream>> = Mutex::new(Vec::new());
/// Host state as JSON for /state, kept current by the UI thread.
pub static STATE: Mutex<String> = Mutex::new(String::new());
/// Commands for the UI thread (posted as a window message by the caller).
static CMD: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();

pub fn start(on_cmd: Box<dyn Fn(String) + Send + Sync>) -> bool {
    let _ = CMD.set(on_cmd);
    let Ok(l) = TcpListener::bind(("127.0.0.1", PORT)) else { return false };
    thread::spawn(move || {
        for s in l.incoming().flatten() {
            thread::spawn(move || {
                let _ = handle(s);
            });
        }
    });
    // Keep-alive comments so dead SSE clients are found and dropped.
    thread::spawn(|| loop {
        thread::sleep(Duration::from_secs(20));
        broadcast_raw(b": ping\n\n");
        crate::api::ping();
    });
    true
}

fn broadcast_raw(b: &[u8]) {
    let mut c = CLIENTS.lock().unwrap();
    c.retain_mut(|s| s.write_all(b).and_then(|_| s.flush()).is_ok());
}

fn page(name: &str) -> Option<(Vec<u8>, &'static str)> {
    let ct = match name.rsplit('.').next()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        _ => return None,
    };
    #[cfg(debug_assertions)]
    {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let p = if name == "icon.png" { root.join("assets").join("icon256.png") } else { root.join("web").join(name) };
        return std::fs::read(p).ok().map(|b| (b, ct));
    }
    #[cfg(not(debug_assertions))]
    {
        let b: &[u8] = match name {
            "overlay.html" => include_bytes!("../web/overlay.html"),
            "dock.html" => include_bytes!("../web/dock.html"),
            "dock.js" => include_bytes!("../web/dock.js"),
            "menu.html" => include_bytes!("../web/menu.html"),
            "menu.js" => include_bytes!("../web/menu.js"),
            "settings.html" => include_bytes!("../web/settings.html"),
            "style.css" => include_bytes!("../web/style.css"),
            "common.js" => include_bytes!("../web/common.js"),
            "i18n.js" => include_bytes!("../web/i18n.js"),
            "overlay.js" => include_bytes!("../web/overlay.js"),
            "settings.js" => include_bytes!("../web/settings.js"),
            "icon.png" => include_bytes!("../assets/icon256.png"),
            _ => return None,
        };
        Some((b.to_vec(), ct))
    }
}

/// Other sites can't read the answers (no CORS header): settings, state and fonts stay with the app's own pages.
fn respond(s: &mut TcpStream, code: &str, ct: &str, body: &[u8]) -> std::io::Result<()> {
    respond_with(s, code, ct, "", body)
}

/// The read-only API (chat that is public anyway) may be read by web widgets of other origins.
fn respond_public(s: &mut TcpStream, code: &str, ct: &str, body: &[u8]) -> std::io::Result<()> {
    respond_with(s, code, ct, "Access-Control-Allow-Origin: *\r\n", body)
}

fn respond_with(s: &mut TcpStream, code: &str, ct: &str, extra: &str, body: &[u8]) -> std::io::Result<()> {
    let h = format!("HTTP/1.1 {code}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\n{extra}Cache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    s.write_all(h.as_bytes())?;
    s.write_all(body)
}

fn handle(mut s: TcpStream) -> std::io::Result<()> {
    // A request has 10 s to arrive (a half-sent one can't hold its thread for ever).
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let mut r = BufReader::new(s.try_clone()?);
    // Lines and their number are bounded: a program can't grow memory with one endless header.
    let mut line = String::new();
    if r.by_ref().take(8192).read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut it = line.split_whitespace();
    let (method, target) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("/").to_string());
    let (mut len, mut origin, mut ws_key, mut host, mut site) = (0usize, String::new(), String::new(), String::new(), String::new());
    for _ in 0..100 {
        let mut h = String::new();
        let n = r.by_ref().take(8192).read_line(&mut h)?;
        if n == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if !h.ends_with('\n') {
            return respond(&mut s, "431 Request Header Fields Too Large", "text/plain", b"");
        }
        let Some((k, v)) = h.split_once(':') else { continue };
        let v = v.trim();
        if k.eq_ignore_ascii_case("origin") {
            origin = v.to_string();
        } else if k.eq_ignore_ascii_case("host") {
            host = v.to_ascii_lowercase();
        } else if k.eq_ignore_ascii_case("sec-fetch-site") {
            site = v.to_ascii_lowercase();
        } else if k.eq_ignore_ascii_case("sec-websocket-key") {
            ws_key = v.to_string();
        } else if k.eq_ignore_ascii_case("content-length") {
            len = v.parse().unwrap_or(usize::MAX);
        }
    }
    // DNS rebinding: a site whose name points at 127.0.0.1 still arrives with its own Host.
    if host != format!("127.0.0.1:{PORT}") && host != format!("localhost:{PORT}") {
        return respond(&mut s, "403 Forbidden", "text/plain", b"");
    }
    // Commands and writes come from the app's own pages or from programs. A page of another site gives itself away
    // by its Origin (POST, WebSocket) or by Sec-Fetch-Site (any request, a GET from an <img> too).
    let own = origin.is_empty() || origin == format!("http://127.0.0.1:{PORT}") || origin == format!("http://localhost:{PORT}");
    let trusted = own && !matches!(site.as_str(), "cross-site" | "same-site");
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    // Bodies: sound files (data URLs, about 2 MB as text) go to /store, everything else is small.
    if len > if path == "/store" { 4 << 20 } else { 256 << 10 } {
        return respond(&mut s, "413 Content Too Large", "text/plain", b"");
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;

    if method == "OPTIONS" {
        return respond(&mut s, "204 No Content", "text/plain", b"");
    }
    match path {
        "/" | "/overlay" | "/obs" => serve(&mut s, "overlay.html"),
        "/settings" => serve(&mut s, "settings.html"),
        "/dock" => serve(&mut s, "dock.html"),
        "/menu" => serve(&mut s, "menu.html"),
        "/api/status" => respond_public(&mut s, "200 OK", "application/json; charset=utf-8", crate::api::status().as_bytes()),
        "/api/events" => crate::api::sse(s),
        "/api/ws" if !ws_key.is_empty() => {
            // Frames wait as long as the client likes; writes keep their timeout.
            s.set_read_timeout(None)?;
            crate::api::websocket(s, &ws_key, trusted)
        }
        "/api/recent" => respond_public(&mut s, "200 OK", "application/json; charset=utf-8", crate::api::recent().as_bytes()),
        "/api/featured" => respond_public(&mut s, "200 OK", "application/json; charset=utf-8", crate::api::featured().as_bytes()),
        // Commands change the stream or the app, so POST only (a GET can come from an <img> of any page) and trusted.
        "/api/push" | "/api/feature" | "/api/unfeature" | "/push" | "/cmd" if method != "POST" || !trusted => respond(&mut s, "403 Forbidden", "text/plain", b""),
        // The proxy speaks for the app's pages only: other sites can't send YouTube requests from this PC.
        "/proxy" if !trusted => respond(&mut s, "403 Forbidden", "text/plain", b""),
        "/api/push" => {
            crate::api::push(query, &body);
            respond(&mut s, "204 No Content", "text/plain", b"")
        }
        "/api/feature" => {
            let ok = crate::api::feature(&param(query, "id").unwrap_or_else(|| "last".into()), &body);
            respond(&mut s, if ok { "204 No Content" } else { "404 Not Found" }, "text/plain", b"")
        }
        "/api/unfeature" => {
            crate::api::unfeature(&param(query, "id").unwrap_or_default());
            respond(&mut s, "204 No Content", "text/plain", b"")
        }
        "/store" => {
            let Some(file) = param(query, "k").and_then(|k| store_file(&k)) else {
                return respond(&mut s, "404 Not Found", "text/plain", b"unknown key");
            };
            if method == "POST" {
                if !trusted {
                    return respond(&mut s, "403 Forbidden", "text/plain", b"");
                }
                // Written aside and renamed: a crash mid-write never leaves half a file.
                let tmp = file.with_extension("tmp");
                let ok = std::fs::write(&tmp, &body).and_then(|_| std::fs::rename(&tmp, &file)).is_ok();
                if ok && file.file_name().is_some_and(|n| n == "settings.json") {
                    broadcast_raw(b"event: settings\ndata: {}\n\n");
                }
                return respond(&mut s, if ok { "204 No Content" } else { "500 Internal Server Error" }, "text/plain", b"");
            }
            let b = std::fs::read(&file).unwrap_or_default();
            respond(&mut s, "200 OK", "text/plain; charset=utf-8", &b)
        }
        "/events" => {
            // CORS stays here: the OBS scenes (D:\\Twitch\\Overlay) read the YouTube relay from their own origin.
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: keep-alive\r\n\r\n: hi\n\n")?;
            s.flush()?;
            CLIENTS.lock().unwrap().push(s);
            Ok(())
        }
        "/push" => {
            // One JSON object per call; SSE data lines must not contain newlines. "?e=test" sends a named event
            // (test messages for the /obs page); the OBS scenes listen to unnamed ones only.
            let text = String::from_utf8_lossy(&body).replace(['\r', '\n'], " ");
            let event = if param(query, "e").as_deref() == Some("test") { "event: test\n" } else { "" };
            broadcast_raw(format!("{event}data: {text}\n\n").as_bytes());
            respond(&mut s, "204 No Content", "text/plain", b"")
        }
        "/state" => {
            let st = STATE.lock().unwrap().clone();
            respond(&mut s, "200 OK", "application/json", st.as_bytes())
        }
        "/cmd" => {
            if let Some(f) = CMD.get() {
                f(query.to_string());
            }
            respond(&mut s, "200 OK", "text/plain", b"ok")
        }
        "/update" => respond(&mut s, "200 OK", "application/json", update_check().as_bytes()),
        "/fonts" => respond(&mut s, "200 OK", "application/json", system_fonts().as_bytes()),
        "/proxy" => {
            let url = param(query, "u").unwrap_or_default();
            match proxy(&method, &url, &body) {
                Ok((code, b)) => respond(&mut s, &format!("{code} OK"), "text/plain; charset=utf-8", &b),
                Err(e) => respond(&mut s, "502 Bad Gateway", "text/plain", e.as_bytes()),
            }
        }
        _ => serve(&mut s, path.trim_start_matches('/')),
    }
}

fn serve(s: &mut TcpStream, name: &str) -> std::io::Result<()> {
    match page(name) {
        Some((b, ct)) => respond(s, "200 OK", ct, &b),
        None => respond(s, "404 Not Found", "text/plain", b"not found"),
    }
}

/// Files behind /store, in the app data folder: the settings, and own sounds (data URLs) per event.
fn store_file(key: &str) -> Option<std::path::PathBuf> {
    let name = match key {
        "settings" => "settings.json".to_string(),
        "snd.msg" | "snd.first" | "snd.mention" | "snd.event" => format!("sound-{}.txt", &key[4..]),
        _ => return None,
    };
    Some(crate::data_dir().join(name))
}

/// A query parameter, percent-decoded.
pub fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

/// Percent-decoding on bytes: a raw multibyte character after "%" (sent by a program, not a browser) is kept as it
/// is instead of slicing the string inside the character.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h << 4 | l);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// YouTube (the page reads live chat through here: no CORS, consent cookie set), the Kick channel lookup and the Donatello widget feed.
fn proxy(method: &str, url: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
    // Kick: only the channel lookup (chatroom id), for when the page can't reach it itself.
    // Donatello: the widget's own feed with the donations, polled by the page for the alerts.
    if let Some(rest) = url.strip_prefix("https://donatello.to/") {
        if rest.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return Err("bad path".into());
        }
        return request("GET", "donatello.to", &format!("/{rest}"), "Accept: application/json\r\n", b"");
    }
    if let Some(slug) = url.strip_prefix("https://kick.com/api/v2/channels/") {
        if slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err("bad channel".into());
        }
        return request("GET", "kick.com", &format!("/api/v2/channels/{slug}"), "Accept: application/json\r\n", b"");
    }
    let rest = url.strip_prefix("https://www.youtube.com/").ok_or("host not allowed")?;
    // A decoded path with spaces or control characters (a forged request line or header) is refused.
    if rest.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err("bad path".into());
    }
    let path = format!("/{rest}");
    let mut headers = String::from("Accept-Language: uk-UA,uk;q=0.9,en;q=0.8\r\nCookie: SOCS=CAI; CONSENT=YES+cb\r\n");
    if method == "POST" {
        headers.push_str("Content-Type: application/json\r\n");
    }
    request(if method == "POST" { "POST" } else { "GET" }, "www.youtube.com", &path, &headers, body)
}

/// Font families installed in Windows, sorted, as a JSON array (vertical "@" faces left out).
fn system_fonts() -> String {
    unsafe extern "system" fn each(lf: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, lp: LPARAM) -> i32 {
        let (v, name) = unsafe { (&mut *(lp.0 as *mut Vec<String>), &(*lf).lfFaceName) };
        let s = String::from_utf16_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())]);
        if !s.is_empty() && !s.starts_with('@') {
            v.push(s);
        }
        1
    }
    let mut v: Vec<String> = Vec::new();
    unsafe {
        let dc = GetDC(None);
        let lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        EnumFontFamiliesExW(dc, &lf, Some(each), LPARAM(&mut v as *mut Vec<String> as isize), 0);
        ReleaseDC(None, dc);
    }
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    format!("[{}]", v.iter().map(|s| format!("\"{}\"", s.replace(['"', '\\'], ""))).collect::<Vec<_>>().join(","))
}

/// The latest GitHub release against this build: {"status": "new" | "latest" | "none" | "error", "latest": "x.y.z"}.
fn update_check() -> String {
    let res = request("GET", "api.github.com", "/repos/Fenderenko/FoldbackChat/releases/latest", "Accept: application/vnd.github+json\r\n", b"");
    let (status, latest) = match res {
        Ok((404, _)) => ("none", String::new()),
        Ok((200, b)) => {
            let body = String::from_utf8_lossy(&b);
            let tag = body.split("\"tag_name\"").nth(1).and_then(|r| r.split('"').nth(1)).unwrap_or("").trim_start_matches('v').to_string();
            let ver = |s: &str| s.split(['.', '-']).take(3).map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
            if tag.is_empty() {
                ("error", tag)
            } else if ver(&tag) > ver(env!("CARGO_PKG_VERSION")) {
                ("new", tag)
            } else {
                ("latest", tag)
            }
        }
        _ => ("error", String::new()),
    };
    format!("{{\"status\":\"{status}\",\"latest\":\"{}\"}}", latest.replace(['"', '\\'], ""))
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// (any thread; blocks) One HTTPS request; status and body (at most 8 MB).
pub fn request(method: &str, host: &str, path: &str, headers: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
    unsafe {
        let agent = HSTRING::from("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36");
        let ses = Handle(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if ses.0.is_null() {
            return Err("WinHttpOpen".into());
        }
        let _ = WinHttpSetTimeouts(ses.0, 5000, 5000, 8000, 10000);
        let con = Handle(WinHttpConnect(ses.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if con.0.is_null() {
            return Err("WinHttpConnect".into());
        }
        let req = Handle(WinHttpOpenRequest(con.0, &HSTRING::from(method), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err("WinHttpOpenRequest".into());
        }
        let h: Vec<u16> = headers.encode_utf16().collect();
        let (ptr, n) = if body.is_empty() { (None, 0) } else { (Some(body.as_ptr() as *const c_void), body.len() as u32) };
        WinHttpSendRequest(req.0, Some(&h), ptr, n, n, 0).and_then(|_| WinHttpReceiveResponse(req.0, std::ptr::null_mut())).map_err(|e| e.to_string())?;
        let (mut code, mut len) = (0u32, 4u32);
        let _ = WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut());
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut got).map_err(|e| e.to_string())?;
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > 8 << 20 {
                return Err("too large".into());
            }
        }
        Ok((code as u16, out))
    }
}
