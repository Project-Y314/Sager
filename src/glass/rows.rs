//! Custom rows and small building blocks shared by the pages.

use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;

/// Tiles carry no meaning in gray; only state gets color. Text colors are
/// the lighter cousins of the tiles so they stay legible on dark cards.
pub fn tile_neutral() -> Color {
    Color::gray(0.28)
}
pub fn tile_ok() -> Color {
    Color::hex(0x2a8a57)
}
pub fn tile_warn() -> Color {
    Color::hex(0xc27c2c)
}
pub fn tile_amber() -> Color {
    Color::hex(0xb9822a)
}
pub fn ok_text() -> Color {
    Color::hex(0x45c486)
}
pub fn warn_text() -> Color {
    Color::hex(0xe6a24a)
}

/// The large title of a page, on a soft shade so it reads over the scene.
pub fn page_title(ui: &mut Ui, title: &str) {
    let style = TextStyle::new(ui.ctx.theme.title_size + 4.0).weight(Weight::Bold).wrap(ui.available_width());
    let layout = ui.layout_text(title, &style);
    let rect = ui.allocate(layout.size);
    let dark = ui.surface.darkness() > 0.5;
    let shade = if dark { Color::black(0.32) } else { Color::white(0.55) };
    let color = ui.surface.text_color();
    let mut painter = ui.painter();
    painter.shadow(rect.expand2(vec2(10.0, 2.0)), 14.0, 18.0, shade);
    painter.text(rect.min, &layout, color);
}

/// The top of a page: the title on the left, the primary actions on the
/// right, on one line.
pub fn page_header(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        page_title(ui, title);
        ui.horizontal_right(|ui| {
            ui.horizontal(|ui| {
                ui.spacing = 10.0;
                actions(ui);
            });
        });
    });
}

/// A short line of secondary text under the page title.
pub fn page_note(ui: &mut Ui, text: &str) {
    let style = TextStyle::new(ui.ctx.theme.body_size - 1.0).wrap(ui.available_width());
    let color = ui.surface.secondary_color();
    ui.styled_text(text, style, color);
}

/// A labeled status: a small icon followed by text. Trailing details on rows.
pub struct Tag<'a> {
    icon: Icon,
    color: Color,
    text: &'a str,
}

impl<'a> Tag<'a> {
    pub fn new(icon: Icon, color: Color, text: &'a str) -> Self {
        Self { icon, color, text }
    }
}

impl Widget for Tag<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let style = TextStyle::new(ui.ctx.theme.body_size - 1.0).weight(Weight::Medium);
        let layout = ui.layout_text(self.text, &style);
        let size = vec2(16.0 + 6.0 + layout.size.x, layout.size.y.max(18.0));
        let mut r = ui.allocate_response(size, Sense::Hover);
        let x = r.rect.min.x;
        let cy = r.rect.center().y;
        let mut p = ui.painter();
        p.icon(vec2(x + 8.0, cy), 16.0, self.icon, self.color);
        p.text(vec2(x + 22.0, cy - layout.size.y * 0.5), &layout, self.color);
        // A plain label, not a control: nothing to click or read as a button.
        r.hovered = false;
        r
    }
}

/// A row inside a card: optional colored icon tile, a title, an optional
/// second line, and trailing controls on the right. When the trailing side is
/// too wide for the space left, controls wrap under the text.
pub struct Row<'a> {
    title: &'a str,
    subtitle: Option<&'a str>,
    icon: Option<(Icon, Color)>,
    clickable: bool,
    chevron: Option<bool>,
    emphasis: bool,
    indent: f32,
}

impl<'a> Row<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            subtitle: None,
            icon: None,
            clickable: false,
            chevron: None,
            emphasis: false,
            indent: 0.0,
        }
    }
    pub fn subtitle(mut self, text: &'a str) -> Self {
        self.subtitle = Some(text);
        self
    }
    pub fn icon(mut self, icon: Icon, color: Color) -> Self {
        self.icon = Some((icon, color));
        self
    }
    /// The whole row is a button, as for a group that folds open.
    pub fn clickable(mut self) -> Self {
        self.clickable = true;
        self
    }
    /// Draws a folding chevron at the end of the row; `open` points it down.
    pub fn chevron(mut self, open: bool) -> Self {
        self.chevron = Some(open);
        self
    }
    /// Heavier title, for the things a row is about (a game, a backup).
    pub fn emphasis(mut self) -> Self {
        self.emphasis = true;
        self
    }
    pub fn indent(mut self, amount: f32) -> Self {
        self.indent = amount;
        self
    }

    /// Draws the row and returns whether it was clicked.
    pub fn show(self, ui: &mut Ui, trailing: impl FnOnce(&mut Ui)) -> bool {
        let id = ui.next_id();
        let w = ui.available_width();
        let lead = self.indent + if self.icon.is_some() { 40.0 } else { 0.0 };
        let chev = if self.chevron.is_some() { 28.0 } else { 0.0 };
        let body = ui.ctx.theme.body_size;
        let sub_size = body - 1.0;
        let title_style = TextStyle::new(body).weight(if self.emphasis { Weight::Semibold } else { Weight::Medium });

        // The trailing side was measured last frame; until then it gets the
        // room right of the title so it can be measured.
        let measured: Vec2 = ui.ctx.try_get::<Vec2>(id.with("trail")).unwrap_or(Vec2::ZERO);
        let known = measured.x > 0.0;
        let gap = if known { 16.0 } else { 0.0 };
        let text_w = (w - lead - chev - if known { measured.x } else { 0.0 } - gap).max(64.0);
        let title_l = ui.layout_text(self.title, &title_style.truncate(text_w));
        let sub_l = self.subtitle.map(|s| ui.layout_text(s, &TextStyle::new(sub_size).truncate(text_w)));
        let sub_h = sub_l.as_ref().map_or(0.0, |l| l.size.y);
        let content_h = title_l.size.y + if sub_l.is_some() { 2.0 + sub_h } else { 0.0 };
        let h = (content_h + 22.0).max(if self.subtitle.is_some() { 52.0 } else { 48.0 });

        let sense = if self.clickable { Sense::Click } else { Sense::Hover };
        let min = vec2(lead + 150.0 + chev, h);
        let r = ui.allocate_response_min(vec2(w, h), min, sense);
        let (tc, sc, fill) = (ui.surface.text_color(), ui.surface.secondary_color(), ui.surface.fill_color());

        if self.clickable {
            let hov = ui.ctx.animate_bool(r.id.with("hv"), r.hovered, Tuning::SNAP);
            if r.hovered {
                ui.ctx.cursor = Cursor::Pointer;
            }
            if hov > 0.002 {
                ui.painter().fill(r.rect.expand2(vec2(10.0, 0.0)), Corner::Radius(10.0), fill.fade(hov));
            }
            if let Some(n) = ui.access(r.id, Role::Button, r.rect) {
                n.label(self.title);
            }
        } else if let Some(n) = ui.access(r.id, Role::Label, r.rect) {
            n.label(self.title);
        }

        let text_x = r.rect.min.x + lead;
        let top = r.rect.center().y - content_h * 0.5;
        {
            let mut p = ui.painter();
            if let Some((icon, color)) = self.icon {
                let c = vec2(r.rect.min.x + self.indent + 14.0, r.rect.center().y);
                let b = Rect::from_center_size(c, Vec2::splat(28.0));
                p.gradient(b, 8.0, color.lerp(Color::WHITE, 0.14), color, vec2(0.0, 1.0));
                p.icon(c, 17.0, icon, Color::WHITE);
            }
            p.text(vec2(text_x, top), &title_l, tc);
            if let Some(l) = &sub_l {
                p.text(vec2(text_x, top + title_l.size.y + 2.0), l, sc);
            }
            if let Some(open) = self.chevron {
                let icon = if open { Icon::ChevronDown } else { Icon::ChevronRight };
                p.icon(vec2(r.rect.max.x - 14.0, r.rect.center().y), 16.0, icon, sc);
            }
        }
        if self.clickable {
            ui.focus_ring(r.id, r.rect, Corner::Radius(10.0));
        }

        // Trailing controls, right aligned and centered on the row.
        let tr = if known {
            let top = r.rect.center().y - measured.y * 0.5;
            Rect {
                min: vec2(r.rect.max.x - chev - measured.x, top),
                max: vec2(r.rect.max.x - chev, top + measured.y),
            }
        } else {
            Rect {
                min: vec2(text_x + title_l.size.x.min(text_w) + 16.0, r.rect.min.y + 4.0),
                max: vec2(r.rect.max.x - chev, r.rect.max.y - 4.0),
            }
        };
        let ((), used) = ui.in_rect_sized(id.with("trail"), tr, trailing);
        if (used.x - measured.x).abs() > 0.5 || (used.y - measured.y).abs() > 0.5 {
            ui.ctx.set(id.with("trail"), used);
            ui.ctx.request_repaint();
        }
        r.clicked
    }
}

/// A card that says what is going on while there is nothing to list yet, or
/// when something went wrong. Returns the action if its button was pressed.
pub fn message_card(
    ui: &mut Ui,
    icon: Icon,
    color: Color,
    title: &str,
    body: &str,
    action: Option<(&str, bool)>,
) -> bool {
    let mut clicked = false;
    ui.card(|ui| {
        ui.spacing = 12.0;
        let tc = ui.surface.text_color();
        let sc = ui.surface.secondary_color();
        ui.horizontal(|ui| {
            // Icon tile, same idea as on rows so states line up with lists.
            let rect = ui.allocate(vec2(32.0, 32.0));
            let c = rect.center();
            let b = Rect::from_center_size(c, Vec2::splat(32.0));
            ui.painter().gradient(b, 9.0, color.lerp(Color::WHITE, 0.14), color, vec2(0.0, 1.0));
            ui.painter().icon(c, 19.0, icon, Color::WHITE);
            // Fit beside the icon: a column as wide as the row would wrap
            // onto the next line.
            let text_w = (ui.available_width() - ui.spacing).max(120.0);
            ui.vertical(text_w, |ui| {
                ui.spacing = 4.0;
                ui.styled_text(title, TextStyle::new(ui.ctx.theme.body_size + 1.0).weight(Weight::Semibold), tc);
                ui.styled_text(body, TextStyle::new(ui.ctx.theme.body_size - 1.0).wrap(ui.available_width()), sc);
            });
        });
        if let Some((label, primary)) = action {
            let mut button = Button::new(label);
            if primary {
                button = button.prominent();
            }
            if ui.add(button).clicked {
                clicked = true;
            }
        }
    });
    clicked
}

/// A slim busy line: spinner and what is running.
pub fn busy_line(ui: &mut Ui, label: &str) {
    let color = ui.surface.secondary_color();
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(16.0));
        let style = TextStyle::new(ui.ctx.theme.body_size - 1.0).weight(Weight::Medium);
        ui.styled_text(label, style, color);
    });
}
