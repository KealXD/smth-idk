use image::{RgbaImage, imageops};

/// Pixels as 0xAARRGGBB. Whether the colours are multiplied by their alpha depends on where the picture is used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

pub(super) const fn alpha(p: u32) -> u32 {
    p >> 24
}

pub(super) const fn channels(p: u32) -> [u32; 3] {
    [p >> 16 & 255, p >> 8 & 255, p & 255]
}

pub(super) const fn argb(a: u32, r: u32, g: u32, b: u32) -> u32 {
    a << 24 | r << 16 | g << 8 | b
}

impl Picture {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    pub fn from_png(png: &[u8]) -> Option<Self> {
        image::load_from_memory(png).ok().map(|image| Self::from(&image.into_rgba8()))
    }

    /// Skins were half as high once. What the game makes of one of those when it loads it: the left arm and leg are the
    /// right ones mirrored, and a hat without a single see-through spot isn't meant to be one. Others stay as they are.
    #[must_use]
    pub fn modern_skin(self) -> Self {
        let res = self.width / 64;
        if res == 0 || (self.width, self.height) != (64 * res, 32 * res) {
            return self;
        }
        let mut skin = Self::new(self.width, self.width);
        skin.pixels[..self.pixels.len()].copy_from_slice(&self.pixels);
        // a leg and an arm: from x and y, to which x (32 further down), and the size
        const LIMBS: [(usize, usize, usize, usize, usize); 12] = [
            (4, 16, 20, 4, 4),
            (8, 16, 24, 4, 4),
            (0, 20, 24, 4, 12),
            (4, 20, 20, 4, 12),
            (8, 20, 16, 4, 12),
            (12, 20, 28, 4, 12),
            (44, 16, 36, 4, 4),
            (48, 16, 40, 4, 4),
            (40, 20, 40, 4, 12),
            (44, 20, 36, 4, 12),
            (48, 20, 32, 4, 12),
            (52, 20, 44, 4, 12),
        ];
        for (x, y, to, width, height) in LIMBS {
            for row in 0..height * res {
                let from = (y * res + row) * self.width + x * res;
                let into = ((y + 32) * res + row) * self.width + to * res;
                for column in 0..width * res {
                    skin.pixels[into + column] = self.pixels[from + width * res - 1 - column];
                }
            }
        }
        // the game looks at the whole quarter, in which the arms are too, and takes only the hat away
        let quarter = self.pixels.chunks_exact(self.width).map(|row| &row[32 * res..]);
        if quarter.flatten().all(|&p| alpha(p) >= 128) {
            for row in skin.pixels.chunks_exact_mut(self.width).take(16 * res) {
                row[32 * res..].fill(0);
            }
        }
        skin
    }

    /// A part of it; None when that isn't all inside.
    pub(super) fn cut(&self, x: usize, y: usize, width: usize, height: usize) -> Option<Self> {
        if width == 0 || height == 0 || x + width > self.width || y + height > self.height {
            return None;
        }
        let rows = self.pixels.chunks_exact(self.width).skip(y).take(height);
        Some(Self {
            width,
            height,
            pixels: rows.flat_map(|row| &row[x..x + width]).copied().collect(),
        })
    }

    /// Left and right swapped
    pub(super) fn mirrored(mut self) -> Self {
        for row in self.pixels.chunks_exact_mut(self.width.max(1)) {
            row.reverse();
        }
        self
    }

    pub(super) fn premultiplied(&self) -> Self {
        let pixels = self.pixels.iter().map(|&p| {
            let a = alpha(p);
            let [r, g, b] = channels(p).map(|c| (c * a + 127) / 255);
            argb(a, r, g, b)
        });
        Self {
            pixels: pixels.collect(),
            ..*self
        }
    }

    /// Half the size, each pixel the middle of four. Multiplied by alpha, or see-through parts bleed in.
    pub(super) fn halved(&self) -> Self {
        let mut out = Self::new((self.width / 2).max(1), (self.height / 2).max(1));
        for y in 0..out.height {
            let rows = [y * 2, y * 2 + 1].map(|y| y.min(self.height - 1) * self.width);
            for x in 0..out.width {
                let columns = [x * 2, x * 2 + 1].map(|x| x.min(self.width - 1));
                let mut sum = [2; 4];
                for row in rows {
                    for column in columns {
                        let p = self.pixels[row + column];
                        let [r, g, b] = channels(p);
                        for (total, part) in sum.iter_mut().zip([alpha(p), r, g, b]) {
                            *total += part;
                        }
                    }
                }
                let [a, r, g, b] = sum.map(|total| total / 4);
                out.pixels[y * out.width + x] = argb(a, r, g, b);
            }
        }
        out
    }

    /// Like `halved`, for colours that aren't multiplied by their alpha
    pub(super) fn halved_straight(&self) -> Self {
        let mut out = self.premultiplied().halved();
        for p in &mut out.pixels {
            let a = alpha(*p);
            if a > 0 {
                let [r, g, b] = channels(*p).map(|c| (c * 255 / a).min(255));
                *p = argb(a, r, g, b);
            }
        }
        out
    }

    /// The pixels as BGRA bytes
    pub fn bytes(&self) -> Vec<u8> {
        self.pixels.iter().flat_map(|p| p.to_le_bytes()).collect()
    }

    pub fn to_image(&self) -> RgbaImage {
        let bytes = self.pixels.iter().flat_map(|&p| {
            let [r, g, b] = channels(p);
            [r, g, b, alpha(p)].map(|c| c as u8)
        });
        RgbaImage::from_raw(self.width as u32, self.height as u32, bytes.collect()).expect("four bytes a pixel")
    }

    /// The part that can't be seen through, in one colour that keeps a little of its light and shade. With it comes where
    /// that part was. None when there is nothing of it.
    pub fn tinted(&self, [r, g, b]: [u8; 3]) -> Option<(Self, (usize, usize))> {
        const SOLID: u32 = 200;
        let (mut left, mut right, mut top, mut bottom) = (self.width, 0, self.height, 0);
        for (y, row) in self.pixels.chunks_exact(self.width.max(1)).enumerate().step_by(2) {
            let solid = |p: &u32| alpha(*p) >= SOLID;
            if let (Some(first), Some(last)) = (row.iter().position(solid), row.iter().rposition(solid)) {
                (left, right) = (left.min(first), right.max(last));
                (top, bottom) = (top.min(y), y);
            }
        }
        if left > right {
            return None;
        }
        let (left, top) = (left.saturating_sub(2), top.saturating_sub(2));
        let (right, bottom) = ((right + 3).min(self.width), (bottom + 3).min(self.height));
        let mut out = Self::new(right - left, bottom - top);
        for (y, line) in out.pixels.chunks_exact_mut(right - left).enumerate() {
            let from = &self.pixels[(top + y) * self.width + left..];
            for (to, &p) in line.iter_mut().zip(from) {
                let a = alpha(p);
                if a >= SOLID {
                    let [pr, pg, pb] = channels(p);
                    let light = 130 + (pr * 11 + pg * 16 + pb * 5) / 32 / 2;
                    let part = |c: u8| a.min(u32::from(c) * light >> 8);
                    *to = argb(a, part(r), part(g), part(b));
                }
            }
        }
        Some((out, (left, top)))
    }

    pub(super) fn resized(&self, width: usize, height: usize) -> Self {
        let filter = if self.width > width {
            imageops::FilterType::Triangle
        } else {
            imageops::FilterType::Nearest
        };
        Self::from(&imageops::resize(&self.to_image(), width as u32, height as u32, filter))
    }
}

impl From<&RgbaImage> for Picture {
    fn from(image: &RgbaImage) -> Self {
        Self {
            width: image.width() as usize,
            height: image.height() as usize,
            pixels: image
                .pixels()
                .map(|p| {
                    let [r, g, b, a] = p.0.map(u32::from);
                    argb(a, r, g, b)
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pixel says where it's from
    fn old_skin(res: usize, hat: u32) -> Picture {
        let mut skin = Picture::new(64 * res, 32 * res);
        for (at, p) in skin.pixels.iter_mut().enumerate() {
            let (x, y) = (at % (64 * res), at / (64 * res));
            let a = if x >= 32 * res && y < 16 * res { hat } else { 255 };
            *p = argb(a, x as u32, y as u32, 7);
        }
        skin
    }

    #[test]
    fn old_skins_become_what_the_game_makes_of_them() {
        for res in [1, 2] {
            let old = old_skin(res, 255);
            let new = old.clone().modern_skin();
            assert_eq!((new.width, new.height), (64 * res, 64 * res));
            let from = |x: usize, y: usize| {
                let p = new.pixels[y * new.width + x];
                (alpha(p), channels(p)[0] as usize, channels(p)[1] as usize)
            };
            let w = res;
            // no hat, but the head, and the right arm that's in the same quarter
            assert_eq!(from(40 * w, 8 * w).0, 0);
            assert_eq!(from(8 * w, 8 * w), (255, 8 * w, 8 * w));
            assert_eq!(from(44 * w, 20 * w), (255, 44 * w, 20 * w));
            // the front of the left leg and arm, mirrored: what was at the right edge is at the left one
            assert_eq!(from(20 * w, 52 * w), (255, 8 * w - 1, 20 * w));
            assert_eq!(from(36 * w, 52 * w), (255, 48 * w - 1, 20 * w));
            // outsides stay outsides
            assert_eq!(from(24 * w, 63 * w), (255, 4 * w - 1, 31 * w));
            assert_eq!(from(40 * w, 63 * w), (255, 44 * w - 1, 31 * w));
            // nothing above the legs and the arms
            assert_eq!(from(2 * w, 50 * w).0, 0);
        }
    }

    #[test]
    fn a_real_hat_stays_and_so_do_new_skins() {
        let mut old = old_skin(1, 255);
        old.pixels[40] = 0;
        assert_eq!(old.modern_skin().pixels[41] >> 24, 255);
        let new = Picture { width: 64, height: 64, pixels: vec![5; 64 * 64] };
        assert_eq!(new.clone().modern_skin(), new);
        assert_eq!(Picture::new(10, 5).modern_skin(), Picture::new(10, 5));
    }
}
