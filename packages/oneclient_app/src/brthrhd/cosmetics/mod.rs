//! What you wear in game, on a screen of its own: a character to dress in front of everything there is to put on it
mod cape_editor;
mod draw;
mod ink;
mod scene;
mod view;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use brthrhd::cosmetics::{self as things, SUPPORTED_VERSIONS, Slot};
use brthrhd::figure::{Outfit, Picture, plain_skin};
use brthrhd::game_keys;
use brthrhd::optimise::Kind;
use brthrhd::settings::{Settings, SmearStyle};
use freya::prelude::*;
use oneclient_core::clusters::Cluster;
use serde_json::{Map, Value};
use skia_safe::{Data, Image};

use super::lobby::play::use_picked;
use super::optimise::ModSetDialog;
use super::paint::{Painter, image_of};
use super::social::use_social;
use crate::hooks::{
    settled_or_loading, use_current_account, use_dispatch, use_enclosing_overlays, use_overlay_claim_when,
    use_overlay_claims, use_player_skin_from, use_settings_snapshot,
};
use crate::i18n::{t, tf};
use cape_editor::CapeEditor;
use scene::{Backdrop, Drawer, Drawn, PLACES, Place, draw_cards};
use view::{Item, Level, Options, Shelf, Status, View, Wish, slot_of};

const FRAME: Duration = Duration::from_millis(16);
/// While nothing but the character breathes
const CALM: Duration = Duration::from_millis(33);
/// How often to look what the mod in the game wrote down
const LOOK: Duration = Duration::from_secs(4);
/// The name on a status light
const SHORT_NAME: usize = 22;

fn icon(png: &[u8]) -> Option<Image> {
    Image::from_encoded(Data::new_copy(png))?.make_raster_image(None, None)
}

/// Everything there is for a place, without what the player drew
fn shelf(place: Place) -> Shelf {
    let Some(slot) = slot_of(place) else {
        return Shelf {
            name: t("brthrhd.cosmetics.trail").to_owned(),
            caption: t("brthrhd.cosmetics.trail.caption").to_owned(),
            ..Shelf::default()
        };
    };
    let (name, caption) = things::place_words(slot);
    let items = things::items(slot).map(|item| {
        let words = things::words(slot, &item.id);
        Item {
            id: item.id.clone(),
            name: item.name.clone(),
            kind: words.kind,
            about: words.about,
            traits: words.traits,
            icon: things::icon(slot, &item.id).and_then(icon),
            own: false,
        }
    });
    Shelf { name: name.to_owned(), caption: caption.to_owned(), items: items.collect(), worn: String::new() }
}

/// The capes the player drew, first of all capes
fn own_capes() -> Vec<Item> {
    let Some(state) = crate::launcher::state().ok() else {
        return Vec::new();
    };
    let Some(wardrobe) = state.additions.wardrobe() else {
        return Vec::new();
    };
    let ids = wardrobe.custom_capes();
    let made = ids.into_iter().enumerate().filter_map(|(at, id)| {
        let png = wardrobe.cape_png(&id)?;
        let texture = image::load_from_memory(&png).ok()?.into_rgba8();
        let (w, h) = texture.dimensions();
        let mut traits = vec!["Physics".to_owned()];
        if w > 64 {
            traits.push("HD".to_owned());
        }
        Some(Item {
            icon: brthrhd::cape::hanging(&texture).and_then(|picture| image_of(&Picture::from(&picture))),
            name: tf("brthrhd.cosmetics.own_cape", &[&(at + 1)]),
            kind: t("brthrhd.cosmetics.own").to_owned(),
            about: tf("brthrhd.cosmetics.own_about", &[&w, &h]),
            traits,
            own: true,
            id,
        })
    });
    made.collect()
}

fn options(settings: &Settings) -> Options {
    let (worn, hack) = (&settings.cosmetics, &settings.cosmetics.hack);
    Options {
        in_game: settings.mods.cosmetics,
        show_others: worn.show_others,
        trail: worn.sprint_smear,
        surge: worn.smear_style == SmearStyle::Surge,
        fast_only: worn.smear_fast_only,
        hack_key: hack.key.clone(),
        hack_seconds: hack.seconds,
        hack_readout: hack.readout,
        hack_sound: hack.sound,
        allow_hacks: hack.allow,
    }
}

fn apply_options(settings: &mut Settings, options: Options) {
    settings.mods.cosmetics = options.in_game;
    let worn = &mut settings.cosmetics;
    worn.show_others = options.show_others;
    worn.sprint_smear = options.trail;
    worn.smear_style = if options.surge { SmearStyle::Surge } else { SmearStyle::Classic };
    worn.smear_fast_only = options.fast_only;
    worn.hack.key = options.hack_key;
    worn.hack.seconds = options.hack_seconds;
    worn.hack.readout = options.hack_readout;
    worn.hack.sound = options.hack_sound;
    worn.hack.allow = options.allow_hacks;
}

/// What the mod had to say about the last game
fn last_game(name: &str, status: Option<&Map<String, Value>>) -> Status {
    let title = t("brthrhd.cosmetics.status.last").to_owned();
    let light = |text: String, level: Level| Status { title: title.clone(), text, level };
    let Some(status) = status.filter(|status| !status.is_empty()) else {
        return light(tf("brthrhd.cosmetics.status.never", &[&name]), Level::Off);
    };
    let text = |key: &str, most: usize| {
        let text = status.get(key).and_then(Value::as_str).unwrap_or_default();
        text.chars().take(most).collect::<String>()
    };
    let when = |key: &str| {
        let at = status.get(key).and_then(Value::as_i64).filter(|at| *at > 0);
        at.and_then(chrono::DateTime::from_timestamp_millis)
            .map(|at| at.with_timezone(&chrono::Local).format("%x %H:%M").to_string())
    };
    let error = text("error", 300);
    if !error.is_empty() {
        return light(tf("brthrhd.cosmetics.status.broken", &[&error]), Level::Bad);
    }
    let started = when("started").unwrap_or_default();
    let mut said = if let Some(drawn) = when("self_drawn") {
        light(tf("brthrhd.cosmetics.status.drawn", &[&drawn]), Level::Good)
    } else if when("joined").is_some() {
        light(tf("brthrhd.cosmetics.status.not_drawn", &[&started]), Level::Warn)
    } else {
        light(tf("brthrhd.cosmetics.status.loaded", &[&started]), Level::Good)
    };
    let server = text("server_error", 160);
    if !server.is_empty() {
        said.text = format!("{} {}", said.text, tf("brthrhd.cosmetics.status.server", &[&server]));
        said.level = Level::Warn;
    }
    said
}

fn takes_the_mod(cluster: &Cluster) -> bool {
    use oneclient_common::domain::GameLoader;
    matches!(cluster.mc_loader, GameLoader::Fabric | GameLoader::Quilt) && things::mod_for(&cluster.mc_version).is_some()
}

/// The lights at the bottom: who sees it, and whether it works
fn statuses(sees: Status, instance: Option<&Cluster>, on: bool, last: Option<&Map<String, Value>>) -> Vec<Status> {
    let mut list = vec![sees];
    let Some(cluster) = instance else {
        list.push(Status {
            title: t("brthrhd.cosmetics.status.no_instance").to_owned(),
            text: tf("brthrhd.cosmetics.status.supported", &[&SUPPORTED_VERSIONS]),
            level: Level::Off,
        });
        return list;
    };
    let name = cluster.display_name();
    let title = if name.chars().count() > SHORT_NAME {
        format!("{}\u{2026}", name.chars().take(SHORT_NAME - 1).collect::<String>())
    } else {
        name.clone()
    };
    let (text, level) = match (on, takes_the_mod(cluster)) {
        (false, _) => (t("brthrhd.cosmetics.status.off").to_owned(), Level::Off),
        (true, true) => (tf("brthrhd.cosmetics.status.fits", &[&name]), Level::Good),
        (true, false) => (tf("brthrhd.cosmetics.status.unfit", &[&name, &SUPPORTED_VERSIONS]), Level::Bad),
    };
    let ours = level == Level::Good;
    list.push(Status { title, text, level });
    if ours {
        list.push(last_game(&name, last));
    }
    list
}

fn who_sees(party: &brthrhd::party::View, certain: bool) -> Status {
    use brthrhd::party::Status as Connection;
    let (title, text, level) = match (&party.status, certain) {
        (Connection::Off, _) => {
            (t("brthrhd.cosmetics.status.only_you"), t("brthrhd.cosmetics.status.no_server"), Level::Warn)
        }
        (Connection::Connected, true) => {
            (t("brthrhd.cosmetics.status.synced"), t("brthrhd.cosmetics.status.synced_about"), Level::Good)
        }
        (Connection::Connected, false) => {
            (t("brthrhd.cosmetics.status.only_you"), t("brthrhd.cosmetics.status.uncertain"), Level::Warn)
        }
        _ => (t("brthrhd.cosmetics.status.offline"), t("brthrhd.cosmetics.status.offline_about"), Level::Warn),
    };
    Status { title: title.to_owned(), text: text.to_owned(), level }
}

#[derive(Clone, PartialEq)]
enum Asked {
    /// The cape to draw on; None starts a new one.
    Editor(Option<String>),
    Delete(String),
    Extras(Cluster),
}

/// What keeps the screen going, shared by everything that draws it and acts on it
struct Shown {
    view: RefCell<View>,
    backdrop: RefCell<Backdrop>,
    drawn: RefCell<Option<Drawn>>,
}

#[derive(PartialEq, Clone, Copy)]
pub struct CosmeticsPage;

impl Component for CosmeticsPage {
    fn render(&self) -> impl IntoElement {
        let snapshot = use_settings_snapshot();
        let ours = snapshot.settings.brthrhd.clone();
        let (_, picked, _) = use_picked();
        let dispatch = use_dispatch();
        let party = use_social().view();
        let animations = crate::motion::use_animations_enabled() && ours.home.animate_model;

        let shown = use_hook(|| {
            let mut view = View::new();
            PLACES.into_iter().for_each(|place| view.fill(place, shelf(place)));
            Rc::new(Shown { view: RefCell::new(view), backdrop: RefCell::default(), drawn: RefCell::default() })
        });
        let mut asked = use_state(|| None::<Asked>);
        let mut frame = use_state(|| 0u32);
        // drawn on something else than this thread, as it is a lot of work
        let mut capes_changed = use_state(|| 0u32);
        use_side_effect_with_deps(&*capes_changed.read(), {
            let shown = shown.clone();
            move |_| {
                let shown = shown.clone();
                spawn(async move {
                    let own = crate::launcher::off_ui_blocking(own_capes).await;
                    let mut view = shown.view.borrow_mut();
                    let mut capes = shelf(Place::Cape);
                    capes.items.splice(0..0, own);
                    capes.worn.clone_from(&view.shelf(Place::Cape).worn);
                    view.fill(Place::Cape, capes);
                });
            }
        });

        // the skin
        let account = settled_or_loading(&use_current_account()).flatten();
        let (bytes, slim) = use_player_skin_from(account.map(|a| a.id.to_string()).unwrap_or_default(), None);
        let mut skin = use_state(|| (Arc::new(plain_skin("me")), false));
        use_side_effect_with_deps(&(bytes, slim), move |(bytes, slim)| {
            if let Some(picture) = Picture::from_png(bytes).map(Picture::modern_skin) {
                skin.set((Arc::new(picture), *slim));
            }
        });
        use_side_effect_with_deps(&skin.read().1, {
            let shown = shown.clone();
            move |_| {
                let (skin, slim) = skin.peek().clone();
                shown.view.borrow_mut().set_skin(skin, slim);
            }
        });

        // what the last game wrote down
        let mut last = use_state(|| None::<Map<String, Value>>);
        let dir = picked.as_ref().and_then(|cluster| cluster.game_dir().ok());
        let watched = use_hook(|| Rc::new(RefCell::new(None)));
        watched.borrow_mut().clone_from(&dir);
        use_side_effect_with_deps(&dir, move |dir| {
            let dir = dir.clone();
            spawn(async move {
                let found = match dir {
                    Some(dir) => crate::launcher::off_ui_blocking(move || things::last_game_status(&dir)).await,
                    None => None,
                };
                last.set_if_modified(found);
            });
        });
        use_hook(move || {
            spawn(async move {
                loop {
                    tokio::time::sleep(LOOK).await;
                    let dir = watched.borrow().clone();
                    if let Some(dir) = dir {
                        let found = crate::launcher::off_ui_blocking(move || things::last_game_status(&dir)).await;
                        last.set_if_modified(found);
                    }
                }
            });
        });

        let (place, listening) = {
            let mut view = shown.view.borrow_mut();
            view.animated = animations;
            view.set_options(options(&ours));
            for place in PLACES {
                if let Some(slot) = slot_of(place) {
                    view.wear(place, &ours.cosmetics.worn[slot]);
                }
            }
            let certain = crate::launcher::state().is_ok_and(|state| state.additions.party.is_certain());
            let lights = statuses(who_sees(&party, certain), picked.as_ref(), ours.mods.cosmetics, last.read().as_ref());
            view.set_statuses(lights, picked.is_some());
            (view.place, view.listening)
        };
        // Escape and the mouse's back button leave the open place, not the page.
        use_overlay_claim_when(place.is_some() || listening);

        // does what was asked for with the mouse or the keyboard
        let mut answer = {
            let (shown, picked) = (shown.clone(), picked.clone());
            move || {
                let wishes = std::mem::take(&mut shown.view.borrow_mut().wishes);
                for wish in wishes {
                    match wish {
                        Wish::Wear(slot, id) => dispatch.edit_settings(|s| s.brthrhd.cosmetics.worn[slot] = id),
                        Wish::Change(options) => dispatch.edit_settings(|s| apply_options(&mut s.brthrhd, options)),
                        Wish::DrawCape => asked.set(Some(Asked::Editor(None))),
                        Wish::EditCape(id) => asked.set(Some(Asked::Editor(Some(id)))),
                        Wish::DeleteCape(id) => asked.set(Some(Asked::Delete(id))),
                        Wish::Extras => asked.set(picked.clone().map(Asked::Extras)),
                    }
                }
                let next = frame.peek().wrapping_add(1);
                frame.set(next);
            }
        };

        let dispatch = use_dispatch();
        let close = move |()| asked.set(None);
        let dialog = asked.read().clone().map(|asked_for| match asked_for {
            Asked::Extras(cluster) => ModSetDialog { cluster, kind: Kind::Extras, on_close: close.into() }.into_element(),
            Asked::Editor(id) => {
                let (skin, slim) = skin.read().clone();
                let saved = move |new: String| {
                    asked.set(None);
                    dispatch.edit_settings(|s| s.brthrhd.cosmetics.worn[Slot::Cape] = new);
                    let next = capes_changed.peek().wrapping_add(1);
                    capes_changed.set(next);
                };
                CapeEditor { id, skin, slim, on_close: close.into(), on_saved: saved.into() }.into_element()
            }
            Asked::Delete(id) => crate::view::app::settings::confirm_dialog(
                t("brthrhd.cosmetics.delete_title"),
                t("brthrhd.cosmetics.delete_sure"),
                t("brthrhd.cosmetics.delete"),
                close.into(),
                (move |()| {
                    asked.set(None);
                    if let Some(wardrobe) = crate::launcher::state().ok().as_ref().and_then(|s| s.additions.wardrobe()) {
                        wardrobe.delete_cape(&id);
                    }
                    dispatch.edit_settings(|s| {
                        let worn = &mut s.brthrhd.cosmetics.worn[Slot::Cape];
                        if *worn == id {
                            worn.clear();
                        }
                    });
                    let next = capes_changed.peek().wrapping_add(1);
                    capes_changed.set(next);
                })
                .into(),
            ),
        });

        rect()
            .expanded()
            .child(Screen { shown, frame, answer: (move |()| answer()).into() })
            .maybe_child(dialog)
    }
}

/// The screen itself, all of it one drawing
struct Screen {
    shown: Rc<Shown>,
    frame: State<u32>,
    /// Something was pressed.
    answer: EventHandler<()>,
}

impl PartialEq for Screen {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.shown, &other.shown) && self.answer == other.answer
    }
}

/// Keeps the screen moving as long as there's anyone to see it.
fn use_motion(shown: &Rc<Shown>, mut frame: State<u32>) {
    let window = Platform::get().current_window();
    let focused = window.is_app_focused;
    let unseen = try_consume_context::<crate::layout::UnseenPage>().map(|unseen| unseen.0);
    let hidden = move || unseen.is_some_and(|unseen| *unseen.peek());
    let wake = use_hook(|| Rc::new(tokio::sync::Notify::new()));

    let (mover, ready) = (shown.clone(), wake.clone());
    use_hook(move || {
        spawn(async move {
            let mut last = Instant::now();
            loop {
                let calm = !mover.view.borrow().busy();
                tokio::time::sleep(if calm { CALM } else { FRAME }).await;
                let passed = last.elapsed().as_secs_f32();
                last = Instant::now();
                let mut view = mover.view.borrow_mut();
                if hidden() || (calm && !(*focused.peek() && view.animated)) && mover.drawn.borrow().is_some() {
                    continue;
                }
                view.advance(passed);
                if let Some(cards) = view.cards_wanted() {
                    let mover = mover.clone();
                    spawn(async move {
                        let work = move || {
                            let outfit: Outfit = cards.outfit;
                            draw_cards(&cards.skin, cards.slim, &outfit, cards.size, cards.density)
                        };
                        let made = crate::launcher::off_ui_blocking(work).await;
                        mover.view.borrow_mut().cards = made;
                    });
                }
                drop(view);
                ready.notify_one();
                let next = frame.peek().wrapping_add(1);
                frame.set(next);
            }
        });
    });

    // the character is a lot of work, so somewhere else
    let drawn = shown.clone();
    use_hook(move || {
        spawn(async move {
            let drawer = Arc::new(Mutex::new(Drawer::default()));
            loop {
                wake.notified().await;
                let frame = drawn.view.borrow().frame();
                if frame.size.0 < 8. || frame.size.1 < 8. {
                    continue;
                }
                let drawer = drawer.clone();
                let made = crate::launcher::off_ui_blocking(move || drawer.lock().unwrap_or_else(PoisonError::into_inner).draw(frame)).await;
                *drawn.drawn.borrow_mut() = Some(made);
            }
        });
    });
}

impl Component for Screen {
    fn render(&self) -> impl IntoElement {
        let shown = self.shown.clone();
        use_motion(&shown, self.frame);
        let a11y = use_a11y();
        let window = Platform::get().current_window();
        let mut cursor = use_state(|| CursorIcon::Default);
        let mut spot = use_state(|| (0f32, 0f32));
        let mut inside = use_state(|| false);
        let held = use_hook(|| Rc::new(Cell::new(None::<Code>)));
        let clicked = use_hook(|| Rc::new(Cell::new(None::<Instant>)));

        // the keyboard is what lights things up only as long as it's here
        let has_focus = *window.focused_accessibility_id.read() == a11y;
        use_side_effect_with_deps(&has_focus, {
            let shown = shown.clone();
            move |has_focus| {
                if !has_focus {
                    shown.view.borrow_mut().blur();
                }
            }
        });

        let now = *self.frame.read();
        let painted = shown.clone();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            let _ = now;
            let size = (ctx.size.width, ctx.size.height);
            if size.0 < 8. || size.1 < 8. {
                return;
            }
            let density = canvas.local_to_device_as_3x3().scale_x().max(0.5);
            let mut view = painted.view.borrow_mut();
            view.resize(size, density);
            let p = Painter::new(canvas);
            p.rect(0., 0., size.0, size.1, ink::dark());
            if let Some(drawn) = &*painted.drawn.borrow() {
                p.saved(|| {
                    p.canvas.clip_rect(ink::area(0., 0., size.0, size.1).rect(), None, false);
                    scene::paint(&p, &mut painted.backdrop.borrow_mut(), drawn);
                    draw::Screen { view: &view }.paint(&p);
                });
            }
        });

        let at = move |e: &Event<PointerEventData>| {
            let (loc, spot) = (e.global_location(), *spot.peek());
            (loc.to_tuple() != (-1., -1.)).then(|| (loc.x as f32 - spot.0, loc.y as f32 - spot.1))
        };
        let watch = {
            let shown = shown.clone();
            move || {
                let view = shown.view.borrow();
                cursor.set_if_modified(match (view.is_dragging(), view.under_pointer()) {
                    (true, _) => CursorIcon::Grabbing,
                    (_, (true, _)) => CursorIcon::Pointer,
                    (_, (_, true)) => CursorIcon::Grab,
                    _ => CursorIcon::Default,
                });
            }
        };
        let done = {
            let (answer, mut watch) = (self.answer.clone(), watch.clone());
            move || {
                answer.call(());
                watch();
            }
        };

        let (pressed, moved, left, released, wheeled, keyed) =
            (shown.clone(), shown.clone(), shown.clone(), shown.clone(), shown.clone(), shown.clone());
        let (mut on_press, mut on_release, mut on_key, mut on_global_key) =
            (done.clone(), done.clone(), done.clone(), done);
        let (mut on_move, mut on_leave) = (watch.clone(), watch);
        let (down, up) = (held.clone(), held);
        let globally = shown.clone();
        // whether nothing is open above this
        let on_top = {
            let (claims, enclosing) = (use_overlay_claims(), use_enclosing_overlays());
            move || enclosing.on_top(&claims)
        };
        let on_top_too = on_top.clone();

        let pointed = {
            let view = shown.view.borrow();
            view.pointed().filter(|_| view.keys).map(|hot| hot.label.clone())
        };
        rect()
            .expanded()
            .background(render)
            .cursor(*cursor.read())
            .a11y_id(a11y)
            .a11y_focusable(true)
            .a11y_auto_focus(true)
            .a11y_role(AccessibilityRole::Region)
            .a11y_alt(pointed.unwrap_or_else(|| t("brthrhd.cosmetics.title").to_owned()))
            .on_sized(move |e: Event<SizedEventData>| spot.set_if_modified((e.area.min_x(), e.area.min_y())))
            .on_pointer_enter(move |_| inside.set_if_modified(true))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                a11y.request_focus();
                let Some(at) = at(&e) else { return };
                let mut view = pressed.view.borrow_mut();
                if view.listening && !e.is_primary() {
                    if let Some(name) = mouse_name(e.button()) {
                        view.heard(name);
                    }
                } else if matches!(e.button(), Some(MouseButton::Right | MouseButton::Back)) {
                    view.go_home();
                } else if e.is_primary() {
                    let twice = clicked.get().is_some_and(|then| then.elapsed() < Duration::from_millis(400));
                    clicked.set((!twice).then(Instant::now));
                    view.pointer_pressed(at, twice);
                }
                drop(view);
                on_press();
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let Some(at) = at(&e) else { return };
                let mut view = moved.view.borrow_mut();
                if *inside.peek() || view.is_dragging() {
                    view.pointer_moved(at);
                    drop(view);
                    on_move();
                }
            })
            .on_pointer_leave(move |_| {
                inside.set_if_modified(false);
                left.view.borrow_mut().pointer_left();
                on_leave();
            })
            .on_global_pointer_up(move |e: Event<PointerEventData>| {
                if e.is_primary() {
                    released.view.borrow_mut().pointer_released();
                    on_release();
                }
            })
            .on_wheel(move |e: Event<WheelEventData>| {
                e.stop_propagation();
                let scale = *window.scale_factor.peek();
                let by = crate::components::normalize_wheel_delta(e.delta_y, e.source, scale);
                wheeled.view.borrow_mut().wheel(-by);
            })
            .on_key_down(move |e: Event<KeyboardEventData>| {
                let again = down.replace(Some(e.code)) == Some(e.code);
                if on_top() && key_pressed(&mut keyed.view.borrow_mut(), &e, again) {
                    e.stop_propagation();
                    e.prevent_default();
                    on_key();
                }
            })
            .on_key_up(move |e: Event<KeyboardEventData>| {
                if up.get() == Some(e.code) {
                    up.set(None);
                }
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                // the keyboard is somewhere else, such as in the bar at the top
                if e.key != Key::Named(NamedKey::Escape) || !on_top_too() {
                    return;
                }
                let mut view = globally.view.borrow_mut();
                if view.listening {
                    view.listen(false);
                } else {
                    view.go_home();
                }
                drop(view);
                on_global_key();
            })
    }
}

fn mouse_name(button: Option<MouseButton>) -> Option<String> {
    let name = match button? {
        MouseButton::Left => return None,
        MouseButton::Right => "right".to_owned(),
        MouseButton::Middle => "middle".to_owned(),
        MouseButton::Back => "4".to_owned(),
        MouseButton::Forward => "5".to_owned(),
        // counted from 1 by the system, with the ones above among them
        MouseButton::Other(n @ 6..=8) => n.to_string(),
        MouseButton::Other(_) => return None,
    };
    Some(format!("key.mouse.{name}"))
}

/// Whether the key was for this screen
fn key_pressed(view: &mut View, e: &KeyboardEventData, again: bool) -> bool {
    if view.listening {
        // all of them: also Tab, and the launcher's own shortcuts
        if !again {
            if e.key == Key::Named(NamedKey::Escape) {
                view.listen(false);
            } else if let Some(name) = game_keys::from_code(&e.code.to_string()) {
                view.heard(name);
            }
        }
        return true;
    }
    let shift = e.modifiers == Modifiers::SHIFT;
    if !(e.modifiers.is_empty() || shift) {
        return false;
    }
    match &e.key {
        Key::Named(NamedKey::Tab) => return view.tab(shift),
        Key::Named(NamedKey::Escape | NamedKey::Backspace) if view.place.is_some() => {
            view.keys = true;
            view.go_home();
        }
        Key::Named(NamedKey::ArrowLeft) => view.step(-1., 0.),
        Key::Named(NamedKey::ArrowRight) => view.step(1., 0.),
        Key::Named(NamedKey::ArrowUp) => view.step(0., -1.),
        Key::Named(NamedKey::ArrowDown) => view.step(0., 1.),
        Key::Named(NamedKey::Enter) if !again => view.press_focused(),
        Key::Character(text) if text == " " && !again => view.press_focused(),
        Key::Named(NamedKey::Enter) => {}
        Key::Character(text) if text == " " => {}
        _ => return false,
    }
    true
}
