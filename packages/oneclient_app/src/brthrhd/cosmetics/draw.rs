//! Draws the words, tiles and switches of the cosmetics screen over the scene.
use brthrhd::cosmetics::HACK_SECONDS;
use brthrhd::game_keys;
use skia_safe::{Color, Image};

use super::ink::*;
use super::scene::{PLACES, Place};
use super::view::{Act, Item, Level, View};
use crate::brthrhd::paint::{Painter, ease_out, linear, mix, radial, rgb, rgba, smooth};
use crate::i18n::{t, tf};

const LIT: Color = rgb(0x0b, 0x30, 0x38);

pub struct Screen<'a> {
    pub view: &'a View,
}

fn square(p: &Painter<'_>, image: &Image, middle: (f32, f32), side: f32) {
    p.image(image, middle.0 - side / 2., middle.1 - side / 2., side, side);
}

fn upper(text: &str) -> String {
    text.to_uppercase()
}

/// How a tile looks
#[derive(Clone, Copy, Default)]
struct Tile<'a> {
    icon: Option<&'a Image>,
    hover: f32,
    worn: bool,
    empty: bool,
    focus: bool,
}

impl Screen<'_> {
    fn u(&self) -> f32 {
        self.view.geo.u
    }

    fn face(&self, units: f32, weight: i32, spacing: f32) -> Face {
        self.view.face(units, weight, spacing)
    }

    fn ring(&self, p: &Painter<'_>, around: Area, cut: f32) {
        let u = self.u();
        p.stroke(&plate(around.grown(4. * u), cut * u), 1.4 * u, TEXT);
    }

    fn tile(&self, p: &Painter<'_>, r: Area, look: Tile<'_>) {
        let Tile { icon, hover, worn, empty, focus } = look;
        let u = self.u();
        let path = plate(r, 13. * u);
        if hover > 0. {
            // light spilling out from behind
            for i in (1..=4).rev() {
                p.stroke(&path, i as f32 * 3.2 * u, fade(CYAN, 0.07 * hover));
            }
        }
        let warm = if worn { rgb(0x3a, 0x26, 0x0e) } else { rgb(0x34, 0x10, 0x15) };
        let high = mix(warm, rgb(0x0d, 0x38, 0x40), hover * 0.85);
        let low = mix(rgb(0x13, 0x07, 0x0b), rgb(0x07, 0x18, 0x1e), hover * 0.85);
        p.path(&path, linear((r.x, r.y), (r.x, r.bottom()), &[(0., fade(high, 0.94)), (1., fade(low, 0.94))]));

        p.saved(|| {
            p.canvas.clip_path(&path, None, true);
            if empty {
                let hatch = fade(mix(RED, CYAN, hover), 0.13);
                let mut x = r.x - r.h;
                while x < r.right() {
                    p.line((x, r.bottom()), (x + r.h, r.y), 1.2 * u, hatch);
                    x += 9. * u;
                }
            } else {
                let glow = mix(if worn { YELLOW } else { RED }, CYAN, hover);
                let stops = [(0., fade(glow, 0.15 + 0.08 * hover)), (1., fade(RED, 0.))];
                p.rect(r.x, r.y, r.w, r.h, radial(r.middle(), r.w * 0.6, &stops));
            }
            if let Some(icon) = icon {
                square(p, icon, r.middle(), (r.w.min(r.h) - 14. * u) * (1. + 0.07 * hover));
            }
        });

        let edge = mix(if worn { YELLOW } else { rgb(0x8a, 0x2c, 0x30) }, CYAN, hover);
        let strong = if worn || hover > 0. { 1. } else { 0.85 };
        p.stroke(&path, (if worn { 1.6 } else { 1.2 } + 0.5 * hover) * u, fade(edge, strong));
        // the machined corner
        p.line((r.x - 0.6 * u, r.y), (r.x + 16. * u, r.y), 2.4 * u, edge);
        p.line((r.x, r.y - 0.6 * u), (r.x, r.y + 16. * u), 2.4 * u, edge);
        if worn {
            let (x, y) = (r.right(), r.y);
            p.shape(&[(x - 20. * u, y), (x, y), (x, y + 20. * u)], mix(YELLOW, CYAN, hover));
            let c = (x - 6.6 * u, y + 6.8 * u);
            let tick = [(c.0 - 3.2 * u, c.1 - 0.6 * u), (c.0 - 0.8 * u, c.1 + 1.9 * u), (c.0 + 3.6 * u, c.1 - 3. * u)];
            lines(p, &tick, 1.7 * u, INK);
        }
        if focus {
            self.ring(p, r, 15.);
        }
    }

    fn button(&self, p: &Painter<'_>, r: Area, text: &str, act: &Act, enabled: bool) {
        let u = self.u();
        let hover = self.view.warm(act);
        let p = &p.faded(if enabled { 1. } else { 0.45 });
        let path = plate(r, 9. * u);
        p.path(&path, fade(mix(rgb(0x2c, 0x0d, 0x12), LIT, hover), 0.92));
        p.stroke(&path, 1.3 * u, mix(RED, CYAN, hover));
        write(p, r, Side::Middle, text, self.face(16., BOLD, 0.8), mix(TEXT, CYAN, hover));
        if self.view.focused(act) {
            self.ring(p, r, 11.);
        }
    }

    fn switch(&self, p: &Painter<'_>, r: Area, text: &str, on: bool, act: &Act, enabled: bool) {
        let u = self.u();
        let hover = if enabled { self.view.warm(act) } else { 0. };
        let p = &p.faded(if enabled { 1. } else { 0.4 });
        let track = area(r.x, r.cy() - 9. * u, 38. * u, 18. * u);
        let main = mix(if on { YELLOW } else { RED_DIM }, CYAN, hover);
        let inside = if on { mix(rgb(0x4a, 0x45, 0x06), LIT, hover) } else { rgb(0x1c, 0x09, 0x0d) };
        let path = plate(track, 6. * u);
        p.path(&path, fade(inside, 0.95));
        p.stroke(&path, 1.3 * u, main);
        let knob_x = if on { track.right() - 18. * u } else { track.x + 3. * u };
        p.path(&plate(area(knob_x, track.y + 3. * u, 15. * u, 12. * u), if on { 4. * u } else { 0. }), main);
        let words = r.inset(48. * u, 0., -6. * u, 0.);
        let color = mix(if on { TEXT } else { MUTED }, CYAN, hover);
        write_as(p, words, Side::Left, text, self.face(16., SEMI, 0.4), color, false);
        if self.view.focused(act) {
            p.frame(r.x - 6. * u, r.y, r.w + 10. * u, r.h, 1.4 * u, TEXT);
        }
    }

    // ---- home ----

    fn trail_icon(&self) -> Option<&Image> {
        self.view.cards.as_ref().map(|cards| &cards.icon)
    }

    fn place(&self, p: &Painter<'_>, place: Place) {
        let (view, u) = (self.view, self.u());
        let act = Act::Open(place);
        let hover = view.warm(&act);
        let left = place.is_left();
        let shelf = view.shelf(place);
        let (block, tile) = (view.geo.block[place.at()], view.geo.home[place.at()]);
        let is_trail = place == Place::Trail;
        let worn = view.item(place, &shelf.worn).filter(|_| !is_trail);
        let o = &view.options;
        let filled = if is_trail { o.trail } else { worn.is_some() };

        // wide wings reach behind the words: keep those readable
        let dark = |a: u8| dark().with_a(a);
        let top = block.y - 5. * u;
        p.rect(tile.x, top, tile.w, tile.y - top, dark(205));
        let (from, to) = if left { (tile.x, block.x) } else { (tile.right(), block.right()) };
        let shade = linear((from, 0.), (to, 0.), &[(0., dark(205)), (0.7, dark(165)), (1., dark(0))]);
        p.rect(from.min(to), top, (to - from).abs(), tile.bottom() - top, shade);

        // heading with a rule running out to the edge
        let side = if left { Side::Right } else { Side::Left };
        let heading = self.face(17., BOLD, 2.2);
        let title = upper(&shelf.name);
        let title_w = width_of(&title, heading);
        let title_at = area(block.x, block.y - 2. * u, block.w, 20. * u);
        write(p, title_at, side, &title, heading, mix(RED, CYAN, hover));
        let rule_y = title_at.cy() + u;
        let rule = mix(LINE, CYAN, hover * 0.7);
        let (x0, x1, inwards) = if left {
            (block.right() - title_w - 12. * u, block.x, 14. * u)
        } else {
            (block.x + title_w + 12. * u, block.right(), -14. * u)
        };
        p.line((x0, rule_y), (x1, rule_y), 1.2 * u, rule);
        p.line((x1, rule_y), (x1 + inwards, rule_y), 3. * u, rule);

        let focus = view.focused(&act);
        if is_trail {
            let look = Tile { icon: self.trail_icon(), hover, worn: filled, empty: self.trail_icon().is_none(), focus };
            group(p, None, if o.trail { 1. } else { 0.55 }, |p| self.tile(p, tile, look));
        } else {
            let icon = worn.and_then(|item| item.icon.as_ref());
            self.tile(p, tile, Tile { icon, hover, worn: filled, empty: !filled, focus });
            if !filled {
                let (c, r, ink) = (tile.middle(), 9. * u, mix(RED, CYAN, hover));
                p.line((c.0 - r, c.1), (c.0 + r, c.1), 2. * u, ink);
                p.line((c.0, c.1 - r), (c.0, c.1 + r), 2. * u, ink);
            }
        }

        // what is in it
        let gap = 14. * u;
        let text = if left {
            area(block.x, tile.y, tile.x - gap - block.x, tile.h)
        } else {
            area(tile.right() + gap, tile.y, block.right() - tile.right() - gap, tile.h)
        };
        let (name, note) = match worn {
            _ if is_trail => {
                let name = match (o.trail, o.surge) {
                    (false, _) => t("brthrhd.cosmetics.off_title"),
                    (true, true) => t("brthrhd.cosmetics.trail.surge"),
                    (true, false) => t("brthrhd.cosmetics.trail.classic"),
                };
                let fast = o.trail && o.fast_only;
                let note = if fast { t("brthrhd.cosmetics.trail.note_fast") } else { t("brthrhd.cosmetics.trail.note") };
                (name, note.to_owned())
            }
            Some(item) if place == Place::Neural => {
                let key = game_keys::label(&o.hack_key);
                (item.name.as_str(), tf("brthrhd.cosmetics.hack.note", &[&key, &o.hack_seconds]))
            }
            Some(item) => (item.name.as_str(), item.kind.clone()),
            None => (t("brthrhd.cosmetics.empty_title"), tf("brthrhd.cosmetics.available", &[&shelf.items.len()])),
        };
        let ink = mix(if filled { TEXT } else { MUTED }, CYAN, hover);
        write(p, area(text.x, text.y + 7. * u, text.w, 28. * u), side, name, self.face(23., BOLD, 0.2), ink);
        let ink = if filled && note == "Cyberware" { YELLOW } else { MUTED };
        write(p, area(text.x, text.y + 35. * u, text.w, 20. * u), side, &note, self.face(15., SEMI, 0.2), ink);
        if !is_trail {
            // one pip per item that fits here, the worn one lit
            let count = shelf.items.len();
            let pip = (7. * u).min((text.w - 2. * u) / count.max(1) as f32 - 2.4 * u);
            let pitch = pip + 2.4 * u;
            let total = count as f32 * pitch - 2.4 * u;
            let x = if left { text.right() - total } else { text.x };
            if pip > 1.5 * u {
                for (n, item) in shelf.items.iter().enumerate() {
                    let lit = item.id == shelf.worn;
                    let ink = if lit { mix(YELLOW, CYAN, hover) } else { mix(RED_DIM, CYAN, hover * 0.5) };
                    p.rect(x + n as f32 * pitch, text.y + 68. * u, pip, 5. * u, ink);
                }
            }
        }
    }

    fn home(&self, p: &Painter<'_>, amount: f32) {
        let (view, u) = (self.view, self.u());
        for place in PLACES.into_iter().filter(|place| view.has(*place)) {
            let shown = ease_out((view.boot - 0.18 - place.at() as f32 * 0.06) / 0.5) * amount;
            let away = if place.is_left() { -46. } else { 46. } * u * (1. - shown);
            p.saved(|| {
                p.canvas.translate((away, 0.));
                let bounds = view.geo.block[place.at()].grown(20. * u);
                group(p, Some(bounds), shown, |p| self.place(p, place));
            });
        }

        // how many places are filled
        const REAL: [Place; 6] = [Place::Head, Place::Neural, Place::Arms, Place::Legs, Place::Back, Place::Cape];
        let filled = REAL.iter().filter(|place| !view.shelf(**place).worn.is_empty()).count();
        let bar = view.geo.bar;
        let p = &p.faded(ease_out((view.boot - 0.3) / 0.6) * amount);
        let gap = 5. * u;
        let part = (bar.h - (REAL.len() - 1) as f32 * gap) / REAL.len() as f32;
        for i in 0..REAL.len() {
            let r = area(bar.x, bar.bottom() - (i + 1) as f32 * part - i as f32 * gap, bar.w, part);
            if i < filled {
                let glow = r.inset(-3. * u, -2. * u, -3. * u, -2. * u);
                p.rect(glow.x, glow.y, glow.w, glow.h, fade(YELLOW, 0.12));
                p.rect(r.x, r.y, r.w, r.h, YELLOW);
            } else {
                p.rect(r.x, r.y, r.w, r.h, rgba(0x1c, 0x09, 0x0d, 200));
                p.frame(r.x, r.y, r.w, r.h, 1.2 * u, LINE);
            }
        }
        let at = area(bar.x, bar.bottom() + 6. * u, 60. * u, 26. * u);
        let ink = if filled > 0 { YELLOW } else { MUTED };
        write(p, at, Side::Left, &format!("{filled}/{}", REAL.len()), self.face(20., BOLD, 0.), ink);
    }

    // ---- a place, open ----

    fn panel(&self, p: &Painter<'_>, amount: f32) {
        let (view, u) = (self.view, self.u());
        let place = view.last;
        let shelf = view.shelf(place);
        let panel = view.geo.panel;
        p.saved(|| {
            p.canvas.translate(((1. - ease_out(amount)) * 90. * u, 0.));
            group(p, Some(panel.grown(24. * u)), smooth(amount), |p| {
                let title = area(panel.x, panel.y - 12. * u, panel.w, 48. * u);
                write(p, title, Side::Left, &upper(&shelf.name), self.face(42., BOLD, 1.5), RED);
                let small = self.face(17., SEMI, 0.2);
                let under = area(panel.x + u, panel.y + 34. * u, panel.w - 120. * u, 22. * u);
                write(p, under, Side::Left, &shelf.caption, small, MUTED);
                if place != Place::Trail {
                    let count = shelf.items.len();
                    let text = if count == 1 {
                        t("brthrhd.cosmetics.item").to_owned()
                    } else {
                        tf("brthrhd.cosmetics.items", &[&count])
                    };
                    let at = area(panel.right() - 134. * u, under.y, 120. * u, under.h);
                    write(p, at, Side::Right, &text, small, MUTED);
                }
                let rule = panel.y + 63. * u;
                p.line((panel.x, rule), (panel.right(), rule), 1.2 * u, RED_DIM);
                p.line((panel.x, rule), (panel.x + 54. * u, rule), 3. * u, RED);
                if place == Place::Trail {
                    self.trail(p);
                } else {
                    self.items(p, place, amount);
                    if place == Place::Neural {
                        self.hacks(p);
                    }
                    self.details(p, place);
                }
            });
        });
        // the other places
        p.saved(|| {
            p.canvas.translate((-(1. - ease_out(amount)) * 60. * u, 0.));
            let tabs = area(0., 0., view.geo.tabs[0].right() + 12. * u, view.size.1);
            group(p, Some(tabs), smooth(amount), |p| {
                PLACES.into_iter().filter(|place| view.has(*place)).for_each(|place| self.tab(p, place));
            });
        });
    }

    fn tab(&self, p: &Painter<'_>, place: Place) {
        let (view, u) = (self.view, self.u());
        let act = Act::Open(place);
        let r = view.geo.tabs[place.at()];
        let open = place == view.last;
        let hover = if open { 0. } else { view.warm(&act) };
        let from = if open {
            rgba(0x55, 0x16, 0x1b, 240)
        } else {
            mix(rgba(0x24, 0x0b, 0x10, 225), rgba(0x0b, 0x30, 0x38, 235), hover)
        };
        let path = plate(r, 9. * u);
        p.path(&path, linear((r.x, 0.), (r.right(), 0.), &[(0., from), (1., rgba(0x14, 0x07, 0x0b, 225))]));
        p.stroke(&path, if open { 1.6 } else { 1.2 } * u, if open { RED } else { mix(LINE, CYAN, hover) });
        if open {
            p.rect(r.x - 5. * u, r.y, 3. * u, r.h, RED);
        }
        let shelf = view.shelf(place);
        let icon = if place == Place::Trail {
            self.trail_icon()
        } else {
            view.item(place, &shelf.worn).and_then(|item| item.icon.as_ref())
        };
        if let Some(icon) = icon {
            let off = place == Place::Trail && !view.options.trail;
            square(&p.faded(if off { 0.5 } else { 1. }), icon, r.middle(), r.h - 10. * u);
        } else {
            let at = r.inset(4. * u, 0., 4. * u, 0.);
            write(p, at, Side::Middle, &upper(&shelf.name), self.face(14., BOLD, 0.8), mix(MUTED, CYAN, hover));
        }
        if view.focused(&act) {
            self.ring(p, r, 11.);
        }
    }

    fn cell(&self, p: &Painter<'_>, r: Area, item: Option<&Item>, act: &Act, worn: bool) {
        let u = self.u();
        let hover = if self.view.place.is_some() { self.view.warm(act) } else { 0. };
        let look = Tile { icon: None, hover, worn, empty: item.is_none(), focus: self.view.focused(act) };
        self.tile(p, r, look);
        let picture = area(r.x, r.y + 2. * u, r.w, r.h - 24. * u);
        let name = if let Some(item) = item {
            let side = picture.w.min(picture.h + 8. * u) - 22. * u;
            if let Some(icon) = &item.icon {
                square(p, icon, picture.middle(), side * (1. + 0.08 * hover));
            }
            if item.own && !worn {
                p.rect(r.right() - 11. * u, r.y + 5. * u, 6. * u, 6. * u, mix(RED, CYAN, hover));
            }
            &item.name
        } else {
            let (c, ink) = (picture.middle(), mix(if worn { YELLOW } else { RED }, CYAN, hover));
            if *act == Act::DrawCape {
                p.line((c.0 - 13. * u, c.1), (c.0 + 13. * u, c.1), 2.6 * u, ink);
                p.line((c.0, c.1 - 13. * u), (c.0, c.1 + 13. * u), 2.6 * u, ink);
                t("brthrhd.cosmetics.draw_cape")
            } else {
                p.ring(c, 14. * u, 14. * u, 2.2 * u, ink);
                p.line((c.0 - 10. * u, c.1 + 10. * u), (c.0 + 10. * u, c.1 - 10. * u), 2.2 * u, ink);
                t("brthrhd.cosmetics.nothing")
            }
        };
        let label = area(r.x + 7. * u, r.bottom() - 25. * u, r.w - 20. * u, 20. * u);
        write(p, label, Side::Left, name, self.face(15., SEMI, 0.), mix(if worn { YELLOW } else { TEXT }, CYAN, hover));
    }

    fn items(&self, p: &Painter<'_>, place: Place, amount: f32) {
        let (view, u) = (self.view, self.u());
        let shelf = view.shelf(place);
        let grid = view.geo.grid;
        let extra = usize::from(place == Place::Cape);
        p.saved(|| {
            p.canvas.clip_rect(grid.inset(-6. * u, -6. * u, -6. * u, -4. * u).rect(), None, true);
            for i in 0..view.cells() {
                let r = view.cell(i);
                if r.bottom() < grid.y - 10. * u || r.y > grid.bottom() + 10. * u {
                    continue;
                }
                let (column, row) = ((i % view.geo.columns) as f32, (i / view.geo.columns) as f32);
                let shown = ease_out(view.swap * 2.2 - column * 0.1 - row * 0.14);
                let item = i.checked_sub(1 + extra).and_then(|at| shelf.items.get(at));
                let act = match item {
                    Some(item) => Act::Equip(item.id.clone()),
                    None if i == 0 => Act::Equip(String::new()),
                    None => Act::DrawCape,
                };
                let worn = matches!(&act, Act::Equip(id) if *id == shelf.worn);
                p.saved(|| {
                    p.canvas.translate((0., 16. * u * (1. - shown)));
                    group(p, Some(r.grown(8. * u)), shown, |p| self.cell(p, r, item, &act, worn));
                });
            }
        });
        let most = view.max_scroll();
        if most > 0. {
            let track = grid.h;
            let thumb = (track * track / view.geo.content).max(24. * u);
            let x = grid.right() + 9. * u;
            p.rect(x, grid.y, 3. * u, track, LINE);
            let ink = if view.dragging_bar { CYAN } else { RED };
            p.rect(x - u, grid.y + (track - thumb) * view.scroll / most, 5. * u, thumb, ink);
            // there is more below
            if view.scroll < most - 2. {
                let (top, bottom) = (grid.bottom() - 26. * u, grid.bottom() + 4. * u);
                let deep = rgb(0x0d, 0x04, 0x07);
                let shade = [(0., deep.with_a(0)), (1., deep.with_a((215. * smooth(amount)) as u8))];
                p.rect(grid.x - 6. * u, top, grid.w + 12. * u, bottom - top, linear((0., top), (0., bottom), &shade));
            }
        }
    }

    fn details(&self, p: &Painter<'_>, place: Place) {
        let (view, u) = (self.view, self.u());
        let shelf = view.shelf(place);
        let pointed = view.trying();
        // the one pointed at, else the one worn
        let item = view.item(place, pointed.unwrap_or(&shelf.worn));
        let worn = item.is_some_and(|item| item.id == shelf.worn);
        let r = view.geo.details;
        let (side, line) = match (item.is_some(), worn) {
            (_, true) => (YELLOW, mix(LINE, YELLOW, 0.45)),
            (true, false) => (CYAN, mix(LINE, CYAN, 0.45)),
            (false, false) => (RED_DIM, LINE),
        };
        let path = plate(r, 14. * u);
        let stops = [(0., rgba(0x2a, 0x0c, 0x11, 235)), (1., rgba(0x12, 0x06, 0x0a, 235))];
        p.path(&path, linear((r.x, r.y), (r.right(), r.bottom()), &stops));
        p.stroke(&path, 1.2 * u, line);
        p.rect(r.x, r.y, 3. * u, r.h, side);

        let inside = r.inset(18. * u, 12. * u, 18. * u, 14. * u);
        let Some(item) = item else {
            let at = area(inside.x, inside.y, inside.w, 30. * u);
            write(p, at, Side::Left, t("brthrhd.cosmetics.nothing_worn"), self.face(25., BOLD, 0.), MUTED);
            let at = area(inside.x, inside.y + 34. * u, inside.w, 60. * u);
            write_block(p, at, t("brthrhd.cosmetics.try"), self.face(17., MEDIUM, 0.), MUTED);
            return;
        };
        let big = self.face(27., BOLD, 0.2);
        let name_w = width_of(&item.name, big).min(inside.w * 0.6);
        write(p, area(inside.x, inside.y - 2. * u, name_w, 32. * u), Side::Left, &item.name, big, TEXT);
        let small = self.face(14., BOLD, 0.9);
        let chip = |x: f32, y: f32, text: &str, ink: Color, solid: bool| {
            let at = area(x, y, width_of(text, small) + 14. * u, 20. * u);
            let path = plate(at, 5. * u);
            if solid {
                p.path(&path, ink);
            }
            p.stroke(&path, 1.1 * u, ink);
            write_as(p, at, Side::Middle, text, small, if solid { INK } else { ink }, false);
            at.w + 7. * u
        };
        let cyber = item.kind == "Cyberware";
        let ink = if cyber { YELLOW } else { RED };
        chip(inside.x + name_w + 12. * u, inside.y + 5. * u, &upper(&item.kind), ink, cyber);
        let about = area(inside.x, inside.y + 33. * u, inside.w, 46. * u);
        write_block(p, about, &item.about, self.face(17., MEDIUM, 0.), rgb(0xe3, 0xc4, 0xbe));

        let mut x = inside.x;
        let limit = r.right() - if item.own && worn { 330. } else { 146. } * u;
        for trait_ in item.traits.iter().map(|text| upper(text)) {
            if x + width_of(&trait_, small) + 14. * u > limit {
                break;
            }
            x += chip(x, inside.bottom() - 22. * u, &trait_, rgb(0xc8, 0x8d, 0x86), false);
        }
        if worn && pointed.is_none() {
            for hot in &view.hots {
                let text = match hot.act {
                    Act::Unequip => t("brthrhd.cosmetics.unequip"),
                    Act::EditCape(_) => t("brthrhd.cosmetics.edit"),
                    Act::DeleteCape(_) => t("brthrhd.cosmetics.delete"),
                    _ => continue,
                };
                self.button(p, hot.area, &upper(text), &hot.act, true);
            }
        } else {
            let at = area(r.right() - 180. * u, r.bottom() - 48. * u, 162. * u, 32. * u);
            let text = match (worn, view.keys) {
                (true, _) => t("brthrhd.cosmetics.equipped"),
                (false, true) => t("brthrhd.cosmetics.enter_to_equip"),
                (false, false) => t("brthrhd.cosmetics.click_to_equip"),
            };
            write(p, at, Side::Right, &upper(text), self.face(16., BOLD, 1.), if worn { YELLOW } else { CYAN });
        }
    }

    fn trail(&self, p: &Painter<'_>) {
        let (view, u) = (self.view, self.u());
        let (g, o) = (&view.geo, &view.options);
        self.switch(p, g.trail_on, t("brthrhd.cosmetics.trail.leave"), o.trail, &Act::TrailOn, true);
        let card = |p: &Painter<'_>, r: Area, act: &Act, picture: Option<&Image>, name: &str, note: &str, on: bool| {
            let hover = if o.trail { view.warm(act) } else { 0. };
            self.tile(p, r, Tile { icon: None, hover, worn: on, empty: false, focus: view.focused(act) });
            p.saved(|| {
                p.canvas.clip_path(&plate(r.grown(-1.), 13. * u), None, true);
                if let Some(picture) = picture {
                    p.image(picture, r.x + 2. * u, r.y + 2. * u, r.w - 4. * u, r.h - 44. * u);
                }
            });
            let at = area(r.x + 12. * u, r.bottom() - 46. * u, r.w - 24. * u, 24. * u);
            write(p, at, Side::Left, name, self.face(20., BOLD, 0.), mix(if on { YELLOW } else { TEXT }, CYAN, hover));
            let at = area(r.x + 12. * u, r.bottom() - 25. * u, r.w - 34. * u, 18. * u);
            write(p, at, Side::Left, note, self.face(14., SEMI, 0.), MUTED);
        };
        group(p, None, if o.trail { 1. } else { 0.4 }, |p| {
            let heading = area(g.trail_classic.x, g.trail_classic.y - 25. * u, 200. * u, 20. * u);
            write(p, heading, Side::Left, &upper(t("brthrhd.cosmetics.trail.style")), self.face(15., BOLD, 2.), RED);
            let cards = view.cards.as_ref();
            let (name, note) = (t("brthrhd.cosmetics.trail.classic"), t("brthrhd.cosmetics.trail.classic_note"));
            card(p, g.trail_classic, &Act::TrailClassic, cards.map(|c| &c.classic), name, note, !o.surge);
            let (name, note) = (t("brthrhd.cosmetics.trail.surge"), t("brthrhd.cosmetics.trail.surge_note"));
            card(p, g.trail_surge, &Act::TrailSurge, cards.map(|c| &c.surge), name, note, o.surge);
        });
        self.switch(p, g.trail_fast, t("brthrhd.cosmetics.trail.fast"), o.fast_only, &Act::TrailFast, o.trail);
    }

    fn hacks(&self, p: &Painter<'_>) {
        let (view, u) = (self.view, self.u());
        let (g, o) = (&view.geo, &view.options);
        let label = self.face(17., SEMI, 0.3);
        if g.hacks.h > 0. {
            let heading = self.face(15., BOLD, 2.);
            let title = upper(t("brthrhd.cosmetics.hack.title"));
            write(p, g.hacks, Side::Left, &title, heading, RED);
            let y = g.hacks.cy() + u;
            p.line((g.hacks.x + width_of(&title, heading) + 12. * u, y), (g.hacks.right(), y), 1.2 * u, LINE);
        }

        // the key: a cap that lights up while it waits for a new one
        let r = g.hack_button;
        let at = area(g.hack_key.x, g.hack_key.y, r.x - 10. * u - g.hack_key.x, g.hack_key.h);
        write(p, at, Side::Left, t("brthrhd.cosmetics.hack.key"), label, TEXT);
        let hover = view.warm(&Act::HackKey);
        let beat = if view.animated { 0.5 + 0.5 * (view.time * 5.).sin() } else { 1. };
        let path = plate(r, 8. * u);
        if view.listening {
            for i in (1..=3).rev() {
                p.stroke(&path, i as f32 * 3. * u, fade(CYAN, 0.10 * beat));
            }
        }
        let inside = if view.listening { LIT } else { mix(rgb(0x2a, 0x20, 0x08), LIT, hover) };
        p.path(&path, fade(inside, 0.95));
        p.stroke(&path, 1.3 * u, if view.listening { CYAN } else { mix(YELLOW, CYAN, hover) });
        let (text, ink) = if view.listening {
            (upper(t("brthrhd.cosmetics.hack.waiting")), fade(CYAN, 0.55 + 0.45 * beat))
        } else {
            (upper(&game_keys::label(&o.hack_key)), mix(YELLOW, CYAN, hover))
        };
        write(p, r.inset(8. * u, 0., 8. * u, 0.), Side::Middle, &text, self.face(17., BOLD, 0.8), ink);
        if view.focused(&Act::HackKey) {
            self.ring(p, r, 10.);
        }

        // how long
        if let Some(first) = g.hack_times.first() {
            let at = area(g.panel.x, first.y, first.x - 10. * u - g.panel.x, first.h);
            write(p, at, Side::Left, t("brthrhd.cosmetics.hack.how_long"), label, TEXT);
        }
        for (i, (c, seconds)) in g.hack_times.iter().zip(HACK_SECONDS).enumerate() {
            let act = Act::HackTime(i);
            let (on, warm) = (seconds == o.hack_seconds, view.warm(&act));
            let path = plate(*c, 7. * u);
            let inside = if on { mix(YELLOW, CYAN, warm) } else { fade(mix(rgb(0x24, 0x0c, 0x11), LIT, warm), 0.95) };
            p.path(&path, inside);
            p.stroke(&path, 1.2 * u, mix(if on { YELLOW } else { RED_DIM }, CYAN, warm));
            let ink = if on { INK } else { mix(TEXT, CYAN, warm) };
            write(p, *c, Side::Middle, &seconds.to_string(), self.face(17., BOLD, 0.), ink);
            if view.focused(&act) {
                self.ring(p, *c, 9.);
            }
        }
        self.switch(p, g.hack_readout, t("brthrhd.cosmetics.hack.readout"), o.hack_readout, &Act::HackReadout, true);
        self.switch(p, g.hack_sound, t("brthrhd.cosmetics.hack.sound"), o.hack_sound, &Act::HackSound, true);
        self.switch(p, g.hack_allow, t("brthrhd.cosmetics.hack.allow"), o.allow_hacks, &Act::HackAllow, true);
    }

    // ---- around the edges ----

    fn edges(&self, p: &Painter<'_>, amount: f32) {
        let (view, u) = (self.view, self.u());
        let ((w, h), margin) = (view.size, 36. * u);
        let (g, o) = (&view.geo, &view.options);
        let p = &p.faded(smooth(amount));
        let open = smooth(view.open);
        if open < 1. {
            let p = &p.faded(1. - open);
            let title = upper(t("brthrhd.cosmetics.title"));
            write(p, area(margin, 14. * u, w * 0.5, 44. * u), Side::Left, &title, self.face(38., BOLD, 3.), RED);
            let at = area(margin + u, 56. * u, w * 0.41 - margin, 22. * u); // as far as the figure
            write(p, at, Side::Left, t("brthrhd.cosmetics.caption"), self.face(17., SEMI, 0.2), MUTED);
        }
        if open > 0. {
            let p = &p.faded(open);
            self.button(p, g.back, "", &Act::Home, true);
            let ink = mix(TEXT, CYAN, view.warm(&Act::Home));
            let c = (g.back.x + 20. * u, g.back.cy());
            lines(p, &[(c.0 + 4. * u, c.1 - 6. * u), (c.0 - 3. * u, c.1), (c.0 + 4. * u, c.1 + 6. * u)], 2.2 * u, ink);
            let at = g.back.inset(30. * u, 0., 6. * u, 0.);
            write(p, at, Side::Middle, &upper(t("brthrhd.cosmetics.back")), self.face(16., BOLD, 0.8), ink);
        }
        self.button(p, g.extras, &upper(t("brthrhd.cosmetics.extras")), &Act::Extras, view.extras);

        let line = h - 57. * u;
        p.line((margin, line), (w - margin, line), 1.2 * u, LINE);
        self.switch(p, g.in_game, t("brthrhd.cosmetics.in_game"), o.in_game, &Act::InGame, true);
        self.switch(p, g.show_others, t("brthrhd.cosmetics.show_others"), o.show_others, &Act::ShowOthers, true);
        for (i, (status, r)) in view.statuses.iter().zip(&g.status).enumerate() {
            let act = Act::Status(i);
            let ink = match status.level {
                Level::Good => GREEN,
                Level::Warn => YELLOW,
                Level::Bad => RED,
                Level::Off => RED_DIM,
            };
            let c = (r.x + 7. * u, r.cy());
            p.ellipse(c, 7. * u, 7. * u, fade(ink, 0.25));
            p.ellipse(c, 3.6 * u, 3.6 * u, ink);
            if g.status_words {
                let at = r.inset(20. * u, 0., -6. * u, 0.);
                let ink = mix(MUTED, CYAN, view.warm(&act));
                write_as(p, at, Side::Left, &status.title, self.face(14., SEMI, 0.6), ink, false);
            }
            if view.focused(&act) {
                p.frame(r.x - 6. * u, r.y, r.w + 10. * u, r.h, 1.4 * u, TEXT);
            }
        }
    }

    fn tip(&self, p: &Painter<'_>) {
        let (view, u) = (self.view, self.u());
        let Some(hot) = view.pointed().filter(|hot| !hot.tip.is_empty() && !view.is_dragging()) else {
            return;
        };
        let quick = matches!(hot.act, Act::Open(_));
        let amount = smooth((view.hover_time - if quick { 0.05 } else { 0.3 }) / 0.14);
        if amount <= 0. {
            return;
        }
        let face = self.face(16., SEMI, 0.1);
        let text = block_size(&hot.tip, face, 320. * u);
        let size = (text.0 + 26. * u, text.1 + 18. * u);
        let (x, y) = if quick {
            (hot.area.right() + 10. * u, hot.area.cy() - size.1 / 2.)
        } else if hot.area.cy() > view.size.1 / 2. {
            (hot.area.x, hot.area.y - size.1 - 10. * u)
        } else {
            (hot.area.x, hot.area.bottom() + 10. * u)
        };
        let x = x.min(view.size.0 - 12. * u - size.0).max(12. * u);
        let r = area(x, y, size.0, size.1);
        let p = &p.faded(amount);
        let path = plate(r, 9. * u);
        p.path(&path, rgba(0x08, 0x16, 0x1b, 246));
        p.stroke(&path, 1.2 * u, CYAN);
        // a hair wider than it was measured, or the last word goes to a line of its own
        write_block(p, area(r.x + 13. * u, r.y + 8. * u, text.0 + 1., text.1), &hot.tip, face, rgb(0xd6, 0xfb, 0xff));
    }

    pub fn paint(&self, p: &Painter<'_>) {
        let view = self.view;
        let home = (1. - view.open * 1.8).clamp(0., 1.);
        let panel = ((view.open - 0.25) / 0.75).clamp(0., 1.);
        if home > 0. {
            self.home(p, home);
        }
        if panel > 0. {
            self.panel(p, panel);
        }
        self.edges(p, view.boot * 2.4);
        self.tip(p);

        // a bright line rolling down as the screen comes up
        let ((w, h), u) = (view.size, self.u());
        if view.animated && view.boot < 0.7 {
            let y = h * smooth(view.boot / 0.7);
            let from = y - 90. * u;
            let light = fade(RED, 0.20 * (1. - view.boot / 0.7));
            p.rect(0., from, w, 90. * u, linear((0., from), (0., y), &[(0., fade(RED, 0.)), (1., light)]));
        }
        // scan lines over everything, on whole pixels
        let thick = view.density.round().max(1.) / view.density;
        let mut y = 0.;
        let mut path = skia_safe::PathBuilder::new();
        while y < h {
            path.add_rect(area(0., y, w, thick).rect(), None, None);
            y += 3. * thick;
        }
        let mut dark = p.paint(rgba(0, 0, 0, 26));
        dark.set_anti_alias(false);
        p.canvas.draw_path(&path.detach(), &dark);
    }
}

