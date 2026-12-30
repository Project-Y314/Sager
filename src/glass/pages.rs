//! The five views of Sager's compact black-and-white Liquid Glass popup:
//! Home (CyberGhost-style hero), Backups (multi-source saves + restore),
//! Trophies (with real Steam achievement photos), Dual Subtitles (In Progress,
//! not started), and Settings.

use rust_glass::prelude::*;

use super::api::{Achievement, Backup, Destination, Game};
use super::rows::{self, Pill, Row, Tag};
use super::{fmt, Action, Load, Page, RestoreRequest, SagerGlass};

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

fn dest_short(d: &Destination) -> String {
    match d.kind.as_str() {
        "onedrive" => "OneDrive".to_string(),
        "googledrive" => "Google Drive".to_string(),
        "usb" => d.name.clone(),
        "local" => "This PC".to_string(),
        _ => d.name.clone(),
    }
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

    let destinations: Vec<Destination> = app
        .status
        .ready()
        .map(|s| s.destinations.clone())
        .unwrap_or_default();

    // --- Saving sources management ---
    section(ui, "Saving sources", |ui| {
        ui.spacing = 4.0;
        if destinations.is_empty() {
            ui.caption(
                "No saving sources yet. Add OneDrive, a USB drive, or a custom folder below.",
            );
        } else {
            for (i, d) in destinations.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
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
                        ui.add(Toggle::new(&mut enabled).tint(rows::ink_dim()));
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
                    if d.kind != "local" {
                        if ui
                            .add(Button::icon_only(Icon::Trash).small())
                            .on_hover_text(ui, "Remove source")
                            .clicked
                        {
                            remove_here = true;
                        }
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
            }
        }

        ui.separator();

        // Add custom folder / browse USB / rescan drives.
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

    // --- Restore from any source ---
    let active_dest = app
        .selected_source
        .as_deref()
        .and_then(|id| destinations.iter().find(|d| d.id == id))
        .or_else(|| destinations.first());

    if !destinations.is_empty() {
        let mut pick_source: Option<String> = None;
        ScrollArea::horizontal()
            .id("source-chips")
            .height(36.0)
            .fade_sides(8.0, 8.0)
            .show(ui, |ui| {
                ui.spacing = 6.0;
                for d in &destinations {
                    let selected = active_dest.is_some_and(|a| a.id == d.id);
                    let label = dest_short(d);
                    if selected {
                        let _ = white_button(ui, &label, None, None);
                    } else if ui.add(Button::new(&label).small()).clicked {
                        pick_source = Some(d.id.clone());
                    }
                }
            });
        if let Some(id) = pick_source {
            actions.push(Action::SelectSource(Some(id)));
        }
    }

    if let Some(dest) = active_dest {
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
    } else {
        section(ui, "Saved backups", |ui| {
            ui.spacing = 2.0;
            for (gi, (game, list)) in groups.iter().enumerate() {
                if gi > 0 {
                    ui.separator();
                }
                let open = app.expanded.contains(game);
                let newest = list.first().map(backup_when).unwrap_or_default();
                let sub = format!(
                    "{} · {}",
                    fmt::count(list.len(), "backup", "backups"),
                    newest
                );
                if Row::new(game)
                    .emphasis()
                    .icon(Icon::Layers, false)
                    .subtitle(&sub)
                    .clickable()
                    .chevron(open)
                    .show(ui, |_ui| {})
                {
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
                    if let Some(m) = &b.manifest {
                        let meta = format!(
                            "{} · {}",
                            fmt::count(m.total_files, "file", "files"),
                            fmt::bytes(m.total_bytes)
                        );
                        let mut restore = false;
                        Row::new(&when).indent(10.0).subtitle(&meta).show(ui, |ui| {
                            ui.add_enabled(!busy, |ui| {
                                if ui.add(Button::new("Restore").small()).clicked {
                                    restore = true;
                                }
                            });
                        });
                        if restore {
                            actions.push(Action::AskRestore(RestoreRequest {
                                game: game.clone(),
                                zip_path: b.full_path.clone(),
                                target: m.original_path.clone(),
                                when,
                                size: meta,
                            }));
                        }
                    } else {
                        Row::new(&when)
                            .indent(10.0)
                            .subtitle("No manifest found")
                            .show(ui, |ui| {
                                ui.add(Tag::new(Icon::Warning, rows::ink_dim(), "Unreadable"));
                            });
                    }
                }
            }
        });
    }

    // --- Games discovered on this PC ---
    if let Load::Ready(games_list) = &app.games {
        if !games_list.is_empty() {
            let query = app.games_query.trim().to_lowercase();
            let shown: Vec<Game> = games_list
                .iter()
                .filter(|g| query.is_empty() || g.name.to_lowercase().contains(&query))
                .cloned()
                .collect();
            let target_id = active_dest.map(|d| d.id.clone());

            section(
                ui,
                &format!("Games on this PC ({})", games_list.len()),
                |ui| {
                    ui.spacing = 4.0;
                    if games_list.len() > 5 {
                        ui.add(
                            TextEdit::new(&mut app.games_query)
                                .search()
                                .hint("Filter games")
                                .width(ui.available_width()),
                        );
                    }
                    for (i, g) in shown.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        let meta = format!(
                            "{} · {}",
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
                    }
                },
            );
        }
    }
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

    let mut sorted: Vec<&Achievement> = list.iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.unlock_time.unwrap_or(0)));

    // Queue Steam photo loads newest-first; SagerGlass keeps a small worker
    // queue so large libraries do not spawn hundreds of downloads at once.
    for a in &sorted {
        app.ensure_photo(a, ui.ctx);
    }
    let mut groups: Vec<(String, Vec<&Achievement>)> = Vec::new();
    for a in sorted {
        if let Some((_, items)) = groups.iter_mut().find(|(name, _)| name == &a.game_name) {
            items.push(a);
        } else {
            groups.push((a.game_name.clone(), vec![a]));
        }
    }

    let tc = ui.surface.text_color();
    let sc = ui.surface.secondary_color();
    ui.styled_text(
        &format!(
            "{} unlocked across {}",
            fmt::count(list.len(), "achievement", "achievements"),
            fmt::count(groups.len(), "game", "games")
        ),
        TextStyle::new(12.0),
        sc,
    );

    for (game, items) in &groups {
        ui.card(|ui| {
            ui.spacing = 4.0;
            ui.horizontal(|ui| {
                ui.styled_text(game, TextStyle::new(13.5).weight(Weight::Semibold), tc);
                ui.horizontal_right(|ui| {
                    ui.caption(&format!("{}", items.len()));
                });
            });
            for a in items {
                ui.separator();
                let photo = app.photo_for(a);
                let when = a
                    .unlock_time
                    .filter(|t| *t > 0)
                    .map(fmt::date)
                    .unwrap_or_default();
                let desc = a.description.trim();
                let mut row = Row::new(&a.title).emphasis();
                if photo.is_some() {
                    row = row.photo(photo);
                } else {
                    row = row.icon(Icon::Star, false);
                }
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

    section(ui, "Backups", |ui| {
        ui.spacing = 4.0;
        let mut auto = st.auto_backup_enabled;
        Row::new("Auto-backup")
            .icon(Icon::Clock, false)
            .subtitle("Back up to enabled sources automatically.")
            .show(ui, |ui| {
                ui.add(Toggle::new(&mut auto).tint(rows::ink_dim()));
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
                ui.add(Toggle::new(&mut notif).tint(rows::ink_dim()));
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
                ui.add(Toggle::new(&mut sound).tint(rows::ink_dim()));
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
                ui.add(Toggle::new(&mut startup).tint(rows::ink_dim()));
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

    ui.vertical(ui.available_width(), |ui| {
        ui.align = Align::Center;
        let ver = if st.version.is_empty() {
            env!("CARGO_PKG_VERSION")
        } else {
            &st.version
        };
        ui.caption(&format!(
            "Sager {ver} · Local engine 127.0.0.1:{}",
            app.api().port
        ));
    });
}
