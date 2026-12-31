//! Monochrome black-and-white scene behind the glass, plus the window icon.
//! Liquid Glass needs luminance contrast behind it to visibly refract and catch
//! specular edges; this stays strictly black, charcoal, silver and white.

use rust_glass::{ImageId, WindowIcon};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 960;

pub struct Backdrop {
    image: Option<ImageId>,
    aspect: f32,
    theme: String,
}

impl Backdrop {
    pub fn new() -> Self {
        Self {
            image: None,
            aspect: WIDTH as f32 / HEIGHT as f32,
            theme: "graphite".to_string(),
        }
    }

    pub fn set_theme(&mut self, id: &str) {
        if self.theme != id {
            self.theme = id.to_string();
            self.image = None;
        }
    }

    pub fn images_lost(&mut self) {
        self.image = None;
    }

    /// Draws the monochrome scene slightly beyond the window bounds so glass
    /// near the edges always has pixels to refract.
    pub fn draw(&mut self, ctx: &mut rust_glass::Context) {
        if self.image.is_none() {
            let pixels = render(WIDTH, HEIGHT, super::palette(&self.theme).glow);
            self.image = Some(ctx.add_image(WIDTH, HEIGHT, pixels));
        }
        let Some(image) = self.image else { return };
        let size = ctx.screen.size();
        let aspect = size.x / size.y.max(1.0);
        let (u, v) = if aspect > self.aspect {
            (1.0, self.aspect / aspect)
        } else {
            (aspect / self.aspect, 1.0)
        };
        let uv =
            rust_glass::Rect::from_center_size(rust_glass::vec2(0.5, 0.5), rust_glass::vec2(u, v));
        let border = rust_glass::vec2(64.0, 64.0);
        let rect = rust_glass::Rect {
            min: ctx.screen.min,
            max: ctx.screen.max + border,
        };
        let grow = rust_glass::vec2(
            uv.width() * border.x / size.x.max(1.0),
            uv.height() * border.y / size.y.max(1.0),
        );
        let uv = rust_glass::Rect {
            min: uv.min,
            max: uv.max + grow,
        };
        ctx.background()
            .image(rect, 0.0, image, uv, rust_glass::Color::WHITE);
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFF) as f32 / 255.0 - 0.5
}

/// Strictly monochrome luminance field: obsidian base with soft silver/white
/// planes and an orbital halo behind the center hero button.
fn shade(u: f32, v: f32, x: u32, y: u32, glow: [f32; 3]) -> [u8; 3] {
    // Deep matte black-charcoal base, subtly lighter at top.
    let mut lum = 0.032 + 0.024 * (1.0 - v);

    // Broad luminous silver pools so glass panels and cards visibly refract.
    const POOLS: [(f32, f32, f32, f32); 4] = [
        (0.50, 0.28, 0.36, 0.16), // soft halo behind the hero circle button
        (0.10, 0.06, 0.42, 0.14), // upper-left rim sheen
        (0.92, 0.58, 0.38, 0.12), // mid-right edge light
        (0.48, 0.96, 0.44, 0.18), // bottom tab bar refraction source
    ];
    for (cx, cy, spread, strength) in POOLS {
        let dx = (u - cx) / spread;
        let dy = (v - cy) / spread;
        let fall = (-(dx * dx + dy * dy) * 1.9).exp();
        lum += strength * fall;
    }

    // Crisp faint architectural diagonal glass ribbon.
    let diag = ((u * 0.85 + v * 0.42) - 0.62).abs();
    lum += 0.065 * (-(diag * diag) * 32.0).exp();

    // Subtle concentric ring echo around the hero button zone.
    let aspect = HEIGHT as f32 / WIDTH as f32;
    let rx = u - 0.5;
    let ry = (v - 0.29) * aspect;
    let r = (rx * rx + ry * ry).sqrt();
    let ring = ((r - 0.33).abs() / 0.012).clamp(0.0, 1.0);
    lum += (1.0 - smooth(ring)) * 0.06;

    // Gentle vignette.
    let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
    let vig = 1.0 - 0.34 * smooth((d - 0.30) / 0.52);

    // Fine dithering prevents 8-bit gradient banding.
    let noise = hash(x, y) * 1.8;
    let value = lum * vig * 255.0 + noise;
    [
        (value * glow[0]).round().clamp(0.0, 255.0) as u8,
        (value * glow[1]).round().clamp(0.0, 255.0) as u8,
        (value * glow[2]).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn render(width: u32, height: u32, glow: [f32; 3]) -> Vec<u8> {
    let mut out = vec![0u8; (width * height * 4) as usize];
    let n = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows = (height as usize).div_ceil(n);
    std::thread::scope(|s| {
        for (i, chunk) in out.chunks_mut(rows * width as usize * 4).enumerate() {
            s.spawn(move || {
                for (j, px) in chunk.chunks_exact_mut(4).enumerate() {
                    let y = (i * rows) as u32 + (j as u32 / width);
                    let x = j as u32 % width;
                    let g = shade(
                        x as f32 / width as f32,
                        y as f32 / height as f32,
                        x,
                        y,
                        glow,
                    );
                    px[0] = g[0];
                    px[1] = g[1];
                    px[2] = g[2];
                    px[3] = 255;
                }
            });
        }
    });
    out
}

// ---------------------------------------------------------------------------
// Window icon: white glyph on a black rounded square.

fn sd_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32) -> f32 {
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0)
}

fn sd_round_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    sd_box(px, py, cx, cy, hx - r, hy - r) - r
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

fn glyph_sdf(x: f32, y: f32) -> f32 {
    let top = sd_box(x, y, 100.0, 57.0, 40.0, 23.0);
    let round = sd_circle(x, y, 100.0, 80.0, 40.0);
    let shield = top.min(round);
    let stem = sd_box(x, y, 100.0, 132.0, 7.0, 16.0);
    let base = sd_round_box(x, y, 100.0, 152.0, 34.0, 6.0, 2.0);
    shield.min(stem).min(base)
}

pub fn icon_rgba(size: u32) -> Vec<u8> {
    let n = size.max(1);
    let scale = n as f32 / 200.0;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let px = (x as f32 + 0.5) / scale;
            let py = (y as f32 + 0.5) / scale;
            let bg = sd_round_box(px, py, 100.0, 100.0, 100.0, 100.0, 44.0) * scale;
            let alpha = (0.5 - bg).clamp(0.0, 1.0);
            let gx = (px - 100.0) / 0.9 + 100.0;
            let gy = (py - 96.0) / 0.9 + 96.0;
            let glyph = glyph_sdf(gx, gy) * 0.9 * scale;
            let white = ((0.5 - glyph).clamp(0.0, 1.0) * alpha * 255.0).round() as u8;
            let i = ((y * n + x) * 4) as usize;
            rgba[i] = white;
            rgba[i + 1] = white;
            rgba[i + 2] = white;
            rgba[i + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba
}

pub fn window_icon() -> WindowIcon {
    WindowIcon {
        width: 64,
        height: 64,
        rgba: icon_rgba(64),
    }
}
