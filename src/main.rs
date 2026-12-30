//! Onslaught — a vertical "crowd shooter": steer a squad left/right, hold back
//! a massive descending horde, pick gates that grow your squad, squeeze through
//! choke walls, and break crates for upgrades.
//!
//! The horde is run by an adaptive director: it spends a "hit-point budget"
//! proportional to your squad's firepower and watches how close the front of
//! the horde gets to you, so the game always sits just short of overwhelming.

use macroquad::prelude::*;
use macroquad::rand::gen_range;

// Logical playfield (portrait). Everything is simulated in these units and the
// camera scales it to fit whatever screen we're on.
const W: f32 = 600.0;
const H: f32 = 1000.0;
const SQUAD_Y: f32 = 880.0;
const LEVEL_LEN: f32 = 50.0;
const GATE_H: f32 = 56.0;
const WORLD_SPEED: f32 = 72.0; // gates, walls, crates scroll at this speed (the horde is faster)
const MAX_SHOOTERS: usize = 24;
const MAX_VISIBLE: usize = 110;
const MAX_SQUAD: i32 = 5000;
const START_SQUAD: i32 = 20;
const MAX_ENEMIES: usize = 520;
const SMALL_GAP_HW: f32 = 70.0; // openings narrower than 140 count as small
const LOAD_BASE: f32 = 2.2; // seconds of effective fire the horde on screen should represent
const MAX_PARTICLES: usize = 1600;

// spatial grid (for bullets and crowd separation)
const CELL: f32 = 40.0;
const GRID_TOP: f32 = -240.0;
const GW: usize = 15;
const GH: usize = 35;

const BG: Color = Color::new(0.043, 0.051, 0.078, 1.0);
const ROAD: Color = Color::new(0.09, 0.10, 0.14, 1.0);
const SOLDIER: Color = Color::new(0.35, 0.85, 0.45, 1.0);
const SOLDIER_DARK: Color = Color::new(0.15, 0.45, 0.22, 1.0);
const SKIN: Color = Color::new(0.98, 0.83, 0.65, 1.0);
const GOOD: Color = Color::new(0.25, 0.65, 1.0, 1.0);
const BAD: Color = Color::new(1.0, 0.28, 0.32, 1.0);
const GOLD: Color = Color::new(1.0, 0.82, 0.25, 1.0);
const CONCRETE: Color = Color::new(0.36, 0.38, 0.44, 1.0);
const CONCRETE_DARK: Color = Color::new(0.2, 0.21, 0.26, 1.0);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Grunt,
    Runner,
    Brute,
    Boss,
}

struct Enemy {
    id: u32,
    pos: Vec2,
    hp: f32,
    max_hp: f32,
    speed: f32,
    r: f32,
    power: i32,
    kind: Kind,
    flash: f32,
    t: f32,
    cd: f32,
    summon_cd: f32,
    phase: f32,
    drops: u8, // boss: how many of its eighths have paid out
}

struct Bullet {
    pos: Vec2,
    vel: Vec2,
    dmg: f32,
    pierce: u8,
    last: u32, // id of the last enemy pierced, so we don't hit it twice
    gated: bool, // already counted toward a gate it flew through
}

/// Missiles: slow, lightly homing, explode with area damage.
struct Missile {
    pos: Vec2,
    vel: Vec2,
    dmg: f32,
    radius: f32,
    target: u32,
    life: f32,
}

struct Blast {
    pos: Vec2,
    r: f32,
    life: f32,
}

struct Shot {
    pos: Vec2,
    vel: Vec2,
}

/// A reward the boss drops each time it loses an eighth of its hp.
/// It falls toward the squad and is caught by steering under it.
#[derive(Clone, Copy)]
enum Reward {
    Mul(i32),
    Troops(i32),
}

struct Loot {
    pos: Vec2,
    reward: Reward,
    t: f32,
}

#[derive(Clone, Copy)]
enum GateOp {
    Add(f32),
    Mul(i32),
}

struct Gate {
    x: f32,
    w: f32,
    y: f32,
    op: GateOp,
    flash: f32,
    used: Option<bool>, // Some(true) = squad went through it
    max_add: f32,       // gunfire can't pump an Add gate past this
}

/// A choke point: solid concrete across the field except for a gap.
/// A choke point: solid concrete across the field except for one or more
/// gaps. Mazes are several thin walls in a row with staggered gaps.
struct Wall {
    y: f32, // top edge
    len: f32,
    gaps: Vec<(f32, f32)>, // (center, half-width), sorted by center
    entered: bool,
    gap_idx: usize, // the gap the squad committed to
    maze: bool,
    strip_acc: f32, // enemies owed to the concrete for overcrowding a gap
    heat: f32,      // 0..1, from gunfire; burns from the bottom face upward
    slim_min: i32,  // squeezing through won't take the squad below this
}

impl Wall {
    fn gap_lohi(&self, i: usize) -> (f32, f32) {
        let (c, hw) = self.gaps[i];
        (c - hw, c + hw)
    }
    fn nearest_gap(&self, x: f32) -> usize {
        let mut best = 0;
        let mut bd = f32::MAX;
        for (i, &(c, hw)) in self.gaps.iter().enumerate() {
            let d = ((x - c).abs() - hw).max(0.0);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }
    fn solid_at(&self, x: f32) -> bool {
        !self.gaps.iter().any(|&(c, hw)| (x - c).abs() <= hw)
    }
    fn spans(&self, y: f32, pad: f32) -> bool {
        y >= self.y - pad && y <= self.y + self.len + pad
    }
}

/// Can something of radius `r` stand at (x, y) without being inside a wall?
fn x_free(walls: &[Wall], x: f32, y: f32, r: f32) -> bool {
    if x < r || x > W - r {
        return false;
    }
    walls.iter().all(|w| {
        !w.spans(y, r)
            || w.gaps.iter().any(|&(c, hw)| hw > r && (x - c).abs() <= hw - r)
    })
}

/// Is there solid concrete between a and b? (Checks where the line between
/// them crosses each wall's top and bottom faces.)
fn walled_off(walls: &[Wall], a: Vec2, b: Vec2) -> bool {
    walls.iter().any(|w| {
        [w.y, w.y + w.len].iter().any(|&fy| {
            if (a.y - fy) * (b.y - fy) >= 0.0 {
                return false; // same side of this face
            }
            let t = (fy - a.y) / (b.y - a.y);
            w.solid_at(a.x + (b.x - a.x) * t)
        })
    })
}

/// Exact number with thousands separators: 5,012,345,678
fn fmt_exact(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Score display: exact below 1000, then two decimals with trailing zeros
/// dropped: 1.25K, 5.3M, 1.11B.
fn fmt_score(v: u64) -> String {
    if v < 1000 {
        return v.to_string();
    }
    let units = ["K", "M", "B", "T", "Q"];
    let mut x = v as f64;
    let mut u = 0;
    x /= 1000.0;
    // move up a unit when rounding to 2 decimals would show 1000
    while (x * 100.0).round() / 100.0 >= 1000.0 && u < units.len() - 1 {
        x /= 1000.0;
        u += 1;
    }
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}{}", units[u])
}

/// Compact number: 12,345 / 123.4K / 1.23M
fn fmt_num(v: f64) -> String {
    let v = v.max(0.0);
    if v >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if v >= 1e5 {
        format!("{:.1}K", v / 1e3)
    } else {
        let n = v.ceil() as u64;
        let s = n.to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    }
}

#[derive(Clone, Copy)]
enum Perk {
    Weapon,
    Rate,
    Troops(i32),
    Missiles,
    SideGuns,
    Pierce,
}

struct Crate {
    pos: Vec2,
    hp: f32,
    max_hp: f32,
    perk: Perk,
    flash: f32,
}

struct Particle {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max: f32,
    color: Color,
    size: f32,
}

struct Floater {
    pos: Vec2,
    text: String,
    life: f32,
    color: Color,
    size: f32,
}

#[derive(Clone, Copy)]
enum Pattern {
    Wide,
    Flank(bool),
    Pincer,
    Stream,
    Blob(f32),
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Title,
    Playing,
    Cleared(f32),
    Over(f32),
}

struct Game {
    state: State,
    level: u32,
    level_t: f32,
    boss_spawned: bool,
    squad: i32,
    x: f32,
    cur_hw: f32,
    weapon: u32,
    rate: f32,
    fire_cd: f32,
    missile_lv: u32,
    missile_cd: f32,
    side_lv: u32,
    pierce_lv: u32,
    shooters: usize,
    bullets: Vec<Bullet>,
    missiles: Vec<Missile>,
    blasts: Vec<Blast>,
    enemies: Vec<Enemy>,
    shots: Vec<Shot>,
    drops: Vec<Loot>,
    boss_base: i32, // squad size when the boss arrived; scales its rewards
    gates: Vec<Gate>,
    walls: Vec<Wall>,
    crates: Vec<Crate>,
    particles: Vec<Particle>,
    floaters: Vec<Floater>,
    // director
    budget: f32,
    pressure: f32,
    load: f32,
    adj: f32,
    front: f32,
    surge_t: f32,
    surge_cd: f32,
    pattern: Pattern,
    pattern_t: f32,
    stream_x: f32,
    gate_cd: f32,
    crate_cd: f32,
    wall_cd: f32,
    slim_acc: f32,
    slim_shown: i32,
    slim_t: f32,
    // misc
    score: u64,
    best: u64,
    shake: f32,
    hurt_flash: f32,
    scroll: f32,
    time: f32,
    drag_last: Option<f32>,
    /// losses by cause (dev stats): contact, gate, crash, slim, boss
    loss: [i32; 5],
    grid: Vec<Vec<usize>>,
    // view
    scale: f32,
    text_k: f32,
}

/// Natural (unsqueezed) half-width of a squad of `n`.
fn squad_half_w(n: i32) -> f32 {
    9.0 * (n.clamp(1, MAX_VISIBLE as i32) as f32 - 1.0).sqrt() + 10.0
}

/// Sunflower formation, optionally squeezed horizontally to `hw`.
fn formation(n: usize, hw: f32) -> impl Iterator<Item = Vec2> {
    let nat = squad_half_w(n as i32);
    let sx = (hw / nat).clamp(0.05, 1.0);
    let sy = 1.0 / sx.sqrt();
    (0..n).map(move |i| {
        let r = 9.0 * (i as f32).sqrt();
        let a = i as f32 * 2.399_963;
        vec2(r * a.cos() * sx, r * a.sin() * 0.55 * sy)
    })
}

fn squad_half_h(n: i32, hw: f32) -> f32 {
    let nat = squad_half_w(n);
    let sx = (hw / nat).clamp(0.05, 1.0);
    (nat - 10.0) * 0.55 / sx.sqrt() + 12.0
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a)
}

fn tapped() -> bool {
    is_mouse_button_pressed(MouseButton::Left)
        || is_key_pressed(KeyCode::Space)
        || is_key_pressed(KeyCode::Enter)
        || touches().iter().any(|t| t.phase == TouchPhase::Started)
}

fn cell_of(p: Vec2) -> (usize, usize) {
    let cx = (p.x / CELL).floor().clamp(0.0, (GW - 1) as f32) as usize;
    let cy = ((p.y - GRID_TOP) / CELL).floor().clamp(0.0, (GH - 1) as f32) as usize;
    (cx, cy)
}

impl Game {
    fn new() -> Self {
        let mut g = Game {
            state: State::Title,
            level: 1,
            level_t: 0.0,
            boss_spawned: false,
            squad: START_SQUAD,
            x: W / 2.0,
            cur_hw: squad_half_w(START_SQUAD),
            weapon: 1,
            rate: 5.0,
            fire_cd: 0.0,
            missile_lv: 0,
            missile_cd: 1.0,
            side_lv: 0,
            pierce_lv: 0,
            shooters: 1,
            bullets: vec![],
            missiles: vec![],
            blasts: vec![],
            enemies: vec![],
            shots: vec![],
            drops: vec![],
            boss_base: 0,
            gates: vec![],
            walls: vec![],
            crates: vec![],
            particles: vec![],
            floaters: vec![],
            budget: 0.0,
            pressure: 1.0,
            load: 0.0,
            adj: 0.0,
            front: 0.0,
            surge_t: 0.0,
            surge_cd: 16.0,
            pattern: Pattern::Wide,
            pattern_t: 4.0,
            stream_x: W / 2.0,
            gate_cd: 0.5,
            crate_cd: 5.0,
            wall_cd: 11.0,
            slim_acc: 0.0,
            slim_shown: 0,
            slim_t: 0.0,
            score: 0,
            best: 0,
            shake: 0.0,
            hurt_flash: 0.0,
            scroll: 0.0,
            time: 0.0,
            drag_last: None,
            loss: [0; 5],
            grid: vec![Vec::new(); GW * GH],
            scale: 1.0,
            text_k: 1.0,
        };
        g.state = State::Title;
        g
    }

    fn reset(&mut self) {
        let (best, scale, text_k) = (self.best, self.scale, self.text_k);
        *self = Game::new();
        self.best = best;
        self.scale = scale;
        self.text_k = text_k;
        self.state = State::Playing;
    }

    // ---------- helpers ----------

    fn weapon_dmg(&self) -> f32 {
        let spread_bonus = if self.weapon >= 4 { 1.25 } else { 1.0 };
        (1.0 + 0.5 * (self.weapon - 1) as f32) * spread_bonus
    }

    /// Theoretical damage per second of the whole squad.
    fn est_dps(&self) -> f32 {
        let specials = 1.0
            + 0.3 * self.missile_lv as f32
            + 0.12 * self.side_lv as f32
            + 0.25 * self.pierce_lv as f32;
        self.squad.max(1) as f32 * self.rate * self.weapon_dmg() * specials
    }

    fn boss_alive(&self) -> bool {
        self.enemies.iter().any(|e| e.kind == Kind::Boss)
    }

    /// How much of the incoming horde the squad can realistically hit: a
    /// narrow squad only covers a slice of the field.
    fn efficiency(&self) -> f32 {
        let coverage = (2.0 * self.cur_hw + 30.0) / W;
        (0.2 + coverage * 1.3).clamp(0.25, 1.0)
    }

    /// Effective damage per second the director plans against.
    fn eff_dps(&self) -> f32 {
        self.est_dps() * self.efficiency()
    }

    /// Hit points of a basic grunt right now. Grows sub-linearly with your
    /// firepower; the director makes up the rest with sheer numbers (but
    /// keeps the head-count under control by toughening them if needed).
    fn grunt_hp(&self) -> f32 {
        // About one bullet per grunt (a little more each level), so the
        // head-count scales with how much lead you put in the air.
        let base = self.bullet_dmg() * (0.95 + 0.12 * (self.level - 1) as f32);
        // (specials add firepower without making grunts sponge more bullets)
        let crowd_floor = self.pressure * self.eff_dps() / (MAX_ENEMIES as f32 * 0.8);
        base.max(crowd_floor)
    }

    fn bullets_per_shooter(&self) -> usize {
        match self.weapon {
            6.. => 3,
            4..=5 => 2,
            _ => 1,
        }
    }

    fn bullet_dmg(&self) -> f32 {
        let n = self.squad.max(1) as usize;
        let k = n.min(MAX_SHOOTERS);
        self.weapon_dmg() * n as f32 / k as f32 / self.bullets_per_shooter() as f32
    }

    fn corridor(&self) -> Option<usize> {
        let hh = squad_half_h(self.squad, self.cur_hw).min(40.0);
        self.walls.iter().position(|w| w.spans(SQUAD_Y, hh))
    }

    // ---------- spawning ----------

    fn make_enemy(&self, kind: Kind, pos: Vec2) -> Enemy {
        let g = self.grunt_hp();
        let lvl = self.level as f32;
        let (hp, speed, r, power) = match kind {
            Kind::Grunt => (g, gen_range(82.0, 102.0) + 3.0 * lvl, 10.0, 1),
            Kind::Runner => (g * 0.6, gen_range(165.0, 195.0) + 5.0 * lvl, 8.0, 1),
            Kind::Brute => (g * 14.0, 80.0 + 2.0 * lvl, 24.0, 5 + self.level as i32),
            Kind::Boss => (9.0 * self.est_dps() * (1.0 + 0.08 * lvl), 60.0, 72.0, 99_999),
        };
        Enemy {
            id: gen_range(1u32, u32::MAX),
            pos,
            hp,
            max_hp: hp,
            speed,
            r,
            power,
            kind,
            flash: 0.0,
            t: 0.0,
            cd: 2.0,
            summon_cd: 4.0,
            phase: gen_range(0.0, 6.28),
            drops: 0,
        }
    }

    fn spawn_x(&mut self) -> f32 {
        let x = match self.pattern {
            Pattern::Wide => gen_range(12.0, W - 12.0),
            Pattern::Flank(left) => {
                let x = gen_range(12.0, 170.0);
                if left { x } else { W - x }
            }
            Pattern::Pincer => {
                let x = gen_range(12.0, 150.0);
                if gen_range(0, 2) == 0 { x } else { W - x }
            }
            Pattern::Stream => self.stream_x + gen_range(-45.0, 45.0),
            Pattern::Blob(cx) => cx + gen_range(-130.0, 130.0),
        };
        x.clamp(12.0, W - 12.0)
    }

    fn next_pattern(&mut self) {
        self.pattern = match gen_range(0, 7) {
            0 | 1 => Pattern::Wide,
            2 => Pattern::Flank(gen_range(0, 2) == 0),
            3 => Pattern::Pincer,
            4 => Pattern::Stream,
            _ => Pattern::Blob(gen_range(130.0, W - 130.0)),
        };
        self.pattern_t = gen_range(3.5, 7.0);
    }

    /// The director. It keeps a *stock* of enemy hit points on screen equal
    /// to a few seconds of your effective firepower ("load"). Kill faster and
    /// it refills faster; fall behind and it stops adding. Because it measures
    /// what is already on screen there is no lag, so it doesn't overshoot.
    fn direct(&mut self, dt: f32) {
        let mut ys: Vec<f32> = Vec::with_capacity(self.enemies.len());
        let mut stock = 0.0;
        for e in &self.enemies {
            if e.kind != Kind::Boss {
                ys.push(e.pos.y);
                stock += e.hp.max(0.0);
            }
        }
        let n = ys.len().min(12);
        self.front = if n == 0 {
            0.0
        } else {
            ys.sort_unstable_by(|a, b| b.partial_cmp(a).unwrap());
            ys[..n].iter().sum::<f32>() / n as f32
        };
        let eff = self.eff_dps();
        self.load = stock / eff;

        // Losses make it back off for a bit; it recovers on its own.
        self.adj = (self.adj + 0.06 * dt).min(0.0);

        self.surge_t = (self.surge_t - dt).max(0.0);
        self.surge_cd -= dt;
        if self.surge_cd <= 0.0 && !self.boss_spawned && self.level_t < LEVEL_LEN - 6.0 {
            self.surge_t = 4.0;
            self.surge_cd = gen_range(14.0, 20.0);
            self.pattern = Pattern::Wide;
            self.floater(vec2(W / 2.0, 300.0), "HERE THEY COME", BAD, 40.0);
        }

        let warmup = if self.level == 1 {
            (0.3 + self.level_t / 35.0).min(1.0)
        } else {
            (0.5 + self.level_t / 15.0).min(1.0)
        };
        // mercy for a tiny squad: it can't cover the field anyway
        let small = (0.45 + self.squad as f32 / 50.0).min(1.0);
        let surge = if self.surge_t > 0.0 { 1.6 } else { 0.0 };
        let base = LOAD_BASE + 0.15 * (self.level - 1) as f32 + 0.5 * (self.time * 0.7).sin() + surge;
        let boss_factor = if self.boss_alive() { 0.5 } else { 1.0 };
        self.pressure = (base * warmup * small * (1.0 + self.adj) * boss_factor).max(0.4);

        // After the level timer runs out, stop the flood and let the boss come.
        if self.level_t >= LEVEL_LEN && !self.boss_spawned {
            return;
        }

        self.pattern_t -= dt;
        if self.pattern_t <= 0.0 {
            self.next_pattern();
        }
        self.stream_x = W / 2.0 + (self.time * 0.45).sin() * (W / 2.0 - 60.0);

        // Refill toward the target stock, faster the further below it we are.
        let deficit = (self.pressure - self.load).max(0.0);
        let mut rate = deficit * eff * 1.5;
        if self.front > SQUAD_Y - 120.0 {
            rate *= 0.4; // they're already at the door
        }
        self.budget += rate * dt;
        let mut spawned = 0;
        while spawned < 10 && self.enemies.len() < MAX_ENEMIES {
            let roll = gen_range(0.0, 1.0);
            let brute_p = 0.025 + 0.005 * self.level as f32;
            let kind = if roll < brute_p {
                Kind::Brute
            } else if roll < brute_p + 0.14 {
                Kind::Runner
            } else {
                Kind::Grunt
            };
            let x = self.spawn_x();
            let e = self.make_enemy(kind, vec2(x, -14.0 - gen_range(0.0, 70.0)));
            if self.budget < e.max_hp {
                break;
            }
            self.budget -= e.max_hp;
            self.enemies.push(e);
            spawned += 1;
        }
        self.budget = self.budget.min(eff * 2.0);
    }

    /// The army size + gates are scaled from: full value up to 1000 troops,
    /// only 30% of every troop past that, so late-game gates don't balloon.
    fn gate_scale(&self) -> f32 {
        let s = self.squad as f32;
        if s > 1000.0 { 1000.0 + (s - 1000.0) * 0.3 } else { s }
    }

    /// Ceiling for an Add gate once shot up: its start value plus a quarter
    /// of the (scaled) army.
    fn gate_max(&self, op: GateOp) -> f32 {
        match op {
            GateOp::Add(v) => v.max(0.0) + (10.0f32).max(self.gate_scale() * 0.25),
            GateOp::Mul(_) => 0.0,
        }
    }

    fn rand_gate_op(&self, hostile: bool) -> GateOp {
        // early in the first level, free gates are always friendly
        let r = if self.level == 1 && self.level_t < 20.0 && !hostile { gen_range(0.45, 1.0) } else { gen_range(0.0, 1.0) };
        let l = self.level as i32;
        let s = self.gate_scale();
        // Multipliers: very rare once the army passes 1000, and never offered
        // if taking one would push the squad past the cap (with 25% headroom
        // for what the squad gains before the gate arrives).
        let fits = |m: i32| self.squad * m * 5 / 4 <= MAX_SQUAD;
        let mut m = if l >= 3 && gen_range(0.0, 1.0) < 0.3 { 3 } else { 2 };
        if !fits(m) {
            m = 2;
        }
        let mul_ok = fits(m) && (self.squad <= 1000 || gen_range(0.0, 1.0) < 0.1);
        if !hostile && r < 0.14 && mul_ok {
            GateOp::Mul(m)
        } else if !hostile && r < 0.14 {
            GateOp::Add((gen_range(3, 6 + 3 * l) as f32 + s * gen_range(0.1, 0.3)).round())
        } else if hostile || r < 0.45 {
            GateOp::Add(-(gen_range(2, 4 + 3 * l) as f32 + self.squad as f32 * gen_range(0.08, 0.25)).round())
        } else {
            GateOp::Add((gen_range(3, 6 + 3 * l) as f32 + s * gen_range(0.1, 0.3)).round())
        }
    }

    fn spawn_gates(&mut self) {
        // Gates are narrow and placed around the field — never the full width.
        let w = gen_range(140.0, 185.0);
        if gen_range(0.0, 1.0) < 0.6 {
            // always leave a visible gap between the two
            let a = gen_range(w / 2.0 + 10.0, W / 2.0 - w / 2.0 - 15.0);
            let b = gen_range(W / 2.0 + w / 2.0 + 15.0, W - w / 2.0 - 10.0);
            let mut ops = [self.rand_gate_op(false), self.rand_gate_op(false)];
            let pos = |g: &GateOp| matches!(g, GateOp::Mul(_)) || matches!(g, GateOp::Add(v) if *v > 0.0);
            if !pos(&ops[0]) && !pos(&ops[1]) {
                ops[gen_range(0, 2)] = GateOp::Add((gen_range(3, 8) as f32 + self.gate_scale() * 0.2).round());
            }
            for (x, op) in [(a, ops[0]), (b, ops[1])] {
                self.gates.push(Gate { x, w, y: -GATE_H, op, flash: 0.0, used: None, max_add: self.gate_max(op) });
            }
        } else {
            let x = gen_range(w / 2.0 + 10.0, W - w / 2.0 - 10.0);
            let op = self.rand_gate_op(false);
            self.gates.push(Gate { x, w, y: -GATE_H, op, flash: 0.0, used: None, max_add: self.gate_max(op) });
        }
    }

    fn spawn_wall(&mut self) {
        if gen_range(0.0, 1.0) < 0.4 {
            self.spawn_maze();
            return;
        }
        let len = gen_range(240.0, 400.0);
        let gap_hw = gen_range(52.0, 105.0);
        let gap_x = gen_range(gap_hw + 40.0, W - gap_hw - 40.0);
        let y = -len - 10.0;
        // Sometimes a gate sits inside the gap: you *must* take it, so shoot it up.
        if gen_range(0.0, 1.0) < 0.5 {
            let op = if gen_range(0.0, 1.0) < 0.6 {
                self.rand_gate_op(true)
            } else {
                self.rand_gate_op(false)
            };
            self.gates.push(Gate {
                x: gap_x,
                w: gap_hw * 2.0 - 6.0,
                y: y + len * 0.5,
                op,
                flash: 0.0,
                used: None,
                max_add: self.gate_max(op),
            });
        }
        self.walls.push(Wall { y, len, gaps: vec![(gap_x, gap_hw)], entered: false, gap_idx: 0, maze: false, strip_acc: 0.0, heat: 0.0, slim_min: 0 });
        let clear = len / WORLD_SPEED + 1.0;
        self.gate_cd = self.gate_cd.max(clear);
        self.crate_cd = self.crate_cd.max(clear * 0.6);
    }

    /// A slalom maze: thin walls with gaps that alternate sides, sometimes
    /// offering a choice of two. Misjudge a row and you crash into it.
    fn spawn_maze(&mut self) {
        let rows = gen_range(3, 6);
        let spacing = gen_range(150.0, 200.0);
        let len = gen_range(46.0, 64.0);
        let mut left = gen_range(0, 2) == 0;
        let mut y = -len - 10.0;
        for r in 0..rows {
            let gaps = if r > 0 && gen_range(0.0, 1.0) < 0.3 {
                let hw = gen_range(58.0, 75.0);
                vec![(gen_range(hw + 20.0, 220.0), hw), (gen_range(380.0, W - hw - 20.0), hw)]
            } else {
                let hw = gen_range(65.0, 95.0);
                let c = if left {
                    gen_range(hw + 15.0, 230.0)
                } else {
                    gen_range(370.0, W - hw - 15.0)
                };
                left = !left;
                vec![(c, hw)]
            };
            self.walls.push(Wall { y, len, gaps, entered: false, gap_idx: 0, maze: true, strip_acc: 0.0, heat: 0.0, slim_min: 0 });
            y -= len + spacing;
        }
        let clear = (-y) / WORLD_SPEED + 1.0;
        self.gate_cd = self.gate_cd.max(clear);
        self.crate_cd = self.crate_cd.max(clear * 0.5);
    }

    fn spawn_crate(&mut self) {
        let troops = Perk::Troops((5 + 3 * self.level as i32).max((self.gate_scale() / 5.0) as i32));
        let mut table: Vec<(Perk, f32)> = vec![(troops, 1.5)];
        if self.weapon < 6 {
            table.push((Perk::Weapon, 3.0));
        }
        if self.rate < 12.0 {
            table.push((Perk::Rate, 2.5));
        }
        if self.missile_lv < 3 {
            table.push((Perk::Missiles, 2.2));
        }
        if self.side_lv < 3 {
            table.push((Perk::SideGuns, 2.0));
        }
        if self.pierce_lv < 3 {
            table.push((Perk::Pierce, 1.5));
        }
        let total: f32 = table.iter().map(|t| t.1).sum();
        let mut roll = gen_range(0.0, total);
        let mut perk = table[0].0;
        for (p, w) in &table {
            if roll < *w {
                perk = *p;
                break;
            }
            roll -= w;
        }
        let hp = 2.0 * self.est_dps();
        // keep crates out of concrete
        let mut x = gen_range(50.0, W - 50.0);
        for w in &self.walls {
            if w.spans(-40.0, 40.0) {
                x = w.gaps[w.nearest_gap(x)].0;
            }
        }
        self.crates.push(Crate {
            pos: vec2(x, -40.0),
            hp,
            max_hp: hp,
            perk,
            flash: 0.0,
        });
    }

    /// Pick the boss-eighth reward that helps most right now: a multiplier
    /// when the squad is healthy, a big troop bonus when it's been gutted.
    fn drop_reward(&mut self, pos: Vec2) {
        // Rewards are sized from the squad the boss met, so they rebuild a
        // battered army without snowballing a healthy one.
        let base = self.boss_base.max(20);
        let troops = (15 + 8 * self.level as i32).max(base / 5);
        let reward = if self.squad * 3 <= base {
            Reward::Mul(3)
        } else if self.squad * 2 <= base * 11 / 10 {
            Reward::Mul(2)
        } else {
            Reward::Troops(troops)
        };
        let x = pos.x.clamp(40.0, W - 40.0);
        self.drops.push(Loot { pos: vec2(x, pos.y + 70.0), reward, t: 0.0 });
        self.burst(pos, GOLD, 40, 320.0);
        self.shake = self.shake.max(6.0);
    }

    fn spawn_boss(&mut self) {
        let b = self.make_enemy(Kind::Boss, vec2(W / 2.0, -90.0));
        self.enemies.push(b);
        self.boss_spawned = true;
        self.boss_base = self.squad;
        self.floater(vec2(W / 2.0, 420.0), "BOSS INCOMING", BAD, 46.0);
    }

    fn spawn(&mut self, dt: f32) {
        self.level_t += dt;
        self.direct(dt);
        if self.level_t < LEVEL_LEN {
            self.gate_cd -= dt;
            if self.gate_cd <= 0.0 {
                self.spawn_gates();
                self.gate_cd = gen_range(4.5, 7.0);
            }
            self.crate_cd -= dt;
            if self.crate_cd <= 0.0 {
                self.spawn_crate();
                self.crate_cd = gen_range(7.0, 11.0);
            }
            self.wall_cd -= dt;
            if self.wall_cd <= 0.0 && self.level_t < LEVEL_LEN - 8.0 {
                self.spawn_wall();
                self.wall_cd = gen_range(14.0, 20.0);
            }
        } else if !self.boss_spawned
            && (self.enemies.len() < 15 || self.level_t > LEVEL_LEN + 8.0)
        {
            self.spawn_boss();
        }
    }

    // ---------- effects ----------

    fn burst(&mut self, pos: Vec2, color: Color, n: usize, speed: f32) {
        let n = n.min(MAX_PARTICLES.saturating_sub(self.particles.len()));
        for _ in 0..n {
            let a = gen_range(0.0, std::f32::consts::TAU);
            let s = gen_range(0.2, 1.0) * speed;
            let life = gen_range(0.3, 0.7);
            self.particles.push(Particle {
                pos,
                vel: vec2(a.cos(), a.sin()) * s,
                life,
                max: life,
                color,
                size: gen_range(2.0, 5.0),
            });
        }
    }

    fn floater(&mut self, pos: Vec2, text: &str, color: Color, size: f32) {
        self.floaters.push(Floater {
            pos,
            text: text.to_string(),
            life: 1.2,
            color,
            size,
        });
    }

    fn hurt(&mut self, amount: i32, label: bool) {
        if self.state != State::Playing || amount <= 0 {
            return;
        }
        let before = self.squad.max(1);
        let lost = amount.min(self.squad);
        self.squad -= lost;
        self.adj = (self.adj - 1.2 * lost as f32 / before as f32).max(-0.6);
        self.hurt_flash = (self.hurt_flash + 0.15).min(0.6);
        self.shake = self.shake.max(4.0);
        self.burst(vec2(self.x, SQUAD_Y), SOLDIER, 3 + lost.min(20) as usize, 200.0);
        if label {
            self.floater(vec2(self.x, SQUAD_Y - 70.0), &format!("-{lost}"), BAD, 34.0);
        }
        if self.squad <= 0 {
            self.squad = 0;
            self.state = State::Over(0.0);
            self.best = self.best.max(self.score);
            self.burst(vec2(self.x, SQUAD_Y), SOLDIER, 60, 380.0);
        }
    }

    // ---------- per-frame ----------

    fn update(&mut self, dt: f32) {
        self.time += dt;
        self.scroll = (self.scroll + dt * WORLD_SPEED) % 80.0;
        self.shake *= (1.0 - dt * 8.0).max(0.0);
        self.hurt_flash = (self.hurt_flash - dt * 1.5).max(0.0);

        match self.state {
            State::Title => {
                if tapped() {
                    self.reset();
                }
            }
            State::Over(t) => {
                self.state = State::Over(t + dt);
                if t > 1.0 && tapped() {
                    self.reset();
                }
            }
            State::Cleared(t) => {
                let t = t + dt;
                self.state = State::Cleared(t);
                if t > 3.0 {
                    self.level += 1;
                    self.level_t = 0.0;
                    self.boss_spawned = false;
                    self.gate_cd = 2.0;
                    self.crate_cd = 5.0;
                    self.wall_cd = 9.0;
                    self.surge_cd = 15.0;
                    self.budget = 0.0;
                    self.state = State::Playing;
                }
            }
            State::Playing => {}
        }

        let active = matches!(self.state, State::Playing | State::Cleared(_));
        if active {
            self.input(dt);
            self.fire(dt);
            self.fire_missiles(dt);
        }
        if self.state == State::Playing {
            self.spawn(dt);
        }
        self.step_world(dt, active);
    }

    fn to_world(&self, m: Vec2) -> Vec2 {
        (m - vec2(screen_width(), screen_height()) / 2.0) / self.scale + vec2(W / 2.0, H / 2.0)
    }

    fn input(&mut self, dt: f32) {
        // Relative drag: put your finger anywhere and slide, so your hand
        // never covers the squad.
        let m = self.to_world(mouse_position().into());
        if is_mouse_button_down(MouseButton::Left) {
            if let Some(last) = self.drag_last {
                self.x += (m.x - last) * 1.3;
            }
            self.drag_last = Some(m.x);
        } else {
            self.drag_last = None;
        }
        let speed = 560.0 * dt;
        if is_key_down(KeyCode::Left) || is_key_down(KeyCode::A) {
            self.x -= speed;
        }
        if is_key_down(KeyCode::Right) || is_key_down(KeyCode::D) {
            self.x += speed;
        }
        self.constrain_squad(dt);
    }

    /// Keep the squad on the field, squeeze it through choke walls, and
    /// thin it out if it's too big for the gap.
    fn constrain_squad(&mut self, dt: f32) {
        let nat = squad_half_w(self.squad);
        let corridor = self.corridor();
        if let Some(i) = corridor {
            if !self.walls[i].entered {
                let g = self.walls[i].nearest_gap(self.x);
                self.walls[i].gap_idx = g;
            }
        }
        let target_hw = match corridor {
            Some(i) => nat.min(self.walls[i].gaps[self.walls[i].gap_idx].1 - 4.0),
            None => nat,
        };
        self.cur_hw += (target_hw - self.cur_hw) * (12.0 * dt).min(1.0);
        if corridor.is_some() {
            self.cur_hw = self.cur_hw.min(target_hw + 2.0);
        }

        let (lo, hi) = match corridor {
            Some(i) => self.walls[i].gap_lohi(self.walls[i].gap_idx),
            None => (0.0, W),
        };
        let hw = self.cur_hw.min((hi - lo) / 2.0);

        if let Some(i) = corridor {
            if !self.walls[i].entered {
                self.walls[i].entered = true;
                // Hit the wall instead of the gap? That costs you.
                let (gc, ghw) = self.walls[i].gaps[self.walls[i].gap_idx];
                let miss = (self.x - gc).abs() - ghw;
                if miss > 0.0 && self.state == State::Playing {
                    let lost = (self.squad as f32 * (miss / 220.0).min(0.6)).ceil() as i32;
                    self.burst(vec2(self.x, SQUAD_Y - 30.0), CONCRETE, 40, 260.0);
                    self.floater(vec2(self.x, SQUAD_Y - 110.0), "CRASH!", BAD, 30.0);
                    self.loss[2] += lost.min(self.squad);
                    self.hurt(lost, true);
                    self.shake = 12.0;
                }
                // squeezing through takes at most 20% (25% for a small opening)
                let small = ghw < SMALL_GAP_HW;
                let floor = if small { 200 } else { 300 };
                let keep = if small { 0.75 } else { 0.80 };
                self.walls[i].slim_min = ((self.squad as f32 * keep).ceil() as i32).max(floor);
            }
            // Slimming: a gap only holds so many; the excess gets scraped off
            // (60% of the excess per second inside the wall). Never below the
            // floor: 300 for a typical opening, 200 for a small one.
            let gap_hw = self.walls[i].gaps[self.walls[i].gap_idx].1;
            let floor = self.walls[i].slim_min.max(if gap_hw < SMALL_GAP_HW { 200 } else { 300 });
            let cap = (2.2 * ((gap_hw - 14.0) / 9.0).max(1.0).powi(2)).max(floor as f32);
            if self.squad as f32 > cap && self.state == State::Playing {
                self.slim_acc += (self.squad as f32 - cap) * 0.6 * dt;
                let n = (self.slim_acc.floor() as i32).min(self.squad - floor);
                if n > 0 {
                    self.slim_acc -= n as f32;
                    self.squad -= n;
                    self.loss[3] += n;
                    self.slim_shown += n;
                    let side = if gen_range(0, 2) == 0 { lo } else { hi };
                    self.burst(vec2(side, SQUAD_Y - gen_range(0.0, 30.0)), SOLDIER, n.min(6) as usize, 150.0);
                }
            } else {
                self.slim_acc = 0.0;
            }
        }
        self.slim_t -= dt;
        if self.slim_shown > 0 && self.slim_t <= 0.0 {
            let n = self.slim_shown;
            self.floater(vec2(self.x, SQUAD_Y - 90.0), &format!("-{n}"), Color::new(1.0, 0.6, 0.3, 1.0), 28.0);
            self.slim_shown = 0;
            self.slim_t = 0.45;
        }

        self.x = if hi - lo <= hw * 2.0 {
            (lo + hi) / 2.0
        } else {
            self.x.clamp(lo + hw, hi - hw)
        };
    }

    fn fire(&mut self, dt: f32) {
        if self.squad <= 0 {
            return;
        }
        self.fire_cd -= dt;
        if self.fire_cd > 0.0 {
            return;
        }
        self.fire_cd += 1.0 / self.rate;
        if self.fire_cd < 0.0 {
            self.fire_cd = 0.0;
        }
        let n = self.squad as usize;
        let vis = n.min(MAX_VISIBLE);
        let k = n.min(MAX_SHOOTERS);
        self.shooters = k;
        let per = self.bullets_per_shooter();
        let dmg = self.bullet_dmg();
        // Shooters are spread through the formation, and fire (nearly)
        // straight up: your coverage is only as wide as your squad.
        let pts: Vec<Vec2> = formation(vis, self.cur_hw).collect();
        for s in 0..k {
            let off = pts[s * vis / k];
            let p = vec2(self.x + off.x + 3.0, SQUAD_Y + off.y - 16.0);
            for j in 0..per {
                let a = (j as f32 - (per - 1) as f32 / 2.0) * 0.035 + gen_range(-0.01, 0.01);
                self.push_bullet(p, a, dmg);
            }
        }
        // Side guns: the soldiers on the flanks fire outward at angles,
        // the top level nearly sideways, to cut down flankers.
        if self.side_lv > 0 {
            let mut by_x = pts.clone();
            by_x.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
            let angles: &[f32] = match self.side_lv {
                1 => &[0.4],
                2 => &[0.4, 0.75],
                _ => &[0.4, 0.75, 1.25],
            };
            let m = by_x.len().min(angles.len() * 2).max(1);
            for (idx, a) in angles.iter().enumerate() {
                for side in [-1.0f32, 1.0] {
                    let off = if side < 0.0 {
                        by_x[(idx * 2).min(m - 1).min(by_x.len() - 1)]
                    } else {
                        by_x[by_x.len() - 1 - (idx * 2).min(m - 1).min(by_x.len() - 1)]
                    };
                    let p = vec2(self.x + off.x, SQUAD_Y + off.y - 12.0);
                    self.push_bullet(p, a * side, dmg * 1.5);
                }
            }
        }
    }

    fn push_bullet(&mut self, pos: Vec2, angle: f32, dmg: f32) {
        self.bullets.push(Bullet {
            pos,
            vel: vec2(angle.sin(), -angle.cos()) * 1000.0,
            dmg,
            pierce: self.pierce_lv as u8,
            last: 0,
            gated: false,
        });
    }

    /// Some fraction of the army carries launchers.
    fn fire_missiles(&mut self, dt: f32) {
        if self.missile_lv == 0 || self.squad <= 0 {
            return;
        }
        self.missile_cd -= dt;
        if self.missile_cd > 0.0 {
            return;
        }
        self.missile_cd = 1.6 - 0.25 * self.missile_lv as f32;
        let frac = 0.06 * self.missile_lv as f32; // 6% / 12% / 18% of the army
        let count = ((self.squad as f32 * frac).ceil() as usize).clamp(1, 4 + 4 * self.missile_lv as usize);
        // a missile's share of the squad's firepower
        let dmg = self.bullet_dmg() * self.rate * 0.35 * (1.0 + 0.5 * self.missile_lv as f32)
            * (self.squad as f32 * frac).max(1.0) / count as f32;
        let radius = 50.0 + 15.0 * self.missile_lv as f32;
        let vis = (self.squad as usize).min(MAX_VISIBLE);
        let pts: Vec<Vec2> = formation(vis, self.cur_hw).collect();
        // targets: the most advanced enemies first, and the boss's escort.
        // The boss itself shrugs missiles off, so it's never a target.
        let boss = self.enemies.iter().find(|e| e.kind == Kind::Boss).map(|b| b.pos);
        let mut cands: Vec<(f32, u32)> = self
            .enemies
            .iter()
            .filter(|e| e.kind != Kind::Boss && e.pos.y > 60.0 && e.pos.y < SQUAD_Y - 40.0)
            .map(|e| {
                let escort = boss.map_or(false, |b| b.distance_squared(e.pos) < 260.0 * 260.0);
                (e.pos.y + if escort { 250.0 } else { 0.0 }, e.id)
            })
            .collect();
        cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        for i in 0..count {
            let off = pts[gen_range(0, pts.len())];
            let target = if cands.is_empty() { 0 } else { cands[(i * 7) % cands.len().min(40)].1 };
            self.missiles.push(Missile {
                pos: vec2(self.x + off.x, SQUAD_Y + off.y - 14.0),
                vel: vec2(gen_range(-140.0, 140.0), -380.0),
                dmg,
                radius,
                target,
                life: 3.0,
            });
        }
    }

    fn step_world(&mut self, dt: f32, active: bool) {
        // --- scrolling things ---
        for b in &mut self.bullets {
            b.pos += b.vel * dt;
        }
        self.bullets
            .retain(|b| b.pos.y > -30.0 && b.pos.x > -30.0 && b.pos.x < W + 30.0);
        for g in &mut self.gates {
            g.y += WORLD_SPEED * dt;
            g.flash = (g.flash - dt).max(0.0);
        }
        for w in &mut self.walls {
            w.y += WORLD_SPEED * dt;
        }
        self.walls.retain(|w| w.y < H + 20.0);
        for c in &mut self.crates {
            c.pos.y += WORLD_SPEED * dt;
            c.flash = (c.flash - dt).max(0.0);
        }

        self.move_enemies(dt, active);
        self.bullet_hits();
        self.update_missiles(dt);

        // --- boss eighths: each one lost drops a reward ---
        let mut paid = vec![];
        for e in &mut self.enemies {
            if e.kind == Kind::Boss {
                let lost = ((1.0 - e.hp / e.max_hp) * 8.0).floor().clamp(0.0, 7.0) as u8;
                while e.drops < lost {
                    e.drops += 1;
                    paid.push(e.pos);
                }
            }
        }
        for pos in paid {
            self.drop_reward(pos);
        }

        // --- enemy deaths & contact with the squad ---
        let hw = self.cur_hw;
        let hh = squad_half_h(self.squad, self.cur_hw);
        let mut contact = 0;
        let mut i = 0;
        while i < self.enemies.len() {
            let e = &self.enemies[i];
            let (pos, kind, r, power, max_hp) = (e.pos, e.kind, e.r, e.power, e.max_hp);
            if e.hp <= 0.0 {
                self.enemies.swap_remove(i);
                self.score += max_hp.ceil() as u64;
                match kind {
                    Kind::Boss => {
                        self.burst(pos, BAD, 120, 520.0);
                        self.burst(pos, GOLD, 80, 380.0);
                        self.shake = 18.0;
                    }
                    Kind::Brute => self.burst(pos, Color::new(0.7, 0.4, 1.0, 1.0), 22, 240.0),
                    _ => self.burst(pos, BAD, 4, 150.0),
                }
                continue;
            }
            let touching = self.squad > 0
                && (pos.x - self.x).abs() < hw + r * 0.6
                && (pos.y - SQUAD_Y).abs() < hh + r * 0.6;
            if touching || pos.y > H + 40.0 {
                self.enemies.swap_remove(i);
                if touching {
                    self.burst(pos, BAD, 5, 160.0);
                    if active {
                        contact += power;
                    }
                }
                continue;
            }
            i += 1;
        }
        if contact > 0 {
            self.loss[0] += contact.min(self.squad);
            self.hurt(contact, contact >= 3);
        }

        if self.boss_spawned && self.state == State::Playing && !self.boss_alive() {
            let bonus = 500 * self.level as u64;
            self.score += bonus;
            self.state = State::Cleared(0.0);
            self.shots.clear();
            self.drops.clear();
            for e in std::mem::take(&mut self.enemies) {
                self.burst(e.pos, BAD, 3, 160.0);
                self.score += e.max_hp.ceil() as u64;
            }
            self.floater(vec2(W / 2.0, 520.0), &format!("+{bonus}"), GOLD, 36.0);
        }

        // --- crates ---
        let mut i = 0;
        while i < self.crates.len() {
            let c = &self.crates[i];
            if c.hp <= 0.0 {
                let (pos, perk) = (c.pos, c.perk);
                self.crates.swap_remove(i);
                self.burst(pos, GOLD, 30, 260.0);
                let label = match perk {
                    Perk::Weapon => {
                        self.weapon = (self.weapon + 1).min(6);
                        format!("WEAPON LV{}", self.weapon)
                    }
                    Perk::Rate => {
                        self.rate = (self.rate + 1.5).min(12.0);
                        "FIRE RATE UP".to_string()
                    }
                    Perk::Troops(n) => {
                        self.squad = (self.squad + n).min(MAX_SQUAD);
                        format!("+{n} TROOPS")
                    }
                    Perk::Missiles => {
                        self.missile_lv = (self.missile_lv + 1).min(3);
                        format!("MISSILES LV{}", self.missile_lv)
                    }
                    Perk::SideGuns => {
                        self.side_lv = (self.side_lv + 1).min(3);
                        format!("SIDE GUNS LV{}", self.side_lv)
                    }
                    Perk::Pierce => {
                        self.pierce_lv = (self.pierce_lv + 1).min(3);
                        format!("PIERCING LV{}", self.pierce_lv)
                    }
                };
                self.floater(pos, &label, GOLD, 30.0);
                continue;
            }
            if c.pos.y > H + 50.0 {
                self.crates.swap_remove(i);
                continue;
            }
            i += 1;
        }

        // --- gates: apply when the squad passes through one ---
        let mut applied = vec![];
        for g in &mut self.gates {
            if g.used.is_none() && g.y >= SQUAD_Y - 10.0 {
                let hit = (self.x - g.x).abs() < g.w / 2.0;
                g.used = Some(hit);
                if hit {
                    applied.push(g.op);
                }
            }
        }
        if active {
            for op in applied {
                let before = self.squad;
                match op {
                    GateOp::Add(v) => self.squad += v.round() as i32,
                    GateOp::Mul(m) => self.squad *= m,
                }
                self.squad = self.squad.min(MAX_SQUAD);
                let delta = self.squad - before;
                if delta >= 0 {
                    self.floater(vec2(self.x, SQUAD_Y - 80.0), &format!("+{delta}"), GOOD, 40.0);
                    self.burst(vec2(self.x, SQUAD_Y), GOOD, 20, 200.0);
                } else {
                    self.squad = before;
                    self.loss[1] += (-delta).min(before);
                    self.hurt(-delta, true);
                }
            }
        }
        self.gates.retain(|g| g.y < H + GATE_H);

        // --- boss shots ---
        let hw = self.cur_hw;
        let mut hits = 0;
        let walls = &self.walls;
        let mut blocked = vec![];
        self.shots.retain_mut(|s| {
            s.pos += s.vel * dt;
            if walls.iter().any(|w| w.spans(s.pos.y, 4.0) && w.solid_at(s.pos.x)) {
                blocked.push(s.pos);
                return false;
            }
            if active && (s.pos.x - self.x).abs() < hw && (s.pos.y - SQUAD_Y).abs() < 35.0 {
                hits += 1;
                return false;
            }
            s.pos.y < H + 20.0 && s.pos.x > -20.0 && s.pos.x < W + 20.0 && s.pos.y > -20.0
        });
        if hits > 0 {
            let per = (1 + self.level as i32 / 2).max(self.squad / 30);
            self.loss[4] += (hits * per).min(self.squad);
            self.hurt(hits * per, true);
        }
        for pos in blocked {
            self.burst(pos, CONCRETE, 6, 140.0);
        }

        // --- boss reward drops ---
        let (sx, catch) = (self.x, self.cur_hw + 34.0);
        let mut caught = vec![];
        self.drops.retain_mut(|d| {
            d.t += dt;
            d.pos.y += 230.0 * dt;
            // a gentle pull toward the squad once it's close
            if d.pos.y > SQUAD_Y - 320.0 {
                let pull = (sx - d.pos.x).clamp(-90.0 * dt, 90.0 * dt);
                d.pos.x += pull;
            }
            if active && (d.pos.y - SQUAD_Y).abs() < 30.0 && (d.pos.x - sx).abs() < catch {
                caught.push(d.reward);
                return false;
            }
            d.pos.y < H + 30.0
        });
        for r in caught {
            let before = self.squad;
            match r {
                Reward::Mul(m) => self.squad *= m,
                Reward::Troops(n) => self.squad += n,
            }
            self.squad = self.squad.min(MAX_SQUAD);
            let delta = self.squad - before;
            self.floater(vec2(self.x, SQUAD_Y - 90.0), &format!("+{delta}"), GOLD, 44.0);
            self.burst(vec2(self.x, SQUAD_Y), GOLD, 30, 240.0);
        }

        // --- fx ---
        for p in &mut self.particles {
            p.pos += p.vel * dt;
            p.vel *= 1.0 - dt * 2.5;
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);
        for f in &mut self.floaters {
            f.pos.y -= 50.0 * dt;
            f.life -= dt;
        }
        self.floaters.retain(|f| f.life > 0.0);
    }

    fn move_enemies(&mut self, dt: f32, active: bool) {
        let tx = self.x;
        let target = vec2(self.x, SQUAD_Y);
        let mut new_shots = vec![];
        let mut summons = vec![];
        for e in &mut self.enemies {
            e.t += dt;
            e.flash = (e.flash - dt).max(0.0);
            if e.kind == Kind::Boss {
                if e.pos.y < 200.0 {
                    e.pos.y += e.speed * dt;
                } else {
                    e.pos.y += 4.0 * dt;
                    e.pos.x = W / 2.0 + (e.t * 0.6).sin() * 190.0;
                    e.cd -= dt;
                    if e.cd <= 0.0 && active {
                        e.cd = (1.8 - 0.08 * self.level as f32).max(0.8);
                        let dir = (target - e.pos).normalize_or_zero();
                        for i in -2..=2 {
                            let a = i as f32 * 0.18;
                            let (s, c) = a.sin_cos();
                            let v = vec2(dir.x * c - dir.y * s, dir.x * s + dir.y * c);
                            new_shots.push(Shot { pos: e.pos + v * 60.0, vel: v * 300.0 });
                        }
                    }
                    e.summon_cd -= dt;
                    if e.summon_cd <= 0.0 {
                        e.summon_cd = 3.0;
                        summons.push(e.pos);
                    }
                }
                continue;
            }
            // March down, and home in on the squad more and more as they close in.
            let near = ((e.pos.y - 250.0) / (SQUAD_Y - 250.0)).clamp(0.0, 1.0);
            let k = 0.08 + 1.6 * near * near;
            let lat_max = match e.kind {
                Kind::Runner => 200.0,
                Kind::Brute => 70.0,
                _ => 130.0,
            };
            let wobble = (e.t * 2.5 + e.phase).sin() * 22.0;
            e.pos.x += (((tx - e.pos.x) * k).clamp(-lat_max, lat_max) + wobble) * dt;
            e.pos.y += if e.pos.y < SQUAD_Y - 6.0 { e.speed } else { e.speed * 0.15 } * dt;
        }
        self.shots.extend(new_shots);
        for p in summons {
            for i in 0..(6 + 2 * self.level as i32) {
                let off = vec2((i as f32 - 4.0) * 22.0, 70.0 + gen_range(0.0, 40.0));
                let e = self.make_enemy(Kind::Grunt, p + off);
                self.enemies.push(e);
            }
        }

        self.separate();
        self.avoid_obstacles(dt);

        // Walls: the horde can't pass through concrete. Enemies land on the
        // top face, walk along it to the nearest opening, then file through.
        for e in &mut self.enemies {
            if e.kind == Kind::Boss {
                continue;
            }
            for w in &self.walls {
                if !w.spans(e.pos.y, e.r) {
                    continue;
                }
                let gi = w.nearest_gap(e.pos.x);
                let (c, hw) = w.gaps[gi];
                let (lo, hi) = if hw > e.r { (c - hw + e.r, c + hw - e.r) } else { (c, c) };
                if e.pos.x >= lo && e.pos.x <= hi {
                    continue; // lined up with the opening: carry on down
                }
                let want = e.pos.x.clamp(lo, hi);
                if e.pos.y < w.y + e.r * 0.5 {
                    // on the top face: stop there and walk along it
                    e.pos.y = e.pos.y.min(w.y - e.r);
                    let walk = e.speed.max(120.0) * dt;
                    e.pos.x += (want - e.pos.x).clamp(-walk, walk);
                } else {
                    // already inside the corridor: keep to the opening
                    e.pos.x = want;
                }
            }
            e.pos.x = e.pos.x.clamp(e.r, W - e.r);
        }
        self.strip_at_gaps(dt);
        self.burn_walls(dt);
    }

    /// Hot walls burn the horde. Heat rises from the bottom face: the hot
    /// band covers the lower `heat` fraction of the wall, and only a nearly
    /// white-hot wall scorches the ones waiting on its top.
    fn burn_walls(&mut self, dt: f32) {
        let mut burnt = vec![];
        for w in &mut self.walls {
            w.heat = (w.heat - 0.07 * dt).max(0.0);
            if w.heat < 0.15 {
                continue;
            }
            let hot_top = w.y + w.len * (1.0 - w.heat);
            let kill_chance = (w.heat * 3.0 * dt).min(1.0);
            for e in &mut self.enemies {
                if e.kind == Kind::Boss || e.hp <= 0.0 || !w.spans(e.pos.y, e.r + 2.0) {
                    continue;
                }
                // touching concrete: inside the wall's span with a solid face
                // within reach, or resting on the top face
                let touching_side = e.pos.y + e.r > hot_top
                    && (w.solid_at(e.pos.x - e.r - 2.0) || w.solid_at(e.pos.x + e.r + 2.0));
                let on_top = w.heat > 0.85 && e.pos.y < w.y && w.solid_at(e.pos.x);
                if !(touching_side || on_top) {
                    continue;
                }
                if e.kind == Kind::Brute {
                    e.hp -= e.max_hp * 0.3 * w.heat * dt;
                    e.flash = 0.06;
                } else if gen_range(0.0, 1.0) < kill_chance {
                    e.hp = 0.0;
                    burnt.push(e.pos);
                }
            }
        }
        for p in burnt {
            self.burst(p, Color::new(1.0, 0.55, 0.15, 1.0), 5, 160.0);
        }
    }

    /// Like the squad, the horde gets scraped off when it crowds through an
    /// opening: each gap holds only so many, and the excess is ground away
    /// against the concrete edges.
    fn strip_at_gaps(&mut self, dt: f32) {
        let mut sparks = vec![];
        for wi in 0..self.walls.len() {
            let w = &self.walls[wi];
            let (wy, len) = (w.y, w.len);
            if wy + len < 0.0 || wy > H {
                continue;
            }
            let mut total_excess = 0.0;
            let mut edge: Vec<(f32, usize)> = vec![]; // (distance past "comfortable", enemy)
            for (gi, &(c, hw)) in w.gaps.iter().enumerate() {
                let inside: Vec<usize> = (0..self.enemies.len())
                    .filter(|&i| {
                        let e = &self.enemies[i];
                        e.kind != Kind::Boss
                            && e.pos.y > wy
                            && e.pos.y < wy + len
                            && (e.pos.x - c).abs() <= hw
                            && w.nearest_gap(e.pos.x) == gi
                    })
                    .collect();
                // roughly half of what could physically be packed in
                let cap = ((2.0 * hw / 22.0) * (len / 22.0) * 0.5).max(3.0);
                let excess = inside.len() as f32 - cap;
                if excess > 0.0 {
                    total_excess += excess;
                    for i in inside {
                        let e = &self.enemies[i];
                        if e.kind != Kind::Brute {
                            edge.push(((e.pos.x - c).abs() + e.r - hw, i));
                        }
                    }
                }
            }
            if total_excess <= 0.0 {
                self.walls[wi].strip_acc = 0.0;
                continue;
            }
            self.walls[wi].strip_acc += total_excess * 0.6 * dt;
            let n = self.walls[wi].strip_acc.floor() as usize;
            if n == 0 {
                continue;
            }
            self.walls[wi].strip_acc -= n as f32;
            // the ones rubbing the concrete go first
            edge.sort_by(|a, b| b.0.total_cmp(&a.0));
            for &(_, i) in edge.iter().take(n) {
                self.enemies[i].hp = 0.0;
                sparks.push(self.enemies[i].pos);
            }
        }
        for p in sparks {
            self.burst(p, CONCRETE, 4, 140.0);
        }
    }

    /// Gates and crates are solid: the horde flows around them (or piles up
    /// on top when there is no way around, e.g. a gate filling a wall gap).
    fn avoid_obstacles(&mut self, dt: f32) {
        let mut rects: Vec<(f32, f32, f32, f32)> = Vec::new(); // x0, x1, y0, y1
        for g in &self.gates {
            if g.used.is_none() {
                rects.push((g.x - g.w / 2.0 - 4.0, g.x + g.w / 2.0 + 4.0, g.y - GATE_H / 2.0 - 6.0, g.y + GATE_H / 2.0 + 6.0));
            }
        }
        for c in &self.crates {
            rects.push((c.pos.x - 26.0, c.pos.x + 26.0, c.pos.y - 26.0, c.pos.y + 26.0));
        }
        // bosses are round obstacles (they move, so they shove the crowd too)
        let bosses: Vec<(Vec2, f32)> = self
            .enemies
            .iter()
            .filter(|e| e.kind == Kind::Boss)
            .map(|e| (e.pos, e.r + 8.0))
            .collect();
        if rects.is_empty() && bosses.is_empty() {
            return;
        }
        for e in &mut self.enemies {
            if e.kind == Kind::Boss {
                continue;
            }
            for &(bp, br) in &bosses {
                let d = e.pos - bp;
                let min = br + e.r;
                let dist = d.length();
                if dist < min {
                    // inside: push out, sliding round the sides rather than
                    // stacking up dead-centre on top
                    let mut dir = if dist > 1e-3 { d / dist } else { vec2(1.0, 0.0) };
                    if dir.y < 0.0 && dir.x.abs() < 0.25 {
                        dir.x = if e.phase < 3.14 { -0.25 } else { 0.25 };
                        dir = dir.normalize();
                    }
                    e.pos = bp + dir * min;
                } else if d.y < 0.0 && d.y > -(min + 90.0) && d.x.abs() < min {
                    // approaching from above: veer off to the nearer side
                    let side = if d.x.abs() < 1.0 {
                        if e.phase < 3.14 { -1.0 } else { 1.0 }
                    } else {
                        d.x.signum()
                    };
                    e.pos.x += side * 220.0 * dt;
                }
            }
            for &(rx0, rx1, ry0, ry1) in &rects {
                let (x0, x1, y0, y1) = (rx0 - e.r, rx1 + e.r, ry0 - e.r, ry1 + e.r);
                if e.pos.x <= x0 || e.pos.x >= x1 || e.pos.y <= y0 - 80.0 || e.pos.y >= y1 {
                    continue;
                }
                let lok = x_free(&self.walls, x0, e.pos.y, e.r);
                let rok = x_free(&self.walls, x1, e.pos.y, e.r);
                let side = match (lok, rok) {
                    (true, true) => Some(if e.pos.x - x0 < x1 - e.pos.x { x0 } else { x1 }),
                    (true, false) => Some(x0),
                    (false, true) => Some(x1),
                    _ => None,
                };
                if e.pos.y > y0 {
                    // inside: get out the side, or get stuck on top
                    match side {
                        Some(sx) => e.pos.x = sx,
                        None => e.pos.y = y0,
                    }
                } else if let Some(sx) = side {
                    // approaching: steer for the nearer edge
                    let step = 240.0 * dt;
                    e.pos.x += (sx - e.pos.x).clamp(-step, step);
                }
            }
        }
    }

    fn rebuild_grid(&mut self) {
        for c in &mut self.grid {
            c.clear();
        }
        for (i, e) in self.enemies.iter().enumerate() {
            if e.r <= 12.0 {
                let (cx, cy) = cell_of(e.pos);
                self.grid[cy * GW + cx].push(i);
            }
        }
    }

    /// Keep the crowd from collapsing into a single point.
    fn separate(&mut self) {
        self.rebuild_grid();
        let mut push = vec![Vec2::ZERO; self.enemies.len()];
        for cy in 0..GH {
            for cx in 0..GW {
                for &i in &self.grid[cy * GW + cx] {
                    let (pi, ri) = (self.enemies[i].pos, self.enemies[i].r);
                    for ny in cy.saturating_sub(1)..=(cy + 1).min(GH - 1) {
                        for nx in cx.saturating_sub(1)..=(cx + 1).min(GW - 1) {
                            for &j in &self.grid[ny * GW + nx] {
                                if j <= i {
                                    continue;
                                }
                                let d = pi - self.enemies[j].pos;
                                let min = ri + self.enemies[j].r;
                                let d2 = d.length_squared();
                                if d2 < min * min && d2 > 1e-4 {
                                    let dist = d2.sqrt();
                                    let p = d / dist * (min - dist) * 0.5;
                                    push[i] += p;
                                    push[j] -= p;
                                }
                            }
                        }
                    }
                }
            }
        }
        for (e, p) in self.enemies.iter_mut().zip(push) {
            e.pos += p * 0.7;
        }
    }

    fn bullet_hits(&mut self) {
        self.rebuild_grid();
        let bigs: Vec<usize> = (0..self.enemies.len()).filter(|&i| self.enemies[i].r > 12.0).collect();
        let k = self.shooters.max(1) as f32;
        let gate_step = (0.35f32).max(self.gate_scale() * 0.006) / k;
        // about 2.5 s of the whole army's fire soaking into concrete heats it fully
        let heat_full = (self.est_dps() * 2.5).max(1.0);
        let mut i = 0;
        while i < self.bullets.len() {
            let (bp, dmg, last) = (self.bullets[i].pos, self.bullets[i].dmg, self.bullets[i].last);
            let mut hit = false;
            let mut struck: Option<u32> = None;

            for w in &mut self.walls {
                if w.spans(bp.y, 0.0) && w.solid_at(bp.x) {
                    w.heat = (w.heat + dmg / heat_full).min(1.0);
                    hit = true;
                    break;
                }
            }
            // Bullets fly *through* gates, bumping the number as they pass.
            if !hit && !self.bullets[i].gated {
                for g in &mut self.gates {
                    if g.used.is_none()
                        && g.y > 20.0
                        && (bp.y - g.y).abs() < GATE_H / 2.0
                        && (bp.x - g.x).abs() < g.w / 2.0
                    {
                        if let GateOp::Add(v) = &mut g.op {
                            *v = (*v + gate_step).min(g.max_add.max(*v));
                        }
                        g.flash = 0.08;
                        self.bullets[i].gated = true;
                        break;
                    }
                }
            }
            if !hit {
                for c in &mut self.crates {
                    let d = (bp - c.pos).abs();
                    if d.x < 28.0 && d.y < 28.0 {
                        c.hp -= dmg;
                        c.flash = 0.06;
                        hit = true;
                        break;
                    }
                }
            }
            if !hit {
                'outer: for &j in &bigs {
                    let e = &mut self.enemies[j];
                    if e.hp > 0.0 && e.id != last && bp.distance_squared(e.pos) < (e.r + 4.0).powi(2) {
                        e.hp -= dmg;
                        e.flash = 0.06;
                        hit = true;
                        struck = Some(e.id);
                        break 'outer;
                    }
                }
            }
            if !hit {
                let (cx, cy) = cell_of(bp);
                'grid: for ny in cy.saturating_sub(1)..=(cy + 1).min(GH - 1) {
                    for nx in cx.saturating_sub(1)..=(cx + 1).min(GW - 1) {
                        for &j in &self.grid[ny * GW + nx] {
                            let e = &mut self.enemies[j];
                            if e.hp > 0.0 && e.id != last && bp.distance_squared(e.pos) < (e.r + 4.0).powi(2) {
                                e.hp -= dmg;
                                e.flash = 0.06;
                                hit = true;
                                struck = Some(e.id);
                                break 'grid;
                            }
                        }
                    }
                }
            }
            if let Some(id) = struck {
                let b = &mut self.bullets[i];
                if b.pierce > 0 {
                    b.pierce -= 1;
                    b.last = id;
                    i += 1;
                    continue;
                }
            }
            if hit {
                self.bullets.swap_remove(i);
                if gen_range(0, 4) == 0 && self.particles.len() < MAX_PARTICLES {
                    self.particles.push(Particle {
                        pos: bp,
                        vel: vec2(gen_range(-120.0, 120.0), gen_range(20.0, 160.0)),
                        life: 0.2,
                        max: 0.2,
                        color: GOLD,
                        size: 2.0,
                    });
                }
            } else {
                i += 1;
            }
        }
    }

    fn update_missiles(&mut self, dt: f32) {
        let mut booms: Vec<(Vec2, f32, f32)> = vec![];
        let mut fizzles: Vec<Vec2> = vec![];
        for m in &mut self.missiles {
            m.life -= dt;
            if let Some(t) = self.enemies.iter().find(|e| e.id == m.target && e.hp > 0.0) {
                let want = (t.pos - m.pos).normalize_or_zero() * 620.0;
                m.vel += (want - m.vel) * (3.0 * dt).min(1.0);
            } else {
                m.vel.y -= 500.0 * dt;
                m.target = 0;
            }
            m.pos += m.vel * dt;
            let contact = self
                .enemies
                .iter()
                .any(|e| e.hp > 0.0 && m.pos.distance_squared(e.pos) < (e.r + 6.0).powi(2));
            if self.walls.iter().any(|w| w.spans(m.pos.y, 0.0) && w.solid_at(m.pos.x)) {
                // flew into concrete: it fizzles harmlessly against the wall
                fizzles.push(m.pos);
                m.life = -1.0;
            } else if contact || m.life <= 0.0 || m.pos.y < 70.0 {
                booms.push((m.pos, m.radius, m.dmg));
                m.life = -1.0;
            }
            if self.particles.len() < MAX_PARTICLES {
                self.particles.push(Particle {
                    pos: m.pos,
                    vel: -m.vel * 0.1 + vec2(gen_range(-20.0, 20.0), 0.0),
                    life: 0.3,
                    max: 0.3,
                    color: Color::new(0.8, 0.8, 0.85, 0.6),
                    size: 3.0,
                });
            }
        }
        self.missiles.retain(|m| m.life > 0.0);
        for pos in fizzles {
            self.burst(pos, CONCRETE, 8, 160.0);
        }
        for (pos, radius, dmg) in booms {
            for e in &mut self.enemies {
                let d2 = pos.distance_squared(e.pos);
                if e.kind != Kind::Boss && d2 < (radius + e.r).powi(2) && !walled_off(&self.walls, pos, e.pos) {
                    e.hp -= dmg;
                    e.flash = 0.06;
                }
            }
            self.blasts.push(Blast { pos, r: radius, life: 0.35 });
            self.burst(pos, Color::new(1.0, 0.6, 0.2, 1.0), 10, 220.0);
            self.shake = self.shake.max(2.0);
        }
        for b in &mut self.blasts {
            b.life -= dt;
        }
        self.blasts.retain(|b| b.life > 0.0);
    }

    // ---------- drawing ----------

    fn text(&self, s: &str, x: f32, y: f32, size: f32, color: Color, center: bool) {
        let fs = (size * self.text_k).round().clamp(1.0, 300.0) as u16;
        let sc = size / fs as f32;
        let x = if center {
            x - measure_text(s, None, fs, sc).width / 2.0
        } else {
            x
        };
        draw_text_ex(
            s,
            x,
            y,
            TextParams {
                font_size: fs,
                font_scale: sc,
                color,
                ..Default::default()
            },
        );
    }

    fn setup_camera(&mut self) {
        let (sw, sh) = (screen_width(), screen_height());
        self.scale = (sw / W).min(sh / H);
        self.text_k = self.scale * miniquad::window::dpi_scale();
        let (vw, vh) = (sw / self.scale, sh / self.scale);
        let shake = if self.shake > 0.3 {
            vec2(gen_range(-1.0, 1.0), gen_range(-1.0, 1.0)) * self.shake
        } else {
            Vec2::ZERO
        };
        // y-down camera (macroquad 0.4's from_display_rect renders y-up on screen).
        set_camera(&Camera2D {
            target: vec2(W / 2.0, H / 2.0) + shake,
            zoom: vec2(2.0 / vw, 2.0 / vh),
            ..Default::default()
        });
    }

    fn draw(&mut self) {
        clear_background(BG);
        self.setup_camera();

        // road
        draw_rectangle(0.0, -200.0, W, H + 400.0, ROAD);
        for i in -1..14 {
            let y = i as f32 * 80.0 + self.scroll;
            draw_rectangle(W / 2.0 - 2.0, y, 4.0, 40.0, Color::new(1.0, 1.0, 1.0, 0.04));
            draw_rectangle(0.0, y, 6.0, 40.0, Color::new(1.0, 0.8, 0.2, 0.25));
            draw_rectangle(W - 6.0, y + 40.0, 6.0, 40.0, Color::new(1.0, 0.8, 0.2, 0.25));
        }

        self.draw_gates(false);
        self.draw_crates();
        self.draw_enemies();
        self.draw_walls();
        self.draw_gates(true);

        // bullets
        let bc = match self.weapon {
            1 => Color::new(1.0, 0.95, 0.6, 1.0),
            2 | 3 => GOLD,
            4 | 5 => Color::new(0.5, 0.9, 1.0, 1.0),
            _ => Color::new(1.0, 0.5, 1.0, 1.0),
        };
        let bw = 2.0 + self.weapon as f32 * 0.5;
        for b in &self.bullets {
            draw_rectangle(b.pos.x - bw / 2.0, b.pos.y - 7.0, bw, 14.0, bc);
        }
        for m in &self.missiles {
            let d = m.vel.normalize_or_zero();
            let tail = m.pos - d * 12.0;
            draw_line(tail.x, tail.y, m.pos.x, m.pos.y, 5.0, Color::new(0.85, 0.85, 0.9, 1.0));
            draw_circle(m.pos.x, m.pos.y, 3.0, BAD);
            draw_circle(tail.x, tail.y, 3.5, Color::new(1.0, 0.7, 0.2, 0.9));
        }
        for b in &self.blasts {
            let t = 1.0 - b.life / 0.35;
            draw_circle(b.pos.x, b.pos.y, b.r * (0.4 + 0.6 * t), Color::new(1.0, 0.55, 0.15, 0.35 * (1.0 - t)));
            draw_circle_lines(b.pos.x, b.pos.y, b.r * (0.4 + 0.6 * t), 3.0, Color::new(1.0, 0.85, 0.4, 1.0 - t));
        }
        for s in &self.shots {
            draw_circle(s.pos.x, s.pos.y, 9.0, with_alpha(BAD, 0.4));
            draw_circle(s.pos.x, s.pos.y, 5.0, Color::new(1.0, 0.85, 0.85, 1.0));
        }
        for d in &self.drops {
            let (x, y) = (d.pos.x, d.pos.y);
            let glow = 0.35 + 0.25 * (d.t * 8.0).sin();
            draw_circle(x, y, 40.0, with_alpha(GOLD, glow * 0.5));
            draw_poly(x, y, 6, 30.0, d.t * 60.0, GOLD);
            draw_poly_lines(x, y, 6, 30.0, d.t * 60.0, 3.0, WHITE);
            let label = match d.reward {
                Reward::Mul(m) => format!("x{m}"),
                Reward::Troops(n) => format!("+{n}"),
            };
            let size = if label.len() > 3 { 20.0 } else { 26.0 };
            self.text(&label, x, y + size * 0.35, size, Color::new(0.2, 0.1, 0.0, 1.0), true);
        }

        if self.squad > 0 {
            self.draw_squad();
        }

        for p in &self.particles {
            let a = (p.life / p.max).clamp(0.0, 1.0);
            draw_rectangle(p.pos.x, p.pos.y, p.size, p.size, with_alpha(p.color, a));
        }
        for f in &self.floaters {
            let a = (f.life / 0.5).min(1.0);
            self.text(&f.text, f.pos.x + 2.0, f.pos.y + 2.0, f.size, Color::new(0.0, 0.0, 0.0, a * 0.6), true);
            self.text(&f.text, f.pos.x, f.pos.y, f.size, with_alpha(f.color, a), true);
        }

        if self.hurt_flash > 0.0 {
            draw_rectangle(-1000.0, -1000.0, W + 2000.0, H + 2000.0, with_alpha(BAD, self.hurt_flash * 0.2));
        }

        // side curtains outside the playfield
        let curtain = Color::new(0.02, 0.025, 0.04, 1.0);
        draw_rectangle(-2000.0, -2000.0, 2000.0, H + 4000.0, curtain);
        draw_rectangle(W, -2000.0, 2000.0, H + 4000.0, curtain);

        self.draw_hud();
    }

    fn draw_walls(&self) {
        for w in &self.walls {
            // solid segments between gaps
            let mut segs = vec![];
            let mut x = 0.0;
            for i in 0..w.gaps.len() {
                let (lo, hi) = w.gap_lohi(i);
                segs.push((x, lo, x > 0.0, true));
                x = hi;
            }
            segs.push((x, W, true, false));
            let base = if w.maze { Color::new(0.42, 0.36, 0.3, 1.0) } else { CONCRETE };
            for (x0, x1, stripe_l, stripe_r) in segs {
                if x1 - x0 < 1.0 {
                    continue;
                }
                draw_rectangle(x0, w.y, x1 - x0, w.len, CONCRETE_DARK);
                draw_rectangle(x0 + 4.0, w.y + 4.0, x1 - x0 - 8.0, w.len - 8.0, base);
                let mut yy = w.y + 40.0;
                while yy < w.y + w.len - 10.0 {
                    draw_line(x0 + 4.0, yy, x1 - 4.0, yy, 2.0, CONCRETE_DARK);
                    yy += 40.0;
                }
                // heat glow, rising from the bottom face
                if w.heat > 0.02 {
                    let band = w.len * w.heat;
                    let steps = 8;
                    for k in 0..steps {
                        let t0 = k as f32 / steps as f32;
                        let hh = band / steps as f32;
                        let y = w.y + w.len - band + t0 * band;
                        let a = (0.15 + 0.7 * t0) * w.heat.sqrt();
                        let col = Color::new(1.0, 0.25 + 0.55 * t0 * w.heat, 0.05 + 0.3 * t0 * w.heat, a);
                        draw_rectangle(x0 + 2.0, y, x1 - x0 - 4.0, hh + 0.5, col);
                    }
                    if w.heat > 0.85 {
                        let flick = 0.5 + 0.5 * (self.time * 14.0 + x0).sin();
                        draw_rectangle(x0, w.y - 3.0, x1 - x0, 4.0, Color::new(1.0, 0.8, 0.3, 0.5 + 0.4 * flick));
                    }
                }
                // hazard stripes along gap edges
                for (on_edge, sx) in [(stripe_l, x0), (stripe_r, x1 - 12.0)] {
                    if !on_edge {
                        continue;
                    }
                    let mut yy = w.y;
                    let mut on = true;
                    while yy < w.y + w.len {
                        let hgt = 16.0f32.min(w.y + w.len - yy);
                        draw_rectangle(sx, yy, 12.0, hgt, if on { GOLD } else { BLACK });
                        on = !on;
                        yy += 16.0;
                    }
                }
            }
        }
    }

    fn draw_gates(&self, labels: bool) {
        for g in &self.gates {
            let good = match g.op {
                GateOp::Add(v) => v.round() >= 0.0,
                GateOp::Mul(_) => true,
            };
            let base = if good { GOOD } else { BAD };
            let fade = match g.used {
                Some(true) => 0.15,
                Some(false) => 0.35,
                None => 1.0,
            };
            let fill = if g.flash > 0.0 { 0.55 } else { 0.3 };
            let (x0, y0) = (g.x - g.w / 2.0, g.y - GATE_H / 2.0);
            if labels {
                let label = match g.op {
                    GateOp::Add(v) => {
                        let v = v.round() as i32;
                        if v >= 0 { format!("+{v}") } else { format!("{v}") }
                    }
                    GateOp::Mul(m) => format!("x{m}"),
                };
                let tw = 22.0 + label.len() as f32 * 20.0;
                draw_rectangle(g.x - tw / 2.0, g.y - 20.0, tw, 40.0, Color::new(0.0, 0.0, 0.0, 0.45 * fade));
                self.text(&label, g.x, g.y + 14.0, 40.0, with_alpha(WHITE, fade), true);
                continue;
            }
            draw_rectangle(x0, y0, g.w, GATE_H, with_alpha(base, fill * fade));
            draw_rectangle_lines(x0, y0, g.w, GATE_H, 4.0, with_alpha(base, 0.95 * fade));
            // posts
            draw_rectangle(x0 - 4.0, y0 - 6.0, 8.0, GATE_H + 12.0, with_alpha(WHITE, 0.8 * fade));
            draw_rectangle(x0 + g.w - 4.0, y0 - 6.0, 8.0, GATE_H + 12.0, with_alpha(WHITE, 0.8 * fade));
        }
    }

    fn draw_crates(&self) {
        for c in &self.crates {
            let s = 50.0;
            let special = matches!(c.perk, Perk::Missiles | Perk::SideGuns | Perk::Pierce);
            let col = if c.flash > 0.0 {
                WHITE
            } else if special {
                Color::new(0.35, 0.45, 0.6, 1.0)
            } else {
                Color::new(0.62, 0.42, 0.22, 1.0)
            };
            draw_rectangle(c.pos.x - s / 2.0, c.pos.y - s / 2.0, s, s, col);
            draw_rectangle_lines(c.pos.x - s / 2.0, c.pos.y - s / 2.0, s, s, 4.0, Color::new(0.35, 0.22, 0.1, 1.0));
            draw_line(c.pos.x - s / 2.0, c.pos.y - s / 2.0, c.pos.x + s / 2.0, c.pos.y + s / 2.0, 3.0, Color::new(0.35, 0.22, 0.1, 0.8));
            let label = match c.perk {
                Perk::Weapon => "GUN".to_string(),
                Perk::Rate => "RATE".to_string(),
                Perk::Troops(n) => format!("+{n}"),
                Perk::Missiles => "MISSILE".to_string(),
                Perk::SideGuns => "SIDE GUN".to_string(),
                Perk::Pierce => "PIERCE".to_string(),
            };
            self.text(&label, c.pos.x, c.pos.y - s / 2.0 - 8.0, 20.0, GOLD, true);
            let frac = (c.hp / c.max_hp).clamp(0.0, 1.0);
            draw_rectangle(c.pos.x - s / 2.0, c.pos.y + s / 2.0 + 4.0, s, 5.0, Color::new(0.0, 0.0, 0.0, 0.5));
            draw_rectangle(c.pos.x - s / 2.0, c.pos.y + s / 2.0 + 4.0, s * frac, 5.0, GOLD);
            self.text(&format!("{}", c.hp.ceil() as i64), c.pos.x, c.pos.y + 8.0, 20.0, WHITE, true);
        }
    }

    fn draw_enemies(&self) {
        let dark = Color::new(0.4, 0.05, 0.1, 1.0);
        let red = Color::new(0.85, 0.18, 0.25, 1.0);
        for e in &self.enemies {
            let (x, y, r) = (e.pos.x, e.pos.y, e.r);
            let flash = e.flash > 0.0;
            let step = (e.t * 10.0 + e.phase).sin() * 1.5;
            match e.kind {
                Kind::Grunt => {
                    draw_circle(x, y + 1.5, r, dark);
                    draw_circle(x, y, r - 2.0, if flash { WHITE } else { red });
                    draw_rectangle(x - 4.5, y + 1.0 + step, 3.0, 3.0, WHITE);
                    draw_rectangle(x + 1.5, y + 1.0 - step, 3.0, 3.0, WHITE);
                }
                Kind::Runner => {
                    let c = if flash { WHITE } else { Color::new(1.0, 0.55, 0.15, 1.0) };
                    draw_triangle(vec2(x - r, y - r), vec2(x + r, y - r), vec2(x, y + r * 1.4), c);
                }
                Kind::Brute => {
                    let c = if flash { WHITE } else { Color::new(0.55, 0.3, 0.85, 1.0) };
                    draw_rectangle(x - r, y - r, r * 2.0, r * 2.0, Color::new(0.25, 0.1, 0.4, 1.0));
                    draw_rectangle(x - r + 4.0, y - r + 3.0, r * 2.0 - 8.0, r * 2.0 - 8.0, c);
                    draw_rectangle(x - 12.0, y + 2.0, 7.0, 5.0, GOLD);
                    draw_rectangle(x + 5.0, y + 2.0, 7.0, 5.0, GOLD);
                    let frac = (e.hp / e.max_hp).clamp(0.0, 1.0);
                    draw_rectangle(x - r, y - r - 9.0, r * 2.0, 4.0, Color::new(0.0, 0.0, 0.0, 0.6));
                    draw_rectangle(x - r, y - r - 9.0, r * 2.0 * frac, 4.0, BAD);
                }
                Kind::Boss => {
                    let c = if flash { WHITE } else { Color::new(0.75, 0.1, 0.2, 1.0) };
                    let rot = e.t * 20.0;
                    draw_poly(x, y, 6, r + 8.0, rot, Color::new(0.3, 0.02, 0.06, 1.0));
                    draw_poly(x, y, 6, r, rot, c);
                    draw_poly(x, y, 6, r * 0.55, -rot * 1.5, Color::new(0.35, 0.03, 0.08, 1.0));
                    draw_circle(x, y, r * 0.25, GOLD);
                }
            }
        }
    }

    fn draw_squad(&self) {
        let n = (self.squad as usize).min(MAX_VISIBLE);
        let mut pts: Vec<Vec2> = formation(n, self.cur_hw).collect();
        pts.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
        let bob = self.time * 12.0;
        for (i, p) in pts.iter().enumerate() {
            let x = self.x + p.x;
            let y = SQUAD_Y + p.y + ((bob + i as f32).sin() * 1.2);
            draw_ellipse(x, y + 7.0, 6.0, 2.5, 0.0, Color::new(0.0, 0.0, 0.0, 0.35));
            draw_rectangle(x - 4.5, y - 6.0, 9.0, 12.0, SOLDIER_DARK);
            draw_rectangle(x - 3.5, y - 5.0, 7.0, 9.0, SOLDIER);
            draw_circle(x, y - 9.0, 4.0, SKIN);
            draw_rectangle(x - 4.5, y - 13.5, 9.0, 3.5, SOLDIER_DARK);
            draw_line(x + 3.5, y - 3.0, x + 3.5, y - 16.0, 2.0, Color::new(0.2, 0.2, 0.25, 1.0));
        }
        // count badge
        let label = format!("{}", self.squad);
        let bw = 22.0 + label.len() as f32 * 14.0;
        let by = (SQUAD_Y + squad_half_h(self.squad, self.cur_hw) - 4.0).min(H - 36.0);
        draw_rectangle(self.x - bw / 2.0, by, bw, 32.0, Color::new(0.0, 0.0, 0.0, 0.6));
        draw_rectangle_lines(self.x - bw / 2.0, by, bw, 32.0, 2.0, SOLDIER);
        self.text(&label, self.x, by + 25.0, 28.0, WHITE, true);
    }

    fn draw_hud(&self) {
        let dim = Color::new(1.0, 1.0, 1.0, 0.75);
        draw_rectangle(0.0, 0.0, W, 62.0, Color::new(0.0, 0.0, 0.0, 0.5));
        self.text(&format!("LV {}", self.level), 16.0, 40.0, 30.0, WHITE, false);
        self.text(&fmt_score(self.score), W / 2.0, 40.0, 32.0, GOLD, true);
        self.text(
            &format!("GUN {}  RATE {:.1}", self.weapon, self.rate),
            W - 16.0 - measure_text("GUN 6  RATE 12.0", None, 20, 1.0).width,
            38.0,
            20.0,
            dim,
            false,
        );
        let mut specials = vec![];
        if self.missile_lv > 0 {
            specials.push(format!("MSL {}", self.missile_lv));
        }
        if self.side_lv > 0 {
            specials.push(format!("SIDE {}", self.side_lv));
        }
        if self.pierce_lv > 0 {
            specials.push(format!("PRC {}", self.pierce_lv));
        }
        if !specials.is_empty() {
            self.text(&specials.join("  "), W - 16.0 - measure_text("GUN 6  RATE 12.0", None, 20, 1.0).width, 56.0, 15.0, GOLD, false);
        }
        // progress to boss
        let prog = (self.level_t / LEVEL_LEN).clamp(0.0, 1.0);
        draw_rectangle(0.0, 62.0, W, 5.0, Color::new(1.0, 1.0, 1.0, 0.08));
        draw_rectangle(0.0, 62.0, W * prog, 5.0, if prog >= 1.0 { BAD } else { GOOD });

        if let Some(b) = self.enemies.iter().find(|e| e.kind == Kind::Boss) {
            let frac = (b.hp / b.max_hp).clamp(0.0, 1.0);
            draw_rectangle(30.0, 78.0, W - 60.0, 26.0, Color::new(0.0, 0.0, 0.0, 0.65));
            draw_rectangle(30.0, 78.0, (W - 60.0) * frac, 26.0, BAD);
            for k in 1..8 {
                let tx = 30.0 + (W - 60.0) * k as f32 / 8.0;
                let col = if (k as f32) / 8.0 < frac { GOLD } else { Color::new(1.0, 1.0, 1.0, 0.25) };
                draw_line(tx, 78.0, tx, 104.0, 2.0, col);
            }
            draw_rectangle_lines(30.0, 78.0, W - 60.0, 26.0, 2.0, WHITE);
            self.text("BOSS", 40.0, 98.0, 18.0, WHITE, false);
            let hp = format!("{} / {}", fmt_num(b.hp as f64), fmt_num(b.max_hp as f64));
            self.text(&hp, W / 2.0, 98.0, 20.0, WHITE, true);
            // and on the boss itself
            self.text(&fmt_num(b.hp as f64), b.pos.x, b.pos.y + 8.0, 24.0, WHITE, true);
        }

        let panel = |g: &Game, title: &str, title_col: Color, lines: &[(&str, f32, Color)]| {
            draw_rectangle(0.0, 0.0, W, H, Color::new(0.0, 0.0, 0.0, 0.6));
            g.text(title, W / 2.0, 340.0, 72.0, title_col, true);
            let mut y = 420.0;
            for (s, size, c) in lines {
                g.text(s, W / 2.0, y, *size, *c, true);
                y += size * 1.6;
            }
        };
        let pulse = Color::new(1.0, 1.0, 1.0, 0.55 + 0.45 * (self.time * 4.0).sin().abs());
        match self.state {
            State::Title => panel(
                self,
                "ONSLAUGHT",
                GOLD,
                &[
                    ("Drag anywhere to steer your squad", 24.0, dim),
                    ("You only hit what's in front of you", 24.0, dim),
                    ("Shoot gates to raise their numbers", 24.0, dim),
                    ("Choke walls squeeze your army thin", 24.0, dim),
                    ("Break crates for weapon upgrades", 24.0, dim),
                    ("", 20.0, dim),
                    ("TAP TO START", 36.0, pulse),
                ],
            ),
            State::Over(_) => {
                let score = format!("Score {}", fmt_exact(self.score));
                let best = format!("Best {}", fmt_exact(self.best));
                let lvl = format!("Reached level {}", self.level);
                panel(
                    self,
                    "OVERRUN",
                    BAD,
                    &[
                        (&score, 34.0, WHITE),
                        (&best, 26.0, GOLD),
                        (&lvl, 24.0, dim),
                        ("", 20.0, dim),
                        ("TAP TO RETRY", 34.0, pulse),
                    ],
                )
            }
            State::Cleared(_) => {
                self.text(&format!("LEVEL {} CLEAR", self.level), W / 2.0, 440.0, 56.0, GOLD, true);
                self.text("Get ready...", W / 2.0, 480.0, 26.0, dim, true);
            }
            State::Playing => {}
        }
    }
}

/// A crude autopilot used by the native-only sim/screenshot modes: chase the
/// thickest part of the advancing horde, and steer into the best gate.
#[cfg(not(target_arch = "wasm32"))]
fn bot_target(g: &Game) -> f32 {
    // walls first: line up with the gap of the next wall coming down
    let mut next: Option<&Wall> = None;
    for w in &g.walls {
        let bottom = w.y + w.len;
        if bottom > SQUAD_Y - 320.0 && w.y < SQUAD_Y + 20.0 {
            if next.map_or(true, |n| w.y > n.y) {
                next = Some(w);
            }
        }
    }
    if let Some(w) = next {
        // prefer a gap holding a positive gate, else the nearest
        let gi = w.nearest_gap(g.x);
        return w.gaps[gi].0;
    }
    if let Some(d) = g.drops.iter().filter(|d| d.pos.y < SQUAD_Y).max_by(|a, b| a.pos.y.total_cmp(&b.pos.y)) {
        return d.pos.x;
    }
    let mut best_gate: Option<(f32, f32)> = None;
    for gt in &g.gates {
        if gt.used.is_none() && gt.y > SQUAD_Y - 260.0 {
            let v = match gt.op {
                GateOp::Add(v) => v,
                GateOp::Mul(m) => g.squad as f32 * (m - 1) as f32,
            };
            if best_gate.map_or(true, |(bv, _)| v > bv) {
                best_gate = Some((v, gt.x));
            }
        }
    }
    if let Some((v, x)) = best_gate {
        if v > 0.0 {
            return x;
        }
    }
    if g.front < SQUAD_Y - 300.0 {
        if let Some(c) = g.crates.iter().find(|c| c.pos.y > 150.0 && c.pos.y < 650.0) {
            return c.pos.x;
        }
    }
    if let Some(b) = g.enemies.iter().find(|e| e.kind == Kind::Boss) {
        if g.front < SQUAD_Y - 250.0 {
            return b.pos.x;
        }
    }
    let (mut sx, mut sw) = (0.0, 0.0);
    for e in &g.enemies {
        if e.pos.y > 350.0 {
            let w = (e.pos.y - 350.0) * e.max_hp;
            sx += e.pos.x * w;
            sw += w;
        }
    }
    if sw > 0.0 { sx / sw } else { W / 2.0 }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Onslaught".to_owned(),
        window_width: 540,
        window_height: 900,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    rand::srand((get_time() * 1e6) as u64 ^ 0x9E37_79B9);
    let mut game = Game::new();

    // Native-only dev modes:
    //   ONSLAUGHT_SHOT=path.png  play ~N seconds with the autopilot, save a screenshot
    //   ONSLAUGHT_SIM=seconds    run the autopilot headless-fast and print director stats
    #[cfg(not(target_arch = "wasm32"))]
    {
        let shot = std::env::var("ONSLAUGHT_SHOT").ok();
        let sim = std::env::var("ONSLAUGHT_SIM").ok().and_then(|s| s.parse::<f32>().ok());
        let shot_t: f32 = std::env::var("ONSLAUGHT_T").ok().and_then(|s| s.parse().ok()).unwrap_or(14.0);
        if shot.is_some() || sim.is_some() {
            game.reset();
            if std::env::var("ONSLAUGHT_KIT").is_ok() {
                game.squad = 60;
                game.missile_lv = 2;
                game.side_lv = 3;
                game.pierce_lv = 1;
            }
            let total = sim.unwrap_or(shot_t);
            let dt = 1.0 / 60.0;
            let mut t = 0.0;
            let mut next_log = 0.0;
            while t < total {
                if matches!(game.state, State::Over(_)) {
                    if sim.is_some() {
                        println!("{t:6.1}s  OVERRUN at level {} score {}  losses contact/gate/crash/slim/boss {:?}", game.level, game.score, game.loss);
                    }
                    game.reset();
                }
                let tgt = bot_target(&game);
                game.x += (tgt - game.x).clamp(-450.0 * dt, 450.0 * dt);
                game.update(dt);
                t += dt;
                if sim.is_some() && t >= next_log {
                    next_log += 5.0;
                    println!(
                        "{t:6.1}s lv{} squad {:4} enemies {:3} load {:4.1}/{:4.1} adj {:+.2} front {:4.0} gun {} rate {:.1}",
                        game.level, game.squad, game.enemies.len(), game.load, game.pressure, game.adj, game.front, game.weapon, game.rate
                    );
                }
            }
            if let Some(path) = shot {
                for _ in 0..2 {
                    game.draw();
                    next_frame().await;
                }
                game.draw();
                get_screen_data().export_png(&path);
            }
            return;
        }
    }

    loop {
        let dt = get_frame_time().min(1.0 / 30.0);
        game.update(dt);
        game.draw();
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_score;

    #[test]
    fn score_format() {
        assert_eq!(fmt_score(0), "0");
        assert_eq!(fmt_score(999), "999");
        assert_eq!(fmt_score(1000), "1K");
        assert_eq!(fmt_score(1250), "1.25K");
        assert_eq!(fmt_score(1255), "1.25K"); // f64 rounding of 1.255
        assert_eq!(fmt_score(12_340), "12.34K");
        assert_eq!(fmt_score(999_994), "999.99K");
        assert_eq!(fmt_score(999_999), "1M");
        assert_eq!(fmt_score(5_300_000), "5.3M");
        assert_eq!(fmt_score(1_110_000_000), "1.11B");
        assert_eq!(fmt_score(5_000_000_000), "5B");
    }
}
