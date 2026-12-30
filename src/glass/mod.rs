//! The native Liquid Glass window for Sager (`sager-glass.exe`).
//!
//! One window, five views: Overview, Game saves, Cloud backups, Achievements
//! and Settings. It is a front end for the same local engine the tray app
//! runs; see [`api`] for how the window finds or starts that engine.

mod api;
mod backdrop;
mod fmt;
mod pages;
mod rows;

use api::{Achievement, Api, Backend, Backup, Game, Status};
use backdrop::Backdrop;
use rust_glass::prelude::*;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

/// The one accent color: primary actions, selection and focus.
pub const ACCENT: Color = Color::hex(0x3b8bff);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Games,
    Backups,
    Achievements,
    Settings,
}

pub const PAGES: [Page; 5] = [Page::Overview, Page::Games, Page::Backups, Page::Achievements, Page::Settings];

const NAV: [(Icon, &str); 5] = [
    (Icon::Home, "Overview"),
    (Icon::Folder, "Game saves"),
    (Icon::Layers, "Cloud backups"),
    (Icon::Star, "Achievements"),
    (Icon::Gear, "Settings"),
];

/// Data that comes from the engine: not asked for yet, on its way, here, or
/// failed before anything arrived.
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

pub enum Msg {
    Status(u64, Result<Status, String>),
    Games(Result<Vec<Game>, String>),
    Backups(Result<Vec<(String, Vec<Backup>)>, String>),
    Achievements(Result<Vec<Achievement>, String>),
    BackupDone(Result<String, String>),
    RestoreDone(Result<String, String>),
    ConfigDone { result: Result<(), String>, note: Option<&'static str>, reload_backups: bool },
    StartupDone(Result<(bool, String), String>),
    DriveStarted(Result<String, String>),
    FolderOpened(Result<(), String>),
}

pub enum Busy {
    BackupAll,
    BackupGame(String),
    Restore(String),
}

impl Busy {
    pub fn label(&self) -> String {
        match self {
            Busy::BackupAll => "Backing up all games…".to_string(),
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
    BackupGame { name: String, source_path: String },
    AskRestore(RestoreRequest),
    OpenFolder,
    StartDrive,
    Retry,
    Go(Page),
    SetAutoBackup(bool),
    SetIntervalHours(i32),
    SetNotifications(bool),
    SetSound(bool),
    SetStartup(bool),
    SaveBackupDir(String),
    ClearSearch,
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
    /// Bumped by every settings change, so a status answer that was already
    /// on its way with older values is dropped.
    epoch: u64,

    pub busy: Option<Busy>,
    pub games_query: String,
    pub expanded: HashSet<String>,
    restore_dialog: Option<RestoreDialog>,
    alert: Option<AlertBox>,

    pub dir_edit: String,
    dir_edit_from: String,
    pub interval_hours: i32,
}

impl SagerGlass {
    pub fn new(backend: Backend) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self {
            backend,
            tx,
            rx,
            pending: 0,
            page: Page::Overview,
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
            expanded: HashSet::new(),
            restore_dialog: None,
            alert: None,
            dir_edit: String::new(),
            dir_edit_from: String::new(),
            interval_hours: 12,
        }
    }

    fn api(&self) -> Api {
        self.backend.api()
    }

    // ----- talking to the engine -------------------------------------------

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
        self.loaded_at[N_BACKUPS] = ctx.time;
        self.spawn(ctx, move || Msg::Backups(api.backups()));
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

    /// Loads what `page` shows. Only data older than `max_age` seconds (or
    /// all of it with `force`) is asked for again.
    fn refresh_page(&mut self, ctx: &Context, page: Page, force: bool, max_age: f64) {
        let now = ctx.time;
        let mut want = [false; 4];
        match page {
            Page::Overview => want = [true, true, true, true],
            Page::Games => {
                want[N_STATUS] = true;
                want[N_GAMES] = true;
                want[N_BACKUPS] = true;
            }
            Page::Backups => {
                want[N_STATUS] = true;
                want[N_BACKUPS] = true;
            }
            Page::Achievements => {
                want[N_STATUS] = true;
                want[N_ACH] = true;
            }
            Page::Settings => want[N_STATUS] = true,
        }
        let stale = |i: usize, loaded: &[f64; 4]| force || now - loaded[i] > max_age;
        if want[N_STATUS] && stale(N_STATUS, &self.loaded_at) {
            self.refresh_status(ctx);
        }
        if want[N_GAMES] && stale(N_GAMES, &self.loaded_at) {
            self.refresh_games(ctx);
        }
        if want[N_BACKUPS] && stale(N_BACKUPS, &self.loaded_at) {
            self.refresh_backups(ctx);
        }
        if want[N_ACH] && stale(N_ACH, &self.loaded_at) {
            self.refresh_achievements(ctx);
        }
    }

    fn navigate(&mut self, page: Page, ctx: &Context) {
        self.page = page;
        self.refresh_page(ctx, page, false, 6.0);
    }

    fn apply_status(&mut self, s: Status) {
        if self.dir_edit_from != s.backup_dir {
            self.dir_edit = s.backup_dir.clone();
            self.dir_edit_from = s.backup_dir.clone();
        }
        self.interval_hours = ((s.auto_backup_interval_minutes as f32 / 60.0).round() as i32).clamp(1, 24);
        self.status = Load::Ready(s);
    }

    fn fail_load<T>(load: &mut Load<T>, err: String, what: &str, ctx: &mut Context, last: &mut Option<String>) {
        if load.ready().is_some() {
            // Keep showing the last good list; say once that it is not fresh.
            if last.as_deref() != Some(err.as_str()) {
                ctx.toast(Some(Icon::Warning), format!("Couldn't refresh {what}. Check that Sager is still running."));
                *last = Some(err);
            }
        } else {
            *load = Load::Failed(err);
        }
    }

    fn handle(&mut self, msg: Msg, ctx: &mut Context) {
        self.pending = self.pending.saturating_sub(1);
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
                    Err(e) => Self::fail_load(&mut self.status, e, "Sager's status", ctx, &mut self.last_bg_error),
                }
            }
            Msg::Games(res) => match res {
                Ok(g) => {
                    self.last_bg_error = None;
                    self.games = Load::Ready(g);
                }
                Err(e) => Self::fail_load(&mut self.games, e, "the game list", ctx, &mut self.last_bg_error),
            },
            Msg::Backups(res) => match res {
                Ok(groups) => {
                    self.last_bg_error = None;
                    if matches!(self.backups, Load::Loading | Load::Failed(_)) {
                        if let Some(name) = latest_group(&groups) {
                            self.expanded.insert(name);
                        }
                    }
                    self.backups = Load::Ready(groups);
                }
                Err(e) => Self::fail_load(&mut self.backups, e, "the backup list", ctx, &mut self.last_bg_error),
            },
            Msg::Achievements(res) => match res {
                Ok(a) => {
                    self.last_bg_error = None;
                    self.achievements = Load::Ready(a);
                }
                Err(e) => {
                    Self::fail_load(&mut self.achievements, e, "achievements", ctx, &mut self.last_bg_error)
                }
            },
            Msg::BackupDone(res) => {
                self.busy = None;
                match res {
                    Ok(message) => {
                        let ok = api::message_ok(&message);
                        ctx.toast(Some(if ok { Icon::Check } else { Icon::Warning }), message);
                    }
                    Err(e) => {
                        ctx.toast(Some(Icon::Warning), format!("The backup didn't finish. {e}"));
                    }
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
                            title: if ok { "Restore complete".into() } else { "Restore failed".into() },
                            message,
                            open: true,
                        });
                    }
                    Err(e) => {
                        self.alert = Some(AlertBox { title: "Restore failed".into(), message: e, open: true });
                    }
                }
                self.refresh_status(ctx);
                self.refresh_games(ctx);
                self.refresh_backups(ctx);
            }
            Msg::ConfigDone { result, note, reload_backups } => match result {
                Ok(()) => {
                    if let Some(note) = note {
                        ctx.toast(Some(Icon::Check), note);
                    }
                    if reload_backups {
                        // Let the status answer refill the folder field.
                        self.dir_edit_from.clear();
                        self.epoch += 1;
                        self.refresh_status(ctx);
                        self.refresh_backups(ctx);
                    }
                }
                Err(e) => {
                    ctx.toast(Some(Icon::Warning), format!("That setting wasn't saved. {e}"));
                    // Put the switches back to what the engine has.
                    self.epoch += 1;
                    self.refresh_status(ctx);
                    if reload_backups {
                        self.refresh_backups(ctx);
                    }
                }
            },
            Msg::StartupDone(res) => match res {
                Ok((enabled, message)) => {
                    if let Load::Ready(s) = &mut self.status {
                        s.startup_enabled = enabled;
                    }
                    ctx.toast(Some(if enabled { Icon::Check } else { Icon::Info }), message);
                }
                Err(e) => {
                    ctx.toast(Some(Icon::Warning), format!("Couldn't change the startup setting. {e}"));
                    self.epoch += 1;
                    self.refresh_status(ctx);
                }
            },
            Msg::DriveStarted(res) => match res {
                Ok(message) => ctx.toast(Some(Icon::Info), message),
                Err(e) => ctx.toast(Some(Icon::Warning), format!("Couldn't start Google Drive. {e}")),
            },
            Msg::FolderOpened(Err(e)) => {
                ctx.toast(Some(Icon::Warning), format!("Couldn't open the backups folder. {e}"));
            }
            Msg::FolderOpened(Ok(())) => {}
        }
    }

    // ----- actions from the page -------------------------------------------

    fn apply(&mut self, action: Action, ctx: &mut Context) {
        match action {
            Action::BackupAll => {
                if self.busy.is_some() {
                    ctx.toast(Some(Icon::Info), "A backup or restore is already running. It will finish in a moment.");
                    return;
                }
                self.busy = Some(Busy::BackupAll);
                let api = self.api();
                self.spawn(ctx, move || Msg::BackupDone(api.backup_all()));
            }
            Action::BackupGame { name, source_path } => {
                if self.busy.is_some() {
                    return;
                }
                self.busy = Some(Busy::BackupGame(name.clone()));
                let api = self.api();
                self.spawn(ctx, move || Msg::BackupDone(api.backup_game(&name, &source_path)));
            }
            Action::AskRestore(req) => {
                self.restore_dialog = Some(RestoreDialog { req, open: true, fired: false });
            }
            Action::OpenFolder => {
                let api = self.api();
                self.spawn(ctx, move || Msg::FolderOpened(api.open_folder()));
            }
            Action::StartDrive => {
                let api = self.api();
                self.spawn(ctx, move || Msg::DriveStarted(api.launch_drive()));
                self.loaded_at[N_STATUS] = f64::NEG_INFINITY;
                ctx.request_repaint_after(Duration::from_secs(3));
            }
            Action::Retry => {
                self.refresh_page(ctx, self.page, true, 0.0);
            }
            Action::Go(page) => self.navigate(page, ctx),
            Action::SetAutoBackup(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.auto_backup_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "auto_backup_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone { result: api.save_config(&patch), note: None, reload_backups: false });
            }
            Action::SetIntervalHours(h) => {
                self.epoch += 1;
                let minutes = (h.clamp(1, 24) as u64) * 60;
                if let Load::Ready(s) = &mut self.status {
                    s.auto_backup_interval_minutes = minutes;
                }
                let api = self.api();
                let patch = serde_json::json!({ "auto_backup_interval_minutes": minutes });
                self.spawn(ctx, move || Msg::ConfigDone { result: api.save_config(&patch), note: None, reload_backups: false });
            }
            Action::SetNotifications(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.notifications_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "notifications_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone { result: api.save_config(&patch), note: None, reload_backups: false });
            }
            Action::SetSound(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.sound_enabled = v;
                }
                let api = self.api();
                let patch = serde_json::json!({ "sound_enabled": v });
                self.spawn(ctx, move || Msg::ConfigDone { result: api.save_config(&patch), note: None, reload_backups: false });
            }
            Action::SetStartup(v) => {
                self.epoch += 1;
                if let Load::Ready(s) = &mut self.status {
                    s.startup_enabled = v;
                }
                let api = self.api();
                self.spawn(ctx, move || Msg::StartupDone(api.set_startup(v)));
            }
            Action::SaveBackupDir(dir) => {
                let dir = dir.trim().to_string();
                if dir.is_empty() {
                    ctx.toast(Some(Icon::Warning), "Enter a folder path before saving.");
                    return;
                }
                let api = self.api();
                let patch = serde_json::json!({ "backup_directory": dir });
                self.spawn(ctx, move || Msg::ConfigDone {
                    result: api.save_config(&patch),
                    note: Some("Backup folder saved."),
                    reload_backups: true,
                });
            }
            Action::ClearSearch => self.games_query.clear(),
        }
    }

    // ----- modal dialogs ----------------------------------------------------

    fn modals(&mut self, ctx: &mut Context) {
        let mut start: Option<RestoreRequest> = None;
        if let Some(dialog) = &mut self.restore_dialog {
            let mut open = dialog.open;
            let req = dialog.req.clone();
            let mut confirm = false;
            let mut cancel = false;
            modal(ctx, Id::new("sager-restore-confirm"), &mut open, 430.0, |ui| {
                ui.spacing = 10.0;
                ui.subheading("Restore this backup?");
                let sc = ui.surface.secondary_color();
                let body = format!(
                    "The current save files for {} will be replaced with the backup from {}. Sager keeps a safety copy of the current saves first, so you can go back.",
                    req.game, req.when
                );
                ui.styled_text(&body, TextStyle::new(ui.ctx.theme.body_size - 1.0).wrap(ui.available_width()), sc);
                let detail = format!("Restores to {}\n{}", req.target, req.size);
                ui.styled_text(&detail, TextStyle::new(12.0).wrap(ui.available_width()), sc);
                ui.space(6.0);
                let gap = 10.0;
                let bw = (ui.available_width() - gap) * 0.5;
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Cancel").width(bw)).clicked {
                        cancel = true;
                    }
                    if ui.add(Button::new("Restore backup").prominent().width(bw)).clicked {
                        confirm = true;
                    }
                });
            });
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
            if self.busy.is_some() {
                ctx.toast(Some(Icon::Info), "A backup or restore is already running. Try again when it finishes.");
            } else {
                self.busy = Some(Busy::Restore(req.game.clone()));
                let api = self.api();
                let zip = req.zip_path.clone();
                self.spawn(ctx, move || Msg::RestoreDone(api.restore(&zip)));
            }
        }

        if let Some(alert) = &mut self.alert {
            let mut open = alert.open;
            let title = alert.title.clone();
            let message = alert.message.clone();
            rust_glass::widgets::dialog::alert(ctx, Id::new("sager-result"), &mut open, &title, &message, &["OK"]);
            alert.open = open;
        }
    }

    // ----- sidebar ----------------------------------------------------------

    fn sidebar(&mut self, ctx: &mut Context, rect: Rect) -> Option<Action> {
        let mut index = self.page as usize;
        let mut action = None;
        let status = self.status.ready().cloned();
        let failed = matches!(self.status, Load::Failed(_));
        let version = status
            .as_ref()
            .map(|s| s.version.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());

        Panel::new("sidebar", rect).corner(26.0).padding(12.0).show(ctx, |ui| {
            ui.padded(vec2(8.0, 2.0), |ui| {
                ui.spacing = 2.0;
                ui.subheading("Sager");
                ui.caption(&format!("Version {version}"));
            });
            ui.space(6.0);
            ui.bottom(|ui| {
                ui.spacing = 8.0;
                ui.separator();
                ui.padded(vec2(8.0, 0.0), |ui| {
                    ui.spacing = 3.0;
                    ui.caption("Google Drive");
                    match &status {
                        Some(st) => {
                            if st.google_drive_running {
                                ui.add(rows::Tag::new(Icon::Check, rows::ok_text(), "Running"));
                            } else if st.google_drive_installed {
                                ui.add(rows::Tag::new(Icon::Warning, rows::warn_text(), "Not running"));
                            } else {
                                let c = ui.surface.secondary_color();
                                ui.add(rows::Tag::new(Icon::Info, c, "Not installed"));
                            }
                        }
                        None => {
                            if failed {
                                ui.add(rows::Tag::new(Icon::Warning, rows::warn_text(), "Unavailable"));
                            } else {
                                let c = ui.surface.secondary_color();
                                ui.add(rows::Tag::new(Icon::Clock, c, "Checking…"));
                            }
                        }
                    }
                });
                if ui.add(Button::new("Open backups folder").icon(Icon::Folder).width(ui.available_width())).clicked {
                    action = Some(Action::OpenFolder);
                }
            });
            ScrollArea::new().id("nav").fade(0.0, 16.0).show(ui, |ui| {
                nav_list(ui, &mut index, &NAV);
            });
        });

        if index != self.page as usize {
            self.navigate(PAGES[index.min(PAGES.len() - 1)], ctx);
        }
        action
    }

    // ----- loading without a window, for tests and screenshots --------------

    fn preload_blocking(&mut self) {
        self.started = true;
        let api = self.api();
        if let Ok(s) = api.status() {
            self.apply_status(s);
        }
        if let Ok(g) = api.games() {
            self.games = Load::Ready(g);
        }
        if let Ok(b) = api.backups() {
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

/// Name of the game group holding the newest backup.
fn latest_group(groups: &[(String, Vec<Backup>)]) -> Option<String> {
    groups
        .iter()
        .max_by_key(|(_, list)| list.iter().map(|b| b.timestamp()).max().unwrap_or(0))
        .map(|(name, _)| name.clone())
}

impl App for SagerGlass {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = ACCENT;
    }

    fn images_lost(&mut self, _ctx: &mut Context) {
        self.backdrop.images_lost();
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.backdrop.draw(ctx);
        if !self.started {
            self.started = true;
            self.refresh_all(ctx);
        }
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg, ctx);
        }

        let screen = ctx.screen;
        let margin = 14.0;
        let sidebar_w = 232.0;
        let sidebar = Rect { min: vec2(margin, margin), max: vec2(margin + sidebar_w, screen.max.y - margin) };
        let area = Rect { min: vec2(sidebar.max.x + margin, 0.0), max: screen.max };

        let mut actions = Vec::new();
        if let Some(a) = self.sidebar(ctx, sidebar) {
            actions.push(a);
        }

        // A new page slides up a little and fades in.
        if self.shown != Some(self.page) {
            self.shown = Some(self.page);
            self.appear = Spring::new(0.0);
        }
        let tuning = ctx.tuning(Tuning::new(0.42, 1.0));
        if self.appear.step(1.0, tuning, ctx.dt) {
            ctx.request_repaint();
        }
        let appear = self.appear.value;
        let rect = Rect { min: area.min + vec2(14.0, 0.0), max: area.max - vec2(10.0, 0.0) }
            .translate(vec2(0.0, 12.0 * (1.0 - appear)));
        let page = self.page;
        region(ctx, ("page", page as usize), rect, |ui| {
            ui.opacity = appear;
            ScrollArea::new().fade(36.0, 36.0).insets(34.0, 40.0).show(ui, |ui| {
                ui.max_rect.max.x -= 18.0;
                ui.spacing = 14.0;
                match page {
                    Page::Overview => pages::overview(self, ui, &mut actions),
                    Page::Games => pages::games(self, ui, &mut actions),
                    Page::Backups => pages::backups(self, ui, &mut actions),
                    Page::Achievements => pages::achievements(self, ui, &mut actions),
                    Page::Settings => pages::settings(self, ui, &mut actions),
                }
            });
        });

        for action in actions {
            self.apply(action, ctx);
        }
        self.modals(ctx);

        // Keep working while requests are out; otherwise look again every
        // ten seconds and refresh the page's data once it is a minute old.
        if self.pending > 0 || self.busy.is_some() {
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
    }
}

/// Opens the window and keeps it running until it is closed.
pub fn run_app() {
    let backend = Backend::start();
    let app = SagerGlass::new(backend);
    let options = Options {
        title: "Sager".into(),
        size: (1180.0, 780.0),
        min_size: Some((940.0, 600.0)),
        icon: Some(backdrop::window_icon()),
        ..Default::default()
    };
    if let Err(e) = rust_glass::run(options, app) {
        // A windowed build has no console to print to; leave the reason
        // beside the app's other files.
        let _ = std::fs::write(crate::config::get_config_dir().join("sager_glass_error.txt"), e);
    }
}

/// Renders every page, and a couple of states, to PNG files in `dir` without
/// opening a window. Used to review the layout.
pub fn capture(dir: &str) -> Result<(), String> {
    use rust_glass::headless::Headless;
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create {dir}: {e}"))?;

    let backend = Backend::start();
    let mut app = SagerGlass::new(backend);
    app.preload_blocking();

    // (page, file name, width, height, pixels per point)
    let shots: [(Page, &str, u32, u32, f32); 6] = [
        (Page::Overview, "1-overview", 1180, 780, 1.5),
        (Page::Games, "2-game-saves", 1180, 780, 1.5),
        (Page::Backups, "3-cloud-backups", 1180, 780, 1.5),
        (Page::Achievements, "4-achievements", 1180, 780, 1.5),
        (Page::Settings, "5-settings", 1180, 780, 1.5),
        (Page::Overview, "6-overview-small", 940, 600, 1.0),
    ];
    for (page, name, w, h, ppp) in shots {
        app.page = page;
        app.shown = None;
        app.appear = Spring::new(0.0);
        let mut host = Headless::new((w as f32 * ppp).round() as u32, (h as f32 * ppp).round() as u32, ppp)?;
        app.setup(&mut host.ctx);
        // Each headless host has a context of its own, so the scene has to be
        // handed to its GPU again.
        app.images_lost(&mut host.ctx);
        host.settle(&mut app, 2.5);
        save_png(&format!("{dir}/{name}.png"), &host)?;
        println!("wrote {dir}/{name}.png");
    }

    // The restore confirmation: first backup of the open group.
    if let Some((game, list)) = app.backups.ready().and_then(|groups| groups.iter().find(|(_, l)| !l.is_empty())) {
        if let Some(b) = list.first() {
            let m = b.manifest.as_ref();
            let when = m
                .map(|m| fmt::stored_moment(&m.backup_date_str))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| fmt::moment(b.timestamp()));
            let target = m.map(|m| m.original_path.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "the original save folder".to_string());
            let detail = match m {
                Some(m) => format!("{} files · {}", m.total_files, fmt::bytes(m.total_bytes)),
                None => fmt::bytes(b.size_bytes),
            };
            app.restore_dialog = Some(RestoreDialog {
                req: RestoreRequest { game: game.clone(), zip_path: b.full_path.clone(), target, when, size: detail },
                open: true,
                fired: true,
            });
            app.page = Page::Backups;
            app.shown = None;
            app.appear = Spring::new(0.0);
            let mut host = Headless::new(1770, 1170, 1.5)?;
            app.setup(&mut host.ctx);
            app.images_lost(&mut host.ctx);
            host.settle(&mut app, 2.5);
            save_png(&format!("{dir}/7-restore-confirm.png"), &host)?;
            println!("wrote {dir}/7-restore-confirm.png");
            app.restore_dialog = None;
        }
    }
    Ok(())
}

/// Writes the app mark as a Windows `.ico` with every size Explorer, the task
/// bar and Start menu ask for. The installer uses it for the Sager shortcut.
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
            writer.write_image_data(&pixels).map_err(|e| format!("{path}: {e}"))?;
            writer.finish().map_err(|e| format!("{path}: {e}"))?;
        }
        images.push(png);
    }

    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    ico.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (size, data) in SIZES.iter().zip(&images) {
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(0); // palette
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in &images {
        ico.extend_from_slice(data);
    }

    if let Some(parent) = std::path::Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()) {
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
        return Err(format!("{path}: unexpected frame size {} for {width}x{height}", pixels.len()));
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&pixels).map_err(|e| e.to_string())?;
    Ok(())
}
