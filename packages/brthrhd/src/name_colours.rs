//! The colours a name can have in game: "ff5e62-ff9966~", "rainbow". The mod and the party server read the same form.

pub type Rgb = [u8; 3];

/// Once round, in milliseconds
pub const ROUND_MS: u64 = 3000;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Look {
    pub rainbow: bool,
    pub moves: bool,
    /// Up to three
    pub colours: Vec<Rgb>,
}

impl Look {
    #[must_use]
    pub fn plain(&self) -> bool {
        !self.rainbow && self.colours.is_empty()
    }
}

impl std::fmt::Display for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.rainbow {
            f.write_str("rainbow")?;
        } else {
            f.write_str(&self.colours.iter().map(|c| hex(*c)).collect::<Vec<_>>().join("-"))?;
        }
        if self.moves && (self.rainbow || self.colours.len() > 1) {
            f.write_str("~")?;
        }
        Ok(())
    }
}

#[must_use]
pub fn hex(c: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[must_use]
pub fn from_hex(text: &str) -> Option<Rgb> {
    let ok = text.len() == 6 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let part = |i: usize| u8::from_str_radix(&text[i..i + 2], 16).ok();
    ok.then(|| Some([part(0)?, part(2)?, part(4)?])).flatten()
}

/// Plain for anything that isn't a look
#[must_use]
pub fn parse(text: &str) -> Look {
    let (body, moves) = text.strip_suffix('~').map_or((text, false), |body| (body, true));
    if body == "rainbow" {
        return Look { rainbow: true, moves, colours: Vec::new() };
    }
    let colours: Option<Vec<Rgb>> = body.split('-').map(from_hex).collect();
    match colours {
        Some(colours) if colours.len() <= 3 => Look { rainbow: false, moves, colours },
        _ => Look::default(),
    }
}

fn hue(turn: f64) -> Rgb {
    let h = (turn - turn.floor()) * 6.0;
    // not all the way to the pure colours, which are hard to read
    let part = |n: f64| {
        let k = (n + h) % 6.0;
        (255.0 * 0.65f64.mul_add(-k.min(4.0 - k).clamp(0.0, 1.0), 1.0)).round() as u8
    };
    [part(5.0), part(3.0), part(1.0)]
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8)
}

/// One colour for each of that many letters, `ms` into the movement
#[must_use]
pub fn letters(look: &Look, count: usize, ms: u64) -> Vec<Rgb> {
    let shift = if look.moves { (ms % ROUND_MS) as f64 / ROUND_MS as f64 } else { 0.0 };
    (0..count)
        .map(|i| {
            let mut at = i as f64 / count.saturating_sub(1).max(1) as f64;
            if look.rainbow {
                return hue(0.8f64.mul_add(at, -shift));
            }
            let Some(last) = look.colours.len().checked_sub(1) else {
                return [255; 3];
            };
            if look.moves {
                // there and back again, so that it has no seam
                let round = at / 2.0 - shift;
                let round = round - round.floor();
                at = if round < 0.5 { round * 2.0 } else { 2.0 - round * 2.0 };
            }
            let place = at * last as f64;
            let from = (place as usize).min(last.saturating_sub(1));
            mix(look.colours[from], look.colours[(from + 1).min(last)], place - from as f64)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cosmetics mod reads the same texts and must come to the same colours
    #[test]
    fn name_colours() {
        const WHITE: Rgb = [255; 3];
        const RED: Rgb = [255, 0, 0];
        const BLUE: Rgb = [0, 0, 255];
        for text in ["", "rainbow", "rainbow~", "ff8800", "ff0000-0000ff", "ff0000-00ff00-0000ff~"] {
            assert_eq!(parse(text).to_string(), text);
        }
        for text in ["red", "ff8800-", "~", "FF8800", "ff0000-00ff00-0000ff-ffffff", "ff8800\n"] {
            assert!(parse(text).plain(), "{text}");
        }
        // one colour has nowhere to move
        assert_eq!(parse("ff8800~").to_string(), "ff8800");
        assert_eq!(letters(&parse(""), 2, 0), [WHITE, WHITE]);
        assert_eq!(letters(&parse("ff0000-0000ff"), 3, 0), [RED, [128, 0, 128], BLUE]);
        assert_eq!(letters(&parse("ff0000-00ff00-0000ff"), 3, 0), [RED, [0, 255, 0], BLUE]);
        assert_eq!(letters(&parse("ff0000-0000ff"), 1, 0), [RED]);
        // moving ones come round to where they began
        let moving = parse("ff0000-0000ff~");
        assert_eq!(letters(&moving, 5, 0), letters(&moving, 5, 3000));
        assert_eq!(letters(&moving, 2, 1500), [BLUE, RED]);
        assert_eq!(letters(&parse("rainbow"), 1, 0), [[255, 89, 89]]);
    }
}
