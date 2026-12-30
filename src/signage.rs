//! Minimal pure-Rust HTTP Presentation Signage Server on port 8080.
//!
//! Replaces `present/AdminServer.java`, `Repo.java`, `Model.java`, `Pairing.java`, and
//! `io/nayuki/qrcodegen/*` using only `std::net::TcpListener` + bounded threads.

#![allow(dead_code)]

use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SIGNAGE_PORT: u16 = 8080;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub name: String,
    pub kind: String, // "image" | "video"
    pub mime: String,
    pub size: u64,
    pub created_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlideItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String, // "image" | "video" | "html" | "url"
    pub media_id: Option<String>,
    pub title: String,
    pub duration_sec: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub slides: Vec<SlideItem>,
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            id: "default".into(),
            name: "Main Signage Playlist".into(),
            slides: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaybackStatus {
    pub playing: bool,
    pub index: usize,
    pub slide_count: usize,
    pub current_title: String,
    pub last_command: String,
}

impl Default for PlaybackStatus {
    fn default() -> Self {
        Self {
            playing: true,
            index: 0,
            slide_count: 0,
            current_title: "Ready".into(),
            last_command: String::new(),
        }
    }
}

pub struct SignageState {
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    pub device_name: String,
    pub pin: String,
    pub tokens: HashSet<String>,
    pub media: Vec<MediaItem>,
    pub playlist: Playlist,
    pub status: PlaybackStatus,
}

impl SignageState {
    pub fn new(data_dir: PathBuf, static_dir: PathBuf, device_name: String) -> Self {
        let _ = fs::create_dir_all(data_dir.join("media"));
        let pin = generate_pin();
        let mut s = Self {
            data_dir,
            static_dir,
            device_name,
            pin,
            tokens: HashSet::new(),
            media: Vec::new(),
            playlist: Playlist::default(),
            status: PlaybackStatus::default(),
        };
        s.load_from_disk();
        s
    }

    fn load_from_disk(&mut self) {
        if let Ok(raw) = fs::read_to_string(self.data_dir.join("media.json")) {
            if let Ok(m) = serde_json::from_str::<Vec<MediaItem>>(&raw) {
                self.media = m;
            }
        }
        if let Ok(raw) = fs::read_to_string(self.data_dir.join("playlist.json")) {
            if let Ok(p) = serde_json::from_str::<Playlist>(&raw) {
                self.playlist = p;
                self.status.slide_count = self.playlist.slides.len();
            }
        }
    }

    fn save_media(&self) {
        if let Ok(j) = serde_json::to_string_pretty(&self.media) {
            let _ = fs::write(self.data_dir.join("media.json"), j);
        }
    }

    fn save_playlist(&self) {
        if let Ok(j) = serde_json::to_string_pretty(&self.playlist) {
            let _ = fs::write(self.data_dir.join("playlist.json"), j);
        }
    }

    pub fn pair(&mut self, submitted_pin: &str) -> Option<String> {
        if submitted_pin.trim() == self.pin {
            let mut raw = [0u8; 16];
            OsRng.fill_bytes(&mut raw);
            let tok: String = raw.iter().map(|b| format!("{b:02x}")).collect();
            self.tokens.insert(tok.clone());
            Some(tok)
        } else {
            None
        }
    }

    pub fn valid_token(&self, token: Option<&str>) -> bool {
        token.map(|t| self.tokens.contains(t)).unwrap_or(false)
    }

    pub fn rotate_pin(&mut self) -> String {
        self.pin = generate_pin();
        self.pin.clone()
    }
}

fn generate_pin() -> String {
    let n = OsRng.next_u32() % 1_000_000;
    format!("{n:06}")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct SignageServer {
    pub state: Arc<Mutex<SignageState>>,
    running: Arc<AtomicBool>,
}

impl SignageServer {
    pub fn start(data_dir: PathBuf, static_dir: PathBuf, device_name: String, port: u16) -> Result<Self, String> {
        let state = Arc::new(Mutex::new(SignageState::new(data_dir, static_dir, device_name)));
        let running = Arc::new(AtomicBool::new(true));
        let listener = TcpListener::bind(("0.0.0.0", port))
            .map_err(|e| format!("Signage bind 0.0.0.0:{port}: {e}"))?;
        let _ = listener.set_nonblocking(false);

        let st_clone = Arc::clone(&state);
        let run_clone = Arc::clone(&running);
        thread::Builder::new()
            .name("fd-signage-http".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if !run_clone.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(stream) = incoming {
                        let st = Arc::clone(&st_clone);
                        let _ = thread::Builder::new()
                            .name("fd-signage-req".into())
                            .spawn(move || handle_client(stream, st));
                    }
                }
            })
            .map_err(|e| format!("spawn signage thread: {e}"))?;

        Ok(Self { state, running })
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
    }

    pub fn current_pin(&self) -> String {
        self.state.lock().map(|s| s.pin.clone()).unwrap_or_default()
    }
}

fn handle_client(mut stream: TcpStream, state: Arc<Mutex<SignageState>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));

    let mut reader = match stream.try_clone() {
        Ok(s) => BufReader::new(s),
        Err(_) => return,
    };

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).ok().unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0].to_ascii_uppercase();
    let raw_target = parts[1];
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_target.to_string(), String::new()),
    };

    let mut content_len: usize = 0;
    let mut auth_header = String::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).ok().unwrap_or(0) == 0 {
            break;
        }
        let line = h.trim();
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if kl == "content-length" {
                content_len = val.parse().unwrap_or(0).min(16 * 1024 * 1024);
            } else if kl == "authorization" {
                auth_header = val.to_string();
            }
        }
    }

    let mut body = vec![0u8; content_len];
    if content_len > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }

    if method == "OPTIONS" {
        send_response(&mut stream, 200, "text/plain; charset=utf-8", &[]);
        return;
    }

    // Public static assets & pairing routes
    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            serve_static(&mut stream, &state, "index.html", "text/html; charset=utf-8");
            return;
        }
        ("GET", "/app.css") => {
            serve_static(&mut stream, &state, "app.css", "text/css; charset=utf-8");
            return;
        }
        ("GET", "/app.js") => {
            serve_static(&mut stream, &state, "app.js", "application/javascript; charset=utf-8");
            return;
        }
        ("GET", "/icon.svg") => {
            serve_static(&mut stream, &state, "icon.svg", "image/svg+xml");
            return;
        }
        ("GET", "/logo.png") => {
            serve_static(&mut stream, &state, "logo.png", "image/png");
            return;
        }
        ("GET", "/api/info") => {
            let json = {
                let s = state.lock().unwrap();
                serde_json::json!({
                    "name": s.device_name,
                    "port": SIGNAGE_PORT,
                    "pairingRequired": true,
                    "version": env!("CARGO_PKG_VERSION"),
                })
                .to_string()
            };
            send_response(&mut stream, 200, "application/json", json.as_bytes());
            return;
        }
        ("POST", "/api/pair") => {
            let pin = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("pin").and_then(|p| p.as_str()).map(String::from))
                .unwrap_or_default();
            let tok = state.lock().unwrap().pair(&pin);
            match tok {
                Some(t) => {
                    let j = serde_json::json!({ "token": t }).to_string();
                    send_response(&mut stream, 200, "application/json", j.as_bytes());
                }
                None => {
                    let j = serde_json::json!({ "error": "Invalid pairing PIN" }).to_string();
                    send_response(&mut stream, 403, "application/json", j.as_bytes());
                }
            }
            return;
        }
        _ => {}
    }

    if !path.starts_with("/api/") {
        serve_static(&mut stream, &state, "index.html", "text/html; charset=utf-8");
        return;
    }

    // Authenticated API routes
    let query_tok = query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "token")
        .map(|(_, v)| v.to_string());
    let bearer_tok = auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
        .map(|s| s.trim().to_string());
    let tok = bearer_tok.or(query_tok);

    if !state.lock().unwrap().valid_token(tok.as_deref()) {
        let j = serde_json::json!({ "error": "Pair with the TV PIN first" }).to_string();
        send_response(&mut stream, 401, "application/json", j.as_bytes());
        return;
    }

    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method.as_str(), segs.as_slice()) {
        ("GET", ["api", "media"]) => {
            let j = {
                let s = state.lock().unwrap();
                serde_json::json!({ "media": s.media }).to_string()
            };
            send_response(&mut stream, 200, "application/json", j.as_bytes());
        }
        ("POST", ["api", "media"]) => {
            let id = format!("m_{}", now_secs());
            let mut s = state.lock().unwrap();
            let dest = s.data_dir.join("media").join(&id);
            if File::create(&dest).and_then(|mut f| f.write_all(&body)).is_ok() {
                let item = MediaItem {
                    id: id.clone(),
                    name: format!("Upload {id}"),
                    kind: "image".into(),
                    mime: "application/octet-stream".into(),
                    size: body.len() as u64,
                    created_at: now_secs(),
                };
                s.media.push(item.clone());
                s.save_media();
                let j = serde_json::json!({ "item": item }).to_string();
                send_response(&mut stream, 201, "application/json", j.as_bytes());
            } else {
                send_response(&mut stream, 500, "application/json", br#"{"error":"write failed"}"#);
            }
        }
        ("GET", ["api", "media", id, "file"]) => {
            if !is_safe_id(id) {
                send_response(&mut stream, 400, "application/json", br#"{"error":"bad id"}"#);
                return;
            }
            let file_path = state.lock().unwrap().data_dir.join("media").join(id);
            if let Ok(bytes) = fs::read(&file_path) {
                send_response(&mut stream, 200, "application/octet-stream", &bytes);
            } else {
                send_response(&mut stream, 404, "application/json", br#"{"error":"not found"}"#);
            }
        }
        ("DELETE", ["api", "media", id]) => {
            if !is_safe_id(id) {
                send_response(&mut stream, 400, "application/json", br#"{"error":"bad id"}"#);
                return;
            }
            let mut s = state.lock().unwrap();
            let before = s.media.len();
            s.media.retain(|m| m.id != *id);
            let _ = fs::remove_file(s.data_dir.join("media").join(id));
            if s.media.len() < before {
                s.save_media();
                send_response(&mut stream, 200, "application/json", br#"{"deleted":true}"#);
            } else {
                send_response(&mut stream, 404, "application/json", br#"{"error":"not found"}"#);
            }
        }
        ("GET", ["api", "playlist"]) => {
            let j = serde_json::json!({ "playlist": state.lock().unwrap().playlist }).to_string();
            send_response(&mut stream, 200, "application/json", j.as_bytes());
        }
        ("GET", ["api", "playlists"]) => {
            let j = serde_json::json!({ "playlists": [state.lock().unwrap().playlist] }).to_string();
            send_response(&mut stream, 200, "application/json", j.as_bytes());
        }
        ("PUT", ["api", "playlist"]) | ("POST", ["api", "playlists"]) | ("PUT", ["api", "playlists", _]) => {
            let parsed = serde_json::from_slice::<serde_json::Value>(&body).ok();
            let pl_opt = parsed.and_then(|v| {
                v.get("playlist")
                    .cloned()
                    .and_then(|p| serde_json::from_value::<Playlist>(p).ok())
                    .or_else(|| serde_json::from_value::<Playlist>(v).ok())
            });
            match pl_opt {
                Some(pl) => {
                    let mut s = state.lock().unwrap();
                    s.status.slide_count = pl.slides.len();
                    s.playlist = pl.clone();
                    s.save_playlist();
                    let j = serde_json::json!({ "playlist": pl }).to_string();
                    send_response(&mut stream, 200, "application/json", j.as_bytes());
                }
                None => send_response(&mut stream, 400, "application/json", br#"{"error":"invalid playlist"}"#),
            }
        }
        ("GET", ["api", "playback", "status"]) => {
            let j = serde_json::json!({ "playback": state.lock().unwrap().status }).to_string();
            send_response(&mut stream, 200, "application/json", j.as_bytes());
        }
        ("POST", ["api", "playback", "control"]) => {
            let cmd = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("command").and_then(|c| c.as_str()).map(|s| s.to_ascii_lowercase()))
                .unwrap_or_default();
            let mut s = state.lock().unwrap();
            match cmd.as_str() {
                "play" => s.status.playing = true,
                "pause" => s.status.playing = false,
                "next" if s.status.slide_count > 0 => {
                    s.status.index = (s.status.index + 1) % s.status.slide_count;
                }
                "previous" if s.status.slide_count > 0 => {
                    s.status.index = if s.status.index == 0 {
                        s.status.slide_count - 1
                    } else {
                        s.status.index - 1
                    };
                }
                "restart" => {
                    s.status.index = 0;
                    s.status.playing = true;
                }
                "showconnectioninfo" | "connectinfo" | "connection" => {}
                _ => {
                    send_response(&mut stream, 400, "application/json", br#"{"error":"unsupported command"}"#);
                    return;
                }
            }
            s.status.last_command = cmd;
            let j = serde_json::json!({ "playback": s.status }).to_string();
            send_response(&mut stream, 200, "application/json", j.as_bytes());
        }
        _ => send_response(&mut stream, 404, "application/json", br#"{"error":"not found"}"#),
    }
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && !id.contains("..") && !id.contains('/') && !id.contains('\\')
}

fn serve_static(stream: &mut TcpStream, state: &Arc<Mutex<SignageState>>, rel: &str, mime: &str) {
    let base = state.lock().unwrap().static_dir.clone();
    let candidate = base.join(rel);
    if let Ok(bytes) = fs::read(&candidate) {
        send_response(stream, 200, mime, &bytes);
    } else if rel == "index.html" {
        let fallback = b"<!doctype html><html><body style='background:#08090B;color:#fff;font-family:sans-serif;padding:40px'><h1>FERRODECK SIGNAGE SERVER</h1><p>Port 8080 online.</p></body></html>";
        send_response(stream, 200, "text/html; charset=utf-8", fallback);
    } else {
        send_response(stream, 404, "text/plain", b"Not Found");
    }
}

fn send_response(stream: &mut TcpStream, code: u16, mime: &str, body: &[u8]) {
    let reason = match code {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let hdr = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nAccess-Control-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}
