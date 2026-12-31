//! The pieces of what is worn, and the player underneath.
use std::sync::{Arc, LazyLock};

use serde_json::Value;

use super::Outfit;
use super::math::{Mat, Vec3, vec3};
use super::picture::{Picture, alpha};
use crate::bundled;
use crate::cosmetics::{Slot, Wardrobe};

/// How a piece moves; the same as in the mod
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    None,
    Flap,
    Sway,
    Spin,
    Halo,
    Twitch,
    LegacyFlap { right: bool },
    Flutter { right: bool },
    Cape,
    Blade,
    Pump,
}

/// The part of the body something belongs to and moves with
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limb {
    Head,
    Body,
    ArmR,
    ArmL,
    LegR,
    LegL,
}

impl Limb {
    pub const ALL: [Self; 6] = [Self::Head, Self::Body, Self::ArmR, Self::ArmL, Self::LegR, Self::LegL];

    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "head" => Self::Head,
            "body" => Self::Body,
            "right_arm" => Self::ArmR,
            "left_arm" => Self::ArmL,
            "right_leg" => Self::LegR,
            "left_leg" => Self::LegL,
            _ => return None,
        })
    }

    /// Where the game's own player model turns it, in the game's model space
    fn pivot_in_game(self) -> Vec3 {
        match self {
            Self::ArmR => vec3(-5., 2., 0.),
            Self::ArmL => vec3(5., 2., 0.),
            Self::LegR => vec3(-1.9, 12., 0.),
            Self::LegL => vec3(1.9, 12., 0.),
            Self::Head | Self::Body => Vec3::default(),
        }
    }
}

/// Corners go round from the texture's top left; the side shown is where (c3 - c0) x (c1 - c0) points.
#[derive(Debug, Clone)]
pub struct Quad {
    pub corners: [Vec3; 4],
    pub texture: Arc<Picture>,
}

#[derive(Debug, Clone)]
pub struct Piece {
    /// In the piece's own frame: the game's units around its pivot, or model space for the cape
    pub quads: Vec<Quad>,
    pub limb: Limb,
    pub slot: Slot,
    /// Drawn at full brightness: neon strips, lenses
    pub glow: bool,
    /// Leaves a smear of afterimages behind
    pub afterimage: bool,
    /// A jointed piece hangs off an earlier one.
    parent: Option<usize>,
    pivot: Vec3,
    /// Degrees; turned around z, then y, then x
    rot: Vec3,
    motion: Motion,
    amount: Vec3,
    lag: f32,
    /// Seconds for a beat of the wings
    beat: f32,
    index: usize,
}

struct Box3 {
    uv: [usize; 2],
    size: [usize; 3],
    min: Vec3,
    max: Vec3,
}

impl Box3 {
    /// Where each face is on the texture (x, y, width, height), and its corners
    fn faces(&self) -> [([usize; 4], [Vec3; 4]); 6] {
        let ([u, v], [w, h, d]) = (self.uv, self.size);
        let (n, x) = (self.min, self.max);
        let front = [vec3(n.x, x.y, x.z), vec3(x.x, x.y, x.z), vec3(x.x, n.y, x.z), vec3(n.x, n.y, x.z)];
        let back = [vec3(x.x, x.y, n.z), vec3(n.x, x.y, n.z), vec3(n.x, n.y, n.z), vec3(x.x, n.y, n.z)];
        let right = [vec3(n.x, x.y, n.z), vec3(n.x, x.y, x.z), vec3(n.x, n.y, x.z), vec3(n.x, n.y, n.z)];
        let left = [vec3(x.x, x.y, x.z), vec3(x.x, x.y, n.z), vec3(x.x, n.y, n.z), vec3(x.x, n.y, x.z)];
        let top = [vec3(n.x, x.y, n.z), vec3(x.x, x.y, n.z), vec3(x.x, x.y, x.z), vec3(n.x, x.y, x.z)];
        let bottom = [vec3(n.x, n.y, x.z), vec3(x.x, n.y, x.z), vec3(x.x, n.y, n.z), vec3(n.x, n.y, n.z)];
        [
            ([u + d, v + d, w, h], front),
            ([u + d + w + d, v + d, w, h], back),
            ([u, v + d, d, h], right),
            ([u + d + w, v + d, d, h], left),
            ([u + d, v, w, d], top),
            ([u + d + w, v, w, d], bottom),
        ]
    }

    /// `res`: texture pixels for each unit of the layout. Faces that are all holes are left out.
    fn quads(&self, texture: &Picture, res: usize) -> Vec<Quad> {
        let faces = self.faces().into_iter();
        faces
            .filter_map(|([x, y, w, h], corners)| {
                let texture = texture.cut(x * res, y * res, w * res, h * res)?;
                texture.pixels.iter().any(|&p| alpha(p) > 0).then(|| Quad {
                    corners,
                    texture: Arc::new(texture),
                })
            })
            .collect()
    }
}

static SPEC: LazyLock<Value> = LazyLock::new(|| {
    bundled::get("cosmetics/wearables.json")
        .and_then(|json| serde_json::from_slice(json).ok())
        .unwrap_or_default()
});

fn cape(texture: &Picture) -> Option<Piece> {
    if texture.width == 0 || texture.height == 0 {
        return None;
    }
    // past 16 pixels per unit (1024x512) there is nothing more to see at the size this is drawn
    let res = (texture.width / 64).clamp(1, 16);
    let fitted;
    let texture = if (texture.width, texture.height) == (64 * res, 32 * res) {
        texture
    } else {
        fitted = texture.resized(64 * res, 32 * res);
        &fitted
    };
    let shape = Box3 {
        uv: [0, 0],
        size: [10, 16, 1],
        min: vec3(-5., 8., -3.2),
        max: vec3(5., 24., -2.2),
    };
    let mut quads = shape.quads(texture, res);
    // turned around, as the game does: the outside faces away from the body
    let turned = Mat::IDENTITY.around(vec3(0., 0., -2.7), |m| m.rotate_y(180.));
    for corner in quads.iter_mut().flat_map(|q| &mut q.corners) {
        *corner = turned.map(*corner);
    }
    Some(Piece {
        quads,
        limb: Limb::Body,
        slot: Slot::Cape,
        glow: false,
        afterimage: false,
        parent: None,
        // hinged at the top of the back; the bottom swings out behind
        pivot: vec3(0., 24., -2.2),
        rot: Vec3::default(),
        motion: Motion::Cape,
        amount: Vec3::default(),
        lag: 0.,
        beat: 1.6,
        index: 0,
    })
}

fn number(value: &Value) -> f32 {
    value.as_f64().unwrap_or_default() as f32
}

fn triple(value: &Value) -> Option<Vec3> {
    let list = value.as_array().filter(|list| list.len() == 3)?;
    Some(vec3(number(&list[0]), number(&list[1]), number(&list[2])))
}

fn motion(value: &Value) -> (Motion, Vec3, f32) {
    if let Some(how) = value.as_object() {
        let part = |key: &str| how.get(key).map_or(0., number);
        let amount = vec3(part("x"), part("y"), part("z"));
        let kind = match how.get("type").and_then(Value::as_str) {
            Some("sway") => Motion::Sway,
            Some("spin") => Motion::Spin,
            Some("blade") => Motion::Blade,
            Some("pump") => Motion::Pump,
            _ => Motion::Flap,
        };
        return (kind, amount, part("lag"));
    }
    let kind = match value.as_str() {
        Some("halo") => Motion::Halo,
        Some("twitch") => Motion::Twitch,
        Some("spin") => Motion::Spin,
        Some("flap_right") => Motion::LegacyFlap { right: true },
        Some("flap_left") => Motion::LegacyFlap { right: false },
        Some("flutter_right") => Motion::Flutter { right: true },
        Some("flutter_left") => Motion::Flutter { right: false },
        _ => Motion::None,
    };
    (kind, Vec3::default(), 0.)
}

fn wearable(out: &mut Vec<Piece>, slot: Slot, id: &str) {
    let Some(spec) = SPEC.get(slot.key()).and_then(|kind| kind.get(id)) else {
        return;
    };
    let Some(texture) = bundled::get(&format!("cosmetics/textures/{}/{id}.png", slot.key())).and_then(Picture::from_png)
    else {
        return;
    };
    let size = spec["texture"].as_u64().unwrap_or(64).max(1) as usize;
    let res = (texture.width / size).max(1);
    let whole_glow = spec["glow"].as_bool().unwrap_or_default();
    let fallback = if slot == Slot::Head { Limb::Head } else { Limb::Body };
    let first = out.len();
    for (index, part) in spec["parts"].as_array().into_iter().flatten().enumerate() {
        let parent = part["parent"].as_u64().map(|p| p as usize).filter(|p| *p < index).map(|p| first + p);
        let limb = match parent {
            Some(parent) => out[parent].limb,
            None => part["attach"].as_str().and_then(Limb::named).unwrap_or(fallback),
        };
        let (motion, amount, lag) = motion(&part["anim"]);
        let mut quads = Vec::new();
        for cube in part["cubes"].as_array().into_iter().flatten() {
            let uv = [0, 1].map(|i| cube["uv"][i].as_u64().unwrap_or_default() as usize);
            let [x, y, z, w, h, d] = [0, 1, 2, 3, 4, 5].map(|i| number(&cube["box"][i]));
            // how much bigger it is than its texture: one number, or one for each direction
            let grow = &cube["inflate"];
            let grow = triple(grow).unwrap_or_else(|| {
                let all = number(grow);
                vec3(all, all, all)
            });
            // built with our axes (y and z flipped), then turned back into the part's own frame
            let shape = Box3 {
                uv,
                size: [w, h, d].map(|side| side.ceil().max(0.) as usize),
                min: vec3(x - grow.x, -(y + h) - grow.y, -(z + d) - grow.z),
                max: vec3(x + w + grow.x, -y + grow.y, -z + grow.z),
            };
            let mut faces = shape.quads(&texture, res);
            for corner in faces.iter_mut().flat_map(|q| &mut q.corners) {
                *corner = vec3(corner.x, -corner.y, -corner.z);
            }
            quads.append(&mut faces);
        }
        // kept even when empty: a bare joint still carries what hangs off it
        out.push(Piece {
            quads,
            limb,
            slot,
            glow: whole_glow || part["glow"].as_bool().unwrap_or_default(),
            afterimage: spec["afterimage"].as_bool().unwrap_or_default(),
            parent,
            pivot: triple(&part["pivot"]).unwrap_or_default(),
            rot: triple(&part["rot"]).unwrap_or_default(),
            motion,
            amount,
            lag,
            beat: spec["beat"].as_f64().unwrap_or(1.6) as f32,
            index,
        });
    }
}

/// The pieces of an outfit. `cape` is worn instead of the outfit's own, if given.
pub fn build(outfit: &Outfit, cape_image: Option<&Picture>) -> Vec<Piece> {
    let mut out = Vec::new();
    let stored = || {
        let png = Wardrobe::open()?.cape_png(&outfit.cape)?;
        Picture::from_png(&png)
    };
    match cape_image {
        Some(image) => out.extend(cape(image)),
        None if !outfit.cape.is_empty() => out.extend(stored().as_ref().and_then(cape)),
        None => {}
    }
    for (slot, id) in [
        (Slot::Head, &outfit.head),
        (Slot::Back, &outfit.back),
        (Slot::Arms, &outfit.arms),
        (Slot::Legs, &outfit.legs),
    ] {
        if !id.is_empty() {
            wearable(&mut out, slot, id);
        }
    }
    out
}

/// What the wearer is doing, for what moves with it
#[derive(Debug, Clone, Copy, Default)]
pub struct Movement {
    pub seconds: f32,
    /// 0..1; deepens the strokes of wings and lifts a cape
    pub walk: f32,
    /// How far the body leans forward, in degrees; a cape hangs straight down all the same.
    pub cape_tilt: f32,
    /// 0..1; swings arm blades out
    pub deploy: f32,
    /// -1..1, the swing of the right leg; pumps leg struts
    pub stride: f32,
}

/// A quick downstroke, a slower recovery, eased at both ends
fn wave(phase: f32) -> f32 {
    const DOWN: f32 = 0.38;
    let ease = |s: f32| s * s * (3. - 2. * s);
    let p = phase - phase.floor();
    if p < DOWN {
        1. - 2. * ease(p / DOWN)
    } else {
        -1. + 2. * ease((p - DOWN) / (1. - DOWN))
    }
}

/// Where each piece is: from its own frame to model space
pub fn poses(pieces: &[Piece], how: Movement) -> Vec<Mat> {
    let (t, walk) = (how.seconds, how.walk);
    // the game's model space: y down, the front is -z, the neck at the origin
    let from_game = Mat::IDENTITY.translate(vec3(0., 24., 0.)).scale(vec3(1., -1., -1.));
    let ticks = t * 20.;
    let mut out = Vec::with_capacity(pieces.len());
    let mut chain: Vec<Mat> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if p.motion == Motion::Cape {
            // a gentle sway at rest; it lifts out behind while walking
            let lift = 7. + 3.5 * (t * 1.3).sin() + 1.5 * (t * 3.1).sin() + walk * (22. + 4. * (t * 7.).sin());
            out.push(Mat::IDENTITY.around(p.pivot, |m| m.rotate_x((lift - how.cape_tilt).max(3.))));
            chain.push(Mat::IDENTITY);
            continue;
        }
        let mut offset = p.pivot;
        let mut rot = p.rot;
        let beat = ticks / (p.beat * 20.).max(2.);
        match p.motion {
            Motion::Flap => rot += p.amount * (wave(beat - p.lag) * (1. + 0.35 * walk)),
            Motion::Sway => rot += p.amount * ((beat - p.lag) * std::f32::consts::TAU).sin(),
            Motion::Spin if p.amount.y == 0. => rot.y += (ticks * 0.6).to_degrees(),
            Motion::Spin => rot.y += ticks * p.amount.y,
            Motion::Halo => {
                offset.y += (ticks * 0.08).sin() * 0.6;
                rot.y += (ticks * 0.03).to_degrees();
            }
            Motion::Twitch => {
                let side = if p.index == 0 { -1. } else { 1. };
                let pull = (ticks * 0.05 + p.index as f32).sin().max(0.).powi(24) * 0.25;
                rot.z += pull.to_degrees() * side;
            }
            Motion::LegacyFlap { right } => {
                let a = (0.15 + 0.25 * walk) * (0.5 + 0.5 * (ticks * (0.12 + 0.2 * walk)).sin());
                rot.y += a.to_degrees() * if right { -1. } else { 1. };
            }
            Motion::Flutter { right } => {
                let a = 0.35 * (0.5 + 0.5 * (ticks * 0.45).sin());
                rot.y += a.to_degrees() * if right { -1. } else { 1. };
            }
            Motion::Blade => rot += p.amount * how.deploy,
            Motion::Pump => {
                // with the stride (the left leg swings the other way), and a slight hum at rest
                let side = if matches!(p.limb, Limb::LegL | Limb::ArmL) { -1. } else { 1. };
                rot += p.amount * (how.stride * side + 0.15 * (ticks * 0.1 + p.index as f32).sin());
            }
            Motion::None | Motion::Cape => {}
        }
        let joint = match p.parent {
            Some(parent) => chain[parent],
            None => Mat::IDENTITY.translate(p.limb.pivot_in_game()),
        };
        let m = joint.translate(offset).rotate_z(rot.z).rotate_y(rot.y).rotate_x(rot.x);
        chain.push(m);
        out.push(from_game * m);
    }
    out
}

/// The player's own body: each limb with its faces, the outer layer included
pub fn player(skin: &Picture, slim: bool) -> Vec<(Limb, Vec<Quad>)> {
    let res = skin.width / 64;
    if res < 1 {
        return Vec::new();
    }
    let modern = skin.height >= 64 * res;
    let arm = if slim { 3 } else { 4 };
    let reach = 4. + arm as f32;
    let part = |uv: [usize; 2], size: [usize; 3], min: Vec3, max: Vec3, grow: f32, mirror: bool| {
        let by = vec3(grow, grow, grow);
        let shape = Box3 {
            uv,
            size,
            min: min - by,
            max: max + by,
        };
        let mut faces = shape.faces();
        if mirror {
            // old 64x32 skins use the right limb, mirrored, for the left one
            let (right, left) = (faces[2].0, faces[3].0);
            faces[2].0 = left;
            faces[3].0 = right;
        }
        let quads = faces.into_iter().filter_map(|([x, y, w, h], corners)| {
            let mut texture = skin.cut(x * res, y * res, w * res, h * res)?;
            if mirror {
                texture = texture.mirrored();
            }
            if grow > 0. {
                // an outer layer painted all over in one colour is almost always junk on old skins
                let first = texture.pixels[0];
                let blank = texture.pixels.iter().all(|&p| alpha(p) <= 25);
                if blank || (alpha(first) == 255 && texture.pixels.iter().all(|&p| p == first)) {
                    return None;
                }
            } else {
                // the game draws the inner layer solid
                texture.pixels.iter_mut().for_each(|p| *p |= 0xff00_0000);
            }
            Some(Quad {
                corners,
                texture: Arc::new(texture),
            })
        });
        quads.collect::<Vec<_>>()
    };
    let head = (vec3(-4., 24., -4.), vec3(4., 32., 4.));
    let body = (vec3(-4., 12., -2.), vec3(4., 24., 2.));
    let arm_r = (vec3(-reach, 12., -2.), vec3(-4., 24., 2.));
    let arm_l = (vec3(4., 12., -2.), vec3(reach, 24., 2.));
    let leg_r = (vec3(-4., 0., -2.), vec3(0., 12., 2.));
    let leg_l = (vec3(0., 0., -2.), vec3(4., 12., 2.));
    let (arms, legs) = ([arm, 12, 4], [4, 12, 4]);
    Limb::ALL
        .into_iter()
        .map(|limb| {
            let mut quads = match limb {
                Limb::Head => part([0, 0], [8, 8, 8], head.0, head.1, 0., false),
                Limb::Body => part([16, 16], [8, 12, 4], body.0, body.1, 0., false),
                Limb::ArmR => part([40, 16], arms, arm_r.0, arm_r.1, 0., false),
                Limb::LegR => part([0, 16], legs, leg_r.0, leg_r.1, 0., false),
                Limb::ArmL if modern => part([32, 48], arms, arm_l.0, arm_l.1, 0., false),
                Limb::LegL if modern => part([16, 48], legs, leg_l.0, leg_l.1, 0., false),
                Limb::ArmL => part([40, 16], arms, arm_l.0, arm_l.1, 0., true),
                Limb::LegL => part([0, 16], legs, leg_l.0, leg_l.1, 0., true),
            };
            quads.extend(match limb {
                Limb::Head => part([32, 0], [8, 8, 8], head.0, head.1, 0.5, false),
                _ if !modern => Vec::new(),
                Limb::Body => part([16, 32], [8, 12, 4], body.0, body.1, 0.25, false),
                Limb::ArmR => part([40, 32], arms, arm_r.0, arm_r.1, 0.25, false),
                Limb::ArmL => part([48, 48], arms, arm_l.0, arm_l.1, 0.25, false),
                Limb::LegR => part([0, 32], legs, leg_r.0, leg_r.1, 0.25, false),
                Limb::LegL => part([0, 48], legs, leg_l.0, leg_l.1, 0.25, false),
            });
            (limb, quads)
        })
        .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::cosmetics::items;

    pub fn skin() -> Picture {
        let mut skin = Picture::new(64, 64);
        for (i, p) in skin.pixels.iter_mut().enumerate() {
            let (x, y) = (i % 64, i / 64);
            // the inner layer only: the outer ones stay see-through
            let inner = y < 16 && x < 32 || (16..32).contains(&y) || y >= 48 && (16..48).contains(&x);
            if inner {
                *p = super::super::picture::argb(255, 90 + (x * 2) as u32, 70 + (y * 2) as u32, 140);
            }
        }
        skin
    }

    #[test]
    fn everything_in_the_catalogue_has_a_shape() {
        for slot in [Slot::Cape, Slot::Head, Slot::Back, Slot::Arms, Slot::Legs] {
            for item in items(slot) {
                let mut outfit = Outfit::default();
                let place = match slot {
                    Slot::Cape => {
                        let png = bundled::get(&format!("cosmetics/textures/cape/{}.png", item.id));
                        let art = png.and_then(Picture::from_png);
                        assert!(art.as_ref().and_then(cape).is_some_and(|p| p.quads.len() == 6), "cape {}", item.id);
                        continue;
                    }
                    Slot::Head => &mut outfit.head,
                    Slot::Back => &mut outfit.back,
                    Slot::Arms => &mut outfit.arms,
                    _ => &mut outfit.legs,
                };
                place.push_str(&item.id);
                let pieces = build(&outfit, None);
                assert!(pieces.iter().any(|p| !p.quads.is_empty()), "{} {}", slot.key(), item.id);
                for (piece, pose) in pieces.iter().zip(poses(&pieces, Movement::default())) {
                    for corner in piece.quads.iter().flat_map(|q| q.corners) {
                        let at = pose.map(corner);
                        assert!(at.length() < 100. && at.y > -8., "{} {} at {at:?}", slot.key(), item.id);
                    }
                }
            }
        }
    }

    #[test]
    fn a_player_has_all_limbs() {
        let modern = player(&skin(), false);
        assert_eq!(modern.len(), 6);
        assert!(modern.iter().all(|(_, quads)| quads.len() == 6), "only the inner layer is painted");
        let mut old = skin();
        old.height = 32;
        old.pixels.truncate(64 * 32);
        let old = player(&old, true);
        assert!(old.iter().all(|(_, quads)| quads.len() == 6));
        // the left arm is the right one mirrored
        let front = |limb: usize| old[limb].1[0].texture.as_ref().clone();
        assert_eq!(front(3), front(2).mirrored());
    }
}
