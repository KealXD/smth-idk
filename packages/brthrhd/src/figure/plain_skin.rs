use super::picture::{Picture, argb};

const TONE: u32 = 0xffd6_aa88;
const TONE_SHADE: u32 = 0xffc4_9676;
const HAIR: u32 = 0xff3e_2a1e;
const TROUSERS: u32 = 0xff34_3a52;
const SHOES: u32 = 0xff26_262c;
const WHITE: u32 = 0xffff_ffff;
const EYE: u32 = 0xff28_3c6e;
const MOUTH: u32 = 0xff96_5a50;

/// Colour from a hue in degrees, at the shirt's saturation and brightness
fn shirt(hue: u32, value: f32) -> u32 {
    let part = |n: f32| {
        let k = (n + hue as f32 / 60.) % 6.;
        ((value - value * 0.55 * k.min(4. - k).clamp(0., 1.)) * 255.).round() as u32
    };
    argb(255, part(5.), part(3.), part(1.))
}

/// Someone in a plain shirt, for as long as their own skin isn't there. The same id always gets the same colour.
#[must_use]
pub fn plain_skin(id: &str) -> Picture {
    let hue = id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) % 360;
    let (cloth, cloth_dark) = (shirt(hue, 0.78), shirt(hue, 0.62));
    let mut skin = Picture::new(64, 64);
    let mut fill = |x: usize, y: usize, w: usize, h: usize, color: u32| {
        for row in y..y + h {
            skin.pixels[row * 64 + x..row * 64 + x + w].fill(color);
        }
    };
    // the unwrapped texture of a box: top and bottom, then the four sides
    let mut unwrap = |(u, v): (usize, usize), (w, h, d): (usize, usize, usize), color: u32| {
        fill(u + d, v, 2 * w, d, color);
        fill(u, v + d, 2 * (w + d), h, color);
    };
    unwrap((0, 0), (8, 8, 8), TONE);
    unwrap((16, 16), (8, 12, 4), cloth);
    unwrap((40, 16), (4, 12, 4), TONE);
    unwrap((32, 48), (4, 12, 4), TONE);
    unwrap((0, 16), (4, 12, 4), TROUSERS);
    unwrap((16, 48), (4, 12, 4), TROUSERS);
    let details = [
        // hair on top, all around, at the back and down the sides
        (8, 0, 8, 8, HAIR),
        (0, 8, 32, 2, HAIR),
        (24, 8, 8, 6, HAIR),
        (0, 10, 2, 2, HAIR),
        (22, 10, 2, 2, HAIR),
        // face
        (9, 12, 2, 1, WHITE),
        (10, 12, 1, 1, EYE),
        (13, 12, 2, 1, WHITE),
        (13, 12, 1, 1, EYE),
        (11, 14, 2, 1, TONE_SHADE),
        (10, 15, 4, 1, MOUTH),
        // hem and collar, then sleeves
        (16, 30, 24, 2, cloth_dark),
        (20, 20, 8, 1, cloth_dark),
        (40, 20, 16, 4, cloth),
        (44, 16, 4, 4, cloth),
        (32, 52, 16, 4, cloth),
        (36, 48, 4, 4, cloth),
        // shoes
        (0, 30, 16, 2, SHOES),
        (8, 16, 4, 4, SHOES),
        (16, 62, 16, 2, SHOES),
        (24, 48, 4, 4, SHOES),
    ];
    for (x, y, w, h, color) in details {
        fill(x, y, w, h, color);
    }
    skin
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_gets_a_shirt_of_their_own() {
        let (a, b) = (plain_skin("microsoft:a"), plain_skin("microsoft:b"));
        assert_ne!(a.pixels[22 * 64 + 22], b.pixels[22 * 64 + 22]);
        assert_eq!(a, plain_skin("microsoft:a"));
        assert_eq!(a.pixels[12 * 64 + 10], EYE);
        assert_eq!(shirt(0, 1.), 0xffff_7373);
        assert_eq!(shirt(120, 1.), 0xff73_ff73);
        assert_eq!(shirt(240, 1.), 0xff73_73ff);
    }
}
