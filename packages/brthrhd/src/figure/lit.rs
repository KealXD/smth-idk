//! One character with its cosmetics, lit: a warm key light, a red light from behind and a glow around neon parts.
use std::sync::Arc;

use rayon::prelude::*;

use super::math::{Mat, Vec3, vec3};
use super::mesh::{self, Limb, Movement, Piece};
use super::picture::{Picture, alpha, argb, channels};
use super::{Outfit, picture};
use crate::cosmetics::Slot;

/// How far the camera is from its target, in model units: a long lens, so nothing bulges up close
const CAMERA: f32 = 110.;
/// Each way. Pixel edges are what this character is made of, so also on sharp screens.
const SAMPLES: usize = 2;
/// Whole rows of the glow, which is a quarter of the size, and few enough to stay in a core's cache
const BAND: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Degrees; 0 faces the viewer, 180 shows the back.
    pub yaw: f32,
    /// Degrees; positive looks down.
    pub pitch: f32,
    /// Pixels per model unit at the target
    pub scale: f32,
    /// The model point that lands on `centre`
    pub target: Vec3,
    /// On the canvas, in device-independent pixels
    pub centre: (f32, f32),
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.,
            pitch: 0.,
            scale: 10.,
            target: vec3(0., 16., 0.),
            centre: (0., 0.),
        }
    }
}

impl Camera {
    fn view(&self) -> Mat {
        Mat::IDENTITY
            .rotate_x(self.pitch)
            .rotate_y(self.yaw)
            .translate(-self.target)
    }

    /// Where a model point lands
    pub fn project(&self, point: Vec3) -> (f32, f32) {
        let v = self.view().map(point);
        let k = self.scale * CAMERA / (CAMERA - v.z);
        (self.centre.0 + v.x * k, self.centre.1 - v.y * k)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Seconds, for everything that moves by itself
    pub time: f32,
    /// -1..1
    pub breathe: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    /// 0 folded .. 1 arm blades out
    pub deploy: f32,
    /// 0 standing .. 1 sprinting on the spot
    pub run: f32,
    /// Where in the stride, in radians
    pub phase: f32,
    /// A bright line sweeping over the character: 0 at the top of the head, 1 at the feet
    pub scan: Option<f32>,
    /// Lights up what is worn in one place, 0..1.
    pub highlight: Option<(Slot, f32)>,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            time: 0.,
            breathe: 0.,
            head_yaw: 0.,
            head_pitch: 0.,
            deploy: 0.,
            run: 0.,
            phase: 0.,
            scan: None,
            highlight: None,
        }
    }
}

struct Face {
    corners: [Vec3; 4],
    /// Full size first; halved copies keep fine detail from sparkling when drawn small.
    sizes: Vec<Picture>,
    worn: Option<Slot>,
    glow: bool,
}

impl Face {
    fn new(quad: &mesh::Quad, worn: Option<Slot>, glow: bool) -> Self {
        let mut sizes = vec![quad.texture.as_ref().clone()];
        if worn.is_some() {
            while let Some(last) = sizes.last().filter(|l| l.width >= 8 && l.height >= 8 && sizes.len() < 5) {
                sizes.push(last.halved_straight());
            }
        }
        Self {
            corners: quad.corners,
            sizes,
            worn,
            glow,
        }
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    x: f32,
    y: f32,
    k: f32,
    u: f32,
    v: f32,
}

struct Triangle<'a> {
    v: [Vertex; 3],
    texture: &'a Picture,
    /// 256 is full brightness
    light: [u32; 3],
    glow: bool,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    nearest: f32,
}

/// A slice of rows one thread fills, and how far the character reaches sideways in it
struct Band {
    top: usize,
    bottom: usize,
    /// Columns, finer than the picture's by `SAMPLES`
    left: usize,
    right: usize,
}

/// Where the picture goes on the canvas, in device-independent pixels
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
}

#[derive(Default)]
pub struct LitFigure {
    skin: Option<(Arc<Picture>, bool)>,
    outfit: Outfit,
    limbs: Vec<(Limb, Vec<Face>)>,
    pieces: Vec<Piece>,
    /// Which piece each group of faces belongs to
    worn: Vec<(usize, Vec<Face>)>,
}

impl LitFigure {
    pub fn set_skin(&mut self, skin: &Arc<Picture>, slim: bool) {
        if self.skin.as_ref().is_some_and(|(old, was)| old == skin && *was == slim) {
            return;
        }
        self.skin = Some((skin.clone(), slim));
        self.limbs = mesh::player(skin, slim)
            .iter()
            .map(|(limb, quads)| (*limb, quads.iter().map(|q| Face::new(q, None, false)).collect()))
            .collect();
    }

    pub fn set_outfit(&mut self, outfit: &Outfit) {
        if *outfit == self.outfit {
            return;
        }
        self.outfit = outfit.clone();
        self.pieces = mesh::build(outfit, None);
        self.worn.clear();
        for (at, piece) in self.pieces.iter_mut().enumerate() {
            // only the joints are needed from here on
            let quads = std::mem::take(&mut piece.quads);
            if !quads.is_empty() {
                let face = |q| Face::new(q, Some(piece.slot), piece.glow);
                self.worn.push((at, quads.iter().map(face).collect()));
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.limbs.is_empty()
    }

    fn triangles<'a>(&'a self, camera: &Camera, pose: &Pose, scale: f32) -> Vec<Triangle<'a>> {
        let mut view = camera.view();
        if pose.run > 0. {
            // leaning into it, with a bounce for each step
            view = view
                .translate(vec3(0., pose.run * 0.9 * pose.phase.cos().abs(), 0.))
                .rotate_x(9. * pose.run);
        }
        let to_pixels = scale * SAMPLES as f32;
        let centre = (camera.centre.0 * to_pixels, camera.centre.1 * to_pixels);
        let mut out = Vec::new();
        let mut add = |face: &'a Face, m: &Mat| {
            let c = face.corners.map(|corner| m.map(corner));
            let normal = (c[3] - c[0]).cross(c[1] - c[0]);
            let middle = (c[0] + c[2]) * 0.5;
            if normal.dot(vec3(0., 0., CAMERA) - middle) <= 0. {
                return; // turned away
            }
            let at = c.map(|c| {
                let k = CAMERA / (CAMERA - c.z);
                let by = camera.scale * to_pixels * k;
                (centre.0 + c.x * by, centre.1 - c.y * by, k)
            });
            // the copy whose pixels come closest to the screen's
            let twice: f32 = (0..4)
                .map(|i| (at[i], at[(i + 1) % 4]))
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                .sum();
            let full = &face.sizes[0];
            let ratio = (full.width * full.height) as f32 / (twice.abs() / 2.).max(1.);
            let level = (0.5 * ratio.max(1.).log2() + 0.25) as usize;
            let texture = &face.sizes[level.min(face.sizes.len() - 1)];
            let (w, h) = (texture.width as f32, texture.height as f32);
            let on = [(0., 0.), (w, 0.), (w, h), (0., h)];
            let [v0, v1, v2, v3] = [0, 1, 2, 3].map(|i| Vertex {
                x: at[i].0,
                y: at[i].1,
                k: at[i].2,
                u: on[i].0,
                v: on[i].1,
            });
            let light = light(normal.normalized(), face, pose);
            for v in [[v0, v1, v2], [v0, v2, v3]] {
                out.push(Triangle {
                    v,
                    texture,
                    light,
                    glow: face.glow,
                    left: 0.,
                    right: 0.,
                    top: 0.,
                    bottom: 0.,
                    nearest: 0.,
                });
            }
        };
        for (limb, faces) in &self.limbs {
            let m = view * limb_pose(*limb, pose);
            faces.iter().for_each(|face| add(face, &m));
        }
        let stride = pose.run * pose.phase.sin();
        let poses = mesh::poses(&self.pieces, Movement {
            seconds: pose.time,
            walk: pose.run,
            cape_tilt: 9. * pose.run,
            deploy: pose.deploy,
            stride,
        });
        for (piece, faces) in &self.worn {
            let limb = self.pieces[*piece].limb;
            let m = view * limb_pose(limb, pose) * poses[*piece];
            faces.iter().for_each(|face| add(face, &m));
        }
        out
    }

    /// The character, cut out of a canvas of this size (in device-independent pixels), its colours multiplied by their
    /// alpha. None when none of it is on the canvas.
    pub fn render(&self, size: (f32, f32), scale: f32, camera: &Camera, pose: &Pose) -> Option<(Picture, Place)> {
        const SS: f32 = SAMPLES as f32;
        let mut triangles = self.triangles(camera, pose, scale);

        // only as much picture as the character covers, with room for its glow
        let any_glow = triangles.iter().any(|t| t.glow);
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for v in triangles.iter().flat_map(|t| &t.v) {
            left = left.min(v.x);
            right = right.max(v.x);
            top = top.min(v.y);
            bottom = bottom.max(v.y);
        }
        let spill = if any_glow { camera.scale * scale * 2.4 + 8. } else { 3. };
        let whole = |side: f32| (side * scale).round().max(1.);
        let (full_w, full_h) = (whole(size.0), whole(size.1));
        let from = (
            (left / SS - spill).clamp(0., full_w) as usize,
            (top / SS - spill).clamp(0., full_h) as usize,
        );
        let to = (
            (right / SS + spill).clamp(0., full_w) as usize,
            (bottom / SS + spill).clamp(0., full_h) as usize,
        );
        let (w, h) = (to.0.saturating_sub(from.0), to.1.saturating_sub(from.1));
        if triangles.is_empty() || w < 8 || h < 8 {
            return None;
        }
        for t in &mut triangles {
            for v in &mut t.v {
                v.x -= from.0 as f32 * SS;
                v.y -= from.1 as f32 * SS;
            }
            let v = &t.v;
            t.left = v[0].x.min(v[1].x).min(v[2].x);
            t.right = v[0].x.max(v[1].x).max(v[2].x);
            t.top = v[0].y.min(v[1].y).min(v[2].y);
            t.bottom = v[0].y.max(v[1].y).max(v[2].y);
            t.nearest = v[0].k.max(v[1].k).max(v[2].k);
        }
        // what is in front goes first, so little of what it hides gets coloured in
        triangles.sort_by(|a, b| b.nearest.total_cmp(&a.nearest));

        let below = |y: f32| camera.project(vec3(0., y, 0.)).1 * scale - from.1 as f32;
        let (head_top, feet) = (below(34.), below(0.));
        let shading = Shading {
            head_top,
            feet,
            scan: pose.scan.map(|scan| head_top + (feet - head_top) * scan),
            edge: ((1.4 * scale * SS).round() as usize).max(1),
            scale,
        };
        let wide = w * SAMPLES;
        let bands: Vec<Band> = (0..h)
            .step_by(BAND)
            .map(|top| {
                let bottom = (top + BAND).min(h);
                let rows = (top * SAMPLES) as f32..=(bottom * SAMPLES) as f32;
                let inside = triangles.iter().filter(|t| t.bottom >= *rows.start() && t.top <= *rows.end());
                let (l, r) = inside.fold((wide as f32, 0f32), |(l, r), t| (l.min(t.left), r.max(t.right)));
                let left = (l as usize).saturating_sub(1).min(wide) / SAMPLES * SAMPLES;
                let right = ((r.max(0.) as usize + 1 + SAMPLES) / SAMPLES * SAMPLES).min(wide).max(left);
                Band { top, bottom, left, right }
            })
            .collect();

        let mut out = Picture::new(w, h);
        let (gw, gh) = (w / 4 + 1, h / 4 + 1);
        let mut near = vec![0f32; if any_glow { gw * gh * 3 } else { 0 }];
        let mut lit = vec![false; if any_glow { w * h } else { 0 }];
        if any_glow {
            out.pixels
                .par_chunks_mut(w * BAND)
                .zip(lit.par_chunks_mut(w * BAND))
                .zip(near.par_chunks_mut(gw * 3 * BAND / 4))
                .zip(&bands)
                .for_each(|(((rows, lit), near), band)| {
                    let colours = raster(&triangles, band);
                    shading.resolve(&colours, band, w, rows);
                    gather_glow(&colours, band, w, gw, lit, near);
                });
            let glow = spread(near, gw, gh, camera.scale * scale / 4.);
            out.pixels
                .par_chunks_mut(w)
                .zip(lit.par_chunks(w))
                .enumerate()
                .for_each(|(y, (line, lit))| add_glow(line, lit, y, &glow, gw, gh));
        } else {
            out.pixels
                .par_chunks_mut(w * BAND)
                .zip(&bands)
                .for_each(|(rows, band)| shading.resolve(&raster(&triangles, band), band, w, rows));
        }
        let at = Place {
            x: from.0 as f32 / scale,
            y: from.1 as f32 / scale,
        };
        Some((out, at))
    }
}

fn light(normal: Vec3, face: &Face, pose: &Pose) -> [u32; 3] {
    let from = |x: f32, y: f32, z: f32| normal.dot(vec3(x, y, z).normalized()).max(0.);
    let key = from(-0.55, 0.75, 0.75);
    let mut light = if face.glow {
        [0.88 + 0.14 * key; 3]
    } else {
        let fill = 0.18 * from(0.6, 0.1, 0.8);
        let rim = 0.80 * from(0.95, 0.25, -0.45);
        let base = 0.42 + 0.72 * key;
        [
            base + fill * 0.6 + rim,
            base * 0.97 + fill * 0.8 + rim * 0.22,
            base * 0.94 + fill + rim * 0.18,
        ]
    };
    if let Some((slot, by)) = pose.highlight
        && face.worn == Some(slot)
    {
        for (part, more) in light.iter_mut().zip([0.25, 0.45, 0.50]) {
            *part *= 1. + more * by;
        }
    }
    light.map(|part| (part * 256.) as u32)
}

fn limb_pose(limb: Limb, pose: &Pose) -> Mat {
    let stride = pose.run * pose.phase.sin();
    match limb {
        Limb::ArmR | Limb::ArmL => {
            let side = if limb == Limb::ArmR { -1. } else { 1. };
            let pivot = vec3(side * 5.5, 22., 0.);
            // a hair off the body, so the two never share a surface
            Mat::IDENTITY
                .translate(pivot + vec3(side * 0.06, 0., 0.))
                .rotate_z(side * (5. + 0.8 * pose.breathe))
                .rotate_x(-side * 2.5 * pose.breathe - side * stride * 52.)
                .translate(-pivot)
        }
        Limb::LegR | Limb::LegL => {
            let side = if limb == Limb::LegR { -1. } else { 1. };
            Mat::IDENTITY.around(vec3(side * 2., 12., 0.), |m| m.rotate_x(side * stride * 46.))
        }
        Limb::Head => Mat::IDENTITY.around(vec3(0., 24., 0.), |m| {
            m.rotate_y(pose.head_yaw).rotate_x(pose.head_pitch)
        }),
        Limb::Body => Mat::IDENTITY,
    }
}

/// Fills a band. Colours have alpha 0 for nothing there, 254 for glowing, 255 for lit.
fn raster(triangles: &[Triangle<'_>], band: &Band) -> Vec<u32> {
    // a hair of overlap closes the seam between a quad's two halves
    const SLACK: f32 = -1e-4;
    let pitch = band.right - band.left;
    let (first_row, last_row) = (band.top * SAMPLES, band.bottom * SAMPLES);
    let mut colours = vec![0u32; pitch * (last_row - first_row)];
    let mut depths = vec![0f32; colours.len()];
    for t in triangles {
        if t.bottom < first_row as f32 || t.top > last_row as f32 {
            continue;
        }
        let [a, b, c] = t.v;
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-5 {
            continue;
        }
        let y0 = (t.top.floor().max(0.) as usize).max(first_row);
        let y1 = (t.bottom.ceil().max(0.) as usize + 1).min(last_row);
        let x0 = (t.left.floor().max(0.) as usize).max(band.left);
        let x1 = (t.right.ceil().max(0.) as usize + 1).min(band.right);
        if y0 >= y1 || x0 >= x1 {
            continue;
        }
        let inv = 1. / area;
        // how the weights of the corners change from one pixel to the next
        let (dwb, dwc) = ((c.y - a.y) * inv, -(b.y - a.y) * inv);
        let step = [-dwb - dwc, dwb, dwc];
        let mix = |w: [f32; 3], at: [f32; 3]| w[0] * at[0] + w[1] * at[1] + w[2] * at[2];
        let ks = [a.k, b.k, c.k];
        let us = [a.k * a.u, b.k * b.u, c.k * c.u];
        let vs = [a.k * a.v, b.k * b.v, c.k * c.v];
        let (dk, du, dv) = (mix(step, ks), mix(step, us), mix(step, vs));
        let texture = t.texture;
        let (last_u, last_v) = (texture.width - 1, texture.height - 1);
        let mark = if t.glow { 254 } else { 255 };
        let px = x0 as f32 + 0.5 - a.x;
        for y in y0..y1 {
            let py = y as f32 + 0.5 - a.y;
            let wb = (px * (c.y - a.y) - py * (c.x - a.x)) * inv;
            let wc = ((b.x - a.x) * py - (b.y - a.y) * px) * inv;
            let weights = [1. - wb - wc, wb, wc];
            // the stretch of this row that is inside all three edges
            let (mut from, mut to) = (0f32, (x1 - x0 - 1) as f32);
            for (weight, step) in weights.into_iter().zip(step) {
                if step > 1e-12 {
                    from = from.max((SLACK - weight) / step);
                } else if step < -1e-12 {
                    to = to.min((SLACK - weight) / step);
                } else if weight < SLACK {
                    to = -1.;
                }
            }
            if to < from {
                continue;
            }
            let (first, last) = (from.ceil() as usize, to.floor() as usize);
            if last < first {
                continue;
            }
            let s = first as f32;
            let at = [0, 1, 2].map(|i| weights[i] + s * step[i]);
            let (mut k, mut u, mut v) = (mix(at, ks), mix(at, us), mix(at, vs));
            let row = (y - first_row) * pitch + x0 - band.left;
            let row = row + first..row + last + 1;
            // neighbours mostly show the same texel, so its colour is only worked out once
            let (mut known, mut shade) = (usize::MAX, 0u32);
            for (colour, depth) in colours[row.clone()].iter_mut().zip(&mut depths[row]) {
                if k > *depth {
                    let w = 1. / k;
                    let texel = ((v * w) as usize).min(last_v) * texture.width + ((u * w) as usize).min(last_u);
                    if texel != known {
                        known = texel;
                        let p = texture.pixels[texel];
                        shade = if alpha(p) < 90 {
                            0
                        } else {
                            let [r, g, b] = channels(p);
                            let on = |c: u32, light: u32| ((c * light) >> 8).min(255);
                            argb(mark, on(r, t.light[0]), on(g, t.light[1]), on(b, t.light[2]))
                        };
                    }
                    if shade != 0 {
                        *depth = k;
                        *colour = shade;
                    }
                }
                k += dk;
                u += du;
                v += dv;
            }
        }
    }
    colours
}

struct Shading {
    /// Rows of the picture
    head_top: f32,
    feet: f32,
    scan: Option<f32>,
    /// How wide the light on the outline is, in samples
    edge: usize,
    scale: f32,
}

impl Shading {
    /// From samples to pixels, with the light that depends on where on the character a pixel is
    fn resolve(&self, colours: &[u32], band: &Band, width: usize, out: &mut [u32]) {
        const N: u32 = (SAMPLES * SAMPLES) as u32;
        let columns = band.right - band.left;
        let edge = self.edge;
        for y in band.top..band.bottom {
            let line = &mut out[(y - band.top) * width + band.left / SAMPLES..][..columns / SAMPLES];
            // darker towards the feet, as if lit from above
            let down = ((y as f32 - self.head_top) / (self.feet - self.head_top).max(1.)).clamp(0., 1.);
            let fade = (256. * (1. - 0.26 * down)) as u32;
            let away = self.scan.map_or(f32::MAX, |scan| (y as f32 - scan).abs() / self.scale);
            let scan = if away < 26. {
                (150. * (1. - away / 26.).powi(3)) as u32 + if away < 1.2 { 90 } else { 0 }
            } else {
                0
            };
            let row = |s: usize| &colours[((y - band.top) * SAMPLES + s) * columns..][..columns];
            let rows = [row(0), row(1)];
            let (mut known, mut shade) = (0, 0);
            for (x, pixel) in line.iter_mut().enumerate() {
                // nothing, or well inside one texel: most of the picture
                let at = x * SAMPLES;
                let one = rows[0][at];
                if one == rows[0][at + 1] && one == rows[1][at] && one == rows[1][at + 1] {
                    if one == 0 {
                        continue;
                    }
                    let inside = alpha(one) == 254
                        || at >= edge
                            && at + 1 + edge < columns
                            && rows.iter().all(|row| {
                                [at - edge, at + 1 - edge, at + edge, at + 1 + edge].iter().all(|&at| row[at] != 0)
                            });
                    if inside {
                        if one != known {
                            known = one;
                            let f = if alpha(one) == 255 { fade } else { 256 };
                            let [r, g, b] = channels(one).map(|c| (c * f) >> 8);
                            shade = argb(255, (r + scan / 3).min(255), (g + scan).min(255), (b + scan).min(255));
                        }
                        *pixel = shade;
                        continue;
                    }
                }
                let (mut sum, mut covered) = ([0u32; 3], 0);
                for row in rows {
                    for px in at..at + SAMPLES {
                        let c = row[px];
                        if c == 0 {
                            continue;
                        }
                        let mut rgb = channels(c);
                        if alpha(c) == 255 {
                            rgb = rgb.map(|c| (c * fade) >> 8);
                            // light catching the outline: red on the right, a cool edge on the left
                            let catch = if row.get(px + edge).is_none_or(|c| *c == 0) {
                                [120, 26, 22]
                            } else if px < edge || row[px - edge] == 0 {
                                [34, 44, 52]
                            } else {
                                [0; 3]
                            };
                            rgb = [0, 1, 2].map(|i| (rgb[i] + catch[i]).min(255));
                        }
                        for (sum, part) in sum.iter_mut().zip([rgb[0] + scan / 3, rgb[1] + scan, rgb[2] + scan]) {
                            *sum += part;
                        }
                        covered += 255;
                    }
                }
                let a = covered / N;
                let [r, g, b] = sum.map(|part| (part / N).min(a));
                *pixel = argb(a, r, g, b);
            }
        }
    }
}

/// What glows, at a quarter of the size
fn gather_glow(colours: &[u32], band: &Band, width: usize, gw: usize, lit: &mut [bool], near: &mut [f32]) {
    const SHARE: f32 = 1. / 16.;
    let columns = band.right - band.left;
    for (row, line) in colours.chunks_exact(columns.max(1)).enumerate().step_by(SAMPLES) {
        let y = row / SAMPLES;
        for (x, &c) in line.iter().enumerate().step_by(SAMPLES) {
            if alpha(c) != 254 {
                continue;
            }
            let x = (band.left + x) / SAMPLES;
            lit[y * width + x] = true;
            let cell = &mut near[(y / 4 * gw + x / 4) * 3..][..3];
            for (cell, part) in cell.iter_mut().zip(channels(c)) {
                *cell += part as f32 * SHARE;
            }
        }
    }
}

/// Two box blurs in a row
fn blur(a: &mut [f32], w: usize, h: usize, radius: usize) {
    let mut line = vec![0f32; w.max(h)];
    let mut pass = |count: usize, length: usize, stride: usize, step: usize| {
        let scale = 1. / (2 * radius + 1) as f32;
        for i in 0..count {
            for channel in 0..3 {
                let base = i * step + channel;
                for (j, value) in line[..length].iter_mut().enumerate() {
                    *value = a[base + j * stride];
                }
                let mut sum: f32 = line[..length.min(radius + 1)].iter().sum();
                for j in 0..length {
                    a[base + j * stride] = sum * scale;
                    if let Some(next) = line[..length].get(j + radius + 1) {
                        sum += next;
                    }
                    if j >= radius {
                        sum -= line[j - radius];
                    }
                }
            }
        }
    };
    for _ in 0..2 {
        pass(h, w, 3, w * 3);
        pass(w, h, w * 3, 3);
    }
}

/// The glow around neon parts: a tight one and a wide one. `unit` is its pixels per model unit.
fn spread(near: Vec<f32>, w: usize, h: usize, unit: f32) -> Vec<f32> {
    let mut wide = near.clone();
    let mut near = near;
    rayon::join(
        || blur(&mut near, w, h, ((unit * 0.25).round() as usize).max(1)),
        || blur(&mut wide, w, h, ((unit * 1.1).round() as usize).max(2)),
    );
    for (near, wide) in near.iter_mut().zip(wide) {
        *near = *near * 0.55 + wide * 0.85;
    }
    near
}

fn add_glow(line: &mut [u32], lit: &[bool], y: usize, glow: &[f32], gw: usize, gh: usize) {
    let on = |at: usize, cells: usize| {
        let at = ((at as f32 - 1.5) / 4.).clamp(0., (cells - 2) as f32);
        (at as usize, at.fract())
    };
    let (iy, ty) = on(y, gh);
    let (upper, lower) = (&glow[iy * gw * 3..], &glow[(iy + 1) * gw * 3..]);
    for (x, pixel) in line.iter_mut().enumerate() {
        let (ix, tx) = on(x, gw);
        let (u, l) = (&upper[ix * 3..ix * 3 + 6], &lower[ix * 3..ix * 3 + 6]);
        if u.iter().chain(l).all(|&c| c < 2.) {
            continue; // too far from anything that glows
        }
        let mut rgb = [0, 1, 2].map(|c| {
            let above = u[c] * (1. - tx) + u[c + 3] * tx;
            let below = l[c] * (1. - tx) + l[c + 3] * tx;
            (above * (1. - ty) + below * ty) as u32
        });
        let most = rgb[0].max(rgb[1]).max(rgb[2]);
        if most < 2 {
            continue;
        }
        // the lit part keeps its own colour; the glow falls on what's around it
        if lit[x] {
            rgb = rgb.map(|c| c / 5);
        }
        let a = picture::alpha(*pixel).max(most.min(255));
        let own = channels(*pixel);
        let [r, g, b] = [0, 1, 2].map(|i| (own[i] + rgb[i]).min(a));
        *pixel = argb(a, r, g, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cosmetics::items;

    #[test]
    fn a_character_is_drawn_where_the_camera_points() {
        let mut figure = LitFigure::default();
        let camera = Camera {
            scale: 6.,
            centre: (150., 150.),
            yaw: 25.,
            ..Camera::default()
        };
        assert!(figure.render((300., 300.), 1., &camera, &Pose::default()).is_none());
        figure.set_skin(&Arc::new(mesh::tests::skin()), false);
        let (picture, at) = figure.render((300., 300.), 1., &camera, &Pose::default()).expect("on the canvas");
        let chest = (150. - at.x) as usize + (150. - at.y) as usize * picture.width;
        assert_eq!(alpha(picture.pixels[chest]), 255);
        assert_eq!(picture.pixels[0], 0, "nothing in the corner");
        // twice as fine on a sharp screen
        let (sharp, _) = figure.render((300., 300.), 2., &camera, &Pose::default()).expect("on the canvas");
        assert!(sharp.width > picture.width * 3 / 2);
    }

    #[test]
    fn every_outfit_can_be_drawn_from_any_side() {
        let mut figure = LitFigure::default();
        figure.set_skin(&Arc::new(mesh::tests::skin()), true);
        let ids = |slot| items(slot).map(|i| i.id.clone()).collect::<Vec<_>>();
        let (heads, backs, arms, legs) = (ids(Slot::Head), ids(Slot::Back), ids(Slot::Arms), ids(Slot::Legs));
        for i in 0..heads.len().max(backs.len()) {
            let pick = |from: &[String]| from[i % from.len()].clone();
            figure.set_outfit(&Outfit {
                cape: String::new(),
                head: pick(&heads),
                back: pick(&backs),
                arms: pick(&arms),
                legs: pick(&legs),
            });
            let camera = Camera {
                yaw: i as f32 * 47.,
                pitch: 10.,
                scale: 3.,
                centre: (60., 70.),
                ..Camera::default()
            };
            let pose = Pose {
                time: i as f32,
                run: 0.5,
                phase: 1.,
                scan: Some(0.4),
                highlight: Some((Slot::Back, 1.)),
                ..Pose::default()
            };
            let (picture, _) = figure.render((120., 140.), 1., &camera, &pose).expect("on the canvas");
            for &p in &picture.pixels {
                assert!(channels(p).into_iter().all(|c| c <= alpha(p)), "colours are multiplied by alpha");
            }
        }
    }
}
