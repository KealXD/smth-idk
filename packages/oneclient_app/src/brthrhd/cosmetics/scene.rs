//! Everything on the cosmetics screen that never holds still: the character with its afterimages, the stage it stands on and
//! the wires to what it wears.
//!
//! The character is the slow part, so it's drawn on another thread: a frame goes there as a plain description, and comes back
//! with the pictures that belong to it.
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use brthrhd::figure::{Camera, LitFigure, Outfit, Picture, Pose, vec3};
use skia_safe::{Color, FilterMode, Image, PathEffect, SamplingOptions, TileMode, surfaces};

use super::ink::*;
use crate::brthrhd::paint::{Dice, Fill, Painter, ease_out, hsv, image_of, linear, mix, radial, rgb, rgba, smooth};

/// The places something can be worn, down the left side of the character and then down the right
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Place {
    Head,
    Neural,
    Arms,
    Legs,
    Back,
    /// What the Sandevistan leaves behind. There is only one when it's worn.
    Trail,
    Cape,
}

pub const PLACES: [Place; 7] =
    [Place::Head, Place::Neural, Place::Arms, Place::Legs, Place::Back, Place::Trail, Place::Cape];

impl Place {
    pub const fn at(self) -> usize {
        self as usize
    }

    pub const fn is_left(self) -> bool {
        self.at() < 4
    }

    /// Where its wire ends on the character
    const fn anchor(self) -> brthrhd::figure::Vec3 {
        match self {
            Self::Head => vec3(-2.5, 29.5, 4.),
            Self::Neural => vec3(-4.1, 26.6, -1.),
            Self::Arms => vec3(-6.5, 15., 2.),
            Self::Legs => vec3(-2.2, 5., 2.),
            Self::Back => vec3(4.2, 21.5, -2.),
            Self::Trail => vec3(4., 15., -2.),
            Self::Cape => vec3(4., 8.5, -2.),
        }
    }

    /// The part of the character it is about: two corners of a box
    const fn bounds(self) -> [[f32; 3]; 2] {
        match self {
            Self::Head => [[-5., 23.5, -5.], [5., 34., 5.]],
            Self::Neural => [[-4.6, 23.5, -5.], [4.6, 32.5, 0.]],
            Self::Arms => [[-9.5, 11., -2.5], [9.5, 24.5, 2.5]],
            Self::Legs => [[-4.5, -0.5, -2.5], [4.5, 12.5, 2.5]],
            Self::Cape => [[-5., 7., -5.], [5., 24.5, -2.]],
            Self::Back | Self::Trail => [[-5., 11.5, -4.], [5., 25., -1.]],
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Wire {
    pub shown: bool,
    pub tile: Area,
    pub heat: f32,
    pub bracket: f32,
    pub filled: bool,
}

/// How the neural implant is lit up: it can't be seen on the character itself.
#[derive(Clone, Copy)]
pub struct Implant {
    pub strength: f32,
    pub color: Color,
    pub live: bool,
}

#[derive(Clone)]
pub struct Frame {
    pub size: (f32, f32),
    pub density: f32,
    /// One design unit in pixels
    pub u: f32,
    pub time: f32,
    /// Seconds since the screen came up
    pub boot: f32,
    /// 0 is the whole character, 1 a place's panel
    pub open: f32,
    pub animated: bool,
    pub camera: Camera,
    pub pose: Pose,
    pub outfit: Outfit,
    pub skin: Option<(Arc<Picture>, bool)>,
    pub tabs_right: f32,
    pub panel_left: f32,
    /// On the afterimages' page
    pub running: bool,
    /// Leaving them behind
    pub trail: bool,
    pub surge: bool,
    /// Another number starts over with an empty trail.
    pub trail_id: u32,
    pub implant: Implant,
    pub wires: [Wire; 7],
}

#[derive(Clone)]
struct Ghost {
    time: f32,
    image: Option<Image>,
    /// Pixels of it in one on the screen
    density: f32,
    at: (f32, f32),
    // what it was drawn from and with, to put it in its place again when the view has moved since
    pose: Pose,
    camera: Camera,
}

/// A frame with its pictures
pub struct Drawn {
    pub frame: Frame,
    figure: Option<(Image, Area)>,
    ghosts: Vec<Ghost>,
}

/// The colour of an afterimage taken at a moment: the same rainbow as in game
fn ghost_color(time: f32) -> [u8; 3] {
    let c = hsv(time.rem_euclid(0.7) / 0.7 * 360., 1., 1.);
    [c.r(), c.g(), c.b()].map(|c| (0.35 * 255. + 0.65 * f32::from(c)) as u8)
}

fn ghost_image(picture: &Picture, time: f32, density: f32, at: &mut (f32, f32)) -> Option<Image> {
    let (tinted, (x, y)) = picture.tinted(ghost_color(time))?;
    at.0 += x as f32 / density;
    at.1 += y as f32 / density;
    image_of(&tinted)
}

/// Draws characters, on whichever thread it is on
#[derive(Default)]
pub struct Drawer {
    figure: LitFigure,
    ghosts: VecDeque<Ghost>,
    trail_id: u32,
    /// The size of the screen the trail is on
    size: (f32, f32),
}

impl Drawer {
    pub fn draw(&mut self, f: Frame) -> Drawn {
        if f.trail_id != self.trail_id || f.size != self.size {
            (self.trail_id, self.size) = (f.trail_id, f.size);
            self.ghosts.clear();
        }
        let figure = self.character(&f);
        Drawn { figure, ghosts: self.ghosts.iter().cloned().collect(), frame: f }
    }

    fn character(&mut self, f: &Frame) -> Option<(Image, Area)> {
        let (skin, slim) = f.skin.as_ref()?;
        self.figure.set_skin(skin, *slim);
        self.figure.set_outfit(&f.outfit);
        // only the part of the screen the character can be in
        let (w, h) = f.size;
        let cx = f.camera.centre.0;
        let half = (h * 0.62).max(24. * f.camera.scale);
        let right = if f.open > 0.5 { w.min(f.panel_left) } else { w };
        let (left, right) = ((cx - half).max(0.).floor(), right.min(cx + half).ceil());
        if right - left < 8. || h < 8. {
            return None;
        }
        // very large or very sharp screens get a slightly softer picture rather than a slow one
        let limit: f32 = if f.running { 0.9e6 } else { 1.5e6 };
        let density = f.density.min((limit / ((right - left) * h)).sqrt().max(0.75));
        if f.trail {
            self.turn_ghosts(f, left, right, density);
        }
        let mut camera = f.camera;
        camera.centre.0 -= left;
        let (picture, at) = self.figure.render((right - left, h), density, &camera, &f.pose)?;
        let at = (at.x + left, at.y);

        // afterimages: how the character looked a moment ago
        if f.trail {
            if self.ghosts.back().is_none_or(|last| f.time - last.time >= 0.055) {
                let mut at = at;
                if let Some(image) = ghost_image(&picture, f.time, density, &mut at) {
                    self.ghosts.push_back(Ghost {
                        time: f.time,
                        image: Some(image),
                        density,
                        at,
                        pose: f.pose,
                        camera: f.camera,
                    });
                }
            }
            let life = life(f.surge);
            while self.ghosts.front().is_some_and(|first| f.time - first.time > life) {
                self.ghosts.pop_front();
            }
        }
        let size = (picture.width as f32 / density, picture.height as f32 / density);
        Some((image_of(&picture)?, area(at.0, at.1, size.0, size.1)))
    }

    /// Afterimages are pictures: moved and scaled they follow the view, but once it has turned they show the character from
    /// the wrong side, or lack what was off the edge. Those are drawn anew, the most outdated first and no more than a few
    /// in a frame, so that turning the character stays smooth.
    fn turn_ghosts(&mut self, f: &Frame, left: f32, right: f32, density: f32) {
        let begun = Instant::now();
        for _ in 0..4 {
            if begun.elapsed() > Duration::from_millis(5) {
                return;
            }
            let outdated = |ghost: &Ghost| {
                // a quarter larger is like 2.7 degrees
                let zoom = 12. * (f.camera.scale / ghost.camera.scale).ln().abs();
                let turn = (f.camera.yaw - ghost.camera.yaw + 180.).rem_euclid(360.) - 180.;
                turn.abs() + (f.camera.pitch - ghost.camera.pitch).abs() + zoom
            };
            let worst = self.ghosts.iter_mut().map(|ghost| (outdated(ghost), ghost)).max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, ghost)) = worst.filter(|(off, _)| *off > 1.5) else {
                return;
            };
            let mut camera = f.camera;
            camera.centre.0 -= left;
            let density = density * 0.5;
            let drawn = self.figure.render((right - left, f.size.1), density, &camera, &ghost.pose);
            ghost.image = None;
            if let Some((picture, at)) = drawn {
                ghost.at = (at.x + left, at.y);
                ghost.image = ghost_image(&picture, ghost.time, density, &mut ghost.at);
            }
            ghost.density = density;
            ghost.camera = f.camera;
        }
    }
}

/// How long an afterimage lasts
const fn life(surge: bool) -> f32 {
    if surge { 1.3 } else { 0.42 }
}

fn scaled(area: Area, by: f32) -> Area {
    let more = (area.w * (by - 1.) / 2., area.h * (by - 1.) / 2.);
    area.inset(-more.0, -more.1, -more.0, -more.1)
}

/// The pictures on the afterimages' page
#[derive(Clone)]
pub struct Cards {
    pub classic: Image,
    pub surge: Image,
    pub icon: Image,
}

/// `size` is a card's, in pixels on the screen
pub fn draw_cards(skin: &Arc<Picture>, slim: bool, outfit: &Outfit, size: (f32, f32), density: f32) -> Option<Cards> {
    let mut figure = LitFigure::default();
    figure.set_skin(skin, slim);
    figure.set_outfit(&Outfit { cape: String::new(), back: super::view::SPINE.to_owned(), ..outfit.clone() });
    let picture = |size: (f32, f32), ghosts: u32, every: f32, swell: f32, strength: f32, tall: f32, shift: f32| {
        let pixels = ((size.0 * density).round() as i32, (size.1 * density).round() as i32);
        let mut surface = surfaces::raster_n32_premul(pixels)?;
        surface.canvas().scale((density, density));
        let mut camera = Camera {
            yaw: 66.,
            pitch: 5.,
            scale: size.1 / tall,
            target: vec3(0., 16., 0.),
            centre: (size.0 * shift, size.1 * 0.52),
        };
        let mut pose = Pose { run: 1., ..Pose::default() };
        // tall headwear has to fit too: see how high it reaches with room to spare, and step back if that is too high
        let mut roomy = camera;
        roomy.centre.1 += size.1;
        if let Some((_, at)) = figure.render((size.0, size.1 * 2.), 0.5, &roomy, &pose) {
            let tallest = roomy.centre.1 - at.y - 1.6 * camera.scale; // less some of the glow's margin
            camera.scale *= (camera.centre.1 / tallest.max(1.)).min(1.);
        }
        let back = behind(&camera);
        let canvas = surface.canvas();
        let p = Painter::new(canvas);
        for i in (0..=ghosts).rev() {
            pose.phase = 1.1 - i as f32 * 0.62;
            pose.time = 2.;
            let Some((picture, at)) = figure.render(size, density, &camera, &pose) else {
                continue;
            };
            let mut at = (at.x, at.y);
            if i == 0 {
                let (w, h) = (picture.width as f32 / density, picture.height as f32 / density);
                p.image(&image_of(&picture)?, at.0, at.1, w, h);
                break;
            }
            let i = i as f32;
            if let Some(image) = ghost_image(&picture, i * 0.075 + 0.32, density, &mut at) {
                let share = i / (ghosts + 1) as f32;
                let whole = area(at.0, at.1, image.width() as f32 / density, image.height() as f32 / density);
                let to = scaled(whole.moved(back.0 * every * i, back.1 * every * i), 1. + swell * share);
                p.faded(strength * (1. - share) * (1. - share * 0.6)).image(&image, to.x, to.y, to.w, to.h);
            }
        }
        Some(surface.image_snapshot())
    };
    Some(Cards {
        classic: picture(size, 4, 3., 0., 0.62, 38., 0.64)?,
        surge: picture(size, 12, 2.6, 0.14, 0.82, 38., 0.74)?,
        icon: picture((192., 192.), 4, 4.6, 0., 0.8, 37., 0.66)?,
    })
}

/// One model unit backwards, as it looks on the screen
fn behind(camera: &Camera) -> (f32, f32) {
    let (a, b) = (camera.project(vec3(0., 16., -1.)), camera.project(vec3(0., 16., 0.)));
    (a.0 - b.0, a.1 - b.1)
}

/// Keeps the dark gradients from showing bands
static GRAIN: LazyLock<Option<Image>> = LazyLock::new(|| {
    let mut dice = Dice::new(77);
    let mut picture = Picture::new(128, 128);
    for p in &mut picture.pixels {
        let v = dice.below(9) as u32;
        *p = if dice.below(2) == 1 { v << 24 | v << 16 | v << 8 | v } else { v << 24 };
    }
    image_of(&picture)
});

const DEEP: Color = rgb(0x0d, 0x04, 0x07);

/// What is behind it all and never moves
fn paint_backdrop(p: &Painter<'_>, f: &Frame) {
    let ((w, h), u) = (f.size, f.u);
    let base = [
        (0., rgb(0x10, 0x05, 0x09)),
        (0.55, rgb(0x1b, 0x07, 0x0c)),
        (1., rgb(0x0a, 0x04, 0x07)),
    ];
    p.rect(0., 0., w, h, linear((0., 0.), (0., h), &base));
    // a fine measuring grid with a cross where the main lines meet
    let step = 38. * u;
    let from = |side: f32, step: f32| (side / 2.) % step;
    let along = |side: f32, step: f32| std::iter::successors(Some(from(side, step)), move |x| Some(x + step)).take_while(move |x| *x < side);
    for x in along(w, step) {
        p.line((x, 0.), (x, h), 1., rgba(255, 80, 74, 11));
    }
    for y in along(h, step) {
        p.line((0., y), (w, y), 1., rgba(255, 80, 74, 11));
    }
    let arm = 3.5 * u;
    for x in along(w, step * 4.) {
        for y in along(h, step * 4.) {
            p.line((x - arm, y), (x + arm, y), 1., rgba(255, 92, 84, 42));
            p.line((x, y - arm), (x, y + arm), 1., rgba(255, 92, 84, 42));
        }
    }
    // darker towards the corners
    let corners = [(0.45, rgba(0, 0, 0, 0)), (1., rgba(0, 0, 0, 165))];
    p.rect(0., 0., w, h, radial((w / 2., h / 2.), w.hypot(h) / 2., &corners));
    let tiled = GRAIN.as_ref().and_then(|grain| {
        grain.to_shader((TileMode::Repeat, TileMode::Repeat), SamplingOptions::from(FilterMode::Nearest), None)
    });
    if let Some(grain) = tiled {
        p.rect(0., 0., w, h, Fill::Shaded(grain));
    }
}

/// The still part, kept for as long as the screen has the same size
#[derive(Default)]
pub struct Backdrop {
    kept: Option<((i32, i32), Image)>,
}

impl Backdrop {
    fn paint(&mut self, p: &Painter<'_>, f: &Frame) {
        let pixels = ((f.size.0 * f.density).ceil() as i32, (f.size.1 * f.density).ceil() as i32);
        if self.kept.as_ref().is_none_or(|(size, _)| *size != pixels) {
            self.kept = surfaces::raster_n32_premul(pixels).map(|mut surface| {
                surface.canvas().scale((f.density, f.density));
                paint_backdrop(&Painter::new(surface.canvas()), f);
                (pixels, surface.image_snapshot())
            });
        }
        match &self.kept {
            Some((_, image)) => {
                p.image(image, 0., 0., pixels.0 as f32 / f.density, pixels.1 as f32 / f.density);
            }
            None => paint_backdrop(p, f),
        }
    }
}

fn paint_character(p: &Painter<'_>, drawn: &Drawn) {
    let f = &drawn.frame;
    if f.trail {
        let life = life(f.surge);
        // `pace` is model units a second
        let (swell, start, pace) = if f.surge { (0.12, 0.62, 24.) } else { (0., 0.48, 27.) };
        let back = behind(&f.camera);
        for ghost in &drawn.ghosts {
            let age = f.time - ghost.time;
            let share = age / life;
            let Some(image) = ghost.image.as_ref().filter(|_| age > 0.02) else {
                continue;
            };
            let strength = start * (1. - share).powi(2) * f.pose.run;
            if strength < 0.004 {
                continue;
            }
            // where the view has it now: around the same point of the character, at today's size
            let zoom = f.camera.scale / ghost.camera.scale;
            let middle = f.camera.project(ghost.camera.target);
            let whole = area(
                middle.0 + (ghost.at.0 - ghost.camera.centre.0) * zoom,
                middle.1 + (ghost.at.1 - ghost.camera.centre.1) * zoom,
                image.width() as f32 / ghost.density * zoom,
                image.height() as f32 / ghost.density * zoom,
            );
            let to = scaled(whole.moved(back.0 * pace * age, back.1 * pace * age), 1. + swell * share);
            p.faded(strength).image(image, to.x, to.y, to.w, to.h);
        }
    }
    if let Some((image, to)) = &drawn.figure {
        // flickers on like a projection
        let appear = smooth(f.boot * 2.2);
        let skip = f.animated && f.boot < 0.35 && (f.boot * 40.) as i32 % 3 == 0;
        p.faded(if skip { appear * 0.4 } else { appear }).image(image, to.x, to.y, to.w, to.h);
    }
}

fn paint_stage(p: &Painter<'_>, f: &Frame, appear: f32, front: bool) {
    let u = f.u;
    let p = &p.faded(appear);
    let camera = &f.camera;
    if !front {
        // a dial behind the character
        let centre = (camera.centre.0, f.size.1 * 0.5);
        let grow = 0.9 + 0.1 * appear;
        let r = f.size.1 * 0.365 * grow;
        p.ring(centre, r, r, u, fade(RED, 0.20));
        let mut dashes = p.pen(fade(RED, 0.22), u);
        dashes.set_path_effect(PathEffect::dash(&[4. * u, 2. * u], 0.));
        p.canvas.draw_circle(centre, (r - 26. * u).max(1.), &dashes);
        let spin = f.time * 3.;
        for i in 0..120 {
            let (sin, cos) = (spin + i as f32 * 3.).to_radians().sin_cos();
            let on = |r: f32| (centre.0 + sin * r, centre.1 - cos * r);
            if i % 10 == 0 {
                p.line(on(r - 5. * u), on(r - 16. * u), 1.6 * u, fade(RED, 0.62));
            } else {
                p.line(on(r - 5. * u), on(r - 10. * u), u, fade(RED, 0.24));
            }
        }
        let outer = r + 12. * u;
        let around = area(centre.0 - outer, centre.1 - outer, outer * 2., outer * 2.);
        for i in 0..3 {
            let start = spin * 2.2 - i as f32 * 120.;
            p.canvas.draw_arc(around.rect(), start, -38. * appear, false, &p.pen(fade(RED, 0.6), 2.2 * u));
        }

        // the pool of light the character stands in
        let middle = camera.project(vec3(0., 0., 0.));
        let rx = 12.2 * camera.scale * 1.25;
        p.saved(|| {
            p.canvas.translate(middle);
            p.canvas.scale((1., camera.pitch.to_radians().sin().abs().max(0.04)));
            let pool = [(0., rgba(0xff, 0x5a, 0x50, 150)), (0.55, rgba(0xc8, 0x26, 0x2c, 70)), (1., rgba(0x80, 0x10, 0x18, 0))];
            p.ellipse((0., 0.), rx, rx, radial((0., 0.), rx, &pool));
        });
    }

    // the platform: rings lying on the floor
    let turn = f.time * 0.22;
    let on = |angle: f32, radius: f32| camera.project(vec3(angle.cos() * radius, 0., angle.sin() * radius));
    let (sin, cos) = camera.yaw.to_radians().sin_cos();
    let is_front = |angle: f32| angle.sin() * cos - angle.cos() * sin > 0.;
    let ring = |radius: f32, color: Color, thick: f32, parts: usize, gap: f32, offset: f32| {
        let span = TAU / parts as f32;
        let steps = (96 / parts).max(2);
        let mut line: Vec<(f32, f32)> = Vec::new();
        let end = |line: &mut Vec<(f32, f32)>| {
            lines(p, line, thick * 4. * u, fade(color, 0.22));
            lines(p, line, thick * u, color);
            line.clear();
        };
        for part in 0..parts {
            for i in 0..=steps {
                let angle = offset + part as f32 * span + span * (1. - gap) * i as f32 / steps as f32;
                if is_front(angle) == front {
                    line.push(on(angle, radius));
                } else {
                    end(&mut line);
                }
            }
            end(&mut line);
        }
    };
    ring(12.2, fade(RED, 0.95), 1.8, 1, 0., 0.);
    ring(13.6, fade(RED, 0.55), 1.2, 6, 0.3, turn);
    ring(9.4, fade(RED, 0.35), 1., 24, 0.5, -turn * 1.6);
    for i in 0..48 {
        let angle = -turn + i as f32 * TAU / 48.;
        if is_front(angle) == front {
            p.line(on(angle, 14.6), on(angle, if i % 4 == 0 { 16.2 } else { 15.3 }), 1.3 * u, fade(RED, 0.7));
        }
    }
}

fn paint_wire(p: &Painter<'_>, f: &Frame, place: Place, amount: f32) {
    if amount <= 0. {
        return;
    }
    let u = f.u;
    let wire = &f.wires[place.at()];
    let left = place.is_left();
    let hover = wire.heat;
    let end = f.camera.project(place.anchor());
    let start = (if left { wire.tile.right() } else { wire.tile.x }, wire.tile.cy());
    // straight out of the tile, then at an angle to the body
    let (dx, dy) = ((end.0 - start.0).abs(), (end.1 - start.1).abs());
    let run = (dx - dy.min(dx * 0.62)).max(14. * u);
    let elbow = (start.0 + if left { run } else { -run }, start.1);
    let between = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let (l1, l2) = (run, (end.0 - elbow.0).hypot(end.1 - elbow.1));
    let total = l1 + l2;
    let along = |t: f32| {
        let d = t * total;
        if d <= l1 { between(start, elbow, d / l1) } else { between(elbow, end, if l2 > 0. { (d - l1) / l2 } else { 0. }) }
    };
    let mut drawn = vec![start];
    if amount * total > l1 {
        drawn.push(elbow);
    }
    drawn.push(along(amount));
    let color = mix(if wire.filled { YELLOW } else { RED }, CYAN, hover);
    // pointing at one place quiets the others
    let others = PLACES.iter().filter(|other| **other != place).map(|other| f.wires[other.at()].heat).fold(0., f32::max);
    let p = &p.faded(1. - 0.72 * others * (1. - hover));
    lines(p, &drawn, 4. * u, rgba(0x08, 0x02, 0x04, 150));
    if hover > 0. {
        lines(p, &drawn, 6. * u, fade(CYAN, 0.18 * hover));
    }
    lines(p, &drawn, 1.3 * u, fade(color, 0.62 + 0.38 * hover));
    // the plug at the tile
    p.rect(start.0 - if left { 0. } else { 4. * u }, start.1 - 7. * u, 4. * u, 14. * u, color);
    if amount < 1. {
        return;
    }
    // a signal travelling down it
    let t = (f.time * (0.35 + 0.5 * hover) + place.at() as f32 * 0.37) % 1.8;
    if f.animated && t < 1. {
        let at = along(t);
        p.ellipse(at, 5. * u, 5. * u, fade(color, 0.25));
        p.ellipse(at, 1.9 * u, 1.9 * u, mix(color, Color::WHITE, 0.5));
    }
    // the socket
    let beat = if f.animated { 0.5 + 0.5 * (f.time * 2.4 + place.at() as f32).sin() } else { 0.5 };
    p.ellipse(end, 5.6 * u, 5.6 * u, rgba(0x10, 0x04, 0x07, 215));
    p.ring(end, 5.6 * u, 5.6 * u, 1.5 * u, color);
    p.ellipse(end, 2.3 * u, 2.3 * u, color);
    let r = (7. + 6. * beat) * u;
    p.ring(end, r, r, 1.1 * u, fade(color, 0.45 * (1. - beat) + 0.3 * hover));
}

/// Marks the part of the character a place is about
fn paint_bracket(p: &Painter<'_>, f: &Frame, place: Place, amount: f32) {
    if amount <= 0.01 {
        return;
    }
    let u = f.u;
    let ends = place.bounds();
    let corners = (0..8usize).map(|i| f.camera.project(vec3(ends[i & 1][0], ends[i >> 1 & 1][1], ends[i >> 2 & 1][2])));
    let start = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let (l, t, r, b) = corners.fold(start, |(l, t, r, b), (x, y)| (l.min(x), t.min(y), r.max(x), b.max(y)));
    let out = (4. + 16. * (1. - amount)) * u;
    let (l, t, r, b) = (l - out, t - out, r + out, b + out);
    let arm = (18. * u).min((r - l).min(b - t) / 3.);
    for (x, y, sx, sy) in [(l, t, 1., 1.), (r, t, -1., 1.), (l, b, 1., -1.), (r, b, -1., -1.)] {
        lines(p, &[(x + sx * arm, y), (x, y), (x, y + sy * arm)], 2. * u, fade(CYAN, amount));
    }
}

/// An implant can't be seen, so its page shows where it sits: contacts under the skull and leads down the spine.
fn paint_implant(p: &Painter<'_>, f: &Frame) {
    // those that begin off the middle are on both sides
    const LEADS: [&[[f32; 3]]; 5] = [
        &[[0., 27.1, -4.3], [0., 30.6, -4.3]],
        &[[0., 24.9, -4.3], [0., 24., -2.4], [0., 15.5, -2.4]],
        &[[0.8, 26.8, -4.3], [1.9, 27.9, -4.3], [1.9, 29.6, -4.3]],
        &[[1.1, 26., -4.3], [3.2, 26., -4.3], [4.3, 26.8, -3.4], [4.3, 27.6, -1.2]],
        &[[0.8, 25.2, -4.3], [1.5, 24.4, -4.3], [1.5, 23.4, -2.4], [2.6, 22.2, -2.4], [2.6, 19.5, -2.4]],
    ];
    let Implant { strength, color, live } = f.implant;
    if strength <= 0.01 {
        return;
    }
    let (u, k) = (f.u, f.camera.scale);
    let c = f.camera.project(vec3(0., 26., -4.3));
    let p = &p.faded(strength * if live { 1. } else { 0.55 });
    if live {
        let glow = [(0., fade(color, 0.34)), (0.5, fade(color, 0.10)), (1., fade(color, 0.))];
        p.ellipse(c, 5.5 * k, 5.5 * k, radial(c, 5.5 * k, &glow));
    }
    for (i, lead) in LEADS.iter().enumerate() {
        for side in [1., -1.] {
            if side < 0. && lead[0][0] == 0. {
                continue;
            }
            let line: Vec<(f32, f32)> = lead.iter().map(|[x, y, z]| f.camera.project(vec3(x * side, *y, *z))).collect();
            lines(p, &line, 4. * u, rgba(0x08, 0x02, 0x04, 150));
            lines(p, &line, 1.5 * u, fade(color, 0.85));
            p.ellipse(line[line.len() - 1], 2.6 * u, 2.6 * u, color);
            // signals running out along the leads
            let t = (f.time * 0.55 + i as f32 * 0.21) % 1.4;
            if !live || !f.animated || t >= 1. {
                continue;
            }
            let step = t * (line.len() - 1) as f32;
            let from = (step as usize).min(line.len() - 2);
            let (a, b, t) = (line[from], line[from + 1], step - from as f32);
            let at = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            p.ellipse(at, 4.5 * u, 4.5 * u, fade(color, 0.3));
            p.ellipse(at, 1.8 * u, 1.8 * u, mix(color, Color::WHITE, 0.6));
        }
    }
    p.ellipse(c, 1.15 * k, 1.15 * k, rgba(0x10, 0x04, 0x07, 230));
    p.ring(c, 1.15 * k, 1.15 * k, 1.8 * u, color);
    p.ring(c, 0.62 * k, 0.62 * k, 1.3 * u, fade(color, 0.8));
    p.ellipse(c, 0.3 * k, 0.3 * k, color);
    if live {
        let beat = if f.animated { (f.time * 0.8) % 1. } else { 0.4 };
        let r = (1.15 + 1.9 * beat) * k;
        p.ring(c, r, r, 1.2 * u, fade(color, 0.55 * (1. - beat)));
    }
}

/// The whole frame, without the words on top
pub fn paint(p: &Painter<'_>, backdrop: &mut Backdrop, drawn: &Drawn) {
    let f = &drawn.frame;
    let ((w, h), u) = (f.size, f.u);
    backdrop.paint(p, f);

    // the light behind the character, breathing slowly
    let pulse = if f.animated { 0.5 + 0.5 * (f.time * 0.9).sin() } else { 0.5 };
    let radius = h * 0.62;
    let light = [(0., rgba(0xd8, 0x2a, 0x30, 118)), (0.4, rgba(0x92, 0x18, 0x22, 64)), (1., rgba(0x50, 0x0a, 0x12, 0))];
    let cx = f.camera.centre.0;
    let lit = p.faded(smooth(f.boot * 1.4) * (0.9 + 0.1 * pulse));
    lit.rect(cx - radius, 0., radius * 2., h, radial((cx, h * 0.47), radius, &light));

    let appear = ease_out((f.boot - 0.1) / 0.8);
    if appear > 0. {
        paint_stage(p, f, appear, false);
    }
    paint_character(p, drawn);
    if appear > 0. {
        paint_stage(p, f, appear, true);
    }
    paint_implant(p, f);

    let home = (1. - f.open * 1.8).clamp(0., 1.);
    let panel = smooth((f.open - 0.25) / 0.75);
    if home > 0. {
        for place in PLACES {
            paint_bracket(p, f, place, f.wires[place.at()].bracket);
        }
        for place in PLACES.into_iter().filter(|place| f.wires[place.at()].shown) {
            let amount = ease_out((f.boot - 0.55 - place.at() as f32 * 0.05) / 0.55) * smooth(home * 1.6 - 0.6);
            paint_wire(p, f, place, amount);
        }
    }
    if panel > 0. {
        // the character goes dark behind the list, and behind the other places
        let dark = DEEP.with_a((252. * panel).round() as u8);
        let (from, to) = (f.panel_left - 70. * u, f.panel_left - 6. * u);
        p.rect(from, 0., to - from, h, linear((from, 0.), (to, 0.), &[(0., DEEP.with_a(0)), (1., dark)]));
        p.rect(to, 0., w - to, h, dark);
        let edge = f.tabs_right + 46. * u;
        let shade = rgb(0x0b, 0x04, 0x07);
        let stops = [(0.3, shade.with_a((205. * panel).round() as u8)), (1., shade.with_a(0))];
        p.rect(0., 0., edge, h, linear((0., 0.), (edge, 0.), &stops));
    }

    // top and bottom, behind the words
    let p = &p.faded(smooth(f.boot * 2.4));
    let shade = |a: u8| rgba(0x08, 0x03, 0x05, a);
    p.rect(0., 0., w, 78. * u, linear((0., 0.), (0., 78. * u), &[(0., shade(210)), (1., shade(0))]));
    let floor = h - 86. * u;
    p.rect(0., floor, w, 86. * u, linear((0., floor), (0., h), &[(0., shade(0)), (0.5, shade(205)), (1., shade(235))]));
}
