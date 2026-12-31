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
