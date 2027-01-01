//! What the cosmetics screen is drawn with: its colours, places on it and its lettering
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use skia_safe::font_style::{FontStyle, Slant, Weight, Width};
use skia_safe::textlayout::{
    FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextStyle, TypefaceFontProvider,
};
use skia_safe::{Color, FontMgr, Path, Rect};

use crate::brthrhd::paint::{Fill, Painter, polygon, rgb};
use crate::theme::colors;

pub const RED: Color = rgb(0xff, 0x4d, 0x45);
pub const RED_DIM: Color = rgb(0x8c, 0x2f, 0x31);
pub const LINE: Color = rgb(0x55, 0x1f, 0x24);
pub const CYAN: Color = rgb(0x5e, 0xf6, 0xff);
pub const YELLOW: Color = rgb(0xfc, 0xee, 0x0a);
pub const TEXT: Color = rgb(0xf6, 0xe4, 0xdf);
pub const MUTED: Color = rgb(0xb9, 0x86, 0x81);
pub const INK: Color = rgb(0x12, 0x06, 0x09);
pub const GREEN: Color = rgb(0x59, 0xf0, 0xa8);

pub fn fade(c: Color, by: f32) -> Color {
    c.with_a((f32::from(c.a()) * by.clamp(0., 1.)).round() as u8)
}

/// Somewhere on the screen
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
    Area { x, y, w, h }
}

impl Area {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.
    }

    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.cx(), self.cy())
    }

    pub fn moved(self, x: f32, y: f32) -> Self {
        area(self.x + x, self.y + y, self.w, self.h)
    }

    /// Larger by this much on every side
    pub fn grown(self, by: f32) -> Self {
        self.inset(-by, -by, -by, -by)
    }

    /// Smaller by this much on the left, the top, the right and the bottom
    pub fn inset(self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        area(self.x + left, self.y + top, self.w - left - right, self.h - top - bottom)
    }

    pub fn has(&self, (x, y): (f32, f32)) -> bool {
        self.w > 0. && self.h > 0. && x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn shared(self, o: Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        area(x, y, (self.right().min(o.right()) - x).max(0.), (self.bottom().min(o.bottom()) - y).max(0.))
    }

    pub fn rect(self) -> Rect {
        Rect::from_xywh(self.x, self.y, self.w, self.h)
    }
}

/// A panel with its bottom right corner cut off
pub fn plate(r: Area, cut: f32) -> Path {
    polygon(&[
        (r.x, r.y),
        (r.right(), r.y),
        (r.right(), r.bottom() - cut),
        (r.right() - cut, r.bottom()),
        (r.x, r.bottom()),
    ])
}

/// How words are set, in pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub size: f32,
    pub weight: i32,
    pub spacing: f32,
}

pub const MEDIUM: i32 = 500;
pub const SEMI: i32 = 600;
pub const BOLD: i32 = 700;

const FAMILY: &str = "Rajdhani";

fn collection() -> FontCollection {
    let mut provider = TypefaceFontProvider::new();
    let loader = FontMgr::custom_empty().unwrap_or_default();
    for weight in ["Medium", "SemiBold", "Bold"] {
        let file = brthrhd::bundled::get(&format!("cosmetics/fonts/Rajdhani-{weight}.ttf"));
        if let Some(face) = file.and_then(|data| loader.new_from_data(skia_safe::Data::new_copy(data), None)) {
            provider.register_typeface(face, FAMILY);
        }
    }
    let ours: FontMgr = provider.into();
    let mut fonts = FontCollection::new();
    fonts.set_default_font_manager(FontMgr::default(), None);
    fonts.set_dynamic_font_manager(ours);
    fonts
}

type Set = Rc<(Paragraph, f32, f32)>;

/// Everything that's needed to tell two pieces of text apart
#[derive(PartialEq, Eq, Hash)]
struct Which {
    text: String,
    color: u32,
    size: u32,
    weight: i32,
    spacing: u32,
    /// None is a single line.
    wrap: Option<u32>,
    align: i8,
}

struct Letters {
    fonts: FontCollection,
    set: HashMap<Which, Set>,
}

thread_local! {
    static LETTERS: RefCell<Letters> = RefCell::new(Letters { fonts: collection(), set: HashMap::new() });
}

fn set(text: &str, face: Face, color: Color, wrap: Option<f32>, side: Side) -> Set {
    LETTERS.with_borrow_mut(|letters| {
        let which = Which {
            text: text.to_owned(),
            color: u32::from_be_bytes([color.a(), color.r(), color.g(), color.b()]),
            size: face.size.to_bits(),
            weight: face.weight,
            spacing: face.spacing.to_bits(),
            wrap: wrap.map(f32::to_bits),
            align: side as i8,
        };
        if let Some(set) = letters.set.get(&which) {
            return set.clone();
        }
        let mut style = TextStyle::new();
        style.set_font_size(face.size);
        style.set_color(color);
        style.set_letter_spacing(face.spacing);
        style.set_font_style(FontStyle::new(Weight::from(face.weight), Width::NORMAL, Slant::Upright));
        style.set_font_families(&[FAMILY, &colors::active_theme().font, crate::theme::DEFAULT_FONT]);
        let mut layout = ParagraphStyle::new();
        if wrap.is_none() {
            layout.set_max_lines(1);
        } else {
            layout.set_text_align(match side {
                Side::Left => TextAlign::Left,
                Side::Middle => TextAlign::Center,
                Side::Right => TextAlign::Right,
            });
        }
        let mut builder = ParagraphBuilder::new(&layout, letters.fonts.clone());
        builder.push_style(&style);
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(wrap.unwrap_or(10_000.));
        let size = (paragraph.max_intrinsic_width(), paragraph.height());
        let set = Rc::new((paragraph, size.0, size.1));
        // warm colours change with every frame, so there are many that are never needed again
        if letters.set.len() > 700 {
            letters.set.clear();
        }
        letters.set.insert(which, set.clone());
        set
    })
}

pub fn width_of(text: &str, face: Face) -> f32 {
    set(text, face, TEXT, None, Side::Left).1
}

/// How large words get that are broken to fit a width
pub fn block_size(text: &str, face: Face, width: f32) -> (f32, f32) {
    let set = set(text, face, TEXT, Some(width), Side::Left);
    (set.0.longest_line().min(width), set.2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Middle,
    Right,
}

/// One line in the middle of the height. It gets a little smaller before it's cut short.
pub fn write(p: &Painter<'_>, at: Area, side: Side, text: &str, face: Face, color: Color) {
    write_as(p, at, side, text, face, color, true);
}

pub fn write_as(p: &Painter<'_>, at: Area, side: Side, text: &str, face: Face, color: Color, fit: bool) {
    let color = fade(color, p.opacity);
    let mut face = face;
    let mut shown = std::borrow::Cow::Borrowed(text);
    if fit {
        let smallest = face.size * 0.76;
        while width_of(text, face) > at.w + 1. && face.size - 1. > smallest {
            face.size -= 1.;
        }
        if width_of(text, face) > at.w + 1. {
            let letters: Vec<char> = text.chars().collect();
            let mut keep = letters.len();
            while keep > 0 {
                keep -= 1;
                let cut: String = letters[..keep].iter().collect::<String>().trim_end().to_owned() + "\u{2026}";
                if keep == 0 || width_of(&cut, face) <= at.w + 1. {
                    shown = cut.into();
                    break;
                }
            }
        }
    }
    let set = set(&shown, face, color, None, Side::Left);
    let x = match side {
        Side::Left => at.x,
        Side::Middle => at.x + (at.w - set.1) / 2.,
        Side::Right => at.right() - set.1,
    };
    set.0.paint(p.canvas, (x, at.y + (at.h - set.2) / 2.));
}

/// Words from the top, broken to fit
pub fn write_block(p: &Painter<'_>, at: Area, text: &str, face: Face, color: Color) {
    set(text, face, fade(color, p.opacity), Some(at.w), Side::Left).0.paint(p.canvas, (at.x, at.y));
}

/// All of it fades as one
pub fn group(p: &Painter<'_>, bounds: Option<Area>, opacity: f32, draw: impl FnOnce(&Painter<'_>)) {
    if opacity <= 0. {
        return;
    }
    if opacity >= 1. {
        draw(p);
        return;
    }
    p.canvas.save_layer_alpha_f(bounds.map(Area::rect), opacity);
    draw(p);
    p.canvas.restore();
}

/// A line through several points, with sharp corners
pub fn lines(p: &Painter<'_>, points: &[(f32, f32)], width: f32, fill: impl Into<Fill>) {
    if points.len() < 2 {
        return;
    }
    let mut path = skia_safe::PathBuilder::new();
    let points: Vec<skia_safe::Point> = points.iter().map(|p| (*p).into()).collect();
    path.add_polygon(&points, false);
    p.stroke(&path.detach(), width, fill);
}

pub const fn dark() -> Color {
    rgb(0x0c, 0x04, 0x07)
}
