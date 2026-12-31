//! One player seen from the outside: account cards, the cape editor, the pages where cosmetics are picked.
use std::sync::Arc;

use super::Outfit;
use super::math::{Mat, Vec3, vec3};
use super::mesh::{self, Limb, Movement, Piece, Quad};
use super::picture::Picture;
use super::plain::{Corner, Raster, Texture};

const CAMERA: f32 = 70.;

pub(super) struct Face {
    pub corners: [Vec3; 4],
    pub texture: Arc<Texture>,
}

pub(super) struct Part {
    pub limb: Limb,
    /// Which piece of the outfit this is; None for the body itself
    pub piece: Option<usize>,
    pub glow: bool,
    pub faces: Vec<Face>,
}

/// A body with what is worn on it, ready to be drawn. The pieces keep only their joints.
pub(super) fn parts(skin: &Picture, slim: bool, outfit: &Outfit, cape: Option<&Picture>) -> (Vec<Part>, Vec<Piece>) {
    let faces = |quads: &[Quad]| -> Vec<Face> {
        let face = |q: &Quad| Face {
            corners: q.corners,
            texture: Arc::new(Texture::new(&q.texture)),
        };
        quads.iter().map(face).collect()
    };
    let body = mesh::player(skin, slim).into_iter();
    let mut parts: Vec<Part> = body
        .map(|(limb, quads)| Part {
            limb,
            piece: None,
            glow: false,
            faces: faces(&quads),
        })
        .collect();
    let mut pieces = mesh::build(outfit, cape);
    for (at, piece) in pieces.iter_mut().enumerate() {
        let quads = std::mem::take(&mut piece.quads);
        if !quads.is_empty() {
            parts.push(Part {
                limb: piece.limb,
                piece: Some(at),
                glow: piece.glow,
                faces: faces(&quads),
            });
        }
    }
    (parts, pieces)
}

/// How it is looked at
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Degrees
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// The height of the model that sits in the middle; None picks one that fits.
    pub centre: Option<f32>,
    /// None is a still picture, with its arm blades out.
    pub seconds: Option<f32>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            yaw: -25.,
            pitch: 5.,
            zoom: 1.,
            centre: None,
            seconds: None,
        }
    }
}

#[derive(Default)]
pub struct Preview {
    slim: bool,
    parts: Vec<Part>,
    pieces: Vec<Piece>,
    /// A hat needs room above the head, wings beside the body.
    tall: bool,
    wide: bool,
    raster: Raster,
}

impl Preview {
    pub fn dress(&mut self, skin: &Picture, slim: bool, outfit: &Outfit, cape: Option<&Picture>) {
        (self.parts, self.pieces) = parts(skin, slim, outfit, cape);
        self.slim = slim;
        self.tall = !outfit.head.is_empty();
        self.wide = !outfit.back.is_empty();
    }

    /// The picture and where it goes, for a view of this size
    pub fn draw(&mut self, size: (f32, f32), density: f32, view: &View) -> Option<(Picture, (f32, f32))> {
        let t = view.seconds.unwrap_or_default();
        let breathe = view.seconds.map_or(0., |t| (t * 1.6).sin());
        let camera = Mat::IDENTITY
            .rotate_x(view.pitch)
            .rotate_y(view.yaw)
            .translate(vec3(0., -16., 0.));
        let scale = view.zoom
            * (size.1 / if self.tall { 44. } else { 40. }).min(size.0 / if self.wide { 30. } else { 24. });
        let lower = match view.centre {
            Some(centre) => centre - 16.,
            None if self.tall => 3.5,
            None => 1.5,
        };
        let origin = (size.0 / 2., size.1 / 2. + scale * lower);
        // arm blades flick out now and then
        let deploy = view.seconds.map_or(1., |t| {
            let cycle = t % 6.;
            ((cycle - 3.) / 0.18).min((5.4 - cycle) / 0.4).clamp(0., 1.)
        });
        let poses = mesh::poses(&self.pieces, Movement {
            seconds: t,
            deploy,
            ..Movement::default()
        });
        let shoulder = if self.slim { 5.5 } else { 6. };
        let limb_pose = |limb: Limb| {
            let side = match limb {
                Limb::ArmR => -1.,
                Limb::ArmL => 1.,
                _ => return Mat::IDENTITY,
            };
            Mat::IDENTITY.around(vec3(side * shoulder, 22., 0.), |m| {
                m.rotate_z(side * 5.).rotate_x(-side * 3. * breathe)
            })
        };
        let mut faces = Vec::new();
        let mut bounds = Bounds::default();
        for part in &self.parts {
            let mut m = camera * limb_pose(part.limb);
            if let Some(piece) = part.piece {
                m = m * poses[piece];
            }
            for face in &part.faces {
                let c = face.corners.map(|corner| m.map(corner));
                let normal = (c[3] - c[0]).cross(c[1] - c[0]);
                if normal.dot(vec3(0., 0., CAMERA) - (c[0] + c[2]) * 0.5) <= 0. {
                    continue; // turned away
                }
                let corners = c.map(|c| {
                    let k = scale * CAMERA / (CAMERA - c.z);
                    let corner = Corner {
                        x: origin.0 + c.x * k,
                        y: origin.1 - c.y * k,
                        inverse: 1. / (CAMERA - c.z),
                    };
                    bounds.add(corner.x, corner.y);
                    corner
                });
                faces.push((corners, &face.texture));
            }
        }
        let area = bounds.within(0., 0., size.0, size.1)?;
        let at = self.raster.begin(area.0, area.1, area.2, area.3, density);
        for (corners, texture) in faces {
            self.raster.quad(corners, texture, 1.);
        }
        Some((self.raster.finish(), at))
    }
}

/// The smallest box around some points
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            left: f32::MAX,
            top: f32::MAX,
            right: f32::MIN,
            bottom: f32::MIN,
        }
    }
}

impl Bounds {
    pub fn add(&mut self, x: f32, y: f32) {
        self.left = self.left.min(x);
        self.top = self.top.min(y);
        self.right = self.right.max(x);
        self.bottom = self.bottom.max(y);
    }

    /// What of it is inside an area; None if nothing
    pub fn within(&self, left: f32, top: f32, right: f32, bottom: f32) -> Option<(f32, f32, f32, f32)> {
        let area = (
            self.left.max(left),
            self.top.max(top),
            self.right.min(right),
            self.bottom.min(bottom),
        );
        (area.0 < area.2 && area.1 < area.3).then_some(area)
    }

    pub fn contains(&self, x: f32, y: f32, margin: f32) -> bool {
        (self.left - margin..=self.right + margin).contains(&x) && (self.top - margin..=self.bottom + margin).contains(&y)
    }
}
