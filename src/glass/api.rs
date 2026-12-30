//! Bridge to Sager's local engine.
//!
//! Talks to `127.0.0.1:<web_port>`. When the tray app (`sager.exe`) is already
//! running, the glass popup attaches to it directly. Otherwise it starts the
//! same engine in-process (watcher + mid-game overlay + sound + auto-backup).

use crate::achievements::{AchievementNotification, AchievementWatcher};
use crate::backup::SaveArchiver;
use crate::config::{load_config, SagerConfig};
use crate::web::WebServer;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
pub struct Destination {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub enabled: bool,
    pub achievements: bool,
    pub writable: bool,
    pub backups_count: usize,
    pub achievements_backed_up: bool,
}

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
    pub destinations: Vec<Destination>,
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
    pub fn timestamp(&self) -> i64 {
        self.manifest
            .as_ref()
            .map(|m| m.backup_timestamp)
            .unwrap_or(0)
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
    pub icon_url: Option<String>,
    pub launcher: Option<String>,
    pub hidden: bool,
}

impl Achievement {
    /// Stable cache key for this achievement's photo texture.
    pub fn photo_key(&self) -> String {
        format!(
            "{}:{}",
            self.app_id.as_deref().unwrap_or(&self.game_name),
            self.id
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Api {
    pub port: u16,
}

impl Api {
    pub fn status(&self) -> Result<Status, String> {
        get_json(self.port, "/api/status", Duration::from_secs(60))
    }

    pub fn games(&self) -> Result<Vec<Game>, String> {
        get_json(self.port, "/api/games", Duration::from_secs(60))
    }

    pub fn backups(
        &self,
        destination_id: Option<&str>,
    ) -> Result<Vec<(String, Vec<Backup>)>, String> {
        let path = match destination_id {
            Some(id) if !id.is_empty() => {
                format!("/api/backups?destination_id={}", encode_param(id))
            }
            _ => "/api/backups".to_string(),
        };
        get_json(self.port, &path, Duration::from_secs(60))
    }

    pub fn achievements(&self) -> Result<Vec<Achievement>, String> {
        get_json(self.port, "/api/achievements", Duration::from_secs(60))
    }

    pub fn backup_all(&self) -> Result<String, String> {
        let v = post_json(
            self.port,
            "/api/backup",
            &json!({ "all": true }),
            Duration::from_secs(1800),
        )?;
        Ok(message_of(&v))
    }

    pub fn backup_destination(&self, dest_id: &str) -> Result<String, String> {
        let v = post_json(
            self.port,
            "/api/backup",
            &json!({ "all": true, "destination_id": dest_id }),
            Duration::from_secs(1800),
        )?;
        Ok(message_of(&v))
    }

    pub fn backup_game(
        &self,
        name: &str,
        source_path: &str,
        dest_id: Option<&str>,
    ) -> Result<String, String> {
        let mut body = json!({ "game_name": name, "source_path": source_path });
        if let Some(id) = dest_id {
            body["destination_id"] = Value::String(id.to_string());
        }
        let v = post_json(self.port, "/api/backup", &body, Duration::from_secs(1800))?;
        Ok(message_of(&v))
    }

    pub fn restore(&self, zip_path: &str) -> Result<String, String> {
        let v = post_json(
            self.port,
            "/api/restore",
            &json!({ "zip_path": zip_path }),
            Duration::from_secs(1800),
        )?;
        Ok(message_of(&v))
    }

    pub fn restore_achievements(&self, dest_id: Option<&str>) -> Result<String, String> {
        let body = match dest_id {
            Some(id) => json!({ "destination_id": id }),
            None => json!({}),
        };
        let v = post_json(
            self.port,
            "/api/restore-achievements",
            &body,
            Duration::from_secs(60),
        )?;
        Ok(message_of(&v))
    }

    pub fn destination_action(&self, body: &Value) -> Result<(String, Vec<Destination>), String> {
        let v = post_json(
            self.port,
            "/api/destinations",
            body,
            Duration::from_secs(30),
        )?;
        let msg = message_of(&v);
        let list = v
            .get("destinations")
            .cloned()
            .and_then(|d| serde_json::from_value::<Vec<Destination>>(d).ok())
            .unwrap_or_default();
        Ok((msg, list))
    }

    pub fn save_config(&self, patch: &Value) -> Result<(), String> {
        post_json(self.port, "/api/config", patch, Duration::from_secs(30)).map(|_| ())
    }

    pub fn set_startup(&self, enabled: bool) -> Result<(bool, String), String> {
        let v = post_json(
            self.port,
            "/api/startup",
            &json!({ "enabled": enabled }),
            Duration::from_secs(30),
        )?;
        let state = v.get("enabled").and_then(Value::as_bool).unwrap_or(enabled);
        Ok((state, message_of(&v)))
    }

    pub fn open_folder(&self) -> Result<(), String> {
        post_json(
            self.port,
            "/api/open-folder",
            &json!({}),
            Duration::from_secs(15),
        )
        .map(|_| ())
    }

    pub fn open_destination(&self, id: &str) -> Result<(), String> {
        post_json(
            self.port,
            "/api/open-destination",
            &json!({ "id": id }),
            Duration::from_secs(15),
        )
        .map(|_| ())
    }

    pub fn pick_folder(&self) -> Result<Option<String>, String> {
        let v = post_json(
            self.port,
            "/api/pick-folder",
            &json!({}),
            Duration::from_secs(300),
        )?;
        Ok(v.get("path").and_then(Value::as_str).map(str::to_string))
    }

    pub fn preview_achievement(&self) -> Result<String, String> {
        let v = post_json(
            self.port,
            "/api/preview-achievement",
            &json!({}),
            Duration::from_secs(15),
        )?;
        Ok(message_of(&v))
    }

    pub fn launch_drive(&self) -> Result<String, String> {
        let v = post_json(
            self.port,
            "/api/launch-drive",
            &json!({}),
            Duration::from_secs(20),
        )?;
        Ok(message_of(&v))
    }
}

pub fn message_ok(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    !(lower.starts_with("backup failed")
        || lower.starts_with("restore failed")
        || lower.starts_with("failed")
        || lower.starts_with("no achievement backup")
        || lower.starts_with("sager can't write")
        || lower.contains(" 0 of "))
}

fn encode_param(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn message_of(v: &Value) -> String {
    v.get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| "Done.".to_string())
}

fn get_json<T: serde::de::DeserializeOwned>(
    port: u16,
    path: &str,
    timeout: Duration,
) -> Result<T, String> {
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
        return Err(format!("Engine returned HTTP {code} for {path}."));
    }
    serde_json::from_str(body).map_err(|e| format!("Couldn't parse {path}: {e}"))
}

fn http(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1200))
        .map_err(|e| format!("Couldn't reach Sager on 127.0.0.1:{port} ({e})."))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let payload = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Request failed ({e})."))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("Timed out waiting for {path} ({e})."))?;
    let text = String::from_utf8_lossy(&raw);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err("Unreadable response from Sager engine.".to_string());
    };
    let code = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if code == 0 {
        return Err("Invalid HTTP status from Sager engine.".to_string());
    }
    Ok((code, body.to_string()))
}

pub struct Backend {
    api: Api,
    pub embedded: bool,
    _keep: Option<Arc<Mutex<SagerConfig>>>,
}

impl Backend {
    pub fn start() -> Self {
        Self::start_inner(false)
    }

    /// Starts the real tray application beside the popup when it is available.
    /// Headless captures use [`Backend::start`] so they never leave a tray process behind.
    pub fn start_with_tray() -> Self {
        Self::start_inner(true)
    }

    fn start_inner(prefer_tray: bool) -> Self {
        let config = load_config();
        let port = config.web_port;
        if probe(port) {
            return Self {
                api: Api { port },
                embedded: false,
                _keep: None,
            };
        }

        if prefer_tray && launch_tray_sibling() {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if probe(port) {
                    return Self {
                        api: Api { port },
                        embedded: false,
                        _keep: None,
                    };
                }
                thread::sleep(Duration::from_millis(60));
            }
        }

        // No tray app is running yet: start the engine here so the popup
        // always works standalone, including mid-game popups and multi-source
        // auto backups.
        let shared = Arc::new(Mutex::new(config));
        let (tx, rx) = std::sync::mpsc::channel::<AchievementNotification>();
        let watcher = AchievementWatcher::new(tx);
        watcher.start(Arc::clone(&shared));
        WebServer::start(Arc::clone(&shared));

        let notif_cfg = Arc::clone(&shared);
        thread::spawn(move || {
            while let Ok(notif) = rx.recv() {
                let (notify, sound) = {
                    let c = notif_cfg.lock().unwrap();
                    (c.notifications_enabled, c.sound_enabled)
                };
                if sound {
                    crate::audio::play_steam_achievement_sound();
                }
                if notify {
                    crate::overlay::show_steam_overlay(
                        &notif.game_name,
                        &notif.title,
                        &notif.description,
                        notif.icon_path.as_deref(),
                    );
                }
            }
        });

        let backup_config = Arc::clone(&shared);
        thread::spawn(move || loop {
            let (enabled, interval_mins) = {
                let cfg = backup_config.lock().unwrap();
                (cfg.auto_backup_enabled, cfg.auto_backup_interval_minutes)
            };
            if enabled {
                thread::sleep(Duration::from_secs(interval_mins.max(5) * 60));
                let cfg = backup_config.lock().unwrap().clone();
                let _ = SaveArchiver::backup_all_destinations(&cfg);
            } else {
                thread::sleep(Duration::from_secs(60));
            }
        });

        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if probe(port) {
                break;
            }
            thread::sleep(Duration::from_millis(40));
        }

        Self {
            api: Api { port },
            embedded: true,
            _keep: Some(shared),
        }
    }

    pub fn api(&self) -> Api {
        self.api
    }
}

fn launch_tray_sibling() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(tray) = exe.parent().map(|dir| dir.join("sager.exe")) else {
        return false;
    };
    tray.is_file() && std::process::Command::new(tray).spawn().is_ok()
}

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
