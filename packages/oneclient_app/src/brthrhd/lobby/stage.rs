//! You and your party, standing in the lobby
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use brthrhd::figure::{Drawing, Member, Picture, Stage, Tag, plain_skin};
use brthrhd::party::{Person, View};
use freya::prelude::*;
use skia_safe::font_style::FontStyle;
use skia_safe::textlayout::{FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle};
use skia_safe::{Canvas, Color as Ink};

use crate::brthrhd::paint::{Painter, image_of, rgb, rgba};
use crate::brthrhd::social::{client, doing, use_social};
use crate::components::{TooltipPlacement, use_tooltip_anchor};
use crate::hooks::{settled_or_loading, use_current_account, use_player_skin_from, use_settings_snapshot};
use crate::i18n::t;
use crate::theme::colors;

const FRAME: Duration = Duration::from_millis(33);
/// How often the others' clothes are looked at. The client itself asks about each of them once a minute at most.
const LOOK: Duration = Duration::from_secs(10);
/// Above everything else of the page, below the dialogs
const LIFTED: Layer = Layer::Relative(20);

type Skins = HashMap<String, (Arc<Picture>, bool)>;

/// Looks up someone's skin and hands it to the stage. Draws nothing.
#[derive(PartialEq)]
struct SkinOf {
    /// What it's kept under
    id: String,
    uuid: String,
    url: Option<String>,
    slim: bool,
    skins: State<Skins>,
}

impl Component for SkinOf {
    fn render(&self) -> impl IntoElement {
        let (bytes, slim) = use_player_skin_from(self.uuid.clone(), self.url.clone());
        let slim = slim || self.slim;
        let mut skins = self.skins;
        use_side_effect_with_deps(&(self.id.clone(), bytes, slim), move |(id, bytes, slim)| {
            if let Some(picture) = Picture::from_png(bytes).map(Picture::modern_skin) {
                skins.write().insert(id.clone(), (Arc::new(picture), *slim));
            }
        });
        rect()
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.id)
    }
}

/// Who stands there: you first, then the leader, then everyone else.
fn members(view: &View, me: &Member, skins: &Skins, party: bool, others_dressed: bool) -> Vec<Member> {
    let mut me = me.clone();
    let Some(group) = view.party.as_ref().filter(|_| party && view.is_connected()) else {
        return vec![me];
    };
    me.id.clone_from(&view.me.id);
    me.leader = group.leader == me.id;
    if !view.me.name.is_empty() {
        me.name.clone_from(&view.me.name);
    }
    let mut others: Vec<Member> = group
        .members
        .iter()
        .filter(|m| m.id != me.id)
        .map(|m| {
            let worn = view.wearing.get(&m.game_id()).filter(|_| others_dressed);
            let (skin, slim) = skins.get(&m.id).cloned().unwrap_or_else(|| (Arc::new(plain_skin(&m.id)), m.slim));
            Member {
                id: m.id.clone(),
                name: m.name.clone(),
                skin,
                slim,
                me: false,
                leader: m.id == group.leader,
                online: m.online,
                status: doing(m),
                outfit: worn.map(Into::into).unwrap_or_default(),
            }
        })
        .collect();
    others.sort_by_key(|m| !m.leader);
    others.insert(0, me);
    others
}

/// Where the stage is in the window, and how large it is
#[derive(Clone, Copy, Default, PartialEq)]
struct Spot {
    left: f32,
    top: f32,
    size: (f32, f32),
}

#[derive(PartialEq, Clone, Copy)]
pub struct StageView;

impl Component for StageView {
    fn render(&self) -> impl IntoElement {
        let snapshot = use_settings_snapshot();
        let ours = &snapshot.settings.brthrhd;
        let view = use_social().view();
        let account = settled_or_loading(&use_current_account()).flatten();
        let skins = use_state(Skins::new);
        let stage = use_hook(|| Rc::new(RefCell::new(Stage::default())));
        let mut frame = use_state(|| 0u32);
        let mut lifted = use_state(|| false);
        // whether the last picture reached past the stage's edge
        let reaches_out = use_hook(|| Rc::new(Cell::new(false)));
        let mut grabbing = use_state(|| None::<bool>);
        let mut tip = use_state(|| t("brthrhd.lobby.stage.turn").to_owned());
        let mut spot = use_state(Spot::default);
        let window = Platform::get().current_window();
        let window_size = window.root_size;
        let focused = window.is_app_focused;
        let unseen = try_consume_context::<crate::layout::UnseenPage>().map(|unseen| unseen.0);

        // what the others have on; asked again now and then, as they may change
        let looked_at: Vec<String> = match &view.party {
            Some(party) if ours.cosmetics.show_others && ours.home.party_in_scene => {
                party.members.iter().filter(|m| m.id != view.me.id).map(Person::game_id).collect()
            }
            _ => Vec::new(),
        };
        let watched = use_hook(|| Rc::new(RefCell::new(Vec::new())));
        watched.borrow_mut().clone_from(&looked_at);
        let ask = move || {
            let players = watched.borrow().clone();
            async move {
                if let Some(client) = client().filter(|_| !players.is_empty()) {
                    client.look_at(players).await;
                }
            }
        };
        use_side_effect_with_deps(&looked_at, {
            let ask = ask.clone();
            move |_| drop(spawn(ask()))
        });
        use_hook(move || {
            spawn(async move {
                loop {
                    tokio::time::sleep(LOOK).await;
                    if *focused.peek() && !unseen.is_some_and(|unseen| *unseen.peek()) {
                        ask().await;
                    }
                }
            });
        });

        let (skin, slim) = skins.read().get("me").cloned().unwrap_or_else(|| (Arc::new(plain_skin("me")), false));
        let me = Member {
            name: account.as_ref().map(|a| a.username.clone()).unwrap_or_default(),
            skin,
            slim,
            me: true,
            online: true,
            status: t("brthrhd.lobby.you").to_owned(),
            outfit: (&ours.cosmetics.worn).into(),
            ..Member::default()
        };
        let there = members(&view, &me, &skins.read(), ours.home.party_in_scene, ours.cosmetics.show_others);
        {
            let mut stage = stage.borrow_mut();
            stage.set_animated(ours.home.animate_model);
            stage.set_members(there);
        }

        // moves the characters, as long as there's anyone to see it
        let mover = stage.clone();
        let reached = reaches_out.clone();
        use_hook(move || {
            spawn(async move {
                let mut last = Instant::now();
                loop {
                    tokio::time::sleep(FRAME).await;
                    let passed = last.elapsed().as_secs_f32().min(0.1);
                    last = Instant::now();
                    let hidden = unseen.is_some_and(|unseen| *unseen.peek());
                    let mut stage = mover.borrow_mut();
                    if hidden || !(*focused.peek() || stage.moving()) {
                        continue;
                    }
                    stage.advance(passed, *focused.peek());
                    drop(stage);
                    lifted.set_if_modified(reached.get());
                    let next = frame.peek().wrapping_add(1);
                    frame.set(next);
                }
            });
        });

        let drawer = stage.clone();
        let place = *spot.read();
        let now = *frame.read();
        let (out, all) = (*lifted.read(), *window_size.read());
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, font_collection } = &mut ctx.target else {
                return;
            };
            let _ = now;
            let (w, h) = place.size;
            if w < 8. || h < 8. {
                return;
            }
            let density = canvas.local_to_device_as_3x3().scale_x().max(0.5);
            let mut stage = drawer.borrow_mut();
            stage.resize(w, h);
            let drawing = stage.draw(density, (-place.left, -place.top, all.width - place.left, all.height - place.top));
            reaches_out.set(drawing.lifted);
            if out {
                canvas.translate((place.left, place.top));
            }
            show(canvas, font_collection, &drawing);
        });
        // nothing is drawn past the edge of what it's drawn on, so whoever leaves the stage needs the whole window
        let sheet = rect().background(render).interactive(false).layer(if out { LIFTED } else { Layer::Relative(0) });
        let sheet = if out {
            sheet.position(Position::new_global().left(0.).top(0.)).width(Size::px(all.width)).height(Size::px(all.height))
        } else {
            sheet.expanded()
        };

        let at = move |e: &Event<PointerEventData>| {
            let (loc, spot) = (e.global_location(), *spot.peek());
            (loc.to_tuple() != (-1., -1.)).then(|| (loc.x as f32 - spot.left, loc.y as f32 - spot.top))
        };
        // what the pointer is over and whether something hangs from it
        let watch = {
            let stage = stage.clone();
            move || {
                let stage = stage.borrow();
                let hovered = stage.hovered().map(|m| {
                    let what = if m.status.is_empty() { m.name.clone() } else { format!("{} \u{2014} {}", m.name, m.status) };
                    format!("{what}\n{}", t("brthrhd.lobby.stage.play"))
                });
                grabbing.set_if_modified(stage.dragging().then_some(true).or(hovered.is_some().then_some(false)));
                tip.set_if_modified(hovered.unwrap_or_else(|| t("brthrhd.lobby.stage.turn").to_owned()));
            }
        };
        let (pressed, moved, left, released) = (stage.clone(), stage.clone(), stage.clone(), stage);
        let (mut on_press, mut on_move, mut on_leave, mut on_release) =
            (watch.clone(), watch.clone(), watch.clone(), watch);
        let mut inside = use_state(|| false);
        let hint = use_tooltip_anchor(Some(tip.read().as_str().into()), TooltipPlacement::Bottom);
        let area = rect()
            .expanded()
            .cursor(match *grabbing.read() {
                Some(true) => CursorIcon::Grabbing,
                _ => CursorIcon::Grab,
            })
            .on_sized(move |e: Event<SizedEventData>| {
                spot.set_if_modified(Spot {
                    left: e.area.min_x(),
                    top: e.area.min_y(),
                    size: (e.area.width(), e.area.height()),
                });
            })
            .on_pointer_enter(move |_| inside.set_if_modified(true))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                let Some((x, y)) = at(&e) else { return };
                if e.is_primary() {
                    pressed.borrow_mut().press(x, y);
                } else if e.button() == Some(MouseButton::Right) {
                    pressed.borrow_mut().knock_over(x, y);
                }
                on_press();
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let Some((x, y)) = at(&e) else { return };
                let mut stage = moved.borrow_mut();
                if *inside.peek() || stage.dragging() {
                    stage.point(x, y);
                    drop(stage);
                    on_move();
                }
            })
            .on_pointer_leave(move |_| {
                inside.set_if_modified(false);
                left.borrow_mut().leave();
                on_leave();
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| {
                released.borrow_mut().release();
                on_release();
            });

        let group: Vec<Person> = view.party.as_ref().map(|p| p.members.clone()).unwrap_or_default();
        let others = group.into_iter().filter(|m| m.id != view.me.id);
        rect()
            .expanded()
            .child(hint.attach(rect()).expanded().child(area.child(sheet)))
            .child(SkinOf {
                id: "me".to_owned(),
                uuid: account.map(|a| a.id.to_string()).unwrap_or_default(),
                url: None,
                slim: false,
                skins,
            })
            .children(others.map(|m| {
                SkinOf {
                    id: m.id.clone(),
                    uuid: m.uuid.clone(),
                    url: crate::brthrhd::skins::of(&m),
                    slim: m.slim,
                    skins,
                }
                .into_element()
            }))
    }
}

fn show(canvas: &Canvas, fonts: &FontCollection, drawing: &Drawing) {
    let p = Painter::new(canvas);
    for layer in &drawing.layers {
        if let Some(image) = image_of(&layer.picture) {
            let density = canvas.local_to_device_as_3x3().scale_x().max(0.5);
            let (w, h) = (image.width() as f32 / density, image.height() as f32 / density);
            p.faded(layer.opacity).image(&image, layer.x, layer.y, w, h);
        }
    }
    for tag in &drawing.tags {
        name_tag(p.faded(tag.opacity), fonts, tag);
    }
}

/// One line, and how wide and high it is
fn line(fonts: &FontCollection, text: &str, size: f32, color: Ink, bold: bool) -> (Paragraph, f32, f32) {
    let mut style = TextStyle::new();
    style.set_font_size(size);
    style.set_color(color);
    style.set_font_style(if bold { FontStyle::bold() } else { FontStyle::normal() });
    style.set_font_families(&[&colors::active_theme().font, crate::theme::DEFAULT_FONT]);
    let mut layout = ParagraphStyle::new();
    layout.set_max_lines(1);
    let mut builder = ParagraphBuilder::new(&layout, fonts.clone());
    builder.push_style(&style);
    builder.add_text(text);
    let mut paragraph = builder.build();
    paragraph.layout(2000.);
    let size = (paragraph.max_intrinsic_width(), paragraph.height());
    (paragraph, size.0, size.1)
}

/// The name above someone's head, with a crown for the leader
fn name_tag(p: Painter<'_>, fonts: &FontCollection, tag: &Tag) {
    let size = (tag.scale * 3.6).round().clamp(9., 14.);
    let faded = |c: Ink| c.with_a((f32::from(c.a()) * p.opacity).round() as u8);
    let (name, name_w, name_h) = line(fonts, &tag.name, size, faded(Ink::WHITE), true);
    let below = tag.second.as_ref().map(|text| line(fonts, text, (size - 2.).max(8.), faded(rgb(200, 200, 210)), false));
    let crown = if tag.leader { size + 4. } else { 0. };
    let (below_w, below_h) = below.as_ref().map_or((0., 0.), |(_, w, h)| (*w, *h));
    let w = (name_w + crown).max(below_w) + 12.;
    let h = name_h + below_h + 4.;
    let (x, y) = (tag.x - w / 2., tag.y - h);
    p.round(x, y, w, h, 4., rgba(0, 0, 0, if tag.me { 150 } else { 115 }));
    let left = tag.x - (name_w + crown) / 2.;
    if tag.leader {
        let (cw, ch) = (size * 0.95, size * 0.62);
        let (cx, cy) = (left, y + 2. + (name_h - ch) / 2.);
        let points = [(0., 1.), (0., 0.15), (0.27, 0.55), (0.5, 0.), (0.73, 0.55), (1., 0.15), (1., 1.)];
        p.shape(&points.map(|(px, py)| (cx + px * cw, cy + py * ch)), rgb(247, 201, 72));
    }
    name.paint(p.canvas, (left + crown, y + 2.));
    if let Some((below, below_w, _)) = below {
        below.paint(p.canvas, (tag.x - below_w / 2., y + 2. + name_h));
    }
}
