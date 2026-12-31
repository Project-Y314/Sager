//! Monochrome black-and-white building blocks shared across the glass popup.

use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;

/// Pure monochrome palette — black, silver, and white glass only.
pub fn ink_white() -> Color {
    Color::WHITE
}
pub fn ink_soft() -> Color {
    Color::gray(0.82)
}
pub fn ink_dim() -> Color {
    Color::gray(0.56)
}
pub fn tile_dark() -> Color {
    Color::gray(0.18)
}
pub fn tile_light() -> Color {
    Color::WHITE
}

/// Top compact header for each popup screen.
pub fn page_header(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    trailing: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        let tc = ui.surface.text_color();
        let sc = ui.surface.secondary_color();
        let text_w = (ui.available_width() - 120.0).max(120.0);
        ui.vertical(text_w, |ui| {
            ui.spacing = 2.0;
            ui.styled_text(title, TextStyle::new(22.0).weight(Weight::Bold), tc);
            if let Some(sub) = subtitle {
                ui.styled_text(sub, TextStyle::new(12.0).truncate(text_w), sc);
            }
        });
        ui.horizontal_right(|ui| {
            ui.horizontal(|ui| {
                ui.spacing = 6.0;
                trailing(ui);
            });
        });
    });
}

/// Minimal monochrome pill badge (e.g. "IN PROGRESS", "READY", "OFFLINE").
pub struct Pill<'a> {
    text: &'a str,
    inverted: bool,
}

impl<'a> Pill<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            inverted: false,
        }
    }
    pub fn inverted(mut self) -> Self {
        self.inverted = true;
        self
    }
}

impl Widget for Pill<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let style = TextStyle::new(10.5).weight(Weight::Semibold);
        let layout = ui.layout_text(self.text, &style);
        let size = layout.size + vec2(16.0, 8.0);
        let mut r = ui.allocate_response(size, Sense::Hover);
        let (bg, fg, border) = if self.inverted {
            (Color::WHITE, Color::hex(0x0B0B0C), Color::WHITE)
        } else {
            (Color::white(0.08), Color::gray(0.86), Color::white(0.22))
        };
        let mut p = ui.painter();
        p.fill(r.rect, Corner::Capsule, bg);
        p.stroke(r.rect, Corner::Capsule, 1.0, border);
        p.text_centered(r.rect, &layout, fg, 1.0);
        r.hovered = false;
        r
    }
}

/// Small monochrome status tag (icon + label).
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
        let style = TextStyle::new(11.5).weight(Weight::Medium);
        let layout = ui.layout_text(self.text, &style);
        let size = vec2(13.0 + 5.0 + layout.size.x, layout.size.y.max(16.0));
        let mut r = ui.allocate_response(size, Sense::Hover);
        let cy = r.rect.center().y;
        let mut p = ui.painter();
        p.icon(vec2(r.rect.min.x + 6.5, cy), 13.0, self.icon, self.color);
        p.text(
            vec2(r.rect.min.x + 18.0, cy - layout.size.y * 0.5),
            &layout,
            self.color,
        );
        r.hovered = false;
        r
    }
}

/// The CyberGhost VPN-inspired big circular liquid-glass power / backup button.
pub fn hero_button(ui: &mut Ui, busy: bool, active: bool, status_label: &str) -> bool {
    let total_w = ui.available_width();
    let diam = 136.0;
    let ring = diam + 22.0;
    let area = ui.allocate(vec2(total_w, ring + 6.0));
    let center = area.center();
    let btn_rect = Rect::from_center_size(center, Vec2::splat(diam));
    let outer_rect = Rect::from_center_size(center, Vec2::splat(ring));

    let id = ui.next_id();
    let r = ui.interact(id, btn_rect, Sense::Click);
    let hover = ui.ctx.animate_bool(id.with("hv"), r.hovered, Tuning::SNAP);
    let press = ui.ctx.animate_bool(id.with("pr"), r.held, Tuning::PRESS);
    if r.hovered && !busy {
        ui.ctx.cursor = Cursor::Pointer;
    }

    let accent = ui.ctx.theme.accent;

    // Outer ambient glass halo ring.
    {
        let mut p = ui.painter();
        let halo_alpha = if busy {
            0.22
        } else if active {
            0.14 + 0.08 * hover
        } else {
            0.06 + 0.06 * hover
        };
        let halo = if active {
            accent.fade(halo_alpha)
        } else {
            Color::white(halo_alpha)
        };
        p.stroke(outer_rect, Corner::Capsule, 1.5, halo);
        if active && !busy {
            p.shadow(btn_rect, diam * 0.5, 28.0, accent.fade(0.10 + 0.06 * hover));
        }
    }

    // Lifted circular liquid-glass lens.
    let shrink = press * 4.0;
    let lens_rect = btn_rect.shrink(shrink);
    let mut mat = Material::CLEAR;
    mat.refraction = 26.0;
    mat.depth = 18.0;
    mat.blur = 2.0;
    let surface = ui.glass(id.with("lens"), lens_rect, Corner::Capsule, mat, true);

    let style = TextStyle::new(11.5).weight(Weight::Semibold);
    let label_layout = ui.layout_text(status_label, &style);

    // Subtle crisp inner border & white core ring.
    {
        let mut p = ui.painter();
        let rim = if busy {
            Color::white(0.55)
        } else if active {
            accent.fade(0.82 - 0.12 * press)
        } else {
            Color::white(0.32 + 0.15 * hover)
        };
        p.stroke(lens_rect, Corner::Capsule, 1.5, rim);

        let icon_color = if busy {
            Color::WHITE
        } else if active {
            accent
        } else {
            surface.secondary_color()
        };
        let icon = if busy {
            Icon::Clock
        } else if active {
            Icon::Check
        } else {
            Icon::Download
        };
        p.icon(vec2(center.x, center.y - 11.0), 34.0, icon, icon_color);

        p.text(
            vec2(center.x - label_layout.size.x * 0.5, center.y + 16.0),
            &label_layout,
            Color::white(if active || busy { 0.94 } else { 0.72 }),
        );
    }

    if let Some(n) = ui.access(id, Role::Button, btn_rect) {
        n.label(status_label);
    }
    ui.focus_ring(id, lens_rect, Corner::Capsule);
    r.clicked && !busy
}

/// Compact row inside a glass card: optional icon tile or Steam photo,
/// title, optional subtitle, and trailing controls.
pub struct Row<'a> {
    title: &'a str,
    subtitle: Option<&'a str>,
    icon: Option<(Icon, bool)>, // bool = inverted white tile
    photo: Option<ImageId>,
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
            photo: None,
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
    pub fn icon(mut self, icon: Icon, inverted: bool) -> Self {
        self.icon = Some((icon, inverted));
        self
    }
    pub fn photo(mut self, image: Option<ImageId>) -> Self {
        self.photo = image;
        self
    }
    pub fn clickable(mut self) -> Self {
        self.clickable = true;
        self
    }
    #[allow(dead_code)]
    pub fn chevron(mut self, open: bool) -> Self {
        self.chevron = Some(open);
        self
    }
    pub fn emphasis(mut self) -> Self {
        self.emphasis = true;
        self
    }
    #[allow(dead_code)]
    pub fn indent(mut self, amount: f32) -> Self {
        self.indent = amount;
        self
    }

    pub fn show(self, ui: &mut Ui, trailing: impl FnOnce(&mut Ui)) -> bool {
        let id = ui.next_id();
        let w = ui.available_width();
        let has_visual = self.photo.is_some() || self.icon.is_some();
        let visual_size = if self.photo.is_some() { 38.0 } else { 28.0 };
        let lead = self.indent + if has_visual { visual_size + 10.0 } else { 0.0 };
        let chev = if self.chevron.is_some() { 22.0 } else { 0.0 };
        let title_style = TextStyle::new(13.5).weight(if self.emphasis {
            Weight::Semibold
        } else {
            Weight::Medium
        });
        let sub_style = TextStyle::new(11.5);

        let measured: Vec2 = ui
            .ctx
            .try_get::<Vec2>(id.with("trail"))
            .unwrap_or(Vec2::ZERO);
        let known = measured.x > 0.0;
        let gap = if known { 10.0 } else { 0.0 };
        let text_w = (w - lead - chev - if known { measured.x } else { 0.0 } - gap).max(60.0);
        let title_l = ui.layout_text(self.title, &title_style.truncate(text_w));
        let sub_l = self
            .subtitle
            .map(|s| ui.layout_text(s, &sub_style.truncate(text_w)));
        let sub_h = sub_l.as_ref().map_or(0.0, |l| l.size.y);
        let content_h = title_l.size.y + if sub_l.is_some() { 2.0 + sub_h } else { 0.0 };
        let min_h = if self.photo.is_some() {
            50.0
        } else if self.subtitle.is_some() {
            46.0
        } else {
            40.0
        };
        let h = (content_h + 14.0).max(min_h);

        let sense = if self.clickable {
            Sense::Click
        } else {
            Sense::Hover
        };
        let r = ui.allocate_response_min(vec2(w, h), vec2((lead + 90.0 + chev).min(w), h), sense);
        let (tc, sc, fill) = (
            ui.surface.text_color(),
            ui.surface.secondary_color(),
            ui.surface.fill_color(),
        );

        if self.clickable {
            let hov = ui
                .ctx
                .animate_bool(r.id.with("hv"), r.hovered, Tuning::SNAP);
            if r.hovered {
                ui.ctx.cursor = Cursor::Pointer;
            }
            if hov > 0.002 {
                ui.painter().fill(
                    r.rect.expand2(vec2(6.0, 0.0)),
                    Corner::Radius(10.0),
                    fill.fade(hov),
                );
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
            if let Some(img) = self.photo {
                let c = vec2(
                    r.rect.min.x + self.indent + visual_size * 0.5,
                    r.rect.center().y,
                );
                let b = Rect::from_center_size(c, Vec2::splat(visual_size));
                p.image(b, 8.0, img, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE);
                p.stroke(b, Corner::Radius(8.0), 1.0, Color::white(0.24));
            } else if let Some((icon, inverted)) = self.icon {
                let c = vec2(
                    r.rect.min.x + self.indent + visual_size * 0.5,
                    r.rect.center().y,
                );
                let b = Rect::from_center_size(c, Vec2::splat(visual_size));
                let (bg, fg, border) = if inverted {
                    (tile_light(), Color::hex(0x0B0B0C), Color::white(0.9))
                } else {
                    (tile_dark(), Color::WHITE, Color::white(0.16))
                };
                p.fill(b, Corner::Radius(8.0), bg);
                p.stroke(b, Corner::Radius(8.0), 1.0, border);
                p.icon(c, 15.0, icon, fg);
            }
            p.text(vec2(text_x, top), &title_l, tc);
            if let Some(l) = &sub_l {
                p.text(vec2(text_x, top + title_l.size.y + 2.0), l, sc);
            }
            if let Some(open) = self.chevron {
                let icon = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                p.icon(vec2(r.rect.max.x - 10.0, r.rect.center().y), 14.0, icon, sc);
            }
        }
        if self.clickable {
            ui.focus_ring(r.id, r.rect, Corner::Radius(10.0));
        }

        let tr = if known {
            let top = r.rect.center().y - measured.y * 0.5;
            Rect {
                min: vec2(r.rect.max.x - chev - measured.x, top),
                max: vec2(r.rect.max.x - chev, top + measured.y),
            }
        } else {
            Rect {
                min: vec2(
                    text_x + title_l.size.x.min(text_w) + 10.0,
                    r.rect.min.y + 4.0,
                ),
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

/// Monochrome info/empty/error card with optional action button.
pub fn message_card(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    body: &str,
    action: Option<(&str, bool)>,
) -> bool {
    let mut clicked = false;
    ui.card(|ui| {
        ui.spacing = 10.0;
        let tc = ui.surface.text_color();
        let sc = ui.surface.secondary_color();
        ui.horizontal(|ui| {
            let r = ui.allocate(vec2(30.0, 30.0));
            let c = r.center();
            let b = Rect::from_center_size(c, Vec2::splat(30.0));
            ui.painter().fill(b, Corner::Radius(9.0), tile_dark());
            ui.painter()
                .stroke(b, Corner::Radius(9.0), 1.0, Color::white(0.18));
            ui.painter().icon(c, 16.0, icon, Color::WHITE);
            let text_w = (ui.available_width() - ui.spacing).max(120.0);
            ui.vertical(text_w, |ui| {
                ui.spacing = 3.0;
                ui.styled_text(title, TextStyle::new(14.0).weight(Weight::Semibold), tc);
                ui.styled_text(body, TextStyle::new(12.0).wrap(ui.available_width()), sc);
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

pub fn busy_line(ui: &mut Ui, label: &str) {
    let color = ui.surface.secondary_color();
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(15.0));
        ui.styled_text(label, TextStyle::new(12.0).weight(Weight::Medium), color);
    });
}
