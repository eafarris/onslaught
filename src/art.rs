//! 80s coin-op look: a fixed pixel grid, a small saturated palette, chunky
//! sprites, a 5x7 bitmap font and CRT scanlines. Everything is drawn at the
//! device's full resolution, but on a grid of PX-unit "art pixels" with
//! nearest-neighbour filtering, so assets stay crisp and blocky.

use macroquad::prelude::*;
use std::cell::Cell;

/// One art pixel, in playfield units (the playfield is 600x1000 → 300x500 art pixels).
pub const PX: f32 = 2.0;

// ---- palette (arcade-style: few colours, fully saturated) ----
pub const C_BLACK: Color = Color::new(0.0, 0.0, 0.0, 1.0);
pub const C_WHITE: Color = Color::new(1.0, 1.0, 1.0, 1.0);
pub const C_RED: Color = Color::new(1.0, 0.13, 0.2, 1.0);
pub const C_DRED: Color = Color::new(0.5, 0.0, 0.1, 1.0);
pub const C_ORANGE: Color = Color::new(1.0, 0.55, 0.0, 1.0);
pub const C_YELLOW: Color = Color::new(1.0, 0.87, 0.0, 1.0);
pub const C_GREEN: Color = Color::new(0.15, 0.95, 0.25, 1.0);
pub const C_DGREEN: Color = Color::new(0.0, 0.45, 0.12, 1.0);
pub const C_CYAN: Color = Color::new(0.0, 0.9, 1.0, 1.0);
pub const C_BLUE: Color = Color::new(0.13, 0.33, 1.0, 1.0);
pub const C_DBLUE: Color = Color::new(0.04, 0.08, 0.35, 1.0);
pub const C_PURPLE: Color = Color::new(0.65, 0.2, 1.0, 1.0);
pub const C_DPURPLE: Color = Color::new(0.28, 0.05, 0.5, 1.0);
pub const C_SKIN: Color = Color::new(1.0, 0.75, 0.5, 1.0);
pub const C_GREY: Color = Color::new(0.55, 0.55, 0.62, 1.0);
pub const C_DGREY: Color = Color::new(0.25, 0.25, 0.32, 1.0);
pub const C_BROWN: Color = Color::new(0.7, 0.38, 0.1, 1.0);
pub const C_DBROWN: Color = Color::new(0.35, 0.16, 0.03, 1.0);

fn pal(c: char) -> Option<Color> {
    Some(match c {
        'k' => C_BLACK,
        'w' => C_WHITE,
        'R' => C_RED,
        'r' => C_DRED,
        'O' => C_ORANGE,
        'Y' => C_YELLOW,
        'G' => C_GREEN,
        'g' => C_DGREEN,
        'C' => C_CYAN,
        'B' => C_BLUE,
        'b' => C_DBLUE,
        'P' => C_PURPLE,
        'p' => C_DPURPLE,
        's' => C_SKIN,
        'E' => C_GREY,
        'e' => C_DGREY,
        'N' => C_BROWN,
        'n' => C_DBROWN,
        _ => return None,
    })
}

// ---- hand-drawn sprites ----
const SOLDIER_A: [&str; 9] = [
    ".....e.", //
    ".ggg.e.", //
    "gGGGge.", //
    ".sss.e.", //
    "GGGGGe.", //
    "GgGGGG.", //
    ".GGGG..", //
    ".G..G..", //
    ".n..n..", //
];
const SOLDIER_B: [&str; 9] = [
    ".....e.", //
    ".ggg.e.", //
    "gGGGge.", //
    ".sss.e.", //
    "GGGGGe.", //
    "GgGGGG.", //
    ".GGGG..", //
    "..GG...", //
    ".n..n..", //
];
const GRUNT_A: [&str; 10] = [
    "...rrrr...", //
    ".rrRRRRrr.", //
    "rRRRRRRRRr", //
    "RRwwRRwwRR", //
    "RRwkRRwkRR", //
    "RRRRRRRRRR", //
    "RRRkkkkRRR", //
    ".RRRRRRRR.", //
    ".R..RR..R.", //
    "R...RR...R", //
];
const GRUNT_B: [&str; 10] = [
    "...rrrr...", //
    ".rrRRRRrr.", //
    "rRRRRRRRRr", //
    "RRwwRRwwRR", //
    "RRkwRRkwRR", //
    "RRRRRRRRRR", //
    "RRRRkkRRRR", //
    ".RRRRRRRR.", //
    "..R.RR.R..", //
    ".R..RR..R.", //
];
const RUNNER_A: [&str; 9] = [
    "O......O", //
    "OO....OO", //
    "OOOYYOOO", //
    ".OOwwOO.", //
    ".OOkkOO.", //
    "..OOOO..", //
    "..OYYO..", //
    "...OO...", //
    "...YY...", //
];
const RUNNER_B: [&str; 9] = [
    "Y......Y", //
    "OO....OO", //
    "OOOYYOOO", //
    ".OOwwOO.", //
    ".OOkkOO.", //
    "..OOOO..", //
    "..OYYO..", //
    "...OO...", //
    "...OO...", //
];
const SHOT: [&str; 6] = [
    "..RR..", //
    ".RwwR.", //
    "RwwwwR", //
    "RwwwwR", //
    ".RwwR.", //
    "..RR..", //
];

/// A sprite: its texture plus a white silhouette for hit flashes.
pub struct Sprite {
    pub tex: Texture2D,
    pub white: Texture2D,
    pub w: f32, // in art pixels
    pub h: f32,
}

fn tex_from(img: &Image) -> Texture2D {
    let t = Texture2D::from_image(img);
    t.set_filter(FilterMode::Nearest);
    t
}

fn sprite_from_image(img: Image) -> Sprite {
    let mut white = img.clone();
    for y in 0..img.height() as u32 {
        for x in 0..img.width() as u32 {
            let a = img.get_pixel(x, y).a;
            white.set_pixel(x, y, Color::new(1.0, 1.0, 1.0, a));
        }
    }
    Sprite { w: img.width() as f32, h: img.height() as f32, tex: tex_from(&img), white: tex_from(&white) }
}

fn sprite_from_rows(rows: &[&str]) -> Sprite {
    let h = rows.len() as u16;
    let w = rows[0].len() as u16;
    let mut img = Image::gen_image_color(w, h, Color::new(0.0, 0.0, 0.0, 0.0));
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if let Some(c) = pal(ch) {
                img.set_pixel(x as u32, y as u32, c);
            }
        }
    }
    sprite_from_image(img)
}

fn blank(w: u16, h: u16) -> Image {
    Image::gen_image_color(w, h, Color::new(0.0, 0.0, 0.0, 0.0))
}

// ---- generated sprites (too big to draw by hand) ----

/// Brute: an armoured block with a visor and rivets. 22x22.
fn gen_brute() -> Image {
    let n = 22u32;
    let mut img = blank(n as u16, n as u16);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x.min(n - 1 - x), y.min(n - 1 - y));
            if dx + dy < 3 {
                continue; // clipped corners
            }
            let edge = dx == 0 || dy == 0 || dx + dy == 3;
            let c = if edge {
                C_DPURPLE
            } else if dy == 1 || dx == 1 {
                Color::new(0.82, 0.5, 1.0, 1.0)
            } else {
                C_PURPLE
            };
            img.set_pixel(x, y, c);
        }
    }
    // visor slit with glowing eyes
    for x in 4..18 {
        for y in 8..12 {
            img.set_pixel(x, y, C_DPURPLE);
        }
    }
    for (x0, x1) in [(5, 9), (13, 17)] {
        for x in x0..x1 {
            img.set_pixel(x, 9, C_YELLOW);
            img.set_pixel(x, 10, C_ORANGE);
        }
    }
    // mouth grill
    for x in (6..16).step_by(2) {
        for y in 14..18 {
            img.set_pixel(x, y, C_DPURPLE);
        }
    }
    // rivets
    for (x, y) in [(3, 3), (18, 3), (3, 18), (18, 18)] {
        img.set_pixel(x, y, C_WHITE);
    }
    img
}

/// Boss: a big symmetric alien mothership. 72x72; `frame` pulses the core.
fn gen_boss(frame: u32) -> Image {
    let n = 72i32;
    let mut img = blank(n as u16, n as u16);
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 - c, y as f32 - c);
            // hexagon distance (flat top)
            let ax = fx.abs();
            let ay = fy.abs();
            let hex = (ax * 0.866 + ay * 0.5).max(ay);
            let r = (fx * fx + fy * fy).sqrt();
            let col = if hex > 35.5 {
                continue;
            } else if hex > 33.0 {
                C_DRED
            } else if hex > 31.0 {
                Color::new(1.0, 0.45, 0.45, 1.0)
            } else if r < 7.0 + frame as f32 * 1.5 {
                if r < 3.5 { C_WHITE } else { C_YELLOW }
            } else if r < 12.0 {
                C_ORANGE
            } else if r < 15.0 {
                C_BLACK
            } else if r < 20.0 {
                // rotating-looking teeth ring
                let a = fy.atan2(fx);
                if ((a * 6.0 / std::f32::consts::PI + frame as f32 * 0.5).floor() as i32) % 2 == 0 { C_DRED } else { C_RED }
            } else if r < 22.0 {
                C_BLACK
            } else {
                // armour plating with seams
                let seam = (fx.abs() < 1.0) || (fy.abs() < 1.0) || ((fx.abs() - fy.abs()).abs() < 1.0);
                if seam { C_DRED } else { C_RED }
            };
            img.set_pixel(x as u32, y as u32, col);
        }
    }
    // menacing eyes on the upper plates
    for (ex, ey) in [(22, 18), (46, 18)] {
        for y in ey..ey + 4 {
            for x in ex..ex + 5 {
                img.set_pixel(x as u32, y as u32, if y == ey + 3 { C_ORANGE } else { C_YELLOW });
            }
        }
    }
    img
}

/// Crates: 24x24, wooden (upgrades) or steel blue (special weapons).
fn gen_crate(special: bool) -> Image {
    let n = 24u32;
    let (frame, plank, dark) = if special {
        (C_DBLUE, Color::new(0.35, 0.55, 0.85, 1.0), Color::new(0.15, 0.28, 0.55, 1.0))
    } else {
        (C_DBROWN, C_BROWN, Color::new(0.5, 0.25, 0.05, 1.0))
    };
    let mut img = blank(n as u16, n as u16);
    for y in 0..n {
        for x in 0..n {
            let border = x < 2 || y < 2 || x >= n - 2 || y >= n - 2;
            let diag = (x as i32 - y as i32).abs() <= 1;
            let c = if border || diag {
                frame
            } else if (y / 4) % 2 == 0 {
                plank
            } else {
                dark
            };
            img.set_pixel(x, y, c);
        }
    }
    for (x, y) in [(3, 3), (n - 4, 3), (3, n - 4), (n - 4, n - 4)] {
        img.set_pixel(x, y, C_YELLOW);
    }
    img
}

/// Boss reward medal: a gold hexagon with a white rim. 30x30.
fn gen_medal() -> Image {
    let n = 30i32;
    let mut img = blank(n as u16, n as u16);
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (ax, ay) = ((x as f32 - c).abs(), (y as f32 - c).abs());
            let hex = (ax * 0.5 + ay * 0.866).max(ax);
            let col = if hex > 14.6 {
                continue;
            } else if hex > 13.0 {
                C_WHITE
            } else if hex > 11.5 {
                C_ORANGE
            } else {
                C_YELLOW
            };
            img.set_pixel(x as u32, y as u32, col);
        }
    }
    img
}

// ---- 5x7 bitmap font ----
fn glyph(ch: char) -> Option<[&'static str; 7]> {
    Some(match ch {
        'A' => ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
        'B' => ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
        'C' => ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
        'D' => ["11110", "10001", "10001", "10001", "10001", "10001", "11110"],
        'E' => ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
        'F' => ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
        'G' => ["01110", "10001", "10000", "10111", "10001", "10001", "01111"],
        'H' => ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
        'I' => ["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
        'J' => ["00111", "00010", "00010", "00010", "00010", "10010", "01100"],
        'K' => ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
        'L' => ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
        'M' => ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
        'N' => ["10001", "10001", "11001", "10101", "10011", "10001", "10001"],
        'O' => ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
        'P' => ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
        'Q' => ["01110", "10001", "10001", "10001", "10101", "10010", "01101"],
        'R' => ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
        'S' => ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
        'T' => ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
        'U' => ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
        'V' => ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
        'W' => ["10001", "10001", "10001", "10101", "10101", "10101", "01010"],
        'X' => ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
        'Y' => ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
        'Z' => ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
        '0' => ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
        '1' => ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
        '2' => ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
        '3' => ["11111", "00010", "00100", "00010", "00001", "10001", "01110"],
        '4' => ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
        '5' => ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
        '6' => ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
        '7' => ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
        '8' => ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
        '9' => ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
        '+' => ["00000", "00100", "00100", "11111", "00100", "00100", "00000"],
        '-' => ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
        '.' => ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
        ',' => ["00000", "00000", "00000", "00000", "01100", "00100", "01000"],
        ':' => ["00000", "01100", "01100", "00000", "01100", "01100", "00000"],
        '!' => ["00100", "00100", "00100", "00100", "00100", "00000", "00100"],
        '?' => ["01110", "10001", "00001", "00010", "00100", "00000", "00100"],
        '/' => ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
        '\'' => ["00100", "00100", "01000", "00000", "00000", "00000", "00000"],
        '%' => ["11000", "11001", "00010", "00100", "01000", "10011", "00011"],
        '(' => ["00010", "00100", "01000", "01000", "01000", "00100", "00010"],
        ')' => ["01000", "00100", "00010", "00010", "00010", "00100", "01000"],
        // a small "x" for multipliers (x2, x3)
        'x' => ["00000", "00000", "10001", "01010", "00100", "01010", "10001"],
        _ => return None,
    })
}

const FONT_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-.,:!?/'%()x";

pub struct Art {
    pub soldier: [Sprite; 2],
    pub grunt: [Sprite; 2],
    pub runner: [Sprite; 2],
    pub brute: Sprite,
    pub boss: [Sprite; 2],
    pub crate_wood: Sprite,
    pub crate_steel: Sprite,
    pub medal: Sprite,
    pub shot: Sprite,
    font: Texture2D,
}

thread_local! {
    static ART: Cell<Option<&'static Art>> = const { Cell::new(None) };
}

/// The game's art, built once (needs the GL context, so call after startup).
pub fn art() -> &'static Art {
    ART.with(|a| {
        if let Some(art) = a.get() {
            return art;
        }
        let art: &'static Art = Box::leak(Box::new(Art::build()));
        a.set(Some(art));
        art
    })
}

impl Art {
    fn build() -> Art {
        // font atlas: one 8x10 cell per glyph (glyph at 1,1), padded so
        // nearest sampling never picks up a neighbour's edge
        let n = FONT_CHARS.chars().count() as u16;
        let mut fimg = blank(8 * n, 10);
        for (i, ch) in FONT_CHARS.chars().enumerate() {
            if let Some(rows) = glyph(ch) {
                for (y, row) in rows.iter().enumerate() {
                    for (x, b) in row.chars().enumerate() {
                        if b == '1' {
                            fimg.set_pixel((i * 8 + 1 + x) as u32, (y + 1) as u32, C_WHITE);
                        }
                    }
                }
            }
        }
        Art {
            soldier: [sprite_from_rows(&SOLDIER_A), sprite_from_rows(&SOLDIER_B)],
            grunt: [sprite_from_rows(&GRUNT_A), sprite_from_rows(&GRUNT_B)],
            runner: [sprite_from_rows(&RUNNER_A), sprite_from_rows(&RUNNER_B)],
            brute: sprite_from_image(gen_brute()),
            boss: [sprite_from_image(gen_boss(0)), sprite_from_image(gen_boss(1))],
            crate_wood: sprite_from_image(gen_crate(false)),
            crate_steel: sprite_from_image(gen_crate(true)),
            medal: sprite_from_image(gen_medal()),
            shot: sprite_from_rows(&SHOT),
            font: tex_from(&fimg),
        }
    }

    /// Glyph pixel size for a nominal text size (roughly a TTF point size).
    pub fn text_px(size: f32) -> f32 {
        (size / 10.0).round().max(2.0)
    }

    pub fn text_width(s: &str, size: f32) -> f32 {
        let p = Self::text_px(size);
        let n = s.chars().count() as f32;
        if n == 0.0 { 0.0 } else { n * 6.0 * p - p }
    }

    /// Draw text with its baseline at y (like draw_text). Lowercase letters
    /// other than the multiplier x are shown as capitals, arcade style.
    pub fn text(&self, s: &str, x: f32, y: f32, size: f32, color: Color, center: bool) {
        let p = Self::text_px(size);
        let mut cx = if center { x - Self::text_width(s, size) / 2.0 } else { x };
        cx = snap(cx);
        let top = snap(y - 7.0 * p);
        for ch in s.chars() {
            let ch = if ch == 'x' { ch } else { ch.to_ascii_uppercase() };
            if let Some(i) = FONT_CHARS.chars().position(|c| c == ch) {
                draw_texture_ex(
                    &self.font,
                    cx,
                    top,
                    color,
                    DrawTextureParams {
                        dest_size: Some(vec2(6.0 * p, 8.0 * p)),
                        source: Some(Rect::new(i as f32 * 8.0 + 1.0, 1.0, 6.0, 8.0)),
                        ..Default::default()
                    },
                );
            }
            cx += 6.0 * p;
        }
    }
}

/// Snap a coordinate to the art-pixel grid.
pub fn snap(v: f32) -> f32 {
    (v / PX).round() * PX
}

/// Draw a sprite centred at (x, y), `scale` art pixels per sprite pixel.
pub fn spr(s: &Sprite, x: f32, y: f32, scale: f32, flash: bool, tint: Color) {
    let (w, h) = (s.w * PX * scale, s.h * PX * scale);
    draw_texture_ex(
        if flash { &s.white } else { &s.tex },
        snap(x - w / 2.0),
        snap(y - h / 2.0),
        tint,
        DrawTextureParams { dest_size: Some(vec2(w, h)), ..Default::default() },
    );
}

/// A ring made of art pixels.
pub fn pixel_ring(x: f32, y: f32, r: f32, color: Color) {
    let n = ((std::f32::consts::TAU * r) / PX).ceil().max(8.0) as usize;
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        draw_rectangle(snap(x + a.cos() * r), snap(y + a.sin() * r), PX, PX, color);
    }
}

/// CRT scanlines across the playfield: a darker band on every art-pixel row.
pub fn scanlines(w: f32, h: f32) {
    let c = Color::new(0.0, 0.0, 0.0, 0.22);
    let mut y = 0.0;
    while y < h {
        draw_rectangle(0.0, y + PX * 0.5, w, PX * 0.5, c);
        y += PX;
    }
}
