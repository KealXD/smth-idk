//! Short words for drawing on a canvas: what the lobby's scenes, the splash and the launch shows are made of.
use skia_safe::canvas::SrcRectConstraint;
use skia_safe::gradient::{Colors, Gradient, Interpolation, shaders};
use skia_safe::paint::{Cap, Join, Style};
use skia_safe::{
    AlphaType, Canvas, Color, Color4f, ColorType, Data, FilterMode, Image, ImageInfo, Matrix, MipmapMode, Paint, Path, PathBuilder, Point,
    RRect, Rect, SamplingOptions, Shader, TileMode, images,
};

use brthrhd::figure::Picture;

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r, g, b)
}

pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_argb(a, r, g, b)
}

/// Hue in degrees, the others 0..1
pub fn hsv(hue: f32, saturation: f32, value: f32) -> Color {
    skia_safe::HSV::from((hue.rem_euclid(360.), saturation, value)).to_color(255)
}

/// Hue in degrees, the others 0..=255 as in Qt
pub fn hsl(hue: f32, saturation: u8, lightness: u8) -> Color {
    let (s, l) = (f32::from(saturation) / 255., f32::from(lightness) / 255.);
    let part = |n: f32| {
        let k = (n + hue.rem_euclid(360.) / 30.) % 12.;
        let a = s * l.min(1. - l);
        ((l - a * (k - 3.).min(9. - k).clamp(-1., 1.)) * 255.).round() as u8
    };
    rgb(part(0.), part(8.), part(4.))
}

/// The hue of a colour in degrees; None for greys
pub fn hue_of(color: Color) -> Option<f32> {
    let hsv = color.to_hsv();
    (hsv.s > 0.01).then_some(hsv.h)
}

/// `t` of the way from one colour to another
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0., 1.)).round() as u8;
    rgba(part(a.r(), b.r()), part(a.g(), b.g()), part(a.b(), b.b()), part(a.a(), b.a()))
}

/// 0 before `from`, 1 after `to`
pub fn ramp(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0., 1.)
}

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

pub fn ease_in(t: f32) -> f32 {
    t.clamp(0., 1.).powi(3)
}

pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// The same numbers every time, so a scene doesn't change between repaints
pub struct Dice(u32);

impl Dice {
    pub const fn new(seed: u32) -> Self {
        Self(seed ^ 0x9e37_79b9)
    }

    /// 0..1
    pub fn roll(&mut self) -> f32 {
        // xorshift
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + self.roll() * (to - from)
    }

    /// 0 up to but not `count`
    pub fn below(&mut self, count: usize) -> usize {
        ((self.roll() * count as f32) as usize).min(count - 1)
    }
}

/// What an area or a line is filled with
#[derive(Clone)]
pub enum Fill {
    Plain(Color),
    Shaded(Shader),
}

impl From<Color> for Fill {
    fn from(color: Color) -> Self {
        Self::Plain(color)
    }
}

/// Colours at places from 0 to 1
fn shaded(stops: &[(f32, Color)], shader: impl FnOnce(&Gradient) -> Option<Shader>) -> Fill {
    let (at, colors): (Vec<f32>, Vec<Color4f>) = stops.iter().map(|(at, color)| (*at, Color4f::from(*color))).unzip();
    let colors = Colors::new(&colors, Some(&at), TileMode::Clamp, None);
    let gradient = Gradient::new(colors, Interpolation::default());
    shader(&gradient).map_or(Fill::Plain(Color::TRANSPARENT), Fill::Shaded)
}

pub fn linear(from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) -> Fill {
    let ends = (Point::from(from), Point::from(to));
    shaded(stops, |gradient| shaders::linear_gradient(ends, gradient, None))
}

pub fn radial(centre: (f32, f32), radius: f32, stops: &[(f32, Color)]) -> Fill {
    let circle = (Point::from(centre), radius.max(0.01));
    shaded(stops, |gradient| shaders::radial_gradient(circle, gradient, None))
}

/// Colours on the way round a point: from `start` degrees below the right on, against the clock
pub fn round_about(centre: (f32, f32), start: f32, stops: &[(f32, Color)]) -> Fill {
    let stops: Vec<(f32, Color)> = stops.iter().rev().map(|(at, color)| (1. - at, *color)).collect();
    let turned = Matrix::rotate_deg_pivot(-start, centre);
    shaded(&stops, |gradient| shaders::sweep_gradient(centre, (0., 360.), gradient, Some(&turned)))
}

#[derive(Clone, Copy)]
pub struct Painter<'a> {
    pub canvas: &'a Canvas,
    /// Off for scenes made of blocks
    pub smooth: bool,
    pub opacity: f32,
}

impl<'a> Painter<'a> {
    pub fn new(canvas: &'a Canvas) -> Self {
        Self {
            canvas,
            smooth: true,
            opacity: 1.,
        }
    }

    pub fn faded(self, by: f32) -> Self {
        Self {
            opacity: self.opacity * by.clamp(0., 1.),
            ..self
        }
    }

    pub fn blocky(self) -> Self {
        Self { smooth: false, ..self }
    }

    pub fn paint(&self, fill: impl Into<Fill>) -> Paint {
        let mut paint = Paint::default();
        paint.set_anti_alias(self.smooth);
        match fill.into() {
            Fill::Plain(color) => {
                paint.set_color(color.with_a((f32::from(color.a()) * self.opacity).round() as u8));
            }
            Fill::Shaded(shader) => {
                paint.set_shader(shader);
                paint.set_alpha_f(self.opacity);
            }
        }
        paint
    }

    pub fn pen(&self, fill: impl Into<Fill>, width: f32) -> Paint {
        let mut paint = self.paint(fill);
        paint.set_style(Style::Stroke);
        paint.set_stroke_width(width);
        paint.set_stroke_cap(Cap::Butt);
        paint.set_stroke_join(Join::Miter);
        paint
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, fill: impl Into<Fill>) {
        self.canvas.draw_rect(Rect::from_xywh(x, y, w, h), &self.paint(fill));
    }

    pub fn round(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: impl Into<Fill>) {
        self.canvas.draw_round_rect(Rect::from_xywh(x, y, w, h), radius, radius, &self.paint(fill));
    }

    pub fn frame(&self, x: f32, y: f32, w: f32, h: f32, width: f32, fill: impl Into<Fill>) {
        self.canvas.draw_rect(Rect::from_xywh(x, y, w, h), &self.pen(fill, width));
    }

    pub fn ellipse(&self, centre: (f32, f32), rx: f32, ry: f32, fill: impl Into<Fill>) {
        let bounds = Rect::from_xywh(centre.0 - rx, centre.1 - ry, rx * 2., ry * 2.);
        self.canvas.draw_oval(bounds, &self.paint(fill));
    }

    pub fn ring(&self, centre: (f32, f32), rx: f32, ry: f32, width: f32, fill: impl Into<Fill>) {
        let bounds = Rect::from_xywh(centre.0 - rx, centre.1 - ry, rx * 2., ry * 2.);
        self.canvas.draw_oval(bounds, &self.pen(fill, width));
    }

    /// A light that fades towards its edge
    pub fn glow(&self, centre: (f32, f32), radius: f32, color: Color) {
        self.glow_oval(centre, radius, radius, color);
    }

    pub fn glow_oval(&self, centre: (f32, f32), rx: f32, ry: f32, color: Color) {
        if rx <= 0. || ry <= 0. {
            return;
        }
        self.canvas.save();
        self.canvas.translate(centre);
        self.canvas.scale((rx, ry));
        self.ellipse((0., 0.), 1., 1., radial((0., 0.), 1., &[(0., color), (1., color.with_a(0))]));
        self.canvas.restore();
    }

    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, fill: impl Into<Fill>) {
        self.canvas.draw_line(from, to, &self.pen(fill, width));
    }

    /// A line with round ends
    pub fn round_line(&self, from: (f32, f32), to: (f32, f32), width: f32, fill: impl Into<Fill>) {
        let mut pen = self.pen(fill, width);
        pen.set_stroke_cap(Cap::Round);
        self.canvas.draw_line(from, to, &pen);
    }

    /// Part of a circle, from degrees (0 is right) on with the clock
    pub fn arc(&self, centre: (f32, f32), radius: f32, from: f32, sweep: f32, width: f32, fill: impl Into<Fill>) {
        let bounds = Rect::from_xywh(centre.0 - radius, centre.1 - radius, radius * 2., radius * 2.);
        self.canvas.draw_arc(bounds, from, sweep, false, &self.pen(fill, width));
    }

    /// Between two circles
    pub fn band(&self, centre: (f32, f32), outer: f32, inner: f32, fill: impl Into<Fill>) {
        let circle = |r: f32| RRect::new_oval(Rect::from_xywh(centre.0 - r, centre.1 - r, r * 2., r * 2.));
        self.canvas.draw_drrect(circle(outer), circle(inner), &self.paint(fill));
    }

    pub fn shape(&self, points: &[(f32, f32)], fill: impl Into<Fill>) {
        self.canvas.draw_path(&polygon(points), &self.paint(fill));
    }

    pub fn path(&self, path: &Path, fill: impl Into<Fill>) {
        self.canvas.draw_path(path, &self.paint(fill));
    }

    pub fn stroke(&self, path: &Path, width: f32, fill: impl Into<Fill>) {
        self.canvas.draw_path(path, &self.pen(fill, width));
    }

    /// A picture as its pixels are, at a point
    pub fn image(&self, image: &Image, x: f32, y: f32, w: f32, h: f32) {
        self.part(image, None, x, y, w, h);
    }

    pub fn part(&self, image: &Image, from: Option<Rect>, x: f32, y: f32, w: f32, h: f32) {
        let sampling = if self.smooth {
            SamplingOptions::new(FilterMode::Linear, MipmapMode::Linear)
        } else {
            SamplingOptions::new(FilterMode::Nearest, MipmapMode::None)
        };
        let from = from.as_ref().map(|from| (from, SrcRectConstraint::Strict));
        let to = Rect::from_xywh(x, y, w, h);
        let paint = self.paint(Color::WHITE);
        self.canvas.draw_image_rect_with_sampling_options(image, from, to, sampling, &paint);
    }

    /// Does something without letting its moves and clips out
    pub fn saved(&self, draw: impl FnOnce()) {
        self.canvas.save();
        draw();
        self.canvas.restore();
    }
}

pub fn polygon(points: &[(f32, f32)]) -> Path {
    let points: Vec<Point> = points.iter().map(|p| Point::from(*p)).collect();
    let mut path = PathBuilder::new();
    path.add_polygon(&points, true);
    path.detach()
}

/// A drawn character as an image, its colours already multiplied by their alpha
pub fn image_of(picture: &Picture) -> Option<Image> {
    let size = (picture.width as i32, picture.height as i32);
    let info = ImageInfo::new(size, ColorType::BGRA8888, AlphaType::Premul, None);
    images::raster_from_data(&info, Data::new_copy(&picture.bytes()), info.min_row_bytes())
}

/// Our own art, by name
pub fn art(name: &str) -> Option<Image> {
    let png = brthrhd::bundled::get(&format!("art/{name}.png"))?;
    Image::from_encoded(Data::new_copy(png))?.make_raster_image(None, None)
}
