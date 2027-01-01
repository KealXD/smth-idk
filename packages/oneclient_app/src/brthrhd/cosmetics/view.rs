//! What the cosmetics screen shows and how it answers: its layout, what can be pressed, and everything that moves in time
use std::sync::Arc;

use brthrhd::cosmetics::{HACK_SECONDS, Slot};
use brthrhd::figure::{Camera, Outfit, Picture, Pose, vec3};
use brthrhd::game_keys;
use skia_safe::Image;

use super::ink::*;
use super::scene::{Cards, Frame, Implant, PLACES, Place, Wire};
use crate::brthrhd::paint::smooth;
use crate::i18n::{t, tf};

/// The one that leaves afterimages
pub const SPINE: &str = "chrono_spine";

pub const fn slot_of(place: Place) -> Option<Slot> {
    match place {
        Place::Head => Some(Slot::Head),
        Place::Neural => Some(Slot::Neural),
        Place::Arms => Some(Slot::Arms),
        Place::Legs => Some(Slot::Legs),
        Place::Back => Some(Slot::Back),
        Place::Cape => Some(Slot::Cape),
        Place::Trail => None,
    }
}

#[derive(Clone, Default)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub about: String,
    pub traits: Vec<String>,
    pub icon: Option<Image>,
    /// A cape the player drew
    pub own: bool,
}

#[derive(Clone, Default)]
pub struct Shelf {
    pub name: String,
    pub caption: String,
    pub items: Vec<Item>,
    pub worn: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Off,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Status {
    pub title: String,
    pub text: String,
    pub level: Level,
}

/// The switches on this screen
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Options {
    pub in_game: bool,
    pub show_others: bool,
    pub trail: bool,
    pub surge: bool,
    pub fast_only: bool,
    pub hack_key: String,
    pub hack_seconds: u32,
    pub hack_readout: bool,
    pub hack_sound: bool,
    pub allow_hacks: bool,
}

/// What the player asked for, to be done by the page around this
#[derive(Clone, PartialEq, Eq)]
pub enum Wish {
    Wear(Slot, String),
    Change(Options),
    DrawCape,
    EditCape(String),
    DeleteCape(String),
    Extras,
}

/// Something that can be pressed or pointed at
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Act {
    Open(Place),
    Home,
    /// Empty is nothing at all.
    Equip(String),
    DrawCape,
    EditCape(String),
    DeleteCape(String),
    Unequip,
    InGame,
    ShowOthers,
    TrailOn,
    TrailClassic,
    TrailSurge,
    TrailFast,
    HackKey,
    HackTime(usize),
    HackReadout,
    HackSound,
    HackAllow,
    Extras,
    Status(usize),
}

impl Act {
    const fn is_cell(&self) -> bool {
        matches!(self, Self::Equip(_) | Self::DrawCape)
    }
}

pub struct Hot {
    pub area: Area,
    pub act: Act,
    /// For screen readers
    pub label: String,
    /// Shown in a box next to it
    pub tip: String,
    pub enabled: bool,
}

/// A value that follows its target like a critically damped spring
#[derive(Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    fn step(&mut self, target: f32, dt: f32, speed: f32) {
        // solved exactly, so it is steady at any frame rate
        let d = self.x - target;
        let e = (-speed * dt).exp();
        let c = self.v + speed * d;
        self.x = target + (d + c * dt) * e;
        self.v = (self.v - speed * c * dt) * e;
    }

    const fn jump(&mut self, target: f32) {
        (self.x, self.v) = (target, 0.);
    }
}

/// How the character is looked at
struct Shot {
    yaw: f32,
    pitch: f32,
    scale: f32,
    centre: (f32, f32),
    /// The height and depth of the character that's in the middle
    y: f32,
    z: f32,
}

#[derive(Clone, Default)]
pub struct Layout {
    pub u: f32,
    /// Tiles around the character
    pub home: [Area; 7],
    /// The same with their words
    pub block: [Area; 7],
    pub tabs: [Area; 7],
    pub back: Area,
    pub extras: Area,
    /// How many places are filled
    pub bar: Area,
    pub panel: Area,
    pub grid: Area,
    pub details: Area,
    pub in_game: Area,
    pub show_others: Area,
    pub status: Vec<Area>,
    pub status_words: bool,
    pub trail_on: Area,
    pub trail_classic: Area,
    pub trail_surge: Area,
    pub trail_fast: Area,
    pub hacks: Area,
    pub hack_key: Area,
    pub hack_button: Area,
    pub hack_times: Vec<Area>,
    pub hack_readout: Area,
    pub hack_sound: Area,
    pub hack_allow: Area,
    pub columns: usize,
    pub cell: (f32, f32),
    pub content: f32,
}

pub struct View {
    pub shelves: [Shelf; 7],
    pub options: Options,
    pub statuses: Vec<Status>,
    pub extras: bool,
    pub animated: bool,
    skin: Option<(Arc<Picture>, bool)>,

    pub size: (f32, f32),
    pub density: f32,
    /// The open place; None shows the whole character.
    pub place: Option<Place>,
    /// What the panel shows while it slides out
    pub last: Place,
    /// 0 home .. 1 panel
    pub open: f32,
    /// 0..1 since the panel's contents changed
    pub swap: f32,
    /// Seconds since the screen came up
    pub boot: f32,
    pub scroll: f32,
    scroll_to: f32,

    pub geo: Layout,
    pub hots: Vec<Hot>,
    pub hover: Option<usize>,
    pub hover_time: f32,
    /// The keyboard moved the hover: show where it is
    pub keys: bool,
    mouse: Option<(f32, f32)>,
    dragging: Option<(f32, f32)>,
    pub dragging_bar: bool,
    pressed: Option<Act>,
    /// Waiting for the key to quickhack with
    pub listening: bool,
    /// How warm each thing is that was pointed at
    heat: Vec<(Act, f32)>,

    outfit: Outfit,
    yaw: Spring,
    pitch: Spring,
    scale: Spring,
    centre: (Spring, Spring),
    target: (Spring, Spring),
    head: (Spring, Spring),
    // what dragging and scrolling add
    turn: f32,
    tilt: f32,
    zoom: f32,
    deploy: f32,
    run: f32,
    phase: f32,
    /// 0..1 while a light sweeps over the character
    scan: f32,
    pub time: f32,
    trail_id: u32,

    pub cards: Option<Cards>,
    cards_for: Option<CardsFor>,
    pub wishes: Vec<Wish>,
}

/// What the pictures on the afterimages' page depend on
#[derive(Clone)]
pub struct CardsFor {
    pub size: (f32, f32),
    pub density: f32,
    pub skin: Arc<Picture>,
    pub slim: bool,
    pub outfit: Outfit,
}

fn toward(value: &mut f32, target: f32, by: f32) {
    *value = if target > *value { target.min(*value + by) } else { target.max(*value - by) };
}

fn on_off(on: bool) -> &'static str {
    if on { t("brthrhd.cosmetics.on") } else { t("brthrhd.cosmetics.off") }
}

impl View {
    pub fn new() -> Self {
        Self {
            shelves: Default::default(),
            options: Options::default(),
            statuses: Vec::new(),
            extras: false,
            animated: true,
            skin: None,
            size: (0., 0.),
            density: 1.,
            place: None,
            last: Place::Head,
            open: 0.,
            swap: 1.,
            boot: 0.,
            scroll: 0.,
            scroll_to: 0.,
            geo: Layout::default(),
            hots: Vec::new(),
            hover: None,
            hover_time: 0.,
            keys: false,
            mouse: None,
            dragging: None,
            dragging_bar: false,
            pressed: None,
            listening: false,
            heat: Vec::new(),
            outfit: Outfit::default(),
            yaw: Spring::default(),
            pitch: Spring::default(),
            scale: Spring::default(),
            centre: Default::default(),
            target: Default::default(),
            head: Default::default(),
            turn: 0.,
            tilt: 0.,
            zoom: 1.,
            deploy: 0.,
            run: 0.,
            phase: 0.,
            scan: 0.,
            time: 0.,
            trail_id: 0,
            cards: None,
            cards_for: None,
            wishes: Vec::new(),
        }
    }

    // ---- what is shown ----

    pub fn shelf(&self, place: Place) -> &Shelf {
        &self.shelves[place.at()]
    }

    /// Gives a place its things. What is worn there stays.
    pub fn fill(&mut self, place: Place, shelf: Shelf) {
        self.shelves[place.at()] = shelf;
        self.update_outfit();
        self.lay_out();
    }

    pub fn wear(&mut self, place: Place, id: &str) {
        if self.shelf(place).worn == id {
            return;
        }
        id.clone_into(&mut self.shelves[place.at()].worn);
        // the game took the Sandevistan off while its afterimages were open here
        if self.place.is_some_and(|place| !self.has(place)) {
            self.go_home();
        }
        self.update_outfit();
        self.lay_out();
    }

    pub fn set_options(&mut self, options: Options) {
        if options != self.options {
            self.options = options;
            self.trail_id += 1;
            self.lay_out();
        }
    }

    pub fn set_statuses(&mut self, statuses: Vec<Status>, extras: bool) {
        if statuses != self.statuses || extras != self.extras {
            (self.statuses, self.extras) = (statuses, extras);
            self.lay_out();
        }
    }

    pub fn set_skin(&mut self, skin: Arc<Picture>, slim: bool) {
        self.skin = Some((skin, slim));
        self.cards_for = None;
    }

    pub fn item(&self, place: Place, id: &str) -> Option<&Item> {
        self.shelf(place).items.iter().find(|item| item.id == id)
    }

    pub fn pointed(&self) -> Option<&Hot> {
        self.hover.and_then(|at| self.hots.get(at))
    }

    /// The thing that is tried on; empty for nothing at all
    pub fn trying(&self) -> Option<&str> {
        match self.pointed().map(|hot| &hot.act) {
            Some(Act::Equip(id)) => Some(id),
            _ => None,
        }
    }

    /// Only the Sandevistan leaves afterimages, so their place comes and goes with it.
    pub fn has(&self, place: Place) -> bool {
        place != Place::Trail || self.shelf(Place::Back).worn == SPINE
    }

    fn worn_outfit(&self) -> Outfit {
        let worn = |place| self.shelf(place).worn.clone();
        Outfit {
            cape: worn(Place::Cape),
            head: worn(Place::Head),
            back: worn(Place::Back),
            arms: worn(Place::Arms),
            legs: worn(Place::Legs),
        }
    }

    fn update_outfit(&mut self) {
        let mut outfit = self.worn_outfit();
        if let (Some(place), Some(id)) = (self.place, self.trying()) {
            let id = id.to_owned();
            match place {
                Place::Head => outfit.head = id,
                Place::Arms => outfit.arms = id,
                Place::Legs => outfit.legs = id,
                Place::Back => outfit.back = id,
                Place::Cape => outfit.cape = id,
                Place::Neural | Place::Trail => {}
            }
        }
        match self.place {
            // in the way of the Sandevistan
            Some(Place::Trail) => outfit.cape.clear(),
            // a cape hides most of what is on the back, and the other way round: show the one being picked
            Some(Place::Back) if !outfit.back.is_empty() => outfit.cape.clear(),
            Some(Place::Cape) => outfit.back.clear(),
            _ => {}
        }
        self.outfit = outfit;
    }

    // ---- moving between screens ----

    pub fn open_place(&mut self, place: Place) {
        if self.place == Some(place) {
            return;
        }
        self.listen(false);
        self.place = Some(place);
        self.last = place;
        self.swap = 0.;
        self.start_over();
        (self.scroll, self.scroll_to) = (0., 0.);
        self.lay_out();
        // start where the worn item can be seen
        let shelf = self.shelf(place);
        let worn = shelf.worn.clone();
        if let Some(at) = shelf.items.iter().position(|item| item.id == worn) {
            let r = self.cell(at + 1);
            if r.bottom() > self.geo.grid.bottom() {
                self.scroll = (r.bottom() - self.geo.grid.bottom() + self.geo.cell.1 * 0.4).min(self.max_scroll());
                self.scroll_to = self.scroll;
            }
        }
        self.lay_out();
        if self.keys {
            self.point_at_again(Some(&Act::Equip(worn)));
        }
        self.update_outfit();
    }

    pub fn go_home(&mut self) {
        let Some(from) = self.place.take() else {
            return;
        };
        self.listen(false);
        self.start_over();
        self.lay_out();
        if self.keys {
            self.point_at_again(Some(&Act::Open(from)));
        }
        self.update_outfit();
    }

    /// The view as the place has it, without what the player turned
    fn start_over(&mut self) {
        (self.turn, self.tilt, self.zoom) = (0., 0., 1.);
        self.trail_id += 1;
        self.hover = None;
    }

    fn equip(&mut self, id: &str) {
        let Some((place, slot)) = self.place.and_then(|place| Some((place, slot_of(place)?))) else {
            return;
        };
        if self.shelf(place).worn == id {
            return;
        }
        id.clone_into(&mut self.shelves[place.at()].worn);
        self.scan = 0.;
        self.update_outfit();
        self.lay_out();
        self.wishes.push(Wish::Wear(slot, id.to_owned()));
    }

    fn change(&mut self, change: impl FnOnce(&mut Options)) {
        change(&mut self.options);
        self.trail_id += 1;
        self.lay_out();
        self.wishes.push(Wish::Change(self.options.clone()));
    }

    pub fn listen(&mut self, on: bool) {
        if on != self.listening {
            self.listening = on;
            self.pressed = None;
            self.lay_out();
        }
    }

    /// The key to quickhack with was pressed.
    pub fn heard(&mut self, key: String) {
        self.listen(false);
        if key != self.options.hack_key {
            self.change(|o| o.hack_key = key);
        }
    }

    fn activate(&mut self, act: Act) {
        if self.hots.iter().any(|hot| hot.act == act && !hot.enabled) {
            return;
        }
        match act {
            Act::Open(place) => self.open_place(place),
            Act::Home => self.go_home(),
            Act::Equip(id) => self.equip(&id),
            Act::Unequip => self.equip(""),
            Act::DrawCape => self.wishes.push(Wish::DrawCape),
            Act::EditCape(id) => self.wishes.push(Wish::EditCape(id)),
            Act::DeleteCape(id) => self.wishes.push(Wish::DeleteCape(id)),
            Act::InGame => self.change(|o| o.in_game = !o.in_game),
            Act::ShowOthers => self.change(|o| o.show_others = !o.show_others),
            Act::TrailOn => self.change(|o| o.trail = !o.trail),
            Act::TrailClassic => self.change(|o| o.surge = false),
            Act::TrailSurge => self.change(|o| o.surge = true),
            Act::TrailFast => self.change(|o| o.fast_only = !o.fast_only),
            Act::HackKey => self.listen(!self.listening),
            Act::HackTime(at) => self.change(|o| o.hack_seconds = HACK_SECONDS[at]),
            Act::HackReadout => self.change(|o| o.hack_readout = !o.hack_readout),
            Act::HackSound => self.change(|o| o.hack_sound = !o.hack_sound),
            Act::HackAllow => self.change(|o| o.allow_hacks = !o.allow_hacks),
            Act::Extras => self.wishes.push(Wish::Extras),
            Act::Status(_) => {}
        }
    }

    // ---- layout ----

    pub fn cells(&self) -> usize {
        self.shelf(self.last).items.len() + 1 + usize::from(self.last == Place::Cape)
    }

    pub fn cell(&self, at: usize) -> Area {
        let g = &self.geo;
        let gap = 10. * g.u;
        let (column, row) = ((at % g.columns) as f32, (at / g.columns) as f32);
        let (w, h) = g.cell;
        area(g.grid.x + column * (w + gap), g.grid.y + row * (h + gap) - self.scroll, w, h)
    }

    pub fn max_scroll(&self) -> f32 {
        (self.geo.content - self.geo.grid.h).max(0.)
    }

    pub fn resize(&mut self, size: (f32, f32), density: f32) {
        self.density = density;
        if size == self.size {
            return;
        }
        self.size = size;
        self.lay_out();
        // the character is simply where it belongs, not flying there
        let shot = self.shot();
        self.yaw.jump(shot.yaw + self.turn);
        self.pitch.jump(shot.pitch + self.tilt);
        self.scale.jump(shot.scale * self.zoom);
        self.centre.0.jump(shot.centre.0);
        self.centre.1.jump(shot.centre.1);
        self.target.0.jump(shot.y);
        self.target.1.jump(shot.z);
        if self.boot == 0. {
            self.yaw.x -= 50.; // turns to face you
        }
    }

    pub fn face(&self, units: f32, weight: i32, spacing: f32) -> Face {
        let u = self.geo.u;
        Face { size: (units * u).round().max(9.), weight, spacing: spacing * u }
    }

    fn lay_out(&mut self) {
        if self.size.0 < 8. || self.size.1 < 8. {
            return;
        }
        let hovered = self.pointed().map(|hot| hot.act.clone());
        let (w, h) = self.size;
        let mut g = Layout { u: (w / 1120.).min(h / 680.).clamp(0.55, 1.7), ..Layout::default() };
        let u = g.u;
        let margin = 36. * u;

        g.extras = area(w - margin - 118. * u, 26. * u, 118. * u, 34. * u);
        g.back = area(margin, 26. * u, 104. * u, 34. * u);
        g.bar = area(margin, 118. * u, 12. * u, h - (118. + 112.) * u);

        // home: places down each side of the character
        let (top, bottom) = (92. * u, h - 74. * u);
        let (tile, head) = (94. * u, 24. * u);
        let block = tile + head;
        let near = (w * 0.180).clamp(196. * u, 330. * u);
        let trail = self.has(Place::Trail);
        for place in PLACES.into_iter().filter(|place| self.has(*place)) {
            let i = place.at();
            let left = place.is_left();
            // two on a side sit across from the middle two of four
            let rows = if left || !trail { 4 } else { 3 };
            let row = match place {
                _ if left => i,
                _ if trail => i - Place::Back.at(),
                Place::Back => 1,
                _ => 2,
            };
            let inner = near + if row > 0 && row < rows - 1 { 38. * u } else { 0. };
            let outer = (inner + 306. * u).min(w / 2. - margin - 26. * u);
            let share = if rows == 4 { 0.12 + 0.2533 * row as f32 } else { 0.17 + 0.33 * row as f32 };
            let half = block / 2.;
            let middle = (top + (bottom - top) * share).min(bottom - half).max(top + half);
            let y = middle - half;
            g.block[i] = area(if left { w / 2. - outer } else { w / 2. + inner }, y, outer - inner, block);
            g.home[i] = area(if left { w / 2. - inner - tile } else { w / 2. + inner }, y + head, tile, tile);
        }

        // a place open: tabs, the character, the list
        let (tab, tab_gap) = (58. * u, 8. * u);
        let tabs = PLACES.len() as f32 * (tab + tab_gap) - tab_gap;
        let mut tab_y = (h - tabs) / 2. + 4. * u;
        for place in PLACES.into_iter().filter(|place| self.has(*place)) {
            g.tabs[place.at()] = area(margin, tab_y, 66. * u, tab);
            tab_y += tab + tab_gap;
        }
        let panel_x = (w * 0.47).min(w - margin - 470. * u);
        g.panel = area(panel_x, 78. * u, w - margin - panel_x, h - (78. + 70.) * u);
        g.details = area(g.panel.x, g.panel.bottom() - 148. * u, g.panel.w, 148. * u);
        let grid_y = g.panel.y + 78. * u;
        g.grid = area(g.panel.x, grid_y, g.panel.w - 14. * u, g.details.y - 16. * u - grid_y);
        let gap = 10. * u;
        g.columns = (((g.grid.w + gap) / (112. * u + gap)) as usize).max(2);
        g.cell.0 = (g.grid.w - gap * (g.columns - 1) as f32) / g.columns as f32;
        g.cell.1 = g.cell.0 + 16. * u;
        // the implants share their page with what they do
        let room = g.grid.h;
        let spare = (room - 330. * u).max(0.);
        let tight = room < 284. * u; // a small window: it goes without the heading
        let implants = if tight { 88. } else { 120. } * u;
        if self.last == Place::Neural {
            g.cell = (g.cell.0.min(136. * u), implants);
        }
        let below = if tight { 8. * u } else { 12. * u + (spare * 0.35).min(24. * u) };
        g.hacks = area(g.panel.x, g.grid.y + implants + below, g.panel.w, if tight { 0. } else { 22. * u });
        let step = if tight { 34. * u } else { ((room - 150. * u) / 4.).clamp(34. * u, 42. * u) + (spare * 0.12).min(12. * u) };
        let line = (36. * u).min(step - 2. * u);
        g.hack_key = area(g.panel.x, g.hacks.bottom() + if tight { 0. } else { 4. * u }, g.panel.w, line);
        g.hack_button = area(g.panel.right() - 170. * u, g.hack_key.y + 2. * u, 170. * u, line - 4. * u);
        let times = HACK_SECONDS.len();
        let time_x = |i: usize| g.panel.right() - (times - i) as f32 * 46. * u + 6. * u;
        g.hack_times = (0..times).map(|i| area(time_x(i), g.hack_key.y + step + 3. * u, 40. * u, line - 6. * u)).collect();
        // what you see and what you hear, side by side
        g.hack_readout = area(g.panel.x, g.hack_key.y + 2. * step, g.panel.w / 2. - 14. * u, line);
        g.hack_sound = g.hack_readout.moved(g.panel.w / 2., 0.);
        g.hack_allow = area(g.panel.x, g.hack_key.y + 3. * step, g.panel.w, line);
        if self.last == Place::Neural {
            g.grid.h = g.cell.1;
        }
        let rows = self.cells().div_ceil(g.columns) as f32;
        g.content = rows * g.cell.1 + (rows - 1.) * gap;

        // afterimages
        let mut y = g.panel.y + 82. * u;
        g.trail_on = area(g.panel.x, y, g.panel.w, 46. * u);
        y += (46. + 28.) * u;
        let card = ((g.panel.w - 14. * u) / 2., (g.panel.bottom() - y - 62. * u).min(230. * u).max(120. * u));
        g.trail_classic = area(g.panel.x, y, card.0, card.1);
        g.trail_surge = area(g.panel.x + card.0 + 14. * u, y, card.0, card.1);
        g.trail_fast = area(g.panel.x, y + card.1 + 16. * u, g.panel.w, 46. * u);
        self.geo = g;

        // footer
        let (foot_y, foot_h) = (h - 48. * u, 32. * u);
        let words = self.face(16., SEMI, 0.4);
        let switch = |x: f32, text: &str| area(x, foot_y, width_of(text, words) + 54. * u, foot_h);
        let in_game = switch(margin, t("brthrhd.cosmetics.in_game"));
        let others = switch(in_game.right() + 22. * u, t("brthrhd.cosmetics.show_others"));
        let small = self.face(14., SEMI, 0.6);
        for words in [true, false] {
            // just the lights when there's no room for words
            let mut x = w - margin;
            let mut places: Vec<Area> = Vec::new();
            for status in self.statuses.iter().rev() {
                let w = if words { width_of(&status.title, small) + 24. * u } else { 16. * u };
                x -= w;
                places.insert(0, area(x, foot_y, w, foot_h));
                x -= 16. * u;
            }
            (self.geo.status, self.geo.status_words) = (places, words);
            if x > others.right() + 4. * u {
                break;
            }
        }
        (self.geo.in_game, self.geo.show_others) = (in_game, others);

        self.scroll_to = self.scroll_to.clamp(0., self.max_scroll());
        self.scroll = self.scroll.clamp(0., self.max_scroll());
        self.hots = self.find_hots();
        self.point_at_again(hovered.as_ref());
    }

    fn find_hots(&self) -> Vec<Hot> {
        let g = &self.geo;
        let o = &self.options;
        let mut list: Vec<Hot> = Vec::new();
        let mut add = |area: Area, act: Act, label: String, tip: String, enabled: bool| {
            list.push(Hot { area, act, label, tip, enabled });
        };
        let switch = |name: &str, on: bool| format!("{name}, {}", on_off(on));
        let none = String::new;
        match self.place {
            None => {
                for place in PLACES.into_iter().filter(|place| self.has(*place)) {
                    let shelf = self.shelf(place);
                    let what = match self.item(place, &shelf.worn) {
                        _ if place == Place::Trail => match (o.trail, o.surge) {
                            (false, _) => t("brthrhd.cosmetics.off"),
                            (true, true) => t("brthrhd.cosmetics.trail.surge"),
                            (true, false) => t("brthrhd.cosmetics.trail.classic"),
                        },
                        Some(item) => &item.name,
                        None => t("brthrhd.cosmetics.empty"),
                    };
                    add(g.block[place.at()], Act::Open(place), format!("{}, {what}", shelf.name), none(), true);
                }
            }
            Some(open) => {
                add(g.back, Act::Home, t("brthrhd.cosmetics.back").to_owned(), none(), true);
                for place in PLACES.into_iter().filter(|place| self.has(*place)) {
                    let name = &self.shelf(place).name;
                    add(g.tabs[place.at()], Act::Open(place), name.clone(), name.clone(), true);
                }
                if open == Place::Trail {
                    let fast = t("brthrhd.cosmetics.trail.fast");
                    add(g.trail_on, Act::TrailOn, switch(t("brthrhd.cosmetics.trail.on"), o.trail), none(), true);
                    add(g.trail_classic, Act::TrailClassic, t("brthrhd.cosmetics.trail.classic").to_owned(), none(), o.trail);
                    add(g.trail_surge, Act::TrailSurge, t("brthrhd.cosmetics.trail.surge").to_owned(), none(), o.trail);
                    let tip = t("brthrhd.cosmetics.trail.fast_tip").to_owned();
                    add(g.trail_fast, Act::TrailFast, switch(fast, o.fast_only), tip, o.trail);
                } else {
                    self.cell_hots(open, &mut add);
                }
            }
        }
        let tip = t("brthrhd.cosmetics.in_game_tip").to_owned();
        add(g.in_game, Act::InGame, switch(t("brthrhd.cosmetics.in_game"), o.in_game), tip, true);
        let tip = t("brthrhd.cosmetics.show_others_tip").to_owned();
        add(g.show_others, Act::ShowOthers, switch(t("brthrhd.cosmetics.show_others"), o.show_others), tip, true);
        for (i, (status, area)) in self.statuses.iter().zip(&g.status).enumerate() {
            add(*area, Act::Status(i), format!("{}: {}", status.title, status.text), status.text.clone(), true);
        }
        let tip = if self.extras { t("brthrhd.cosmetics.extras_tip") } else { t("brthrhd.cosmetics.extras_pick") };
        add(g.extras, Act::Extras, t("brthrhd.cosmetics.extras").to_owned(), tip.to_owned(), self.extras);
        list
    }

    fn cell_hots(&self, open: Place, add: &mut impl FnMut(Area, Act, String, String, bool)) {
        let g = &self.geo;
        let o = &self.options;
        let shelf = self.shelf(open);
        let shown = g.grid.grown(4.);
        let mut cells = (0..self.cells()).map(|at| self.cell(at).shared(shown));
        let mut next = || cells.next().unwrap_or_default();
        add(next(), Act::Equip(String::new()), t("brthrhd.cosmetics.nothing").to_owned(), String::new(), true);
        if open == Place::Cape {
            add(next(), Act::DrawCape, t("brthrhd.cosmetics.draw_cape").to_owned(), String::new(), true);
        }
        for item in &shelf.items {
            let worn = item.id == shelf.worn;
            let label = if worn { format!("{}, {}", item.name, t("brthrhd.cosmetics.equipped")) } else { item.name.clone() };
            add(next(), Act::Equip(item.id.clone()), label, String::new(), true);
        }
        if open == Place::Neural {
            let key = game_keys::label(&o.hack_key);
            let (label, tip) = if self.listening {
                (t("brthrhd.cosmetics.hack.press").to_owned(), tf("brthrhd.cosmetics.hack.press_tip", &[&key]))
            } else {
                (tf("brthrhd.cosmetics.hack.key_label", &[&key]), t("brthrhd.cosmetics.hack.key_tip").to_owned())
            };
            add(g.hack_button, Act::HackKey, label, tip, true);
            for (i, (seconds, area)) in HACK_SECONDS.iter().zip(&g.hack_times).enumerate() {
                let mut label = if *seconds == 1 {
                    t("brthrhd.cosmetics.hack.second").to_owned()
                } else {
                    tf("brthrhd.cosmetics.hack.seconds", &[seconds])
                };
                if *seconds == o.hack_seconds {
                    label = format!("{label}, {}", t("brthrhd.cosmetics.selected"));
                }
                add(*area, Act::HackTime(i), label, String::new(), true);
            }
            let mut switch = |area: Area, act: Act, name: &str, on: bool, tip: &str| {
                add(area, act, format!("{name}, {}", on_off(on)), tip.to_owned(), true);
            };
            let (name, tip) = (t("brthrhd.cosmetics.hack.readout"), t("brthrhd.cosmetics.hack.readout_tip"));
            switch(g.hack_readout, Act::HackReadout, name, o.hack_readout, tip);
            let (name, tip) = (t("brthrhd.cosmetics.hack.sound"), t("brthrhd.cosmetics.hack.sound_tip"));
            switch(g.hack_sound, Act::HackSound, name, o.hack_sound, tip);
            let (name, tip) = (t("brthrhd.cosmetics.hack.allow"), t("brthrhd.cosmetics.hack.allow_tip"));
            switch(g.hack_allow, Act::HackAllow, name, o.allow_hacks, tip);
        }
        if let Some(worn) = self.item(open, &shelf.worn) {
            let (u, h) = (g.u, 34. * g.u);
            let r = area(g.details.right() - 134. * u, g.details.bottom() - h - 16. * u, 118. * u, h);
            add(r, Act::Unequip, t("brthrhd.cosmetics.unequip").to_owned(), String::new(), true);
            if worn.own {
                let r = area(r.x - 94. * u, r.y, 84. * u, h);
                add(r, Act::DeleteCape(worn.id.clone()), t("brthrhd.cosmetics.delete").to_owned(), String::new(), true);
                let r = r.moved(-94. * u, 0.);
                add(r, Act::EditCape(worn.id.clone()), t("brthrhd.cosmetics.edit").to_owned(), String::new(), true);
            }
        }
    }

    // ---- time ----

    /// Whether anything moves that has to be seen to the end, also when nothing else does
    pub fn busy(&self) -> bool {
        let moving = |s: &Spring, slack: f32| s.v.abs() > slack;
        self.boot < 1.6
            || self.swap < 1.
            || if self.place.is_some() { self.open < 1. } else { self.open > 0. }
            || self.scan <= 1.
            || self.dragging.is_some()
            || self.run > 0.01
            || (self.scroll - self.scroll_to).abs() > 0.3
            || moving(&self.yaw, 0.6)
            || moving(&self.scale, 0.3)
            || moving(&self.centre.0, 0.6)
            || moving(&self.target.0, 0.05)
            || moving(&self.head.0, 0.8)
            || (self.hover.is_some() && self.hover_time < 0.7)
            || self.heat.iter().any(|(_, warm)| *warm > 0. && *warm < 1.)
    }

    pub fn advance(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        if self.size.0 < 8. {
            return;
        }
        if self.animated {
            self.time += dt;
        }
        self.boot += dt;
        self.hover_time += dt;
        toward(&mut self.open, if self.place.is_some() { 1. } else { 0. }, 2.8 * dt);
        toward(&mut self.swap, 1., 3.2 * dt);
        if self.scan <= 1. {
            self.scan += dt * 1.7;
        }
        if (self.scroll - self.scroll_to).abs() > 0.3 {
            self.scroll += (self.scroll_to - self.scroll) * (1. - (-16. * dt).exp());
            self.lay_out();
        }

        // warmth under the pointer
        let hot = self.pointed().filter(|hot| hot.enabled).map(|hot| hot.act.clone());
        if let Some(hot) = &hot
            && !self.heat.iter().any(|(act, _)| act == hot)
        {
            self.heat.push((hot.clone(), 0.));
        }
        for (act, warm) in &mut self.heat {
            let on = Some(&*act) == hot.as_ref();
            toward(warm, if on { 1. } else { 0. }, if on { 9. } else { 5. } * dt);
        }
        self.heat.retain(|(act, warm)| *warm > 0. || Some(act) == hot.as_ref());

        // camera
        let shot = self.shot();
        let speed = match (self.dragging, self.place) {
            (Some(_), _) => 26.,
            (None, None) if self.open <= 0. => 6.5,
            _ => 7.5,
        };
        let yaw = shot.yaw + self.turn;
        if self.dragging.is_none() {
            // the short way round
            while (yaw - self.yaw.x).abs() > 180. {
                self.yaw.x += if yaw > self.yaw.x { 360. } else { -360. };
            }
        }
        self.yaw.step(yaw, dt, speed);
        self.pitch.step((shot.pitch + self.tilt).clamp(-35., 60.), dt, speed);
        self.scale.step(shot.scale * self.zoom, dt, speed);
        self.centre.0.step(shot.centre.0, dt, speed);
        self.centre.1.step(shot.centre.1, dt, speed);
        self.target.0.step(shot.y, dt, speed);
        self.target.1.step(shot.z, dt, speed);

        // eyes on the pointer, as far as a neck goes
        let facing = (self.yaw.x + 180.).rem_euclid(360.) - 180.;
        let (mut look_yaw, mut look_pitch) = (0., 0.);
        if let Some(mouse) = self.mouse.filter(|_| facing.abs() < 80. && self.place != Some(Place::Trail)) {
            let head = self.camera().project(vec3(0., 28., 0.));
            let much = if self.place == Some(Place::Head) { 0.45 } else { 1. }; // small moves look big up close
            look_yaw = ((mouse.0 - head.0) / self.size.0 * 110. * much - facing).clamp(-42., 42.);
            look_pitch = ((mouse.1 - head.1) / self.size.1 * 50. * much).clamp(-22., 24.);
        }
        self.head.0.step(look_yaw, dt, 7.);
        self.head.1.step(look_pitch, dt, 7.);

        // arm blades come out to be looked at
        let arms = self.place == Some(Place::Arms) || (self.place.is_none() && hot == Some(Act::Open(Place::Arms)));
        let cycle = self.time % 3.4;
        let out = arms && cycle > 0.5 && cycle < 2.4;
        toward(&mut self.deploy, if out { 1. } else { 0. }, if arms && cycle < 2.4 { 7. } else { 3. } * dt);

        // on the afterimages' screen the character runs, leaving them behind
        let run = self.place == Some(Place::Trail) && self.animated;
        toward(&mut self.run, if run { 1. } else { 0. }, 3. * dt);
        self.phase += dt * 11.5 * self.run;
    }

    pub fn warm(&self, act: &Act) -> f32 {
        self.heat.iter().find(|(hot, _)| hot == act).map_or(0., |(_, warm)| *warm)
    }

    /// Whether the keyboard is on it
    pub fn focused(&self, act: &Act) -> bool {
        self.keys && self.pointed().is_some_and(|hot| hot.act == *act)
    }

    fn camera(&self) -> Camera {
        Camera {
            yaw: self.yaw.x,
            pitch: self.pitch.x,
            scale: self.scale.x.max(1.),
            target: vec3(0., self.target.0.x, self.target.1.x),
            centre: (self.centre.0.x, self.centre.1.x),
        }
    }

    fn shot(&self) -> Shot {
        let g = &self.geo;
        let ((w, h), u) = (self.size, g.u);
        let wings = self.outfit.back.ends_with("_wings");
        let Some(place) = self.place else {
            let sway = if self.animated { 4. * (self.time * 0.35).sin() } else { 0. };
            let full = (h - 190. * u) / 34. * if wings { 0.84 } else { 1. };
            let mut shot =
                Shot { yaw: 16. + sway, pitch: 7., scale: full, centre: (w / 2., h * 0.5 + 8. * u), y: 16.4, z: 0. };
            // turn towards what is being pointed at
            if let Some(Act::Open(at)) = self.pointed().map(|hot| &hot.act) {
                shot.yaw = match at {
                    Place::Head => 22.,
                    Place::Neural => 48.,
                    Place::Arms => 26.,
                    Place::Legs => 20.,
                    _ => -112., // the right side's places are on the back
                };
                shot.scale *= 1.03;
            }
            return shot;
        };
        let (x0, x1) = (g.tabs[0].right(), g.panel.x);
        let (room, cx, cy) = (x1 - x0, (x0 + x1) / 2., h * 0.5);
        let shot = |yaw: f32, pitch: f32, tall: f32, wide: f32, down: f32, y: f32, z: f32| Shot {
            yaw,
            pitch,
            scale: ((h - 130. * u) / tall).min(room / wide),
            centre: (cx, cy + down * u),
            y,
            z,
        };
        match place {
            Place::Head => shot(28., 6., 15., 14., 10., 28.6, 0.),
            Place::Neural => shot(152., 7., 17., 15., 6., 26.8, -1.),
            Place::Arms => shot(30., 6., 23., 20., 0., 17., 0.),
            Place::Legs => shot(32., 8., 19., 15., 0., 7.5, 0.),
            Place::Back if wings => shot(168., 8., 36., 43., 0., 18., -3.),
            Place::Back => shot(146., 8., 20., 17., 0., 19., -2.),
            Place::Cape => shot(150., 6., 25., 19., 0., 15., -2.),
            Place::Trail => {
                let mut shot = shot(62., 5., 44., 42., 10., 16.5, 0.);
                shot.centre.0 += 0.13 * room;
                shot
            }
        }
    }

    /// What the scene looks like right now
    pub fn frame(&self) -> Frame {
        let mut wires = [Wire::default(); 7];
        let mut highlight = None;
        for place in PLACES {
            let heat = self.warm(&Act::Open(place));
            let bracket = if self.place.is_none() { heat } else { 0. };
            wires[place.at()] = Wire {
                shown: self.has(place),
                tile: self.geo.home[place.at()],
                heat,
                bracket,
                filled: if place == Place::Trail { self.options.trail } else { !self.shelf(place).worn.is_empty() },
            };
            if bracket > highlight.map_or(0., |(_, much)| much) {
                highlight = slot_of(place).or(Some(Slot::Back)).map(|slot| (slot, bracket));
            }
        }
        let mut implant = Implant { strength: 0., color: RED_DIM, live: false };
        if self.last == Place::Neural {
            let worn = self.shelf(Place::Neural).worn.as_str();
            let id = self.trying().unwrap_or(worn);
            let live = self.item(Place::Neural, id).is_some();
            implant = Implant {
                strength: smooth((self.open - 0.25) / 0.75) * smooth(self.swap * 1.6 - 0.6),
                color: match (live, id == worn) {
                    (false, _) => RED_DIM,
                    (true, true) => YELLOW,
                    (true, false) => CYAN,
                },
                live,
            };
        }
        let still = 1. - self.run;
        Frame {
            size: self.size,
            density: self.density,
            u: self.geo.u,
            time: self.time,
            boot: self.boot,
            open: self.open,
            animated: self.animated,
            camera: self.camera(),
            pose: Pose {
                time: self.time,
                breathe: (self.time * 1.7).sin(),
                head_yaw: self.head.0.x * still,
                head_pitch: self.head.1.x * still,
                deploy: smooth(self.deploy),
                run: self.run,
                phase: self.phase,
                scan: (self.scan <= 1. && self.animated).then_some(self.scan),
                highlight: highlight.filter(|(slot, _)| *slot != Slot::Neural),
            },
            outfit: self.outfit.clone(),
            skin: self.skin.clone(),
            tabs_right: self.geo.tabs[0].right(),
            panel_left: self.geo.panel.x,
            running: self.place == Some(Place::Trail),
            trail: self.place == Some(Place::Trail) && self.options.trail && self.run > 0.4,
            surge: self.options.surge,
            trail_id: self.trail_id,
            implant,
            wires,
        }
    }

    /// The pictures of the afterimages' page, when they have to be drawn anew
    pub fn cards_wanted(&mut self) -> Option<CardsFor> {
        let (skin, slim) = self.skin.clone()?;
        let u = self.geo.u;
        let size = ((self.geo.trail_classic.w - 4. * u).round(), (self.geo.trail_classic.h - 44. * u).round());
        let worn = self.worn_outfit();
        // only what can be seen next to the Sandevistan
        let outfit = Outfit { cape: String::new(), back: String::new(), ..worn };
        let wanted = CardsFor { size, density: self.density, skin, slim, outfit };
        let same = |old: &CardsFor| old.size == size && old.density == wanted.density && old.outfit == wanted.outfit;
        if !self.has(Place::Trail) || size.0 < 20. || size.1 < 20. || self.cards_for.as_ref().is_some_and(same) {
            return None;
        }
        self.cards_for = Some(wanted.clone());
        Some(wanted)
    }

    // ---- input ----

    fn hot_at(&self, at: (f32, f32)) -> Option<usize> {
        self.hots.iter().position(|hot| hot.area.has(at))
    }

    /// Where the character can be turned
    fn figure_area(&self) -> Area {
        let (g, h) = (&self.geo, self.size.1);
        let (top, tall) = (60. * g.u, h - 120. * g.u);
        if self.place.is_none() {
            let half = (g.home[Place::Back.at()].x - self.size.0 / 2.).max(1.);
            return area(self.size.0 / 2. - half, top, half * 2., tall);
        }
        let left = g.tabs[0].right();
        area(left, top, g.panel.x - left, tall)
    }

    fn set_hover(&mut self, hover: Option<usize>) {
        if hover != self.hover {
            self.hover = hover;
            self.hover_time = 0.;
            self.update_outfit();
        }
    }

    /// Finds what was pointed at after everything was laid out anew.
    fn point_at_again(&mut self, act: Option<&Act>) {
        let found = if self.keys || self.dragging.is_some() {
            act.and_then(|act| self.hots.iter().position(|hot| hot.act == *act))
        } else {
            self.mouse.and_then(|mouse| self.hot_at(mouse))
        };
        let same = found.is_some_and(|at| Some(&self.hots[at].act) == act);
        self.hover = found;
        if !same {
            self.hover_time = 0.;
            self.update_outfit();
        }
    }

    pub const fn is_dragging(&self) -> bool {
        self.dragging.is_some() || self.dragging_bar
    }

    /// Whether the pointer is on something to press, and whether it's on the character
    pub fn under_pointer(&self) -> (bool, bool) {
        let press = self.pointed().is_some_and(|hot| hot.enabled && !matches!(hot.act, Act::Status(_)));
        let figure = self.hover.is_none() && self.mouse.is_some_and(|mouse| self.figure_area().has(mouse));
        (press, figure)
    }

    pub fn pointer_moved(&mut self, at: (f32, f32)) {
        self.mouse = Some(at);
        if self.dragging_bar {
            let track = self.geo.grid.h;
            let thumb = track * track / track.max(self.geo.content);
            let share = ((at.1 - self.geo.grid.y - thumb / 2.) / (track - thumb).max(1.)).clamp(0., 1.);
            self.scroll = share * self.max_scroll();
            self.scroll_to = self.scroll;
            self.lay_out();
        } else if let Some(from) = self.dragging {
            self.dragging = Some(at);
            self.turn += (at.0 - from.0) * 0.55;
            self.tilt = (self.tilt + (at.1 - from.1) * 0.3).clamp(-40., 50.);
        } else {
            self.keys = false;
            self.set_hover(self.hot_at(at));
        }
    }

    pub fn pointer_pressed(&mut self, at: (f32, f32), twice: bool) {
        self.mouse = Some(at);
        self.keys = false;
        if self.listening {
            self.listen(false);
            return;
        }
        let (g, u) = (&self.geo, self.geo.u);
        let bar = area(g.grid.right() + 2. * u, g.grid.y, 14. * u, g.grid.h);
        if self.has_list() && self.max_scroll() > 0. && bar.has(at) {
            self.dragging_bar = true;
            self.pointer_moved(at);
            return;
        }
        self.set_hover(self.hot_at(at));
        if let Some(hot) = self.pointed() {
            self.pressed = Some(hot.act.clone());
        } else if self.figure_area().has(at) {
            if twice {
                (self.turn, self.tilt, self.zoom) = (0., 0., 1.);
            } else {
                self.dragging = Some(at);
            }
        }
    }

    pub fn pointer_released(&mut self) {
        self.dragging_bar = false;
        if self.dragging.take().is_some() {
            return;
        }
        let pressed = self.pressed.take();
        let under = self.mouse.and_then(|mouse| self.hot_at(mouse)).map(|at| self.hots[at].act.clone());
        if let Some(act) = pressed.filter(|act| Some(act) == under.as_ref()) {
            self.activate(act);
        }
    }

    pub fn pointer_left(&mut self) {
        if self.is_dragging() {
            return;
        }
        self.mouse = None;
        if !self.keys {
            self.set_hover(None);
        }
    }

    fn has_list(&self) -> bool {
        self.place.is_some_and(|place| place != Place::Trail)
    }

    /// `by` is how far to go down, in pixels.
    pub fn wheel(&mut self, by: f32) {
        let Some(at) = self.mouse else {
            return;
        };
        if self.has_list() && at.0 >= self.geo.panel.x {
            self.scroll_to = (self.scroll_to + by).clamp(0., self.max_scroll());
        } else if self.figure_area().has(at) {
            self.zoom = (self.zoom * 1.12f32.powf(-by / 53.)).clamp(0.7, 2.2);
        }
    }

    /// Walks through everything here. False when that was the last one.
    pub fn tab(&mut self, back: bool) -> bool {
        let count = self.hots.len();
        let at = self.hover.filter(|_| self.keys);
        let enabled = |at: &usize| self.hots[*at].enabled;
        let next = if back {
            (0..at.unwrap_or(count)).rev().find(enabled)
        } else {
            (at.map_or(0, |at| at + 1)..count).find(enabled)
        };
        self.keys = next.is_some();
        self.set_hover(next);
        self.bring_into_view();
        next.is_some()
    }

    /// Where something is, also when it's scrolled away
    fn whole_area(&self, at: usize) -> Area {
        let hot = &self.hots[at];
        if self.has_list() && hot.act.is_cell() {
            return self.cell(at - self.first_cell());
        }
        hot.area
    }

    fn first_cell(&self) -> usize {
        self.hots.iter().position(|hot| hot.act.is_cell()).unwrap_or(0)
    }

    /// To the nearest thing in a direction
    pub fn step(&mut self, x: f32, y: f32) {
        self.keys = true;
        let start = self.hover.map_or((self.size.0 / 2., self.size.1 / 2.), |at| self.whole_area(at).middle());
        let score = |at: usize, spread: f32| {
            let to = self.whole_area(at).middle();
            let d = (to.0 - start.0, to.1 - start.1);
            let along = d.0 * x + d.1 * y;
            let across = (d.0 * y).abs() + (d.1 * x).abs();
            (along >= 4. && across <= along * spread).then_some(along + across * 2.2)
        };
        let best = |spread: f32| {
            let others = (0..self.hots.len()).filter(|at| Some(*at) != self.hover && self.hots[*at].enabled);
            others.filter_map(|at| Some((score(at, spread)?, at))).min_by(|a, b| a.0.total_cmp(&b.0))
        };
        // what's really in that direction, before what's only somewhat there
        let best = best(1.2).or_else(|| best(4.));
        if let Some((_, best)) = best {
            self.set_hover(Some(best));
            self.bring_into_view();
        }
    }

    fn bring_into_view(&mut self) {
        let Some(at) = self.hover.filter(|at| self.has_list() && self.hots[*at].act.is_cell()) else {
            return;
        };
        let r = self.whole_area(at).moved(0., self.scroll - self.scroll_to);
        let grid = self.geo.grid;
        if r.y < grid.y {
            self.scroll_to -= grid.y - r.y;
        } else if r.bottom() > grid.bottom() {
            self.scroll_to += r.bottom() - grid.bottom();
        }
        self.scroll_to = self.scroll_to.clamp(0., self.max_scroll());
    }

    /// Presses what the keyboard is on.
    pub fn press_focused(&mut self) {
        if let Some(act) = self.pointed().map(|hot| hot.act.clone()) {
            self.keys = true;
            self.activate(act);
        }
    }

    /// The keyboard went elsewhere.
    pub fn blur(&mut self) {
        self.listen(false);
        if self.keys {
            self.keys = false;
            self.set_hover(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(size: (f32, f32), spine: bool) -> View {
        let mut view = View::new();
        for place in PLACES {
            let items = (0..12).map(|i| Item { id: format!("item_{i}"), name: format!("Item {i}"), ..Item::default() });
            let worn = if place == Place::Back && spine { SPINE } else { "item_9" };
            let name = format!("{place:?}");
            view.fill(place, Shelf { name, caption: String::new(), items: items.collect(), worn: worn.to_owned() });
        }
        let light = |title: &str| Status { title: title.to_owned(), text: String::new(), level: Level::Good };
        view.set_statuses(vec![light("Synced"), light("Some instance"), light("Last game")], true);
        view.resize(size, 1.);
        view
    }

    fn check(view: &View) {
        let window = area(0., 0., view.size.0, view.size.1).grown(0.5);
        for (i, a) in view.hots.iter().enumerate().filter(|(_, hot)| hot.area.w > 0. && hot.area.h > 0.) {
            let r = a.area;
            assert!(window.has((r.x, r.y)) && window.has((r.right(), r.bottom())), "{:?} is outside: {r:?}", a.act);
            for b in &view.hots[i + 1..] {
                let both = r.shared(b.area);
                assert!(both.w < 1. || both.h < 1., "{:?} and {:?} overlap at {:?}", a.act, b.act, view.size);
            }
        }
    }

    #[test]
    fn everything_has_its_own_place() {
        for size in [(1200., 720.), (900., 520.), (1920., 1000.), (640., 420.), (2560., 1360.), (1000., 900.)] {
            for spine in [false, true] {
                let mut view = shown(size, spine);
                check(&view);
                for place in PLACES.into_iter().filter(|place| *place != Place::Trail || spine) {
                    view.open_place(place);
                    check(&view);
                }
            }
        }
    }

    #[test]
    fn trying_something_on_is_not_wearing_it() {
        let mut view = shown((1200., 720.), false);
        view.open_place(Place::Head); // where the worn one, item_9, can be seen
        let cell = view.cell(9).middle();
        view.pointer_moved(cell);
        assert_eq!((view.trying(), view.frame().outfit.head.as_str()), (Some("item_8"), "item_8"));
        assert!(view.wishes.is_empty());
        view.pointer_pressed(cell, false);
        view.pointer_released();
        assert!(view.wishes == [Wish::Wear(Slot::Head, "item_8".to_owned())]);
        view.pointer_left();
        assert_eq!(view.frame().outfit.head, "item_8");
        // released somewhere else it's no click
        view.pointer_pressed(cell, false);
        view.pointer_moved(view.geo.back.middle());
        view.pointer_released();
        assert_eq!(view.place, Some(Place::Head));
    }

    #[test]
    fn afterimages_go_with_the_sandevistan() {
        let mut view = shown((1200., 720.), true);
        view.open_place(Place::Trail);
        assert!(view.frame().running);
        view.wear(Place::Back, "");
        assert_eq!(view.place, None);
        assert!(!view.hots.iter().any(|hot| hot.act == Act::Open(Place::Trail)));
    }

    #[test]
    fn the_keyboard_gets_everywhere() {
        let mut view = shown((1200., 720.), false);
        view.open_place(Place::Head);
        view.blur();
        let count = view.hots.len();
        for _ in 0..count {
            assert!(view.tab(false));
        }
        assert!(!view.tab(false));
        assert!(view.tab(true));
        view.blur();
        view.keys = true;
        view.set_hover(Some(view.first_cell()));
        for _ in 0..30 {
            view.step(0., 1.);
        }
        assert!(view.scroll_to > 0. || view.max_scroll() == 0.);
        view.go_home();
        assert_eq!(view.pointed().map(|hot| &hot.act), Some(&Act::Open(Place::Head)));
        view.press_focused();
        assert_eq!(view.place, Some(Place::Head));
    }

    #[test]
    fn a_key_is_only_taken_while_it_listens() {
        let mut view = shown((1200., 720.), false);
        view.open_place(Place::Neural);
        view.activate(Act::HackKey);
        assert!(view.listening);
        view.heard("key.keyboard.g".to_owned());
        assert!(!view.listening);
        assert!(matches!(view.wishes.as_slice(), [Wish::Change(o)] if o.hack_key == "key.keyboard.g"));
        view.activate(Act::HackKey);
        view.go_home();
        assert!(!view.listening);
    }
}
