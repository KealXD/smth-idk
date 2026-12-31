//! Fills textured faces with a depth buffer, in perspective, as crisp pixels.
use std::sync::Arc;

use super::picture::{Picture, alpha, argb, channels};

/// A texture at full size, half, a quarter...: whichever is about as fine as the screen gets used.
#[derive(Debug)]
pub struct Texture {
    levels: Vec<Picture>,
    /// Nothing in it is see-through (holes don't count)
    solid: bool,
}

impl Texture {
    pub fn new(image: &Picture) -> Self {
        let mut levels = vec![image.premultiplied()];
        while let Some(last) = levels.last().filter(|l| l.width.max(l.height) > 2) {
            levels.push(last.halved());
        }
        let solid = levels.iter().flat_map(|l| &l.pixels).all(|&p| matches!(alpha(p), 0 | 255));
        Self { levels, solid }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Corner {
    pub x: f32,
    pub y: f32,
    /// One over the distance to the eye
    pub inverse: f32,
}

struct Quad {
    corners: [Corner; 4],
    texture: Arc<Texture>,
    level: usize,
    /// 256 is full brightness
    light: u32,
    nearest: f32,
}

#[derive(Clone, Copy)]
struct Vertex {
    x: f32,
    y: f32,
    k: f32,
    u: f32,
    v: f32,
}

/// Collects faces, then makes the picture. Kept between frames, so its memory is used again.
#[derive(Default)]
pub struct Raster {
    quads: Vec<Quad>,
    depth: Vec<f32>,
    origin: (f32, f32),
    scale: f32,
    size: (usize, usize),
}

impl Raster {
    /// Starts a picture of this part of the view, given in device-independent pixels. Returns where it goes.
    pub fn begin(&mut self, left: f32, top: f32, right: f32, bottom: f32, scale: f32) -> (f32, f32) {
        // on whole pixels, so the picture lands on the screen as it is
        let (x, y) = ((left * scale).floor(), (top * scale).floor());
        let side = |from: f32, to: f32| ((to * scale).ceil() - from).max(1.) as usize;
        self.size = (side(x, right), side(y, bottom));
        self.origin = (x, y);
        self.scale = scale;
        self.quads.clear();
        self.depth.clear();
        self.depth.resize(self.size.0 * self.size.1, 0.);
        (x / scale, y / scale)
    }

    /// Corners go round from the texture's top left. Faces turned away have to be left out by the caller.
    pub fn quad(&mut self, corners: [Corner; 4], texture: &Arc<Texture>, light: f32) {
        let corners = corners.map(|c| Corner {
            x: c.x * self.scale - self.origin.0,
            y: c.y * self.scale - self.origin.1,
            inverse: c.inverse,
        });
        let twice: f32 = (0..4)
            .map(|i| (corners[i], corners[(i + 1) % 4]))
            .map(|(a, b)| a.x * b.y - b.x * a.y)
            .sum();
        let full = &texture.levels[0];
        // texels for every pixel, lengthwise
        let fine = ((full.width * full.height) as f32 / (twice.abs() / 2.).max(0.01)).sqrt();
        let level = if fine > 1.5 { fine.log2().round() as usize } else { 0 };
        self.quads.push(Quad {
            corners,
            level: level.min(texture.levels.len() - 1),
            texture: texture.clone(),
            light: (light * 256.) as u32,
            nearest: corners.iter().fold(0., |n, c| c.inverse.max(n)),
        });
    }

    /// The picture, its colours multiplied by their alpha
    pub fn finish(&mut self) -> Picture {
        let mut out = Picture::new(self.size.0, self.size.1);
        let mut quads = std::mem::take(&mut self.quads);
        // near ones first, so little of what they hide gets coloured in; then what can be seen through, far ones first
        quads.sort_by(|a, b| b.nearest.total_cmp(&a.nearest));
        for quad in &quads {
            fill(&mut out, &mut self.depth, quad, false);
        }
        for quad in quads.iter().rev().filter(|q| !q.texture.solid) {
            fill(&mut out, &mut self.depth, quad, true);
        }
        quads.clear();
        self.quads = quads;
        out
    }
}

fn fill(out: &mut Picture, depth: &mut [f32], quad: &Quad, glass: bool) {
    let image = &quad.texture.levels[quad.level];
    let (w, h) = (image.width as f32, image.height as f32);
    let at = [(0., 0.), (w, 0.), (w, h), (0., h)];
    let [a, b, c, d] = [0, 1, 2, 3].map(|i| {
        let corner = quad.corners[i];
        Vertex {
            x: corner.x,
            y: corner.y,
            k: corner.inverse,
            u: at[i].0 * corner.inverse,
            v: at[i].1 * corner.inverse,
        }
    });
    triangle(out, depth, [a, b, c], image, quad.light, glass);
    triangle(out, depth, [a, c, d], image, quad.light, glass);
}

fn triangle(out: &mut Picture, depth: &mut [f32], corners: [Vertex; 3], image: &Picture, light: u32, glass: bool) {
    let [a, b, c] = corners;
    let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if area.abs() < 1e-4 {
        return;
    }
    let (width, height) = (out.width, out.height);
    let pixel = |edge: f32| (edge - 0.5).ceil();
    let top = pixel(a.y.min(b.y).min(c.y)).max(0.) as usize;
    let bottom = pixel(a.y.max(b.y).max(c.y)).clamp(0., height as f32) as usize;
    // how depth and texture position change along a row and from row to row
    let slope = |at: fn(&Vertex) -> f32| {
        let (fa, fb, fc) = (at(&a), at(&b), at(&c));
        (
            ((fb - fa) * (c.y - a.y) - (fc - fa) * (b.y - a.y)) / area,
            ((fc - fa) * (b.x - a.x) - (fb - fa) * (c.x - a.x)) / area,
        )
    };
    let (kx, ky) = slope(|v| v.k);
    let (ux, uy) = slope(|v| v.u);
    let (vx, vy) = slope(|v| v.v);
    let (last_u, last_v) = (image.width - 1, image.height - 1);
    for y in top..bottom {
        let cy = y as f32 + 0.5;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for (p, q) in [(a, b), (b, c), (c, a)] {
            if (p.y <= cy) == (q.y <= cy) {
                continue;
            }
            let x = p.x + (cy - p.y) / (q.y - p.y) * (q.x - p.x);
            left = left.min(x);
            right = right.max(x);
        }
        if left > right {
            continue;
        }
        let from = pixel(left).clamp(0., width as f32) as usize;
        let to = pixel(right).clamp(0., width as f32) as usize;
        if from >= to {
            continue;
        }
        let (dx, dy) = (from as f32 + 0.5 - a.x, cy - a.y);
        let mut k = a.k + dx * kx + dy * ky;
        let mut u = a.u + dx * ux + dy * uy;
        let mut v = a.v + dx * vx + dy * vy;
        let row = y * width + from..y * width + to;
        // neighbours mostly show the same texel, so it is only lit once
        let (mut known, mut texel) = (usize::MAX, 0);
        for (pixel, depth) in out.pixels[row.clone()].iter_mut().zip(&mut depth[row]) {
            if k > *depth {
                let d = 1. / k;
                let at = ((v * d) as usize).min(last_v) * image.width + ((u * d) as usize).min(last_u);
                if at != known {
                    known = at;
                    let p = image.pixels[at];
                    let [r, g, b] = channels(p).map(|c| (c * light) >> 8);
                    texel = argb(alpha(p), r, g, b);
                }
                let a = alpha(texel);
                if a == 255 {
                    if !glass {
                        *depth = k;
                        *pixel = texel;
                    }
                } else if glass && a > 0 {
                    let rest = 255 - a;
                    let over = |top: u32, below: u32| (top + (below * rest + 127) / 255).min(255);
                    let ([r, g, b], [ur, ug, ub]) = (channels(texel), channels(*pixel));
                    *pixel = argb(over(a, alpha(*pixel)), over(r, ur), over(g, ug), over(b, ub));
                }
            }
            k += kx;
            u += ux;
            v += vx;
        }
    }
}
