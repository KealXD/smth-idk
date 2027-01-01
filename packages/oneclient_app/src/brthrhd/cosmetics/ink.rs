//! What the cosmetics screen is drawn with: its colours and shapes
use skia_safe::{Color, Path};

pub use crate::brthrhd::letters::*;
use crate::brthrhd::paint::{Fill, Painter, polygon, rgb};

pub const RED: Color = rgb(0xff, 0x4d, 0x45);
pub const RED_DIM: Color = rgb(0x8c, 0x2f, 0x31);
pub const LINE: Color = rgb(0x55, 0x1f, 0x24);
pub const CYAN: Color = rgb(0x5e, 0xf6, 0xff);
pub const YELLOW: Color = rgb(0xfc, 0xee, 0x0a);
pub const TEXT: Color = rgb(0xf6, 0xe4, 0xdf);
pub const MUTED: Color = rgb(0xb9, 0x86, 0x81);
pub const INK: Color = rgb(0x12, 0x06, 0x09);
pub const GREEN: Color = rgb(0x59, 0xf0, 0xa8);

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
