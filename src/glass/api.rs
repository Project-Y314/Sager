//! Bridge to Sager's local engine.
//!
//! The window talks to the same local HTTP API the browser dashboard uses
//! (`127.0.0.1:<web_port>`). When the tray app (`sager.exe`) is already
//! running, the window simply attaches to it, so both share live state. When
//! it is not, the window starts the same engine in-process: web server,
//! achievement watcher and the automatic backup loop.

use crate::achievements::{AchievementNotification, AchievementWatcher};
use crate::backup::SaveArchiver;
use crate::config::{load_config, SagerConfig};
use crate::web::WebServer;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Status {
    pub version: String,
    pub backup_dir: String,
    pub games_count: usize,
    pub achievements_count: usize,
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_minutes: u64,
    pub sound_enabled: bool,
    pub notifications_enabled: bool,
    pub backup_dir_accessible: bool,
    pub google_drive_running: bool,
    pub google_drive_installed: bool,
    pub startup_enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Game {
    pub name: String,
    pub source_path: String,
    pub save_category: String,
    pub total_size_bytes: u64,
    pub files_count: usize,
    pub last_modified: Option<i64>,
    pub last_backup: Option<String>,
    pub backups_count: usize,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Manifest {
    pub game_name: String,
    pub original_path: String,
    pub backup_timestamp: i64,
    pub backup_date_str: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub sager_version: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Backup {
    pub file_name: String,
    pub full_path: String,
    pub size_bytes: u64,
    pub manifest: Option<Manifest>,
}

impl Backup {
    /// The moment the backup was made, for sorting and showing.
    pub fn timestamp(&self) -> i64 {
        self.manifest.as_ref().map(|m| m.backup_timestamp).unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Achievement {
    pub id: String,
    pub game_name: String,
    pub app_id: Option<String>,
    pub title: String,
    pub description: String,
    pub unlocked: bool,
    pub unlock_time: Option<i64>,
    pub icon_path: Option<String>,
    pub launcher: Option<String>,
    pub hidden: bool,
}

/// A handle to the local engine. Cheap to copy into worker threads.
#[derive(Clone, Copy, Debug)]
pub struct Api {
    pub port: u16,
}

impl Api {
    pub fn status(&self) -> Result<Status, String> {
        get_json(self.port, "/api/status", Duration::from_secs(120))
    }

    pub fn games(&self) -> Result<Vec<Game>, String> {
        get_json(self.port, "/api/games", Duration::from_secs(120))
    }

    pub fn backups(&self) -> Result<Vec<(String, Vec<Backup>)>, String> {
        get_json(self.port, "/api/backups", Duration::from_secs(120))
    }

    pub fn achievements(&self) -> Result<Vec<Achievement>, String> {
        get_json(self.port, "/api/achievements", Duration::from_secs(60))
    }

    pub fn backup_all(&self) -> Result<String, String> {
        let v = post_json(self.port, "/api/backup", &json!({ "all": true }), Duration::from_secs(1800))?;
        Ok(message_of(&v))
    }

    pub fn backup_game(&self, name: &str, source_path: &str) -> Result<String, String> {
        let body = json!({ "game_name": name, "source_path": source_path });
        let v = post_json(self.port, "/api/backup", &body, Duration::from_secs(1800))?;
        Ok(message_of(&v))
    }

    pub fn restore(&self, zip_path: &str) -> Result<String, String> {
        let v = post_json(self.port, "/api/restore", &json!({ "zip_path": zip_path }), Duration::from_secs(1800))?;
        Ok(message_of(&v))
    }

    pub fn save_config(&self, patch: &Value) -> Result<(), String> {
        post_json(self.port, "/api/config", patch, Duration::from_secs(60)).map(|_| ())
    }

    pub fn set_startup(&self, enabled: bool) -> Result<(bool, String), String> {
        let v = post_json(self.port, "/api/startup", &json!({ "enabled": enabled }), Duration::from_secs(60))?;
        let state = v.get("enabled").and_then(Value::as_bool).unwrap_or(enabled);
        Ok((state, message_of(&v)))
    }

    pub fn open_folder(&self) -> Result<(), String> {
        post_json(self.port, "/api/open-folder", &json!({}), Duration::from_secs(30)).map(|_| ())
    }

    pub fn launch_drive(&self) -> Result<String, String> {
        let v = post_json(self.port, "/api/launch-drive", &json!({}), Duration::from_secs(30))?;
        Ok(message_of(&v))
    }
}

/// Whether a message returned by the engine reports success.
pub fn message_ok(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    !(lower.starts_with("backup failed")
        || lower.starts_with("restore failed")
        || lower.starts_with("failed")
        || lower.contains(" 0 of "))
}

fn message_of(v: &Value) -> String {
    v.get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "Sager didn't send back a message.".to_string())
}

fn get_json<T: serde::de::DeserializeOwned>(port: u16, path: &str, timeout: Duration) -> Result<T, String> {
    let (code, body) = http(port, "GET", path, None, timeout)?;
    decode(code, path, &body)
}

fn post_json(port: u16, path: &str, body: &Value, timeout: Duration) -> Result<Value, String> {
    let text = body.to_string();
    let (code, reply) = http(port, "POST", path, Some(&text), timeout)?;
    decode(code, path, &reply)
}

fn decode<T: serde::de::DeserializeOwned>(code: u16, path: &str, body: &str) -> Result<T, String> {
    if code != 200 {
        return Err(format!("Sager's engine returned HTTP {code} for {path}."));
    }
    serde_json::from_str(body).map_err(|e| {
        format!(
            "Couldn't read Sager's answer for {path} ({e}). sager.exe and sager-glass.exe may be different versions."
        )
    })
}

/// One request over a fresh loopback connection. Returns the status code and
/// the body. `Connection: close` lets us read until the engine hangs up.
fn http(port: u16, method: &str, path: &str, body: Option<&str>, timeout: Duration) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).map_err(|e| {
        format!("Couldn't reach Sager's engine on 127.0.0.1:{port} ({e}). It may still be starting, or another program took the port.")
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let payload = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Couldn't send the request to Sager's engine ({e})."))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| {
        format!(
            "Sager's engine didn't answer {path} in time ({e}). The operation may still be running; check again in a moment."
        )
    })?;
    let text = String::from_utf8_lossy(&raw);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err("Sager's engine sent an answer the window couldn't read. Make sure sager.exe and sager-glass.exe are the same version.".to_string());
    };
    let code = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if code == 0 {
        return Err("Sager's engine sent an answer the window couldn't read. Make sure sager.exe and sager-glass.exe are the same version.".to_string());
    }
    Ok((code, body.to_string()))
}

/// The local engine, either the running tray app or one started in-process.
pub struct Backend {
    api: Api,
    /// True when this process started the engine itself.
    pub embedded: bool,
    /// Keeps the in-process engine alive as long as the window is open.
    _keep: Option<(Receiver<AchievementNotification>, Arc<Mutex<SagerConfig>>)>,
}

impl Backend {
    pub fn start() -> Self {
        let config = load_config();
        let port = config.web_port;
        if probe(port) {
            return Self { api: Api { port }, embedded: false, _keep: None };
        }

        // No tray app is listening: start the same engine here.
        let shared = Arc::new(Mutex::new(config));
        let (tx, rx) = std::sync::mpsc::channel::<AchievementNotification>();
        let watcher = AchievementWatcher::new(tx);
        watcher.start(Arc::clone(&shared));
        WebServer::start(Arc::clone(&shared));

        let backup_config = Arc::clone(&shared);
        thread::spawn(move || loop {
            let (enabled, interval_mins) = {
                let cfg = backup_config.lock().unwrap();
                (cfg.auto_backup_enabled, cfg.auto_backup_interval_minutes)
            };
            if enabled {
                thread::sleep(Duration::from_secs(interval_mins.max(5) * 60));
                let cfg = backup_config.lock().unwrap().clone();
                let _ = SaveArchiver::backup_all(&cfg);
            } else {
                thread::sleep(Duration::from_secs(60));
            }
        });

        // Give the tiny HTTP server a moment to bind before the first call.
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if probe(port) {
                break;
            }
            thread::sleep(Duration::from_millis(40));
        }

        Self { api: Api { port }, embedded: true, _keep: Some((rx, shared)) }
    }

    pub fn api(&self) -> Api {
        self.api
    }
}

/// Anything that answers HTTP on the port means an engine is alive; the probe
/// path is unknown to it, so it costs the engine nothing (a 404 is fine).
fn probe(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(900)));
    let req = format!("GET /api/__sager_glass_probe HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    matches!(stream.read(&mut buf), Ok(n) if n > 0 && &buf[..n.min(5)] == b"HTTP/")
}
