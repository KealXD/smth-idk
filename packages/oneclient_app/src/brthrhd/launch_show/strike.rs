//! The orbital strike: a landscape of blocks, the TNT that falls on it, and what's left of it
use std::f32::consts::TAU;

use skia_safe::{AlphaType, Color, ColorType, Data, Image, ImageInfo, images};

use super::draw::{Scene, corners};
use super::show::{Stage, lerp};
use crate::brthrhd::letters::{Side, area, fade};
use crate::brthrhd::paint::{Dice, Painter, ease_out, linear, mix, radial, ramp, rgb, rgba};

/// The side of the landscape, in blocks
const MAP: usize = 160;
const MIDDLE: f32 = MAP as f32 / 2.;
/// From the bay to the ground
const FALL: f64 = 1100.;
/// Between two charges leaving the bay
const NEXT: f64 = 70.;
const CRATER: f32 = 21.;
/// Scorched ground around it
const RIM: f32 = 6.;
const CLOUDS: usize = 110;

pub struct Charge {
    at: (f32, f32),
    ring: u32,
    launched: Option<f64>,
}

struct Debris {
    from: (f32, f32),
    way: (f32, f32),
    speed: f32,
    up: f32,
    spin: f32,
    delay: f32,
    color: Color,
}

pub struct Strike {
    pub charges: Vec<Charge>,
    pub grid: (i32, i32),
    seed: u32,
    land: Vec<Color>,
    crater: Vec<Color>,
    clouds: Option<Image>,
    debris: Vec<Debris>,
    fired: Option<f64>,
}

fn noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xff_ffff) as f32 / 0xff_ffff as f32
}

fn soft_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let ease = |f: f32| f * f * (3. - 2. * f);
    let (fx, fy) = (ease(x - x.floor()), ease(y - y.floor()));
    let row = |y: i32| lerp(noise(xi, y, seed), noise(xi + 1, y, seed), fx);
    lerp(row(yi), row(yi + 1), fy)
}

fn hills(mut x: f32, mut y: f32, seed: u32) -> f32 {
    let (mut sum, mut size, mut all) = (0., 0.5, 0.);
    for octave in 0..4 {
        sum += size * soft_noise(x, y, seed.wrapping_add(octave * 101));
        all += size;
        x *= 2.03;
        y *= 2.03;
        size *= 0.5;
    }
    sum / all
}

fn shade(c: Color, by: f32) -> Color {
    let part = |v: u8| (f32::from(v) * by).clamp(0., 255.) as u8;
    rgb(part(c.r()), part(c.g()), part(c.b()))
}

/// The same number for the same words
fn seed_of(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)) ^ 0x5eed
}

/// How far a block is from the target, with a ragged edge
fn from_target(x: usize, y: usize, seed: u32) -> f32 {
    let (dx, dy) = (x as f32 + 0.5 - MIDDLE, y as f32 + 0.5 - MIDDLE);
    dx.hypot(dy) + (noise(x as i32, y as i32, seed + 21) - 0.5) * 2.8
}

fn landscape(seed: u32) -> Vec<Color> {
    let mid = MIDDLE as i32;
    let side = MAP as i32;
    let mut height = vec![0f32; MAP * MAP];
    for (i, h) in height.iter_mut().enumerate() {
        let (x, y) = ((i % MAP) as f32, (i / MAP) as f32);
        let d2 = (x + 0.5 - MIDDLE).powi(2) + (y + 0.5 - MIDDLE).powi(2);
        *h = hills(x / 36., y / 36., seed) * 1.3 - 0.15 + 0.24 * (-d2 / 800.).exp();
    }
    let high = |x: i32, y: i32| height[y.clamp(0, side - 1) as usize * MAP + x.clamp(0, side - 1) as usize];
    let mut land = Vec::with_capacity(MAP * MAP);
    for i in 0..(MAP * MAP) as i32 {
        let (x, y) = (i % side, i / side);
        let h = high(x, y);
        let ground = match h {
            ..0.36 => {
                let water = mix(rgb(40, 66, 160), rgb(62, 108, 206), ramp(h, 0.26, 0.36));
                land.push(shade(water, 0.97 + 0.06 * noise(x, y, seed + 9)));
                continue;
            }
            ..0.395 => rgb(219, 207, 152),
            ..0.64 => mix(rgb(110, 170, 72), rgb(80, 136, 52), (h - 0.395) / 0.245),
            ..0.74 => rgb(86, 118, 66),
            ..0.84 => rgb(126, 126, 126),
            _ => rgb(236, 240, 246),
        };
        // as on a map: a step up from the block to the north is lighter, a step down darker
        let (step, north) = ((h * 30.) as i32, (high(x, y - 1) * 30.) as i32);
        let relief = match step.cmp(&north) {
            std::cmp::Ordering::Greater => 1.1,
            std::cmp::Ordering::Less => 0.8,
            std::cmp::Ordering::Equal => 1.,
        };
        land.push(shade(ground, relief * (0.95 + 0.1 * noise(x, y, seed + 7))));
    }
    let mut set = |x: i32, y: i32, c: Color| {
        if (0..side).contains(&x) && (0..side).contains(&y) {
            land[(y * side + x) as usize] = c;
        }
    };

    for y in 1..side - 1 {
        for x in 1..side - 1 {
            let h = high(x, y);
            let near = ((x - mid) as f32).hypot((y - mid) as f32) < 10.;
            if !(0.41..=0.70).contains(&h) || noise(x, y, seed + 11) > 0.028 || near {
                continue;
            }
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                if high(x + dx, y + dy) < 0.395 {
                    continue;
                }
                let light = match dx + dy {
                    _ if (dx, dy) == (0, 0) => 1.18,
                    1.. => 0.82,
                    _ => 1.,
                };
                set(x + dx, y + dy, shade(rgb(48, 98, 34), light * (0.92 + 0.14 * noise(x + dx, y + dy, seed + 13))));
            }
        }
    }

    // a dirt road out of the base, planks where it crosses water
    for x in mid + 6..side {
        let y0 = mid - 1 + ((soft_noise(x as f32 / 16., 0.5, seed + 3) - 0.5) * 14.).round() as i32;
        for y in y0..y0 + 2 {
            let road = if high(x, y) < 0.36 { rgb(162, 130, 80) } else { rgb(148, 116, 74) };
            set(x, y, shade(road, 0.9 + 0.15 * noise(x, y, seed + 17)));
        }
    }
    // the target: a small walled base with a pitched roof
    for (dx, dy) in (-5i32..=5).flat_map(|dy| (-5i32..=5).map(move |dx| (dx, dy))) {
        let (x, y) = (mid + dx, mid + dy);
        let c = if dx.abs() == 5 || dy.abs() == 5 {
            shade(rgb(122, 122, 122), 0.82 + 0.3 * noise(x, y, seed + 19))
        } else if dy == 0 {
            rgb(112, 86, 52)
        } else {
            shade(rgb(170, 138, 86), if dy < 0 { 1.08 } else { 0.86 } * (0.95 + 0.08 * noise(x, y, seed + 23)))
        };
        set(x, y, c);
    }
    land
}

/// What's left once it has gone off
fn after(land: &[Color], seed: u32) -> Vec<Color> {
    let ground = |(i, c): (usize, &Color)| {
        let (x, y) = (i % MAP, i / MAP);
        let (nx, ny) = (x as i32, y as i32);
        let d = from_target(x, y, seed);
        if d < CRATER {
            let deep = 1. - (d / CRATER).powi(2);
            let rock = match () {
                () if noise(nx, ny, seed + 29) < 0.06 => rgb(38, 34, 32),
                () if noise(nx, ny, seed + 27) < 0.45 => rgb(114, 114, 114),
                () => rgb(122, 86, 57),
            };
            // the wall that faces the light is brighter
            let wall = (y as f32 + 0.5 - MIDDLE) / CRATER * 0.18;
            shade(rock, (1. - 0.52 * deep + wall) * (0.92 + 0.14 * noise(nx, ny, seed + 31)))
        } else if d < CRATER + RIM {
            let burnt = 1. - (d - CRATER) / RIM;
            mix(*c, rgb(52, 44, 38), burnt * (0.55 + 0.35 * noise(nx, ny, seed + 33)))
        } else {
            *c
        }
    };
    land.iter().enumerate().map(ground).collect()
}

fn picture(pixels: impl Iterator<Item = Color>, side: usize, larger: usize) -> Option<Image> {
    let small: Vec<[u8; 4]> = pixels
        .map(|c| {
            let by = |v: u8| (u16::from(v) * u16::from(c.a()) / 255) as u8;
            [by(c.r()), by(c.g()), by(c.b()), c.a()]
        })
        .collect();
    let wide = side * larger;
    let mut bytes = Vec::with_capacity(wide * wide * 4);
    for y in 0..wide {
        let row = &small[y / larger * side..][..side];
        for pixel in row {
            for _ in 0..larger {
                bytes.extend_from_slice(pixel);
            }
        }
    }
    let info = ImageInfo::new((wide as i32, wide as i32), ColorType::RGBA8888, AlphaType::Premul, None);
    images::raster_from_data(&info, Data::new_copy(&bytes), wide * 4)
}

impl Strike {
    pub fn new(name: &str) -> Self {
        let seed = seed_of(name) >> 1; // room for what's added to it
        let land = landscape(seed);
        let cloud = |i: usize| {
            let there = hills((i % CLOUDS) as f32 / 9., (i / CLOUDS) as f32 / 9., seed + 41) > 0.58;
            if there { rgba(235, 238, 242, 235) } else { Color::TRANSPARENT }
        };
        let mut charges = vec![Charge { at: (MIDDLE, MIDDLE), ring: 0, launched: None }];
        for ring in 1..=6u32 {
            for i in 0..6 * ring {
                let a = ring as f32 * 0.45 + i as f32 * TAU / (6 * ring) as f32;
                let r = 3.1 * ring as f32;
                let at = ((MIDDLE + r * a.cos()).floor() + 0.5, (MIDDLE + r * a.sin()).floor() + 0.5);
                charges.push(Charge { at, ring, launched: None });
            }
        }
        Self {
            charges,
            grid: ((seed % 20_000) as i32 - 10_000, (seed / 20_000 % 20_000) as i32 - 10_000),
            seed,
            crater: after(&land, seed),
            clouds: picture((0..CLOUDS * CLOUDS).map(cloud), CLOUDS, 1),
            land,
            debris: Vec::new(),
            fired: None,
        }
    }

    /// Lets charges go until this share of them has left the bay, one after the other
    pub fn drop_up_to(&mut self, share: f32, now: f64) {
        if self.fired.is_some() {
            return;
        }
        let want = (share * self.charges.len() as f32) as usize;
        let mut next = self.charges.iter().filter_map(|c| c.launched).fold(now, |next, at| next.max(at + NEXT));
        for charge in self.charges.iter_mut().take(want).filter(|c| c.launched.is_none()) {
            charge.launched = Some(next);
            next += NEXT;
        }
    }

    /// Sets it off. What's still up there comes down together, before the ripple gets to it.
    pub fn fire(&mut self, now: f64) {
        self.fired = Some(now);
        for (i, charge) in self.charges.iter_mut().enumerate() {
            if charge.launched.is_none_or(|at| at > now - FALL + 320.) {
                charge.launched = Some(now - FALL + 320. + (i % 12 * 12) as f64);
            }
        }
        // blocks thrown out of the crater
        let mut dice = Dice::new(self.seed + 99);
        let land = &self.land;
        self.debris = (0..90)
            .map(|_| {
                let (a, r) = (dice.roll() * TAU, dice.roll() * 10.);
                let way = (a.cos(), a.sin());
                let from = (MIDDLE + way.0 * r, MIDDLE + way.1 * r);
                let color = match dice.roll() {
                    ..0.4 => land[from.1 as usize * MAP + from.0 as usize],
                    ..0.7 => rgb(120, 84, 56),
                    _ => rgb(116, 116, 116),
                };
                Debris {
                    from,
                    way,
                    speed: dice.between(7., 31.),
                    up: dice.between(0.7, 1.6),
                    spin: dice.between(-7., 7.),
                    delay: 260. + r * 40. + dice.roll() * 120.,
                    color,
                }
            })
            .collect();
    }

    /// Charges on the ground
    pub fn landed(&self, now: f64) -> usize {
        self.charges.iter().filter(|c| c.launched.is_some_and(|at| now - at >= FALL)).count()
    }

    /// From the middle outwards, but never before the charge is on the ground
    fn goes_off(&self, i: usize, fired: f64) -> f64 {
        let charge = &self.charges[i];
        let ripple = fired + 250. + f64::from(charge.ring) * 110. + f64::from(noise(i as i32, 0, self.seed + 51)) * 60.;
        ripple.max(charge.launched.unwrap_or(fired) + FALL + 40.)
    }

    /// Blocks as they are now, made larger so that they stay crisp when the view turns
    fn ground(&self, blown: f32) -> Option<Image> {
        let block = |i: usize| {
            let gone = blown > 0. && from_target(i % MAP, i / MAP, self.seed) < blown;
            if gone { self.crater[i] } else { self.land[i] }
        };
        picture((0..MAP * MAP).map(block), MAP, 4)
    }
}

/// Keeps the picture of the ground while nothing on it changes
#[derive(Default)]
pub struct Ground {
    of: Option<(u32, i32)>,
    image: Option<Image>,
}

impl Ground {
    fn get(&mut self, strike: &Strike, blown: f32) -> Option<&Image> {
        let of = Some((strike.seed, (blown * 10.) as i32));
        if self.of != of {
            self.of = of;
            self.image = strike.ground(blown);
        }
        self.image.as_ref()
    }
}

fn tnt(p: &Painter<'_>, x: f32, y: f32, side: f32, flash: f32, dud: bool) {
    let body = if dud { rgb(105, 105, 105) } else { rgb(204, 42, 32) };
    let band = if dud { rgb(170, 170, 170) } else { rgb(236, 232, 226) };
    let lit = |c: Color| mix(c, Color::WHITE, flash);
    p.rect(x, y, side, side, lit(body));
    // like sticks in a bundle, with a band around them
    for at in [0.22, 0.5, 0.78] {
        p.rect(x + side * (at - 0.05), y, side * 0.1, side, lit(shade(body, 0.72)));
    }
    p.rect(x, y + side * 0.36, side, side * 0.28, lit(band));
    p.rect(x + side * 0.38, y + side * 0.44, side * 0.24, side * 0.12, lit(shade(body, 0.45)));
    p.rect(x + side * 0.44, y + side * 0.06, side * 0.12, side * 0.14, rgb(60, 52, 44));
}

/// Where the platform looks: a place on the map, pixels for each block and the turn in radians
struct Eye {
    at: (f32, f32),
    scale: f32,
    turn: f32,
    middle: (f32, f32),
}

impl Eye {
    fn of(s: &Scene<'_>) -> Self {
        let (show, into, lock) = (s.show, s.into, s.show.lock());
        // it hunts around for the target, settles on it, and slowly comes lower
        let low = 0.06 + 0.6 * show.spool.clamp(0., 1.);
        let zoom = match show.stage {
            Stage::Checks => 0.03 + 0.03 * show.wave(3000., 0.),
            Stage::BuildUp | Stage::Abort => low,
            // in on the fire, then back to see the crater
            Stage::Finale => low - 0.45 * super::show::ease_in_out((into - 250.) / 1700.),
        };
        Self {
            at: (
                MIDDLE + 8. * show.wave(2300., 0.) * (1. - lock),
                MIDDLE + 6. * show.wave(3100., std::f64::consts::FRAC_PI_2) * (1. - lock),
            ),
            scale: Self::far(s) * 3f32.powf(zoom.max(0.)),
            turn: (show.now * 0.00004) as f32,
            middle: (s.w / 2., s.h / 2.),
        }
    }

    /// The scale that shows as much as there is
    fn far(s: &Scene<'_>) -> f32 {
        s.w.hypot(s.h) / (MAP as f32 - 30.)
    }

    /// A place on the map at a height, 0 on the ground and 1 on the platform
    fn see(&self, at: (f32, f32), height: f32) -> (f32, f32) {
        let (dx, dy) = (at.0 - self.at.0, at.1 - self.at.1);
        let (sin, cos) = self.turn.sin_cos();
        let k = self.scale / (1. - height);
        (self.middle.0 + (dx * cos - dy * sin) * k, self.middle.1 + (dx * sin + dy * cos) * k)
    }

    /// Makes the painter draw in blocks
    fn into_blocks(&self, p: &Painter<'_>, scale: f32) {
        p.canvas.translate(self.middle);
        p.canvas.rotate(self.turn.to_degrees(), None);
        p.canvas.scale((scale, scale));
        p.canvas.translate((-self.at.0, -self.at.1));
    }
}

/// A square around a point, turned
fn turned(p: &Painter<'_>, at: (f32, f32), degrees: f32, draw: impl FnOnce(&Painter<'_>)) {
    p.saved(|| {
        p.canvas.translate(at);
        p.canvas.rotate(degrees, None);
        draw(p);
    });
}

pub fn paint(s: &Scene<'_>, ground: &mut Ground) {
    let Some(strike) = &s.show.strike else { return };
    let (p, show, into) = (&s.p, s.show, s.into);
    let now = show.now;
    let fired = strike.fired.filter(|_| show.stage == Stage::Finale);
    let dud = show.stage == Stage::Abort;
    let target = (MIDDLE, MIDDLE);
    let eye = Eye::of(s);
    let blown = if fired.is_some() { (CRATER + RIM) * ease_out((into - 250.) / 1000.) } else { 0. };

    s.fill(rgb(40, 66, 160));
    let mut blast_light = 0.;
    p.saved(|| {
        eye.into_blocks(p, eye.scale);
        if let Some(image) = ground.get(strike, blown) {
            p.image(image, 0., 0., MAP as f32, MAP as f32);
        }
        let blocks = p.blocky();
        for (i, charge) in strike.charges.iter().enumerate() {
            let Some(launched) = charge.launched.filter(|at| *at <= now) else { continue };
            let (x, y) = (charge.at.0 - 0.5, charge.at.1 - 0.5);
            let fallen = ((now - launched) / FALL) as f32;
            if fallen < 1. {
                // the shadow gets darker as it comes down
                blocks.rect(x + 0.1, y + 0.1, 1., 1., rgba(0, 0, 0, (110. * fallen * fallen) as u8));
                continue;
            }
            if fired.is_some_and(|fired| now >= strike.goes_off(i, fired)) {
                continue;
            }
            let flash = match () {
                () if fired.is_some() => if show.blink(80.) { 0. } else { 0.85 },
                () if !dud && ((now / 600.) as usize + i).is_multiple_of(9) => 0.25,
                () => 0.,
            };
            tnt(&blocks, x, y, 1., flash, dud);
            // dust
            let dust = ((now - launched - FALL) / 350.) as f32;
            if dust < 1. {
                let r = 0.6 + 1.3 * ease_out(dust);
                p.ring(charge.at, r, r, 0.18, rgba(230, 222, 200, (150. * (1. - dust)) as u8));
            }
        }

        let Some(fired) = fired else { return };
        for (i, charge) in strike.charges.iter().enumerate() {
            let a = (now - strike.goes_off(i, fired)) as f32;
            if !(0. ..=1900.).contains(&a) {
                continue;
            }
            let r = 0.9 + 3. * ease_out(a / 380.) + a / 1100.;
            // a white flash, a short orange ball of fire, then smoke that thins out
            let fire = rgb(236, 112, 34);
            let color = match a {
                ..80. => rgb(255, 252, 230),
                ..220. => mix(rgb(255, 226, 150), fire, (a - 80.) / 140.),
                _ => mix(fire, rgb(64, 60, 56), (a - 220.) / 300.),
            };
            let there = if a > 220. { 0.75 } else { 1. } * (1. - ramp(a, 450., 1850.));
            blast_light += (1. - a / 500.).max(0.);
            let stops = [(0., fade(color, 0.95 * there)), (0.55, fade(color, 0.5 * there)), (1., fade(color, 0.))];
            p.ellipse(charge.at, r, r, radial(charge.at, r, &stops));
        }
        if into > 250. {
            let t = ramp(into, 250., 1750.);
            let r = 4. + 74. * ease_out(t);
            p.ring(target, r * 0.93, r * 0.93, 5., rgba(150, 130, 105, (110. * (1. - t)) as u8));
            p.ring(target, r, r, 0.3 + 1.6 * (1. - t), rgba(255, 255, 255, (200. * (1. - t)) as u8));
        }
    });

    if fired.is_some() {
        for d in &strike.debris {
            let a = (into - d.delay) / 1000.;
            if a < 0. {
                continue;
            }
            let a = a.min(d.up / 1.6);
            let height = (d.up * a - 1.6 * a * a).max(0.);
            let at = eye.see((d.from.0 + d.way.0 * d.speed * a, d.from.1 + d.way.1 * d.speed * a), height);
            let side = eye.scale * 0.85 / (1. - height);
            turned(p, at, (d.spin * a + eye.turn).to_degrees(), |p| {
                p.rect(-side / 2., -side / 2., side, side, d.color);
                p.rect(-side / 2., side * 0.2, side, side * 0.3, shade(d.color, 0.7));
            });
        }
    }
    // the ones on their way get smaller as they fall away from us
    for charge in &strike.charges {
        let Some(launched) = charge.launched.filter(|at| *at <= now) else { continue };
        let fallen = ((now - launched) / FALL) as f32;
        if fallen >= 1. {
            continue;
        }
        let height = 0.86 * (1. - fallen * fallen);
        let at = eye.see(charge.at, height);
        let side = eye.scale / (1. - height);
        let trail = rgba(255, 210, 160, (70. * fallen) as u8);
        p.line(at, eye.see(charge.at, (height + 0.05).min(0.95)), (side * 0.12).max(1.), trail);
        turned(p, at, eye.turn.to_degrees() + (1. - fallen) * (90. + charge.ring as f32 * 25.), |p| {
            tnt(p, -side / 2., -side / 2., side, 0., dud);
        });
    }

    // clouds far above the ground, blown away in the end
    let near = (eye.scale / Eye::far(s) - 1.) / 1.4;
    let mut clouds = 0.42 * (1. - near.clamp(0., 1.));
    if fired.is_some() {
        clouds *= 1. - ease_out((into - 250.) / 500.);
    }
    if let Some(image) = strike.clouds.as_ref().filter(|_| clouds > 0.01) {
        let span = MAP as f32 * 1.5;
        let drift = (now * 0.0016) as f32 % span;
        p.saved(|| {
            eye.into_blocks(p, eye.scale / 0.4);
            let p = p.faded(clouds).blocky();
            for at in [drift - span, drift] {
                p.image(image, MIDDLE - span / 2. + at, MIDDLE - span / 2., span, span);
            }
        });
    }

    if fired.is_some() {
        let flash = if into < 250. { 0. } else { 0.9 * (-(into - 250.) / 260.).exp() };
        if flash > 0.01 {
            s.fill(fade(mix(Color::WHITE, show.livery.core, 0.3), flash));
        }
        let light = (blast_light / 12.).min(1.);
        if light > 0.01 {
            let warm = [(0., rgba(255, 170, 70, (60. * light) as u8)), (1., rgba(255, 120, 40, 0))];
            s.fill(radial(eye.see(target, 0.), 28. * eye.scale, &warm));
        }
    }

    // the words at the top and the bottom have to be read over snow, too
    let (dark, clear) = (rgba(0, 0, 0, 170), rgba(0, 0, 0, 0));
    let (top, bottom) = (90. * s.u, s.h - 140. * s.u);
    p.rect(-20., -20., s.w + 40., top + 20., linear((0., 0.), (0., top), &[(0., dark), (0.5, dark), (1., clear)]));
    let below = linear((0., bottom), (0., s.h), &[(0., clear), (0.5, dark), (1., dark)]);
    p.rect(-20., bottom, s.w + 40., s.h - bottom + 20., below);

    let over = if fired.is_some() { 1. - ease_out(into / 450.) } else { 1. };
    if over > 0.01 {
        targeting(&Scene { p: p.faded(over), ..*s }, &eye, strike.grid, dud, fired.is_some());
    }
}

/// What the platform draws over the ground
fn targeting(s: &Scene<'_>, eye: &Eye, grid: (i32, i32), dud: bool, fired: bool) {
    let (p, show, u, hud) = (&s.p, s.show, s.u, s.hud);
    let lock = show.lock();
    let (x, y) = eye.see((MIDDLE, MIDDLE), 0.);
    if show.stage == Stage::Checks {
        // a bar goes over the map while it looks
        let at = s.h * (0.12 + 0.76 * show.round(2600.));
        let bar = [(0., fade(hud, 0.)), (1., fade(hud, 0.22))];
        p.rect(0., at - 30. * u, s.w, 30. * u, linear((0., at - 30. * u), (0., at), &bar));
        p.line((0., at), (s.w, at), 1., fade(hud, 0.5));
    }

    for blocks in [10., 20., 30.] {
        let r = blocks * eye.scale;
        s.dashed_ring((x, y), r, 1., fade(hud, 0.28));
        let at = area(x + r * 0.7071 + 4. * u, y - r * 0.7071 - 18. * u, 80. * u, 14. * u);
        s.mono(at, Side::Left, &format!("{blocks} M"), 10., false, fade(hud, 0.5));
    }
    // open in the middle
    let half = (lerp(16., 5.5, lock) * eye.scale).clamp(36. * u, 170. * u);
    for way in [-1., 1.] {
        let (from, to) = (way * half * 1.25, way * 32. * eye.scale);
        p.line((x + from, y), (x + to, y), 1., fade(hud, 0.35));
        p.line((x, y + from), (x, y + to), 1., fade(hud, 0.35));
    }
    let turn = (show.now / 2600.) as f32 * if lock > 0.99 { 0.3 } else { 1. };
    s.ticks((x, y), half * 1.55, 48, 4, turn, (9. * u, 4. * u));
    // blinks while it searches
    if lock > 0.99 || show.blink(260.) || show.stage != Stage::Checks {
        let ink = if lock > 0.99 && !dud { hud } else { fade(hud, 0.85) };
        corners(p, (x, y), (half, half), half * 0.42, 2.2 * u, ink);
        p.line((x - 5. * u, y), (x + 5. * u, y), 1.5 * u, hud);
        p.line((x, y - 5. * u), (x, y + 5. * u), 1.5 * u, hud);
    }
    let state = match () {
        () if dud => "DISARMED",
        () if show.stage == Stage::Checks => "SEARCHING",
        () if fired => "IMPACT",
        () if lock > 0.99 => "LOCKED",
        () => "LOCKING",
    };
    let name: String = show.flight.name.chars().take(18).collect();
    let rows = [format!("TGT  {name}"), format!("X {}  Z {}", grid.0, grid.1), "RNG  412 KM".into(), state.into()];
    let left = x + half + 14. * u;
    for (i, row) in rows.iter().enumerate() {
        let ink = if i == 3 { hud } else { fade(hud, 0.75) };
        let at = area(left, y - half - 2. * u + 16. * u * i as f32, (s.w - left).max(60.), 16. * u);
        s.mono(at, Side::Left, row, 11., true, ink);
    }
    p.line((x + half, y - half), (left - 4. * u, y - half), 1., fade(hud, 0.5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_place_for_the_same_name() {
        let (a, b, c) = (Strike::new("SURVIVAL"), Strike::new("SURVIVAL"), Strike::new("CREATIVE"));
        assert_eq!((a.grid, &a.land), (b.grid, &b.land));
        assert_ne!(a.land, c.land);
        assert_eq!(a.charges.len(), 127);
        assert!(a.clouds.is_some());
    }

    #[test]
    fn charges_fall_in_order_and_go_off_on_the_ground() {
        let mut strike = Strike::new("X");
        strike.drop_up_to(0.5, 1000.);
        let launched = |s: &Strike| s.charges.iter().filter(|c| c.launched.is_some()).count();
        assert_eq!((launched(&strike), strike.landed(1000.)), (63, 0));
        strike.drop_up_to(0.5, 1016.);
        assert_eq!(launched(&strike), 63);
        assert_eq!(strike.landed(1000. + FALL + 1.), 1);
        strike.fire(3000.);
        assert_eq!(launched(&strike), 127);
        for (i, charge) in strike.charges.iter().enumerate() {
            assert!(strike.goes_off(i, 3000.) >= charge.launched.unwrap() + FALL);
            assert!(strike.goes_off(i, 3000.) < 3000. + 1200.);
        }
        assert_eq!(strike.debris.len(), 90);
        strike.drop_up_to(1., 9000.);
        assert!(strike.charges.iter().all(|c| c.launched.unwrap() < 3000.));
    }

    #[test]
    fn a_crater_is_only_where_it_went_off() {
        let strike = Strike::new("X");
        let changed: Vec<usize> = (0..MAP * MAP).filter(|i| strike.land[*i] != strike.crater[*i]).collect();
        assert!(changed.len() > 1000);
        assert!(changed.iter().all(|i| from_target(i % MAP, i / MAP, strike.seed) < CRATER + RIM));
    }
}
