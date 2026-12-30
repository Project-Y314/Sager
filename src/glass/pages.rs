//! The five views of the window. Each draws itself into `ui` and reports
//! what the person asked for through `actions`, which the app applies after
//! the frame is built.

use rust_glass::prelude::*;

use super::api::{Achievement, Backup, Game};
use super::rows::{self, Row, Tag};
use super::{fmt, Action, Load, Page, RestoreRequest, SagerGlass, ACCENT};

fn loading_card(ui: &mut Ui, text: &str) {
    ui.card(|ui| {
        ui.horizontal(|ui| {
            ui.add(Spinner::new().size(18.0));
            let c = ui.surface.secondary_color();
            ui.styled_text(text, TextStyle::new(ui.ctx.theme.body_size).weight(Weight::Medium), c);
        });
    });
}

fn error_card(ui: &mut Ui, title: &str, error: &str, actions: &mut Vec<Action>) {
    let body = format!("{error} Check that Sager is still running, then try again.");
    if rows::message_card(ui, Icon::Warning, rows::tile_warn(), title, &body, Some(("Try again", false))) {
        actions.push(Action::Retry);
    }
}

/// A backup's moment as a friendly string, falling back to what the file
/// itself says when the manifest is missing or has no time.
fn backup_when(b: &Backup) -> String {
    if let Some(m) = &b.manifest {
        if m.backup_timestamp > 0 {
            return fmt::moment(m.backup_timestamp);
        }
        if !m.backup_date_str.is_empty() {
            return fmt::stored_moment(&m.backup_date_str);
        }
    }
    b.file_name.clone()
}

/// The newest backup across all games, with its game name and date.
fn latest_backup(groups: &[(String, Vec<Backup>)]) -> Option<(String, String)> {
    let mut best: Option<(&str, &Backup)> = None;
    for (game, list) in groups {
        for b in list {
            if best.is_none_or(|(_, cur)| b.timestamp() > cur.timestamp()) {
                best = Some((game.as_str(), b));
            }
        }
    }
    best.map(|(game, b)| (game.to_string(), backup_when(b)))
}

/// A ready backup list with each game's backups sorted newest first.
fn sorted_groups(groups: &[(String, Vec<Backup>)]) -> Vec<(String, Vec<Backup>)> {
    let mut out: Vec<(String, Vec<Backup>)> = groups
        .iter()
        .map(|(name, list)| {
            let mut list = list.clone();
            list.sort_by_key(|b| std::cmp::Reverse(b.timestamp()));
            (name.clone(), list)
        })
        .collect();
    out.sort_by_key(|(_, list)| std::cmp::Reverse(list.first().map(|b| b.timestamp()).unwrap_or(0)));
    out
}

// ---------------------------------------------------------------------------
// Overview

pub fn overview(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Overview", |ui| {
        let busy = app.busy.is_some();
        ui.add_enabled(!busy, |ui| {
            if ui.add(Button::new("Back up all games").icon(Icon::Download).prominent()).clicked {
                actions.push(Action::BackupAll);
            }
        });
    });
    if let Some(b) = &app.busy {
        rows::busy_line(ui, &b.label());
    }

    let Some(st) = app.status.ready().cloned() else {
        match &app.status {
            Load::Failed(e) => {
                let body = format!(
                    "{e} Close any other program using port {} or restart Sager, then try again.",
                    app.api().port
                );
                if rows::message_card(ui, Icon::Warning, rows::tile_warn(), "Can't reach Sager's engine", &body, Some(("Try again", true))) {
                    actions.push(Action::Retry);
                }
            }
            _ => loading_card(ui, "Checking your games and backups…"),
        }
        return;
    };

    if !st.backup_dir_accessible {
        let body = format!(
            "Sager can't open or create {}. If this is your Google Drive folder, start Google Drive. Otherwise choose another folder in Settings.",
            st.backup_dir
        );
        if rows::message_card(ui, Icon::Warning, rows::tile_warn(), "The backup folder isn't available", &body, Some(("Open Settings", false))) {
            actions.push(Action::Go(Page::Settings));
        }
    }

    let latest = app.backups.ready().and_then(|groups| latest_backup(groups));

    section(ui, "Backup health", |ui| {
        ui.spacing = 4.0;

        let (drive_sub, drive_tile) = if st.google_drive_running {
            (
                "Running. New backups in the folder below sync to Drive automatically.".to_string(),
                rows::tile_ok(),
            )
        } else if st.google_drive_installed {
            (
                "Not running. New backups stay on this PC until Google Drive starts.".to_string(),
                rows::tile_warn(),
            )
        } else {
            ("Google Drive for desktop isn't installed. Backups are kept on this PC only.".to_string(), rows::tile_neutral())
        };
        let mut start_drive = false;
        Row::new("Google Drive").icon(Icon::Layers, drive_tile).subtitle(&drive_sub).show(ui, |ui| {
            if st.google_drive_running {
                ui.add(Tag::new(Icon::Check, rows::ok_text(), "Running"));
            } else if st.google_drive_installed {
                if ui.add(Button::new("Start Google Drive")).clicked {
                    start_drive = true;
                }
            } else {
                let c = ui.surface.secondary_color();
                ui.add(Tag::new(Icon::Info, c, "Not installed"));
            }
        });
        if start_drive {
            actions.push(Action::StartDrive);
        }

        ui.separator();
        Row::new("Backup folder")
            .icon(Icon::Folder, if st.backup_dir_accessible { rows::tile_neutral() } else { rows::tile_warn() })
            .subtitle(&st.backup_dir)
            .show(ui, |ui| {
                if st.backup_dir_accessible {
                    ui.add(Tag::new(Icon::Check, rows::ok_text(), "Writable"));
                } else {
                    ui.add(Tag::new(Icon::Warning, rows::warn_text(), "Can't write"));
                }
            });

        ui.separator();
        let auto_sub = if st.auto_backup_enabled {
            format!("On. Runs every {} while Sager is open.", fmt::interval(st.auto_backup_interval_minutes))
        } else {
            "Off. Backups only run when you ask for them.".to_string()
        };
        let mut auto = st.auto_backup_enabled;
        Row::new("Automatic backups").icon(Icon::Clock, rows::tile_neutral()).subtitle(&auto_sub).show(ui, |ui| {
            ui.add(Toggle::new(&mut auto).tint(ACCENT));
        });
        if auto != st.auto_backup_enabled {
            actions.push(Action::SetAutoBackup(auto));
        }

        ui.separator();
        let (latest_sub, has_latest) = match &latest {
            Some((game, when)) => (format!("{game}, {when}"), true),
            None => ("No backups yet. Back up all games to make the first one.".to_string(), false),
        };
        let mut view_backups = false;
        Row::new("Latest backup").icon(Icon::Download, rows::tile_neutral()).subtitle(&latest_sub).show(ui, |ui| {
            if has_latest && ui.add(Button::new("View backups").plain()).clicked {
                view_backups = true;
            }
        });
        if view_backups {
            actions.push(Action::Go(Page::Backups));
        }
    });

    section(ui, "On this PC", |ui| {
        ui.spacing = 4.0;

        let (games_sub, has_games) = match &app.games {
            Load::Ready(list) if list.is_empty() => ("No game saves found yet.".to_string(), false),
            Load::Ready(list) => {
                let backed = list.iter().filter(|g| g.backups_count > 0).count();
                (
                    format!("{} found, {} with a backup.", fmt::count(list.len(), "game", "games"), backed),
                    true,
                )
            }
            Load::Failed(_) => ("Couldn't read the game list.".to_string(), false),
            Load::Loading => ("Counting games…".to_string(), false),
        };
        let mut view_games = false;
        Row::new("Game saves").icon(Icon::Folder, rows::tile_neutral()).subtitle(&games_sub).show(ui, |ui| {
            if has_games && ui.add(Button::new("View games").plain()).clicked {
                view_games = true;
            }
        });
        if view_games {
            actions.push(Action::Go(Page::Games));
        }

        ui.separator();
        let (ach_sub, has_ach) = match &app.achievements {
            Load::Ready(list) if list.is_empty() => ("None unlocked yet.".to_string(), false),
            Load::Ready(list) => {
                let mut names: Vec<&str> = list.iter().map(|a| a.game_name.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                (
                    format!("{} unlocked in {}.", fmt::count(list.len(), "achievement", "achievements"), fmt::count(names.len(), "game", "games")),
                    true,
                )
            }
            Load::Failed(_) => ("Couldn't read the achievement history.".to_string(), false),
            Load::Loading => ("Reading achievement history…".to_string(), false),
        };
        let mut view_ach = false;
        Row::new("Achievements").icon(Icon::Star, rows::tile_amber()).subtitle(&ach_sub).show(ui, |ui| {
            if has_ach && ui.add(Button::new("View achievements").plain()).clicked {
                view_ach = true;
            }
        });
        if view_ach {
            actions.push(Action::Go(Page::Achievements));
        }
    });
}

// ---------------------------------------------------------------------------
// Game saves

pub fn games(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Game saves", |ui| {
        let busy = app.busy.is_some();
        ui.add_enabled(!busy, |ui| {
            if ui.add(Button::new("Back up all games").icon(Icon::Download).prominent()).clicked {
                actions.push(Action::BackupAll);
            }
        });
    });
    if let Some(b) = &app.busy {
        rows::busy_line(ui, &b.label());
    }

    let list: Vec<Game> = match &app.games {
        Load::Ready(l) => l.clone(),
        Load::Loading => {
            loading_card(ui, "Looking for game saves on this PC…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read your game saves", e, actions);
            return;
        }
    };

    if list.is_empty() {
        let body = "Sager looks for saves in Saved Games, Documents/My Games, Steam userdata and any custom games in its config. Start a game once so it creates a save folder, then check again.";
        if rows::message_card(ui, Icon::Folder, rows::tile_neutral(), "No game saves found", body, Some(("Check again", false))) {
            actions.push(Action::Retry);
        }
        return;
    }

    let backed = list.iter().filter(|g| g.backups_count > 0).count();
    let total_size: u64 = list.iter().map(|g| g.total_size_bytes).sum();
    let summary = format!(
        "{} · {} backed up · {} of saves",
        fmt::count(list.len(), "game", "games"),
        backed,
        fmt::bytes(total_size)
    );
    if list.len() > 4 {
        ui.horizontal(|ui| {
            let c = ui.surface.secondary_color();
            ui.styled_text(&summary, TextStyle::new(ui.ctx.theme.body_size - 1.0).weight(Weight::Medium), c);
            ui.horizontal_right(|ui| {
                ui.add(TextEdit::new(&mut app.games_query).search().hint("Search games").width(230.0));
            });
        });
    } else {
        rows::page_note(ui, &summary);
    }

    let query = app.games_query.trim().to_lowercase();
    let shown: Vec<&Game> = list
        .iter()
        .filter(|g| {
            query.is_empty()
                || g.name.to_lowercase().contains(&query)
                || g.save_category.to_lowercase().contains(&query)
        })
        .collect();

    if shown.is_empty() {
        ui.card(|ui| {
            ui.spacing = 12.0;
            let c = ui.surface.secondary_color();
            let text = format!("No games match “{}”.", app.games_query.trim());
            ui.styled_text(&text, TextStyle::new(ui.ctx.theme.body_size), c);
            if ui.add(Button::new("Clear search")).clicked {
                actions.push(Action::ClearSearch);
            }
        });
        return;
    }

    let busy = app.busy.is_some();
    section(ui, "Games on this PC", |ui| {
        ui.spacing = 4.0;
        for (i, g) in shown.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            let mut meta = format!(
                "{} · {} · {}",
                g.save_category,
                fmt::count(g.files_count, "file", "files"),
                fmt::bytes(g.total_size_bytes)
            );
            if let Some(ts) = g.last_modified {
                if ts > 0 {
                    meta.push_str(&format!(" · changed {}", fmt::day(ts)));
                }
            }
            let mut backup = false;
            Row::new(&g.name)
                .emphasis()
                .icon(Icon::Folder, rows::tile_neutral())
                .subtitle(&meta)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if g.backups_count > 0 {
                            ui.add(Tag::new(Icon::Check, rows::ok_text(), "Backed up"));
                        } else {
                            let c = ui.surface.secondary_color();
                            ui.add(Tag::new(Icon::Clock, c, "No backup"));
                        }
                        ui.add_enabled(!busy, |ui| {
                            if ui.add(Button::new("Back up")).clicked {
                                backup = true;
                            }
                        });
                    });
                });
            if backup {
                actions.push(Action::BackupGame { name: g.name.clone(), source_path: g.source_path.clone() });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Cloud backups

pub fn backups(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Cloud backups", |ui| {
        let busy = app.busy.is_some();
        if ui.add(Button::new("Open folder").icon(Icon::Folder)).clicked {
            actions.push(Action::OpenFolder);
        }
        ui.add_enabled(!busy, |ui| {
            if ui.add(Button::new("Back up all games").icon(Icon::Download).prominent()).clicked {
                actions.push(Action::BackupAll);
            }
        });
    });
    if let Some(b) = &app.busy {
        rows::busy_line(ui, &b.label());
    }

    let groups: Vec<(String, Vec<Backup>)> = match &app.backups {
        Load::Ready(g) => sorted_groups(g),
        Load::Loading => {
            loading_card(ui, "Reading your backup folder…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read your backups", e, actions);
            return;
        }
    };
    let status = app.status.ready().cloned();

    if groups.is_empty() {
        if let Some(st) = &status {
            if !st.backup_dir_accessible {
                let body = format!(
                    "Sager can't open or create {}. If this is your Google Drive folder, start Google Drive; otherwise pick another folder in Settings.",
                    st.backup_dir
                );
                if rows::message_card(ui, Icon::Warning, rows::tile_warn(), "The backup folder isn't available", &body, Some(("Open Settings", false))) {
                    actions.push(Action::Go(Page::Settings));
                }
                return;
            }
        }
        let dir = status.as_ref().map(|s| s.backup_dir.clone()).unwrap_or_else(|| "your backup folder".to_string());
        let body = format!(
            "Backups are zip files kept in {dir}. Back up all games to make the first one. After that Sager only stores what changed, so later runs are quick."
        );
        if rows::message_card(ui, Icon::Layers, rows::tile_neutral(), "No backups yet", &body, Some(("Back up all games", true))) {
            actions.push(Action::BackupAll);
        }
        return;
    }

    let total_backups: usize = groups.iter().map(|(_, l)| l.len()).sum();
    let total_bytes: u64 = groups.iter().flat_map(|(_, l)| l.iter()).map(|b| b.size_bytes).sum();
    let where_ = status.as_ref().map(|s| s.backup_dir.as_str()).unwrap_or("the backup folder");
    rows::page_note(
        ui,
        &format!(
            "{} · {} in {}",
            fmt::count(groups.len(), "game", "games"),
            fmt::count(total_backups, "backup", "backups") .to_string() + &format!(" · {}", fmt::bytes(total_bytes)),
            where_
        ),
    );

    let busy = app.busy.is_some();
    section(ui, "Backups by game", |ui| {
        ui.spacing = 4.0;
        for (gi, (game, list)) in groups.iter().enumerate() {
            if gi > 0 {
                ui.separator();
            }
            let open = app.expanded.contains(game);
            let newest = list.first().map(|b| backup_when(b)).unwrap_or_default();
            let sub = format!("{} · latest {}", fmt::count(list.len(), "backup", "backups"), newest);
            let clicked = Row::new(game)
                .emphasis()
                .icon(Icon::Layers, rows::tile_neutral())
                .subtitle(&sub)
                .clickable()
                .chevron(open)
                .show(ui, |_ui| {});
            if clicked {
                if open {
                    app.expanded.remove(game);
                } else {
                    app.expanded.insert(game.clone());
                }
            }
            if !open {
                continue;
            }
            for b in list {
                let when = backup_when(b);
                let m = b.manifest.as_ref();
                let mut restore = false;
                match m {
                    Some(m) => {
                        let meta = format!(
                            "{} · {} · saved from {}",
                            fmt::count(m.total_files, "file", "files"),
                            fmt::bytes(m.total_bytes),
                            m.original_path
                        );
                        Row::new(&when).indent(12.0).subtitle(&meta).show(ui, |ui| {
                            ui.add_enabled(!busy, |ui| {
                                if ui.add(Button::new("Restore")).clicked {
                                    restore = true;
                                }
                            });
                        });
                        if restore {
                            actions.push(Action::AskRestore(RestoreRequest {
                                game: game.clone(),
                                zip_path: b.full_path.clone(),
                                target: m.original_path.clone(),
                                when: when.clone(),
                                size: format!("{} files · {}", m.total_files, fmt::bytes(m.total_bytes)),
                            }));
                        }
                    }
                    None => {
                        Row::new(&when)
                            .indent(12.0)
                            .subtitle("This zip has no readable Sager manifest, so it can't be restored from here.")
                            .show(ui, |ui| {
                                let c = ui.surface.secondary_color();
                                ui.add(Tag::new(Icon::Warning, c, "Unreadable"));
                            });
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Achievements

pub fn achievements(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Achievements", |_ui| {});

    let list: Vec<Achievement> = match &app.achievements {
        Load::Ready(l) => l.clone(),
        Load::Loading => {
            loading_card(ui, "Reading achievement history…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read achievement history", e, actions);
            return;
        }
    };

    if list.is_empty() {
        let body = "Sager records each achievement the moment you unlock it in Steam, Goldberg or Project Lightning. Play a game with achievements enabled and it will show up here, even after Sager was closed.";
        if rows::message_card(ui, Icon::Star, rows::tile_amber(), "No achievements recorded yet", body, Some(("Check again", false))) {
            actions.push(Action::Retry);
        }
        return;
    }

    // Newest unlock first, grouped by game in the order the games first appear.
    let mut sorted: Vec<&Achievement> = list.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.unlock_time.unwrap_or(0)));
    let mut groups: Vec<(String, Vec<&Achievement>)> = Vec::new();
    for a in sorted {
        if let Some((_, items)) = groups.iter_mut().find(|(name, _)| name == &a.game_name) {
            items.push(a);
        } else {
            groups.push((a.game_name.clone(), vec![a]));
        }
    }

    rows::page_note(
        ui,
        &format!(
            "{} across {} · newest first",
            fmt::count(list.len(), "unlocked achievement", "unlocked achievements"),
            fmt::count(groups.len(), "game", "games")
        ),
    );

    let tc = ui.surface.text_color();
    for (game, items) in &groups {
        ui.card(|ui| {
            ui.spacing = 4.0;
            ui.horizontal(|ui| {
                ui.styled_text(game, TextStyle::new(ui.ctx.theme.body_size + 1.0).weight(Weight::Semibold), tc);
                ui.horizontal_right(|ui| {
                    ui.caption(&fmt::count(items.len(), "achievement", "achievements"));
                });
            });
            for a in items {
                ui.separator();
                let when = a.unlock_time.filter(|t| *t > 0).map(fmt::date).unwrap_or_default();
                let desc = a.description.trim();
                let mut row = Row::new(&a.title).icon(Icon::Star, rows::tile_amber());
                if !desc.is_empty() {
                    row = row.subtitle(desc);
                }
                row.show(ui, |ui| {
                    if !when.is_empty() {
                        ui.caption(&when);
                    }
                });
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Settings

pub fn settings(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Settings", |_ui| {});

    let Some(st) = app.status.ready().cloned() else {
        match &app.status {
            Load::Failed(e) => {
                let body = format!(
                    "{e} Close any other program using port {} or restart Sager, then try again.",
                    app.api().port
                );
                if rows::message_card(ui, Icon::Warning, rows::tile_warn(), "Can't reach Sager's engine", &body, Some(("Try again", true))) {
                    actions.push(Action::Retry);
                }
            }
            _ => loading_card(ui, "Loading settings…"),
        }
        return;
    };

    section(ui, "Automatic backups", |ui| {
        ui.spacing = 4.0;
        let mut auto = st.auto_backup_enabled;
        Row::new("Back up automatically")
            .icon(Icon::Clock, rows::tile_neutral())
            .subtitle("Save every game on a schedule while Sager is open.")
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut auto).tint(ACCENT));
            });
        if auto != st.auto_backup_enabled {
            actions.push(Action::SetAutoBackup(auto));
        }
        ui.separator();
        let mut hours = app.interval_hours;
        let sub = format!("Hours between automatic backups. Currently every {}.", fmt::interval(st.auto_backup_interval_minutes));
        Row::new("Backup interval")
            .icon(Icon::Calendar, rows::tile_neutral())
            .subtitle(&sub)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Stepper::new(&mut hours, 1..=24));
                    // The stepper is only the minus and plus buttons; say
                    // what the value is, in words.
                    let text = if hours == 1 { "1 hour".to_string() } else { format!("{hours} hours") };
                    ui.label(&text);
                });
            });
        if hours != app.interval_hours {
            app.interval_hours = hours;
            actions.push(Action::SetIntervalHours(hours));
        }
    });

    section(ui, "Achievement alerts", |ui| {
        ui.spacing = 4.0;
        let mut notif = st.notifications_enabled;
        Row::new("Windows alerts")
            .icon(Icon::Bell, rows::tile_neutral())
            .subtitle("Show a notification when an achievement unlocks.")
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut notif).tint(ACCENT));
            });
        if notif != st.notifications_enabled {
            actions.push(Action::SetNotifications(notif));
        }
        ui.separator();
        let mut sound = st.sound_enabled;
        Row::new("Achievement sound")
            .icon(Icon::Volume, rows::tile_neutral())
            .subtitle("Play the unlock chime with an alert.")
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut sound).tint(ACCENT));
            });
        if sound != st.sound_enabled {
            actions.push(Action::SetSound(sound));
        }
    });

    section(ui, "Google Drive and backup folder", |ui| {
        ui.spacing = 4.0;
        let (drive_sub, drive_tile) = if st.google_drive_running {
            ("Running. Backups in this folder sync to Drive automatically.".to_string(), rows::tile_ok())
        } else if st.google_drive_installed {
            ("Not running. New backups stay on this PC until Google Drive starts.".to_string(), rows::tile_warn())
        } else {
            ("Google Drive for desktop isn't installed. Backups are kept on this PC only.".to_string(), rows::tile_neutral())
        };
        let mut start_drive = false;
        Row::new("Google Drive").icon(Icon::Layers, drive_tile).subtitle(&drive_sub).show(ui, |ui| {
            if st.google_drive_running {
                ui.add(Tag::new(Icon::Check, rows::ok_text(), "Running"));
            } else if st.google_drive_installed {
                if ui.add(Button::new("Start Google Drive")).clicked {
                    start_drive = true;
                }
            } else {
                let c = ui.surface.secondary_color();
                ui.add(Tag::new(Icon::Info, c, "Not installed"));
            }
        });
        if start_drive {
            actions.push(Action::StartDrive);
        }

        ui.separator();
        Row::new("Backup folder")
            .icon(Icon::Folder, if st.backup_dir_accessible { rows::tile_neutral() } else { rows::tile_warn() })
            .subtitle(&st.backup_dir)
            .show(ui, |ui| {
                if st.backup_dir_accessible {
                    ui.add(Tag::new(Icon::Check, rows::ok_text(), "Writable"));
                } else {
                    ui.add(Tag::new(Icon::Warning, rows::warn_text(), "Can't write"));
                }
            });

        let current = st.backup_dir.trim().to_string();
        let edited = app.dir_edit.trim().to_string();
        let can_save = !edited.is_empty() && edited != current;
        let mut save = false;
        ui.horizontal(|ui| {
            let field_w = (ui.available_width() - 236.0).max(180.0);
            ui.add(TextEdit::new(&mut app.dir_edit).icon(Icon::Folder).hint("Folder path, for example G:\\My Drive\\SagerBackup").width(field_w));
            ui.add_enabled(can_save, |ui| {
                if ui.add(Button::new("Save folder").prominent()).clicked {
                    save = true;
                }
            });
            if ui.add(Button::new("Open folder")).clicked {
                actions.push(Action::OpenFolder);
            }
        });
        if save {
            actions.push(Action::SaveBackupDir(app.dir_edit.clone()));
        }
    });

    section(ui, "Windows", |ui| {
        ui.spacing = 4.0;
        let mut startup = st.startup_enabled;
        Row::new("Start with Windows")
            .icon(Icon::Window, rows::tile_neutral())
            .subtitle("Open Sager in the tray when you sign in.")
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut startup).tint(ACCENT));
            });
        if startup != st.startup_enabled {
            actions.push(Action::SetStartup(startup));
        }
    });

    ui.padded(vec2(4.0, 2.0), |ui| {
        let version = if st.version.is_empty() { env!("CARGO_PKG_VERSION").to_string() } else { st.version.clone() };
        rows::page_note(ui, &format!("Sager {version} · Local engine on 127.0.0.1:{}", app.api().port));
    });
}
