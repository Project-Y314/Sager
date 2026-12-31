//! The native black-and-white Liquid Glass tray popup inside `sager.exe`.
//!
//! Styled like a compact VPN companion (CyberGhost-inspired): lives in the
//! system tray toolbar, pops up above the taskbar on click, and offers five
//! minimal views: Home, Backups, Trophies, Dual Subtitles (In Progress, not
//! started), and Settings.

mod api;
mod backdrop;
mod fmt;
mod pages;
mod rows;

use api::{Achievement, Api, Backend, Backup, Game, Status};
use backdrop::Backdrop;
use rust_glass::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub id: &'static str,
    pub name: &'static str,
    pub accent: Color,
    pub glow: [f32; 3],
}

pub const THEMES: [ThemePalette; 6] = [
    ThemePalette {
        id: "graphite",
        name: "Graphite",
        accent: Color::gray(0.56),
        glow: [1.0, 1.0, 1.0],
    },
    ThemePalette {
        id: "arctic",
        name: "Arctic",
        accent: Color::hex(0xDCE8F2),
        glow: [0.82, 0.90, 1.0],
    },
    ThemePalette {
        id: "azure",
        name: "Azure",
        accent: Color::hex(0x4DA6FF),
        glow: [0.30, 0.58, 1.0],
    },
    ThemePalette {
        id: "emerald",
        name: "Emerald",
        accent: Color::hex(0x34D399),
        glow: [0.28, 0.90, 0.62],
    },
    ThemePalette {
        id: "violet",
        name: "Violet",
        accent: Color::hex(0xA78BFA),
        glow: [0.62, 0.42, 1.0],
    },
    ThemePalette {
        id: "crimson",
        name: "Crimson",
        accent: Color::hex(0xFB7185),
        glow: [1.0, 0.36, 0.46],
    },
];

pub fn palette(id: &str) -> ThemePalette {
    THEMES
        .iter()
        .copied()
        .find(|t| t.id == id)
        .unwrap_or(THEMES[0])
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackupsMode {
    Sources,
    Saves,
    Games,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Backups,
    Achievements,
    Subtitles,
    Settings,
}

pub const PAGES: [Page; 5] = [
    Page::Home,
    Page::Backups,
    Page::Achievements,
    Page::Subtitles,
    Page::Settings,
];

const TABS: [(Icon, &str); 5] = [
    (Icon::Home, "Home"),
    (Icon::Layers, "Backups"),
    (Icon::Star, "Trophies"),
    (Icon::Window, "Subs"),
    (Icon::Gear, "Settings"),
];

pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

const N_STATUS: usize = 0;
const N_GAMES: usize = 1;
const N_BACKUPS: usize = 2;
const N_ACH: usize = 3;

pub struct DecodedPhoto {
    key: String,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

pub enum Msg {
    Status(u64, Result<Status, String>),
    Games(Result<Vec<Game>, String>),
    Backups(Result<Vec<(String, Vec<Backup>)>, String>),
    Achievements(Result<Vec<Achievement>, String>),
    PhotoLoaded(String, Option<DecodedPhoto>),
    BackupDone(Result<String, String>),
    RestoreDone(Result<String, String>),
    DestinationDone(Result<(String, Vec<api::Destination>), String>),
    FolderPicked(Result<Option<String>, String>),
    PreviewDone(Result<String, String>),
    ConfigDone {
        result: Result<(), String>,
        note: Option<&'static str>,
    },
    StartupDone(Result<(bool, String), String>),
    DriveStarted(Result<String, String>),
    FolderOpened(Result<(), String>),
}

pub enum Busy {
    BackupAll,
    BackupSource,
    BackupGame(String),
    Restore(String),
}

impl Busy {
    pub fn label(&self) -> String {
        match self {
            Busy::BackupAll => "Backing up all games & trophies…".to_string(),
            Busy::BackupSource => "Backing up to selected source…".to_string(),
            Busy::BackupGame(name) => format!("Backing up {name}…"),
            Busy::Restore(name) => format!("Restoring {name}…"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RestoreRequest {
    pub game: String,
    pub zip_path: String,
    pub target: String,
    pub when: String,
    pub size: String,
}

pub struct RestoreDialog {
    pub req: RestoreRequest,
    open: bool,
    fired: bool,
}

pub struct AlertBox {
    title: String,
    message: String,
    open: bool,
}

pub enum Action {
    BackupAll,
    BackupSource(String),
    BackupGame {
        name: String,
        source_path: String,
        destination_id: Option<String>,
    },
    AskRestore(RestoreRequest),
    RestoreAchievements(Option<String>),
    SelectSource(Option<String>),
    ToggleSource {
        id: String,
        enabled: bool,
    },
    ToggleSourceAchievements {
        id: String,
        achievements: bool,
    },
    AddSource(String),
    BrowseNewSource,
    RefreshSources,
    RemoveSource(String),
    OpenSource(String),
    StartDrive,
    PreviewPopup,
    Retry,
    Go(Page),
    SetAutoBackup(bool),
    SetIntervalHours(i32),
    SetNotifications(bool),
    SetSound(bool),
    SetStartup(bool),
    SetTheme(String),
}

pub struct SagerGlass {
    backend: Backend,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pending: usize,

    pub page: Page,
    shown: Option<Page>,
    appear: Spring,
    backdrop: Backdrop,

    pub status: Load<Status>,
    pub games: Load<Vec<Game>>,
    pub backups: Load<Vec<(String, Vec<Backup>)>>,
    pub achievements: Load<Vec<Achievement>>,
    loaded_at: [f64; 4],
    last_bg_error: Option<String>,
    last_tick: f64,
    started: bool,
    epoch: u64,

    pub busy: Option<Busy>,
    pub games_query: String,
    pub selected_source: Option<String>,
    pub new_source_path: String,
    pub expanded: HashSet<String>,
    restore_dialog: Option<RestoreDialog>,
    alert: Option<AlertBox>,

    pub interval_hours: i32,
    pub theme: String,
    applied_theme: String,
    pub close_on_unfocus: bool,
    native_window: Option<isize>,
    outside_armed: bool,
    opened_at: Option<f64>,

    // Fixed-height, no-scroll pagination.
    pub backups_mode: BackupsMode,
    pub source_page: usize,
    pub save_page: usize,
    pub game_page: usize,
    pub achievement_page: usize,

    /// Steam achievement photos uploaded to the GPU.
    photos: HashMap<String, Option<ImageId>>,
    photo_bytes: HashMap<String, DecodedPhoto>,
    photo_inflight: HashSet<String>,
}

impl SagerGlass {
    pub fn new(backend: Backend) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self {
            backend,
            tx,
            rx,
            pending: 0,
            page: Page::Home,
            shown: None,
            appear: Spring::new(0.0),
            backdrop: Backdrop::new(),
            status: Load::Loading,
            games: Load::Loading,
            backups: Load::Loading,
            achievements: Load::Loading,
            loaded_at: [f64::NEG_INFINITY; 4],
            last_bg_error: None,
            last_tick: 0.0,
            started: false,
            epoch: 0,
            busy: None,
            games_query: String::new(),
            selected_source: None,
            new_source_path: String::new(),
            expanded: HashSet::new(),
            restore_dialog: None,
            alert: None,
            interval_hours: 1,
            theme: "graphite".to_string(),
            applied_theme: "graphite".to_string(),
            close_on_unfocus: false,
            native_window: None,
            outside_armed: false,
            opened_at: None,
            backups_mode: BackupsMode::Sources,
            source_page: 0,
            save_page: 0,
            game_page: 0,
            achievement_page: 0,
            photos: HashMap::new(),
            photo_bytes: HashMap::new(),
            photo_inflight: HashSet::new(),
        }
    }

    fn api(&self) -> Api {
        self.backend.api()
    }

    fn apply_theme(&mut self, ctx: &mut Context) {
        if self.applied_theme == self.theme {
            return;
        }
        let selected = palette(&self.theme);
        ctx.theme.accent = selected.accent;
        self.backdrop.set_theme(&self.theme);
        self.applied_theme = self.theme.clone();
        ctx.request_repaint();
    }

    pub fn photo_for(&self, a: &Achievement) -> Option<ImageId> {
        self.photos.get(&a.photo_key()).copied().flatten()
    }

    /// Loads the real Steam achievement photo on a background thread (local
    /// cache first, then Steam CDN) and uploads it to the GPU on arrival.
    pub fn ensure_photo(&mut self, a: &Achievement, ctx: &Context) {
        let key = a.photo_key();
        if self.photos.contains_key(&key) || self.photo_inflight.contains(&key) {
            return;
        }
        // Keep a small worker queue; the next achievements are scheduled as
        // these finish rather than starting hundreds of downloads at once.
        if self.photo_inflight.len() >= 12 {
            return;
        }
        self.photo_inflight.insert(key.clone());

        let icon_path = a.icon_path.clone();
        let icon_url = a.icon_url.clone();
        let app_id = a.app_id.clone();
        let ach_id = a.id.clone();
        let ach_title = a.title.clone();
        let tx = self.tx.clone();
        let waker = ctx.waker();

        std::thread::spawn(move || {
            let local = icon_path
                .as_deref()
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_file())
                .or_else(|| {
                    app_id
                        .as_deref()
                        .zip(icon_url.as_deref())
                        .and_then(|(id, url)| {
                            crate::achievements::steam_images::ensure_icon(id, url)
                        })
                })
                .or_else(|| {
                    crate::achievements::steam_images::resolve_icon(
                        app_id.as_deref(),
                        &ach_id,
                        true,
                        true,
                    )
                })
                .or_else(|| {
                    crate::achievements::steam_images::resolve_icon(
                        app_id.as_deref(),
                        &ach_title,
                        true,
                        false,
                    )
                });

            let decoded = local
                .as_deref()
                .and_then(|p| crate::achievements::steam_images::load_rgba(p, 96))
                .map(|(width, height, rgba)| DecodedPhoto {
                    key: key.clone(),
                    width,
                    height,
                    rgba,
                });

            let _ = tx.send(Msg::PhotoLoaded(key, decoded));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn spawn<F>(&mut self, ctx: &Context, f: F)
    where
        F: FnOnce() -> Msg + Send + 'static,
    {
        let tx = self.tx.clone();
        let waker = ctx.waker();
        self.pending += 1;
        std::thread::spawn(move || {
            let msg = f();
            let _ = tx.send(msg);
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn refresh_status(&mut self, ctx: &Context) {
        let api = self.api();
        let epoch = self.epoch;
        self.loaded_at[N_STATUS] = ctx.time;
        self.spawn(ctx, move || Msg::Status(epoch, api.status()));
    }

    fn refresh_games(&mut self, ctx: &Context) {
        let api = self.api();
        self.loaded_at[N_GAMES] = ctx.time;
        self.spawn(ctx, move || Msg::Games(api.games()));
    }

    fn refresh_backups(&mut self, ctx: &Context) {
        let api = self.api();
        let dest = self.selected_source.clone();
        self.loaded_at[N_BACKUPS] = ctx.time;
        self.spawn(ctx, move || Msg::Backups(api.backups(dest.as_deref())));
    }

    fn refresh_achievements(&mut self, ctx: &Context) {
        let api = self.api();
        self.loaded_at[N_ACH] = ctx.time;
        self.spawn(ctx, move || Msg::Achievements(api.achievements()));
    }

    fn refresh_all(&mut self, ctx: &Context) {
        self.refresh_status(ctx);
        self.refresh_games(ctx);
        self.refresh_backups(ctx);
        self.refresh_achievements(ctx);
    }

    fn refresh_page(&mut self, ctx: &Context, page: Page, force: bool, max_age: f64) {
        let now = ctx.time;
        let stale = |i: usize, loaded: &[f64; 4]| force || now - loaded[i] > max_age;
        match page {
            Page::Home => {
                if stale(N_STATUS, &self.loaded_at) {
                    self.refresh_status(ctx);
                }
                if stale(N_GAMES, &self.loaded_at) {
                    self.refresh_games(ctx);
                }
                if stale(N_ACH, &self.loaded_at) {
                    self.refresh_achievements(ctx);
                }
            }
            Page::Backups => {
                if stale(N_STATUS, &self.loaded_at) {
                    self.refresh_status(ctx);
                }
                if stale(N_GAMES, &self.loaded_at) {
                    self.refresh_games(ctx);
                }
                if stale(N_BACKUPS, &self.loaded_at) {
                    self.refresh_backups(ctx);
                }
            }
            Page::Achievements => {
                if stale(N_ACH, &self.loaded_at) {
                    self.refresh_achievements(ctx);
                }
            }
            Page::Subtitles => {}
            Page::Settings => {
                if stale(N_STATUS, &self.loaded_at) {
                    self.refresh_status(ctx);
                }
            }
        }
    }

    fn navigate(&mut self, page: Page, ctx: &Context) {
        self.page = page;
        self.refresh_page(ctx, page, false, 6.0);
    }

    fn apply_status(&mut self, s: Status) {
        self.interval_hours =
            ((s.auto_backup_interval_minutes as f32 / 60.0).round() as i32).clamp(1, 24);
        if self.selected_source.is_none()
            || !s
                .destinations
                .iter()
                .any(|d| Some(d.id.as_str()) == self.selected_source.as_deref())
        {
            self.selected_source = s.destinations.first().map(|d| d.id.clone());
        }
        if !s.theme.is_empty() {
            self.theme = s.theme.clone();
        }
        self.status = Load::Ready(s);
    }

    fn fail_load<T>(
        load: &mut Load<T>,
        err: String,
        what: &str,
        ctx: &mut Context,
        last: &mut Option<String>,
    ) {
        if load.ready().is_some() {
            if last.as_deref() != Some(err.as_str()) {
                ctx.toast(Some(Icon::Warning), format!("Couldn't refresh {what}."));
                *last = Some(err);
            }
        } else {
            *load = Load::Failed(err);
        }
    }

    fn handle(&mut self, msg: Msg, ctx: &mut Context) {
        if !matches!(msg, Msg::PhotoLoaded(..)) {
            self.pending = self.pending.saturating_sub(1);
        }
        match msg {
            Msg::Status(epoch, res) => {
                if epoch != self.epoch {
                    return;
                }
                match res {
                    Ok(s) => {
                        self.last_bg_error = None;
                        self.apply_status(s);
                    }
                    Err(e) => {
                        Self::fail_load(&mut self.status, e, "status", ctx, &mut self.last_bg_error)
                    }
                }
            }
            Msg::Games(res) => match res {
                Ok(g) => {
                    self.last_bg_error = None;
                    self.games = Load::Ready(g);
                }
                Err(e) => {
                    Self::fail_load(&mut self.games, e, "games", ctx, &mut self.last_bg_error)
                }
            },
            Msg::Backups(res) => match res {
                Ok(groups) => {
                    self.last_bg_error = None;
                    if self.expanded.is_empty() {
                        if let Some(name) = latest_group(&groups) {
                            self.expanded.insert(name);
                        }
                    }
                    self.backups = Load::Ready(groups);
                }
                Err(e) => Self::fail_load(
                    &mut self.backups,
                    e,
                    "backups",
                    ctx,
                    &mut self.last_bg_error,
                ),
            },
            Msg::Achievements(res) => match res {
                Ok(a) => {
                    self.last_bg_error = None;
                    self.achievements = Load::Ready(a);
                }
                Err(e) => Self::fail_load(
                    &mut self.achievements,
                    e,
                    "achievements",
                    ctx,
                    &mut self.last_bg_error,
                ),
            },
            Msg::PhotoLoaded(key, decoded) => {
                self.photo_inflight.remove(&key);
                if let Some(d) = decoded {
                    let id = ctx.add_image(d.width, d.height, d.rgba.clone());
                    self.photos.insert(key.clone(), Some(id));
                    self.photo_bytes.insert(key, d);
                } else {
                    self.photos.insert(key, None);
                }
                ctx.request_repaint();
            }
            Msg::BackupDone(res) => {
                self.busy = None;
                match res {
                    Ok(message) => {
                        let ok = api::message_ok(&message);
                        ctx.toast(Some(if ok { Icon::Check } else { Icon::Warning }), message);
                    }
                    Err(e) => ctx.toast(Some(Icon::Warning), format!("Backup failed. {e}")),
                }
                self.refresh_status(ctx);
                self.refresh_games(ctx);
                self.refresh_backups(ctx);
            }
            Msg::RestoreDone(res) => {
                self.busy = None;
                match res {
                    Ok(message) => {
                        let ok = api::message_ok(&message);
                        self.alert = Some(AlertBox {
                            title: if ok {
                                "Restore complete".into()
                            } else {
                                "Restore failed".into()
                            },
                            message,
                            open: true,
                        });
                    }
                    Err(e) => {
                        self.alert = Some(AlertBox {
                            title: "Restore failed".into(),
                            message: e,
                            open: true,
                        });
                    }
                }
                self.refresh_status(ctx);
                self.refresh_backups(ctx);
                self.refresh_achievements(ctx);
            }
            Msg::DestinationDone(res) => match res {
                Ok((message, list)) => {
                    let ok = api::message_ok(&message);
                    if let Load::Ready(s) = &mut self.status {
                        s.destinations = list;
                    }
                    self.new_source_path.clear();
                    ctx.toast(Some(if ok { Icon::Check } else { Icon::Warning }), message);
                    self.refresh_status(ctx);
                    self.refresh_backups(ctx);
                }
                Err(e) => ctx.toast(Some(Icon::Warning), format!("Source update failed. {e}")),
            },
            Msg::FolderPicked(res) => match res {
                Ok(Some(path)) => {
                    let api = self.api();
                    let body = serde_json::json!({ "action": "add", "path": path });
                    self.spawn(ctx, move || {
                        Msg::DestinationDone(api.destination_action(&body))
                    });
                }
                Ok(None) => {}
                Err(e) => ctx.toast(Some(Icon::Warning), format!("Couldn't open picker. {e}")),
            },
            Msg::PreviewDone(res) => match res {
                Ok(message) => ctx.toast(Some(Icon::Bell), message),
                Err(e) => ctx.toast(Some(Icon::Warning), e),
            },
            Msg::ConfigDone { result, note } => match result {
                Ok(()) => {
                    if let Some(note) = note {
                        ctx.toast(Some(Icon::Check), note);
                    }
                }
                Err(e) => {
                    ctx.toast(Some(Icon::Warning), format!("Setting not saved. {e}"));
                    self.epoch += 1;
                    self.refresh_status(ctx);
                }
            },
            Msg::StartupDone(res) => match res {
                Ok((enabled, message)) => {
                    if let Load::Ready(s) = &mut self.status {
                        s.startup_enabled = enabled;
                    }
                    ctx.toast(
                        Some(if enabled { Icon::Check } else { Icon::Info }),
                        message,
                    );
                }
                Err(e) => {
                    ctx.toast(Some(Icon::Warning), e);
                    self.epoch += 1;
                    self.refresh_status(ctx);
                }
            },
            Msg::DriveStarted(res) => match res {
                Ok(message) => ctx.toast(Some(Icon::Info), message),
                Err(e) => ctx.toast(Some(Icon::Warning), e),
            },
            Msg::FolderOpened(Err(e)) => ctx.toast(Some(Icon::Warning), e),
            Msg::FolderOpened(Ok(())) => {}
        }
    }

    fn apply(&mut self, action: Action, ctx: &mut Context) {
        match action {
            Action::BackupAll => {
                if self.busy.is_some() {
                    return;
                }
                self.busy = Some(Busy::BackupAll);
                let api = self.api();
                self.spawn(ctx, move || Msg::BackupDone(api.backup_all()));
            }
            Action::BackupSource(id) => {
                if self.busy.is_some() {
                    return;
                }
                self.busy = Some(Busy::BackupSource);
                let api = self.api();
                self.spawn(ctx, move || Msg::BackupDone(api.backup_destination(&id)));
            }
            Action::BackupGame {
                name,
                source_path,
                destination_id,
            } => {
                if self.busy.is_some() {
                    return;
                }
                self.busy = Some(Busy::BackupGame(name.clone()));
                let api = self.api();
                self.spawn(ctx, move || {
                    Msg::BackupDone(api.backup_game(&name, &source_path, destination_id.as_deref()))
                });
            }
            Action::AskRestore(req) => {
                self.restore_dialog = Some(RestoreDialog {
                    req,
                    open: true,
                    fired: false,
                });
            }
            Action::RestoreAchievements(dest_id) => {
                if self.busy.is_some() {
                    return;
                }
                self.busy = Some(Busy::Restore("achievements".into()));
                let api = self.api();
                self.spawn(ctx, move || {
                    Msg::RestoreDone(api.restore_achievements(dest_id.as_deref()))
                });
            }
            Action::SelectSource(id) => {
                if self.selected_source != id {
                    self.selected_source = id;
                    self.expanded.clear();
                    self.refresh_backups(ctx);
                }
            }
            Action::ToggleSource { id, enabled } => {
                let api = self.api();
                let body = serde_json::json!({ "action": "toggle", "id": id, "enabled": enabled });
                self.spawn(ctx, move || {
                    Msg::DestinationDone(api.destination_action(&body))
                });
            }
            Action::ToggleSourceAchievements { id, achievements } => {
                let api = self.api();
                let body = serde_json::json!({ "action": "toggle", "id": id, "achievements": achievements });
                self.spawn(ctx, move || {
                    Msg::DestinationDone(api.destination_action(&body))
                });
            }
            Action::AddSource(path) => {
                let path = path.trim().to_string();
                if path.is_empty() {
                    return;
                }
                let api = self.api();
                let body = serde_json::json!({ "action": "add", "path": path });
                self.spawn(ctx, move || {
                    Msg::DestinationDone(api.destination_action(&body))
                });
            }
            Action::BrowseNewSource => {
                let api = self.api();
                self.spawn(ctx, move || Msg::FolderPicked(api.pick_folder()));
            }
            Action::RefreshSources => {
                let api = self.api();
                let body = serde_json::json!({ "action": "refresh" });
                self.spawn(ctx, move || {
                    Msg::DestinationDone(api.destination_action(&body))
                });
            }
            Action::RemoveSource(id) => {
                let api = self.api();
                let body = serde_json::json!({ "action": "remove", "id": id });
                self.spawn(ctx, move || {
                    Msg::DestinationDone(api.destination_action(&body))
                });
            }
            Action::OpenSource(id) => {
                let api = self.api();
                self.spawn(ctx, move || Msg::FolderOpened(api.open_destination(&id)));
            }
            Action::StartDrive => {
                let api = self.api();
                self.spawn(ctx, move || Msg::DriveStarted(api.launch_drive()));
                self.loaded_at[N_STATUS] = f64::NEG_INFINITY;
                ctx.request_repaint_after(Duration::from_secs(3));
            }
            Action::PreviewPopup => {
                let api = self.api();
                self.spawn(ctx, move || Msg::PreviewDone(api.preview_achievement()));
            }
            Action::Retry => self.refresh_page(ctx, self.page, true, 0.0),
            Action::Go(page) => self.navigate(page, ctx),
            Action::SetAutoBackup(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.auto_backup_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "auto_backup_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: None,
                });
            }
            Action::SetIntervalHours(h) => {
                self.epoch += 1;
                let minutes = (h.clamp(1, 24) as u64) * 60;
                if let Load::Ready(s) = &mut self.status {
                    s.auto_backup_interval_minutes = minutes;
                }
                let api = self.api();
                let patch = serde_json::json!({ "auto_backup_interval_minutes": minutes });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: None,
                });
            }
            Action::SetNotifications(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.notifications_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "notifications_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: None,
                });
            }
            Action::SetSound(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.sound_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "sound_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: None,
                });
            }
            Action::SetStartup(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.startup_enabled = v;
                }
                let api = self.api();
                self.spawn(ctx, move || Msg::StartupDone(api.set_startup(v)));
            }
            Action::SetTheme(id) => {
                self.epoch += 1;
                self.theme = id.clone();
                if let Load::Ready(s) = &mut self.status {
                    s.theme = id.clone();
                }
                let api = self.api();
                let patch = serde_json::json!({ "theme": id });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: Some("Theme saved."),
                });
            }
        }
    }

    fn modals(&mut self, ctx: &mut Context) {
        let mut start: Option<RestoreRequest> = None;
        if let Some(dialog) = &mut self.restore_dialog {
            let mut open = dialog.open;
            let req = dialog.req.clone();
            let mut confirm = false;
            let mut cancel = false;
            modal(
                ctx,
                Id::new("sager-restore-confirm"),
                &mut open,
                350.0,
                |ui| {
                    ui.spacing = 10.0;
                    ui.subheading("Restore this backup?");
                    let sc = ui.surface.secondary_color();
                    let body = format!(
                    "Current saves for {} will be replaced with {}. A safety copy is saved first.",
                    req.game, req.when
                );
                    ui.styled_text(&body, TextStyle::new(12.5).wrap(ui.available_width()), sc);
                    ui.styled_text(
                        &format!("{}\n{}", req.target, req.size),
                        TextStyle::new(11.0).wrap(ui.available_width()),
                        sc,
                    );
                    ui.space(4.0);
                    let bw = (ui.available_width() - 8.0) * 0.5;
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("Cancel").width(bw)).clicked {
                            cancel = true;
                        }
                        if pages::white_button(ui, "Restore", None, Some(bw)) {
                            confirm = true;
                        }
                    });
                },
            );
            if confirm && !dialog.fired {
                dialog.fired = true;
                open = false;
                start = Some(req);
            }
            if cancel {
                open = false;
            }
            dialog.open = open;
        }
        if let Some(req) = start {
            if self.busy.is_none() {
                self.busy = Some(Busy::Restore(req.game.clone()));
                let api = self.api();
                let zip = req.zip_path;
                self.spawn(ctx, move || Msg::RestoreDone(api.restore(&zip)));
            }
        }

        if let Some(alert) = &mut self.alert {
            let mut open = alert.open;
            let title = alert.title.clone();
            let message = alert.message.clone();
            rust_glass::widgets::dialog::alert(
                ctx,
                Id::new("sager-result"),
                &mut open,
                &title,
                &message,
                &["OK"],
            );
            alert.open = open;
        }
    }

    fn preload_blocking(&mut self) {
        self.started = true;
        let api = self.api();
        if let Ok(s) = api.status() {
            self.apply_status(s);
        }
        if let Ok(g) = api.games() {
            self.games = Load::Ready(g);
        }
        if let Ok(b) = api.backups(self.selected_source.as_deref()) {
            if let Some(name) = latest_group(&b) {
                self.expanded.insert(name);
            }
            self.backups = Load::Ready(b);
        }
        if let Ok(a) = api.achievements() {
            self.achievements = Load::Ready(a);
        }
    }
}

fn latest_group(groups: &[(String, Vec<Backup>)]) -> Option<String> {
    groups
        .iter()
        .max_by_key(|(_, list)| list.iter().map(Backup::timestamp).max().unwrap_or(0))
        .map(|(name, _)| name.clone())
}

fn left_mouse_down() -> bool {
    unsafe {
        (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) as u16) & 0x8001 != 0
    }
}

fn clicked_outside(raw: isize) -> bool {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};
    unsafe {
        if !left_mouse_down() {
            return false;
        }
        let mut point = POINT { x: 0, y: 0 };
        let mut area = std::mem::zeroed();
        if GetCursorPos(&mut point) == 0 || GetWindowRect(raw as _, &mut area) == 0 {
            return false;
        }
        point.x < area.left || point.x > area.right || point.y < area.top || point.y > area.bottom
    }
}

impl App for SagerGlass {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = palette(&self.applied_theme).accent;
        ctx.theme.glass_tint = 0.28;
        ctx.theme.body_size = 13.5;
        // A distinctive Windows-native display face; no font file or runtime
        // dependency is shipped with the single executable.
        ctx.text.sans = "Bahnschrift".to_string();
    }

    fn window_created(&mut self, window: &rust_glass::winit::window::Window) {
        window.set_decorations(false);
        window.set_resizable(false);
        use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = window.window_handle() {
            if let RawWindowHandle::Win32(raw) = handle.as_raw() {
                self.native_window = Some(raw.hwnd.get());
            }
        }
        // Place the borderless popup cleanly above the bottom-right tray.
        if let Some(monitor) = window
            .current_monitor()
            .or_else(|| window.primary_monitor())
        {
            let scale = monitor.scale_factor();
            let mpos = monitor.position();
            let msize = monitor.size();
            let wsize = window.outer_size();
            let margin_px = (18.0 * scale) as i32;
            let taskbar_px = (54.0 * scale) as i32;
            let x = mpos.x + (msize.width as i32 - wsize.width as i32 - margin_px).max(0);
            let y = mpos.y + (msize.height as i32 - wsize.height as i32 - taskbar_px).max(0);
            window.set_outer_position(rust_glass::winit::dpi::PhysicalPosition::new(x, y));
        }
    }

    fn images_lost(&mut self, ctx: &mut Context) {
        self.backdrop.images_lost();
        self.photos.clear();
        let cached: Vec<(String, u32, u32, Vec<u8>)> = self
            .photo_bytes
            .values()
            .map(|d| (d.key.clone(), d.width, d.height, d.rgba.clone()))
            .collect();
        for (key, w, h, rgba) in cached {
            let id = ctx.add_image(w, h, rgba);
            self.photos.insert(key, Some(id));
        }
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        if self.close_on_unfocus {
            if let Some(hwnd) = self.native_window {
                let opened_at = *self.opened_at.get_or_insert(ctx.time);
                if !self.outside_armed && ctx.time - opened_at >= 1.5 && !left_mouse_down() {
                    self.outside_armed = true;
                }
                if self.outside_armed && clicked_outside(hwnd) {
                    ctx.host_commands
                        .push(rust_glass::context::HostCommand::Close);
                    return;
                }
            }
        }

        self.apply_theme(ctx);
        self.backdrop.draw(ctx);
        if !self.started {
            self.started = true;
            self.refresh_all(ctx);
        }
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg, ctx);
        }

        let screen = ctx.screen;
        if self.shown != Some(self.page) {
            self.shown = Some(self.page);
            self.appear = Spring::new(0.0);
        }
        let tuning = ctx.tuning(Tuning::new(0.38, 1.0));
        if self.appear.step(1.0, tuning, ctx.dt) {
            ctx.request_repaint();
        }
        let appear = self.appear.value;
        let rect = Rect {
            min: vec2(24.0, 24.0),
            max: vec2(screen.max.x - 24.0, screen.max.y - 96.0),
        }
        .translate(vec2(0.0, 10.0 * (1.0 - appear)));

        let mut actions = Vec::new();
        let page = self.page;
        // Every list is paged, so the fixed-height window never needs a
        // scrollbar. The bottom glass TabBar gets its own reserved area.
        region(ctx, ("page", page as usize), rect, |ui| {
            ui.opacity = appear;
            ui.spacing = 12.0;
            match page {
                Page::Home => pages::home(self, ui, &mut actions),
                Page::Backups => pages::backups(self, ui, &mut actions),
                Page::Achievements => pages::achievements(self, ui, &mut actions),
                Page::Subtitles => pages::subtitles(self, ui, &mut actions),
                Page::Settings => pages::settings(self, ui, &mut actions),
            }
        });

        // Floating monochrome liquid-glass bottom TabBar.
        let mut tab_idx = self.page as usize;
        let bar_center = vec2(screen.center().x, screen.max.y - 42.0);
        TabBar::new(&mut tab_idx, &TABS).show_at(ctx, Id::new("sager-tabs"), bar_center);
        if tab_idx != self.page as usize {
            self.navigate(PAGES[tab_idx.min(PAGES.len() - 1)], ctx);
        }

        for action in actions {
            self.apply(action, ctx);
        }
        self.modals(ctx);

        if self.pending > 0 || self.busy.is_some() || !self.photo_inflight.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else {
            if self.last_tick == 0.0 {
                self.last_tick = ctx.time;
            }
            if ctx.time - self.last_tick >= 10.0 {
                self.last_tick = ctx.time;
                self.refresh_page(ctx, self.page, false, 60.0);
            }
            ctx.request_repaint_after(Duration::from_secs(10));
        }
        if self.close_on_unfocus {
            // Poll the Windows outside-click state even when no winit event is
            // delivered to the popup.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

pub fn run_app() {
    if crate::tray::focus_glass_window() {
        return;
    }
    // Attach to the tray engine in this process, or embed the same engine for
    // standalone captures and the rare case where no tray is available.
    let backend = Backend::start();
    let mut app = SagerGlass::new(backend);
    app.close_on_unfocus = true;
    let options = Options {
        title: "Sager".into(),
        size: (480.0, 920.0),
        min_size: Some((480.0, 920.0)),
        icon: Some(backdrop::window_icon()),
        ..Default::default()
    };
    if let Err(e) = rust_glass::run(options, app) {
        let _ = std::fs::write(
            crate::config::get_config_dir().join("sager_glass_error.txt"),
            e,
        );
    }
}

pub fn capture(dir: &str) -> Result<(), String> {
    use rust_glass::headless::Headless;
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create {dir}: {e}"))?;

    let backend = Backend::start();
    let mut app = SagerGlass::new(backend);
    app.preload_blocking();

    let shots: [(Page, &str, u32, u32, f32); 5] = [
        (Page::Home, "1-home", 480, 920, 1.5),
        (Page::Backups, "2-backups", 480, 920, 1.5),
        (Page::Achievements, "3-trophies", 480, 920, 1.5),
        (Page::Subtitles, "4-dual-subtitles", 480, 920, 1.5),
        (Page::Settings, "5-settings", 480, 920, 1.5),
    ];
    for (page, name, w, h, ppp) in shots {
        app.page = page;
        app.shown = None;
        app.appear = Spring::new(0.0);
        let mut host = Headless::new(
            (w as f32 * ppp).round() as u32,
            (h as f32 * ppp).round() as u32,
            ppp,
        )?;
        app.setup(&mut host.ctx);
        app.images_lost(&mut host.ctx);
        host.settle(&mut app, 2.5);
        save_png(&format!("{dir}/{name}.png"), &host)?;
        println!("wrote {dir}/{name}.png");
    }
    Ok(())
}

pub fn save_icon(path: &str) -> Result<(), String> {
    const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
    let mut images = Vec::new();
    for size in SIZES {
        let pixels = backdrop::icon_rgba(size);
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, size, size);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| format!("{path}: {e}"))?;
            writer
                .write_image_data(&pixels)
                .map_err(|e| format!("{path}: {e}"))?;
            writer.finish().map_err(|e| format!("{path}: {e}"))?;
        }
        images.push(png);
    }

    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (size, data) in SIZES.iter().zip(&images) {
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(0);
        ico.push(0);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in &images {
        ico.extend_from_slice(data);
    }

    if let Some(parent) = std::path::Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{path}: {e}"))?;
    }
    std::fs::write(path, ico).map_err(|e| format!("{path}: {e}"))?;
    Ok(())
}

fn save_png(path: &str, host: &rust_glass::headless::Headless) -> Result<(), String> {
    let pixels = host.pixels();
    let width = (host.ctx.screen.width() * host.ctx.pixels_per_point).round() as u32;
    let height = (host.ctx.screen.height() * host.ctx.pixels_per_point).round() as u32;
    if pixels.len() != (width * height * 4) as usize {
        return Err(format!(
            "{path}: unexpected frame size {} for {width}x{height}",
            pixels.len()
        ));
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&pixels)
        .map_err(|e| e.to_string())?;
    Ok(())
}
