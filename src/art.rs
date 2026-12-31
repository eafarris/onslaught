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
    font: Font,
}

/// "Px437 Sigma RM 8x8" from VileR's Ultimate Oldschool PC Font Pack
/// (int10h.org), CC BY-SA 4.0 (fonts/Sigma-CC-BY-SA-4.0.txt).
const FONT_TTF: &[u8] = include_bytes!("../fonts/Px437_Sigma_RM_8x8.ttf");
/// Em size as a fraction of the nominal text size (each glyph is one em wide).
const FONT_K: f32 = 0.7;
/// The font is an 8x8 pixel grid; its em is 8 font pixels.
const FONT_GRID: f32 = 8.0;
/// Text never runs wider than this (the playfield is 600 wide).
const MAX_TEXT_W: f32 = 580.0;

thread_local! {
    static ART: Cell<Option<&'static Art>> = const { Cell::new(None) };
    static TEXT_K: Cell<f32> = const { Cell::new(1.0) };
}

/// Device pixels per playfield unit, so text is rasterised crisply.
pub fn set_text_k(k: f32) {
    TEXT_K.with(|c| c.set(k.max(0.25)));
}

/// Arcade style: everything in capitals, except the multiplier "x".
fn arcade(s: &str) -> String {
    s.chars().map(|c| if c == 'x' { c } else { c.to_ascii_uppercase() }).collect()
}

/// Font size in device pixels and the scale back to playfield units. The
/// device size is a multiple of 8 so every font pixel covers whole screen
/// pixels (crisp, no smearing); lines too wide for the field step down.
fn font_layout(font: &Font, s: &str, size: f32) -> (u16, f32, f32) {
    let k = TEXT_K.with(|c| c.get());
    let mut dev = ((size * FONT_K * k) / FONT_GRID).round().max(1.0) * FONT_GRID;
    loop {
        let fs = dev.min(800.0) as u16;
        let sc = 1.0 / k;
        let w = measure_text(s, Some(font), fs, sc).width;
        if w <= MAX_TEXT_W || dev <= FONT_GRID {
            return (fs, sc, w);
        }
        dev -= FONT_GRID;
    }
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
        let mut font = load_ttf_font_from_bytes(FONT_TTF).expect("bundled font");
        font.set_filter(FilterMode::Nearest);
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
            font,
        }
    }

    pub fn text_width(s: &str, size: f32) -> f32 {
        font_layout(&art().font, &arcade(s), size).2
    }

    /// Draw text with its baseline at y (like draw_text).
    pub fn text(&self, s: &str, x: f32, y: f32, size: f32, color: Color, center: bool) {
        let s = arcade(s);
        let (fs, sc, w) = font_layout(&self.font, &s, size);
        let x = if center { x - w / 2.0 } else { x };
        draw_text_ex(
            &s,
            x,
            y,
            TextParams { font: Some(&self.font), font_size: fs, font_scale: sc, color, ..Default::default() },
        );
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
