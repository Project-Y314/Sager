//! The five views of Sager's compact black-and-white Liquid Glass popup:
//! Home (CyberGhost-style hero), Backups (multi-source saves + restore),
//! Trophies (with real Steam achievement photos), Dual Subtitles (In Progress,
//! not started), and Settings.

use rust_glass::prelude::*;

use super::api::{Achievement, Backup, Destination, Game};
use super::rows::{self, Pill, Row, Tag};
use super::{fmt, Action, BackupsMode, Load, Page, RestoreRequest, SagerGlass, THEMES};

/// High-contrast monochrome primary pill button (white fill, pure black text)
/// so buttons pop cleanly on the obsidian glass without relying on colored accents.
pub fn white_button(ui: &mut Ui, label: &str, icon: Option<Icon>, width: Option<f32>) -> bool {
    let style = TextStyle::new(13.0).weight(Weight::Semibold);
    let text_l = ui.layout_text(label, &style);
    let iw = if icon.is_some() { 15.0 } else { 0.0 };
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let desired_w = width.unwrap_or((text_l.size.x + iw + gap + 26.0).max(76.0));
    let h = 34.0;
    let r = ui.allocate_response_min(
        vec2(desired_w, h),
        vec2(desired_w.min(90.0), h),
        Sense::Click,
    );
    let hov = ui
        .ctx
        .animate_bool(r.id.with("hv"), r.hovered, Tuning::SNAP);
    let pr = ui.ctx.animate_bool(r.id.with("pr"), r.held, Tuning::PRESS);
    if r.hovered {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
    }
    let rect = r.rect.shrink(pr * 1.5);
    let bg = Color::white(0.92 + 0.08 * hov - 0.14 * pr);
    let fg = Color::hex(0x0A0A0B);
    let mut p = ui.painter();
    p.fill(rect, Corner::Capsule, bg);
    let total = iw + gap + text_l.size.x;
    let mut x = rect.center().x - total * 0.5;
    if let Some(ic) = icon {
        p.icon(vec2(x + iw * 0.5, rect.center().y), 14.0, ic, fg);
        x += iw + gap;
    }
    p.text(vec2(x, rect.center().y - text_l.size.y * 0.5), &text_l, fg);
    r.clicked
}

fn loading_card(ui: &mut Ui, text: &str) {
    ui.card(|ui| {
        ui.horizontal(|ui| {
            ui.add(Spinner::new().size(16.0));
            let c = ui.surface.secondary_color();
            ui.styled_text(text, TextStyle::new(13.0).weight(Weight::Medium), c);
        });
    });
}

fn error_card(ui: &mut Ui, title: &str, error: &str, actions: &mut Vec<Action>) {
    let body = format!("{error} Make sure Sager is running, then try again.");
    if rows::message_card(ui, Icon::Warning, title, &body, Some(("Try again", false))) {
        actions.push(Action::Retry);
    }
}

fn dest_icon(kind: &str) -> Icon {
    match kind {
        "onedrive" | "googledrive" => Icon::Layers,
        "usb" => Icon::Flash,
        "local" => Icon::Home,
        _ => Icon::Folder,
    }
}

fn theme_toggle(ui: &mut Ui, value: &mut bool) -> Response {
    let accent = ui.ctx.theme.accent;
    ui.add(Toggle::new(value).tint(accent))
}

/// Fixed-size pagination used instead of any vertical or horizontal scrollbars.
fn pager(ui: &mut Ui, current: usize, total: usize, per_page: usize) -> Option<usize> {
    let pages = total.div_ceil(per_page).max(1);
    if pages <= 1 {
        return None;
    }
    let current = current.min(pages - 1);
    let mut next = current;
    ui.horizontal(|ui| {
        ui.spacing = 8.0;
        ui.add_enabled(current > 0, |ui| {
            if ui.add(Button::new("Previous").small()).clicked {
                next = current - 1;
            }
        });
        ui.spacer();
        ui.caption(&format!("Page {} of {pages}", current + 1));
        ui.spacer();
        ui.add_enabled(current + 1 < pages, |ui| {
            if ui.add(Button::new("Next").small()).clicked {
                next = current + 1;
            }
        });
    });
    Some(next)
}

fn page_range(current: usize, total: usize, per_page: usize) -> (usize, usize, usize) {
    let pages = total.div_ceil(per_page).max(1);
    let current = current.min(pages - 1);
    let start = current * per_page;
    let end = (start + per_page).min(total);
    (current, start, end)
}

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

fn sorted_groups(groups: &[(String, Vec<Backup>)]) -> Vec<(String, Vec<Backup>)> {
    let mut out: Vec<(String, Vec<Backup>)> = groups
        .iter()
        .map(|(name, list)| {
            let mut list = list.clone();
            list.sort_by_key(|b| std::cmp::Reverse(b.timestamp()));
            (name.clone(), list)
        })
        .collect();
    out.sort_by_key(|(_, list)| {
        std::cmp::Reverse(list.first().map(|b| b.timestamp()).unwrap_or(0))
    });
    out
}

// ---------------------------------------------------------------------------
// 1. Home — CyberGhost VPN-style hero view

pub fn home(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    let Some(st) = app.status.ready().cloned() else {
        rows::page_header(ui, "Sager", Some("Game Companion"), |_ui| {});
        match &app.status {
            Load::Failed(e) => error_card(ui, "Can't reach Sager", e, actions),
            _ => loading_card(ui, "Starting Sager…"),
        }
        return;
    };

    let enabled_sources: Vec<&Destination> = st.destinations.iter().filter(|d| d.enabled).collect();
    let ready_sources = enabled_sources.iter().filter(|d| d.writable).count();
    let busy = app.busy.is_some();
    let active = st.auto_backup_enabled && ready_sources > 0;

    // Minimal brand header + status pill (CyberGhost style).
    ui.horizontal(|ui| {
        let tc = ui.surface.text_color();
        let sc = ui.surface.secondary_color();
        ui.vertical(200.0, |ui| {
            ui.spacing = 1.0;
            ui.styled_text("Sager", TextStyle::new(20.0).weight(Weight::Bold), tc);
            let ver = if st.version.is_empty() {
                env!("CARGO_PKG_VERSION")
            } else {
                &st.version
            };
            ui.styled_text(&format!("v{ver}"), TextStyle::new(11.0), sc);
        });
        ui.horizontal_right(|ui| {
            if busy {
                ui.add(Pill::new("SYNCING").inverted());
            } else if active {
                ui.add(Pill::new("ACTIVE").inverted());
            } else {
                ui.add(Pill::new("STANDBY"));
            }
        });
    });

    ui.space(6.0);

    // Iconic big circular liquid-glass power / backup button.
    let btn_label = if busy { "SYNCING…" } else { "BACK UP NOW" };
    if rows::hero_button(ui, busy, active, btn_label) {
        actions.push(Action::BackupAll);
    }

    // Crisp one-line status summary centered underneath.
    let games_n = app.games.ready().map(|g| g.len()).unwrap_or(st.games_count);
    let ach_n = app
        .achievements
        .ready()
        .map(|a| a.len())
        .unwrap_or(st.achievements_count);
    let headline = match &app.busy {
        Some(b) => b.label(),
        None if ready_sources == 0 => "Connect a drive or enable a source to back up".to_string(),
        None if st.auto_backup_enabled => format!(
            "Auto-backup every {} · {ready_sources} {} ready",
            fmt::interval(st.auto_backup_interval_minutes),
            if ready_sources == 1 {
                "source"
            } else {
                "sources"
            }
        ),
        None => format!(
            "Manual mode · {ready_sources} {} ready",
            if ready_sources == 1 {
                "source"
            } else {
                "sources"
            }
        ),
    };
    ui.vertical(ui.available_width(), |ui| {
        ui.align = Align::Center;
        let sc = ui.surface.secondary_color();
        ui.styled_text(&headline, TextStyle::new(12.5).weight(Weight::Medium), sc);
    });

    ui.space(4.0);

    // Saving sources snapshot (OneDrive, Google Drive, USB, This PC, custom).
    section(ui, "Saving sources", |ui| {
        ui.spacing = 2.0;
        if st.destinations.is_empty() {
            let mut add = false;
            Row::new("No saving sources")
                .icon(Icon::Folder, false)
                .subtitle("Add OneDrive, a USB drive, or any folder.")
                .show(ui, |ui| {
                    if ui.add(Button::new("Add").small()).clicked {
                        add = true;
                    }
                });
            if add {
                actions.push(Action::Go(Page::Backups));
            }
        } else {
            for (i, d) in st.destinations.iter().take(4).enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let status = if !d.enabled {
                    "Off"
                } else if d.writable {
                    "Ready"
                } else {
                    "Offline"
                };
                let mut open_backups = false;
                let clicked = Row::new(&d.name)
                    .icon(dest_icon(&d.kind), d.enabled && d.writable)
                    .subtitle(&d.path)
                    .clickable()
                    .show(ui, |ui| {
                        let color = if d.enabled && d.writable {
                            rows::ink_white()
                        } else {
                            rows::ink_dim()
                        };
                        ui.add(Tag::new(
                            if d.enabled && d.writable {
                                Icon::Check
                            } else {
                                Icon::Clock
                            },
                            color,
                            status,
                        ));
                    });
                if clicked {
                    open_backups = true;
                }
                if open_backups {
                    actions.push(Action::SelectSource(Some(d.id.clone())));
                    actions.push(Action::Go(Page::Backups));
                }
            }
            if st.destinations.len() > 4 {
                ui.separator();
                if Row::new(&format!("View all {} sources", st.destinations.len()))
                    .icon(Icon::Layers, false)
                    .clickable()
                    .show(ui, |ui| {
                        let center = ui.allocate(vec2(14.0, 14.0)).center();
                        ui.painter()
                            .icon(center, 13.0, Icon::ChevronRight, rows::ink_dim());
                    })
                {
                    actions.push(Action::Go(Page::Backups));
                }
            }
        }
    });

    // Quick monochrome stat tiles side by side.
    ui.grid(2, 10.0, |ui, col| {
        ui.card(|ui| {
            ui.spacing = 4.0;
            let tc = ui.surface.text_color();
            let sc = ui.surface.secondary_color();
            if col == 0 {
                ui.styled_text(
                    &games_n.to_string(),
                    TextStyle::new(22.0).weight(Weight::Bold),
                    tc,
                );
                ui.styled_text("Game saves", TextStyle::new(11.5), sc);
                if ui.add(Button::new("Manage").small().plain()).clicked {
                    actions.push(Action::Go(Page::Backups));
                }
            } else {
                ui.styled_text(
                    &ach_n.to_string(),
                    TextStyle::new(22.0).weight(Weight::Bold),
                    tc,
                );
                ui.styled_text("Achievements", TextStyle::new(11.5), sc);
                if ui.add(Button::new("View").small().plain()).clicked {
                    actions.push(Action::Go(Page::Achievements));
                }
            }
        });
    });

    // Dual Subtitles teaser row — clearly labeled In Progress, not started.
    ui.card(|ui| {
        if Row::new("Dual Subtitles")
            .icon(Icon::Window, false)
            .subtitle("Planned · not started yet")
            .clickable()
            .show(ui, |ui| {
                ui.add(Pill::new("IN PROGRESS"));
            })
        {
            actions.push(Action::Go(Page::Subtitles));
        }
    });
}

// ---------------------------------------------------------------------------
// 2. Backups — Multi-source destinations + Restore + Games

pub fn backups(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    let busy = app.busy.is_some();
    rows::page_header(ui, "Backups", Some("Clouds, USB drives & saves"), |ui| {
        ui.add_enabled(!busy, |ui| {
            if white_button(ui, "Back up all", Some(Icon::Download), None) {
                actions.push(Action::BackupAll);
            }
        });
    });
    if let Some(b) = &app.busy {
        rows::busy_line(ui, &b.label());
    }

    ui.horizontal(|ui| {
        ui.spacing = 8.0;
        for (mode, label) in [
            (BackupsMode::Sources, "Sources"),
            (BackupsMode::Saves, "Saves"),
            (BackupsMode::Games, "Games"),
        ] {
            if app.backups_mode == mode {
                let _ = white_button(ui, label, None, Some(116.0));
            } else if ui.add(Button::new(label).width(116.0)).clicked {
                app.backups_mode = mode;
            }
        }
    });

    let destinations: Vec<Destination> = app
        .status
        .ready()
        .map(|s| s.destinations.clone())
        .unwrap_or_default();
    match app.backups_mode {
        BackupsMode::Sources => backup_sources(app, ui, actions, &destinations),
        BackupsMode::Saves => saved_backups(app, ui, actions, &destinations),
        BackupsMode::Games => game_saves(app, ui, actions, &destinations),
    }
}

fn backup_sources(
    app: &mut SagerGlass,
    ui: &mut Ui,
    actions: &mut Vec<Action>,
    destinations: &[Destination],
) {
    let busy = app.busy.is_some();
    section(ui, "Saving sources", |ui| {
        ui.spacing = 4.0;
        if destinations.is_empty() {
            ui.caption("No saving sources yet. Add OneDrive, a USB drive, or any folder below.");
        } else {
            const PER_PAGE: usize = 4;
            let (_, start, end) = page_range(app.source_page, destinations.len(), PER_PAGE);
            for d in &destinations[start..end] {
                let mut meta = d.path.clone();
                if d.achievements_backed_up {
                    meta.push_str(" · trophies saved");
                }
                let state = if !d.writable {
                    "Offline"
                } else if d.backups_count > 0 {
                    "Has backups"
                } else {
                    "Ready"
                };
                let mut enabled = d.enabled;
                let mut sync_here = false;
                let mut open_here = false;
                let mut remove_here = false;
                let mut ach_toggle = d.achievements;

                Row::new(&d.name)
                    .emphasis()
                    .icon(dest_icon(&d.kind), d.enabled && d.writable)
                    .subtitle(&meta)
                    .show(ui, |ui| {
                        theme_toggle(ui, &mut enabled);
                    });
                if enabled != d.enabled {
                    actions.push(Action::ToggleSource {
                        id: d.id.clone(),
                        enabled,
                    });
                }

                ui.horizontal(|ui| {
                    ui.spacing = 6.0;
                    ui.add(Tag::new(
                        if d.writable {
                            Icon::Check
                        } else {
                            Icon::Warning
                        },
                        if d.writable {
                            rows::ink_soft()
                        } else {
                            rows::ink_dim()
                        },
                        state,
                    ));
                    ui.spacer();
                    if ui.add(Checkbox::new(&mut ach_toggle, "Trophies")).changed() {
                        actions.push(Action::ToggleSourceAchievements {
                            id: d.id.clone(),
                            achievements: ach_toggle,
                        });
                    }
                    ui.add_enabled(!busy && d.writable, |ui| {
                        if ui.add(Button::new("Save").small()).clicked {
                            sync_here = true;
                        }
                    });
                    if ui
                        .add(Button::icon_only(Icon::Folder).small())
                        .on_hover_text(ui, "Open folder")
                        .clicked
                    {
                        open_here = true;
                    }
                    if d.kind != "local"
                        && ui
                            .add(Button::icon_only(Icon::Trash).small())
                            .on_hover_text(ui, "Remove source")
                            .clicked
                    {
                        remove_here = true;
                    }
                });
                if sync_here {
                    actions.push(Action::BackupSource(d.id.clone()));
                }
                if open_here {
                    actions.push(Action::OpenSource(d.id.clone()));
                }
                if remove_here {
                    actions.push(Action::RemoveSource(d.id.clone()));
                }
                ui.separator();
            }
            if let Some(page) = pager(ui, app.source_page, destinations.len(), PER_PAGE) {
                app.source_page = page;
            }
        }

        ui.horizontal(|ui| {
            ui.spacing = 6.0;
            if ui
                .add(Button::new("Browse folder…").icon(Icon::Plus).small())
                .clicked
            {
                actions.push(Action::BrowseNewSource);
            }
            if ui
                .add(Button::new("Scan drives").icon(Icon::Flash).small())
                .clicked
            {
                actions.push(Action::RefreshSources);
            }
        });
        let can_add = !app.new_source_path.trim().is_empty();
        ui.horizontal(|ui| {
            let field_w = (ui.available_width() - 68.0).max(140.0);
            ui.add(
                TextEdit::new(&mut app.new_source_path)
                    .icon(Icon::Folder)
                    .hint(r"Or paste path (e.g. E:\SagerBackups)")
                    .width(field_w),
            );
            ui.add_enabled(can_add, |ui| {
                if ui.add(Button::new("Add").small()).clicked {
                    actions.push(Action::AddSource(app.new_source_path.clone()));
                }
            });
        });
    });
}

fn selected_destination<'a>(
    app: &SagerGlass,
    destinations: &'a [Destination],
) -> Option<&'a Destination> {
    app.selected_source
        .as_deref()
        .and_then(|id| destinations.iter().find(|d| d.id == id))
        .or_else(|| destinations.first())
}

fn saved_backups(
    app: &mut SagerGlass,
    ui: &mut Ui,
    actions: &mut Vec<Action>,
    destinations: &[Destination],
) {
    let busy = app.busy.is_some();
    if let Some(dest) = selected_destination(app, destinations) {
        let mut change = false;
        ui.card(|ui| {
            Row::new("Backup source")
                .icon(dest_icon(&dest.kind), true)
                .subtitle(&format!("{} · {}", dest.name, dest.path))
                .show(ui, |ui| {
                    if destinations.len() > 1 && ui.add(Button::new("Change").small()).clicked {
                        change = true;
                    }
                });
        });
        if change {
            let next = destinations
                .iter()
                .position(|d| d.id == dest.id)
                .map(|i| (i + 1) % destinations.len())
                .unwrap_or(0);
            app.save_page = 0;
            actions.push(Action::SelectSource(Some(destinations[next].id.clone())));
        }
        if dest.achievements_backed_up {
            let mut restore_ach = false;
            ui.card(|ui| {
                Row::new("Achievement backup found")
                    .icon(Icon::Star, true)
                    .subtitle(&format!("Saved in {}", dest.name))
                    .show(ui, |ui| {
                        ui.add_enabled(!busy, |ui| {
                            if ui.add(Button::new("Restore").small()).clicked {
                                restore_ach = true;
                            }
                        });
                    });
            });
            if restore_ach {
                actions.push(Action::RestoreAchievements(Some(dest.id.clone())));
            }
        }
    }

    let groups: Vec<(String, Vec<Backup>)> = match &app.backups {
        Load::Ready(g) => sorted_groups(g),
        Load::Loading => {
            loading_card(ui, "Reading backups…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read backups", e, actions);
            return;
        }
    };
    if groups.is_empty() {
        if rows::message_card(
            ui,
            Icon::Layers,
            "No backups in this source yet",
            "Run Back up all or Save on a source to copy your game saves and achievements.",
            Some(("Back up now", false)),
        ) {
            actions.push(Action::BackupAll);
        }
        return;
    }

    let mut entries: Vec<(&String, &Backup)> = groups
        .iter()
        .flat_map(|(game, list)| list.iter().map(move |b| (game, b)))
        .collect();
    entries.sort_by_key(|(_, b)| std::cmp::Reverse(b.timestamp()));
    const PER_PAGE: usize = 6;
    let (_, start, end) = page_range(app.save_page, entries.len(), PER_PAGE);
    section(ui, "Saved backups", |ui| {
        ui.spacing = 3.0;
        for (game, b) in &entries[start..end] {
            let when = backup_when(b);
            if let Some(m) = &b.manifest {
                let meta = format!(
                    "{} · {} · {}",
                    game,
                    fmt::count(m.total_files, "file", "files"),
                    fmt::bytes(m.total_bytes)
                );
                let mut restore = false;
                Row::new(&when).subtitle(&meta).show(ui, |ui| {
                    ui.add_enabled(!busy, |ui| {
                        if ui.add(Button::new("Restore").small()).clicked {
                            restore = true;
                        }
                    });
                });
                if restore {
                    actions.push(Action::AskRestore(RestoreRequest {
                        game: (*game).clone(),
                        zip_path: b.full_path.clone(),
                        target: m.original_path.clone(),
                        when,
                        size: meta,
                    }));
                }
            } else {
                Row::new(&when)
                    .subtitle(&format!("{game} · no readable manifest"))
                    .show(ui, |ui| {
                        ui.add(Tag::new(Icon::Warning, rows::ink_dim(), "Unreadable"));
                    });
            }
            ui.separator();
        }
        if let Some(page) = pager(ui, app.save_page, entries.len(), PER_PAGE) {
            app.save_page = page;
        }
    });
}

fn game_saves(
    app: &mut SagerGlass,
    ui: &mut Ui,
    actions: &mut Vec<Action>,
    destinations: &[Destination],
) {
    let games_list: Vec<Game> = match &app.games {
        Load::Ready(list) => list.clone(),
        Load::Loading => {
            loading_card(ui, "Looking for game saves…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read game saves", e, actions);
            return;
        }
    };
    let query = app.games_query.trim().to_lowercase();
    let shown: Vec<Game> = games_list
        .iter()
        .filter(|g| query.is_empty() || g.name.to_lowercase().contains(&query))
        .cloned()
        .collect();
    let target_id = selected_destination(app, destinations).map(|d| d.id.clone());
    let busy = app.busy.is_some();

    ui.add(
        TextEdit::new(&mut app.games_query)
            .search()
            .hint("Filter games")
            .width(ui.available_width()),
    );
    if shown.is_empty() {
        if rows::message_card(
            ui,
            Icon::Folder,
            "No matching game saves",
            "Start a game once so it creates a save folder, or clear the filter.",
            Some(("Clear filter", false)),
        ) {
            app.games_query.clear();
            app.game_page = 0;
        }
        return;
    }

    const PER_PAGE: usize = 6;
    let (_, start, end) = page_range(app.game_page, shown.len(), PER_PAGE);
    section(ui, &format!("Games on this PC ({})", shown.len()), |ui| {
        ui.spacing = 3.0;
        for g in &shown[start..end] {
            let meta = format!(
                "{} · {} · {}",
                g.save_category,
                fmt::count(g.files_count, "file", "files"),
                fmt::bytes(g.total_size_bytes)
            );
            let mut do_backup = false;
            Row::new(&g.name).subtitle(&meta).show(ui, |ui| {
                ui.add_enabled(!busy, |ui| {
                    if ui.add(Button::new("Save").small()).clicked {
                        do_backup = true;
                    }
                });
            });
            if do_backup {
                actions.push(Action::BackupGame {
                    name: g.name.clone(),
                    source_path: g.source_path.clone(),
                    destination_id: target_id.clone(),
                });
            }
            ui.separator();
        }
        if let Some(page) = pager(ui, app.game_page, shown.len(), PER_PAGE) {
            app.game_page = page;
        }
    });
}

// ---------------------------------------------------------------------------
// 3. Achievements — Real Steam achievement photos

pub fn achievements(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Trophies", Some("Steam photos & unlocks"), |ui| {
        if ui
            .add(Button::new("Preview").icon(Icon::Bell).small())
            .on_hover_text(ui, "Show a mid-game popup")
            .clicked
        {
            actions.push(Action::PreviewPopup);
        }
    });

    let list: Vec<Achievement> = match &app.achievements {
        Load::Ready(l) => l.clone(),
        Load::Loading => {
            loading_card(ui, "Loading achievements…");
            return;
        }
        Load::Failed(e) => {
            error_card(ui, "Couldn't read achievements", e, actions);
            return;
        }
    };
    if list.is_empty() {
        if rows::message_card(
            ui,
            Icon::Star,
            "No achievements yet",
            "Play a game with achievements enabled. When one unlocks, Sager pops up its Steam photo mid-game and saves it here.",
            Some(("Check again", false)),
        ) {
            actions.push(Action::Retry);
        }
        return;
    }

    let mut sorted: Vec<Achievement> = list;
    sorted.sort_by_key(|a| std::cmp::Reverse(a.unlock_time.unwrap_or(0)));
    const PER_PAGE: usize = 7;
    let (_, start, end) = page_range(app.achievement_page, sorted.len(), PER_PAGE);
    let sc = ui.surface.secondary_color();
    ui.styled_text(
        &format!(
            "{} unlocked · newest first",
            fmt::count(sorted.len(), "achievement", "achievements")
        ),
        TextStyle::new(12.0),
        sc,
    );

    ui.card(|ui| {
        ui.spacing = 3.0;
        for a in &sorted[start..end] {
            app.ensure_photo(a, ui.ctx);
            let photo = app.photo_for(a);
            let when = a
                .unlock_time
                .filter(|t| *t > 0)
                .map(fmt::date)
                .unwrap_or_default();
            let desc = a.description.trim();
            let subtitle = if desc.is_empty() {
                a.game_name.clone()
            } else {
                format!("{} · {}", a.game_name, desc)
            };
            let mut row = Row::new(&a.title).emphasis().subtitle(&subtitle);
            row = if photo.is_some() {
                row.photo(photo)
            } else {
                row.icon(Icon::Star, false)
            };
            row.show(ui, |ui| {
                if !when.is_empty() {
                    ui.caption(&when);
                }
            });
            ui.separator();
        }
        if let Some(page) = pager(ui, app.achievement_page, sorted.len(), PER_PAGE) {
            app.achievement_page = page;
        }
    });
}

// ---------------------------------------------------------------------------
// 4. Dual Subtitles — In Progress (NOT started)

pub fn subtitles(_app: &mut SagerGlass, ui: &mut Ui, _actions: &mut Vec<Action>) {
    rows::page_header(ui, "Dual Subtitles", Some("Planned feature"), |ui| {
        ui.add(Pill::new("IN PROGRESS").inverted());
    });

    ui.space(6.0);

    ui.card(|ui| {
        ui.spacing = 12.0;
        let tc = ui.surface.text_color();
        let sc = ui.surface.secondary_color();

        ui.horizontal(|ui| {
            let r = ui.allocate(vec2(40.0, 40.0));
            let c = r.center();
            let b = Rect::from_center_size(c, Vec2::splat(40.0));
            ui.painter().fill(b, Corner::Radius(12.0), rows::tile_dark());
            ui.painter().stroke(b, Corner::Radius(12.0), 1.0, Color::white(0.24));
            ui.painter().icon(c, 20.0, Icon::Window, Color::WHITE);
            let w = (ui.available_width() - 10.0).max(120.0);
            ui.vertical(w, |ui| {
                ui.spacing = 3.0;
                ui.styled_text("In Progress", TextStyle::new(16.0).weight(Weight::Bold), tc);
                ui.styled_text("Not started yet", TextStyle::new(12.0), sc);
            });
        });

        ui.separator();

        ui.styled_text(
            "This section is reserved for dual subtitles. Work has not started yet, and nothing runs in the background.",
            TextStyle::new(13.0).wrap(ui.available_width()),
            sc,
        );
    });
}

// ---------------------------------------------------------------------------
// 5. Settings — Minimal & direct

pub fn settings(app: &mut SagerGlass, ui: &mut Ui, actions: &mut Vec<Action>) {
    rows::page_header(ui, "Settings", Some("Keep it simple"), |_ui| {});

    let Some(st) = app.status.ready().cloned() else {
        match &app.status {
            Load::Failed(e) => error_card(ui, "Can't reach Sager", e, actions),
            _ => loading_card(ui, "Loading settings…"),
        }
        return;
    };

    section(ui, "Appearance", |ui| {
        ui.spacing = 5.0;
        Row::new("Display font")
            .icon(Icon::Window, false)
            .subtitle("Bahnschrift · compact gaming typography")
            .show(ui, |_ui| {});
        ui.separator();
        Row::new("Color theme")
            .icon(Icon::Star, false)
            .subtitle("Applied instantly and saved on this PC.")
            .show(ui, |_ui| {});
        for chunk in THEMES.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing = 6.0;
                for theme in chunk {
                    if st.theme == theme.id {
                        let _ = white_button(ui, theme.name, None, Some(126.0));
                    } else if ui.add(Button::new(theme.name).small().width(126.0)).clicked {
                        actions.push(Action::SetTheme(theme.id.to_string()));
                    }
                }
            });
        }
    });

    section(ui, "Backups", |ui| {
        ui.spacing = 4.0;
        let mut auto = st.auto_backup_enabled;
        Row::new("Auto-backup")
            .icon(Icon::Clock, false)
            .subtitle("Back up to enabled sources automatically.")
            .show(ui, |ui| {
                theme_toggle(ui, &mut auto);
            });
        if auto != st.auto_backup_enabled {
            actions.push(Action::SetAutoBackup(auto));
        }
        ui.separator();
        let mut hours = app.interval_hours;
        Row::new("Frequency")
            .icon(Icon::Calendar, false)
            .subtitle(&format!(
                "Every {}",
                fmt::interval(st.auto_backup_interval_minutes)
            ))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Stepper::new(&mut hours, 1..=24));
                    ui.caption(&format!("{hours}h"));
                });
            });
        if hours != app.interval_hours {
            app.interval_hours = hours;
            actions.push(Action::SetIntervalHours(hours));
        }
    });

    section(ui, "Mid-game achievements", |ui| {
        ui.spacing = 4.0;
        let mut notif = st.notifications_enabled;
        Row::new("In-game popup")
            .icon(Icon::Bell, false)
            .subtitle("Float over games with the Steam photo.")
            .show(ui, |ui| {
                theme_toggle(ui, &mut notif);
            });
        if notif != st.notifications_enabled {
            actions.push(Action::SetNotifications(notif));
        }
        ui.separator();
        let mut sound = st.sound_enabled;
        Row::new("Unlock chime")
            .icon(Icon::Volume, false)
            .subtitle("Play the Steam unlock sound.")
            .show(ui, |ui| {
                theme_toggle(ui, &mut sound);
            });
        if sound != st.sound_enabled {
            actions.push(Action::SetSound(sound));
        }
        ui.separator();
        let mut preview = false;
        Row::new("Test popup")
            .icon(Icon::Eye, false)
            .subtitle("Verify mid-game toast and photo.")
            .show(ui, |ui| {
                if ui.add(Button::new("Preview").small()).clicked {
                    preview = true;
                }
            });
        if preview {
            actions.push(Action::PreviewPopup);
        }
    });

    section(ui, "System", |ui| {
        ui.spacing = 4.0;
        let mut startup = st.startup_enabled;
        Row::new("Start with Windows")
            .icon(Icon::Window, false)
            .subtitle("Stay ready silently in the toolbar tray.")
            .show(ui, |ui| {
                theme_toggle(ui, &mut startup);
            });
        if startup != st.startup_enabled {
            actions.push(Action::SetStartup(startup));
        }
        if st.google_drive_installed && !st.google_drive_running {
            ui.separator();
            let mut start_drive = false;
            Row::new("Google Drive")
                .icon(Icon::Layers, false)
                .subtitle("Installed but not running.")
                .show(ui, |ui| {
                    if ui.add(Button::new("Start").small()).clicked {
                        start_drive = true;
                    }
                });
            if start_drive {
                actions.push(Action::StartDrive);
            }
        }
    });
}
