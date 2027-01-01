//! The splash screen: about three seconds of it while the launcher starts behind it
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use brthrhd::settings::Look;
use freya::prelude::*;
use skia_safe::{BlendMode, Canvas, Color as Ink, Image, Rect as Bounds};

use super::letters::{Area, Face, Hand, Side, area, fade, width_of, write};
use super::paint::{Fill, Painter, art, ease_out, linear, radial, rgb, rgba};
use crate::hooks::{use_launcher, use_overlay_claim_when};
use crate::i18n::t;

/// All of it, in milliseconds
const LONG: f32 = 3000.;
/// The end of it
const GOES: f32 = 350.;
const FRAME: Duration = Duration::from_millis(16);

/// Set until the first window has shown it
static PLANNED: Mutex<Option<Look>> = Mutex::new(None);

/// To call before the first window is drawn
pub fn plan(look: Look) {
    *PLANNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(look);
}

fn take() -> Option<Look> {
    PLANNED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// What an edition has of its own. The words are part of the picture, so they aren't translated.
struct Dress {
    art: Option<Image>,
    accent: Ink,
    second: Ink,
    title: &'static str,
    steps: [&'static str; 5],
}

impl Dress {
    fn of(look: Look) -> Self {
        match look {
            Look::Platinum => Self {
                art: art("splash-platinum"),
                accent: rgb(235, 238, 245),
                second: rgb(160, 168, 182),
                title: "PLATINUM CHIP PROTOCOL",
                steps: [
                    "PLATINUM CHIP DETECTED",
                    "VERIFYING NOVASTAR SIGNATURE",
                    "UNLOCKING PROTOCOL MODULES",
                    "SYNCING BROTHERHOOD NETWORK",
                    "PROTOCOL ENGAGED",
                ],
            },
            Look::Tungsten => Self {
                art: art("splash-tungsten"),
                accent: rgb(90, 140, 240),
                second: rgb(220, 230, 250),
                title: "TUNGSTEN CUBE PROTOCOL",
                steps: [
                    "TUNGSTEN CUBE DETECTED",
                    "CHECKING FEDERAL CREDENTIALS",
                    "COUNTING THE VOTES",
                    "SYNCING BROTHERHOOD NETWORK",
                    "SLAVA VLADISTAN",
                ],
            },
            Look::Standard => Self {
                art: art("splash-normal"),
                accent: rgb(220, 30, 30),
                second: rgb(255, 196, 0),
                title: "REINCARNATED  //  BROTHERHOOD",
                steps: [
                    "INITIALISING CORE",
                    "LOADING INSTANCES",
                    "CONNECTING TO THE BROTHERHOOD",
                    "PREPARING LOBBY",
                    "READY",
                ],
            },
        }
    }
}

struct Scene {
    dress: Dress,
    /// Milliseconds since it began
    now: f32,
    skipped: Option<f32>,
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

/// 0 before `from`, 1 when `takes` has passed
fn since(now: f32, from: f32, takes: f32) -> f32 {
    ((now - from) / takes).clamp(0., 1.)
}

/// Light on top of what's there
fn light(p: &Painter<'_>, at: Area, fill: impl Into<Fill>) {
    let mut paint = p.paint(fill);
    paint.set_blend_mode(BlendMode::Screen);
    p.canvas.draw_rect(at.rect(), &paint);
}

impl Scene {
    fn new(look: Look) -> Self {
        Self { dress: Dress::of(look), now: 0., skipped: None }
    }

    fn end(&self) -> f32 {
        self.skipped.map_or(LONG, |at| (at + GOES).min(LONG))
    }

    fn skip(&mut self) {
        self.skipped.get_or_insert(self.now);
    }

    /// False once it's over
    const fn over(&self) -> bool {
        match self.skipped {
            Some(at) => self.now >= at + GOES || self.now >= LONG,
            None => self.now >= LONG,
        }
    }

    /// How much of what's behind is covered
    fn cover(&self) -> f32 {
        1. - since(self.now, self.end() - GOES, GOES)
    }

    fn paint(&self, canvas: &Canvas, (w, h): (f32, f32)) {
        let (now, dress, p) = (self.now, &self.dress, Painter::new(canvas));
        let whole = area(0., 0., w, h);
        let progress = if self.skipped.is_some() { 1. } else { ease_in_out(now / (LONG - GOES - 150.)) };
        // sizes go by the height, but a tall window isn't wide enough for that
        let s = h.min(w * 0.62);
        canvas.save();
        canvas.clip_rect(whole.rect(), None, false);
        canvas.save_layer_alpha_f(None, self.cover());
        p.rect(0., 0., w, h, Ink::BLACK);

        // the picture comes in slowly, and jumps when the title lands
        let intro = ease_out(now / 900.);
        let shake = if (900. ..1150.).contains(&now) {
            let k = 6. * (1. - (now - 900.) / 250.);
            let mut dice = super::paint::Dice::new(now as u32);
            (dice.between(-k, k), dice.between(-k, k))
        } else {
            (0., 0.)
        };
        if let Some(art) = &dress.art {
            let (aw, ah) = (art.width() as f32, art.height() as f32);
            let scale = (w / aw).max(h / ah) * (1.18 - 0.12 * ease_out(now / 2600.));
            let (iw, ih) = (aw * scale, ah * scale);
            p.faded(intro).image(art, (w - iw) / 2. + shake.0, (h - ih) / 2. - h * 0.08 + shake.1, iw, ih);
        }

        let middle = (w / 2. + shake.0, h * 0.42 + shake.1);
        let pulse = 0.55 + 0.45 * (now / 260.).sin();
        let glow = [(0., fade(dress.accent, 0.32 * pulse * intro)), (1., fade(dress.accent, 0.))];
        light(&p, whole, radial(middle, h * 0.42, &glow));

        // a wave when the title lands, and light that goes across
        if (880. ..1700.).contains(&now) {
            let k = (now - 880.) / 820.;
            let r = h * (0.1 + 0.75 * ease_out(k));
            p.ring(middle, r, r, 3. * (1. - k) + 0.5, fade(dress.second, 0.75 * (1. - k)));
        }
        if (1100. ..2000.).contains(&now) {
            let x = w * (-0.4 + (now - 1100.) / 900. * 1.8);
            let clear = rgba(255, 255, 255, 0);
            let stops = [(0., clear), (0.5, rgba(255, 255, 255, 70)), (1., clear)];
            light(&p, whole, linear((x - 120., 0.), (x + 120., h * 0.3), &stops));
        }

        let (dark, clear) = (|a: u8| rgba(0, 0, 0, a), rgba(0, 0, 0, 0));
        p.rect(0., 0., w, h, radial((w / 2., h / 2.), w.max(h) * 0.75, &[(0.55, clear), (1., dark(210))]));
        // the picture ends a little above the bottom
        p.rect(0., h * 0.55, w, h * 0.45, linear((0., h * 0.55), (0., h), &[(0., clear), (0.85, dark(255))]));
        let mut y = 0.;
        while y < h {
            p.rect(0., y, w, 1., dark(38));
            y += 3.;
        }

        let k = ease_out((now - 300.) / 600.);
        let edge = 18.;
        for (x, y, dx, dy) in
            [(edge, edge, 1., 1.), (w - edge, edge, -1., 1.), (edge, h - edge, 1., -1.), (w - edge, h - edge, -1., -1.)]
        {
            let ink = fade(dress.second, 0.85 * k);
            p.line((x, y), (x + dx * 34. * k, y), 2., ink);
            p.line((x, y), (x, y + dy * 34. * k), 2., ink);
        }

        // the title falls into place
        let base = h * 0.775;
        let face = Face { hand: Hand::Plain, size: s * 0.115, weight: 800, spacing: s * 0.03 };
        let land = since(now, 650., 260.);
        let size = 1.9 - 0.9 * ease_out(land);
        p.saved(|| {
            canvas.translate((w / 2., base - face.size * 0.36));
            canvas.scale((size, size));
            // the room after the last letter doesn't count
            let line = area(face.spacing / 2. - w, -face.size, w * 2., face.size * 2.);
            for i in [3., 2., 1.] {
                let ink = fade(dress.accent, 0.14 * land * pulse);
                write(&p, line.moved(i, i * 0.5), Side::Middle, "BRTHRHD", face, ink);
                write(&p, line.moved(-i, -i * 0.5), Side::Middle, "BRTHRHD", face, ink);
            }
            let flickers = (900. ..1300.).contains(&now) && ((now / 45.) as i32) % 5 == 0;
            let ink = fade(Ink::WHITE, land * if flickers { 0.45 } else { 1. });
            write(&p, line, Side::Middle, "BRTHRHD", face, ink);
        });
        let face = Face { hand: Hand::Plain, size: (s * 0.028).max(10.), weight: 600, spacing: s * 0.012 };
        let typed = (dress.title.chars().count() as f32 * since(now, 1000., 600.)) as usize;
        let left = (w - width_of(dress.title, face) + face.spacing) / 2.;
        let shown: String = dress.title.chars().take(typed).collect();
        let line = area(left, base + s * 0.05 - face.size * 1.3, w, face.size * 2.);
        write(&p, line, Side::Left, &shown, face, fade(dress.second, since(now, 1000., 300.)));

        self.bar(&p, (w, h), progress);
        let black = 1. - since(now, 0., 250.);
        if black > 0. {
            p.rect(0., 0., w, h, fade(Ink::BLACK, black));
        }
        canvas.restore();
        canvas.restore();
    }

    fn bar(&self, p: &Painter<'_>, (w, h): (f32, f32), progress: f32) {
        let (now, dress) = (self.now, &self.dress);
        let bar = area(w * 0.25, h - 46., w * 0.5, 3.);
        p.rect(bar.x, bar.y, bar.w, bar.h, rgba(255, 255, 255, 30));
        let end = bar.x + bar.w * progress;
        if progress > 0. {
            let fill = linear((bar.x, 0.), (end, 0.), &[(0., dress.second), (1., dress.accent)]);
            p.canvas.draw_rect(Bounds::new(bar.x, bar.y, end, bar.bottom()), &p.paint(fill));
        }
        p.glow((end, bar.cy()), 14., dress.accent.with_a(180));

        let face = Face { hand: Hand::Mono, size: 11., weight: 400, spacing: 1. };
        let step = match progress {
            ..0.25 => 0,
            ..0.5 => 1,
            ..0.75 => 2,
            ..0.98 => 3,
            _ => 4,
        };
        let cursor = if ((now / 400.) as i32) % 2 == 0 { " _" } else { "" };
        let above = area(bar.x, bar.y - 22., bar.w, 16.);
        let below = area(bar.x, bar.bottom() + 6., bar.w, 16.);
        let white = |a: u8| rgba(255, 255, 255, a);
        write(p, above, Side::Left, &format!("{}{cursor}", dress.steps[step]), face, white(170));
        write(p, above, Side::Right, &format!("{}%", (progress * 100.) as i32), face, white(170));
        write(p, below, Side::Left, "CLICK TO SKIP", face, white(70));
        let version = fade(dress.second, 0.9 * since(now, 1300., 400.));
        write(p, below, Side::Right, concat!("VERSION ", env!("CARGO_PKG_VERSION")), face, version);
    }
}

/// Over everything else when the launcher starts
#[derive(PartialEq)]
pub struct Splash;

impl Component for Splash {
    fn render(&self) -> impl IntoElement {
        let animated = crate::motion::use_animations_enabled();
        let mut look = use_state(|| take().filter(|_| animated));
        let shown = *look.read();
        rect().maybe_child(shown.map(|look_now| Playing { look: look_now, over: (move |()| look.set(None)).into() }))
    }
}

#[derive(PartialEq)]
struct Playing {
    look: Look,
    over: EventHandler<()>,
}

impl Component for Playing {
    fn render(&self) -> impl IntoElement {
        let look = self.look;
        let over = self.over.clone();
        let mut frame = use_state(|| 0u32);
        let scene = use_hook(|| Rc::new(RefCell::new(Scene::new(look))));
        let ended = use_hook(|| Rc::new(Cell::new(false)));
        let moved = scene.clone();
        use_hook(move || {
            spawn(async move {
                // from the first frame on, however long it took to get there
                let start = Instant::now();
                while !ended.get() {
                    tokio::time::sleep(FRAME).await;
                    moved.borrow_mut().now = start.elapsed().as_secs_f32() * 1000.;
                    if moved.borrow().over() {
                        ended.set(true);
                        over.call(());
                        return;
                    }
                    let next = frame.peek().wrapping_add(1);
                    frame.set(next);
                }
            });
        });
        use_overlay_claim_when(true);

        // something went wrong, and that has to be seen
        let trouble = use_launcher().error.is_some();
        let gives_way = scene.clone();
        use_side_effect_with_deps(&trouble, move |trouble| {
            if *trouble {
                gives_way.borrow_mut().skip();
            }
        });

        let a11y = use_a11y();
        let now = *frame.read();
        let painted = scene.clone();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let _ = now;
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            painted.borrow().paint(canvas, (ctx.size.width, ctx.size.height));
        });
        let (by_mouse, by_key) = (scene.clone(), scene);
        rect()
            .position(Position::new_global().top(0.).left(0.))
            .layer(Layer::Overlay)
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .background(render)
            .a11y_id(a11y)
            .a11y_auto_focus(true)
            .a11y_focusable(true)
            .a11y_alt(t("brthrhd.splash.skip"))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                by_mouse.borrow_mut().skip();
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                e.stop_propagation();
                by_key.borrow_mut().skip();
            })
    }
}

#[cfg(test)]
mod tests {
    use skia_safe::{EncodedImageFormat, surfaces};

    use super::*;

    /// With BRTHRHD_PICTURES set to a folder it keeps what it drew there.
    #[test]
    fn everything_can_be_drawn() {
        let folder = std::env::var_os("BRTHRHD_PICTURES").map(std::path::PathBuf::from);
        for look in [Look::Standard, Look::Tungsten, Look::Platinum] {
            for size in [(1200, 800), (500, 900)] {
                let mut scene = Scene::new(look);
                assert!(scene.dress.art.is_some());
                for now in (0..3000).step_by(200) {
                    scene.now = now as f32;
                    assert!(!scene.over());
                    let mut surface = surfaces::raster_n32_premul(size).unwrap();
                    scene.paint(surface.canvas(), (size.0 as f32, size.1 as f32));
                    if let Some(folder) = &folder {
                        let png = surface.image_snapshot().encode(None, EncodedImageFormat::PNG, None).unwrap();
                        std::fs::write(folder.join(format!("Splash-{look:?}-{}-{now:04}.png", size.0)), png.as_bytes()).unwrap();
                    }
                }
                scene.now = LONG;
                assert!(scene.over());
            }
        }
    }

    #[test]
    fn it_can_be_skipped() {
        let mut scene = Scene::new(Look::Standard);
        scene.now = 500.;
        assert!((scene.cover() - 1.).abs() < 1e-6);
        scene.skip();
        scene.now = 700.;
        scene.skip();
        assert!(scene.cover() < 0.9 && !scene.over());
        scene.now = 850.;
        assert!(scene.over());
        // the last bit of it isn't made longer
        let mut late = Scene::new(Look::Standard);
        late.now = LONG - 50.;
        late.skip();
        late.now = LONG;
        assert!(late.over());
    }
}
