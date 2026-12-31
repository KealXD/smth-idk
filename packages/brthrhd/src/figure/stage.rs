//! The lobby's stage: your character and, in a party, everyone else in it, standing together.
//!
//! The characters are loose-limbed: limbs are springs that react to movement, so someone can be picked up by dragging,
//! swung around and thrown, and they flop down and walk back to their spot. Party members who join walk in and wave;
//! people who leave walk off. Heads follow the mouse. Dragging the empty stage turns the camera.
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use super::Outfit;
use super::math::{Mat, Vec3, vec3};
use super::mesh::{self, Limb, Movement, Piece};
use super::picture::{Picture, alpha, argb};
use super::plain::{Corner, Raster, Texture};
use super::preview::{Bounds, Part, parts};

const FOV: f32 = 26.;
const GRAVITY: f32 = 460.;
const WALK_SPEED: f32 = 32.;
const MAX_THROW: f32 = 420.;
const TAG_HEIGHT: f32 = 35.;
/// Seconds of lying down before getting up again
const FLOP_LIE: f32 = 2.6;
/// Seconds an afterimage takes to fade
const GHOST_LIFE: f32 = 0.5;
/// Seconds between afterimages while moving
const GHOST_EVERY: f32 = 0.05;
/// How many are kept for one character at most
const GHOST_MAX: usize = 10;
/// How far a pointer moves before it is a drag instead of a click
const DRAG_AFTER: f32 = 5.;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Member {
    /// Their account; empty for you when nobody is signed in
    pub id: String,
    pub name: String,
    pub skin: Arc<Picture>,
    pub slim: bool,
    pub me: bool,
    pub leader: bool,
    pub online: bool,
    pub status: String,
    pub outfit: Outfit,
}

#[derive(Debug, Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, k: f32, damping: f32, dt: f32, force: f32) {
        let a = k * (target - self.x) - damping * self.v + force;
        self.v += a * dt;
        self.x += self.v * dt;
    }
}

fn random(from: f32, to: f32) -> f32 {
    rand::random_range(from..to)
}

fn wrap_degrees(a: f32) -> f32 {
    (a + 180.).rem_euclid(360.) - 180.
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Stand,
    Walk,
    Held,
    Air,
    Leave,
}

struct Ghost {
    time: f32,
    /// The outline, already in its colour
    picture: Arc<Picture>,
    at: (f32, f32),
}

struct Actor {
    /// Stays the same while they are on stage
    key: u64,
    member: Member,
    parts: Vec<Part>,
    pieces: Vec<Piece>,

    pos: Vec3,
    vel: Vec3,
    slot: Vec3,
    exit: Vec3,
    yaw: f32,
    yaw_vel: f32,
    mode: Mode,
    /// 0 is front and centre (you); kept while on stage, so nobody shuffles around.
    slot_index: Option<usize>,
    /// Walks in from the side once their spot is known
    enters: bool,
    wave_on_arrival: bool,
    /// The height they are held at, above the feet
    hang: f32,

    arm_r: [Spring; 2],
    arm_l: [Spring; 2],
    leg_r: [Spring; 2],
    leg_l: [Spring; 2],
    head_yaw: Spring,
    head_pitch: Spring,
    lean: Spring,
    swing_x: Spring,
    swing_z: Spring,
    squash: Spring,
    walk_phase: f32,
    bob: f32,
    wave: f32,
    /// Seconds since they went limp: topple over sideways, lie there, get back up
    flop: Option<f32>,
    /// Degrees the body is tipped over; 90 is lying flat
    topple: f32,
    topple_vel: f32,
    /// Which side they fall to
    topple_dir: f32,
    look: (f32, f32),
    look_timer: f32,
    alpha: f32,
    /// Arm blades out, 0..1
    deploy: f32,
    /// The spine accelerator's quick spin and the afterimages it leaves
    afterimage: bool,
    dash: Option<f32>,
    /// Seconds until the next one, while standing idle
    dash_timer: f32,
    last_ghost: f32,
    ghosts: VecDeque<Ghost>,
    /// Sets this one's idle rhythm apart from the others'
    personal: f32,
    /// Picked up and let go, until back in their spot
    thrown: bool,

    bounds: Bounds,
    depth: f32,
}

impl Actor {
    fn new(member: Member) -> Self {
        Self {
            key: rand::random(),
            member,
            parts: Vec::new(),
            pieces: Vec::new(),
            pos: Vec3::default(),
            vel: Vec3::default(),
            slot: Vec3::default(),
            exit: Vec3::default(),
            yaw: 0.,
            yaw_vel: 0.,
            mode: Mode::Stand,
            slot_index: None,
            enters: false,
            wave_on_arrival: false,
            hang: 28.,
            arm_r: Default::default(),
            arm_l: Default::default(),
            leg_r: Default::default(),
            leg_l: Default::default(),
            head_yaw: Spring::default(),
            head_pitch: Spring::default(),
            lean: Spring::default(),
            swing_x: Spring::default(),
            swing_z: Spring::default(),
            squash: Spring::default(),
            walk_phase: 0.,
            bob: 0.,
            wave: 0.,
            flop: None,
            topple: 0.,
            topple_vel: 0.,
            topple_dir: 1.,
            look: (0., 0.),
            look_timer: random(0.5, 3.),
            alpha: 1.,
            deploy: 0.,
            afterimage: false,
            dash: None,
            dash_timer: 6.,
            last_ghost: f32::MIN,
            ghosts: VecDeque::new(),
            personal: random(0., std::f32::consts::TAU),
            thrown: false,
            bounds: Bounds::default(),
            depth: 0.,
        }
    }

    fn dress(&mut self) {
        let member = &self.member;
        (self.parts, self.pieces) = parts(&member.skin, member.slim, &member.outfit, None);
        self.afterimage = self.pieces.iter().any(|p| p.afterimage);
        if !self.afterimage {
            self.ghosts.clear();
        }
    }

    /// Alone: a three-quarter view. In a group: turned a little towards the middle.
    fn resting_yaw(&self, group: bool) -> f32 {
        if group { (-self.slot.x * 0.35).clamp(-18., 18.) } else { -22. }
    }

    fn on_stage(&self) -> bool {
        self.mode != Mode::Leave
    }

    fn settled(&self) -> bool {
        let busy = [self.swing_x, self.swing_z, self.squash, self.arm_r[1], self.leg_r[0]];
        self.mode == Mode::Stand
            && self.wave <= 0.
            && self.flop.is_none()
            && self.topple == 0.
            && (self.pos - self.slot).length() <= 0.5
            && busy.iter().map(|s| s.v.abs()).sum::<f32>() <= 3.
    }

    fn matrix(&self) -> Mat {
        let mut m = Mat::IDENTITY.translate(self.pos + vec3(0., self.bob, 0.));
        if self.swing_x.x.abs() + self.swing_z.x.abs() > 0.01 {
            m = m.around(vec3(0., self.hang, 0.), |m| m.rotate_z(self.swing_z.x).rotate_x(self.swing_x.x));
        }
        m = m.rotate_y(self.yaw);
        if let Some(dash) = self.dash {
            // one fast turn, quick off the mark and easing to a stop
            let left = 1. - (dash / 0.55).clamp(0., 1.);
            m = m.rotate_y(360. * (1. - left.powi(3)));
        }
        if self.topple != 0. {
            // lifted by half the body's depth as it goes over, so they lie on the floor rather than in it
            m = m
                .translate(vec3(0., 2.2 * self.topple.to_radians().sin().abs(), 0.))
                .rotate_z(self.topple * self.topple_dir);
        }
        let squash = self.squash.x;
        m.scale(vec3(1. + squash * 0.18, 1. - squash * 0.28, 1. + squash * 0.18))
    }

    fn limb_pose(&self, limb: Limb) -> Mat {
        let upper = Mat::IDENTITY.around(vec3(0., 12., 0.), |m| m.rotate_x(self.lean.x));
        let arm = if self.member.slim { 5.5 } else { 6. };
        match limb {
            Limb::Head => upper.around(vec3(0., 24., 0.), |m| m.rotate_y(self.head_yaw.x).rotate_x(self.head_pitch.x)),
            Limb::Body => upper,
            Limb::ArmR => upper.around(vec3(-arm, 22., 0.), |m| m.rotate_z(self.arm_r[1].x).rotate_x(self.arm_r[0].x)),
            Limb::ArmL => upper.around(vec3(arm, 22., 0.), |m| m.rotate_z(self.arm_l[1].x).rotate_x(self.arm_l[0].x)),
            Limb::LegR => {
                Mat::IDENTITY.around(vec3(-2., 12., 0.), |m| m.rotate_x(self.leg_r[0].x).rotate_z(self.leg_r[1].x))
            }
            Limb::LegL => {
                Mat::IDENTITY.around(vec3(2., 12., 0.), |m| m.rotate_x(self.leg_l[0].x).rotate_z(self.leg_l[1].x))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    None,
    Pending { on: Option<u64> },
    Orbit,
    Hold { who: u64, at: Vec3 },
}

/// A picture to put on the screen, in device-independent pixels from the stage's top left
#[derive(Debug, Clone)]
pub struct Layer {
    pub picture: Arc<Picture>,
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
}

/// A name above a head
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub name: String,
    pub second: Option<String>,
    pub leader: bool,
    pub me: bool,
    /// The middle of its bottom edge
    pub x: f32,
    pub y: f32,
    /// Pixels per model unit there
    pub scale: f32,
    pub opacity: f32,
}

/// What the stage looks like now, back to front
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub layers: Vec<Layer>,
    /// Only with company: alone, the lobby already greets you.
    pub tags: Vec<Tag>,
    /// Someone reaches past the edge of the stage, so it has to be drawn above what is beside it.
    pub lifted: bool,
}

pub struct Stage {
    actors: Vec<Actor>,
    size: (f32, f32),
    time: f32,
    animated: bool,
    /// Whether time passes at all; not while the launcher is in the background.
    running: bool,
    started: bool,

    /// Degrees, turned by the user
    orbit: f32,
    orbit_vel: f32,
    /// Seconds since the camera was last turned
    orbit_idle: f32,
    pitch: f32,
    distance: f32,
    distance_vel: f32,
    centre: Vec3,
    centre_vel: Vec3,

    drag: Drag,
    pressed: (f32, f32),
    last: (f32, f32),
    mouse: Option<(f32, f32)>,
    hover: Option<u64>,
    raster: Raster,
}

struct Framing {
    distance: f32,
    centre: Vec3,
    pitch: f32,
    group: bool,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            actors: Vec::new(),
            size: (0., 0.),
            time: 0.,
            animated: true,
            running: true,
            started: false,
            orbit: 0.,
            orbit_vel: 0.,
            orbit_idle: 0.,
            pitch: 7.,
            distance: 90.,
            distance_vel: 0.,
            centre: vec3(0., 17., 0.),
            centre_vel: Vec3::default(),
            drag: Drag::None,
            pressed: (0., 0.),
            last: (0., 0.),
            mouse: None,
            hover: None,
            raster: Raster::default(),
        }
    }
}

impl Stage {
    pub fn set_animated(&mut self, animated: bool) {
        self.animated = animated;
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        if self.size != (width, height) && width > 0. && height > 0. {
            self.size = (width, height);
            // the framing depends on the shape of the stage; when nothing is moving, it is right at once
            if !self.moving() || self.time == 0. {
                self.snap_camera();
            }
        }
    }

    /// Everyone on the stage. The one that is `me` stands in front, the rest around them.
    pub fn set_members(&mut self, members: Vec<Member>) {
        let mut seen = Vec::new();
        for member in members {
            let same = |a: &&mut Actor| {
                a.on_stage() && a.member.me == member.me && (member.me || a.member.id == member.id)
            };
            let actor = if let Some(actor) = self.actors.iter_mut().find(same) {
                let old = std::mem::replace(&mut actor.member, member);
                let new = &actor.member;
                if (old.slim, &old.outfit, &old.skin) != (new.slim, &new.outfit, &new.skin) {
                    actor.dress();
                }
                actor
            } else {
                let mut actor = Actor::new(member);
                actor.dress();
                if self.started && !actor.member.me {
                    actor.mode = Mode::Walk;
                    actor.enters = true;
                    actor.wave_on_arrival = true;
                }
                self.actors.push(actor);
                self.actors.last_mut().expect("just added")
            };
            seen.push(actor.key);
        }
        // whoever is no longer listed walks off
        for actor in self.actors.iter_mut().filter(|a| a.on_stage() && !seen.contains(&a.key)) {
            if matches!(self.drag, Drag::Hold { who, .. } | Drag::Pending { on: Some(who) } if who == actor.key) {
                self.drag = Drag::None;
            }
            actor.mode = Mode::Leave;
            let side = if actor.pos.x >= 0. { 1. } else { -1. };
            actor.exit = vec3(side * 160., 0., actor.pos.z);
        }
        // in the order of the list: me first, then the party in its order
        let place = |a: &Actor| seen.iter().position(|key| *key == a.key).unwrap_or(usize::MAX);
        self.actors.sort_by_key(place);
        let first = !self.started;
        self.lay_out(first);
        self.started = true;
        if first {
            let group = self.framing().group;
            for actor in &mut self.actors {
                actor.yaw = actor.resting_yaw(group);
            }
            self.snap_camera();
        } else if !self.running {
            self.finish_moves();
        }
    }

    /// You in front, the others fanned out behind you in a V, alternating sides. Everyone keeps the spot they got;
    /// newcomers take the free one closest to the front.
    fn lay_out(&mut self, snap: bool) {
        let mut taken = HashSet::new();
        for actor in self.actors.iter_mut().filter(|a| a.on_stage()) {
            if actor.member.me {
                actor.slot_index = Some(0);
            } else if actor.slot_index.is_none_or(|slot| slot == 0 || taken.contains(&slot)) {
                actor.slot_index = None; // gets a free spot below
            }
            taken.extend(actor.slot_index);
        }
        let mut half = 0f32;
        for actor in self.actors.iter_mut().filter(|a| a.on_stage()) {
            let slot = actor.slot_index.unwrap_or_else(|| {
                (1..).find(|slot| !taken.contains(slot)).expect("there is always a free one")
            });
            actor.slot_index = Some(slot);
            taken.insert(slot);
            let rank = slot.div_ceil(2) as f32;
            let side = if slot % 2 == 1 { -1. } else { 1. };
            actor.slot = vec3(side * rank * 14., 0., -rank * 12.);
            half = half.max(actor.slot.x.abs());
        }
        for actor in self.actors.iter_mut().filter(|a| a.on_stage()) {
            if snap {
                actor.pos = actor.slot;
                actor.mode = Mode::Stand;
                actor.thrown = false;
            } else if actor.enters {
                // from the nearer edge of the stage
                let side = if actor.slot.x >= 0. { 1. } else { -1. };
                actor.pos = vec3(side * (half + 70.), 0., actor.slot.z);
            }
            actor.enters = false;
        }
    }

    /// Nothing moves in the background: everyone is where they were going.
    fn finish_moves(&mut self) {
        self.actors.retain(Actor::on_stage);
        let group = self.framing().group;
        for actor in &mut self.actors {
            actor.pos = actor.slot;
            actor.vel = Vec3::default();
            actor.mode = Mode::Stand;
            actor.thrown = false;
            actor.wave_on_arrival = false;
            actor.yaw = actor.resting_yaw(group);
            actor.yaw_vel = 0.;
        }
        self.snap_camera();
    }

    fn framing(&self) -> Framing {
        let (mut from, mut to) = (Vec3::default(), Vec3::default());
        let mut count = 0;
        for actor in self.actors.iter().filter(|a| a.on_stage()) {
            from = vec3(from.x.min(actor.slot.x), 0., from.z.min(actor.slot.z));
            to = vec3(to.x.max(actor.slot.x), 0., to.z.max(actor.slot.z));
            count += 1;
        }
        let group = count > 1;
        let tan = (FOV / 2.).to_radians().tan();
        let aspect = if self.size.1 > 0. { self.size.0 / self.size.1 } else { 1. };
        let high = if group { 46. } else { 38. } / 2. / tan / 0.9;
        let wide = (to.x - from.x + 26.) / 2. / (tan * aspect) / 0.92;
        Framing {
            distance: high.max(wide) + (to.z - from.z) * 0.35,
            centre: vec3((from.x + to.x) / 2., if group { 19.5 } else { 16.5 }, (from.z + to.z) / 2. * 0.7),
            pitch: if group { 13. } else { 7. },
            group,
        }
    }

    fn snap_camera(&mut self) {
        let to = self.framing();
        (self.distance, self.centre, self.pitch) = (to.distance, to.centre, to.pitch);
        self.distance_vel = 0.;
        self.centre_vel = Vec3::default();
    }

    /// Whether another picture is worth making
    pub fn moving(&self) -> bool {
        self.animated || !self.settled()
    }

    fn settled(&self) -> bool {
        self.drag == Drag::None
            && self.distance_vel.abs() <= 0.3
            && self.orbit_vel.abs() <= 0.3
            && self.centre_vel.length() <= 0.3
            && self.actors.iter().all(Actor::settled)
    }

    /// Lets time pass. `running` is off while the launcher is in the background.
    pub fn advance(&mut self, seconds: f32, running: bool) {
        self.running = running;
        if !running {
            return;
        }
        // small steps keep the springs stable on slow frames
        let mut left = seconds.clamp(0., 0.06);
        while left > 0.0001 {
            let step = left.min(1. / 60.);
            self.step(step);
            left -= step;
        }
    }

    fn view(&self) -> Mat {
        Mat::IDENTITY
            .translate(vec3(0., 0., -self.distance))
            .rotate_x(self.pitch)
            .rotate_y(self.orbit)
            .translate(-self.centre)
    }

    fn focal(&self) -> f32 {
        self.size.1 / 2. / (FOV / 2.).to_radians().tan()
    }

    fn project(&self, c: Vec3) -> (f32, f32) {
        let f = self.focal() / (-c.z).max(1.);
        (self.size.0 / 2. + c.x * f, self.size.1 / 2. - c.y * f)
    }

    /// Where the mouse points on the upright plane through a point that faces the camera
    fn unproject(&self, at: (f32, f32), through: Vec3) -> Vec3 {
        let Some(back) = self.view().inverted() else {
            return through;
        };
        let f = self.focal();
        let ray = vec3((at.0 - self.size.0 / 2.) / f, -(at.1 - self.size.1 / 2.) / f, -1.);
        let origin = back.map(Vec3::default());
        let ray = back.map_vector(ray).normalized();
        let mut normal = back.map_vector(vec3(0., 0., -1.));
        normal.y = 0.;
        let normal = normal.normalized();
        let toward = ray.dot(normal);
        if toward.abs() < 1e-4 {
            return through;
        }
        origin + ray * ((through - origin).dot(normal) / toward)
    }

    fn step(&mut self, dt: f32) {
        self.time += dt;
        let t = self.time;
        let live = if self.animated { 1. } else { 0. };

        // ---- the camera frames everyone on stage
        let to = self.framing();
        let group = to.group;
        self.distance_vel += (30. * (to.distance - self.distance) - 11. * self.distance_vel) * dt;
        self.distance += self.distance_vel * dt;
        self.centre_vel += ((to.centre - self.centre) * 30. - self.centre_vel * 11.) * dt;
        self.centre += self.centre_vel * dt;
        self.pitch += (to.pitch - self.pitch) * (dt * 3.).min(1.);
        if self.drag != Drag::Orbit {
            self.orbit_idle += dt;
            // back to the front after a while, with a slow gentle sway
            let target = if self.orbit_idle > 3.5 {
                (if group { 5. } else { 16. }) * (t * 0.3).sin() * live
            } else {
                self.orbit
            };
            self.orbit_vel += (6. * (target - self.orbit) - 4.5 * self.orbit_vel) * dt;
            self.orbit += self.orbit_vel * dt;
        }

        // which way the camera looks along the floor, for heads that follow the mouse
        let mut forward = self.view().inverted().map_or(vec3(0., 0., -1.), |m| m.map_vector(vec3(0., 0., -1.)));
        forward.y = 0.;
        let forward = forward.normalized();
        let mut actors = std::mem::take(&mut self.actors);
        for actor in &mut actors {
            let look_at = match self.mouse {
                Some(mouse) if self.animated && self.drag == Drag::None => {
                    let head = actor.pos + vec3(0., 28., 0.);
                    Some(self.unproject(mouse, head - forward * 45.) - head)
                }
                _ => None,
            };
            let held_at = match self.drag {
                Drag::Hold { who, at } if who == actor.key => Some(at),
                _ => None,
            };
            actor.step(dt, t, group, self.animated, held_at, look_at);
        }
        // anyone who has walked off is gone
        actors.retain(|a| a.on_stage() || a.alpha > 0.01 && (a.exit - a.pos).length() >= 4.);
        self.actors = actors;
    }

    fn actor_at(&self, at: (f32, f32)) -> Option<&Actor> {
        let there = self.actors.iter().filter(|a| a.on_stage() && a.bounds.contains(at.0, at.1, 4.));
        there.min_by(|a, b| a.depth.total_cmp(&b.depth))
    }

    fn actor_mut(&mut self, key: u64) -> Option<&mut Actor> {
        self.actors.iter_mut().find(|a| a.key == key)
    }

    /// The left button went down.
    pub fn press(&mut self, x: f32, y: f32) {
        self.pressed = (x, y);
        self.last = (x, y);
        self.drag = Drag::Pending {
            on: self.actor_at((x, y)).map(|a| a.key),
        };
    }

    /// The pointer moved, also outside the stage while something is dragged.
    pub fn point(&mut self, x: f32, y: f32) {
        self.mouse = Some((x, y));
        if let Drag::Pending { on } = self.drag
            && (x - self.pressed.0).abs() + (y - self.pressed.1).abs() > DRAG_AFTER
        {
            self.drag = Drag::Orbit;
            let pressed = self.pressed;
            let found = on.and_then(|key| self.actors.iter().find(|a| a.key == key));
            if let Some((who, pos)) = found.map(|a| (a.key, a.pos)) {
                let grab = self.unproject(pressed, pos + vec3(0., 20., 0.));
                self.drag = Drag::Hold { who, at: grab };
                if let Some(actor) = self.actor_mut(who) {
                    actor.mode = Mode::Held;
                    actor.wave = 0.;
                    actor.wave_on_arrival = false;
                    actor.hang = (grab.y - pos.y).clamp(8., 33.);
                }
            }
        }
        match self.drag {
            Drag::Hold { who, .. } => {
                let Some((pos, hang)) = self.actors.iter().find(|a| a.key == who).map(|a| (a.pos, a.hang)) else {
                    self.drag = Drag::None;
                    return;
                };
                let mut at = self.unproject((x, y), pos + vec3(0., hang, 0.));
                // neither into the floor nor out of sight
                at.y = at.y.clamp(hang - 2., 120.);
                self.drag = Drag::Hold { who, at };
            }
            Drag::Orbit => {
                self.orbit = (self.orbit + (x - self.last.0) * 0.5).clamp(-75., 75.);
                self.orbit_vel = 0.;
                self.orbit_idle = 0.;
            }
            Drag::None => self.hover = self.actor_at((x, y)).map(|a| a.key),
            Drag::Pending { .. } => {}
        }
        self.last = (x, y);
    }

    /// The left button went up. A click makes someone hop and wave; letting go of someone drops or throws them.
    pub fn release(&mut self) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Pending { on: Some(key) } => {
                if let Some(actor) = self.actor_mut(key) {
                    if actor.mode == Mode::Stand {
                        actor.mode = Mode::Air;
                        actor.vel = vec3(0., 115., 0.);
                    }
                    actor.wave = 1.8;
                }
            }
            Drag::Hold { who, .. } => {
                if let Some(actor) = self.actor_mut(who) {
                    if actor.vel.length() > MAX_THROW {
                        actor.vel = actor.vel.normalized() * MAX_THROW;
                    }
                    actor.mode = Mode::Air;
                    actor.thrown = true;
                }
            }
            _ => {}
        }
    }

    /// The right button: they go limp and fall over.
    pub fn knock_over(&mut self, x: f32, y: f32) {
        if self.drag != Drag::None {
            return;
        }
        let Some(key) = self.actor_at((x, y)).map(|a| a.key) else {
            return;
        };
        let Some(actor) = self.actor_mut(key) else {
            return;
        };
        if actor.mode == Mode::Stand && actor.flop.is_none() && actor.topple == 0. {
            actor.flop = Some(0.);
            actor.topple = 2.;
            actor.topple_vel = 30.;
            actor.topple_dir = if rand::random() { 1. } else { -1. };
            actor.wave = 0.;
        }
    }

    pub fn leave(&mut self) {
        self.mouse = None;
        self.hover = None;
    }

    pub fn dragging(&self) -> bool {
        matches!(self.drag, Drag::Orbit | Drag::Hold { .. })
    }

    /// Who the mouse is on
    pub fn hovered(&self) -> Option<&Member> {
        self.hover.and_then(|key| self.actors.iter().find(|a| a.key == key)).map(|a| &a.member)
    }

    /// Everyone as they are now. `window` is what can be seen of the area around the stage: left, top, right and
    /// bottom, from the stage's top left.
    pub fn draw(&mut self, density: f32, window: (f32, f32, f32, f32)) -> Drawing {
        struct Drawn {
            actor: usize,
            faces: Vec<([Corner; 4], Arc<Texture>, f32)>,
        }
        let view = self.view();
        let light = vec3(-0.35, 0.85, 0.45).normalized();
        let group = self.actors.iter().filter(|a| a.on_stage()).count() > 1;
        let held = match self.drag {
            Drag::Hold { who, .. } => Some(who),
            _ => None,
        };
        let mut drawn = Vec::new();
        let mut tags = Vec::new();
        let mut lifted = false;
        let mut actors = std::mem::take(&mut self.actors);
        for (at, a) in actors.iter_mut().enumerate() {
            let model = a.matrix();
            // whoever is held is drawn on top
            a.depth = if held == Some(a.key) { f32::MIN } else { -(view * model).map(vec3(0., 16., 0.)).z };
            let walk = if matches!(a.mode, Mode::Walk | Mode::Leave) {
                (vec3(a.vel.x, 0., a.vel.z).length() / WALK_SPEED).clamp(0., 1.)
            } else {
                0.
            };
            let poses = mesh::poses(&a.pieces, Movement {
                seconds: self.time + a.personal,
                walk,
                cape_tilt: a.lean.x,
                deploy: a.deploy,
                stride: -a.walk_phase.sin() * walk,
            });
            a.bounds = Bounds::default();
            let mut faces = Vec::new();
            for part in &a.parts {
                let mut world = model * a.limb_pose(part.limb);
                if let Some(piece) = part.piece {
                    world = world * poses[piece];
                }
                let camera = view * world;
                for face in &part.faces {
                    let c = face.corners.map(|corner| camera.map(corner));
                    if c.iter().any(|c| c.z > -1.) {
                        continue; // behind the camera
                    }
                    let normal = (c[3] - c[0]).cross(c[1] - c[0]);
                    if normal.dot(-((c[0] + c[2]) * 0.5)) <= 0. {
                        continue; // turned away
                    }
                    let [w0, w1, _, w3] = face.corners.map(|corner| world.map(corner));
                    let toward = (w3 - w0).cross(w1 - w0).normalized().dot(light).max(0.);
                    let light = if part.glow { 1. } else { 0.62 + 0.38 * toward };
                    let corners = c.map(|c| {
                        let (x, y) = self.project(c);
                        a.bounds.add(x, y);
                        Corner {
                            x,
                            y,
                            inverse: -1. / c.z,
                        }
                    });
                    faces.push((corners, face.texture.clone(), light));
                }
            }
            // past our edge, whoever is there has to be in front of what is beside the stage
            let (w, h) = self.size;
            let inside = |x: f32, y: f32| (2. ..=w - 2.).contains(&x) && (2. ..=h - 2.).contains(&y);
            let all_inside = inside(a.bounds.left - 4., a.bounds.top - 4.) && inside(a.bounds.right + 4., a.bounds.bottom + 4.);
            if a.on_stage() && !all_inside && !faces.is_empty() {
                // wings and hats can reach past the edge while the body is still on stage
                let (x, y) = self.project(view.map(model.map(vec3(0., 16., 0.))));
                lifted |= a.thrown || a.topple != 0. || inside(x, y);
            }
            lifted |= held == Some(a.key);
            if group && a.alpha >= 0.05 {
                let above = view.map(model.map(vec3(0., TAG_HEIGHT, 0.)));
                let (x, y) = self.project(above);
                let hovered = self.hover == Some(a.key) && self.drag == Drag::None;
                tags.push(Tag {
                    name: a.member.name.clone(),
                    second: (a.member.online && hovered && !a.member.status.is_empty()).then(|| a.member.status.clone()),
                    leader: a.member.leader,
                    me: a.member.me,
                    x,
                    y,
                    scale: self.focal() / (-above.z).max(1.),
                    opacity: a.alpha,
                });
            }
            drawn.push(Drawn { actor: at, faces });
        }
        drawn.sort_by(|a, b| actors[b.actor].depth.total_cmp(&actors[a.actor].depth));

        let canvas = if lifted { window } else { (0., 0., self.size.0, self.size.1) };
        let mut layers = Vec::new();
        for Drawn { actor, faces } in drawn {
            let a = &mut actors[actor];
            a.ghosts.retain(|g| (0. ..GHOST_LIFE).contains(&(self.time - g.time)));
            layers.extend(a.ghosts.iter().map(|g| Layer {
                picture: g.picture.clone(),
                x: g.at.0,
                y: g.at.1,
                opacity: a.alpha * 0.5 * (1. - (self.time - g.time) / GHOST_LIFE).powi(2),
            }));
            let Some(area) = a.bounds.within(canvas.0, canvas.1, canvas.2, canvas.3) else {
                continue;
            };
            let at = self.raster.begin(area.0, area.1, area.2, area.3, density);
            for (corners, texture, light) in &faces {
                self.raster.quad(*corners, texture, *light);
            }
            let picture = Arc::new(self.raster.finish());
            if self.animated && a.wants_ghost(self.time) {
                a.last_ghost = self.time;
                a.ghosts.push_back(Ghost {
                    time: self.time,
                    picture: Arc::new(outline(&picture, self.time * 1.7 + a.personal)),
                    at,
                });
                if a.ghosts.len() > GHOST_MAX {
                    a.ghosts.pop_front();
                }
            }
            layers.push(Layer {
                picture,
                x: at.0,
                y: at.1,
                opacity: a.alpha * if a.member.online { 1. } else { 0.55 },
            });
        }
        self.actors = actors;
        Drawing { layers, tags, lifted }
    }
}

/// A picture's outline in one colour of the rainbow
fn outline(picture: &Picture, hue: f32) -> Picture {
    let hue = hue.fract() * 6.;
    let part = |shift: f32| {
        let k = (shift + hue) % 6.;
        1. - 0.8 * k.min(4. - k).clamp(0., 1.)
    };
    let colour = [part(5.), part(3.), part(1.)];
    let pixels = picture.pixels.iter().map(|&p| {
        let a = alpha(p);
        let [r, g, b] = colour.map(|c| (c * a as f32) as u32);
        argb(a, r, g, b)
    });
    Picture {
        pixels: pixels.collect(),
        ..*picture
    }
}

impl Actor {
    fn wants_ghost(&self, now: f32) -> bool {
        let moving = self.mode != Mode::Stand
            || self.dash.is_some()
            || self.topple != 0.
            || self.wave > 0.
            || self.yaw_vel.abs() > 40.
            || self.swing_x.v.abs() + self.swing_z.v.abs() > 30.;
        self.afterimage && moving && now - self.last_ghost >= GHOST_EVERY
    }

    fn step(&mut self, dt: f32, t: f32, group: bool, animated: bool, held_at: Option<Vec3>, look_at: Option<Vec3>) {
        let old_vel = self.vel;
        let online = self.member.online;
        let live = if animated { 1. } else { 0. };
        let breathe = (t * if online { 1.7 } else { 0.9 } + self.personal).sin() * live;

        let yaw_target = self.travel(dt, group, held_at);
        self.fall_over(dt);
        let lying = self.flop.is_some_and(|flop| flop < FLOP_LIE);

        let mut accel = (self.vel - old_vel) * (1. / dt);
        if accel.length() > 5000. {
            accel = accel.normalized() * 5000.;
        }

        // the short way round
        let turn = wrap_degrees(yaw_target - self.yaw);
        self.yaw_vel += (55. * turn - 11. * self.yaw_vel) * dt;
        self.yaw = wrap_degrees(self.yaw + self.yaw_vel * dt);

        // swinging from the hand while held; settles once released
        let held = self.mode == Mode::Held;
        if held {
            self.swing_z.step(0., 30., 2.2, dt, -0.5 * accel.x);
            self.swing_x.step(0., 30., 2.2, dt, 0.5 * accel.z);
        } else {
            self.swing_z.step(0., 140., 16., dt, 0.);
            self.swing_x.step(0., 140., 16., dt, 0.);
        }
        self.swing_z.x = self.swing_z.x.clamp(-75., 75.);
        self.swing_x.x = self.swing_x.x.clamp(-60., 60.);
        self.squash.step(0., 260., 13., dt, 0.);
        self.squash.x = self.squash.x.clamp(-0.5, 0.7);

        self.move_limbs(dt, t, breathe, lying, accel);
        self.use_cyberware(dt, animated && online);
        self.look(dt, animated, lying, look_at);
    }

    /// Moves the body; returns the way it wants to face.
    fn travel(&mut self, dt: f32, group: bool, held_at: Option<Vec3>) -> f32 {
        let mut facing = self.resting_yaw(group);
        match self.mode {
            Mode::Stand => {
                self.vel = Vec3::default();
                self.bob = 0.;
                if (self.slot - self.pos).length() > 1. && self.flop.is_none() {
                    self.mode = Mode::Walk;
                }
            }
            Mode::Walk | Mode::Leave => {
                let leaving = self.mode == Mode::Leave;
                let mut way = if leaving { self.exit } else { self.slot } - self.pos;
                way.y = 0.;
                let far = way.length();
                if far < 0.6 && !leaving {
                    self.pos = self.slot;
                    self.vel = Vec3::default();
                    self.mode = Mode::Stand;
                    self.thrown = false;
                    if std::mem::take(&mut self.wave_on_arrival) {
                        self.wave = 2.2;
                    }
                    return facing;
                }
                let way = way * (1. / far.max(0.001));
                let speed = WALK_SPEED.min(far * 4. + 6.);
                self.vel = way * speed;
                self.pos += self.vel * dt;
                self.pos.y = 0.;
                self.walk_phase += speed * dt * 0.33;
                self.bob = self.walk_phase.sin().abs() * 0.9;
                // where they're going, once there is somewhere to go
                if far > 2. {
                    facing = way.x.atan2(way.z).to_degrees();
                }
                if leaving {
                    self.alpha = if far < 4. { 0. } else { (self.alpha - dt * 0.6).max(0.) };
                }
            }
            Mode::Held => {
                if let Some(at) = held_at {
                    self.vel = (at - vec3(0., self.hang, 0.) - self.pos) * 16.;
                    self.pos += self.vel * dt;
                } else {
                    self.mode = Mode::Air;
                    self.thrown = true;
                }
                self.bob = 0.;
                facing = 0.;
            }
            Mode::Air => self.fly(dt),
        }
        facing
    }

    fn fly(&mut self, dt: f32) {
        const EDGE: f32 = 130.;
        self.vel.y -= GRAVITY * dt;
        self.vel.x *= 1. - 0.4 * dt;
        self.vel.z *= 1. - 0.4 * dt;
        self.pos += self.vel * dt;
        self.bob = 0.;
        // everyone stays on the stage: they bump off its sides
        if self.pos.x.abs() > EDGE {
            self.pos.x = self.pos.x.clamp(-EDGE, EDGE);
            self.vel.x *= -0.4;
        }
        if !(-80. ..=40.).contains(&self.pos.z) {
            self.pos.z = self.pos.z.clamp(-80., 40.);
            self.vel.z *= -0.4;
        }
        if self.pos.y > 0. {
            return;
        }
        let impact = -self.vel.y;
        self.pos.y = 0.;
        if impact > 170. {
            // a hard landing: bounce once, squash, limbs flop
            self.vel = vec3(self.vel.x * 0.5, impact * 0.28, self.vel.z * 0.5);
        } else {
            self.vel = Vec3::default();
            self.mode = Mode::Stand; // stays thrown until back in their spot
        }
        self.squash.v += impact * 0.012;
        for spring in [&mut self.arm_r, &mut self.arm_l].into_iter().flatten() {
            spring.v += random(-1., 1.) * impact * 1.6;
        }
        for leg in [&mut self.leg_r, &mut self.leg_l] {
            leg[0].v += random(-1., 1.) * impact * 1.6;
        }
        self.head_pitch.v += impact * 0.8;
    }

    /// Tips over like a falling plank, bounces, lies still, then gets up.
    fn fall_over(&mut self, dt: f32) {
        if self.mode != Mode::Stand {
            self.flop = None; // picked up, or sent walking
        }
        let Some(flop) = self.flop.map(|flop| flop + dt) else {
            if self.topple != 0. || self.topple_vel != 0. {
                self.topple_vel += (120. * -self.topple - 16. * self.topple_vel) * dt;
                self.topple += self.topple_vel * dt;
                if self.topple.abs() < 0.2 && self.topple_vel.abs() < 2. {
                    (self.topple, self.topple_vel) = (0., 0.);
                }
            }
            return;
        };
        self.flop = Some(flop);
        if flop < FLOP_LIE {
            // gravity pulls harder the further over they are
            self.topple_vel += (900. * self.topple.to_radians().sin() + 140.) * dt;
            self.topple += self.topple_vel * dt;
            if self.topple >= 90. {
                let impact = self.topple_vel;
                self.topple = 90.;
                self.topple_vel = -impact * 0.22;
                if impact > 120. {
                    self.squash.v += impact * 0.004;
                    for spring in [&mut self.arm_r, &mut self.arm_l, &mut self.leg_r, &mut self.leg_l].into_iter().flatten() {
                        spring.v += random(-1., 1.) * impact * 2.2;
                    }
                    self.head_pitch.v += random(-1., 1.) * impact * 1.2;
                    self.head_yaw.v += self.topple_dir * impact * 1.5;
                }
            }
        } else {
            // back on their feet with a little spring
            self.topple_vel += (70. * -self.topple - 11. * self.topple_vel) * dt;
            self.topple += self.topple_vel * dt;
            if flop > FLOP_LIE + 1.4 && self.topple.abs() < 0.5 && self.topple_vel.abs() < 5. {
                self.flop = None;
                (self.topple, self.topple_vel) = (0., 0.);
            }
        }
    }

    /// Limbs are loose springs: movement swings them, and they lag behind it.
    fn move_limbs(&mut self, dt: f32, t: f32, breathe: f32, lying: bool, accel: Vec3) {
        const K: f32 = 150.;
        const DAMP: f32 = 11.;
        const INERTIA: f32 = 1.1;
        // forwards and sideways, in degrees
        let mut arm_r = (2. * breathe, -5. - 1.5 * breathe);
        let mut arm_l = (-2. * breathe, 5. + 1.5 * breathe);
        let (mut leg_r, mut leg_l, mut lean) = ((0., 0.), (0., 0.), 0.);
        let p = self.personal;
        match self.mode {
            Mode::Walk | Mode::Leave => {
                let s = self.walk_phase.sin();
                arm_r.0 = 28. * s;
                arm_l.0 = -28. * s;
                leg_r.0 = -34. * s;
                leg_l.0 = 34. * s;
                lean = 4.;
            }
            Mode::Held => {
                // kicking and flailing
                arm_r = (-12. * (t * 7.).sin(), -30. + 22. * (t * 11. + p).sin());
                arm_l = (12. * (t * 7. + 1.).sin(), 30. - 22. * (t * 11. + p + 0.7).sin());
                leg_r = (30. * (t * 9.).sin(), -6.);
                leg_l = (-30. * (t * 9.).sin(), 6.);
            }
            Mode::Air => {
                arm_r.1 = -70.;
                arm_l.1 = 70.;
                leg_r = (-15., -10.);
                leg_l = (10., 10.);
            }
            Mode::Stand if !self.member.online => {
                arm_r.1 = -2.;
                arm_l.1 = 2.;
            }
            Mode::Stand => {}
        }
        if lying {
            // limp: nothing holding them up
            arm_r = (-18., -30. * self.topple_dir - 18.);
            arm_l = (12., -30. * self.topple_dir + 18.);
            leg_r = (8., -9.);
            leg_l = (-6., 9.);
            lean = 0.;
            self.wave = 0.;
        }
        if self.wave > 0. {
            self.wave -= dt;
            arm_r = (-8., -150. + 22. * (t * 13.).sin());
        }
        // the push in their own frame: x to their right, z to their front
        let (sin, cos) = self.yaw.to_radians().sin_cos();
        let ax = accel.dot(vec3(cos, 0., -sin));
        let az = accel.dot(vec3(sin, 0., cos));
        let ay = accel.y;
        self.arm_r[0].step(arm_r.0, K, DAMP, dt, INERTIA * az);
        self.arm_l[0].step(arm_l.0, K, DAMP, dt, INERTIA * az);
        self.arm_r[1].step(arm_r.1, K, DAMP, dt, -INERTIA * ax + 0.4 * ay);
        self.arm_l[1].step(arm_l.1, K, DAMP, dt, -INERTIA * ax - 0.4 * ay);
        for (leg, to) in [(&mut self.leg_r, leg_r), (&mut self.leg_l, leg_l)] {
            leg[0].step(to.0, K * 1.4, DAMP * 1.2, dt, INERTIA * 0.7 * az);
            leg[1].step(to.1, K * 1.4, DAMP * 1.2, dt, -INERTIA * 0.5 * ax);
        }
        self.lean.step(lean, 80., 12., dt, 0.25 * az);
        self.arm_r[1].x = self.arm_r[1].x.clamp(-175., 40.);
        self.arm_l[1].x = self.arm_l[1].x.clamp(-40., 175.);
    }

    /// The spine accelerator now and then spins its wearer round in a blur of afterimages, also when picked up or
    /// thrown; arm blades come out for it.
    fn use_cyberware(&mut self, dt: f32, lively: bool) {
        let idle = lively && self.mode == Mode::Stand && self.flop.is_none() && self.topple == 0.;
        if let Some(dash) = self.dash {
            self.dash = Some(dash + dt).filter(|dash| *dash <= 0.7);
        } else if self.afterimage && idle {
            self.dash_timer -= dt;
            if self.dash_timer <= 0. {
                self.dash = Some(0.);
                self.dash_timer = random(9., 15.);
            }
        }
        let fighting = matches!(self.mode, Mode::Held | Mode::Air) || self.dash.is_some();
        let (to, speed) = if fighting { (1., 14.) } else { (0., 5.) };
        self.deploy += (to - self.deploy) * (dt * speed).min(1.);
    }

    /// Heads follow the mouse, or look around now and then.
    fn look(&mut self, dt: f32, animated: bool, lying: bool, look_at: Option<Vec3>) {
        let (yaw, pitch) = if lying {
            (self.topple_dir * 25., -6.)
        } else if !self.member.online {
            (0., 24.) // dozing
        } else if matches!(self.mode, Mode::Held | Mode::Air) {
            (0., 18.)
        } else if let Some(d) = look_at {
            let along = (d.x * d.x + d.z * d.z).sqrt();
            (wrap_degrees(d.x.atan2(d.z).to_degrees() - self.yaw), -d.y.atan2(along).to_degrees())
        } else if animated {
            self.look_timer -= dt;
            if self.look_timer <= 0. {
                self.look_timer = random(2., 6.);
                self.look = (random(-35., 35.), random(-8., 10.));
            }
            self.look
        } else {
            (0., 0.)
        };
        self.head_yaw.step(yaw.clamp(-55., 55.), 90., 13., dt, 0.);
        self.head_pitch.step(pitch.clamp(-30., 30.), 90., 13., dt, 0.);
        self.head_pitch.x = self.head_pitch.x.clamp(-40., 45.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f32, f32, f32, f32) = (-400., -200., 800., 600.);

    fn member(id: &str, me: bool) -> Member {
        Member {
            id: id.to_owned(),
            name: id.to_owned(),
            skin: Arc::new(mesh::tests::skin()),
            me,
            online: true,
            status: "In the launcher".to_owned(),
            ..Member::default()
        }
    }

    fn stage(ids: &[&str]) -> Stage {
        let mut stage = Stage::default();
        stage.resize(400., 400.);
        stage.set_members(ids.iter().enumerate().map(|(i, id)| member(id, i == 0)).collect());
        stage
    }

    fn run(stage: &mut Stage, seconds: f32) {
        for _ in 0..(seconds * 30.) as usize {
            stage.advance(1. / 30., true);
        }
    }

    #[test]
    fn alone_you_stand_in_the_middle_without_a_name() {
        let mut stage = stage(&["me"]);
        let drawing = stage.draw(1., WINDOW);
        assert_eq!((drawing.layers.len(), drawing.tags.len(), drawing.lifted), (1, 0, false));
        let layer = &drawing.layers[0];
        let middle = layer.x + layer.picture.width as f32 / 2.;
        assert!((middle - 200.).abs() < 25., "around the middle, not at {middle}");
        assert!(layer.picture.height > 200, "big enough to see");
    }

    #[test]
    fn people_walk_in_wave_and_walk_off() {
        let mut stage = stage(&["me"]);
        stage.set_members(vec![member("me", true), member("friend", false)]);
        assert_eq!(stage.actors[1].mode, Mode::Walk);
        assert!(stage.actors[1].pos.x.abs() > 60., "from the side");
        run(&mut stage, 4.);
        assert_eq!(stage.actors[1].mode, Mode::Stand);
        assert!(stage.actors[1].wave > 0.);
        let drawing = stage.draw(1., WINDOW);
        assert_eq!((drawing.layers.len(), drawing.tags.len()), (2, 2));
        stage.set_members(vec![member("me", true)]);
        assert_eq!(stage.actors[1].mode, Mode::Leave);
        run(&mut stage, 4.);
        assert_eq!(stage.actors.len(), 1);
    }

    #[test]
    fn spots_are_kept_when_someone_leaves() {
        let mut stage = stage(&["me", "a", "b"]);
        let b = stage.actors[2].slot;
        stage.set_members(vec![member("me", true), member("b", false), member("c", false)]);
        let slot = |stage: &Stage, id: &str| stage.actors.iter().find(|a| a.member.id == id).map(|a| a.slot);
        assert_eq!(slot(&stage, "b"), Some(b));
        assert_eq!(slot(&stage, "c"), Some(vec3(-14., 0., -12.)), "the free spot closest to the front");
    }

    #[test]
    fn dragging_throws_and_everyone_walks_back() {
        let mut stage = stage(&["me", "friend"]);
        stage.draw(1., WINDOW);
        stage.press(200., 200.);
        stage.point(204., 200.);
        assert!(!stage.dragging(), "a click can wobble a little");
        for i in 0..12 {
            stage.point(200. + i as f32 * 40., 180.);
            stage.advance(1. / 30., true);
        }
        assert!(stage.dragging());
        let drawing = stage.draw(1., WINDOW);
        assert!(drawing.lifted, "in front of what is beside the stage");
        stage.release();
        assert!(!stage.dragging());
        run(&mut stage, 9.);
        let me = &stage.actors[0];
        assert!((me.pos - me.slot).length() < 1., "back at {:?} from {:?}", me.slot, me.pos);
        assert!(!me.thrown);
    }

    #[test]
    fn clicks_wave_and_right_clicks_knock_over() {
        let mut stage = stage(&["me"]);
        stage.draw(1., WINDOW);
        stage.press(200., 200.);
        stage.release();
        assert!(stage.actors[0].wave > 0. && stage.actors[0].mode == Mode::Air);
        run(&mut stage, 3.);
        stage.draw(1., WINDOW);
        stage.knock_over(200., 200.);
        run(&mut stage, 1.5);
        assert_eq!(stage.actors[0].topple, 90.);
        run(&mut stage, 4.);
        assert_eq!(stage.actors[0].topple, 0.);
    }

    #[test]
    fn a_still_stage_settles() {
        let mut stage = stage(&["me", "friend"]);
        stage.set_animated(false);
        run(&mut stage, 6.);
        assert!(!stage.moving());
        // in the background nobody is left half way
        stage.advance(0.03, false);
        stage.set_members(vec![member("me", true), member("other", false)]);
        assert!(stage.actors.iter().all(|a| a.pos == a.slot) && stage.actors.len() == 2);
    }
}
