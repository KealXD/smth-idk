//! Drawing capes of your own: two faces of 10x16 pixels, or a picture of up to 4K, made into the texture the game wears.
use image::imageops::{self, FilterType};
use image::{Rgba, RgbaImage};

/// A face of a cape, in the game's own pixels
pub const FACE: (u32, u32) = (10, 16);
/// How wide a texture can be
pub const WIDTHS: [u32; 7] = [64, 128, 256, 512, 1024, 2048, 4096];
/// Under anything in a picture that can be seen through: capes can't in game.
const UNDER: Rgba<u8> = Rgba([0x1d, 0x1d, 0x21, 255]);

/// The pixels of a cape texture that the game's elytra is made of, a row each; bit 0 is x = 22. The mod's `CapeElytra` has
/// the same.
const ELYTRA: [u32; 22] = [
    0x03fe00, 0x000c00, 0x0ff000, 0x1ff000, 0x3fe000, 0x3fe000, 0x3fe000, 0x7fe000, 0x7fe000, 0x7fe000, 0x7fe000,
    0xffc001, 0xffc001, 0xffc001, 0xffc001, 0xffc001, 0xff8001, 0xff8001, 0xff8001, 0xff0001, 0xff0001, 0xfe0001,
];

#[derive(Debug, Clone, Copy)]
struct Area {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

const fn area(x: u32, y: u32, w: u32, h: u32) -> Area {
    Area { x, y, w, h }
}

fn cut(image: &RgbaImage, a: Area) -> RgbaImage {
    imageops::crop_imm(image, a.x, a.y, a.w, a.h).to_image()
}

/// The inside that goes with an outside: the same picture from behind, a little darker
#[must_use]
pub fn inside_of(outside: &RgbaImage) -> RgbaImage {
    let mut inside = imageops::flip_horizontal(outside);
    for p in inside.pixels_mut() {
        for c in &mut p.0[..3] {
            *c = (u32::from(*c) * 100 / 130) as u8;
        }
    }
    inside
}

/// The texture made of both faces, `scale` times 64x32. The thin edges and the elytra are filled in from the outside.
#[must_use]
pub fn compose(outside: &RgbaImage, inside: &RgbaImage, scale: u32) -> RgbaImage {
    let k = scale.max(1);
    let mut out = RgbaImage::new(64 * k, 32 * k);
    let smooth = k > 1 && outside.width() != FACE.0;
    let filter = if smooth { FilterType::Triangle } else { FilterType::Nearest };
    let (w, h) = outside.dimensions();
    // one pixel of the cape along each side
    let (across, down) = ((w / FACE.0).max(1), (h / FACE.1).max(1));
    let (all, top, bottom) = (area(0, 0, w, h), area(0, 0, w, down), area(0, h - down, w, down));
    let (left, right) = (area(0, 0, across, h), area(w - across, 0, across, h));

    let mut put = |to: Area, face: &RgbaImage, from: Area, wing: bool| {
        let to = area(to.x * k, to.y * k, to.w * k, to.h * k);
        let part = imageops::resize(&cut(face, from), to.w, to.h, filter);
        for (x, y, p) in part.enumerate_pixels() {
            let (x, y) = (to.x + x, to.y + y);
            // most of the elytra's texture is see-through: only what the game's own has is painted
            let shown = !wing || ELYTRA[(y / k) as usize] >> (x / k - 22) & 1 == 1;
            if shown {
                out.put_pixel(x, y, *p);
            }
        }
    };
    let whole_inside = area(0, 0, inside.width(), inside.height());
    // the cape's box is 10x16x1 at 0,0
    put(area(1, 1, 10, 16), outside, all, false);
    put(area(12, 1, 10, 16), inside, whole_inside, false);
    put(area(1, 0, 10, 1), outside, top, false);
    put(area(11, 0, 10, 1), outside, bottom, false);
    put(area(0, 1, 1, 16), outside, left, false);
    put(area(11, 1, 1, 16), outside, right, false);
    // a wing's is 10x20x2 at 22,0; the side facing outwards is the one at 36,2
    put(area(36, 2, 10, 20), outside, all, true);
    put(area(22, 2, 2, 20), outside, right, true);
    put(area(34, 2, 2, 20), outside, left, true);
    put(area(24, 0, 10, 2), outside, top, true);
    put(area(34, 0, 10, 2), outside, top, true);
    for edge in [area(22, 0, 24, 2), area(22, 2, 2, 20), area(34, 2, 2, 20)] {
        for y in edge.y * k..(edge.y + edge.h) * k {
            for x in edge.x * k..(edge.x + edge.w) * k {
                for c in &mut out.get_pixel_mut(x, y).0[..3] {
                    *c = (u32::from(*c) * 191 / 255) as u8;
                }
            }
        }
    }
    out
}

/// What was brought in to be a cape, or drawn before at a higher quality
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    picture: RgbaImage,
    /// It is a cape's texture already, not just any picture
    texture: bool,
}

/// What an import looks like as a cape
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub outside: RgbaImage,
    /// None leaves the inside as it is.
    pub inside: Option<RgbaImage>,
    /// None when the faces are all there is to it
    pub texture: Option<RgbaImage>,
}

impl Import {
    #[must_use]
    pub fn new(picture: RgbaImage) -> Self {
        let texture = picture.width() == picture.height() * 2 && picture.width() >= 64;
        Self { picture, texture }
    }

    #[must_use]
    pub const fn is_texture(&self) -> bool {
        self.texture
    }

    /// As much detail as it has
    #[must_use]
    pub fn best_width(&self) -> u32 {
        let (w, h) = self.picture.dimensions();
        let enough = |width: u32| {
            let k = width / 64;
            if self.texture { width <= w } else { FACE.0 * k <= w && FACE.1 * k <= h }
        };
        WIDTHS.into_iter().rev().find(|width| enough(*width)).unwrap_or(64)
    }

    /// Fills a face with the picture, cut to the shape of a cape
    fn cover(&self, w: u32, h: u32) -> RgbaImage {
        let (pw, ph) = self.picture.dimensions();
        // the part of it that has the right shape
        let (cw, ch) = if u64::from(pw) * u64::from(h) > u64::from(ph) * u64::from(w) {
            ((u64::from(ph) * u64::from(w) / u64::from(h)).max(1) as u32, ph)
        } else {
            (pw, (u64::from(pw) * u64::from(h) / u64::from(w)).max(1) as u32)
        };
        let part = cut(&self.picture, area((pw - cw) / 2, (ph - ch) / 2, cw, ch));
        let part = imageops::resize(&part, w, h, FilterType::Triangle);
        let mut out = RgbaImage::from_pixel(w, h, UNDER);
        imageops::overlay(&mut out, &part, 0, 0);
        out
    }

    /// At a width out of `WIDTHS`. `follow`: the inside is made from the outside; otherwise it stays as `inside` is.
    #[must_use]
    pub fn at(&self, width: u32, follow: bool, inside: &RgbaImage) -> Imported {
        let k = width / 64;
        if self.texture {
            let from = self.picture.width();
            let resized = |w: u32, sharp: bool| {
                let filter = if sharp { FilterType::Nearest } else { FilterType::Triangle };
                imageops::resize(&self.picture, w, w / 2, filter)
            };
            let small = resized(64, from.is_multiple_of(64));
            let (outside, inside) = faces_of(&small);
            let texture = if from == width { self.picture.clone() } else { resized(width, from < width || from.is_multiple_of(width)) };
            if follow {
                let outside_face = cut(&texture, area(k, k, FACE.0 * k, FACE.1 * k));
                let texture = compose(&outside_face, &inside_of(&outside_face), k);
                let inside = inside_of(&outside);
                return Imported { outside, inside: Some(inside), texture: Some(texture) };
            }
            return Imported { outside, inside: Some(inside), texture: Some(texture) };
        }
        let outside = self.cover(FACE.0, FACE.1);
        let small_inside = follow.then(|| inside_of(&outside));
        let texture = (k > 1).then(|| {
            let outside = self.cover(FACE.0 * k, FACE.1 * k);
            let inside = if follow {
                inside_of(&outside)
            } else {
                imageops::resize(inside, FACE.0 * k, FACE.1 * k, FilterType::Nearest)
            };
            compose(&outside, &inside, k)
        });
        Imported { outside, inside: small_inside, texture }
    }
}

/// The two faces in a texture of 64x32
#[must_use]
pub fn faces_of(texture: &RgbaImage) -> (RgbaImage, RgbaImage) {
    (cut(texture, area(1, 1, 10, 16)), cut(texture, area(12, 1, 10, 16)))
}

/// A cape hanging from its clasp, with soft folds: the same picture `loadout.py` makes of the ones in the catalogue
#[must_use]
pub fn hanging(texture: &RgbaImage) -> Option<RgbaImage> {
    const SIZE: u32 = 192;
    const N: u32 = SIZE * 2;
    const TAU: f32 = std::f32::consts::TAU;
    let res = texture.width() / 64;
    if res < 1 || texture.height() < 17 * res {
        return None;
    }
    let h = (N as f32 * 0.86) as u32;
    let w = h * 10 / 16;
    let filter = if res > 32 { FilterType::Triangle } else { FilterType::Nearest };
    let cloth = imageops::resize(&cut(texture, area(res, res, 10 * res, 16 * res)), w, h, filter);
    let mut out = RgbaImage::new(N, N);
    let middle = N as f32 / 2.;
    for row in 0..h {
        let y = (row as f32 + 0.5) / h as f32;
        // narrower at the clasp, flaring to the hem, with a scalloped hem line
        let half = w as f32 * (0.42 + 0.10 * y);
        for x in (middle - half) as u32..((middle + half) as u32).min(N) {
            let t = (x as f32 + 0.5 - (middle - half)) / (2. * half);
            if y >= 1. - 0.022 * (1. + (t * 3. * TAU).cos()) {
                continue;
            }
            let fold = 0.5 + 0.5 * ((t * 3. + 0.08) * TAU).cos();
            let lit = 0.74 + 0.36 * (fold * (0.35 + 0.65 * y)) + 0.10 * (1. - y);
            let rim = ((t - 0.93) / 0.07).clamp(0., 1.);
            let p = cloth.get_pixel(((t * w as f32).max(0.) as u32).min(w - 1), row).0;
            let channel = |v: u8, red: f32| (f32::from(v) * lit + 255. * rim * red).clamp(0., 255.) as u8;
            out.put_pixel(x, row + (N - h) / 2, Rgba([channel(p[0], 0.45), channel(p[1], 0.08), channel(p[2], 0.07), 255]));
        }
    }
    Some(imageops::resize(&out, SIZE, SIZE, FilterType::Triangle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32, color: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba(color))
    }

    #[test]
    fn faces_go_where_the_game_looks() {
        let mut outside = plain(10, 16, [200, 0, 0, 255]);
        outside.put_pixel(9, 15, Rgba([0, 255, 0, 255]));
        let inside = plain(10, 16, [0, 0, 200, 255]);
        let texture = compose(&outside, &inside, 1);
        assert_eq!(texture.dimensions(), (64, 32));
        assert_eq!(texture.get_pixel(10, 16).0, [0, 255, 0, 255]);
        assert_eq!(texture.get_pixel(12, 1).0, [0, 0, 200, 255]);
        assert_eq!(texture.get_pixel(63, 31).0, [0, 0, 0, 0]);
        // the wings: painted only where the game's own are
        assert_eq!(texture.get_pixel(22, 2).0[3], 0);
        assert_eq!(texture.get_pixel(36, 2).0, [200, 0, 0, 255]);
        assert_eq!(texture.get_pixel(31, 0).0, [149, 0, 0, 255], "edges are darker");
        assert_eq!(faces_of(&texture), (outside, inside));
    }

    #[test]
    fn larger_ones_keep_their_shape() {
        let small = compose(&plain(10, 16, [9, 8, 7, 255]), &plain(10, 16, [1, 2, 3, 255]), 1);
        let large = compose(&plain(80, 128, [9, 8, 7, 255]), &plain(80, 128, [1, 2, 3, 255]), 8);
        assert_eq!(large.dimensions(), (512, 256));
        assert_eq!(imageops::resize(&large, 64, 32, FilterType::Nearest), small);
    }

    #[test]
    fn imports() {
        let none = plain(10, 16, [5, 5, 5, 255]);
        let photo = Import::new(plain(1000, 700, [10, 200, 30, 255]));
        assert!(!photo.is_texture());
        assert_eq!(photo.best_width(), 2048);
        let small = photo.at(64, true, &none);
        assert_eq!((small.outside.dimensions(), small.texture), (FACE, None));
        assert_eq!(small.outside.get_pixel(3, 3).0, [10, 200, 30, 255]);
        assert_eq!(small.inside, Some(inside_of(&small.outside)));
        let large = photo.at(256, false, &none);
        assert_eq!(large.inside, None);
        assert_eq!(large.texture.unwrap().get_pixel(12 * 4, 4).0, [5, 5, 5, 255]);
        // anything see-through gets something under it
        let clear = Import::new(plain(30, 30, [0, 0, 0, 0])).at(64, true, &none);
        assert_eq!(*clear.outside.get_pixel(0, 0), UNDER);

        let texture = Import::new(plain(128, 64, [1, 2, 3, 255]));
        assert!(texture.is_texture());
        assert_eq!(texture.best_width(), 128);
        assert!(texture.at(128, false, &none).texture.is_some_and(|same| same == texture.picture));
        assert_eq!(texture.at(4096, false, &none).texture.unwrap().dimensions(), (4096, 2048));
        // unless its inside is to be like its outside
        let follows = texture.at(128, true, &none);
        assert_eq!(follows.inside, Some(inside_of(&follows.outside)));
        let whole = follows.texture.unwrap();
        assert_eq!(whole.get_pixel(12 * 2, 2), follows.inside.unwrap().get_pixel(0, 0));
        // tiny ones still make a cape
        assert_eq!(Import::new(plain(1, 1, [1, 2, 3, 255])).best_width(), 64);
        assert_eq!(Import::new(plain(1, 900, [1, 2, 3, 255])).at(64, true, &none).outside.dimensions(), FACE);
    }

    #[test]
    fn a_picture_of_it() {
        let out = hanging(&compose(&plain(10, 16, [90, 90, 90, 255]), &plain(10, 16, [1, 2, 3, 255]), 1)).unwrap();
        assert_eq!(out.dimensions(), (192, 192));
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
        assert_eq!(out.get_pixel(96, 96).0[3], 255);
        assert!(hanging(&RgbaImage::new(10, 10)).is_none());
    }
}
