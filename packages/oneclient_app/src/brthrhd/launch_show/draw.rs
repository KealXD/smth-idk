//! Draws a launch sequence: the four machines, the read-outs around them and the emblem at the end
use std::f32::consts::{PI, TAU};

use skia_safe::canvas::PointMode;
use skia_safe::{Canvas, Color, Image, PathBuilder, PathEffect, Point, surfaces};

use super::show::{BLAST, Show, Stage, Style, ease_in_out, lerp};
use super::strike::{self, Ground};
use crate::brthrhd::letters::{Area, Face, Hand, Side, area, fade, width_of, write};
use crate::brthrhd::paint::{Dice, Fill, Painter, ease_out, linear, mix, radial, ramp, rgb, rgba, round_about};

const ALARM: Color = rgb(255, 70, 60);
const WINDOW: Color = rgb(255, 226, 160);
const BOLD: i32 = 700;

/// Everything a part of the picture needs to know
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub p: Painter<'a>,
    pub show: &'a Show,
    pub w: f32,
    pub h: f32,
    /// How large everything is, 1 in a window of 1280x800
    pub u: f32,
    /// Milliseconds in this stage
    pub into: f32,
    /// The colour of the read-outs, red once it's called off
    pub hud: Color,
}

/// A point `r` away from another
fn around(c: (f32, f32), r: f32, angle: f32) -> (f32, f32) {
    (c.0 + r * angle.cos(), c.1 + r * angle.sin())
}

/// The corners of a box
pub fn corners(p: &Painter<'_>, c: (f32, f32), half: (f32, f32), arm: f32, width: f32, ink: Color) {
    for (sx, sy) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
        let k = (c.0 + sx * half.0, c.1 + sy * half.1);
        p.line(k, (k.0 - sx * arm, k.1), width, ink);
        p.line(k, (k.0, k.1 - sy * arm), width, ink);
    }
}

/// `show` on a canvas of this size
pub fn paint(canvas: &Canvas, size: (f32, f32), show: &Show, ground: &mut Ground) {
    let opacity = show.opacity();
    if opacity <= 0. {
        return;
    }
    let (w, h) = size;
    let u = (w / 1280.).min(h / 800.).max(0.6);
    let into = show.into_stage();
    let hud = match show.stage {
        Stage::Abort => mix(show.livery.hud, ALARM, into / 300.),
        _ => show.livery.hud,
    };
    let s = Scene { p: Painter::new(canvas), show, w, h, u, into, hud };
    canvas.save();
    canvas.clip_rect(area(0., 0., w, h).rect(), None, false);
    canvas.save_layer_alpha_f(None, opacity);
    s.p.rect(0., 0., w, h, rgb(4, 6, 10));

    canvas.save();
    let shake = s.shake() * u;
    if shake > 0.05 {
        let mut dice = Dice::new(show.now as u32);
        canvas.translate((dice.between(-0.5, 0.5) * shake, dice.between(-0.5, 0.5) * shake));
    }
    let finale = show.stage == Stage::Finale;
    match show.style {
        Style::Jet => {
            s.heat();
            s.runway();
            s.jet();
        }
        Style::Cannon => {
            s.heat();
            s.warp();
            s.cannon();
        }
        Style::Elevator => s.elevator(),
        Style::Strike => strike::paint(&s, ground),
    }
    s.read_outs();
    if finale {
        match show.style {
            Style::Jet => s.finale(s.middle(), into, "CLEARED FOR TAKEOFF"),
            Style::Cannon => s.finale(s.middle(), into, "STELLAR CANNON  //  FIRE"),
            Style::Elevator => s.finale(s.station(), into, "DOCKING COMPLETE"),
            // the emblem comes up once the blast has had its moment
            Style::Strike if into > BLAST as f32 => {
                s.finale(s.middle(), into - BLAST as f32, "ORBITAL STRIKE  //  IMPACT");
            }
            Style::Strike => {}
        }
    }
    canvas.restore();

    s.glass();
    canvas.restore();
    canvas.restore();
}

impl Scene<'_> {
    fn middle(&self) -> (f32, f32) {
        (self.w * 0.5, self.h * 0.47)
    }

    fn radius(&self) -> f32 {
        (self.w * 0.19).min(self.h * 0.29)
    }

    /// The hub of the elevator's station
    fn station(&self) -> (f32, f32) {
        (self.w * 0.5, self.h * 0.3)
    }

    const fn finale_on(&self) -> bool {
        matches!(self.show.stage, Stage::Finale)
    }

    /// All of the screen, and a bit more for when it shakes
    pub fn fill(&self, fill: impl Into<Fill>) {
        self.p.rect(-20., -20., self.w + 40., self.h + 40., fill);
    }

    pub fn mono(&self, at: Area, side: Side, text: &str, size: f32, bold: bool, ink: Color) {
        write(&self.p, at, side, text, self.face(size, bold), ink);
    }

    fn face(&self, size: f32, bold: bool) -> Face {
        Face { hand: Hand::Mono, size: (size * self.u).max(8.), weight: if bold { BOLD } else { 400 }, spacing: 0. }
    }

    /// Marks around a circle, every `nth` one longer
    pub fn ticks(&self, c: (f32, f32), r: f32, count: usize, nth: usize, turn: f32, (long, short): (f32, f32)) {
        for i in 0..count {
            let a = turn + i as f32 * TAU / count as f32;
            let (length, width, light) = if i % nth == 0 { (long, 1.6, 0.72) } else { (short, 1., 0.35) };
            self.p.line(around(c, r, a), around(c, r + length, a), width, fade(self.hud, light));
        }
    }

    pub fn dashed_ring(&self, c: (f32, f32), r: f32, width: f32, ink: Color) {
        let mut pen = self.p.pen(ink, width);
        pen.set_path_effect(PathEffect::dash(&[4., 3.], 0.));
        self.p.canvas.draw_circle(c, r, &pen);
    }

    fn picture(&self, c: (f32, f32), side: f32, opacity: f32) {
        if let Some(emblem) = &self.show.livery.emblem {
            self.p.faded(opacity).image(emblem, c.0 - side / 2., c.1 - side / 2., side, side);
        }
    }

    /// How much of the emblem is still in its place, before it comes up at the end
    fn still_there(&self) -> f32 {
        if self.finale_on() { 1. - ease_out((self.into - 200.) / 600.) } else { 1. }
    }

    /// The machine rumbles harder as it gets up to speed, and kicks at the end.
    fn shake(&self) -> f32 {
        let (spool, into, finale) = (self.show.spool, self.into, self.finale_on());
        match self.show.style {
            Style::Jet => spool * spool * 2.2 + if finale { 7. * (-into / 500.).exp() + 2. } else { 0. },
            Style::Cannon => spool * spool * 1.4 + if finale { 10. * (-into / 350.).exp() + 1. } else { 0. },
            Style::Strike => spool * 0.5 + if finale && into > 250. { 13. * (-(into - 250.) / 380.).exp() } else { 0. },
            Style::Elevator => {
                spool * 0.8 + if finale { 4. * (-((into - 900.) / 200.).powi(2)).exp() } else { 0. }
            }
        }
    }

    fn heat(&self) {
        let (c, r, flame) = (self.middle(), self.radius() * 3.2, self.show.livery.flame);
        let mut heat = 0.12 + 0.6 * self.show.spool.powi(2);
        if self.finale_on() {
            heat += 0.4 * ease_out(self.into / 400.);
        }
        let stops = [(0., fade(flame, heat * 0.55)), (0.4, fade(flame, heat * 0.18)), (1., fade(flame, 0.))];
        self.fill(radial(c, r, &stops));
    }

    /// Lines of a screen, and dark corners
    fn glass(&self) {
        let lines: Vec<Point> = (0..(self.h / 3.) as i32 + 1)
            .flat_map(|i| [Point::new(0., i as f32 * 3. + 0.5), Point::new(self.w, i as f32 * 3. + 0.5)])
            .collect();
        self.p.canvas.draw_points(PointMode::Lines, &lines, &self.p.pen(rgba(0, 0, 0, 28), 1.));
        let far = self.w.max(self.h) * 0.72;
        let dark = [(0.6, rgba(0, 0, 0, 0)), (1., rgba(0, 0, 0, 200))];
        self.p.rect(0., 0., self.w, self.h, radial((self.w / 2., self.h / 2.), far, &dark));
    }

    // ------------------------------------------------------------------------------------------------ jet

    fn runway(&self) {
        let (p, w, h, ink) = (&self.p, self.w, self.h, self.hud);
        let far = self.middle();
        let horizon = [(0., fade(ink, 0.)), (0.5, fade(ink, 0.35)), (1., fade(ink, 0.))];
        p.line((0., far.1), (w, far.1), 1., linear((0., 0.), (w, 0.), &horizon));

        // z from 0 far away to 1 at the edge of the screen, x across the runway from -1 to 1
        let see = |z: f32, x: f32| {
            let d = z.powf(2.4);
            (far.0 + x * w * 0.75 * d, far.1 + (h - far.1) * d)
        };
        for side in [-1., 1.] {
            p.line(see(0., side), see(1.05, side), 1., fade(ink, 0.22));
        }
        for k in 0..14 {
            let z = (k as f32 / 14. + self.show.travel).fract();
            let near = z.powf(2.4);
            let light = (z * 1.6).min(1.);
            let to = (z + 0.035).min(1.05);
            // the middle line stays clear of the bar below
            if see(to, 0.).1 < h * 0.8 {
                p.line(see(z, 0.), see(to, 0.), (5. * near).max(1.), fade(ink, 0.55 * light));
            }
            let r = (4.5 * near).max(0.8);
            for side in [-1., 1.] {
                p.ellipse(see(z, side), r, r, fade(ink, 0.8 * light));
            }
        }
    }

    fn jet(&self) {
        let (p, show, c, r) = (&self.p, self.show, self.middle(), self.radius());
        let (spool, flame, core) = (show.spool, show.livery.flame, show.livery.core);
        let burn = if self.finale_on() { ease_out(self.into / 450.) } else { 0. };

        // open at idle, narrower towards full power, wide open with the afterburner
        let open = lerp(lerp(0.80, 0.64, (spool / 0.85).min(1.)), 0.95, burn);
        let inner = r * open;

        let metal = [
            (0., rgb(70, 74, 82)),
            (0.20, rgb(160, 166, 178)),
            (0.35, rgb(54, 58, 66)),
            (0.62, rgb(120, 126, 138)),
            (0.80, rgb(40, 43, 50)),
            (1., rgb(70, 74, 82)),
        ];
        p.band(c, r * 1.1, r * 0.98, round_about(c, 35., &metal));
        p.ring(c, r * 0.98, r * 0.98, 2., rgba(0, 0, 0, 160));
        p.ring(c, r * 1.1, r * 1.1, 1., rgba(255, 255, 255, 40));

        let half = PI / 18.;
        for i in 0..18 {
            let a = i as f32 * TAU / 18. + 0.1;
            let petal = [
                around(c, r * 0.985, a - half * 1.04),
                around(c, r * 0.985, a + half * 1.04),
                around(c, inner, a + half * 0.92 + 0.12),
                around(c, inner, a - half * 0.92 + 0.12),
            ];
            let light = if i % 2 == 0 { 14 } else { 0 };
            let stops = [
                (0., rgb(46 + light, 49 + light, 56 + light)),
                (0.75, rgb(92 + light, 96 + light, 106 + light)),
                (1., mix(rgb(120, 124, 132), flame, 0.25 + 0.6 * spool)),
            ];
            p.shape(&petal, linear(around(c, r, a), around(c, inner, a + 0.12), &stops));
            p.stroke(&crate::brthrhd::paint::polygon(&petal), 1.2, rgba(10, 11, 14, 200));
        }

        let deep = [
            (0., rgb(18, 16, 20)),
            (0.85, mix(rgb(10, 10, 12), flame, 0.15 + 0.3 * spool)),
            (1., mix(rgb(30, 30, 34), flame, 0.5 * spool)),
        ];
        p.ellipse(c, inner, inner, radial(c, inner, &deep));

        // single blades at first, a blurred disc once it really turns
        let hub = inner * 0.36;
        let blur = ramp(spool, 0.42, 0.77);
        let steel = mix(rgb(150, 152, 162), flame, 0.2 + 0.5 * spool);
        let mut blades = PathBuilder::new();
        for i in 0..30 {
            let a = show.fan + i as f32 * TAU / 30.;
            blades.move_to(around(c, hub, a));
            blades.quad_to(around(c, f32::midpoint(hub, inner * 0.95), a + 0.14), around(c, inner * 0.95, a + 0.2));
        }
        p.stroke(&blades.detach(), (inner * 0.022).max(1.5), fade(steel, 1. - 0.8 * blur));
        if blur > 0. {
            let disc = [
                (0.353, fade(steel, 0.)),
                (0.38, fade(steel, 0.45 * blur)),
                (0.75, fade(steel, 0.30 * blur)),
                (1., fade(steel, 0.)),
            ];
            p.ellipse(c, inner * 0.96, inner * 0.96, radial(c, inner * 0.96, &disc));
            for k in 1..=3 {
                let r = hub + (inner * 0.95 - hub) * k as f32 / 4.;
                p.ring(c, r, r, 1., fade(steel, 0.25 * blur));
            }
        }

        let flicker = 0.9 + 0.06 * show.wave(21.3, 0.) + 0.04 * show.wave(7.6, 0.);
        let fire = ((spool.powf(1.6) * 0.75 + burn * 0.6) * flicker).clamp(0., 1.);
        let stops = [
            (0., fade(core, fire)),
            (0.35, fade(flame, fire * 0.75)),
            (0.8, fade(flame, fire * 0.25)),
            (1., fade(flame, 0.)),
        ];
        p.ellipse(c, inner, inner, radial(c, inner, &stops));
        // shock diamonds: bright rings on their way out
        if burn > 0. {
            for k in 0..5 {
                let far = ((show.now / 380.).fract() as f32 + k as f32 / 5.).fract();
                let r = inner * (0.12 + far * 0.86);
                p.ring(c, r, r, 1.5 + 6. * (1. - far), fade(core, burn * (1. - far) * 0.85));
            }
        }

        let cone = [(0., rgb(96, 100, 110)), (1., mix(rgb(24, 25, 30), flame, 0.35 * spool))];
        p.ellipse(c, hub, hub, radial((c.0 - hub * 0.3, c.1 - hub * 0.3), hub * 1.4, &cone));
        p.ring(c, hub, hub, 1.5, fade(show.livery.hud, 0.35 + 0.4 * spool));
        self.picture(c, hub * 1.6, self.still_there());
    }

    // ------------------------------------------------------------------------------------------------ cannon

    /// Stars streaming out of the tunnel
    fn warp(&self) {
        let (c, show) = (self.middle(), self.show);
        let scale = self.w.max(self.h) * 0.18;
        let shot = if self.finale_on() { 0.25 * ease_out(self.into / 500.) } else { 0. };
        let streak = 0.015 + show.spool.powi(2) * 0.06 + shot;
        let light = mix(rgb(200, 210, 235), show.livery.core, 0.3);
        for [x, y, z] in &show.stars {
            let see = |z: f32| (c.0 + x / z * scale, c.1 + y / z * scale);
            let bright = ((1.1 - z) * 1.2).clamp(0., 1.);
            self.p.line(see(*z), see(z + streak), (2.2 * (1. - z)).max(0.8), fade(light, bright));
        }
    }

    fn cannon(&self) {
        const RINGS: usize = 10;
        let (p, show, c, r) = (&self.p, self.show, self.middle(), self.radius());
        let (charge, flame, core) = (show.spool, show.livery.flame, show.livery.core);
        let fire = if self.finale_on() { ease_out(self.into / 400.) } else { 0. };
        let size = |i: f32| 1. / (1. + 0.42 * i);

        // the captive star at the far end
        let star = r * 0.25 * (1. + 0.3 * charge + 0.5 * fire);
        let halo = star * 4.2 * (1. + 0.04 * show.wave(47.6, 0.) + 0.03 * show.wave(17.5, 0.));
        let corona = [
            (0., fade(core, 0.9)),
            (0.22, fade(flame, 0.55 + 0.3 * charge)),
            (0.5, fade(flame, 0.12 + 0.2 * charge)),
            (1., fade(flame, 0.)),
        ];
        p.ellipse(c, halo, halo, radial(c, halo, &corona));
        for k in 0..12 {
            let way = if k % 2 == 1 { 1. } else { -1. };
            let a = k as f32 * TAU / 12. + (show.now / 6000. % f64::from(TAU)) as f32 * way;
            let length = star * (1.5 + 0.6 * show.wave(380., f64::from(k) * 1.7) + charge);
            let flare = [around(c, star * 0.8, a - 0.12), around(c, length, a), around(c, star * 0.8, a + 0.12)];
            p.shape(&flare, fade(flame, 0.22 + 0.2 * charge));
        }
        let body = [(0., Color::WHITE), (0.6, core), (1., mix(core, flame, 0.6))];
        p.ellipse(c, star, star, radial(c, star, &body));

        // rings from far to near, lighting up from the star outwards as it charges
        let pulse = (1. - show.round(f64::from(1500. - 1000. * charge))) * (RINGS + 1) as f32 - 1.;
        for i in (0..RINGS).rev() {
            let k = size(i as f32);
            let (at, thick) = (r * 1.32 * k, r * 0.12 * k);
            let lit = (charge * RINGS as f32 * 1.15 - (RINGS - 1 - i) as f32).clamp(0., 1.).max(fire);
            let wave = if show.stage == Stage::Checks { 0.15 } else { 0.35 + charge }
                * (-(i as f32 - pulse).powi(2) / 0.6).exp();
            let depth = 0.35 + 0.65 * k;
            let steel = |r: f32, g: f32, b: f32| rgb((r * depth) as u8, (g * depth) as u8, (b * depth) as u8);

            if i < RINGS - 1 {
                let next = size(i as f32 + 1.);
                for a in [0.26, 2.36, 4.45] {
                    let to = around(c, (r * 1.32 + r * 0.06) * next, a);
                    p.line(around(c, at + thick * 0.5, a), to, (5. * k).max(1.), steel(60., 64., 74.));
                }
            }

            let metal = [
                (0., steel(70., 74., 84.)),
                (0.25, steel(150., 156., 170.)),
                (0.5, steel(50., 54., 62.)),
                (0.75, steel(120., 126., 140.)),
                (1., steel(70., 74., 84.)),
            ];
            let (outer, inner) = (at + thick / 2., at - thick / 2.);
            p.band(c, outer, inner, round_about(c, 30. + i as f32 * 11., &metal));
            p.ring(c, outer, outer, 1., rgba(0, 0, 0, 150));
            p.ring(c, inner, inner, 1., rgba(0, 0, 0, 150));

            let glow = (lit * 0.75 + wave).clamp(0., 1.);
            if glow > 0.01 {
                p.ring(c, inner, inner, thick * 0.9, fade(flame, glow * 0.35));
                p.ring(c, inner, inner, (3.5 * k).max(1.), fade(core, glow));
            }

            for clamp in 0..6 {
                let a = clamp as f32 * PI / 3. + 0.26 + if i % 2 == 1 { PI / 6. } else { 0. };
                p.saved(|| {
                    p.canvas.translate(around(c, at, a));
                    p.canvas.rotate(a.to_degrees() + 90., None);
                    let (x, y, w, h) = (-thick * 0.8, -thick * 0.75, thick * 1.6, thick * 1.5);
                    p.rect(x, y, w, h, steel(110., 114., 126.));
                    p.frame(x, y, w, h, 1., rgba(0, 0, 0, 160));
                    let lamp = if lit > 0.5 { fade(show.livery.hud, 0.95) } else { rgb(60, 20, 20) };
                    let r = (thick * 0.18).max(1.);
                    p.ellipse((0., 0.), r, r, lamp);
                });
            }
        }

        // energy on its way down the barrel
        if charge > 0.12 {
            for k in 0..28 {
                let gone = (show.now / f64::from(1800. - 1200. * charge)).fract() as f32 + k as f32 / 28.;
                let near = size((1. - gone.fract()) * (RINGS - 1) as f32);
                let a = k as f32 * 2.399 + (show.now / 900. % f64::from(TAU)) as f32;
                let r = 2.5 * near + 0.6;
                let light = ((charge - 0.12) * 1.6).min(1.) * (0.4 + 0.6 * near);
                p.ellipse(around(c, self.radius() * 1.32 * near * 0.82, a), r, r, fade(core, light));
            }
        }
        self.picture(c, star * 1.05, self.still_there());

        // the shot: a wall of light
        if self.finale_on() && self.into < 900. {
            let far = self.w.hypot(self.h);
            let gone = 1. - self.into / 900.;
            let wall = lerp(star, far, (self.into / 520.).min(1.).powi(2));
            let beam = [(0., fade(Color::WHITE, gone)), (0.6, fade(core, gone * 0.85)), (1., fade(flame, 0.))];
            p.ellipse(c, wall, wall, radial(c, wall, &beam));
            for k in 0..3 {
                let t = (self.into / 700. - k as f32 * 0.12).clamp(0., 1.);
                if t > 0. && t < 1. {
                    let r = lerp(r * 0.3, far * 0.7, t);
                    p.ring(c, r, r, 3. + 10. * (1. - t), fade(core, 1. - t));
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ elevator

    fn elevator(&self) {
        const LIGHT: Color = rgb(150, 156, 170);
        const DARK: Color = rgb(56, 60, 70);
        let (p, show, w, h, u) = (&self.p, self.show, self.w, self.h, self.u);
        let (hud, flame) = (show.livery.hud, show.livery.flame);
        let altitude = show.altitude();
        let dock = if self.finale_on() { ease_out((self.into - 700.) / 500.) } else { 0. };

        for [x, y, layer] in &show.stars {
            let r = (0.5 + 1.4 * layer) * u;
            let at = (x * w, (y + show.travel * layer).fract() * h);
            p.ellipse(at, r, r, rgba(210, 220, 240, (60. + 150. * layer) as u8));
        }

        // the planet falls away below
        let planet = w * 1.25;
        let top = lerp(h * 0.74, h * 1.12, ease_in_out(altitude));
        let core = (w * 0.5, top + planet);
        for k in 0..3 {
            let r = planet + (3. + k as f32 * 7.) * u;
            p.ring(core, r, r, (6. + k as f32 * 10.) * u, rgba(90, 170, 255, 90 - k * 28));
        }
        let ground = [(0., rgb(28, 58, 108)), (0.25, rgb(12, 26, 52)), (1., rgb(4, 8, 16))];
        p.ellipse(core, planet, planet, linear((0., top), (0., top + h * 0.35), &ground));
        let mut dice = Dice::new(4242);
        for _ in 0..160 {
            let a = dice.between(-0.275, 0.275) - PI / 2.;
            let deep = planet * (0.004 + 0.05 * dice.roll() * dice.roll());
            let (light, r) = (80. + 140. * dice.roll(), (0.6 + dice.roll()) * u);
            let at = around(core, planet - deep, a);
            if at.1 <= h + 4. {
                p.ellipse(at, r, r, rgba(255, 205, 130, light as u8));
            }
        }

        // the station grows as we come up to it
        let hub = self.station();
        let wide = w * lerp(0.15, 0.2, altitude);
        let tall = wide * 0.28;
        let hub_r = wide * 0.16;
        let spin = (show.now / 5200. % f64::from(TAU)) as f32;
        let on_ring = |a: f32| (hub.0 + wide * a.cos(), hub.1 + tall * a.sin());
        let band = (wide * 0.07).max(4.);
        let half_ring = |back: bool| {
            let mut arc = PathBuilder::new();
            let from = if back { PI } else { 0. };
            for i in 0..=80 {
                let at = on_ring(from + i as f32 * PI / 80.);
                if i == 0 { arc.move_to(at) } else { arc.line_to(at) };
            }
            let arc = arc.detach();
            p.stroke(&arc, band, if back { DARK } else { LIGHT });
            p.stroke(&arc, 1., rgba(0, 0, 0, 120));
            for k in 0..24 {
                let a = (spin + k as f32 * TAU / 24.) % TAU;
                if (a > PI) != back {
                    continue;
                }
                let at = on_ring(a);
                let near = 0.5 + 0.5 * a.sin();
                let lit = k % 3 != 0 || dock > 0.5;
                let ink = if lit { fade(WINDOW, 0.35 + 0.6 * near) } else { fade(DARK, 0.9) };
                p.rect(at.0 - band * 0.35, at.1 - band * 0.22, band * 0.7, band * 0.44, ink);
            }
        };
        half_ring(true);
        for k in 0..6 {
            p.line(hub, on_ring(spin + k as f32 * PI / 3.), (band * 0.35).max(2.), DARK);
        }
        let mast = hub.1 - wide * 0.42;
        p.line((hub.0, hub.1 - hub_r), (hub.0, mast), (band * 0.3).max(2.), LIGHT);
        for (k, right) in [(0., false), (0., true), (1., false), (1., true)] {
            let (pw, ph) = (wide * 0.3, wide * 0.07);
            let x = if right { hub.0 + 4. * u } else { hub.0 - 4. * u - pw };
            let y = mast + k * wide * 0.14 - ph / 2.;
            let blue = [(0., rgb(30, 50, 110)), (0.5, rgb(70, 100, 170)), (1., rgb(24, 40, 90))];
            p.rect(x, y, pw, ph, linear((x, y), (x + pw, y + ph), &blue));
            p.frame(x, y, pw, ph, 1., rgba(150, 170, 220, 120));
        }
        if show.blink(700.) {
            p.ellipse((hub.0, mast - 3. * u), 3. * u, 3. * u, rgb(255, 80, 70));
        }

        // the tether, with marks that slide down as we climb
        let port = hub.1 + hub_r;
        let rope = [(0., fade(hud, 0.9)), (1., fade(hud, 0.35))];
        p.rect(hub.0 - u, port, 2. * u, (top - port).max(0.), linear((0., port), (0., top), &rope));
        let gap = 26. * u;
        let mut y = port + (show.travel * h * 4.) % gap;
        while y < top {
            p.line((hub.0 - 4. * u, y), (hub.0 + 4. * u, y), 1., fade(hud, 0.6));
            y += gap;
        }
        let tower = [
            (hub.0 - 26. * u, top + 2. * u),
            (hub.0 + 26. * u, top + 2. * u),
            (hub.0 + 7. * u, top - 22. * u),
            (hub.0 - 7. * u, top - 22. * u),
        ];
        p.shape(&tower, rgb(70, 76, 90));
        p.stroke(&crate::brthrhd::paint::polygon(&tower), 1., rgba(0, 0, 0, 160));

        let steel = [(0., rgb(170, 176, 190)), (1., rgb(40, 43, 52))];
        p.ellipse(hub, hub_r, hub_r, radial((hub.0 - hub_r * 0.3, hub.1 - hub_r * 0.3), hub_r * 1.4, &steel));
        p.ring(hub, hub_r, hub_r, 1.5, fade(hud, 0.5 + 0.5 * dock));
        self.picture(hub, hub_r * 1.7, self.still_there());
        p.rect(hub.0 - hub_r * 0.35, port - hub_r * 0.12, hub_r * 0.7, hub_r * 0.24, rgb(90, 96, 110));
        half_ring(false);

        // the climber
        let (car_w, car_h) = (18. * u, 30. * u);
        let car = (hub.0, lerp(top - 22. * u - car_h / 2., port + car_h / 2. + 2. * u, altitude));
        if show.stage != Stage::Checks {
            let length = h * 0.25 * show.spool;
            let trail = [(0., fade(flame, 0.6)), (1., fade(flame, 0.))];
            p.rect(car.0 - 3. * u, car.1, 6. * u, length, linear((0., car.1), (0., car.1 + length.max(1.)), &trail));
        }
        p.glow(car, car_h * 1.6, fade(flame, 0.45 + 0.3 * show.spool));
        let (left, up) = (car.0 - car_w / 2., car.1 - car_h / 2.);
        p.round(left, up, car_w, car_h, 4. * u, rgb(196, 200, 212));
        let edge = skia_safe::Rect::from_xywh(left, up, car_w, car_h);
        p.canvas.draw_round_rect(edge, 4. * u, 4. * u, &p.pen(rgba(0, 0, 0, 180), 1.));
        for k in 0..3 {
            let y = car.1 - car_h * 0.32 + k as f32 * car_h * 0.24;
            p.rect(car.0 - car_w * 0.3, y, car_w * 0.6, car_h * 0.12, WINDOW);
        }
        let half = car_h * 0.95;
        corners(p, car, (half, half), 7. * u, 1.5, fade(self.hud, 0.9));
        let beside = car.0 + half + 8. * u;
        self.mono(area(beside, car.1 - 16. * u, 200. * u, 14. * u), Side::Left, "CLIMBER-1", 10., true, self.hud);
        let far = format!("{} KM", (altitude * 35_786.) as i32);
        self.mono(area(beside, car.1 - u, 200. * u, 14. * u), Side::Left, &far, 10., false, fade(self.hud, 0.7));

        // docked: rings of light run out across the station
        for k in 0..3 {
            let t = ((self.into - 700.) / 900. - k as f32 * 0.15).clamp(0., 1.);
            if dock > 0. && t > 0. && t < 1. {
                let k = 0.2 + 1.4 * t;
                p.ring(hub, wide * k, tall * k, 2. + 6. * (1. - t), fade(show.livery.core, 1. - t));
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ read-outs

    fn read_outs(&self) {
        let (p, show, w, h, u, hud) = (&self.p, self.show, self.w, self.h, self.u, self.hud);
        let (c, r) = (self.middle(), self.radius());

        // around the engine or the cannon; the strike has its own on the ground
        if matches!(show.style, Style::Jet | Style::Cannon) {
            let rr = r * 1.24;
            p.ring(c, rr, rr, 1., fade(hud, 0.35));
            let turn = (show.now / 9000. % f64::from(TAU)) as f32 + show.travel * 0.15;
            self.ticks(c, rr, 72, 6, turn, (10. * u, 4. * u));
            corners(p, c, (r * 1.42, r * 1.42 * 0.86), 22. * u, 2., fade(hud, 0.8));
        }

        let m = 28. * u;
        let (top, wide) = (m * 0.8, w * 0.45);
        let sequence = show.style.pick(["LAUNCH SEQUENCE", "FIRING SEQUENCE", "ASCENT SEQUENCE", "STRIKE SEQUENCE"]);
        self.mono(area(m, top, wide, 24. * u), Side::Left, show.livery.brand, 16., true, hud);
        self.mono(area(m, top + 24. * u, wide, 18. * u), Side::Left, sequence, 11., false, fade(hud, 0.65));

        let seconds = show.now / 1000.;
        let clock = format!("T+{:02}:{:04.1}", seconds as u32 / 60, seconds % 60.);
        let names = show.style.pick([
            ["PRE-FLIGHT", "ENGINE START", "TAKEOFF"],
            ["PRE-FIRE", "CHARGING", "FIRE"],
            ["BOARDING", "ASCENT", "DOCKING"],
            ["TARGETING", "DEPLOYING", "IMPACT"],
        ]);
        let stage = match show.stage {
            Stage::Abort => "ABORT",
            stage => names[stage as usize],
        };
        let right = w * 0.55 - m;
        self.mono(area(right, top, wide, 24. * u), Side::Right, &clock, 16., true, hud);
        self.mono(area(right, top + 24. * u, wide, 18. * u), Side::Right, stage, 11., false, fade(hud, 0.65));
        self.heading(c.0, top + 6. * u);

        let list = area(w * 0.035, h * 0.17, w * 0.27, h * 0.62);
        let gauges = area(w * 0.77, h * 0.16, w * 0.19, h * 0.64);
        for panel in [list.inset(-12. * u, -10. * u, -12. * u, -10. * u), gauges.grown(6. * u)] {
            p.round(panel.x, panel.y, panel.w, panel.h, 6. * u, rgba(4, 6, 10, 170));
            p.canvas.draw_round_rect(panel.rect(), 6. * u, 6. * u, &p.pen(fade(hud, 0.18), 1.));
        }
        self.checklist(list);
        self.gauges(gauges);
        self.bar();

        if show.stage == Stage::Abort && (self.into > 1800. || ((self.into / 350.) as i32) % 2 == 0) {
            let face = Face { hand: Hand::Plain, size: 72. * u, weight: 800, spacing: 14. * u };
            let at = area(7. * u, c.1 - 50. * u, w, 100. * u);
            write(p, at, Side::Middle, "ABORT", face, fade(ALARM, 0.86));
        }
    }

    /// The compass at the top
    fn heading(&self, x: f32, y: f32) {
        let (p, u, hud) = (&self.p, self.u, self.hud);
        let wide = self.w * 0.3;
        let now = 274. + self.show.wave(4200., 0.) * 1.6;
        for d in now as i32 - 20..=now as i32 + 20 {
            let off = (d as f32 - now) / 20.;
            let (at, light) = (x + off * wide / 2., (1. - off.abs()).max(0.));
            if d % 5 == 0 {
                let long = if d % 10 == 0 { 24. } else { 20. };
                p.line((at, y + 14. * u), (at, y + long * u), 1., fade(hud, 0.8 * light));
            }
            if d % 10 == 0 {
                let name = format!("{:03}", d.rem_euclid(360));
                let at = area(at - 20. * u, y - 2. * u, 40. * u, 14. * u);
                self.mono(at, Side::Middle, &name, 10., false, fade(hud, light));
            }
        }
        p.line((x - wide / 2., y + 24. * u), (x + wide / 2., y + 24. * u), 1., fade(hud, 0.4));
        p.shape(&[(x, y + 26. * u), (x - 5. * u, y + 33. * u), (x + 5. * u, y + 33. * u)], hud);
    }

    fn checklist(&self, at: Area) {
        let (p, show, u, hud) = (&self.p, self.show, self.u, self.hud);
        let title =
            show.style.pick(["// START-UP CHECKLIST", "// FIRE CONTROL", "// ASCENT CHECKLIST", "// STRIKE CONTROL"]);
        self.mono(area(at.x, at.y, at.w, 16. * u), Side::Left, title, 10., true, fade(hud, 0.6));
        p.line((at.x, at.y + 19. * u), (at.right(), at.y + 19. * u), 1., fade(hud, 0.35));

        let row = 23. * u;
        let face = self.face(13., false);
        let most = (((at.h - 30. * u) / row) as usize).max(4);
        let shown = show.lines.iter().take_while(|line| line.at <= show.now).count();
        for (i, line) in show.lines[..shown].iter().skip(shown.saturating_sub(most)).enumerate() {
            let y = at.y + 28. * u + row * i as f32;
            let age = (show.now - line.at) as f32;
            let ink = if line.warn { rgb(255, 80, 64) } else { hud };
            // the label is typed, the dots run, the value lands
            let typed: String = line.label.chars().take((age / 18.) as usize).collect();
            self.mono(area(at.x, y, at.w, row), Side::Left, &typed, 13., false, ink);
            if age <= 140. {
                continue;
            }
            let read_out;
            let value = if let Some(value) = &line.value {
                value
            } else {
                read_out = show.read_out();
                &read_out
            };
            let most = at.w * 0.6;
            let wide = width_of(value, face).min(most);
            let dim = line.live && !show.blink(420.);
            let place = area(at.right() - most, y, most, row);
            self.mono(place, Side::Right, value, 13., false, if dim { fade(ink, 0.35) } else { ink });
            let mut x = at.x + width_of(&line.label, face) + 6. * u;
            while x < at.right() - wide - 6. * u {
                p.ellipse((x, y + row / 2. + 3. * u), 0.9 * u, 0.9 * u, fade(ink, 0.45));
                x += 6. * u;
            }
        }
    }

    fn gauges(&self, at: Area) {
        let (show, into) = (self.show, self.into);
        let spool = show.spool;
        let burn = if self.finale_on() { ease_out(into / 450.) } else { 0. };
        // it overshoots a little as it lights, like the real thing
        let light = match show.stage {
            Stage::BuildUp => (-((into - 1600.) / 700.).powi(2)).exp(),
            _ => 0.,
        };
        let step = at.h / 3.;
        let r = (at.w * 0.36).min(step * 0.36);
        let gauge = |i: f32, value: f32, name: &str, text: String, hot: bool| {
            self.gauge((at.cx(), at.y + step * (i + 0.5)), r, value, name, &text, hot);
        };
        match show.style {
            Style::Jet => {
                let turns = spool * 104.;
                let heat = 180. + spool * 560. + light * 140. + burn * 90.;
                let fuel = 500. + spool * spool * 9500. + burn * 26_000.;
                gauge(0., turns / 110., "N2 RPM", format!("{turns:.1}%"), turns > 98.);
                gauge(1., heat / 950., "EGT", format!("{}\u{b0}C", heat as i32), heat > 760.);
                gauge(2., fuel / 36_000., "FUEL FLOW", format!("{} PPH", fuel as i32), burn > 0.2);
            }
            Style::Cannon => {
                let core = 5.8 + spool * 9.4 + light * 1.5 + burn * 6.;
                let field = 2. + spool * 38. + burn * 22.;
                gauge(0., spool, "CHARGE", format!("{:.1}%", spool * 100.), spool > 0.95);
                gauge(1., core / 22., "CORE TEMP", format!("{core:.1} MK"), core > 16.);
                gauge(2., field / 64., "FIELD", format!("{field:.1} T"), field > 45.);
            }
            Style::Elevator => {
                let far = show.altitude();
                let climb = (1. - burn) * spool.powf(1.4) * 11_800.;
                let load = (38. + spool * 54. - burn * 30.).clamp(0., 100.);
                gauge(0., far, "ALTITUDE", format!("{} KM", (far * 35_786.) as i32), far > 0.97);
                gauge(1., climb / 12_500., "CLIMB RATE", format!("{} KM/H", climb as i32), climb > 11_000.);
                gauge(2., load / 100., "TETHER LOAD", format!("{}%", load as i32), load > 90.);
            }
            Style::Strike => {
                let (down, all) = show.strike.as_ref().map_or((0, 1), |s| (s.landed(show.now), s.charges.len()));
                let lock = match show.stage {
                    Stage::Checks => 0.18 + 0.12 * show.wave(380., 0.) * show.wave(970., 0.),
                    _ => show.lock(),
                };
                gauge(0., spool, "CHARGE", format!("{:.1}%", spool * 100.), spool > 0.95);
                gauge(1., down as f32 / all as f32, "PAYLOAD", format!("{down} TNT"), down == all);
                gauge(2., lock, "TARGET LOCK", format!("{}%", (lock * 100.) as i32), lock > 0.99);
            }
        }
    }

    fn gauge(&self, c: (f32, f32), r: f32, value: f32, name: &str, text: &str, hot: bool) {
        let (p, u, hud) = (&self.p, self.u, self.hud);
        let value = value.clamp(0., 1.);
        let ink = if hot { self.show.livery.core } else { hud };
        p.arc(c, r, 135., 270., 4. * u, fade(hud, 0.2));
        p.arc(c, r, 135., 270. * value, 4. * u, ink);
        for i in 0..=10 {
            let a = (135. + 27. * i as f32).to_radians();
            let inner = if i % 5 == 0 { 0.68 } else { 0.74 };
            let light = if i >= 9 { 0.9 } else { 0.5 };
            p.line(around(c, r * 0.8, a), around(c, r * inner, a), 1., fade(hud, light));
        }
        p.round_line(c, around(c, r * 0.86, (135. + 270. * value).to_radians()), 2. * u, ink);
        p.ellipse(c, 3. * u, 3. * u, hud);
        let below = area(c.0 - r * 1.4, c.1 + r * 0.62, r * 2.8, 18. * u);
        self.mono(below, Side::Middle, text, 12., true, hud);
        self.mono(area(below.x, below.bottom(), below.w, 14. * u), Side::Middle, name, 9., false, fade(hud, 0.6));
    }

    /// The status and the bar at the bottom
    fn bar(&self) {
        let (p, show, w, h, u, hud) = (&self.p, self.show, self.w, self.h, self.u, self.hud);
        let wide = w * 0.42;
        let (x, y) = ((w - wide) / 2., h * 0.9);
        let status = match show.stage {
            Stage::Checks if show.status.is_empty() => "CHECKS IN PROGRESS".to_owned(),
            Stage::Checks => show.status.to_owned(),
            Stage::BuildUp => {
                let (name, alone) = show.style.pick([
                    ("ENGINE START", "SPOOLING UP"),
                    ("CHARGING", "DRAWING ON THE STAR"),
                    ("ASCENT", "CLIMBING THE TETHER"),
                    ("DEPLOYING", "DROPPING THE PAYLOAD"),
                ]);
                match show.mods {
                    Some(mods @ 1..) => format!("{name}  //  LOADING {mods} MODS"),
                    _ => format!("{name}  //  {alone}"),
                }
            }
            Stage::Finale => show
                .style
                .pick([
                    "AFTERBURNER  //  CLEARED FOR TAKEOFF",
                    "STELLAR CANNON  //  FIRE",
                    "DOCKING  //  WELCOME ABOARD",
                    "ORBITAL STRIKE  //  IMPACT",
                ])
                .to_owned(),
            Stage::Abort => format!("ABORT  //  {}", show.reason),
        };
        self.mono(area(x - w * 0.1, y - 30. * u, wide + w * 0.2, 20. * u), Side::Middle, &status, 13., true, hud);

        p.frame(x, y, wide, 9. * u, 1., fade(hud, 0.6));
        let end = if self.finale_on() { show.livery.core } else { hud };
        let fill = linear((x, 0.), (x + wide, 0.), &[(0., fade(hud, 0.5)), (0.8, hud), (1., end)]);
        p.rect(x + 2., y + 2., (wide - 4.) * show.spool.clamp(0., 1.), 9. * u - 4., fill);
        p.line((x + wide * 0.85, y - 3. * u), (x + wide * 0.85, y + 12. * u), 1., fade(hud, 0.9));

        let name = show.style.pick(["THRUST", "CHARGE", "ASCENT", "CHARGE"]);
        self.mono(area(x - 90. * u, y - 4. * u, 82. * u, 17. * u), Side::Right, name, 10., false, fade(hud, 0.7));
        let how_far = if self.finale_on() && show.spool > 0.9 {
            show.style.pick(["A/B", "MAX", "DOCK", "FIRE"]).to_owned()
        } else {
            format!("{}%", (show.spool * 100.) as i32)
        };
        let after = area(x + wide + 8. * u, y - 4. * u, 90. * u, 17. * u);
        self.mono(after, Side::Left, &how_far, 10., false, fade(hud, 0.7));
        let corner = area(w - 200. * u, h - 26. * u, 180. * u, 16. * u);
        self.mono(corner, Side::Right, "ESC  SKIP", 10., false, fade(hud, 0.4));
    }

    // ------------------------------------------------------------------------------------------------ the end

    fn finale(&self, c: (f32, f32), into: f32, subtitle: &str) {
        let (p, w, h, u) = (&self.p, self.w, self.h, self.u);
        let livery = &self.show.livery;

        // a flare across the lens
        let light = ease_out(into / 300.) * (1. - 0.5 * ramp(into, 900., 2100.));
        for (color, high, strong) in [(livery.core, 5., 0.85), (livery.flame, 28., 0.35)] {
            let stops = [(0., fade(color, 0.)), (0.5, fade(color, strong * light)), (1., fade(color, 0.))];
            p.rect(0., c.1 - high / 2. * u, w, high * u, linear((0., 0.), (w, 0.), &stops));
        }

        // the emblem comes towards you
        let near = ease_out((into - 200.) / 800.);
        if near > 0. {
            let side = lerp(self.radius() * 0.5, w.min(h) * 0.42, near);
            let at = (c.0, lerp(c.1, h * 0.42, near));
            p.glow(at, side * 0.9, fade(livery.accent, 0.55 * near));
            self.picture(at, side, near);

            let words = ramp(into, 650., 1150.);
            if words > 0. {
                let spacing = lerp(30., 8., ease_out(words)) * u;
                let face = Face { hand: Hand::Plain, size: 40. * u, weight: 800, spacing };
                let below = at.1 + side / 2.;
                // the room after the last letter doesn't count
                let line = area(spacing / 2., below + 10. * u, w, 50. * u);
                write(p, line, Side::Middle, livery.brand, face, fade(livery.hud, words));
                let face = Face { spacing: 6. * u, ..self.face(14., true) };
                let ink = fade(livery.hud, ramp(into, 900., 1300.) * 0.85);
                write(p, area(3. * u, below + 60. * u, w, 24. * u), Side::Middle, subtitle, face, ink);
            }
        }

        let flash = match into {
            ..1650. => 0.,
            ..1900. => (into - 1650.) / 250.,
            _ => 1. - (into - 1900.) / 500.,
        };
        if flash > 0. {
            let white = [(0., fade(Color::WHITE, flash)), (1., fade(livery.core, flash * 0.6))];
            self.fill(radial(c, w.max(h), &white));
        }
    }
}


/// A moment of a sequence as a picture, for choosing one
pub fn still(style: Style, look: brthrhd::settings::Look, size: (i32, i32)) -> Option<Image> {
    let show = Show::still(style, super::show::Livery::of(look));
    let mut surface = surfaces::raster_n32_premul(size)?;
    // drawn as if the window was large, or the read-outs would have no room
    let scale = size.0 as f32 / 1280.;
    surface.canvas().scale((scale, scale));
    let large = (1280., size.1 as f32 / scale);
    paint(surface.canvas(), large, &show, &mut Ground::default());
    Some(surface.image_snapshot())
}

#[cfg(test)]
mod tests {
    use brthrhd::settings::Look;
    use oneclient_events::GameEvent;
    use skia_safe::EncodedImageFormat;

    use super::*;
    use crate::brthrhd::launch_show::show::Livery;

    /// Every moment of every sequence can be drawn. With BRTHRHD_PICTURES set to a folder it keeps them there.
    #[test]
    fn everything_can_be_drawn() {
        let folder = std::env::var_os("BRTHRHD_PICTURES").map(std::path::PathBuf::from);
        for (style, look) in Style::ALL.into_iter().zip([Look::Standard, Look::Tungsten, Look::Platinum, Look::Standard]) {
            for (size, abort) in [((960, 600), false), ((320, 200), true)] {
                let mut surface = surfaces::raster_n32_premul(size).unwrap();
                let (w, h) = (size.0 as f32, size.1 as f32);
                let mut show = Show::demo(style, Livery::of(look));
                let mut ground = Ground::default();
                let mut next = 0.;
                loop {
                    let on = show.advance(16.);
                    if abort && show.now > 5000. {
                        show.heard(&GameEvent::Failed { cluster_id: 1, message: "Java wasn't found".into() });
                    }
                    if !on {
                        break;
                    }
                    if show.now < next {
                        continue;
                    }
                    next += 1000.;
                    surface.canvas().clear(Color::BLACK);
                    paint(surface.canvas(), (w, h), &show, &mut ground);
                    if let Some(folder) = &folder {
                        let png = surface.image_snapshot().encode(None, EncodedImageFormat::PNG, None).unwrap();
                        let name = format!("{style:?}-{}-{:05}.png", size.0, show.now as u32);
                        std::fs::write(folder.join(name), png.as_bytes()).unwrap();
                    }
                }
            }
            assert!(still(style, look, (288, 162)).is_some());
        }
    }
}
