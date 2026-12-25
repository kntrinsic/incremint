use crate::config::{Align, AppConfig, SizeMode, Theme};
use crate::motion::{
    FALL, HANG_OFFSET, P03_SQ_RATIO, PERIOD, Pattern, PatternPlan, RAIL_Y, candy_sway, release_dx,
    release_height_for, release_times,
};
use crate::state::{FallingCandy, HookMotion, Scene, TOTAL_STEPS};
use std::hash::{BuildHasher, RandomState};
use crossterm::style::Color;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::fmt::Write as FmtWrite;
use std::sync::{Mutex, OnceLock};

pub const BASE_HEIGHT: usize = 48;
pub const RAIL_Y_INT: usize = RAIL_Y as usize;
pub const BOX_CY: f64 = 34.5;
pub const BOX_HALF_W: f64 = 12.0;
pub const BOX_HALF_H: f64 = 12.0;
pub const BOX_RADIUS: f64 = 4.2;
pub const INNER_HALF_W: f64 = 11.6;
pub const INNER_HALF_H: f64 = 11.6;
pub const INNER_RADIUS: f64 = 3.9;
pub const LIQUID_BOTTOM: f64 = 45.6;
pub const LIQUID_TOP: f64 = 23.6;
pub const GIFT_CY: f64 = BOX_CY + 0.5;
pub const GIFT_HALF_W: f64 = 8.4;
pub const GIFT_HALF_H: f64 = 8.4;
pub const GIFT_RADIUS: f64 = 2.0;
pub const CANDY_RADIUS: f64 = 4.75;
pub const ALPHA_CUTOFF: f64 = 0.30;

const BG_RGB: [f64; 3] = [18.0, 20.0, 24.0];
const RAIL_RGB: (u8, u8, u8) = (253, 167, 0);

type Ramp = ([f64; 3], [f64; 3]);
const COLORS: [Ramp; 5] = [
    ([202.0, 40.0, 3.0], [255.0, 92.0, 33.0]),
    ([111.0, 181.0, 4.0], [166.0, 245.0, 27.0]),
    ([0.0, 125.0, 202.0], [31.0, 196.0, 255.0]),
    ([196.0, 116.0, 0.0], [255.0, 187.0, 28.0]),
    ([206.0, 43.0, 98.0], [255.0, 93.0, 151.0]),
];

const PAPER: [[f64; 3]; 5] = [
    [255.0, 76.0, 78.0],
    [166.0, 236.0, 7.0],
    [43.0, 143.0, 255.0],
    [255.0, 199.0, 5.0],
    [255.0, 141.0, 169.0],
];

const SS_OFFSETS: [f64; 3] = [-1.0 / 3.0, 0.0, 1.0 / 3.0];
const INV_SS2: f64 = 1.0 / 9.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pixel {
    Empty,
    Rail,
    Rgb(u8, u8, u8),
    Ansi(u8),
}

#[derive(Debug, Clone)]
pub struct RenderedFrame {
    pub lines: Vec<String>,
    /// Terminal cell coordinates (col_min, col_max, row_min, row_max) of the gift box.
    pub gift_rect: Option<(u16, u16, u16, u16)>,
}

struct SpritePx {
    dx: i32,
    dy: i32,
    r: f64,
    g: f64,
    b: f64,
    a: f64,
}

struct InnerPx {
    x: usize,
    y: usize,
    cov: f64,
    nx: f64,
    ny: f64,
}

struct GlassPx {
    x: usize,
    y: usize,
    empty: (u8, u8, u8),
    reflection: f64,
}

struct BoxLayers {
    inner: Vec<InnerPx>,
    glass: Vec<GlassPx>,
}

struct ConfettiSpec {
    side: f64,
    delay: f64,
    vx: f64,
    vy: f64,
    sway_amp: f64,
    sway_freq: f64,
    phase: f64,
    gravity: f64,
    color: [f64; 3],
}

static CRANE_CACHE: OnceLock<Vec<SpritePx>> = OnceLock::new();
static BOX_CACHE: OnceLock<Mutex<HashMap<usize, BoxLayers>>> = OnceLock::new();
static CONFETTI_CACHE: OnceLock<Vec<ConfettiSpec>> = OnceLock::new();

#[inline]
fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ease_out_back(t: f64) -> f64 {
    let t = clamp01(t);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

#[inline]
fn mix3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn pack_rgb(r: f64, g: f64, b: f64) -> (u8, u8, u8) {
    (
        r.clamp(0.0, 255.0).round() as u8,
        g.clamp(0.0, 255.0).round() as u8,
        b.clamp(0.0, 255.0).round() as u8,
    )
}

#[inline]
fn blend_pixel(dst: Pixel, sr: f64, sg: f64, sb: f64, sa: f64) -> Pixel {
    if sa <= 0.0 {
        return dst;
    }
    if sa >= 0.999 {
        let (r, g, b) = pack_rgb(sr, sg, sb);
        return Pixel::Rgb(r, g, b);
    }
    let (dr, dg, db) = match dst {
        Pixel::Rgb(r, g, b) => (r as f64, g as f64, b as f64),
        Pixel::Empty | Pixel::Rail | Pixel::Ansi(_) => (BG_RGB[0], BG_RGB[1], BG_RGB[2]),
    };
    let inv = 1.0 - sa;
    let (r, g, b) = pack_rgb(dr * inv + sr * sa, dg * inv + sg * sa, db * inv + sb * sa);
    Pixel::Rgb(r, g, b)
}

#[inline]
fn glass_pixel(dst: Pixel, reflection: f64) -> Pixel {
    let (r, g, b) = match dst {
        Pixel::Rgb(r, g, b) => (r as f64, g as f64, b as f64),
        Pixel::Empty | Pixel::Rail | Pixel::Ansi(_) => (BG_RGB[0], BG_RGB[1], BG_RGB[2]),
    };
    let (nr, ng, nb) = pack_rgb(
        r + (255.0 - r) * reflection,
        g + (254.0 - g) * reflection,
        b + (250.0 - b) * reflection,
    );
    Pixel::Rgb(nr, ng, nb)
}

fn sd_rounded_box(px: f64, py: f64, hw: f64, hh: f64, r: f64) -> f64 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let inside = qx.max(qy).min(0.0);
    ox.hypot(oy) + inside - r
}

fn sd_equilateral_triangle(px: f64, py: f64, r: f64) -> f64 {
    let k = 1.7320508075688772;
    let mut x = px.abs() - r;
    let mut y = -py + r / k;
    if x + k * y > 0.0 {
        let nx = (x - k * y) * 0.5;
        let ny = (-k * x - y) * 0.5;
        x = nx;
        y = ny;
    }
    x -= x.clamp(-2.0 * r, 0.0);
    -x.hypot(y) * if y >= 0.0 { 1.0 } else { -1.0 }
}

fn sd_heart(px: f64, py: f64) -> f64 {
    let x = px.abs() * 0.92;
    let y = -py * 0.92 + 0.56;
    if y + x > 1.0 {
        return (x - 0.25).hypot(y - 0.75) - 0.3535533905932738;
    }
    let a = x.hypot(y - 1.0);
    let t = (x + y).max(0.0) * 0.5;
    let b = (x - t).hypot(y - t);
    let d = a.min(b);
    if x - y >= 0.0 { d } else { -d }
}

fn candy_sdf(shape: usize, nx: f64, ny: f64) -> f64 {
    match shape {
        0 => sd_rounded_box(nx, ny, 0.78, 0.78, 0.43),
        1 => {
            let mut d = sd_heart(nx * 0.92, (ny + 0.04) * 0.92) - 0.04;
            let lobes = (nx.abs() - 0.415).hypot(ny + 0.28) - 0.46;
            d = d.min(lobes);
            let notch = 0.22 - (nx * 1.15).hypot(ny + 0.62);
            d.max(notch)
        }
        2 => sd_equilateral_triangle(nx, ny - 0.12, 0.48) - 0.34,
        3 => {
            let outer = nx.hypot(ny) - 0.86;
            let hole = 0.26 - nx.hypot(ny);
            outer.max(hole)
        }
        _ => {
            let rx = (nx - ny) * 0.7071067811865476;
            let ry = (nx + ny) * 0.7071067811865476;
            sd_rounded_box(rx, ry, 0.74, 0.74, 0.26)
        }
    }
}

// Reuse the same draw across sizes, even when the two shape sets differ in length.
fn batch_shapes(roll: u64, draws: [u64; 4]) -> [u64; 4] {
    if roll % 10 == 0 {
        draws
    } else {
        [draws[0]; 4]
    }
}

// One appearance per candy, shared by all frames and sizes.
struct Candy {
    shape: usize,
    glyph: char,
    ramp: Ramp,
    bright: ColorKey,
    sprite: OnceLock<Vec<SpritePx>>,
}

impl Candy {
    fn sprite(&self) -> &[SpritePx] {
        self.sprite.get_or_init(|| build_candy_sprite(self.shape, self.ramp))
    }

    fn ansi_pair(&self) -> (u8, u8) {
        let ColorKey::Ansi16(bright) = self.bright else {
            unreachable!("ANSI16 renderer requires an ANSI16 palette");
        };
        (bright - 8, bright)
    }
}

pub struct RenderStyle {
    theme: Theme,
    size_mode: SizeMode,
    align: Align,
    candies: [Candy; TOTAL_STEPS],
}

impl RenderStyle {
    pub fn from_config(cfg: &AppConfig) -> Self {
        let seed = cfg.rainbow.then(|| RandomState::new().hash_one(()));
        Self::from_color_seed(cfg, seed)
    }

    fn left_padding(&self, cols: u16, width: usize) -> u16 {
        let space = cols.saturating_sub(width as u16);
        match self.align {
            Align::Left => 0,
            Align::Center => space / 2,
            // Reserve the last column to avoid automatic line wrapping.
            Align::Right => space.saturating_sub(1),
        }
    }

    #[cfg(test)]
    fn new(theme: Theme, size_mode: SizeMode, rainbow: bool) -> Self {
        Self::from_config(&AppConfig { theme, size_mode, rainbow, ..AppConfig::default() })
    }

    fn from_color_seed(cfg: &AppConfig, seed: Option<u64>) -> Self {
        let theme = cfg.theme;
        let original = mini_palette(theme).candies;
        let random = RandomState::new();
        let shapes: [_; TOTAL_STEPS / 4] = std::array::from_fn(|batch| {
            let roll = random.hash_one(batch);
            let draws = std::array::from_fn(|j| random.hash_one((batch, j)));
            batch_shapes(roll, draws)
        });
        let candies = std::array::from_fn(|i| {
            let (batch, j) = (i / 4, i % 4);
            let draw = shapes[batch][j] as usize;
            let (ramp, bright) = if let Some(seed) = seed {
                rainbow_color(theme, seed, i)
            } else {
                let p = (batch * 2 + j) % COLORS.len();
                (COLORS[p], original[p])
            };
            Candy {
                shape: draw % 5,
                glyph: cfg.mini_shapes[draw % cfg.mini_shapes.len()],
                ramp,
                bright,
                sprite: OnceLock::new(),
            }
        });
        Self { theme, size_mode: cfg.size_mode, align: cfg.align, candies }
    }

    fn candy(&self, batch: usize, j: usize) -> &Candy {
        &self.candies[batch * 4 + j]
    }
}

// HSV shadow and light levels match the medians of the original five ramps.
fn rainbow_color(theme: Theme, seed: u64, index: usize) -> (Ramp, ColorKey) {
    const BRIGHT: [u8; 6] = [9, 11, 10, 14, 12, 13];
    let slot = (seed as usize % 6 + index) % 6;
    let hue = match theme {
        Theme::Ansi16 => slot as f64 / 6.0,
        // Whole-degree starts keep all 20 hues distinct on the ANSI256 cube.
        Theme::Ansi256 => ((seed % 360) as usize + 126 * index) as f64 / 360.0,
        Theme::TrueColor => (seed >> 11) as f64 / (1u64 << 53) as f64 + 0.35 * index as f64,
    };
    let hsv = |s: f64, v: f64| {
        [5.0, 3.0, 1.0].map(|offset| {
            let k = (hue * 6.0 + offset) % 6.0;
            let chroma = k.min(4.0 - k).clamp(0.0, 1.0);
            (255.0 * v * (1.0 - s * chroma)).round()
        })
    };
    let ramp = (hsv(0.985, 0.792), hsv(0.878, 1.0));
    let [r, g, b] = ramp.1.map(|c| c as u8);
    let bright = match theme {
        Theme::TrueColor => ColorKey::Rgb(r, g, b),
        Theme::Ansi256 => ColorKey::Ansi256(rgb_to_ansi256(r, g, b)),
        Theme::Ansi16 => ColorKey::Ansi16(BRIGHT[slot]),
    };
    (ramp, bright)
}

fn shade_candy(shape: usize, (top, bottom): Ramp, nx: f64, ny: f64, d: f64) -> [f64; 3] {
    let mut rgb = mix3(top, bottom, smoothstep(-0.59, 0.65, ny));
    let rim = smoothstep(-0.23, -0.04, d) * smoothstep(0.15, 0.80, ny);
    rgb = mix3(rgb, [255.0, 252.0, 195.0], 0.32 * rim);
    let (gx, gy) = [(-2.0, -2.0), (-2.0, -2.0), (-1.0, -1.0), (-2.0, -2.0), (-1.0, -2.0)][shape % 5];
    let r2 = (nx * CANDY_RADIUS - gx).powi(2) + (ny * CANDY_RADIUS - gy).powi(2);
    let glint = 1.12 * (1.0 - smoothstep(0.42, 1.37, r2)) + 0.26 * (-r2 / 1.85).exp();
    mix3(rgb, [255.0, 255.0, 250.0], glint.min(1.0))
}

fn build_candy_sprite(shape: usize, ramp: Ramp) -> Vec<SpritePx> {
    let size = 11_i32;
    let half = size / 2;
    let aa = 0.08;
    let mut items = Vec::new();
    for py in 0..size {
        let dy = py - half;
        for px in 0..size {
            let dx = px - half;
            let (mut acc_a, mut acc_r, mut acc_g, mut acc_b) = (0.0, 0.0, 0.0, 0.0);
            for oy in SS_OFFSETS {
                let ny = (dy as f64 + oy) / CANDY_RADIUS;
                for ox in SS_OFFSETS {
                    let nx = (dx as f64 + ox) / CANDY_RADIUS;
                    let d = candy_sdf(shape, nx, ny);
                    let cov = clamp01(0.5 - d / aa);
                    if cov > 0.0 {
                        let c = shade_candy(shape, ramp, nx, ny, d);
                        acc_r += c[0] * cov;
                        acc_g += c[1] * cov;
                        acc_b += c[2] * cov;
                        acc_a += cov;
                    }
                }
            }
            let a = acc_a * INV_SS2;
            if a >= ALPHA_CUTOFF {
                items.push(SpritePx {
                    dx,
                    dy,
                    r: acc_r / acc_a,
                    g: acc_g / acc_a,
                    b: acc_b / acc_a,
                    a,
                });
            }
        }
    }
    items
}

fn crane_sprite() -> &'static [SpritePx] {
    CRANE_CACHE.get_or_init(|| {
        let mut items = vec![
            SpritePx { dx: 0, dy: 2, r: 140.0, g: 147.0, b: 153.0, a: 1.0 },
            SpritePx { dx: 0, dy: 3, r: 241.0, g: 244.0, b: 246.0, a: 1.0 },
            SpritePx { dx: 0, dy: 4, r: 185.0, g: 192.0, b: 198.0, a: 1.0 },
        ];
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (mut alpha, mut red, mut green, mut blue) = (0.0, 0.0, 0.0, 0.0);
                for oy in SS_OFFSETS {
                    for ox in SS_OFFSETS {
                        let sx = dx as f64 + ox;
                        let sy = dy as f64 + oy;
                        let a = clamp01(0.5 - (sx.hypot(sy) - 1.82) / 0.22);
                        if a <= 0.0 {
                            continue;
                        }
                        let nx = sx / 2.0;
                        let ny = sy / 2.0;
                        let nz = (1.0 - nx * nx - ny * ny).max(0.05).sqrt();
                        let diffuse = (-0.45 * nx - 0.58 * ny + 0.68 * nz).max(0.0);
                        let spec = (-0.35 * nx - 0.48 * ny + 0.80 * nz).max(0.0).powi(7);
                        let body = [253.0 + 2.0 * diffuse, 132.0 + 72.0 * diffuse, 1.0 + 45.0 * diffuse];
                        let rgb = mix3(body, [255.0, 255.0, 255.0], 0.9 * spec);
                        red += rgb[0] * a;
                        green += rgb[1] * a;
                        blue += rgb[2] * a;
                        alpha += a;
                    }
                }
                if alpha * INV_SS2 >= ALPHA_CUTOFF {
                    items.push(SpritePx {
                        dx,
                        dy,
                        r: red / alpha,
                        g: green / alpha,
                        b: blue / alpha,
                        a: alpha * INV_SS2,
                    });
                }
            }
        }
        items
    })
}

fn build_box_layers(width: usize) -> BoxLayers {
    let mid = (width / 2) as f64;
    let mut inner = Vec::new();
    let mut glass = Vec::new();
    let x_start = (width / 2).saturating_sub(BOX_HALF_W as usize);
    let x_end = ((width / 2) + BOX_HALF_W as usize).min(width.saturating_sub(1));

    for y in 0..BASE_HEIGHT {
        let py = y as f64 - BOX_CY;
        for x in x_start..=x_end {
            let px = x as f64 - mid;
            let depth = -sd_rounded_box(px, py, BOX_HALF_W, BOX_HALF_H, BOX_RADIUS);
            if depth <= -0.5 {
                continue;
            }
            let d = sd_rounded_box(px, py, INNER_HALF_W, INNER_HALF_H, INNER_RADIUS);
            let coverage = clamp01(0.5 - d);
            if coverage > 0.0 {
                inner.push(InnerPx {
                    x,
                    y,
                    cov: coverage,
                    nx: px / INNER_HALF_W,
                    ny: py / INNER_HALF_H,
                });
            }
            let cov = smoothstep(-0.7, 0.35, depth);
            let edge = 1.0 - smoothstep(0.2, 1.42, depth);
            let shoulder = (-((depth - 1.55) / 0.93).powi(2)).exp();
            let key = (-(((px + 9.3).powi(2) + (py + 9.4).powi(2)) / 6.8)).exp();
            let top = (-((py + 10.8) / 1.32).powi(2) - ((px + 3.5) / 8.0).powi(2)).exp();
            let foot = smoothstep(9.0, 12.0, py);
            let side = smoothstep(9.2, 11.8, px.abs());
            let reflection = clamp01(
                0.01 + 0.72 * edge + 0.24 * shoulder * side + 0.88 * key + 0.39 * top + 0.25 * foot,
            );
            let sheen = (-((px + 0.65 * py + 8.0) / 4.2).powi(2)).exp();
            let light = 0.63 + 0.12 * ((py + 2.0) / 14.0).powi(2) + 0.10 * shoulder + 0.08 * top + 0.12 * sheen;
            let body = mix3(BG_RGB, [255.0, 253.0, 230.0], light);
            let empty = mix3(BG_RGB, body, cov);
            glass.push(GlassPx {
                x,
                y,
                empty: pack_rgb(empty[0], empty[1], empty[2]),
                reflection: reflection * cov,
            });
        }
    }
    BoxLayers { inner, glass }
}

fn ribbon_color(lx: f64, ly: f64, v_prog: f64, h_prog: f64, bow_scale: f64) -> [f64; 3] {
    let v = clamp01((ly + GIFT_HALF_H) / (2.0 * GIFT_HALF_H));
    let mut rgb = mix3([255.0, 253.0, 220.0], [255.0, 202.0, 48.0], v);
    let ax = lx.abs();
    if ax <= 1.0 {
        let length = clamp01(17.0 * v_prog - (8.0 - ly));
        let satin = mix3([255.0, 186.0, 136.0], [255.0, 109.0, 38.0], smoothstep(0.21, 0.70, v));
        rgb = mix3(rgb, satin, length * (1.0 - 0.16 * lx));
    }
    if ly.abs() <= 1.0 {
        let length = clamp01(9.0 * h_prog - (8.0 - ax));
        rgb = mix3(rgb, [245.0, 114.0 - ly * 23.0, 57.0 - ly * 11.0], length);
    }
    if bow_scale <= 0.02 {
        return rgb;
    }

    let x = ax / bow_scale;
    let y = ly / bow_scale;
    if y > 1.0 && y < 7.2 {
        let tail = (x - (y * 0.83 + 1.12)).abs() - 1.96;
        let notch = (x - 5.7).min(y - 5.1);
        let d = tail.max(notch);
        if d < 0.8 {
            rgb = mix3(rgb, [148.0, 55.0, 17.0], 0.42);
        }
        if d <= 0.0 {
            rgb = mix3([249.0, 108.0, 59.0], [255.0, 47.0, 60.0], clamp01((y - 1.0) / 5.0));
        }
    }

    let u = (x - 4.1) / 3.85;
    let h = (1.0 - u * u).max(0.0).sqrt();
    let top = -0.65 - 3.1 * h - 1.15 * u;
    let bottom = 0.25 + 1.05 * h - 0.3 * u;
    if u.abs() < 1.02 && y >= top - 0.2 && y <= bottom + 0.65 {
        if y > bottom {
            rgb = [170.0, 64.0, 24.0];
        } else if y > -1.04 * h - 0.26 * u {
            rgb = mix3([153.0, 14.0, 7.0], [225.0, 64.0, 27.0], clamp01(y + 0.4));
        } else {
            rgb = mix3([255.0, 152.0, 89.0], [246.0, 76.0, 34.0], clamp01((y - top) / 3.0));
        }
    }

    let knot = sd_rounded_box(x, y + 0.1, 1.55, 1.85, 0.72);
    if knot < 0.53 {
        rgb = [163.0, 42.0, 11.0];
    }
    if knot < 0.0 {
        rgb = mix3([255.0, 115.0, 40.0], [221.0, 49.0, 6.0], clamp01((y + 1.0) / 2.5));
    }
    rgb
}

fn rnd(n: f64) -> f64 {
    let v = (n * 14.83 + 1.28).sin() * 4375.123;
    v - v.floor()
}

fn confetti_list() -> &'static [ConfettiSpec] {
    CONFETTI_CACHE.get_or_init(|| {
        let mut items = Vec::with_capacity(48);
        for i in 0..48 {
            let fi = i as f64;
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            items.push(ConfettiSpec {
                side,
                delay: rnd(fi + 53.0) * 0.34,
                vx: side * (9.5 + rnd(fi + 1.0) * 28.0),
                vy: -(22.0 + rnd(fi + 4.0) * 34.0),
                sway_amp: 0.8 + rnd(fi + 11.0) * 2.0,
                sway_freq: 6.0 + rnd(fi + 17.0) * 4.5,
                phase: rnd(fi + 23.0) * TAU,
                gravity: 32.0 + rnd(fi + 29.0) * 14.0,
                color: PAPER[i % PAPER.len()],
            });
        }
        items
    })
}

#[inline]
fn blit(grid: &mut [Pixel], width: usize, cx: f64, cy: f64, sprite: &[SpritePx], clip_y: Option<i32>) {
    let ix = cx.round() as i32;
    let iy = cy.round() as i32;
    for sp in sprite {
        if sp.a < 0.33 {
            continue;
        }
        let y = iy + sp.dy;
        if y < 0 || y >= BASE_HEIGHT as i32 {
            continue;
        }
        if let Some(cy_max) = clip_y {
            if y > cy_max {
                continue;
            }
        }
        let x = ix + sp.dx;
        if x >= 0 && x < width as i32 {
            let sa = smoothstep(0.17, 0.74, sp.a);
            let idx = y as usize * width + x as usize;
            grid[idx] = blend_pixel(grid[idx], sp.r, sp.g, sp.b, sa);
        }
    }
}

fn gap_for_width(width: usize) -> f64 {
    let mid = (width / 2) as i32;
    ((mid - 4) / 3).clamp(10, 14) as f64
}

fn render_pixels_flat(scene: &Scene, width: usize, style: &RenderStyle) -> Vec<Pixel> {
    let mut grid = vec![Pixel::Empty; width * BASE_HEIGHT];
    let mid = width / 2;

    if scene.show_rail {
        let rail_off = RAIL_Y_INT * width;
        for x in 0..width {
            grid[rail_off + x] = Pixel::Rail;
        }
        let crane = crane_sprite();
        let hooks = scene.hooks(width, gap_for_width(width));
        for (j, (hx, hy)) in hooks.into_iter().enumerate() {
            blit(&mut grid, width, hx, hy, crane, None);
            if scene.hanging[j] {
                blit(
                    &mut grid,
                    width,
                    hx + scene.sway_x,
                    hy + HANG_OFFSET,
                    style.candy(scene.batch, j).sprite(),
                    None,
                );
            }
        }
    }

    let surface_y = LIQUID_BOTTOM + (LIQUID_TOP - LIQUID_BOTTOM) * (scene.fill_level / 20.0);

    let box_cache = BOX_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = box_cache.lock().unwrap();
    let layers = guard.entry(width).or_insert_with(|| build_box_layers(width));

    let open = scene.open_progress.clamp(0.0, 1.0);
    let gift_fade = 1.0 - smoothstep(0.45, 0.98, open);
    let box_offset_y = if scene.waiting_click {
        (scene.anim_time * 5.0).sin() * 0.55
    } else {
        0.0
    };

    // 2. Back glass
    for g in &layers.glass {
        if open < 0.01 {
            grid[g.y * width + g.x] = Pixel::Rgb(g.empty.0, g.empty.1, g.empty.2);
        } else if gift_fade > 0.02 {
            let y_split = (g.y as f64 - BOX_CY).signum();
            let shift = (y_split * open * 4.0).round() as i32;
            let ty = g.y as i32 + shift;
            if ty >= 0 && ty < BASE_HEIGHT as i32 {
                let idx = ty as usize * width + g.x;
                grid[idx] = blend_pixel(
                    grid[idx],
                    g.empty.0 as f64,
                    g.empty.1 as f64,
                    g.empty.2 as f64,
                    gift_fade,
                );
            }
        }
    }

    // Falling candies behind front glass
    let gap = gap_for_width(width);
    let clip_y = surface_y.floor() as i32;
    for f in &scene.falling {
        if !f.landed {
            let age = (f.elapsed / FALL).clamp(0.0, 1.0);
            let y = f.start_y + (surface_y - f.start_y) * age * age;
            blit(
                &mut grid,
                width,
                mid as f64 + f.start_dx * gap,
                y,
                style.candy(f.batch, f.j).sprite(),
                Some(clip_y),
            );
        }
    }

    // 3. Liquid fill
    if scene.fill_level > 0.0 && open < 0.05 {
        for inp in &layers.inner {
            let depth = inp.y as f64 + 0.5 - surface_y;
            if depth <= 0.0 {
                continue;
            }
            let v = clamp01((inp.ny + 1.0) / 2.0);
            let mut rgb = mix3([255.0, 181.0, 65.0], [247.0, 128.0, 69.0], v);
            let side = smoothstep(0.70, 0.96, inp.nx.abs());
            rgb = mix3(rgb, [255.0, 182.0, 87.0], 0.52 * side);
            rgb = mix3(rgb, [255.0, 214.0, 95.0], 1.0 - smoothstep(0.7, 1.55, depth));
            let a = inp.cov * clamp01(depth);
            let idx = inp.y * width + inp.x;
            grid[idx] = blend_pixel(grid[idx], rgb[0], rgb[1], rgb[2], a);
        }
    }

    // 3b. Wrapped gift icon (splits open when open_progress > 0)
    if let Some(finish) = scene.wrap_elapsed {
        let base_alpha = smoothstep(0.0, 0.16, finish) * gift_fade;
        let v_prog = smoothstep(0.0, 0.28, finish);
        let h_prog = smoothstep(0.05, 0.30, finish);
        let bow_t = clamp01((finish - 0.12) / 0.26);
        let bow_scale = if bow_t > 0.0 {
            0.1 + 0.9 * ease_out_back(bow_t)
        } else {
            0.0
        };
        let split_dx = open * 6.5;
        let split_dy = -open * 3.0;
        for inp in &layers.inner {
            let lx = inp.x as f64 - mid as f64;
            let ly = inp.y as f64 - (GIFT_CY + box_offset_y);
            let d_gift = sd_rounded_box(lx, ly, GIFT_HALF_W, GIFT_HALF_H, GIFT_RADIUS);
            let g_cov = clamp01(0.5 - d_gift / 0.35);
            if g_cov <= 0.0 {
                continue;
            }
            let a = inp.cov * g_cov * base_alpha;
            if a <= 0.01 {
                continue;
            }
            let rgb = ribbon_color(lx, ly, v_prog, h_prog, bow_scale);
            let tx = if open > 0.01 {
                let side = if lx < 0.0 { -1.0 } else { 1.0 };
                (inp.x as f64 + side * split_dx).round() as i32
            } else {
                inp.x as i32
            };
            let ty = if open > 0.01 {
                (inp.y as f64 + split_dy * (1.0 - (ly + GIFT_HALF_H) / (2.0 * GIFT_HALF_H))).round() as i32
            } else {
                inp.y as i32
            };
            if tx >= 0 && tx < width as i32 && ty >= 0 && ty < BASE_HEIGHT as i32 {
                let idx = ty as usize * width + tx as usize;
                grid[idx] = blend_pixel(grid[idx], rgb[0], rgb[1], rgb[2], a);
            }
        }
    }

    // 4. Front glass reflections
    if open < 0.05 {
        for g in &layers.glass {
            let mut refl = g.reflection;
            if scene.pulse_hint {
                refl = clamp01(refl + 0.14);
            }
            let idx = g.y * width + g.x;
            grid[idx] = glass_pixel(grid[idx], refl);
        }
    }

    drop(guard);

    // 5. Confetti burst on wrap and click-open
    if let Some(finish) = scene.wrap_elapsed {
        if (1.0..3.8).contains(&finish) {
            draw_confetti(&mut grid, width, mid as f64, finish - 1.0, 1.0);
        }
    }
    if open > 0.0 && open < 0.98 {
        draw_confetti(&mut grid, width, mid as f64, open * 1.4, 1.25);
    }

    grid
}

fn draw_confetti(grid: &mut [Pixel], width: usize, mid: f64, clock: f64, spread: f64) {
    for c in confetti_list() {
        let ct = clock - c.delay * 0.6;
        if ct <= 0.0 || ct > 2.45 {
            continue;
        }
        let fade = smoothstep(0.0, 0.08, ct) * (1.0 - smoothstep(1.5, 2.35, ct));
        if fade < ALPHA_CUTOFF {
            continue;
        }
        let fx = mid + c.side * 10.0 + c.vx * spread * ct + c.sway_amp * (c.sway_freq * ct + c.phase).sin();
        let fy = 28.0 + c.vy * spread * ct + 0.5 * c.gravity * ct * ct;
        let ix = fx.round() as i32;
        let iy = fy.round() as i32;
        let spin = (ct * 9.5 + c.phase).cos();
        if iy >= 0 && iy < BASE_HEIGHT as i32 && ix >= 0 && ix < width as i32 {
            let idx = iy as usize * width + ix as usize;
            grid[idx] = blend_pixel(grid[idx], c.color[0], c.color[1], c.color[2], fade);
        }
        if spin.abs() > 0.45 {
            let ox = if spin > 0.0 { 1 } else { -1 };
            let nx = ix + ox;
            if iy >= 0 && iy < BASE_HEIGHT as i32 && nx >= 0 && nx < width as i32 {
                let idx = iy as usize * width + nx as usize;
                grid[idx] = blend_pixel(grid[idx], c.color[0], c.color[1], c.color[2], fade * 0.85);
            }
        } else if (ct * 9.5 + c.phase).sin().abs() > 0.65 {
            let ny = iy + 1;
            if ny >= 0 && ny < BASE_HEIGHT as i32 && ix >= 0 && ix < width as i32 {
                let idx = ny as usize * width + ix as usize;
                grid[idx] = blend_pixel(grid[idx], c.color[0], c.color[1], c.color[2], fade * 0.80);
            }
        }
    }
}

fn render_pixels_terminal(scene: &Scene, width: usize, style: &RenderStyle) -> Vec<Pixel> {
    let mut grid = vec![Pixel::Empty; width * BASE_HEIGHT];
    let mid = width / 2;
    let mid_f = mid as f64;

    const CONFETTI_ANSI: [u8; 5] = [9, 10, 14, 11, 13];
    const GLINT_ANSI: u8 = 15;
    const BOX_EDGE_ANSI: u8 = 7;
    const BOX_HI_ANSI: u8 = 15;
    const LIQ_TOP_ANSI: u8 = 11;
    const LIQ_UP_ANSI: u8 = 3;
    const LIQ_LOW_ANSI: u8 = 3;
    const GIFT_TOP_ANSI: u8 = 15;
    const GIFT_BOT_ANSI: u8 = 11;
    const RIBBON_ANSI: u8 = 1;
    const RIBBON_HIGHLIGHT_ANSI: u8 = 9;
    const BOW_MAIN_ANSI: u8 = 9;
    const BOW_SHADOW_ANSI: u8 = 1;

    let put = |g: &mut [Pixel], x: i32, y: i32, c: u8, clip_y: Option<i32>| {
        if x >= 0 && x < width as i32 && y >= 0 && y < BASE_HEIGHT as i32 {
            if clip_y.map_or(true, |cy| y <= cy) {
                g[y as usize * width + x as usize] = Pixel::Ansi(c);
            }
        }
    };

    let draw_candy_ansi = |g: &mut [Pixel], cx: f64, cy: f64, candy: &Candy, clip_y: Option<i32>| {
        let shape = candy.shape;
        let (top_c, bot_c) = candy.ansi_pair();
        let (gx, gy) = [(-2.0_f64, -2.0_f64), (-2.0, -2.0), (-1.0, -1.0), (-2.0, -2.0), (-1.0, -2.0)][shape % 5];
        let ix = cx.round() as i32;
        let iy = cy.round() as i32;
        for dy in -5..=5 {
            for dx in -5..=5 {
                let nx = dx as f64 / CANDY_RADIUS;
                let ny = dy as f64 / CANDY_RADIUS;
                if candy_sdf(shape, nx, ny) <= 0.0 {
                    let c = if (dx as f64 - gx).powi(2) + (dy as f64 - gy).powi(2) <= 0.6 {
                        GLINT_ANSI
                    } else if ny < 0.0 {
                        top_c
                    } else {
                        bot_c
                    };
                    put(g, ix + dx, iy + dy, c, clip_y);
                }
            }
        }
    };

    // 1. Fixed rail + cranes + hanging candies
    if scene.show_rail {
        let rail_off = RAIL_Y_INT * width;
        for x in 0..width {
            grid[rail_off + x] = Pixel::Rail;
        }
        let hooks = scene.hooks(width, gap_for_width(width));
        for (j, (hx, hy)) in hooks.into_iter().enumerate() {
            let ix = hx.round() as i32;
            let iy = hy.round() as i32;
            put(&mut grid, ix, iy + 2, 8, None);
            put(&mut grid, ix, iy + 3, 7, None);
            put(&mut grid, ix, iy + 4, 8, None);
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if (dx as f64).hypot(dy as f64) <= 1.85 {
                        let c = if dx <= 0 && dy <= 0 { 11 } else { 3 };
                        put(&mut grid, ix + dx, iy + dy, c, None);
                    }
                }
            }
            if scene.hanging[j] {
                draw_candy_ansi(
                    &mut grid,
                    hx + scene.sway_x,
                    hy + HANG_OFFSET,
                    style.candy(scene.batch, j),
                    None,
                );
            }
        }
    }

    let surface_y = LIQUID_BOTTOM + (LIQUID_TOP - LIQUID_BOTTOM) * (scene.fill_level / 20.0);
    let open = scene.open_progress.clamp(0.0, 1.0);
    let box_offset_y = if scene.waiting_click {
        (scene.anim_time * 5.0).sin() * 0.55
    } else {
        0.0
    };

    // 2. Falling candies clipped at liquid surface
    let gap = gap_for_width(width);
    let clip_y = surface_y.floor() as i32;
    for f in &scene.falling {
        if !f.landed {
            let age = (f.elapsed / FALL).clamp(0.0, 1.0);
            let y = f.start_y + (surface_y - f.start_y) * age * age;
            draw_candy_ansi(
                &mut grid,
                mid_f + f.start_dx * gap,
                y,
                style.candy(f.batch, f.j),
                Some(clip_y),
            );
        }
    }

    // 3. Liquid fill (transparent empty box above surface)
    let x_start = mid.saturating_sub(BOX_HALF_W as usize);
    let x_end = (mid + BOX_HALF_W as usize).min(width.saturating_sub(1));
    if scene.fill_level > 0.0 && open < 0.05 {
        for y in 0..BASE_HEIGHT {
            let py = y as f64 - BOX_CY;
            let depth_from_surf = y as f64 + 0.5 - surface_y;
            if depth_from_surf <= 0.0 {
                continue;
            }
            for x in x_start..=x_end {
                let px = x as f64 - mid_f;
                if sd_rounded_box(px, py, INNER_HALF_W, INNER_HALF_H, INNER_RADIUS) <= 0.0 {
                    let c = if depth_from_surf < 1.55 {
                        LIQ_TOP_ANSI
                    } else if py < 0.0 {
                        LIQ_UP_ANSI
                    } else {
                        LIQ_LOW_ANSI
                    };
                    grid[y * width + x] = Pixel::Ansi(c);
                }
            }
        }
    }

    // 3b. Wrapped gift icon (splits open on open_progress > 0)
    if let Some(finish) = scene.wrap_elapsed {
        let split_dx = open * 6.5;
        let split_dy = -open * 3.0;
        let v_prog = smoothstep(0.0, 0.28, finish);
        let h_prog = smoothstep(0.05, 0.30, finish);
        let bow_t = clamp01((finish - 0.12) / 0.26);
        let bow_scale = if bow_t > 0.0 {
            0.1 + 0.9 * ease_out_back(bow_t)
        } else {
            0.0
        };
        if open < 0.90 {
            // Move the entire sprite together during the idle bob.
            let center_y = GIFT_CY + box_offset_y.round();
            for y in 0..BASE_HEIGHT {
                let ly = y as f64 - center_y;
                for x in x_start..=x_end {
                    let lx = x as f64 - mid_f;
                    if sd_rounded_box(lx, ly, GIFT_HALF_W, GIFT_HALF_H, GIFT_RADIUS) <= 0.0 {
                        let ax = lx.abs();
                        // At GIFT_CY=35, rows -1/0 share a cell, +1 starts the lower shadow.
                        let mut c = if ly < 1.0 { GIFT_TOP_ANSI } else { GIFT_BOT_ANSI };
                        if ax <= 1.0 && 8.0 - ly <= 17.0 * v_prog {
                            c = if lx < 0.0 { RIBBON_HIGHLIGHT_ANSI } else { RIBBON_ANSI };
                        }
                        if ly.abs() <= 1.0 && 8.0 - ax <= 9.0 * h_prog {
                            c = if ly < 0.0 { RIBBON_HIGHLIGHT_ANSI } else { RIBBON_ANSI };
                        }
                        if bow_scale > 0.02 {
                            let bx = ax / bow_scale;
                            let by = ly / bow_scale;
                            if by > 1.0 && by < 7.2 {
                                let offset = bx - (by * 0.83 + 1.12);
                                if (offset.abs() - 1.96).max((bx - 5.7).min(by - 5.1)) <= 0.0 {
                                    let lit = if lx > 0.0 { offset < 1.0 } else { offset > -1.0 };
                                    c = if lit { BOW_MAIN_ANSI } else { BOW_SHADOW_ANSI };
                                }
                            }

                            // WRIcon_00 has solid folded loops with a dark return underneath.
                            let u = (bx - 4.1) / 3.85;
                            let rise = (1.0 - u * u).max(0.0).sqrt();
                            let top = -0.65 - 3.1 * rise - 1.15 * u;
                            let bottom = 0.25 + 1.05 * rise - 0.3 * u;
                            if u.abs() < 1.02 && by >= top - 0.2 && by <= bottom + 0.65 {
                                let crease = -1.04 * rise - 0.26 * u;
                                let lit = by <= crease || (by >= bottom - 1.45 && by <= bottom - 0.85);
                                c = if lit { BOW_MAIN_ANSI } else { BOW_SHADOW_ANSI };
                            }

                            let knot = sd_rounded_box(bx, by + 0.1, 1.55, 1.85, 0.72);
                            if knot < 0.95 {
                                c = BOW_SHADOW_ANSI;
                            }
                            if knot < 0.0 && lx / bow_scale + by < 1.0 {
                                c = BOW_MAIN_ANSI;
                            }
                        }
                        let tx = if open > 0.01 {
                            let side = if lx < 0.0 { -1.0 } else { 1.0 };
                            (x as f64 + side * split_dx).round() as i32
                        } else {
                            x as i32
                        };
                        let ty = if open > 0.01 {
                            (y as f64 + split_dy * (1.0 - (ly + GIFT_HALF_H) / (2.0 * GIFT_HALF_H))).round() as i32
                        } else {
                            y as i32
                        };
                        put(&mut grid, tx, ty, c, None);
                    }
                }
            }
        }
    }

    // 4. Transparent glass box rim & highlights on top (no dark background fill!)
    if open < 0.85 {
        for y in 0..BASE_HEIGHT {
            let py = y as f64 - BOX_CY;
            let shift = if open > 0.01 {
                ((py.signum()) * open * 4.0).round() as i32
            } else {
                0
            };
            for x in x_start..=x_end {
                let px = x as f64 - mid_f;
                let depth = -sd_rounded_box(px, py, BOX_HALF_W, BOX_HALF_H, BOX_RADIUS);
                if (0.0..=1.15).contains(&depth) {
                    let is_hi = scene.pulse_hint
                        || (px + 9.3).powi(2) + (py + 9.4).powi(2) < 7.0
                        || (py < -9.5 && px > -8.0 && px < 2.0)
                        || (py > 10.5 && px.abs() < 6.0);
                    put(
                        &mut grid,
                        x as i32,
                        y as i32 + shift,
                        if is_hi { BOX_HI_ANSI } else { BOX_EDGE_ANSI },
                        None,
                    );
                }
            }
        }
    }

    // 5. Confetti (using Red, Green, Cyan, Yellow, Magenta)
    let draw_confetti_ansi = |g: &mut [Pixel], clock: f64, spread: f64| {
        for (i, c) in confetti_list().iter().enumerate() {
            let ct = clock - c.delay * 0.6;
            if ct <= 0.0 || ct > 2.3 {
                continue;
            }
            let fx = mid_f + c.side * 10.0 + c.vx * spread * ct + c.sway_amp * (c.sway_freq * ct + c.phase).sin();
            let fy = 28.0 + c.vy * spread * ct + 0.5 * c.gravity * ct * ct;
            put(g, fx.round() as i32, fy.round() as i32, CONFETTI_ANSI[i % 5], None);
        }
    };
    if let Some(finish) = scene.wrap_elapsed {
        if (1.0..3.8).contains(&finish) {
            draw_confetti_ansi(&mut grid, finish - 1.0, 1.0);
        }
    }
    if open > 0.0 && open < 0.98 {
        draw_confetti_ansi(&mut grid, open * 1.4, 1.25);
    }

    grid
}

fn rgb_to_ansi256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let nearest_idx = |v: u8| -> usize {
        let mut best = 0usize;
        let mut best_d = i32::MAX;
        for (i, &lv) in LEVELS.iter().enumerate() {
            let d = (v as i32 - lv as i32).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        best
    };
    let ri = nearest_idx(r);
    let gi = nearest_idx(g);
    let bi = nearest_idx(b);
    let cube_code = (16 + 36 * ri + 6 * gi + bi) as u8;
    let dist = |pr: u8, pg: u8, pb: u8| -> i32 {
        let dr = r as i32 - pr as i32;
        let dg = g as i32 - pg as i32;
        let db = b as i32 - pb as i32;
        3 * dr * dr + 4 * dg * dg + 2 * db * db
    };
    let cube_dist = dist(LEVELS[ri], LEVELS[gi], LEVELS[bi]);

    // 24-step grayscale ramp (232..=255): 8 + 10*k
    let avg = (r as i32 + g as i32 + b as i32) / 3;
    let gk = ((avg - 8 + 5) / 10).clamp(0, 23) as u8;
    let gv = 8 + 10 * gk;
    let gray_dist = dist(gv, gv, gv);

    if gray_dist < cube_dist {
        232 + gk
    } else {
        cube_code
    }
}

#[inline]
fn resolve_color(p: Pixel, theme: Theme) -> Option<ColorKey> {
    match p {
        Pixel::Empty => None,
        Pixel::Rail => match theme {
            Theme::TrueColor => Some(ColorKey::Rgb(RAIL_RGB.0, RAIL_RGB.1, RAIL_RGB.2)),
            Theme::Ansi256 => Some(ColorKey::Ansi256(rgb_to_ansi256(
                RAIL_RGB.0, RAIL_RGB.1, RAIL_RGB.2,
            ))),
            Theme::Ansi16 => Some(ColorKey::Ansi16(3)),
        },
        Pixel::Rgb(r, g, b) => match theme {
            Theme::Ansi256 => Some(ColorKey::Ansi256(rgb_to_ansi256(r, g, b))),
            _ => Some(ColorKey::Rgb(r, g, b)),
        },
        Pixel::Ansi(idx) => Some(ColorKey::Ansi16(idx)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorKey {
    Rgb(u8, u8, u8),
    Ansi256(u8),
    Ansi16(u8),
}

#[inline]
fn push_fg(buf: &mut String, c: ColorKey) {
    match c {
        ColorKey::Rgb(r, g, b) => {
            let _ = write!(buf, "\x1b[38;2;{r};{g};{b}m");
        }
        ColorKey::Ansi256(n) => {
            let _ = write!(buf, "\x1b[38;5;{n}m");
        }
        ColorKey::Ansi16(idx) => {
            let code = if idx < 8 { 30 + idx } else { 90 + (idx - 8) };
            let _ = write!(buf, "\x1b[{code}m");
        }
    }
}

#[inline]
fn push_bg(buf: &mut String, c: ColorKey) {
    match c {
        ColorKey::Rgb(r, g, b) => {
            let _ = write!(buf, "\x1b[48;2;{r};{g};{b}m");
        }
        ColorKey::Ansi256(n) => {
            let _ = write!(buf, "\x1b[48;5;{n}m");
        }
        ColorKey::Ansi16(idx) => {
            let code = if idx < 8 { 40 + idx } else { 100 + (idx - 8) };
            let _ = write!(buf, "\x1b[{code}m");
        }
    }
}

/// Write a single terminal row (paired top/bottom pixel rows) with run-length color deduplication.
fn write_row_ansi(buf: &mut String, top_row: &[Pixel], bot_row: &[Pixel], theme: Theme) {
    let mut last_fg: Option<ColorKey> = None;
    let mut last_bg: Option<ColorKey> = None;

    for (&t, &b) in top_row.iter().zip(bot_row.iter()) {
        let (fg, bg, ch): (Option<ColorKey>, Option<ColorKey>, char) =
            if t == Pixel::Rail || b == Pixel::Rail {
                let other = if t == Pixel::Rail { b } else { t };
                if other == Pixel::Empty || other == Pixel::Rail {
                    (resolve_color(Pixel::Rail, theme), None, '─')
                } else {
                    let ch = if t == Pixel::Rail { '▄' } else { '▀' };
                    (resolve_color(other, theme), None, ch)
                }
            } else {
                match (t, b) {
                    (Pixel::Empty, Pixel::Empty) => (last_fg, None, ' '),
                    (Pixel::Empty, bot) => (resolve_color(bot, theme), None, '▄'),
                    (top, Pixel::Empty) => (resolve_color(top, theme), None, '▀'),
                    (top, bot) if top == bot => (resolve_color(top, theme), None, '█'),
                    (top, bot) => (resolve_color(top, theme), resolve_color(bot, theme), '▀'),
                }
            };

        if ch == ' ' {
            if last_bg.is_some() {
                buf.push_str("\x1b[49m");
                last_bg = None;
            }
            buf.push(' ');
            continue;
        }

        if fg != last_fg {
            if let Some(c) = fg {
                push_fg(buf, c);
            }
            last_fg = fg;
        }
        if bg != last_bg {
            match bg {
                Some(c) => push_bg(buf, c),
                None => buf.push_str("\x1b[49m"),
            }
            last_bg = bg;
        }
        buf.push(ch);
    }
    buf.push_str("\x1b[0m");
}

pub fn render_to_ansi(
    scene: &Scene,
    term_cols: u16,
    term_rows: u16,
    style: &RenderStyle,
) -> RenderedFrame {
    let theme = style.theme;
    let use_mini = match style.size_mode {
        SizeMode::Mini => true,
        SizeMode::Full => false,
        SizeMode::Auto => term_rows < 25,
    };
    if use_mini {
        return render_mini_to_ansi(scene, term_cols, style);
    }

    let usable_w = (term_cols as usize).saturating_sub(1).min(89);
    let width = if usable_w % 2 == 0 {
        usable_w.saturating_sub(1)
    } else {
        usable_w
    }
    .max(35);

    let max_art_rows = (term_rows as usize).saturating_sub(1).clamp(10, BASE_HEIGHT / 2);
    let target_even = (max_art_rows * 2).min(BASE_HEIGHT);
    let grid = match theme {
        Theme::TrueColor | Theme::Ansi256 => render_pixels_flat(scene, width, style),
        Theme::Ansi16 => render_pixels_terminal(scene, width, style),
    };

    let actual_art_rows = target_even / 2;
    let pad_left = style.left_padding(term_cols, width);
    let padding = " ".repeat(pad_left as usize);
    let mut lines = Vec::with_capacity(actual_art_rows);
    for ry in 0..actual_art_rows {
        let sy_t = if target_even == BASE_HEIGHT {
            ry * 2
        } else {
            (((ry * 2) as f64 + 0.5) * BASE_HEIGHT as f64 / target_even as f64)
                .floor()
                .min((BASE_HEIGHT - 1) as f64) as usize
        };
        let sy_b = if target_even == BASE_HEIGHT {
            ry * 2 + 1
        } else {
            (((ry * 2 + 1) as f64 + 0.5) * BASE_HEIGHT as f64 / target_even as f64)
                .floor()
                .min((BASE_HEIGHT - 1) as f64) as usize
        };
        let mut s = String::with_capacity(padding.len() + width * 4);
        s.push_str(&padding);
        write_row_ansi(
            &mut s,
            &grid[sy_t * width..(sy_t + 1) * width],
            &grid[sy_b * width..(sy_b + 1) * width],
            theme,
        );
        lines.push(s);
    }

    let mid = (width / 2) as u16;
    let col_min = pad_left + mid.saturating_sub(BOX_HALF_W as u16);
    let col_max = pad_left + (mid + BOX_HALF_W as u16).min(term_cols.saturating_sub(1));
    let scale_y = actual_art_rows as f64 / (BASE_HEIGHT as f64 / 2.0);
    let row_min = ((BOX_CY - BOX_HALF_H) / 2.0 * scale_y).floor().max(0.0) as u16;
    let row_max = ((BOX_CY + BOX_HALF_H) / 2.0 * scale_y).ceil() as u16;

    RenderedFrame {
        lines,
        gift_rect: Some((col_min, col_max, row_min, row_max)),
    }
}

struct MiniPalette {
    rail: ColorKey,
    pulley: ColorKey,
    pulley_hi: ColorKey,
    candies: [ColorKey; 5],
    box_edge: ColorKey,
    box_hi: ColorKey,
    liquid: ColorKey,
    gift_bot: ColorKey,
    ribbon: ColorKey,
    ribbon_hi: ColorKey,
    confetti: [ColorKey; 5],
}

fn mini_palette(theme: Theme) -> MiniPalette {
    match theme {
        Theme::Ansi16 => MiniPalette {
            rail: ColorKey::Ansi16(3),
            pulley: ColorKey::Ansi16(3),
            pulley_hi: ColorKey::Ansi16(11),
            candies: [
                ColorKey::Ansi16(9),
                ColorKey::Ansi16(10),
                ColorKey::Ansi16(14),
                ColorKey::Ansi16(11),
                ColorKey::Ansi16(13),
            ],
            box_edge: ColorKey::Ansi16(7),
            box_hi: ColorKey::Ansi16(15),
            liquid: ColorKey::Ansi16(3),
            gift_bot: ColorKey::Ansi16(11),
            ribbon: ColorKey::Ansi16(1),
            ribbon_hi: ColorKey::Ansi16(9),
            confetti: [
                ColorKey::Ansi16(9),
                ColorKey::Ansi16(10),
                ColorKey::Ansi16(14),
                ColorKey::Ansi16(11),
                ColorKey::Ansi16(13),
            ],
        },
        Theme::Ansi256 => MiniPalette {
            rail: ColorKey::Ansi256(214),
            pulley: ColorKey::Ansi256(208),
            pulley_hi: ColorKey::Ansi256(220),
            candies: [
                ColorKey::Ansi256(203),
                ColorKey::Ansi256(118),
                ColorKey::Ansi256(39),
                ColorKey::Ansi256(220),
                ColorKey::Ansi256(205),
            ],
            box_edge: ColorKey::Ansi256(252),
            box_hi: ColorKey::Ansi256(231),
            liquid: ColorKey::Ansi256(215),
            gift_bot: ColorKey::Ansi256(221),
            ribbon: ColorKey::Ansi256(160),
            ribbon_hi: ColorKey::Ansi256(203),
            confetti: [
                ColorKey::Ansi256(203),
                ColorKey::Ansi256(154),
                ColorKey::Ansi256(39),
                ColorKey::Ansi256(220),
                ColorKey::Ansi256(211),
            ],
        },
        Theme::TrueColor => MiniPalette {
            rail: ColorKey::Rgb(253, 167, 0),
            pulley: ColorKey::Rgb(253, 152, 24),
            pulley_hi: ColorKey::Rgb(255, 220, 115),
            candies: [
                ColorKey::Rgb(255, 92, 33),
                ColorKey::Rgb(166, 245, 27),
                ColorKey::Rgb(31, 196, 255),
                ColorKey::Rgb(255, 187, 28),
                ColorKey::Rgb(255, 93, 151),
            ],
            box_edge: ColorKey::Rgb(205, 208, 212),
            box_hi: ColorKey::Rgb(255, 254, 248),
            liquid: ColorKey::Rgb(251, 155, 67),
            gift_bot: ColorKey::Rgb(255, 202, 48),
            ribbon: ColorKey::Rgb(200, 48, 28),
            ribbon_hi: ColorKey::Rgb(255, 108, 59),
            confetti: [
                ColorKey::Rgb(255, 76, 78),
                ColorKey::Rgb(166, 236, 7),
                ColorKey::Rgb(43, 143, 255),
                ColorKey::Rgb(255, 199, 5),
                ColorKey::Rgb(255, 141, 169),
            ],
        },
    }
}

#[derive(Clone, Copy)]
struct MiniCell {
    ch: char,
    fg: Option<ColorKey>,
    bg: Option<ColorKey>,
}

impl Default for MiniCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: None,
            bg: None,
        }
    }
}

fn mini_confetti_burst(
    grid: &mut [MiniCell],
    width: usize,
    height: usize,
    mid: i32,
    box_half_w: i32,
    center_y: i32,
    clock: f64,
    pal: &MiniPalette,
) {
    let put = |g: &mut [MiniCell], x: i32, y: i32, ch: char, fg: ColorKey| {
        if x >= 0 && x < width as i32 && y >= 0 && y < height as i32 {
            g[y as usize * width + x as usize] = MiniCell {
                ch,
                fg: Some(fg),
                bg: None,
            };
        }
    };
    let box_left = mid - box_half_w;
    let box_right = mid + box_half_w;
    if (0.0..0.16).contains(&clock) {
        if clock < 0.12 {
            put(grid, box_left - 1, center_y, '╲', pal.confetti[3]);
            put(grid, box_right + 1, center_y, '╱', pal.confetti[3]);
        }
        if (0.04..0.18).contains(&clock) {
            put(grid, box_left - 2, center_y - 1, '*', pal.confetti[0]);
            put(grid, box_right + 2, center_y - 1, '*', pal.confetti[2]);
        }
    }
    for i in 0..18 {
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let delay = rnd(i as f64 + 53.0) * 0.14;
        let ct = clock - delay;
        if ct <= 0.0 || ct > 1.8 {
            continue;
        }
        let r1 = rnd(i as f64 + 1.0);
        let r2 = rnd(i as f64 + 4.0);
        let vx = side * (3.0 + r1 * 6.0);
        let vy = -(2.0 + r2 * 2.2);
        let fx = (mid as f64 + side * box_half_w as f64 + vx * ct).round() as i32;
        let fy = (center_y as f64 + vy * ct + 0.5 * 5.2 * ct * ct).round() as i32;
        if fx >= box_left && fx <= box_right && fy >= center_y && fy < height as i32 {
            continue;
        }
        let ch = if ct < 0.14 {
            '*'
        } else if ct < 0.70 {
            if i % 2 == 0 { '▪' } else { '▫' }
        } else {
            '·'
        };
        put(grid, fx, fy, ch, pal.confetti[i % 5]);
    }
}

fn render_mini_to_ansi(scene: &Scene, term_cols: u16, style: &RenderStyle) -> RenderedFrame {
    const FILL_BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    const HEIGHT: usize = 5;
    const INNER_W: usize = 3;
    const MINI_GAP: f64 = 3.0;

    // Leave the last terminal column free, even at the 20-column minimum.
    let usable_w = (term_cols as usize).saturating_sub(1).clamp(19, 39);
    let width = usable_w - usize::from(usable_w % 2 == 0);
    let pad_left = style.left_padding(term_cols, width);

    let mid = width / 2;
    let mid_i = mid as i32;
    let pal = mini_palette(style.theme);
    let mut grid = vec![MiniCell::default(); width * HEIGHT];

    let put = |g: &mut [MiniCell], x: i32, y: i32, ch: char, fg: Option<ColorKey>, bg: Option<ColorKey>| {
        if x >= 0 && x < width as i32 && y >= 0 && y < HEIGHT as i32 {
            g[y as usize * width + x as usize] = MiniCell { ch, fg, bg };
        }
    };

    // Use mini spacing but travel the full length of this rail, including off-screen ends.
    if scene.show_rail {
        for x in 0..width {
            put(&mut grid, x as i32, 0, '─', Some(pal.rail), None);
        }
        let sway_dx = (scene.sway_x * 0.5).round() as i32;
        let hooks = scene.hooks(width, MINI_GAP);
        let pat = scene.pattern;
        let is_top = pat == Pattern::Top;
        let is_split = pat == Pattern::SplitCenter;
        // Draw in reverse order so j=1 sits in front at center (mid) during P03 squeeze,
        // immediately revealing j=2 right after j=1 drops.
        for j in (0..4).rev() {
            let (hx, hy) = hooks[j];
            let mut mx = hx.round() as i32;
            if is_split {
                // Compress only the center squeeze to the three mini drop columns.
                let dx = hx - mid as f64;
                let normal = [1.5, 0.5, 0.5, 1.5][j] * MINI_GAP;
                if dx.abs() <= normal {
                    let squeezed = normal * P03_SQ_RATIO;
                    let target = [1.0, 0.0, 0.0, 1.0][j];
                    let u = ((dx.abs() - squeezed) / (normal - squeezed)).max(0.0);
                    let distance = target + (normal - target) * u;
                    mx = (mid as f64 + dx.signum() * distance).round() as i32;
                }
            }
            if mx < 0 || mx >= width as i32 {
                continue;
            }
            let candy = style.candy(scene.batch, j);
            let glyph = candy.glyph;
            let fg = candy.bright;
            if is_top {
                if hy < -7.5 {
                    continue;
                }
                if hy < -2.5 {
                    if scene.hanging[j] {
                        put(&mut grid, mx, 0, glyph, Some(fg), None);
                    }
                } else if hy < 2.0 {
                    put(&mut grid, mx, 0, '•', Some(pal.pulley), None);
                    if scene.hanging[j] {
                        put(&mut grid, mx, 1, glyph, Some(fg), None);
                    }
                } else {
                    let pulley_fg = if hy - RAIL_Y > 0.3 {
                        pal.pulley_hi
                    } else {
                        pal.pulley
                    };
                    put(&mut grid, mx, 0, '●', Some(pulley_fg), None);
                    if scene.hanging[j] {
                        put(&mut grid, mx, 1, glyph, Some(fg), None);
                    }
                }
            } else {
                if hy < 0.0 {
                    continue;
                }
                let pulley_fg = if hy - RAIL_Y > 0.3 {
                    pal.pulley_hi
                } else {
                    pal.pulley
                };
                put(&mut grid, mx, 0, '●', Some(pulley_fg), None);
                if scene.hanging[j] {
                    let dx = if is_split { 0 } else { sway_dx };
                    put(&mut grid, mx + dx, 1, glyph, Some(fg), None);
                }
            }
        }
    }

    // Rows 2..4: Closed 5x3 rounded box (inner width 3)
    let box_half_w = (INNER_W / 2 + 1) as i32; // 2
    let left = mid_i - box_half_w;
    let right = mid_i + box_half_w;
    let open = scene.open_progress.clamp(0.0, 1.0);

    if open < 0.90 {
        let split_dx = (open * 3.0).round() as i32;
        if open < 0.05 {
            put(&mut grid, left, 2, '╭', Some(pal.box_hi), None);
            put(&mut grid, right, 2, '╮', Some(pal.box_edge), None);
            for x in (left + 1)..right {
                let fg = if x < mid_i { pal.box_hi } else { pal.box_edge };
                put(&mut grid, x, 2, '─', Some(fg), None);
            }
            put(&mut grid, left, 3, '│', Some(pal.box_hi), None);
            put(&mut grid, right, 3, '│', Some(pal.box_edge), None);
            put(&mut grid, left, 4, '╰', Some(pal.box_edge), None);
            put(&mut grid, right, 4, '╯', Some(pal.box_edge), None);
            for x in (left + 1)..right {
                put(&mut grid, x, 4, '─', Some(pal.box_edge), None);
            }
        } else {
            // Split left/right halves outward while opening
            put(&mut grid, left - split_dx, 2, '╭', Some(pal.box_hi), None);
            put(&mut grid, right + split_dx, 2, '╮', Some(pal.box_edge), None);
            put(&mut grid, left - split_dx, 3, '│', Some(pal.box_hi), None);
            put(&mut grid, right + split_dx, 3, '│', Some(pal.box_edge), None);
            put(&mut grid, left - split_dx, 4, '╰', Some(pal.box_edge), None);
            put(&mut grid, right + split_dx, 4, '╯', Some(pal.box_edge), None);
        }

        if scene.wrap_elapsed.is_none() {
            let fill_frac = (scene.fill_level / 20.0).clamp(0.0, 1.0);
            let idx = (fill_frac * 8.0).round() as usize;
            if idx > 0 {
                let ch = FILL_BLOCKS[idx.min(8)];
                for x in (left + 1)..right {
                    put(&mut grid, x, 3, ch, Some(pal.liquid), None);
                }
            }
        } else {
            // Wrapped gift box: BYel background with connected red ribbon ─⋈─
            for x in (left + 1)..right {
                let dx = x - mid_i;
                let tx = if open > 0.05 {
                    let side = if dx < 0 { -1 } else if dx > 0 { 1 } else { 0 };
                    x + side * split_dx
                } else {
                    x
                };
                if open > 0.45 && dx == 0 {
                    continue;
                }
                if dx == 0 {
                    put(&mut grid, tx, 3, '⋈', Some(pal.ribbon_hi), Some(pal.gift_bot));
                } else {
                    put(&mut grid, tx, 3, '─', Some(pal.ribbon), Some(pal.gift_bot));
                }
            }
        }
    }

    // Falling candies (rows 1 -> 2 -> 3); P03 drops inside box opening [+1, 0, 0, -1]
    for f in &scene.falling {
        if !f.landed {
            let age = (f.elapsed / FALL).clamp(0.0, 1.0);
            let fy = if age < 0.45 {
                1
            } else if age < 0.8 {
                2
            } else {
                3
            };
            if fy < 3 || scene.fill_level < 10.0 {
                let fx = if f.start_dx != 0.0 {
                    mid_i + [1, 0, 0, -1][f.j.min(3)]
                } else {
                    mid_i
                };
                let candy = style.candy(f.batch, f.j);
                put(&mut grid, fx, fy, candy.glyph, Some(candy.bright), None);
            }
        }
    }

    // Cracker / confetti bursts on wrap completion and click-open
    if let Some(finish) = scene.wrap_elapsed {
        if (1.0..3.8).contains(&finish) {
            mini_confetti_burst(
                &mut grid,
                width,
                HEIGHT,
                mid_i,
                box_half_w,
                2,
                finish - 1.0,
                &pal,
            );
        }
    }
    if open > 0.0 && open < 0.98 {
        mini_confetti_burst(
            &mut grid,
            width,
            HEIGHT,
            mid_i,
            box_half_w,
            2,
            open * 1.4,
            &pal,
        );
    }

    // Format rows with ANSI color deduplication
    let mut lines = Vec::with_capacity(HEIGHT);
    let padding = " ".repeat(pad_left as usize);
    for ry in 0..HEIGHT {
        let mut s = String::with_capacity(padding.len() + width * 4);
        s.push_str(&padding);
        let mut last_fg: Option<ColorKey> = None;
        let mut last_bg: Option<ColorKey> = None;
        for cell in &grid[ry * width..(ry + 1) * width] {
            if cell.ch == ' ' && cell.bg.is_none() {
                if last_bg.is_some() {
                    s.push_str("\x1b[49m");
                    last_bg = None;
                }
                s.push(' ');
                continue;
            }
            if cell.fg != last_fg {
                if let Some(c) = cell.fg {
                    push_fg(&mut s, c);
                }
                last_fg = cell.fg;
            }
            if cell.bg != last_bg {
                match cell.bg {
                    Some(c) => push_bg(&mut s, c),
                    None => s.push_str("\x1b[49m"),
                }
                last_bg = cell.bg;
            }
            s.push(cell.ch);
        }
        s.push_str("\x1b[0m");
        lines.push(s);
    }

    let col_min = pad_left + (left.max(0) as u16);
    let col_max = pad_left + (right.max(0) as u16).min(term_cols.saturating_sub(1));

    RenderedFrame {
        lines,
        gift_rect: Some((col_min, col_max, 2, 4)),
    }
}

pub fn demo_scene(seconds: f64, patterns: &PatternPlan) -> Scene {
    let fill_duration = PERIOD * patterns.len() as f64;
    let batch = ((seconds / PERIOD) as usize).min(patterns.len() - 1);
    let pattern = patterns[batch];
    let t = seconds - batch as f64 * PERIOD;
    let show_rail = seconds < fill_duration - 0.12;
    let batch_rels = release_times(pattern);
    let mut hanging = [false; 4];
    for j in 0..4 {
        hanging[j] = t < batch_rels[j];
    }

    let mut fill_level = 0.0;
    let mut falling = Vec::new();
    for (k, &batch_pattern) in patterns.iter().enumerate() {
        let k_base = k as f64 * PERIOD;
        let k_rels = release_times(batch_pattern);
        for (j, &rel) in k_rels.iter().enumerate() {
            let elapsed = seconds - (k_base + rel + FALL);
            if elapsed >= 0.20 {
                fill_level += 1.0;
            } else if elapsed > 0.0 {
                let u = elapsed / 0.20;
                fill_level += u * u * (3.0 - 2.0 * u);
            }
            if k == batch {
                let age = (t - rel) / FALL;
                if (0.0..1.0).contains(&age) {
                    falling.push(FallingCandy {
                        batch: k,
                        j,
                        start_dx: release_dx(batch_pattern, j),
                        start_y: release_height_for(batch_pattern, j),
                        elapsed: t - rel,
                        landed: false,
                        rise_elapsed: 0.0,
                    });
                }
            }
        }
    }

    let finish = seconds - fill_duration;
    let wrap_elapsed = if finish >= 0.0 { Some(finish) } else { None };
    Scene {
        show_rail,
        pattern,
        batch,
        motion: HookMotion::Demo { t },
        hanging,
        sway_x: candy_sway(pattern, t),
        falling,
        fill_level,
        wrap_elapsed,
        waiting_click: false,
        open_progress: 0.0,
        anim_time: seconds,
        spinner_phase: 0.0,
        pulse_hint: false,
        failed: false,
    }
}

#[allow(dead_code)]
pub fn color_reset() -> Color {
    Color::Reset
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const PATTERNS: PatternPlan = [
        Pattern::LeftToRight, Pattern::RightToLeft, Pattern::Top,
        Pattern::SplitCenter, Pattern::LeftToRight,
    ];

    #[test]
    fn mini_hooks_enter_and_leave_beyond_the_rail_ends() {
        let style = RenderStyle::new(Theme::Ansi16, SizeMode::Auto, true);
        for pattern in [Pattern::LeftToRight, Pattern::RightToLeft, Pattern::SplitCenter] {
            let plan = [pattern; 5];
            for cols in [20, 21, 36, 59, 80, 120] {
                let frame = |scene: &Scene| render_to_ansi(scene, cols, 10, &style).lines;
                let empty_rail = |scene: &Scene| {
                    let lines = frame(scene);
                    let rail = lines[0].matches('─').count();
                    assert_eq!(rail, ((cols as usize - 2) | 1).min(39));
                    assert!(!lines[0].contains('●'));
                    assert!(!lines[1].contains(crate::config::DEFAULT_MINI_SHAPES));
                };
                let mut entry = demo_scene(0.0, &plan);
                let mut exit = demo_scene(PERIOD - 0.01, &plan);
                empty_rail(&entry);
                empty_rail(&exit);
                entry.motion = HookMotion::Live { progress: 0.0, entry: 0.0, exit: 0.0, dip: 0.0 };
                exit.motion = HookMotion::Live { progress: 3.0, entry: 1.0, exit: 2.0, dip: 0.0 };
                empty_rail(&entry);
                empty_rail(&exit);
                let settled = frame(&demo_scene(0.65, &plan));
                assert_eq!(settled[0].matches('●').count(), 4);
            }
        }
    }

    #[test]
    fn mini_centers_hooks_and_click_target_on_resize() {
        let mut style = RenderStyle::new(Theme::Ansi16, SizeMode::Mini, true);
        style.align = Align::Center;
        let scene = demo_scene(0.85, &PATTERNS);
        let visible = |line: &str| {
            let mut escape = false;
            line.chars().filter(|&c| {
                if escape {
                    escape = c != 'm';
                    false
                } else {
                    escape = c == '\x1b';
                    !escape
                }
            }).collect::<Vec<_>>()
        };
        for cols in [20, 21, 39, 40, 41, 80, 121] {
            let frame = render_to_ansi(&scene, cols, 25, &style);
            let mid = (cols - 1) / 2;
            let rail = visible(&frame.lines[0]);
            let box_top = visible(&frame.lines[2]);
            assert!(rail.len() < cols as usize);
            let hooks: Vec<_> = rail.iter().enumerate()
                .filter_map(|(i, &c)| (c == '●').then_some(i as u16))
                .collect();
            assert_eq!(hooks, [mid - 9, mid - 6, mid - 3, mid]);
            assert_eq!(box_top[mid as usize - 2], '╭');
            assert_eq!(box_top[mid as usize + 2], '╮');
            assert_eq!(frame.gift_rect, Some((mid - 2, mid + 2, 2, 4)));
        }
    }

    #[test]
    fn alignment_moves_art_and_click_target_together() {
        let scene = demo_scene(0.8, &PATTERNS);
        for (size_mode, width) in [(SizeMode::Mini, 39), (SizeMode::Full, 89)] {
            let mut style = RenderStyle::new(Theme::TrueColor, size_mode, false);
            let left = render_to_ansi(&scene, 120, 25, &style);
            let (x0, x1, y0, y1) = left.gift_rect.unwrap();
            assert_eq!(x0 + x1, width - 1);
            for (align, shift) in [(Align::Center, (120 - width) / 2), (Align::Right, 119 - width)] {
                style.align = align;
                let frame = render_to_ansi(&scene, 120, 25, &style);
                let pad = " ".repeat(shift as usize);
                for (actual, original) in frame.lines.iter().zip(&left.lines) {
                    assert_eq!(actual.strip_prefix(&pad), Some(original.as_str()));
                }
                assert_eq!(frame.gift_rect, Some((x0 + shift, x1 + shift, y0, y1)));
                let narrow = render_to_ansi(&scene, width + 1, 25, &style);
                assert_eq!(narrow.lines, left.lines);
                assert_eq!(narrow.gift_rect, left.gift_rect);
            }
        }
    }

    #[test]
    fn demo_uses_selected_release_times_for_each_batch() {
        use Pattern::*;
        let patterns = [SplitCenter, LeftToRight, Top, Top, RightToLeft];
        let early = demo_scene(1.05, &patterns);
        assert!(early.falling.is_empty());
        assert!(early.hanging[0]);
        let split = demo_scene(1.25, &patterns);
        assert_eq!(split.falling[0].start_dx, 0.48);
        let next = demo_scene(PERIOD + 1.05, &patterns);
        assert_eq!(next.fill_level, 4.0);
        assert_eq!(next.falling[0].start_dx, 0.0);
        assert_eq!(next.pattern, LeftToRight);
    }

    #[test]
    fn one_in_ten_slots_draws_each_candy_independently() {
        let draws = [7, 4, 4, 1];
        let results = (0..10).map(|roll| batch_shapes(roll, draws)).collect::<Vec<_>>();
        assert_eq!(results.iter().filter(|&&v| v == [7; 4]).count(), 9);
        assert_eq!(results.iter().filter(|&&v| v == draws).count(), 1);
    }

    #[test]
    fn custom_mini_shapes_survive_release_and_resize() {
        for rainbow in [false, true] {
            let cfg = AppConfig { mini_shapes: vec!['@'], rainbow, ..AppConfig::default() };
            let style = RenderStyle::from_config(&cfg);
            assert!(style.candies.iter().all(|c| c.glyph == '@' && c.shape < 5));
            for t in [0.85, 1.08] {
                let scene = demo_scene(t, &PATTERNS);
                let mini = render_to_ansi(&scene, 80, 10, &style);
                assert_eq!(mini.lines.iter().map(|l| l.matches('@').count()).sum::<usize>(), 4);
                let full = render_to_ansi(&scene, 80, 25, &style);
                assert!(!full.lines.iter().any(|l| l.contains('@')));
                assert_eq!(mini.lines, render_to_ansi(&scene, 80, 10, &style).lines);
            }
        }
    }

    #[test]
    fn rainbow_keeps_bright_distinct_hues() {
        let (red, _) = rainbow_color(Theme::TrueColor, 0, 0);
        assert_eq!(red, ([202.0, 3.0, 3.0], [255.0, 31.0, 31.0]));
        for theme in [Theme::TrueColor, Theme::Ansi256, Theme::Ansi16] {
            for start in 0..360 {
                let seed = if theme == Theme::TrueColor { start << 55 } else { start };
                let cfg = AppConfig { theme, ..AppConfig::default() };
                let style = RenderStyle::from_color_seed(&cfg, Some(seed));
                let mut seen = Vec::new();
                for (i, candy) in style.candies.iter().enumerate() {
                    let (shadow, light) = candy.ramp;
                    assert!(shadow.contains(&3.0) && shadow.contains(&202.0));
                    assert!(light.contains(&31.0) && light.contains(&255.0));
                    if theme == Theme::Ansi16 {
                        let (dark, bright) = candy.ansi_pair();
                        assert!((9..=14).contains(&bright));
                        assert_eq!(dark + 8, bright);
                        if i >= 6 {
                            assert_eq!(candy.bright, seen[i % 6]);
                            continue;
                        }
                    }
                    assert!(!seen.contains(&candy.bright));
                    seen.push(candy.bright);
                }
            }
        }
    }

    #[test]
    fn rainbow_follows_candy_through_release_and_resize() {
        let cfg = AppConfig { theme: Theme::Ansi16, ..AppConfig::default() };
        let style = RenderStyle::from_color_seed(&cfg, Some(4));
        for batch in 0..5 {
            let release = PERIOD * batch as f64 + release_times(PATTERNS[batch])[0];
            let (dark, bright) = style.candy(batch, 0).ansi_pair();
            for t in [release - 0.03, release + 0.03] {
                let scene = demo_scene(t, &PATTERNS);
                let mini = render_to_ansi(&scene, 90, 10, &style);
                let full = render_to_ansi(&scene, 90, 25, &style);
                let bright_code = format!("\x1b[{}m", 90 + bright - 8);
                let dark_code = format!("\x1b[{}m", 30 + dark);
                assert!(mini.lines[1].contains(&bright_code));
                assert!(full.lines.iter().any(|line| line.contains(&bright_code)));
                assert!(full.lines.iter().any(|line| line.contains(&dark_code)));
            }
        }
    }

    #[test]
    fn renders_all_three_themes_and_dynamic_sizes() {
        let s = demo_scene(1.1, &PATTERNS);
        let f_orig = render_to_ansi(&s, 90, 25, &RenderStyle::new(Theme::TrueColor, SizeMode::Full, false));
        assert_eq!(f_orig.lines.len(), 24);
        assert!(f_orig.lines.iter().any(|l| l.contains('─')));
        assert!(f_orig.lines.iter().any(|l| l.contains("38;2;")));

        let f_256 = render_to_ansi(&s, 90, 25, &RenderStyle::new(Theme::Ansi256, SizeMode::Full, false));
        assert_eq!(f_256.lines.len(), 24);
        assert!(f_256.lines.iter().any(|l| l.contains("38;5;")));
        assert!(f_256.lines.iter().all(|l| !l.contains("38;2;") && !l.contains("48;2;")));

        let f_16 = render_to_ansi(&s, 90, 25, &RenderStyle::new(Theme::Ansi16, SizeMode::Full, false));
        assert_eq!(f_16.lines.len(), 24);
        assert!(f_16
            .lines
            .iter()
            .all(|l| !l.contains("38;2;") && !l.contains("48;2;") && !l.contains("38;5;") && !l.contains("48;5;")));
        assert!(f_16.lines.iter().all(|l| !l.contains("\x1b[30m") && !l.contains("\x1b[40m")));

        let f_auto_full = render_to_ansi(&s, 90, 25, &RenderStyle::new(Theme::TrueColor, SizeMode::Auto, false));
        assert_eq!(f_auto_full.lines.len(), 24);

        let f_auto_mini = render_to_ansi(&s, 60, 16, &RenderStyle::new(Theme::TrueColor, SizeMode::Auto, false));
        assert_eq!(f_auto_mini.lines.len(), 5);

        let f_mini_16 = render_to_ansi(&s, 60, 25, &RenderStyle::new(Theme::Ansi16, SizeMode::Mini, false));
        assert_eq!(f_mini_16.lines.len(), 5);
        assert!(f_mini_16
            .lines
            .iter()
            .all(|l| !l.contains("38;2;") && !l.contains("48;2;") && !l.contains("38;5;") && !l.contains("48;5;")));

        let f_mini_256 = render_to_ansi(&s, 60, 25, &RenderStyle::new(Theme::Ansi256, SizeMode::Mini, false));
        assert_eq!(f_mini_256.lines.len(), 5);
        assert!(f_mini_256.lines.iter().any(|l| l.contains("38;5;")));

        let f_wrap = render_to_ansi(&demo_scene(17.1, &PATTERNS), 60, 10, &RenderStyle::new(Theme::Ansi16, SizeMode::Mini, false));
        assert_eq!(f_wrap.lines.len(), 5);
        assert!(f_wrap.lines.iter().any(|l| l.contains('⋈')));

        let f_top = render_to_ansi(&demo_scene(PERIOD * 2.0 + 0.13, &PATTERNS), 60, 10, &RenderStyle::new(Theme::Ansi16, SizeMode::Mini, false));
        assert_eq!(f_top.lines.len(), 5);
        assert!(f_top.lines.iter().any(|l| l.contains('•')));

        let p03_scene = demo_scene(PERIOD * 3.0 + 1.25, &PATTERNS);
        assert_eq!(p03_scene.batch, 3);
        assert!(!p03_scene.falling.is_empty());
        assert!((p03_scene.falling[0].start_dx - 0.48).abs() < 1e-6);
        let f_p03_mini = render_to_ansi(&p03_scene, 60, 10, &RenderStyle::new(Theme::Ansi16, SizeMode::Mini, false));
        assert_eq!(f_p03_mini.lines.len(), 5);
    }

    #[test]
    fn rgb_to_ansi256_maps_cube_and_gray_accurately() {
        // Pure orange-amber rail (#fda700) -> cube (5, 3, 0) = 16 + 180 + 18 = 214
        assert_eq!(rgb_to_ansi256(253, 167, 0), 214);
        // Mid-neutral grey -> grayscale ramp 232..=255
        let g = rgb_to_ansi256(128, 128, 128);
        assert!((232..=255).contains(&g), "expected grayscale ramp, got {g}");
        // Bright white -> 231 (5,5,5)
        assert_eq!(rgb_to_ansi256(255, 255, 255), 231);
    }

    #[test]
    fn ansi_rle_deduplicates_rail_colors() {
        let s = demo_scene(0.2, &PATTERNS);
        let f = render_to_ansi(&s, 90, 25, &RenderStyle::new(Theme::TrueColor, SizeMode::Full, false));
        let rail_row = f.lines.iter().find(|l| l.contains('─')).unwrap();
        let esc_count = rail_row.matches("\x1b[38;2;").count();
        assert!(esc_count < 25, "expected deduplicated ANSI, got {esc_count}");
    }

    #[test]
    fn frame_render_is_fast() {
        let style = RenderStyle::new(Theme::TrueColor, SizeMode::Full, false);
        let _ = render_to_ansi(&demo_scene(1.0, &PATTERNS), 90, 25, &style);
        let t0 = Instant::now();
        for i in 0..60 {
            let s = demo_scene(i as f64 * 0.3, &PATTERNS);
            let _ = render_to_ansi(&s, 90, 25, &style);
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
        let limit = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
        assert!(avg_ms < limit, "render too slow: {avg_ms:.2} ms/frame (limit {limit})");
    }
}
