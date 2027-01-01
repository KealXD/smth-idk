//! What is behind the lobby
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use brthrhd::settings::{Backdrop, ImageFit, Look};
use freya::prelude::{Bytes, *};
use skia_safe::image::CachingHint;
use skia_safe::{
    AlphaType, Color as Ink, ColorType, Data, Image, ImageInfo, Paint, SamplingOptions, TileMode, image_filters, surfaces,
};

use super::paint::{Dice, Painter, art, hsl, hue_of, linear, radial, rgb, rgba};
use crate::theme::colors;

/// Whether the lobby brings its own background, instead of the art of the picked instance
pub fn own_backdrop() -> bool {
    let home = &crate::use_settings_snapshot().settings.brthrhd.home;
    home.lobby && home.backdrop != Backdrop::Artwork
}

#[derive(Clone, PartialEq)]
struct Scene {
    backdrop: Backdrop,
    look: Look,
    image: Option<PathBuf>,
    fit: ImageFit,
    dim: u8,
    blur: u8,
    solid: Ink,
    accent: Ink,
    dark: bool,
}

/// Fills its parent; drawn once and kept until something about it changes.
#[derive(PartialEq, Clone, Copy)]
pub struct LobbyBackdrop {
    /// A page hides all of it, so there is nothing to draw
    pub covered: bool,
}

#[derive(Default)]
struct Kept {
    image: Option<(PathBuf, Option<Image>)>,
    drawn: Option<(Scene, (i32, i32), Image)>,
    judged: Option<(Scene, (i32, i32), usize, [Ink; 2])>,
}

thread_local! {
    /// The window and an open full page show the same one.
    static KEPT: Rc<RefCell<Kept>> = Rc::default();
}

impl Component for LobbyBackdrop {
    fn render(&self) -> impl IntoElement {
        let scene = use_scene();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            let (w, h) = (ctx.size.width, ctx.size.height);
            let scale = canvas.local_to_device_as_3x3().scale_x().max(0.1);
            let pixels = ((w * scale).round() as i32, (h * scale).round() as i32);
            if pixels.0 < 1 || pixels.1 < 1 {
                return;
            }
            KEPT.with(|kept| {
                let mut kept = kept.borrow_mut();
                if kept.drawn.as_ref().is_none_or(|(was, size, _)| *was != scene || *size != pixels) {
                    let picture = picture_of(&mut kept.image, scene.image.as_ref());
                    let drawn = draw(&scene, picture.as_ref(), pixels, scale);
                    kept.drawn = drawn.map(|image| (scene.clone(), pixels, image));
                }
                if let Some((_, _, image)) = &kept.drawn {
                    Painter::new(canvas).image(image, 0., 0., w, h);
                }
            });
        });
        rect()
            .expanded()
            .position(Position::new_absolute())
            .interactive(false)
            .background(colors::page())
            .maybe(!self.covered, |el| el.child(rect().expanded().background(render)))
    }
}

fn use_scene() -> Scene {
    let snapshot = crate::use_settings_snapshot();
    let home = &snapshot.settings.brthrhd.home;
    let screenshot = use_latest_screenshot(home.backdrop == Backdrop::Screenshot);
    let brand = colors::brand();
    let solid = brthrhd::name_colours::from_hex(home.solid.trim_start_matches('#')).unwrap_or([0x15, 0x13, 0x1d]);
    Scene {
        backdrop: home.backdrop,
        look: super::look::active(),
        image: match home.backdrop {
            Backdrop::Image => home.image.clone(),
            Backdrop::Screenshot => screenshot,
            _ => None,
        },
        fit: home.image_fit,
        dim: home.dim.min(100),
        blur: home.blur.min(60),
        solid: rgb(solid[0], solid[1], solid[2]),
        accent: rgb(brand.r(), brand.g(), brand.b()),
        dark: !colors::is_light(),
    }
}

/// Colours for what's written on the background itself, without a card under it
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Writing {
    pub main: Color,
    pub soft: Color,
    /// Behind the letters on a picture, where it can be light in one place and dark in the next
    halo: Option<Color>,
}

impl Writing {
    pub fn halo(&self) -> Option<TextShadow> {
        self.halo.map(|color| TextShadow::new(color, (0., 0.), 3.))
    }
}

/// How far down the shade under the menu reaches
const MENU_SHADE: f32 = 94.;

/// Where the lobby writes on the background: the greeting at the top and "Quick play" at the bottom, which are as far from
/// the window's edges whatever its size. In parts of its height.
fn written_on(height: f32) -> [(f32, f32); 2] {
    let part = |y: f32| (y / height.max(1.)).clamp(0., 1.);
    [(part(92.), part(160.)), (part(height - 130.), part(height - 85.))]
}

/// The theme's own colours wherever they can be read, or else light or dark ones: for the top and for the bottom
pub fn use_writing() -> [Writing; 2] {
    let scene = use_scene();
    let art = crate::layout::use_home_art();
    let size = *Platform::get().current_window().root_size.read();
    // a tenth of the size will do, and it needn't be looked at again for every pixel a window grows
    let pixels = ((size.width / 50.).round().max(1.) as i32 * 5, (size.height / 50.).round().max(1.) as i32 * 5);
    let which = if scene.backdrop == Backdrop::Artwork { art.as_ptr() as usize } else { 0 };
    let behind = KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some((_, _, _, means)) =
            kept.judged.as_ref().filter(|(was, size, of, _)| *was == scene && *size == pixels && *of == which)
        {
            return *means;
        }
        let (picture, scene_of_it) = if scene.backdrop == Backdrop::Artwork {
            // it's shown as it is
            let plain = Scene { backdrop: Backdrop::Image, fit: ImageFit::Cover, dim: 0, blur: 0, ..scene.clone() };
            (Image::from_encoded(Data::new_copy(&art)), plain)
        } else {
            (picture_of(&mut kept.image, scene.image.as_ref()), scene.clone())
        };
        let small = draw(&scene_of_it, picture.as_ref(), pixels, 0.1);
        let means = written_on(size.height).map(|band| {
            small.as_ref().and_then(|image| mean(image, band)).unwrap_or(if scene.dark { Ink::BLACK } else { Ink::WHITE })
        });
        kept.judged = Some((scene.clone(), pixels, which, means));
        means
    });
    let busy = matches!(scene.backdrop, Backdrop::Artwork | Backdrop::Image | Backdrop::Screenshot);
    behind.map(|behind| writing_on(behind, busy))
}

/// The average colour of a part of the image's height
fn mean(image: &Image, band: (f32, f32)) -> Option<Ink> {
    let (w, h) = (image.width(), image.height());
    let from = ((h as f32 * band.0) as i32).clamp(0, (h - 1).max(0));
    let to = ((h as f32 * band.1).ceil() as i32).min(h);
    let info = ImageInfo::new((w, (to - from).max(1)), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut pixels = vec![0u8; info.compute_min_byte_size()];
    if !image.read_pixels(&info, &mut pixels, info.min_row_bytes(), (0, from), CachingHint::Disallow) {
        return None;
    }
    let count = (pixels.len() / 4).max(1) as u32;
    let part = |at: usize| (pixels.iter().skip(at).step_by(4).map(|&v| u32::from(v)).sum::<u32>() / count) as u8;
    Some(rgb(part(0), part(1), part(2)))
}

fn writing_on(behind: Ink, busy: bool) -> Writing {
    let behind = Color::from_rgb(behind.r(), behind.g(), behind.b());
    let reads = |ink: Color| colors::contrast_ratio(ink, behind);
    let (own, dark) = (colors::fg_primary(), Color::from_rgb(22, 20, 30));
    let other = if reads(Color::WHITE) > reads(dark) { Color::WHITE } else { dark };
    let main = if reads(own) >= 4.5 || reads(own) >= reads(other) { own } else { other };
    let soft = if main == own && reads(colors::fg_secondary()) >= 3.5 { colors::fg_secondary() } else { main.with_a(215) };
    let light = reads(Color::WHITE) >= reads(dark);
    Writing {
        main,
        soft,
        halo: busy.then(|| if light { Color::from_argb(150, 0, 0, 0) } else { Color::from_argb(150, 255, 255, 255) }),
    }
}

/// The newest screenshot of the picked instance
fn use_latest_screenshot(wanted: bool) -> Option<PathBuf> {
    let clusters = crate::hooks::settled_or_loading(&crate::hooks::use_clusters()).unwrap_or_default();
    let active = *crate::hooks::use_active_cluster_id().read();
    let dir = crate::utils::home_cluster(&clusters, active)
        .filter(|_| wanted)
        .and_then(|cluster| cluster.game_dir().ok())
        .map(|dir| dir.join("screenshots"));
    let mut found = use_state(|| None::<PathBuf>);
    use_side_effect_with_deps(&dir, move |dir| {
        let dir = dir.clone();
        spawn(async move {
            let newest = match dir {
                Some(dir) => crate::launcher::off_ui_blocking(move || newest_picture(&dir)).await,
                None => None,
            };
            found.set_if_modified(newest);
        });
    });
    found.read().clone()
}

fn newest_picture(dir: &std::path::Path) -> Option<PathBuf> {
    let files = std::fs::read_dir(dir).ok()?.flatten();
    let pictures = files.filter(|f| {
        let kind = f.path().extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
        matches!(kind.as_str(), "png" | "jpg" | "jpeg")
    });
    pictures.max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok()).map(|f| f.path())
}

fn picture_of(kept: &mut Option<(PathBuf, Option<Image>)>, path: Option<&PathBuf>) -> Option<Image> {
    let path = path?;
    if kept.as_ref().is_none_or(|(was, _)| was != path) {
        let image = std::fs::read(path)
            .inspect_err(|err| tracing::warn!("couldn't read the lobby's background {}: {err}", path.display()))
            .ok()
            .and_then(|bytes| Image::from_encoded(Data::new_copy(&Bytes::from(bytes))))
            .and_then(|image| image.make_raster_image(None, None));
        *kept = Some((path.clone(), image));
    }
    kept.as_ref().and_then(|(_, image)| image.clone())
}

fn draw(scene: &Scene, picture: Option<&Image>, pixels: (i32, i32), scale: f32) -> Option<Image> {
    let info = ImageInfo::new_n32_premul(pixels, None);
    let mut surface = surfaces::raster(&info, None, None)?;
    let (w, h) = (pixels.0 as f32 / scale, pixels.1 as f32 / scale);
    let canvas = surface.canvas();
    canvas.scale((scale, scale));
    let p = Painter::new(canvas);
    p.rect(0., 0., w, h, if scene.dark { rgb(12, 11, 18) } else { rgb(240, 240, 246) });
    match scene.backdrop {
        Backdrop::Solid => p.rect(0., 0., w, h, scene.solid),
        Backdrop::Sunset | Backdrop::Night | Backdrop::Cherry | Backdrop::Nether | Backdrop::End => {
            scenery(&p, w, h, scene.backdrop);
        }
        Backdrop::Image | Backdrop::Screenshot if picture.is_some() => {
            fitted(&p, picture?, w, h, scene.fit);
        }
        _ => match scene.look {
            Look::Platinum | Look::Tungsten => field(&p, w, h, scene.look, scene.dark),
            Look::Standard => hills(&p, w, h, scene.accent, scene.dark),
        },
    }
    if scene.blur > 0 {
        let sharp = surface.image_snapshot();
        let sigma = f32::from(scene.blur) * scale * 0.6;
        let mut soft = Paint::default();
        soft.set_image_filter(image_filters::blur((sigma, sigma), TileMode::Clamp, None, None));
        let canvas = surface.canvas();
        canvas.save();
        canvas.reset_matrix();
        canvas.draw_image_with_sampling_options(&sharp, (0, 0), SamplingOptions::default(), Some(&soft));
        canvas.restore();
    }
    let p = Painter::new(surface.canvas());
    if scene.dim > 0 {
        let tone = if scene.dark { 0 } else { 255 };
        p.rect(0., 0., w, h, rgba(tone, tone, tone, (u32::from(scene.dim) * 255 / 100) as u8));
    }
    // so what stands at the edges stays readable on a busy picture
    let edge = rgba(0, 0, 0, if scene.dark { 110 } else { 40 });
    let shade = radial((w / 2., h / 2.), w.max(h) * 0.75, &[(0.55, Ink::TRANSPARENT), (1., edge)]);
    p.rect(0., 0., w, h, shade);
    // the menu is light and see-through in the dark themes, so it needs something dark under it
    if scene.dark {
        let top = mean(&surface.image_snapshot(), (0., 0.11)).map_or(0., brightness);
        let strength = ((top - 45.) / 110.).clamp(0., 1.);
        if strength > 0. {
            let at = |most: f32| rgba(9, 9, 15, (most * strength) as u8);
            let shade = linear((0., 0.), (0., MENU_SHADE), &[(0., at(235.)), (0.72, at(205.)), (1., at(0.))]);
            Painter::new(surface.canvas()).rect(0., 0., w, MENU_SHADE, shade);
        }
    }
    Some(surface.image_snapshot())
}

/// How bright a colour looks, up to 255
fn brightness(ink: Ink) -> f32 {
    f32::from(ink.r()) * 0.3 + f32::from(ink.g()) * 0.59 + f32::from(ink.b()) * 0.11
}

fn fitted(p: &Painter<'_>, image: &Image, w: f32, h: f32, fit: ImageFit) {
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let centred = |w2: f32, h2: f32| p.image(image, (w - w2) / 2., (h - h2) / 2., w2, h2);
    match fit {
        ImageFit::Stretch => p.image(image, 0., 0., w, h),
        ImageFit::Center => centred(iw, ih),
        ImageFit::Cover => {
            let k = (w / iw).max(h / ih);
            centred(iw * k, ih * k);
        }
        ImageFit::Contain => {
            let k = (w / iw).min(h / ih);
            centred(iw * k, ih * k);
        }
        ImageFit::Tile => {
            for row in 0..(h / ih).ceil() as usize {
                for column in 0..(w / iw).ceil() as usize {
                    p.image(image, column as f32 * iw, row as f32 * ih, iw, ih);
                }
            }
        }
    }
}

/// Platinum: black, the V large and faint, fine silver diagonals. Tungsten: navy with the flag and steel ones. In the
/// light themes they are engraved in silver and pale steel.
fn field(p: &Painter<'_>, w: f32, h: f32, look: Look, dark: bool) {
    let platinum = look == Look::Platinum;
    let (ground, name, faint) = match (platinum, dark) {
        (true, true) => (rgb(4, 4, 5), "backdrop-platinum", 0.16),
        (true, false) => (rgb(240, 241, 244), "backdrop-platinum", 0.10),
        (false, true) => (rgb(8, 16, 38), "backdrop-tungsten", 0.30),
        (false, false) => (rgb(232, 238, 249), "backdrop-tungsten", 0.13),
    };
    p.rect(0., 0., w, h, ground);
    if let Some(art) = art(name) {
        fitted(&p.faded(faint), &art, w, h, ImageFit::Cover);
    }
    let gap = if platinum { 22. } else { 26. };
    let line = match (platinum, dark) {
        (true, true) => rgba(255, 255, 255, 10),
        (false, true) => rgba(170, 200, 255, 12),
        (true, false) => rgba(0, 0, 0, 9),
        (false, false) => rgba(30, 60, 130, 12),
    };
    let mut x = -h;
    while x < w {
        let (from, to) = if platinum { (h, 0.) } else { (0., h) };
        p.line((x, from), (x + h, to), 1., line);
        x += gap;
    }
}

/// Blocky hills under a sky in the accent colour
fn hills(p: &Painter<'_>, w: f32, h: f32, accent: Ink, dark: bool) {
    let hue = hue_of(accent).unwrap_or(260.);
    let sky = if dark {
        [(0., hsl(hue, 60, 14)), (0.55, hsl(hue + 20., 55, 26)), (1., hsl(hue + 35., 45, 18))]
    } else {
        [(0., hsl(hue, 90, 236)), (0.6, hsl(hue + 20., 80, 222)), (1., hsl(hue + 35., 60, 205))]
    };
    p.rect(0., 0., w, h, linear((0., 0.), (0., h), &sky));
    // behind where the players stand
    let light = accent.with_a(if dark { 95 } else { 70 });
    let glow = radial((w * 0.42, h * 0.38), w.max(h) * 0.45, &[(0., light), (1., accent.with_a(0))]);
    p.rect(0., 0., w, h, glow);

    let p = p.blocky();
    let mut dice = Dice::new(0x05ee_d1e5);
    for _ in 0..((w * h / 9000.) as usize).clamp(40, 400) {
        let (x, y) = (dice.roll() * w, dice.roll() * h * 0.62);
        let size = 1. + dice.below(3) as f32;
        let color = if dark { Ink::WHITE } else { super::paint::mix(accent, Ink::BLACK, 0.35) };
        p.rect(x, y, size, size, color.with_a((25. + dice.roll() * 110.) as u8));
    }
    let block = (h / 34.).floor().max(14.);
    let layers = [(0.62, 5f32, [30, 200]), (0.73, 4., [20, 175]), (0.84, 3., [12, 150])];
    for (index, (base, rise, lightness)) in layers.into_iter().enumerate() {
        let mut outline = vec![(0., h)];
        let mut height = dice.roll() * rise;
        let mut last = None;
        for column in 0..=(w / block) as usize + 1 {
            // a random walk, pulled back towards the middle
            height += (dice.roll() - 0.5) * 1.6 - (height - rise / 2.) * 0.12;
            height = height.clamp(0., rise);
            let top = (h * base - height.round() * block).floor();
            let x = column as f32 * block;
            outline.push((x, last.unwrap_or(top)));
            outline.push((x, top));
            last = Some(top);
        }
        outline.push((outline[outline.len() - 1].0, h));
        let tone = lightness[usize::from(!dark)];
        p.shape(&outline, hsl(hue + 10. * index as f32, if dark { 35 } else { 30 }, tone));
        if index > 0 {
            // the accent catches the edge of the near ones
            let edge = accent.with_a(if dark { 70 + 40 * index as u8 } else { 90 });
            p.stroke(&super::paint::polygon(&outline), (block / 6.).floor().max(2.), edge);
        }
    }
}

struct Blocks<'a> {
    p: Painter<'a>,
    w: f32,
    h: f32,
    /// The size of a block
    b: f32,
}

/// Smooth hills from a few sines
fn hill(x: f32, seed: f32) -> f32 {
    0.5 * (x * 1.3 + seed).sin() + 0.3 * (x * 3.1 + seed * 2.1).sin() + 0.2 * (x * 7.3 + seed * 3.7).sin()
}

impl Blocks<'_> {
    fn snap(&self, v: f32) -> f32 {
        (v / self.b).floor() * self.b
    }

    /// The left edge of every column
    fn columns(&self) -> impl Iterator<Item = f32> + use<> {
        let b = self.b;
        (0..(self.w / b).ceil() as usize).map(move |c| c as f32 * b)
    }

    fn sky(&self, stops: &[(f32, Ink)]) {
        self.p.rect(0., 0., self.w, self.h, linear((0., 0.), (0., self.h), stops));
    }

    fn glow(&self, at: (f32, f32), radius: f32, color: Ink) {
        Painter { smooth: true, ..self.p }.glow(at, radius, color);
    }

    /// A ridge of block columns; returns the top of each, for putting things on it.
    fn ridge(&self, base: f32, rise: f32, seed: f32, stretch: f32, body: Ink, top: Option<Ink>) -> Vec<f32> {
        let column = |x: f32| {
            let y = self.snap(self.h * (base - rise * hill(x / self.w * stretch, seed)));
            self.p.rect(x, y, self.b, self.h - y, body);
            if let Some(top) = top {
                self.p.rect(x, y, self.b, self.b, top);
            }
            y
        };
        self.columns().map(column).collect()
    }

    fn stars(&self, count: usize, down_to: f32, seed: u32, tint: Ink) {
        let mut dice = Dice::new(seed);
        for _ in 0..count {
            let (x, y) = (dice.roll() * self.w, dice.roll() * self.h * down_to);
            let size = if dice.roll() < 0.15 { (self.b / 3.).max(2.) } else { (self.b / 5.).max(1.) };
            self.p.rect(x.floor(), y.floor(), size.floor(), size.floor(), tint.with_a((90. + dice.roll() * 165.) as u8));
        }
    }

    /// A long row with a shorter one on top
    fn cloud(&self, x: f32, y: f32, blocks: f32, color: Ink, under: Ink) {
        let (b, x, y) = (self.b, self.snap(self.w * x), self.snap(self.h * y));
        self.p.rect(x, y, blocks * b, b * 2., color);
        self.p.rect(x + b * 2., y - b, (blocks - 4.) * b, b, color);
        self.p.rect(x + b, y + b * 2., (blocks - 2.) * b, b / 2., under);
    }

    fn pines(&self, tops: &[f32], first: usize, every: usize, size: usize, color: Ink) {
        let b = self.b;
        for (column, ground) in tops.iter().enumerate().skip(first).step_by(every) {
            let x = column as f32 * b;
            let size = size as f32;
            self.p.rect(x + size * b / 2. - b / 2., ground - b * 2., b, b * 2., color);
            let mut width = size;
            while width > 0. {
                let row = size - width;
                self.p.rect(x + (size - width) * b / 2., ground - b * (3. + row), width * b, b, color);
                width -= 1.;
            }
        }
    }

    fn cherry_tree(&self, x: f32, ground: f32, seed: u32) {
        let mut dice = Dice::new(seed);
        let b = self.b;
        let pinks = [rgb(244, 167, 198), rgb(248, 196, 218), rgb(233, 143, 182)];
        self.p.rect(x, ground - b * 5., b, b * 5., rgb(92, 58, 46));
        self.p.rect(x + b, ground - b * 4., b, b, rgb(92, 58, 46));
        for row in 0..3 {
            let half = if row == 2 { 2 } else { 3 };
            for column in -half..=half {
                let pink = pinks[dice.below(3)];
                self.p.rect(x + column as f32 * b, ground - b * (6 + row) as f32, b, b, pink);
            }
        }
    }

    /// A floating island: a flat top, tapering below
    fn island(&self, centre: f32, top: f32, half: f32, face: Ink, side: Ink, seed: u32) {
        let mut dice = Dice::new(seed);
        let b = self.b;
        self.p.rect(centre - half * b, top, half * 2. * b, b, face);
        let (mut half, mut y) = (half, top + b);
        while half > 0. {
            self.p.rect(centre - half * b, y, half * 2. * b, b, side);
            half -= 1. + dice.below(2) as f32;
            y += b;
        }
    }

    fn sunset(&self) {
        let (w, h) = (self.w, self.h);
        self.sky(&[(0., rgb(36, 26, 74)), (0.3, rgb(122, 59, 120)), (0.45, rgb(224, 105, 122)), (0.56, rgb(247, 163, 92))]);
        self.glow((w * 0.62, h * 0.46), h * 0.45, rgba(255, 196, 120, 150));
        let sun = self.snap(h * 0.15);
        let (x, y) = (self.snap(w * 0.62) - sun / 2., self.snap(h * 0.46) - sun / 2.);
        self.p.rect(x, y, sun, sun, rgb(255, 222, 150));
        self.cloud(0.08, 0.2, 12., rgba(246, 182, 170, 170), rgba(190, 110, 140, 150));
        self.cloud(0.5, 0.12, 16., rgba(246, 182, 170, 140), rgba(190, 110, 140, 130));
        self.cloud(0.82, 0.3, 9., rgba(250, 200, 170, 160), rgba(200, 120, 130, 140));
        self.ridge(0.5, 0.08, 1., 2.2, rgb(138, 74, 122), None);
        self.ridge(0.56, 0.06, 3., 3., rgb(90, 47, 94), None);
        let tops = self.ridge(0.64, 0.03, 5., 4., rgb(42, 24, 56), Some(rgb(64, 44, 84)));
        self.pines(&tops, 3, 11, 4, rgb(30, 16, 40));
    }

    fn night(&self) {
        let (w, h) = (self.w, self.h);
        self.sky(&[(0., rgb(3, 6, 18)), (0.35, rgb(11, 20, 48)), (0.55, rgb(26, 42, 85))]);
        self.stars(260, 0.55, 7, rgb(235, 240, 255));
        let moon = self.snap(h * 0.1);
        let (x, y) = (self.snap(w * 0.2), self.snap(h * 0.16));
        self.glow((x + moon / 2., y + moon / 2.), moon * 2.2, rgba(200, 210, 255, 70));
        self.p.rect(x, y, moon, moon, rgb(236, 234, 219));
        self.p.rect(x + moon / 5., y + moon / 4., moon / 4., moon / 4., rgb(205, 203, 190));
        self.p.rect(x + moon * 0.6, y + moon * 0.6, moon / 5., moon / 5., rgb(205, 203, 190));
        self.ridge(0.48, 0.08, 2., 2., rgb(20, 33, 63), None);
        let middle = self.ridge(0.55, 0.06, 4., 3.2, rgb(13, 23, 48), None);
        self.pines(&middle, 6, 9, 3, rgb(10, 18, 38));
        let tops = self.ridge(0.64, 0.03, 6., 4.5, rgb(7, 13, 29), Some(rgb(12, 22, 44)));
        self.pines(&tops, 2, 7, 5, rgb(5, 9, 22));
    }

    fn cherry(&self) {
        let (w, h, b) = (self.w, self.h, self.b);
        self.sky(&[(0., rgb(120, 186, 245)), (0.32, rgb(190, 224, 255)), (0.52, rgb(255, 225, 238))]);
        self.glow((w * 0.82, h * 0.12), h * 0.3, rgba(255, 255, 240, 170));
        self.cloud(0.12, 0.16, 14., rgba(255, 255, 255, 220), rgba(220, 230, 245, 200));
        self.cloud(0.55, 0.26, 10., rgba(255, 255, 255, 200), rgba(220, 230, 245, 180));
        self.ridge(0.49, 0.07, 1.5, 2., rgb(156, 199, 160), None);
        let middle = self.ridge(0.55, 0.05, 3.5, 3., rgb(118, 178, 122), Some(rgb(138, 196, 136)));
        for (column, ground) in middle.iter().enumerate().skip(4).step_by(13) {
            self.cherry_tree(column as f32 * b, *ground, 11 + column as u32);
        }
        let tops = self.ridge(0.64, 0.03, 5.5, 4., rgb(84, 148, 90), Some(rgb(106, 170, 104)));
        for (column, ground) in tops.iter().enumerate().skip(9).step_by(17) {
            self.cherry_tree(column as f32 * b, *ground, 31 + column as u32);
        }
        let mut dice = Dice::new(5);
        let petal = (b / 3.).floor().max(2.);
        for _ in 0..90 {
            let (x, y) = (dice.roll() * w, dice.roll() * h * 0.9);
            self.p.rect(x.floor(), y.floor(), petal, petal, rgba(244, 167, 198, 200));
        }
    }

    fn nether(&self) {
        let (w, h, b) = (self.w, self.h, self.b);
        self.sky(&[(0., rgb(18, 3, 3)), (0.32, rgb(58, 10, 6)), (0.55, rgb(122, 28, 10))]);
        let mut dice = Dice::new(3);
        for x in self.columns() {
            // hanging from the ceiling
            let long = 0.03 + 0.1 * (hill(x / w * 5., 9.) + 0.2).max(0.) * dice.roll();
            self.p.rect(x, 0., b, self.snap(h * long) + b, rgb(40, 7, 7));
        }
        self.glow((w * 0.5, h * 0.75), h * 0.6, rgba(255, 110, 30, 110));
        self.ridge(0.46, 0.09, 2.5, 2.5, rgb(74, 14, 12), None);
        self.ridge(0.54, 0.06, 4.5, 3.5, rgb(51, 9, 8), None);
        let lava = self.snap(h * 0.6);
        let burning = linear((0., lava), (0., h), &[(0., rgb(255, 150, 40)), (1., rgb(214, 60, 10))]);
        self.p.rect(0., lava, w, h - lava, burning);
        for _ in 0..60 {
            let (x, y) = (self.snap(dice.roll() * w), self.snap(lava + dice.roll() * (h - lava)));
            self.p.rect(x, y, b, b, rgba(255, 200, 80, 120));
        }
        // the ledge the players stand on
        for x in self.columns() {
            let t = x / w;
            if (t - 0.3).abs() < 0.3 + 0.04 * hill(t * 9., 2.) {
                let y = self.snap(h * (0.64 - 0.02 * hill(t * 6., 7.)));
                self.p.rect(x, y, b, h - y, rgb(36, 6, 6));
                self.p.rect(x, y, b, b, rgb(66, 14, 12));
            }
        }
        let ember = (b / 3.).floor().max(2.);
        for _ in 0..70 {
            let (x, y) = (dice.roll() * w, dice.roll() * h * 0.8);
            self.p.rect(x.floor(), y.floor(), ember, ember, rgba(255, 160, 60, (80. + dice.roll() * 150.) as u8));
        }
    }

    fn end(&self) {
        let (w, h, b) = (self.w, self.h, self.b);
        self.sky(&[(0., rgb(5, 3, 10)), (0.55, rgb(18, 10, 32)), (1., rgb(30, 18, 51))]);
        self.stars(200, 1., 11, rgb(225, 205, 255));
        let (face, side) = (rgb(220, 214, 160), rgb(184, 176, 122));
        for (x, y, half, seed) in [(0.15, 0.3, 5., 1), (0.86, 0.22, 4., 2), (0.62, 0.36, 3., 3)] {
            self.island(self.snap(w * x), self.snap(h * y), half, face, side, seed);
        }
        // the island the players stand on, with obsidian pillars and crystals
        let top = self.snap(h * 0.64);
        self.island(w / 2., top, (w / b / 2.).floor() + 2., face, rgb(150, 143, 98), 4);
        for (i, at) in [0.08, 0.24, 0.78, 0.93].into_iter().enumerate() {
            let x = self.snap(w * at);
            let high = self.snap(h * (0.22 + 0.06 * (i % 2) as f32));
            self.p.rect(x, top - high, b * 3., high, rgb(46, 30, 68));
            self.p.rect(x, top - high, b, high, rgb(66, 46, 96));
            self.glow((x + b * 1.5, top - high - b), b * 4., rgba(200, 140, 255, 140));
            self.p.rect(x + b, top - high - b * 2., b, b, rgb(240, 200, 255));
        }
    }
}

fn scenery(p: &Painter<'_>, w: f32, h: f32, which: Backdrop) {
    let scene = Blocks {
        p: p.blocky(),
        w,
        h,
        b: (h / 48.).floor().max(3.),
    };
    match which {
        Backdrop::Night => scene.night(),
        Backdrop::Cherry => scene.cherry(),
        Backdrop::Nether => scene.nether(),
        Backdrop::End => scene.end(),
        _ => scene.sunset(),
    }
    let deep = rgba(0, 0, 0, if which == Backdrop::Cherry { 70 } else { 120 });
    let shade = linear((0., h * 0.62), (0., h), &[(0., Ink::TRANSPARENT), (1., deep)]);
    p.rect(0., h * 0.62, w, h * 0.38, shade);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn greeting_on(backdrop: Backdrop, dark: bool, dim: u8) -> Ink {
        let scene = Scene {
            backdrop,
            look: Look::Standard,
            image: None,
            fit: ImageFit::Cover,
            dim,
            blur: 0,
            solid: rgb(29, 58, 47),
            accent: rgb(124, 58, 237),
            dark,
        };
        mean(&draw(&scene, None, (120, 80), 0.1).unwrap(), written_on(800.)[0]).unwrap()
    }

    #[test]
    fn sees_what_is_behind_the_writing() {
        for dark in [true, false] {
            assert!(brightness(greeting_on(Backdrop::Night, dark, 0)) < 40.);
            assert!(brightness(greeting_on(Backdrop::Nether, dark, 0)) < 60.);
            assert!(brightness(greeting_on(Backdrop::Solid, dark, 0)) < 60.);
            assert!(brightness(greeting_on(Backdrop::Cherry, dark, 0)) > 110.);
        }
        assert!(brightness(greeting_on(Backdrop::Hills, false, 25)) > 190.);
        assert!(brightness(greeting_on(Backdrop::Hills, true, 25)) < 60.);
    }

    #[test]
    fn the_menu_can_be_read_on_a_bright_scene() {
        let bright = Scene {
            backdrop: Backdrop::Solid,
            look: Look::Standard,
            image: None,
            fit: ImageFit::Cover,
            dim: 0,
            blur: 0,
            solid: Ink::WHITE,
            accent: rgb(124, 58, 237),
            dark: true,
        };
        let menu = |scene: &Scene| brightness(mean(&draw(scene, None, (120, 80), 0.1).unwrap(), (0., 0.1)).unwrap());
        assert!(menu(&bright) < 70., "{}", menu(&bright));
        // the light themes have a bar of their own
        assert!(menu(&Scene { dark: false, ..bright }) > 200.);
    }

    #[test]
    fn looks_where_it_writes_in_any_window() {
        for height in [1.0_f32, 90., 200., 560., 800., 2160.] {
            let image = draw(&Scene { backdrop: Backdrop::Night, look: Look::Standard, image: None, fit: ImageFit::Cover,
                dim: 0, blur: 0, solid: Ink::BLACK, accent: Ink::BLACK, dark: true }, None, (60, (height / 10.).max(1.) as i32), 0.1);
            for band in written_on(height) {
                assert!(mean(image.as_ref().unwrap(), band).is_some(), "{height}");
            }
        }
        let [(top, _), (bottom, _)] = written_on(2160.);
        assert!(((top * 2160.).round(), (bottom * 2160.).round()) == (92., 2030.));
    }

    #[test]
    fn writes_so_that_it_can_be_read() {
        for step in 0..=15u8 {
            let grey = step * 17;
            let behind = Color::from_rgb(grey, grey, grey);
            let on = writing_on(rgb(grey, grey, grey), false);
            assert!(colors::contrast_ratio(on.main, behind) >= 4.4, "{grey}");
        }
    }
}
