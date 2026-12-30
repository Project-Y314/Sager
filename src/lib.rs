// Sager — one self-contained Windows executable: tray engine + glass popup.

pub mod achievements;
pub mod audio;
pub mod backup;
pub mod config;
pub mod overlay;
pub mod tray;
pub mod web;

#[cfg(feature = "glass")]
pub mod glass;

use achievements::{AchievementNotification, AchievementWatcher};
use backup::SaveArchiver;
use config::load_config;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tray::{start_notification_listener, SystemTray};
use web::WebServer;

#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(dwProcessId: u32) -> i32;
}
const ATTACH_PARENT_PROCESS: u32 = 0xFFFFFFFF;

/// Runs Sager. `--background` owns the persistent tray engine. A normal
/// launch starts that same executable in the background when needed, then
/// opens the glass popup and exits when the popup closes.
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--console" || a == "--debug") {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    let background = args.iter().any(|a| a == "--background" || a == "--tray");
    let first_run = !config::get_config_file_path().exists();
    let config = load_config();
    let port = config.web_port;
    let running = web::engine_is_running(port);

    if background {
        if !running {
            if first_run {
                let _ = set_windows_startup(true);
            }
            run_engine(config);
        }
        return;
    }

    if first_run {
        let _ = set_windows_startup(true);
    }
    if !running {
        launch_background_engine();
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline && !web::engine_is_running(port) {
            thread::sleep(Duration::from_millis(60));
        }
    }

    // This process is only the popup. The background copy of the very same
    // sager.exe stays in the tray after the window is closed.
    open_popup(port);
}

fn launch_background_engine() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = std::process::Command::new(exe).arg("--background").spawn();
}

fn run_engine(config: config::SagerConfig) {
    let port = config.web_port;
    let shared_config = Arc::new(Mutex::new(config));
    let (tx, rx) = channel::<AchievementNotification>();

    let watcher = AchievementWatcher::new(tx);
    watcher.start(Arc::clone(&shared_config));
    println!("Achievement watcher running.");

    WebServer::start(Arc::clone(&shared_config));
    println!("Dashboard: http://127.0.0.1:{port}");

    let backup_config = Arc::clone(&shared_config);
    thread::spawn(move || loop {
        let (enabled, interval_mins) = {
            let cfg = backup_config.lock().unwrap();
            (cfg.auto_backup_enabled, cfg.auto_backup_interval_minutes)
        };

        if enabled {
            thread::sleep(Duration::from_secs(interval_mins.max(5) * 60));
            let cfg = backup_config.lock().unwrap().clone();
            let results = SaveArchiver::backup_all_destinations(&cfg);
            let successes = results
                .iter()
                .flat_map(|(_, saves, _)| saves.iter())
                .filter(|r| r.is_ok())
                .count();
            println!(
                "Auto-backup: {} successful game saves across {} destinations",
                successes,
                results.len()
            );
        } else {
            thread::sleep(Duration::from_secs(60));
        }
    });

    println!("Adding tray icon…");
    match SystemTray::new(port) {
        Ok(tray) => {
            let handle = tray.handle();
            start_notification_listener(handle, rx, Arc::clone(&shared_config));
            println!("Tray icon added. Running…");
            tray.run_message_loop();
            println!("Sager closed.");
        }
        Err(e) => {
            eprintln!("Tray unavailable: {e}. Dashboard stays open on http://127.0.0.1:{port}");
            loop {
                thread::sleep(Duration::from_secs(3600));
            }
        }
    }
}

#[cfg(feature = "glass")]
fn open_popup(_port: u16) {
    glass::run_app();
}

#[cfg(not(feature = "glass"))]
fn open_popup(port: u16) {
    let _ = open::that(format!("http://127.0.0.1:{port}"));
}

const STARTUP_LNK: &str = r"Microsoft\Windows\Start Menu\Programs\Startup\Sager.lnk";

/// Create or remove the "Start with Windows" shortcut. Returns (installed, message).
pub fn set_windows_startup(enable: bool) -> Result<(bool, String), String> {
    let appdata = std::env::var("APPDATA").map_err(|_| "APPDATA not available".to_string())?;
    let lnk = std::path::PathBuf::from(&appdata).join(STARTUP_LNK);
    let exe_path = std::env::current_exe().map_err(|_| "cannot locate sager.exe".to_string())?;
    let exe_name = exe_path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("")
        .to_lowercase();
    if exe_name != "sager.exe" {
        return Err(format!(
            "{} is not the Sager executable; start with Windows not configured",
            exe_path.display()
        ));
    }

    let installed = lnk.exists();
    if enable && installed {
        return Ok((true, "Sager already starts with Windows".to_string()));
    }
    if !enable && !installed {
        return Ok((false, "Sager does not start with Windows".to_string()));
    }

    if enable {
        create_shortcut(&exe_path, &lnk)?;
        Ok((
            true,
            "Sager will start silently in the tray when you sign in".to_string(),
        ))
    } else {
        std::fs::remove_file(&lnk)
            .map_err(|e| format!("Could not remove startup shortcut: {}", e))?;
        Ok((
            false,
            "Sager will not start with Windows anymore".to_string(),
        ))
    }
}

fn create_shortcut(target: &std::path::Path, lnk: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = lnk.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not open the Startup folder: {}", e))?;
    }
    let cur_dir = target.parent().unwrap_or_else(|| std::path::Path::new("."));
    let ps_cmd = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = '{}'; $s.WorkingDirectory = '{}'; $s.Arguments = '--background'; $s.Save()",
        lnk.to_string_lossy().replace('\'', "''"),
        target.to_string_lossy().replace('\'', "''"),
        cur_dir.to_string_lossy().replace('\'', "''"),
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
        .output()
        .map_err(|e| format!("Could not create the startup shortcut: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not create the startup shortcut: {}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}
