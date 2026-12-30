//! The scene behind the glass, drawn procedurally at startup, and the window
//! icon. Glass needs something with color and depth behind it to refract;
//! this is that, kept dark and calm so text on the cards stays readable.

use rust_glass::{ImageId, WindowIcon};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 600;

pub struct Backdrop {
    image: Option<ImageId>,
    aspect: f32,
}

impl Backdrop {
    pub fn new() -> Self {
        Self { image: None, aspect: WIDTH as f32 / HEIGHT as f32 }
    }

    /// Adds the scene to the GPU again after the images were lost.
    pub fn images_lost(&mut self) {
        self.image = None;
    }

    /// Draws the scene behind everything, slightly larger than the window so
    /// glass at the edges has something to bend.
    pub fn draw(&mut self, ctx: &mut rust_glass::Context) {
        if self.image.is_none() {
            let pixels = render(WIDTH, HEIGHT);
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
        let uv = rust_glass::Rect::from_center_size(rust_glass::vec2(0.5, 0.5), rust_glass::vec2(u, v));
        let border = rust_glass::vec2(64.0, 64.0);
        let rect = rust_glass::Rect { min: ctx.screen.min, max: ctx.screen.max + border };
        let grow = rust_glass::vec2(uv.width() * border.x / size.x.max(1.0), uv.height() * border.y / size.y.max(1.0));
        let uv = rust_glass::Rect { min: uv.min, max: uv.max + grow };
        ctx.background().image(rect, 0.0, image, uv, rust_glass::Color::WHITE);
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

/// One pixel of the scene, in linear 0..1 RGB, then written as sRGB-ish 8 bit.
fn shade(u: f32, v: f32, x: u32, y: u32) -> [u8; 3] {
    // Deep slate, a little lighter toward the top.
    let mut c = [0.047 + 0.016 * (1.0 - v), 0.062 + 0.018 * (1.0 - v), 0.105 + 0.028 * (1.0 - v)];

    // Soft fields of color: cobalt upper left, teal right, amber low left,
    // indigo low right. Their edges are where the glass shows its bending.
    const FIELDS: [(f32, f32, f32, [f32; 3], f32); 4] = [
        (0.14, 0.00, 0.46, [0.16, 0.36, 1.00], 0.54),
        (0.96, 0.46, 0.34, [0.04, 0.62, 0.58], 0.40),
        (0.28, 1.04, 0.42, [0.86, 0.42, 0.18], 0.28),
        (0.78, 1.00, 0.34, [0.30, 0.26, 0.74], 0.24),
    ];
    for (cx, cy, spread, rgb, strength) in FIELDS {
        let dx = (u - cx) / spread;
        let dy = (v - cy) / spread;
        let fall = (-(dx * dx + dy * dy) * 1.6).exp();
        for k in 0..3 {
            c[k] += rgb[k] * strength * fall;
        }
    }

    // Gentle vignette so the corners settle down.
    let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
    let vig = 1.0 - 0.32 * smooth((d - 0.32) / 0.55);

    // A little noise keeps the dark gradients from banding.
    let noise = hash(x, y) * 2.0;
    [
        (c[0] * vig * 255.0 + noise).round().clamp(0.0, 255.0) as u8,
        (c[1] * vig * 255.0 + noise).round().clamp(0.0, 255.0) as u8,
        (c[2] * vig * 255.0 + noise).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn render(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0u8; (width * height * 4) as usize];
    let n = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows = (height as usize).div_ceil(n);
    std::thread::scope(|s| {
        for (i, chunk) in out.chunks_mut(rows * width as usize * 4).enumerate() {
            s.spawn(move || {
                for (j, px) in chunk.chunks_exact_mut(4).enumerate() {
                    let y = (i * rows) as u32 + (j as u32 / width);
                    let x = j as u32 % width;
                    let c = shade(x as f32 / width as f32, y as f32 / height as f32, x, y);
                    px[0] = c[0];
                    px[1] = c[1];
                    px[2] = c[2];
                    px[3] = 255;
                }
            });
        }
    });
    out
}

// ---------------------------------------------------------------------------
// Window icon: Sager's mark (white medal on a black rounded square), drawn
// from signed distance fields so it stays crisp at 32 and 48 pixels.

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

/// The white glyph in the icon's 200 by 200 design space.
fn glyph_sdf(x: f32, y: f32) -> f32 {
    // Ribbon medal: a shield-like top and a round bottom, a stem and a base.
    let top = sd_box(x, y, 100.0, 57.0, 40.0, 23.0);
    let round = sd_circle(x, y, 100.0, 80.0, 40.0);
    let shield = top.min(round);
    let stem = sd_box(x, y, 100.0, 132.0, 7.0, 16.0);
    let base = sd_round_box(x, y, 100.0, 152.0, 34.0, 6.0, 2.0);
    shield.min(stem).min(base)
}

/// The app icon as RGBA pixels at `size` by `size`, for the window, task bar
/// and the `.ico` written by `glass::save_icon`.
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
            // The glyph sits in a group scaled by 0.9 around (100, 96).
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

/// The app icon as RGBA pixels for the window and task bar.
pub fn window_icon() -> WindowIcon {
    WindowIcon { width: 64, height: 64, rgba: icon_rgba(64) }
}
