//! Where players draw a cape of their own, pixel by pixel or from a picture
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use brthrhd::cape::{FACE, Import, Imported, WIDTHS, compose, faces_of, inside_of};
use brthrhd::figure::{Outfit, Picture, Preview, View};
use freya::prelude::*;
use image::imageops::{self, FilterType};
use image::{Rgba, RgbaImage};

use super::ink::{Area, area};
use crate::brthrhd::dialog::{height_left, working_dialog};
use crate::brthrhd::paint::{Painter, image_of, rgba};
use crate::components::{Button, ColorPicker, Dropdown, TooltipPlacement, checkbox_with, use_tooltip_anchor};
use crate::i18n::{t, tf};
use crate::theme::{colors, text_size};

const OUTSIDE: Rgba<u8> = Rgba([0x8a, 0x5c, 0xff, 255]);
const INSIDE: Rgba<u8> = Rgba([0x5a, 0x3a, 0xa8, 255]);
const SWATCHES: [u32; 16] = [
    0xff_ff_ff, 0xc8_c8_c8, 0x6e_6e_6e, 0x1d_1d_21, 0x00_00_00, 0xe5_39_35, 0xff_8f_00, 0xfd_d8_35, 0x43_a0_47,
    0x00_ac_c1, 0x1e_88_e5, 0x39_49_ab, 0x8a_5c_ff, 0xd8_1b_60, 0x6d_4c_41, 0xff_c0_cb,
];
/// Steps back
const UNDO: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pencil,
    Fill,
    Picker,
}

/// The cape as it is right now
struct Cape {
    outside: RgbaImage,
    inside: RgbaImage,
    /// The inside is the outside, a little darker.
    follow: bool,
    color: Rgba<u8>,
    tool: Tool,
    undo: Vec<(RgbaImage, RgbaImage)>,
    /// What it was made from, until someone draws on it
    source: Option<Arc<Import>>,
    /// The whole texture when it has more to it than the two faces
    texture: Option<Arc<RgbaImage>>,
    painting: bool,
}

impl Cape {
    fn new() -> Self {
        let face = |color| RgbaImage::from_pixel(FACE.0, FACE.1, color);
        let mut cape = Self {
            outside: face(OUTSIDE),
            inside: face(INSIDE),
            follow: true,
            color: Rgba([255; 4]),
            tool: Tool::Pencil,
            undo: Vec::new(),
            source: None,
            texture: None,
            painting: false,
        };
        cape.follow_outside();
        cape
    }

    /// To go on with one that was drawn before
    fn from_texture(texture: RgbaImage) -> Self {
        let small = if texture.width() == 64 {
            texture.clone()
        } else {
            imageops::resize(&texture, 64, 32, FilterType::Nearest)
        };
        let (outside, inside) = faces_of(&small);
        let follow = inside == inside_of(&outside);
        let detailed = texture.width() > 64;
        let source = detailed.then(|| Arc::new(Import::new(texture.clone())));
        let texture = detailed.then(|| Arc::new(texture));
        Self { outside, inside, follow, source, texture, ..Self::new() }
    }

    fn follow_outside(&mut self) {
        if self.follow {
            self.inside = inside_of(&self.outside);
        }
    }

    fn picture(&self) -> Arc<RgbaImage> {
        self.texture.clone().unwrap_or_else(|| Arc::new(compose(&self.outside, &self.inside, 1)))
    }

    /// From now on it's made of its faces.
    fn drawn_on(&mut self) {
        (self.source, self.texture) = (None, None);
        self.follow_outside();
    }

    fn face(&self, inside: bool) -> &RgbaImage {
        if inside { &self.inside } else { &self.outside }
    }

    fn paint(&mut self, inside: bool, at: (u32, u32)) {
        let color = self.color;
        let fill = self.tool == Tool::Fill;
        let face = if inside { &mut self.inside } else { &mut self.outside };
        let old = *face.get_pixel(at.0, at.1);
        if old == color {
            return;
        }
        if fill {
            let mut stack = vec![at];
            while let Some((x, y)) = stack.pop() {
                if x >= FACE.0 || y >= FACE.1 || *face.get_pixel(x, y) != old {
                    continue;
                }
                face.put_pixel(x, y, color);
                stack.extend([(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))]);
            }
        } else {
            face.put_pixel(at.0, at.1, color);
        }
        self.drawn_on();
    }

    fn press(&mut self, inside: bool, at: (u32, u32), pick: bool) {
        if pick || self.tool == Tool::Picker {
            self.color = *self.face(inside).get_pixel(at.0, at.1);
            self.color.0[3] = 255;
            return;
        }
        if inside && self.follow {
            return;
        }
        if self.undo.len() >= UNDO {
            self.undo.remove(0);
        }
        self.undo.push((self.outside.clone(), self.inside.clone()));
        self.paint(inside, at);
        self.painting = self.tool == Tool::Pencil;
    }

    fn drag(&mut self, inside: bool, at: (u32, u32)) {
        if self.painting && !(inside && self.follow) {
            self.paint(inside, at);
        }
    }

    fn undo(&mut self) {
        if let Some((outside, inside)) = self.undo.pop() {
            (self.outside, self.inside) = (outside, inside);
            self.drawn_on();
        }
    }

    fn take(&mut self, imported: Imported) {
        self.outside = imported.outside;
        if let Some(inside) = imported.inside {
            self.inside = inside;
        }
        self.texture = imported.texture.map(Arc::new);
    }
}

/// The two faces in an area of this size, and how large a pixel of them is
fn faces_in(size: (f32, f32)) -> ([Area; 2], f32) {
    let (w, h) = (FACE.0 as f32, FACE.1 as f32);
    let cell = ((size.0 - 40.) / (2. * w)).min((size.1 - 26.) / h).floor().max(5.);
    let left = ((size.0 - 2. * w * cell - 32.) / 2.).max(0.).floor();
    ([left, left + w * cell + 32.].map(|x| area(x, 24., w * cell, h * cell)), cell)
}

fn pixel_at(size: (f32, f32), at: (f32, f32)) -> Option<(bool, (u32, u32))> {
    let (faces, cell) = faces_in(size);
    let on = faces.iter().position(|face| face.has(at))?;
    let of = |at: f32, from: f32, most: u32| (((at - from) / cell).max(0.) as u32).min(most - 1);
    Some((on == 1, (of(at.0, faces[on].x, FACE.0), of(at.1, faces[on].y, FACE.1))))
}

/// The two faces, large enough to draw on
#[derive(Clone)]
struct Canvas {
    cape: Rc<RefCell<Cape>>,
    /// Goes up with every change
    version: State<u32>,
}

impl PartialEq for Canvas {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.cape, &other.cape)
    }
}

impl Component for Canvas {
    fn render(&self) -> impl IntoElement {
        let mut version = self.version;
        let seen = *version.read();
        let mut place = use_state(|| (0f32, 0f32, 0f32, 0f32));
        let mut hovered = use_state(|| None::<(bool, (u32, u32))>);
        let follow = self.cape.borrow().follow;

        let painted = self.cape.clone();
        let mark = *hovered.read();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            let _ = seen;
            let p = Painter::new(canvas);
            let cape = painted.borrow();
            let (faces, cell) = faces_in((ctx.size.width, ctx.size.height));
            for (inside, r) in [false, true].into_iter().zip(faces) {
                if let Some(image) = image_of(&Picture::from(cape.face(inside))) {
                    p.blocky().image(&image, r.x, r.y, r.w, r.h);
                }
                if inside && cape.follow {
                    p.rect(r.x, r.y, r.w, r.h, rgba(0, 0, 0, 90));
                }
                let grid = rgba(255, 255, 255, 28);
                for x in 0..=FACE.0 {
                    let x = r.x + x as f32 * cell;
                    p.line((x, r.y), (x, r.bottom()), 1., grid);
                }
                for y in 0..=FACE.1 {
                    let y = r.y + y as f32 * cell;
                    p.line((r.x, y), (r.right(), y), 1., grid);
                }
                if let Some((_, (x, y))) = mark.filter(|(on, _)| *on == inside) {
                    let (x, y) = (r.x + x as f32 * cell, r.y + y as f32 * cell);
                    p.frame(x, y, cell, cell, 3.5, rgba(0, 0, 0, 120));
                    p.frame(x, y, cell, cell, 2., rgba(255, 255, 255, 220));
                }
            }
        });

        let find = move |e: &Event<PointerEventData>| {
            let (loc, (x, y, w, h)) = (e.global_location(), *place.peek());
            let at = (loc.x as f32 - x, loc.y as f32 - y);
            if loc.to_tuple() == (-1., -1.) { None } else { pixel_at((w, h), at) }
        };
        let mut changed = move || {
            let next = version.peek().wrapping_add(1);
            version.set(next);
        };
        let (pressed, dragged, released) = (self.cape.clone(), self.cape.clone(), self.cape.clone());
        let (_, _, w, h) = *place.read();
        let on = faces_in((w, h)).0[0];
        let name = |text: &'static str| {
            let label = label().text(text).width(Size::px(on.w + 32.)).text_align(TextAlign::Center);
            label.max_lines(1).font_size(text_size(12.))
        };
        // above the middle of each
        let names = rect()
            .horizontal()
            .margin(Gaps::new(0., 0., 0., (on.x - 16.).max(0.)))
            .height(Size::px(18.))
            .color(colors::fg_secondary())
            .child(name(t("brthrhd.cape.outside")))
            .child(name(if follow && on.w > 120. { t("brthrhd.cape.inside_follows") } else { t("brthrhd.cape.inside") }));
        rect()
            .width(Size::fill())
            .height(Size::flex(1.))
            .background(render)
            .cursor(CursorIcon::Crosshair)
            .a11y_role(AccessibilityRole::Image)
            .a11y_alt(t("brthrhd.cape.canvas"))
            .on_sized(move |e: Event<SizedEventData>| {
                place.set_if_modified((e.area.min_x(), e.area.min_y(), e.area.width(), e.area.height()));
            })
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                let right = e.button() == Some(MouseButton::Right);
                if let Some((inside, at)) = find(&e).filter(|_| right || e.is_primary()) {
                    pressed.borrow_mut().press(inside, at, right);
                    changed();
                }
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let found = find(&e);
                if hovered.peek().ne(&found) {
                    hovered.set(found);
                    if let Some((inside, at)) = found.filter(|_| dragged.borrow().painting) {
                        dragged.borrow_mut().drag(inside, at);
                        changed();
                    }
                }
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| released.borrow_mut().painting = false)
            .child(names)
    }
}

/// The player with the cape on, to be turned around
struct Worn {
    skin: Arc<Picture>,
    slim: bool,
    texture: Arc<RgbaImage>,
}

impl PartialEq for Worn {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.skin, &other.skin) && self.slim == other.slim && Arc::ptr_eq(&self.texture, &other.texture)
    }
}

impl Component for Worn {
    fn render(&self) -> impl IntoElement {
        let preview = use_hook(|| Rc::new(RefCell::new(Preview::default())));
        let dressed = use_hook(|| Rc::new(RefCell::new(None::<(Arc<Picture>, Arc<RgbaImage>)>)));
        let mut turned = use_state(|| (160f32, 6f32));
        let mut grabbed = use_state(|| None::<(f64, f64)>);
        let mut seconds = use_state(|| 0f32);
        let moving = crate::motion::use_animations_enabled();
        use_hook(move || {
            if !moving {
                return;
            }
            spawn(async move {
                let start = std::time::Instant::now();
                loop {
                    tokio::time::sleep(Duration::from_millis(33)).await;
                    seconds.set(start.elapsed().as_secs_f32());
                }
            });
        });

        let same = |(skin, texture): &(_, _)| Arc::ptr_eq(skin, &self.skin) && Arc::ptr_eq(texture, &self.texture);
        if !dressed.borrow().as_ref().is_some_and(same) {
            let cape = Picture::from(&*self.texture);
            preview.borrow_mut().dress(&self.skin, self.slim, &Outfit::default(), Some(&cape));
            *dressed.borrow_mut() = Some((self.skin.clone(), self.texture.clone()));
        }

        let (yaw, pitch) = *turned.read();
        let view = View { yaw, pitch, seconds: moving.then(|| *seconds.read()), ..View::default() };
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            let density = canvas.local_to_device_as_3x3().scale_x().max(0.5);
            let size = (ctx.size.width, ctx.size.height);
            if let Some((picture, (x, y))) = preview.borrow_mut().draw(size, density, &view)
                && let Some(image) = image_of(&picture)
            {
                let (w, h) = (image.width() as f32 / density, image.height() as f32 / density);
                Painter::new(canvas).image(&image, x, y, w, h);
            }
        });
        let hint = use_tooltip_anchor(Some(t("brthrhd.lobby.stage.turn").into()), TooltipPlacement::Bottom);
        let area = rect()
            .expanded()
            .background(render)
            .cursor(if grabbed.read().is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab })
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                if e.is_primary() {
                    grabbed.set(Some(e.global_location().to_tuple()));
                }
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let (from, to) = (*grabbed.peek(), e.global_location().to_tuple());
                if let Some(from) = from.filter(|_| to != (-1., -1.)) {
                    grabbed.set(Some(to));
                    let (yaw, pitch) = *turned.peek();
                    let pitch = (pitch + (to.1 - from.1) as f32 * 0.3).clamp(-40., 50.);
                    turned.set((yaw + (to.0 - from.0) as f32 * 0.7, pitch));
                }
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| grabbed.set_if_modified(None));
        hint.attach(rect()).width(Size::fill()).height(Size::flex(1.)).child(area)
    }
}

pub struct CapeEditor {
    /// The cape to go on with; None starts a new one.
    pub id: Option<String>,
    pub skin: Arc<Picture>,
    pub slim: bool,
    pub on_close: EventHandler<()>,
    /// With the id of what was drawn
    pub on_saved: EventHandler<String>,
}

impl PartialEq for CapeEditor {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && Arc::ptr_eq(&self.skin, &other.skin) && self.slim == other.slim
    }
}

fn quality_name(width: u32) -> String {
    let name = match width {
        64 => t("brthrhd.cape.quality.classic"),
        128 => "2\u{d7}",
        256 => "4\u{d7}",
        512 => "8\u{d7}",
        1024 => "HD",
        2048 => "2K",
        _ => "4K",
    };
    format!("{name} ({width}\u{d7}{})", width / 2)
}

fn color_of(rgb: u32) -> Rgba<u8> {
    let [_, r, g, b] = rgb.to_be_bytes();
    Rgba([r, g, b, 255])
}

async fn pick_picture() -> Option<Result<RgbaImage, String>> {
    let mut picker = rfd::AsyncFileDialog::new()
        .set_title(t("brthrhd.cape.import"))
        .add_filter(t("brthrhd.cape.pictures"), &["png", "jpg", "jpeg", "bmp", "gif", "webp"]);
    if let Some(dir) = directories::UserDirs::new().as_ref().and_then(|dirs| dirs.picture_dir()) {
        picker = picker.set_directory(dir);
    }
    let file = picker.pick_file().await?.path().to_path_buf();
    let read = move || {
        let bytes = std::fs::read(file).ok()?;
        image::load_from_memory(&bytes).ok().map(image::DynamicImage::into_rgba8)
    };
    Some(crate::launcher::off_ui_blocking(read).await.ok_or_else(|| t("brthrhd.cape.unreadable").to_owned()))
}

impl Component for CapeEditor {
    fn render(&self) -> impl IntoElement {
        let mut version = use_state(|| 0u32);
        let mut quality = use_state(|| 0u32);
        let mut trouble = use_state(|| None::<String>);
        let mut busy = use_state(|| false);
        let id = self.id.clone();
        let cape = use_hook(|| {
            let old = id.as_deref().and_then(|id| {
                let state = crate::launcher::state().ok()?;
                let png = state.additions.wardrobe()?.cape_png(id)?;
                image::load_from_memory(&png).ok()
            });
            let cape = old.map_or_else(Cape::new, |old| Cape::from_texture(old.into_rgba8()));
            Rc::new(RefCell::new(cape))
        });
        let texture = use_hook(|| Rc::new(RefCell::new((u32::MAX, Arc::new(RgbaImage::new(1, 1))))));
        let gone = use_hook(|| Rc::new(Cell::new(false)));
        use_drop({
            let gone = gone.clone();
            move || gone.set(true)
        });
        let mut changed = move || {
            let next = version.peek().wrapping_add(1);
            version.set(next);
        };

        // the list of qualities is closed by the time a task from there gets to run
        let here = current_scope_id();
        // makes a cape of the picture that was brought in, at the quality picked
        let import = {
            let (cape, gone) = (cape.clone(), gone.clone());
            move || {
                let (cape, gone) = (cape.clone(), gone.clone());
                let picked = *quality.peek();
                let (source, follow, inside) = {
                    let cape = cape.borrow();
                    let Some(source) = cape.source.clone() else { return };
                    (source, cape.follow, cape.inside.clone())
                };
                busy.set(true);
                let make = async move {
                    let work = {
                        let source = source.clone();
                        move || source.at(if picked > 0 { picked } else { source.best_width() }, follow, &inside)
                    };
                    let made = crate::launcher::off_ui_blocking(work).await;
                    if gone.get() {
                        return;
                    }
                    busy.set(false);
                    let mut cape = cape.borrow_mut();
                    // someone may have drawn on it, or picked another
                    let current = cape.source.as_ref().is_some_and(|now| Arc::ptr_eq(now, &source));
                    if current && cape.follow == follow && *quality.peek() == picked {
                        cape.take(made);
                        drop(cape);
                        changed();
                    }
                };
                spawn_in_scope(make, here);
            }
        };

        let now = *version.read();
        if texture.borrow().0 != now {
            *texture.borrow_mut() = (now, cape.borrow().picture());
        }
        let shown = texture.borrow().1.clone();
        let (tool, follow, color, detailed, can_undo) = {
            let cape = cape.borrow();
            (cape.tool, cape.follow, cape.color, cape.source.is_some(), !cape.undo.is_empty())
        };

        let tools = [
            (Tool::Pencil, t("brthrhd.cape.pencil")),
            (Tool::Fill, t("brthrhd.cape.fill")),
            (Tool::Picker, t("brthrhd.cape.pick")),
        ];
        let tools = tools.map(|(one, name)| {
            let cape = cape.clone();
            let button = Button::new().small().text(name).on_press(move |_| {
                cape.borrow_mut().tool = one;
                changed();
            });
            if one == tool { button.primary() } else { button.secondary() }.into_element()
        });
        let undo = {
            let cape = cape.clone();
            move || {
                cape.borrow_mut().undo();
                changed();
            }
        };
        let mut pressed_undo = undo.clone();
        let follows = {
            let (cape, mut import) = (cape.clone(), import.clone());
            move |()| {
                let mut now = cape.borrow_mut();
                now.follow = !now.follow;
                now.follow_outside();
                let again = now.source.is_some();
                drop(now);
                changed();
                if again {
                    import(); // the picture's own inside follows too
                }
            }
        };
        let follow_hint = use_tooltip_anchor(Some(t("brthrhd.cape.follow_tip").into()), TooltipPlacement::Bottom);
        let tool_row = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::wrap_spacing(6.))
            .cross_align(Alignment::Center)
            .spacing(6.)
            .children(tools)
            .child(
                Button::new()
                    .small()
                    .secondary()
                    .enabled(can_undo)
                    .tooltip("Ctrl+Z")
                    .text(t("brthrhd.cape.undo"))
                    .on_press(move |_| pressed_undo()),
            )
            .child(follow_hint.attach(rect()).child(checkbox_with(
                follow,
                t("brthrhd.cape.follow"),
                Some(follows.into()),
            )));

        let Rgba([r, g, b, _]) = color;
        let set_color = {
            let cape = cape.clone();
            move |color: Rgba<u8>| {
                cape.borrow_mut().color = color;
                changed();
            }
        };
        let swatches = SWATCHES.map(|rgb| {
            let mut set_color = set_color.clone();
            let color = color_of(rgb);
            let hex = format!("#{rgb:06x}");
            rect()
                .width(Size::px(20.))
                .height(Size::px(20.))
                .corner_radius(4.)
                .background(Color::from_rgb(color[0], color[1], color[2]))
                .border(crate::ui::border_all_color(1., Color::from_argb(70, 255, 255, 255)))
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .a11y_alt(hex)
                .on_press(move |_: Event<PressEventData>| set_color(color))
                .into_element()
        });
        let mut picked_color = set_color;
        let color_row = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::wrap_spacing(4.))
            .cross_align(Alignment::Center)
            .spacing(4.)
            .child(ColorPicker::new(Color::from_rgb(r, g, b), move |c: Color| picked_color(Rgba([c.r(), c.g(), c.b(), 255]))))
            .children(swatches);
        let small = |text: String| label().text(text).font_size(text_size(12.)).color(colors::fg_secondary());
        let left = rect()
            .vertical()
            .width(Size::flex(1.))
            .height(Size::fill())
            .content(Content::Flex)
            .spacing(10.)
            .child(Canvas { cape: cape.clone(), version })
            .child(tool_row)
            .child(color_row)
            .child(small(t("brthrhd.cape.hint").to_owned()));

        let bring = {
            let (cape, import, gone) = (cape.clone(), import.clone(), gone.clone());
            move |_| {
                let (cape, mut import, gone) = (cape.clone(), import.clone(), gone.clone());
                spawn(async move {
                    let Some(found) = pick_picture().await else { return };
                    if gone.get() {
                        return;
                    }
                    match found {
                        Ok(picture) => {
                            let source = Import::new(picture);
                            let mut now = cape.borrow_mut();
                            if source.is_texture() {
                                now.follow = false; // it brings its own inside
                            }
                            now.source = Some(Arc::new(source));
                            drop(now);
                            trouble.set(None);
                            import();
                        }
                        Err(why) => trouble.set(Some(why)),
                    }
                });
            }
        };
        let widths: Vec<u32> = std::iter::once(0).chain(WIDTHS).collect();
        let name = |w: &u32| if *w == 0 { t("brthrhd.cape.quality.auto").to_owned() } else { quality_name(*w) };
        let names: Vec<String> = widths.iter().map(name).collect();
        let picked = widths.iter().position(|w| *w == *quality.read()).unwrap_or_default();
        let choose = {
            let (widths, mut import) = (widths.clone(), import);
            move |at: usize| {
                quality.set(widths[at]);
                import();
            }
        };
        let (w, h) = shown.dimensions();
        let about = if detailed { tf("brthrhd.cape.size", &[&w, &h]) } else { t("brthrhd.cape.classic_only").to_owned() };
        let right = rect()
            .vertical()
            .width(Size::px(236.))
            .height(Size::fill())
            .content(Content::Flex)
            .spacing(10.)
            .child(Worn { skin: self.skin.clone(), slim: self.slim, texture: shown.clone() })
            .child(
                Button::new()
                    .secondary()
                    .width(Size::fill())
                    .tooltip(t("brthrhd.cape.import_tip"))
                    .text(t("brthrhd.cape.import"))
                    .on_press(bring),
            )
            .child(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(10.)
                    .child(small(t("brthrhd.cape.quality").to_owned()))
                    .child(Dropdown::new(names[picked].clone(), names).width(Size::flex(1.)).height(Size::px(34.)).on_select(choose)),
            )
            .child(small(about));

        let save = {
            let (on_saved, old) = (self.on_saved.clone(), self.id.clone());
            move |_| {
                if *busy.peek() {
                    return;
                }
                busy.set(true);
                let (texture, on_saved, old, gone) = (shown.clone(), on_saved.clone(), old.clone(), gone.clone());
                spawn(async move {
                    let work = move || {
                        let state = crate::launcher::state().map_err(|err| err.to_string())?;
                        let wardrobe = state.additions.wardrobe().ok_or_else(|| t("brthrhd.cape.unsaved").to_owned())?;
                        let new = wardrobe.save_cape(&texture)?;
                        // the one it was drawn over
                        if let Some(old) = old.filter(|old| *old != new) {
                            wardrobe.delete_cape(&old);
                        }
                        Ok::<_, String>(new)
                    };
                    let saved = crate::launcher::off_ui_blocking(work).await;
                    if gone.get() {
                        return;
                    }
                    busy.set(false);
                    match saved {
                        Ok(id) => on_saved.call(id),
                        Err(why) => trouble.set(Some(why)),
                    }
                });
            }
        };
        let close = self.on_close.clone();
        let buttons = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(8.)
            .child(
                label()
                    .text(trouble.read().clone().unwrap_or_default())
                    .width(Size::flex(1.))
                    .font_size(text_size(12.5))
                    .color(colors::danger()),
            )
            .child(Button::new().secondary().text(t("oneclient.common.cancel")).on_press(move |_| close.call(())))
            .child(Button::new().primary().enabled(!*busy.read()).text(t("brthrhd.cape.save")).on_press(save));

        let mut undo = undo;
        let body = rect()
            .horizontal()
            .width(Size::fill())
            .height(Size::px(height_left(430., 176.)))
            .content(Content::Flex)
            .spacing(16.)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                let z = matches!(&e.key, Key::Character(c) if c.eq_ignore_ascii_case("z"));
                if z && e.modifiers == Modifiers::ctrl_or_meta() {
                    undo();
                }
            })
            .child(left)
            .child(right);
        let title = if self.id.is_some() { t("brthrhd.cape.edit") } else { t("brthrhd.cape.draw") };
        working_dialog(
            820.,
            title,
            Some(t("brthrhd.cape.intro").to_owned()),
            self.on_close.clone(),
            [body.into_element(), buttons.into_element()],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);

    fn with_red(tool: Tool) -> Cape {
        Cape { color: RED, tool, ..Cape::new() }
    }

    #[test]
    fn pencil_and_undo() {
        let mut cape = with_red(Tool::Pencil);
        let blank = cape.outside.clone();
        cape.press(false, (2, 3), false);
        cape.drag(false, (3, 3));
        assert_eq!((*cape.outside.get_pixel(2, 3), *cape.outside.get_pixel(3, 3)), (RED, RED));
        assert_eq!(cape.inside, inside_of(&cape.outside));
        cape.undo();
        assert_eq!(cape.outside, blank);
        // the inside can't be drawn on while it follows
        cape.painting = false;
        cape.press(true, (0, 0), false);
        assert!(cape.undo.is_empty());
    }

    #[test]
    fn fill_and_pick() {
        let mut cape = with_red(Tool::Fill);
        cape.press(false, (9, 15), false);
        assert!(cape.outside.pixels().all(|p| *p == RED));
        cape.color = OUTSIDE;
        cape.press(false, (0, 0), true);
        assert_eq!(cape.color, RED);
    }

    #[test]
    fn drawing_on_an_import_makes_it_classic() {
        let mut cape = Cape::from_texture(RgbaImage::from_pixel(128, 64, OUTSIDE));
        assert_eq!((cape.picture().dimensions(), cape.source.is_some()), ((128, 64), true));
        cape.color = RED;
        cape.press(false, (0, 0), false);
        assert_eq!((cape.picture().dimensions(), cape.source.is_some()), ((64, 32), false));
    }

    #[test]
    fn every_pixel_can_be_reached() {
        for size in [(400., 300.), (560., 330.), (300., 200.)] {
            let (faces, cell) = faces_in(size);
            for (on, face) in faces.into_iter().enumerate() {
                for (x, y) in [(0, 0), (FACE.0 - 1, FACE.1 - 1), (4, 9)] {
                    let at = (face.x + (x as f32 + 0.5) * cell, face.y + (y as f32 + 0.5) * cell);
                    assert_eq!(pixel_at(size, at), Some((on == 1, (x, y))));
                }
            }
        }
    }
}
