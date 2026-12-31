use crate::achievements::{load_achievements_history, steam_images};
use crate::backup::{SaveArchiver, SaveRestore, SaveScanner};
use crate::config::{self, get_drive_status, save_config, SagerConfig};
use crate::set_windows_startup;
use crate::web::ui::get_dashboard_html;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server, StatusCode};

/// Whether a Sager engine is already serving the local API.
pub fn engine_is_running(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(900)));
    let req = format!(
        "GET /api/__sager_probe HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    matches!(stream.read(&mut buf), Ok(n) if n > 0 && &buf[..n.min(5)] == b"HTTP/")
}

pub struct WebServer;

impl WebServer {
    pub fn start(config_provider: Arc<Mutex<SagerConfig>>) {
        thread::spawn(move || {
            let port = config_provider.lock().unwrap().web_port;

            let bind_addr = format!("127.0.0.1:{}", port);
            let server = match Server::http(&bind_addr) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("Failed to start Sager web server on {}: {}", bind_addr, e);
                    return;
                }
            };

            println!("Sager dashboard running at http://127.0.0.1:{}", port);

            for mut req in server.incoming_requests() {
                let url = req.url().to_string();
                let method = req.method().clone();

                let json_header =
                    Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
                let html_header =
                    Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                        .unwrap();

                if url == "/" && method == Method::Get {
                    let resp = Response::from_string(get_dashboard_html()).with_header(html_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/logo" && method == Method::Get {
                    let svg_header =
                        Header::from_bytes(&b"Content-Type"[..], &b"image/svg+xml"[..]).unwrap();
                    let resp =
                        Response::from_data(include_bytes!("../../assets/sager-icon.svg").to_vec())
                            .with_header(svg_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/status" && method == Method::Get {
                    let cfg = config_provider.lock().unwrap().clone();
                    let games = SaveScanner::scan_all(&cfg);
                    let achievements = load_achievements_history();
                    let drive = get_drive_status(&cfg);
                    // Can we actually write there right now?
                    let backup_dir_accessible = cfg.backup_directory.exists()
                        || std::fs::create_dir_all(&cfg.backup_directory).is_ok();

                    let status = json!({
                        "version": env!("CARGO_PKG_VERSION"),
                        "backup_dir": cfg.backup_directory.to_string_lossy(),
                        "games_count": games.len(),
                        "achievements_count": achievements.len(),
                        "auto_backup_enabled": cfg.auto_backup_enabled,
                        "auto_backup_interval_minutes": cfg.auto_backup_interval_minutes,
                        "sound_enabled": cfg.sound_enabled,
                        "notifications_enabled": cfg.notifications_enabled,
                        "backup_dir_accessible": backup_dir_accessible,
                        "google_drive_running": drive.google_drive_running,
                        "google_drive_installed": drive.google_drive_installed,
                        "startup_enabled": is_startup_installed(),
                        "destinations": destination_views(&cfg),
                        "theme": cfg.theme,
                    });
                    let resp = Response::from_string(status.to_string()).with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/games" && method == Method::Get {
                    let cfg = config_provider.lock().unwrap().clone();
                    let resp = Response::from_string(
                        serde_json::to_string(&list_games_with_backup_info(&cfg))
                            .unwrap_or_default(),
                    )
                    .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url.starts_with("/api/backups") && method == Method::Get {
                    let cfg = config_provider.lock().unwrap().clone();
                    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
                    let dest_id = query_param(query, "destination_id");
                    let target = dest_id
                        .as_deref()
                        .and_then(|id| cfg.destinations.iter().find(|d| d.id == id))
                        .map(|d| d.path.clone())
                        .unwrap_or_else(|| cfg.backup_directory.clone());
                    let backups = SaveRestore::list_all_backups_in(&target);
                    let resp =
                        Response::from_string(serde_json::to_string(&backups).unwrap_or_default())
                            .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/destinations" && method == Method::Get {
                    let cfg = config_provider.lock().unwrap().clone();
                    let views = destination_views(&cfg);
                    let resp =
                        Response::from_string(serde_json::to_string(&views).unwrap_or_default())
                            .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/backup" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let cfg = config_provider.lock().unwrap().clone();
                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();

                    let dest_id = parsed.get("destination_id").and_then(|v| v.as_str());
                    let message = if parsed.get("all").and_then(|v| v.as_bool()).unwrap_or(false) {
                        if let Some(id) = dest_id {
                            match cfg.destinations.iter().find(|d| d.id == id) {
                                Some(dest) => {
                                    let res = SaveArchiver::backup_all_to(&cfg, &dest.path);
                                    let success = res.iter().filter(|r| r.is_ok()).count();
                                    let ach = if dest.achievements {
                                        SaveArchiver::backup_achievements_to(&dest.path).is_ok()
                                    } else {
                                        false
                                    };
                                    format!(
                                        "Backed up {} of {} games{} to {}",
                                        success,
                                        res.len(),
                                        if ach { " and achievements" } else { "" },
                                        dest.name
                                    )
                                }
                                None => "Backup failed: destination not found".to_string(),
                            }
                        } else {
                            let res = SaveArchiver::backup_all_destinations(&cfg);
                            if res.is_empty() {
                                "Backup failed: no saving sources are turned on.".to_string()
                            } else {
                                let games = res
                                    .iter()
                                    .map(|(_, saves, _)| saves.len())
                                    .max()
                                    .unwrap_or(0);
                                let mut full_ok = 0usize;
                                let mut partial = Vec::new();
                                for (name, saves, ach) in &res {
                                    let ok = saves.iter().filter(|r| r.is_ok()).count();
                                    let ach_ok = ach.is_ok();
                                    if ok == saves.len() && ach_ok {
                                        full_ok += 1;
                                    } else {
                                        partial.push(format!("{name} ({ok}/{})", saves.len()));
                                    }
                                }
                                if partial.is_empty() {
                                    format!(
                                        "Backed up {games} games and achievements to {full_ok} {}",
                                        if full_ok == 1 { "source" } else { "sources" }
                                    )
                                } else {
                                    format!(
                                        "Synced {full_ok}/{} sources · issues: {}",
                                        res.len(),
                                        partial.join(", ")
                                    )
                                }
                            }
                        }
                    } else {
                        let name = parsed
                            .get("game_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Game");
                        let path = parsed
                            .get("source_path")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let target = dest_id
                            .and_then(|id| cfg.destinations.iter().find(|d| d.id == id))
                            .map(|d| d.path.clone());
                        let res = match &target {
                            Some(dir) => {
                                SaveArchiver::backup_game_to(name, &PathBuf::from(path), dir)
                            }
                            None => SaveArchiver::backup_game(name, &PathBuf::from(path), &cfg),
                        };
                        match res {
                            Ok(info) => format!("Backed up {} ({})", name, info.file_name),
                            Err(e) => format!("Backup failed for {}: {}", name, e),
                        }
                    };

                    let resp = Response::from_string(json!({ "message": message }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/restore" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let cfg = config_provider.lock().unwrap().clone();
                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let zip_path = parsed
                        .get("zip_path")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");

                    let message =
                        match SaveRestore::restore_backup(&PathBuf::from(zip_path), None, &cfg) {
                            Ok(res) => format!(
                                "Restored {} files for {} to {}",
                                res.restored_files,
                                res.game_name,
                                res.target_path.display()
                            ),
                            Err(e) => format!("Restore failed: {}", e),
                        };

                    let resp = Response::from_string(json!({ "message": message }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/achievements" && method == Method::Get {
                    let list = load_achievements_history();
                    let resp =
                        Response::from_string(serde_json::to_string(&list).unwrap_or_default())
                            .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/config" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);

                    let mut cfg = config_provider.lock().unwrap();
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                        if let Some(dir) = val.get("backup_directory").and_then(|v| v.as_str()) {
                            if !dir.trim().is_empty() {
                                cfg.backup_directory = PathBuf::from(dir.trim());
                            }
                        }
                        if let Some(interval) = val
                            .get("auto_backup_interval_minutes")
                            .and_then(|v| v.as_u64())
                        {
                            cfg.auto_backup_interval_minutes = interval.clamp(5, 1440);
                        }
                        if let Some(auto) = val.get("auto_backup_enabled").and_then(|v| v.as_bool())
                        {
                            cfg.auto_backup_enabled = auto;
                        }
                        if let Some(sound) = val.get("sound_enabled").and_then(|v| v.as_bool()) {
                            cfg.sound_enabled = sound;
                        }
                        if let Some(notif) =
                            val.get("notifications_enabled").and_then(|v| v.as_bool())
                        {
                            cfg.notifications_enabled = notif;
                        }
                        if let Some(theme) = val.get("theme").and_then(|v| v.as_str()) {
                            if matches!(
                                theme,
                                "graphite" | "arctic" | "azure" | "emerald" | "violet" | "crimson"
                            ) {
                                cfg.theme = theme.to_string();
                            }
                        }
                        let _ = save_config(&cfg);
                    }

                    let resp = Response::from_string(json!({ "success": true }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/startup" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let enable = parsed.get("enabled").and_then(|v| v.as_bool());
                    let (enabled, message) = toggle_startup(enable);
                    let resp = Response::from_string(
                        json!({ "enabled": enabled, "message": message }).to_string(),
                    )
                    .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/open-folder" && method == Method::Post {
                    let cfg = config_provider.lock().unwrap().clone();
                    let _ = open::that(&cfg.backup_directory);
                    let resp = Response::from_string(json!({ "success": true }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/launch-drive" && method == Method::Post {
                    let cfg = config_provider.lock().unwrap().clone();
                    let message = match config::launch_google_drive(&cfg) {
                        Ok(()) => "Google Drive is starting up...".to_string(),
                        Err(e) => e,
                    };
                    let resp = Response::from_string(json!({ "message": message }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/destinations" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let action = parsed.get("action").and_then(|v| v.as_str()).unwrap_or("");
                    let mut cfg = config_provider.lock().unwrap();

                    let message = match action {
                        "add" => {
                            let raw = parsed
                                .get("path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .trim();
                            if raw.is_empty() {
                                "Enter a folder path first.".to_string()
                            } else {
                                let path = PathBuf::from(raw);
                                let id = config::custom_destination_id(&path);
                                if cfg.destinations.iter().any(|d| d.id == id) {
                                    "That folder is already in your destinations.".to_string()
                                } else if !config::destination_writable(&path) {
                                    format!("Sager can't write to {raw}. Connect the drive or pick another folder.")
                                } else {
                                    let kind = config::classify_path(&path);
                                    let name = config::destination_display_name(&path, kind);
                                    cfg.destinations.push(config::BackupDestination {
                                        id,
                                        name,
                                        kind,
                                        path,
                                        enabled: true,
                                        achievements: true,
                                    });
                                    let _ = save_config(&cfg);
                                    "Destination added.".to_string()
                                }
                            }
                        }
                        "remove" => {
                            if let Some(id) = parsed.get("id").and_then(|v| v.as_str()) {
                                cfg.destinations.retain(|d| d.id != id);
                                let _ = save_config(&cfg);
                                "Destination removed.".to_string()
                            } else {
                                "No destination chosen.".to_string()
                            }
                        }
                        "toggle" => {
                            if let Some(id) = parsed.get("id").and_then(|v| v.as_str()) {
                                if let Some(dest) = cfg.destinations.iter_mut().find(|d| d.id == id)
                                {
                                    if let Some(en) =
                                        parsed.get("enabled").and_then(|v| v.as_bool())
                                    {
                                        dest.enabled = en;
                                    }
                                    if let Some(ach) =
                                        parsed.get("achievements").and_then(|v| v.as_bool())
                                    {
                                        dest.achievements = ach;
                                    }
                                    if parsed.get("enabled").is_none()
                                        && parsed.get("achievements").is_none()
                                    {
                                        dest.enabled = !dest.enabled;
                                    }
                                    let _ = save_config(&cfg);
                                    "Destination updated.".to_string()
                                } else {
                                    "Destination not found.".to_string()
                                }
                            } else {
                                "No destination chosen.".to_string()
                            }
                        }
                        "primary" => {
                            if let Some(id) = parsed.get("id").and_then(|v| v.as_str()) {
                                if let Some(dest) =
                                    cfg.destinations.iter().find(|d| d.id == id).cloned()
                                {
                                    cfg.backup_directory = dest.path.clone();
                                    let _ = save_config(&cfg);
                                    format!("{} is now the main backup folder.", dest.name)
                                } else {
                                    "Destination not found.".to_string()
                                }
                            } else {
                                "No destination chosen.".to_string()
                            }
                        }
                        "refresh" => {
                            let existing: std::collections::HashSet<String> = cfg
                                .destinations
                                .iter()
                                .map(|d| d.path.to_string_lossy().to_lowercase())
                                .collect();
                            let mut added = 0;
                            for d in config::detect_destinations() {
                                if !existing.contains(&d.path.to_string_lossy().to_lowercase())
                                    && !cfg.destinations.iter().any(|x| x.id == d.id)
                                {
                                    cfg.destinations.push(d);
                                    added += 1;
                                }
                            }
                            if added > 0 {
                                let _ = save_config(&cfg);
                            }
                            format!("{added} new destination(s) found.")
                        }
                        _ => "Unknown destination action.".to_string(),
                    };

                    let views = destination_views(&cfg);
                    let resp = Response::from_string(
                        json!({ "message": message, "destinations": views }).to_string(),
                    )
                    .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/open-destination" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let cfg = config_provider.lock().unwrap().clone();
                    let path = parsed
                        .get("id")
                        .and_then(|v| v.as_str())
                        .and_then(|id| cfg.destinations.iter().find(|d| d.id == id))
                        .map(|d| d.path.clone())
                        .unwrap_or_else(|| cfg.backup_directory.clone());
                    let _ = open::that(&path);
                    let resp = Response::from_string(json!({ "success": true }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/pick-folder" && method == Method::Post {
                    let path = pick_folder_dialog();
                    let resp = Response::from_string(json!({ "path": path }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/restore-achievements" && method == Method::Post {
                    let mut body = String::new();
                    let _ = req.as_reader().read_to_string(&mut body);
                    let parsed: Value = serde_json::from_str(&body).unwrap_or_default();
                    let cfg = config_provider.lock().unwrap().clone();
                    let src_dir = parsed
                        .get("destination_id")
                        .and_then(|v| v.as_str())
                        .and_then(|id| cfg.destinations.iter().find(|d| d.id == id))
                        .map(|d| d.path.clone())
                        .unwrap_or_else(|| cfg.backup_directory.clone());
                    let message = restore_achievements_from(&src_dir);
                    let resp = Response::from_string(json!({ "message": message }).to_string())
                        .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/preview-achievement" && method == Method::Post {
                    let cfg = config_provider.lock().unwrap().clone();
                    let history = load_achievements_history();
                    let (game, title, desc, icon) = if let Some(a) = history.first() {
                        let icon = a
                            .icon_path
                            .as_deref()
                            .filter(|p| std::path::Path::new(p).exists())
                            .map(PathBuf::from)
                            .or_else(|| {
                                a.app_id
                                    .as_deref()
                                    .zip(a.icon_url.as_deref())
                                    .and_then(|(id, url)| steam_images::ensure_icon(id, url))
                            })
                            .or_else(|| {
                                steam_images::resolve_icon(a.app_id.as_deref(), &a.id, true, true)
                            });
                        (
                            a.game_name.clone(),
                            a.title.clone(),
                            if a.description.is_empty() {
                                "Mid-game popup preview".to_string()
                            } else {
                                a.description.clone()
                            },
                            icon.map(|p| p.to_string_lossy().to_string()),
                        )
                    } else {
                        (
                            "Sager".to_string(),
                            "Achievement Unlocked".to_string(),
                            "Popups appear mid-game with Steam photos.".to_string(),
                            None,
                        )
                    };
                    if cfg.sound_enabled {
                        crate::audio::play_steam_achievement_sound();
                    }
                    crate::overlay::show_steam_overlay(&game, &title, &desc, icon.as_deref());
                    let resp = Response::from_string(
                        json!({ "message": "Preview popup shown on screen." }).to_string(),
                    )
                    .with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                if url.starts_with("/api/achievement-icon") && method == Method::Get {
                    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
                    let app_id = query_param(query, "appid").unwrap_or_default();
                    let name = query_param(query, "name").unwrap_or_default();
                    let unlocked = query_param(query, "unlocked")
                        .map(|v| v != "0")
                        .unwrap_or(true);
                    let icon = if app_id.is_empty() || name.is_empty() {
                        None
                    } else {
                        steam_images::resolve_icon(Some(&app_id), &name, unlocked, true)
                    };
                    let resp = match icon.and_then(|p| steam_images::icon_bytes(&p)) {
                        Some((bytes, mime)) => {
                            let header =
                                Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap();
                            let cache = Header::from_bytes(
                                &b"Cache-Control"[..],
                                &b"public, max-age=86400"[..],
                            )
                            .unwrap();
                            Response::from_data(bytes)
                                .with_header(header)
                                .with_header(cache)
                        }
                        None => {
                            Response::from_string("Not Found").with_status_code(StatusCode(404))
                        }
                    };
                    let _ = req.respond(resp);
                    continue;
                }

                if url == "/api/mobile/sync" && method == Method::Get {
                    // Kept for the Android companion app (local home Wi-Fi sync).
                    let cfg = config_provider.lock().unwrap().clone();
                    let achievements = load_achievements_history();
                    let games = SaveScanner::scan_all(&cfg);

                    let resp_body = json!({
                        "sager_version": env!("CARGO_PKG_VERSION"),
                        "pc_name": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Sager-PC".to_string()),
                        "sync_timestamp": chrono::Utc::now().timestamp(),
                        "total_games": games.len(),
                        "unlocked_achievements_count": achievements.len(),
                        "preferred_launcher": "Steam",
                        "unlocked_achievements": achievements,
                    });
                    let resp =
                        Response::from_string(resp_body.to_string()).with_header(json_header);
                    let _ = req.respond(resp);
                    continue;
                }

                let resp = Response::from_string("Not Found").with_status_code(StatusCode(404));
                let _ = req.respond(resp);
            }
        });
    }
}

fn destination_views(cfg: &SagerConfig) -> Vec<Value> {
    cfg.destinations
        .iter()
        .map(|d| {
            let count: usize = SaveRestore::list_all_backups_in(&d.path)
                .iter()
                .map(|(_, list)| list.len())
                .sum();
            let ach_file = d.path.join("achievements").join("sager_achievements.json");
            json!({
                "id": d.id,
                "name": d.name,
                "kind": d.kind.as_str(),
                "path": d.path.to_string_lossy(),
                "enabled": d.enabled,
                "achievements": d.achievements,
                "writable": d.writable(),
                "backups_count": count,
                "achievements_backed_up": ach_file.exists(),
            })
        })
        .collect()
}

#[derive(serde::Serialize)]
struct GameView {
    name: String,
    source_path: String,
    save_category: String,
    total_size_bytes: u64,
    files_count: usize,
    last_modified: Option<i64>,
    last_backup: Option<String>,
    backups_count: usize,
}

fn list_games_with_backup_info(config: &SagerConfig) -> Vec<GameView> {
    SaveScanner::scan_all(config)
        .into_iter()
        .map(|g| {
            let backups = SaveRestore::list_backups_for_game(&g.name, config);
            let last_backup = backups
                .first()
                .and_then(|b| b.manifest.as_ref().map(|m| m.backup_date_str.clone()));
            GameView {
                name: g.name,
                source_path: g.source_path.to_string_lossy().to_string(),
                save_category: g.save_category,
                total_size_bytes: g.total_size_bytes,
                files_count: g.files_count,
                last_modified: g.last_modified,
                last_backup,
                backups_count: backups.len(),
            }
        })
        .collect()
}

fn is_startup_installed() -> bool {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup\Sager.lnk")
            .exists()
    } else {
        false
    }
}

/// Toggle (or force-set) the "Start with Windows" shortcut.
fn toggle_startup(enable: Option<bool>) -> (bool, String) {
    let installed = is_startup_installed();
    let target = match enable {
        Some(v) => v,
        None => !installed,
    };

    match set_windows_startup(target) {
        Ok((state, message)) => (state, message),
        Err(message) => (installed, message),
    }
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key && !v.is_empty() {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn pick_folder_dialog() -> Option<String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$d = New-Object System.Windows.Forms.FolderBrowserDialog
$d.Description = 'Choose a backup folder (OneDrive, USB drive, external drive, or any folder)'
$d.ShowNewFolderButton = $true
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    Write-Output $d.SelectedPath
}
"#;
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

fn restore_achievements_from(source_dir: &std::path::Path) -> String {
    let src_dir = source_dir.join("achievements");
    let src_file = src_dir.join("sager_achievements.json");
    if !src_file.is_file() {
        return format!("No achievement backup found in {}", src_dir.display());
    }
    let dst_file = crate::achievements::get_history_file_path();
    if let Err(e) = std::fs::copy(&src_file, &dst_file) {
        return format!("Restore failed: {e}");
    }
    let src_icons = src_dir.join("icons");
    if src_icons.is_dir() {
        copy_icons_recursive(&src_icons, &steam_images::icons_dir());
    }
    "Restored achievement history and cached Steam photos.".to_string()
}

fn copy_icons_recursive(from: &std::path::Path, to: &std::path::Path) {
    if std::fs::create_dir_all(to).is_err() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(from) else {
        return;
    };
    for entry in entries.flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_icons_recursive(&src, &dst);
        } else if src.is_file() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}
