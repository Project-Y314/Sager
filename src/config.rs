use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOVABLE;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomGameConfig {
    pub name: String,
    pub save_path: PathBuf,
    pub achievement_path: Option<PathBuf>,
}

/// A place where Sager can keep save archives and achievement history.
/// The user decides which ones are on and backs up to which one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DestinationKind {
    #[serde(rename = "onedrive")]
    OneDrive,
    #[serde(rename = "googledrive")]
    GoogleDrive,
    #[serde(rename = "usb")]
    Usb,
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "custom")]
    Custom,
}

impl DestinationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DestinationKind::OneDrive => "onedrive",
            DestinationKind::GoogleDrive => "googledrive",
            DestinationKind::Usb => "usb",
            DestinationKind::Local => "local",
            DestinationKind::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DestinationKind::OneDrive => "Microsoft OneDrive",
            DestinationKind::GoogleDrive => "Google Drive",
            DestinationKind::Usb => "USB drive",
            DestinationKind::Local => "This PC",
            DestinationKind::Custom => "Folder",
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupDestination {
    pub id: String,
    pub name: String,
    pub kind: DestinationKind,
    pub path: PathBuf,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub achievements: bool,
}

impl BackupDestination {
    /// Can Sager write to this destination right now?
    pub fn writable(&self) -> bool {
        destination_writable(&self.path)
    }
}

pub fn destination_writable(path: &PathBuf) -> bool {
    path.exists() || fs::create_dir_all(path).is_ok()
}

/// Stable id for a folder the user adds themselves.
pub fn custom_destination_id(path: &PathBuf) -> String {
    let text = path.to_string_lossy().to_lowercase();
    let mut hash: u64 = 1469598103934665603;
    for b in text.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("custom-{hash:016x}")
}

pub fn classify_path(path: &PathBuf) -> DestinationKind {
    if is_path_on_google_drive(path) {
        DestinationKind::GoogleDrive
    } else if is_path_on_one_drive(path) {
        DestinationKind::OneDrive
    } else if is_path_on_usb(path) {
        DestinationKind::Usb
    } else {
        DestinationKind::Custom
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SagerConfig {
    pub backup_directory: PathBuf,
    pub steam_path: Option<PathBuf>,
    pub goldberg_saves_path: Option<PathBuf>,
    pub project_lightning_path: Option<PathBuf>,
    pub custom_games: Vec<CustomGameConfig>,
    pub notifications_enabled: bool,
    pub sound_enabled: bool,
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_minutes: u64,
    pub web_port: u16,
    #[serde(default = "default_google_drive_exe")]
    pub google_drive_exe: Option<PathBuf>,
    /// All save/achievement destinations the user has chosen.
    #[serde(default)]
    pub destinations: Vec<BackupDestination>,
    /// Accent theme used by the glass popup.
    #[serde(default = "default_theme")]
    pub theme: String,
}

fn default_google_drive_exe() -> Option<PathBuf> {
    detect_google_drive_exe()
}

fn default_theme() -> String {
    "graphite".to_string()
}

impl Default for SagerConfig {
    fn default() -> Self {
        Self {
            backup_directory: detect_google_drive_backup_dir(),
            steam_path: detect_steam_path(),
            goldberg_saves_path: detect_goldberg_path(),
            project_lightning_path: detect_project_lightning_path(),
            custom_games: Vec::new(),
            notifications_enabled: true,
            sound_enabled: true,
            auto_backup_enabled: true,
            auto_backup_interval_minutes: 60,
            web_port: 3939,
            google_drive_exe: detect_google_drive_exe(),
            destinations: detect_destinations(),
            theme: default_theme(),
        }
    }
}

pub fn get_config_dir() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        let path = PathBuf::from(appdata).join("Sager");
        let _ = fs::create_dir_all(&path);
        path
    } else {
        PathBuf::from(".")
    }
}

pub fn get_config_file_path() -> PathBuf {
    get_config_dir().join("sager_config.json")
}

pub fn load_config() -> SagerConfig {
    let path = get_config_file_path();
    if path.exists() {
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut config) = serde_json::from_str::<SagerConfig>(&content) {
                // Existing installations had a single backup_directory.
                // Carry it over so their backups stay in the same place.
                if config.destinations.is_empty() {
                    config.destinations = detect_destinations();
                    let dir = config.backup_directory.clone();
                    if !config.destinations.iter().any(|d| d.path == dir) {
                        let kind = classify_path(&dir);
                        config.destinations.insert(
                            0,
                            BackupDestination {
                                id: custom_destination_id(&dir),
                                name: destination_display_name(&dir, kind),
                                kind,
                                path: dir,
                                enabled: true,
                                achievements: true,
                            },
                        );
                    }
                }
                // Do not show an old cloud folder and its newly auto-detected
                // twin as two different physical sources.
                if dedupe_destinations(&mut config) {
                    save_config(&config);
                }
                return config;
            }
        }
    }
    let default = SagerConfig::default();
    save_config(&default);
    default
}

fn same_physical_cloud(a: &BackupDestination, b: &BackupDestination) -> bool {
    if a.kind != b.kind
        || !matches!(
            a.kind,
            DestinationKind::OneDrive | DestinationKind::GoogleDrive | DestinationKind::Usb
        )
    {
        return false;
    }
    match a.kind {
        DestinationKind::OneDrive => {
            // Compare the cloud account folder, not just the system drive, so
            // personal and business OneDrive accounts remain separate.
            match (a.path.parent(), b.path.parent()) {
                (Some(pa), Some(pb)) => pa
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&pb.to_string_lossy()),
                _ => false,
            }
        }
        _ => drive_letter(&a.path) == drive_letter(&b.path),
    }
}

/// Collapses exact duplicates and the legacy/auto-detected pair for the same
/// cloud drive, keeping the configured primary folder. Returns true on change.
fn dedupe_destinations(config: &mut SagerConfig) -> bool {
    let before = config.destinations.len();
    let primary = config
        .destinations
        .iter()
        .find(|d| {
            d.path
                .to_string_lossy()
                .eq_ignore_ascii_case(&config.backup_directory.to_string_lossy())
        })
        .cloned();

    let mut result: Vec<BackupDestination> = Vec::new();
    for dest in config.destinations.drain(..) {
        if result.iter().any(|d| {
            d.id == dest.id
                || d.path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&dest.path.to_string_lossy())
        }) {
            continue;
        }
        if let Some(primary) = &primary {
            if dest.id != primary.id && same_physical_cloud(&dest, primary) {
                continue;
            }
        }
        result.push(dest);
    }
    config.destinations = result;
    config.destinations.len() != before
}

pub fn save_config(config: &SagerConfig) {
    let path = get_config_file_path();
    if let Ok(json) = serde_json::to_string_pretty(config) {
        let _ = fs::write(path, json);
    }
}

/// Detects Microsoft OneDrive, Google Drive, removable USB drives and a
/// local fallback. OneDrive and USB are included alongside Google Drive so
/// the user can pick whatever they want to carry their saves with.
pub fn detect_destinations() -> Vec<BackupDestination> {
    let mut out: Vec<BackupDestination> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut add = |kind: DestinationKind, name: String, path: PathBuf| {
        if seen.insert(path.to_string_lossy().to_lowercase()) {
            out.push(BackupDestination {
                id: match kind {
                    DestinationKind::OneDrive => "onedrive".to_string(),
                    DestinationKind::GoogleDrive => "googledrive".to_string(),
                    DestinationKind::Local => "local".to_string(),
                    DestinationKind::Usb => format!("usb-{}", drive_letter(&path)),
                    DestinationKind::Custom => custom_destination_id(&path),
                },
                name,
                kind,
                path,
                enabled: true,
                achievements: true,
            });
        }
    };

    if let Some(one) = detect_one_drive_backup_dir() {
        add(
            DestinationKind::OneDrive,
            "Microsoft OneDrive".to_string(),
            one,
        );
    }
    if let Some(google) = detect_google_drive_mount() {
        add(
            DestinationKind::GoogleDrive,
            "Google Drive".to_string(),
            google,
        );
    }
    for (letter, path) in detect_usb_backup_dirs() {
        add(DestinationKind::Usb, format!("USB drive ({letter}:)"), path);
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        add(
            DestinationKind::Local,
            "This PC".to_string(),
            PathBuf::from(profile).join("SagerBackups"),
        );
    }

    out
}

fn drive_letter(path: &PathBuf) -> String {
    path.to_string_lossy()
        .chars()
        .next()
        .map(|c| c.to_ascii_lowercase())
        .unwrap_or('?')
        .to_string()
}

pub fn destination_display_name(path: &PathBuf, kind: DestinationKind) -> String {
    match kind {
        DestinationKind::OneDrive => "Microsoft OneDrive".to_string(),
        DestinationKind::GoogleDrive => "Google Drive".to_string(),
        DestinationKind::Usb => format!("USB drive ({}:)", drive_letter(path)),
        DestinationKind::Local => "This PC".to_string(),
        DestinationKind::Custom => path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.to_string_lossy().to_string()),
    }
}

fn detect_one_drive_backup_dir() -> Option<PathBuf> {
    for key in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Ok(val) = env::var(key) {
            let p = PathBuf::from(&val);
            if p.exists() {
                return Some(p.join("SagerBackups"));
            }
        }
    }
    if let Ok(profile) = env::var("USERPROFILE") {
        let home = PathBuf::from(&profile);
        let candidate = home.join("OneDrive");
        if candidate.exists() {
            return Some(candidate.join("SagerBackups"));
        }
        // Business accounts often use "OneDrive - Company".
        if let Ok(entries) = fs::read_dir(&home) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .map_or(false, |n| n.starts_with("OneDrive"))
                {
                    return Some(p.join("SagerBackups"));
                }
            }
        }
    }
    None
}

fn detect_google_drive_mount() -> Option<PathBuf> {
    for letter in ['G', 'H', 'F', 'E', 'D'] {
        let candidate = PathBuf::from(format!("{}:\\My Drive\\SagerBackups", letter));
        if let Some(parent) = candidate.parent() {
            if parent.exists() {
                return Some(candidate);
            }
        }
    }
    if let Ok(userprofile) = env::var("USERPROFILE") {
        let gdrive = PathBuf::from(&userprofile)
            .join("Google Drive")
            .join("SagerBackups");
        if let Some(parent) = gdrive.parent() {
            if parent.exists() {
                return Some(gdrive);
            }
        }
    }
    None
}

fn detect_usb_backup_dirs() -> Vec<(char, PathBuf)> {
    let mut found = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 2..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{}:\\", letter)
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            if GetDriveTypeW(root.as_ptr()) == DRIVE_REMOVABLE {
                found.push((letter, PathBuf::from(format!("{}:\\SagerBackups", letter))));
            }
        }
    }
    found
}

// ───────────────────────────── Google Drive ──────────────────────────────────

/// Check if Google Drive (GoogleDriveFS.exe) is currently running
pub fn is_google_drive_running() -> bool {
    match Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq GoogleDriveFS.exe", "/NH"])
        .output()
    {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            stdout.contains("GoogleDriveFS.exe")
        }
        Err(_) => false,
    }
}

/// Launch Google Drive desktop app
pub fn launch_google_drive(config: &SagerConfig) -> Result<(), String> {
    if let Some(exe) = &config.google_drive_exe {
        if exe.exists() {
            return Command::new(exe)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to launch Google Drive: {}", e));
        }
    }
    if let Some(exe) = detect_google_drive_exe() {
        return Command::new(&exe)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to launch Google Drive: {}", e));
    }
    Err("Google Drive executable not found. Install Google Drive for desktop.".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveStatus {
    pub google_drive_running: bool,
    pub google_drive_installed: bool,
    pub backup_dir: PathBuf,
    pub backup_dir_exists: bool,
    pub backup_dir_is_google_drive: bool,
}

pub fn get_drive_status(config: &SagerConfig) -> DriveStatus {
    DriveStatus {
        google_drive_running: is_google_drive_running(),
        google_drive_installed: detect_google_drive_exe().is_some(),
        backup_dir: config.backup_directory.clone(),
        backup_dir_exists: config.backup_directory.exists(),
        backup_dir_is_google_drive: is_path_on_google_drive(&config.backup_directory),
    }
}

/// Detect the Google Drive sync directory if available, or fall back to user profile
fn detect_google_drive_backup_dir() -> PathBuf {
    detect_google_drive_mount().unwrap_or_else(|| {
        if let Ok(userprofile) = env::var("USERPROFILE") {
            PathBuf::from(userprofile).join("SagerBackups")
        } else {
            PathBuf::from("SagerBackups")
        }
    })
}

fn detect_steam_path() -> Option<PathBuf> {
    if let Ok(prog_files) = env::var("ProgramFiles(x86)") {
        let candidate = PathBuf::from(prog_files).join("Steam");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let c_steam = PathBuf::from(r"C:\Steam");
    if c_steam.exists() {
        return Some(c_steam);
    }
    None
}

fn detect_goldberg_path() -> Option<PathBuf> {
    if let Ok(appdata) = env::var("APPDATA") {
        let candidate = PathBuf::from(appdata).join("Goldberg SteamEmu Saves");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn detect_project_lightning_path() -> Option<PathBuf> {
    if let Ok(local_appdata) = env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_appdata).join("ProjectLightning");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    if let Ok(appdata) = env::var("APPDATA") {
        let candidate = PathBuf::from(appdata).join("Project Lightning");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Detect the Google Drive for Desktop executable
fn detect_google_drive_exe() -> Option<PathBuf> {
    if let Ok(prog_files) = env::var("ProgramFiles") {
        let candidate = PathBuf::from(&prog_files)
            .join("Google")
            .join("Drive")
            .join("GoogleDriveFS.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    if let Ok(prog_files) = env::var("ProgramFiles(x86)") {
        let candidate = PathBuf::from(&prog_files)
            .join("Google")
            .join("Drive")
            .join("GoogleDriveFS.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    if let Ok(local_appdata) = env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(&local_appdata)
            .join("Google")
            .join("Drive")
            .join("GoogleDriveFS.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Check if a path is on a Google Drive mount (e.g. G:\My Drive\...)
fn is_path_on_google_drive(path: &PathBuf) -> bool {
    let path_str = path.to_string_lossy().to_lowercase();
    if path_str.contains("my drive") || path_str.contains("google drive") {
        return true;
    }
    if path_str.len() >= 2 {
        let drive_letter = &path_str[0..1];
        for letter in ['g', 'h', 'f', 'e', 'd'] {
            if drive_letter == letter.to_string() {
                let my_drive = format!("{}:\\my drive", letter);
                if path_str.starts_with(&my_drive) {
                    return true;
                }
            }
        }
    }
    false
}

fn is_path_on_one_drive(path: &PathBuf) -> bool {
    let s = path.to_string_lossy().to_lowercase();
    s.contains("onedrive")
}

fn is_path_on_usb(path: &PathBuf) -> bool {
    let Some(letter) = path.to_string_lossy().chars().next() else {
        return false;
    };
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    let root: Vec<u16> = format!("{}:\\", letter.to_ascii_uppercase())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOVABLE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cloud_and_local_paths() {
        assert_eq!(
            classify_path(&PathBuf::from(r"G:\My Drive\SagerBackups")),
            DestinationKind::GoogleDrive
        );
        assert_eq!(
            classify_path(&PathBuf::from(r"C:\Users\me\OneDrive\SagerBackups")),
            DestinationKind::OneDrive
        );
        assert_eq!(
            classify_path(&PathBuf::from(r"C:\Users\me\SagerBackups")),
            DestinationKind::Custom
        );
    }

    #[test]
    fn custom_destination_id_is_stable_and_case_insensitive() {
        let a = custom_destination_id(&PathBuf::from(r"D:\USB\SagerBackups"));
        let b = custom_destination_id(&PathBuf::from(r"d:\usb\sagerbackups"));
        assert_eq!(a, b);
    }

    #[test]
    fn dedupes_legacy_and_detected_cloud_folder() {
        fn dest(id: &str, path: &str) -> BackupDestination {
            BackupDestination {
                id: id.to_string(),
                name: "Google Drive".to_string(),
                kind: DestinationKind::GoogleDrive,
                path: PathBuf::from(path),
                enabled: true,
                achievements: true,
            }
        }
        let mut cfg = SagerConfig {
            backup_directory: PathBuf::from(r"G:\My Drive\SagerBackup"),
            destinations: vec![
                dest("custom-old", r"G:\My Drive\SagerBackup"),
                dest("googledrive", r"G:\My Drive\SagerBackups"),
            ],
            ..SagerConfig::default()
        };
        assert!(dedupe_destinations(&mut cfg));
        assert_eq!(cfg.destinations.len(), 1);
        assert_eq!(cfg.destinations[0].path, cfg.backup_directory);
    }
}
