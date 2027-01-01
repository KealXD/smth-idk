//! The badge next to your name in game, the colours of the name, and the code that unlocks them
use std::time::Instant;

use brthrhd::name_colours::{Look, Rgb, letters, parse};
use brthrhd::party::Badge;
use freya::prelude::*;
use skia_safe::font_style::{FontStyle, Slant, Weight, Width};
use skia_safe::textlayout::{FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle};
use skia_safe::{Color as Ink, Data, Image};

use super::use_ours;
use crate::Route;
use crate::brthrhd::paint::{Painter, linear, rgb, rgba};
use crate::brthrhd::social::{client, use_social};
use crate::components::{Button, ColorPicker, Dropdown, IconType, TextInput, toggle_controlled};
use crate::hooks::run_to_end_for;
use crate::i18n::{t, tf};
use crate::layout::SearchItem;
use crate::theme::{colors, rounded};
use crate::ui::{border_all_color, note};
use crate::view::app::settings::{
    first_section_header, section_header, settings_control_width, settings_page, settings_row,
};

/// Where the pictures of the badges come from; each size is drawn for itself.
const SIZES: [u32; 6] = [40, 48, 56, 64, 96, 128];
const PRESETS: [(&str, &str); 8] = [
    ("Sunset", "ff5e62-ff9966-ffd166"),
    ("Ocean", "36d1dc-5b86e5"),
    ("Aurora", "00f5a0-00d9f5-b388ff"),
    ("Neon", "ff2bd6-7a5cff-00e5ff"),
    ("Gold", "ffe08a-ffb300-fff3c4"),
    ("Fire", "ffe259-ff7b00-ff3d3d"),
    ("Ice", "ffffff-8fd3ff"),
    ("Mint", "a8ff78-78ffd6"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    White,
    One,
    Gradient,
    Rainbow,
}

impl Effect {
    const ALL: [Self; 4] = [Self::White, Self::One, Self::Gradient, Self::Rainbow];

    fn of(look: &Look) -> Self {
        match look.colours.len() {
            _ if look.rainbow => Self::Rainbow,
            0 => Self::White,
            1 => Self::One,
            _ => Self::Gradient,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::White => t("brthrhd.extras.effect.white"),
            Self::One => t("brthrhd.extras.effect.one"),
            Self::Gradient => t("brthrhd.extras.effect.gradient"),
            Self::Rainbow => t("brthrhd.extras.effect.rainbow"),
        }
    }
}

/// What was picked for the name. The colours are remembered while another effect is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Picked {
    effect: Effect,
    colours: [Rgb; 3],
    third: bool,
    moves: bool,
}

impl Default for Picked {
    fn default() -> Self {
        Self {
            effect: Effect::White,
            colours: [[0xff, 0x4d, 0x6d], [0xff, 0xd1, 0x66], [0x4d, 0xd0, 0xe1]],
            third: false,
            moves: false,
        }
    }
}

impl Picked {
    /// Takes over what a look says, and leaves alone what it doesn't.
    fn follow(&mut self, look: &Look) {
        self.effect = Effect::of(look);
        for (mine, theirs) in self.colours.iter_mut().zip(&look.colours) {
            *mine = *theirs;
        }
        if look.colours.len() > 1 {
            self.third = look.colours.len() == 3;
        }
        if look.rainbow || look.colours.len() > 1 {
            self.moves = look.moves;
        }
    }

    const fn count(&self) -> usize {
        match self.effect {
            Effect::White | Effect::Rainbow => 0,
            Effect::One => 1,
            Effect::Gradient => if self.third { 3 } else { 2 },
        }
    }

    fn look(&self) -> Look {
        Look {
            rainbow: self.effect == Effect::Rainbow,
            moves: self.moves && matches!(self.effect, Effect::Rainbow | Effect::Gradient),
            colours: self.colours[..self.count()].to_vec(),
        }
    }
}

fn badge_picture(name: &str, side: f32) -> Option<Image> {
    let size = SIZES.into_iter().find(|size| *size as f32 >= side).unwrap_or(128);
    let png = brthrhd::bundled::get(&format!("cosmetics/textures/badge/{name}_{size}.png"))?;
    Image::from_encoded(Data::new_copy(png))?.make_raster_image(None, None)
}

/// A name, with a colour for each of its letters
fn name_line(fonts: &FontCollection, name: &str, ink: impl Fn(usize) -> Ink) -> Paragraph {
    let mut layout = ParagraphStyle::new();
    layout.set_max_lines(1);
    let mut builder = ParagraphBuilder::new(&layout, fonts.clone());
    for (at, letter) in name.chars().enumerate() {
        let mut style = TextStyle::new();
        style.set_font_size(24.);
        style.set_font_style(FontStyle::new(Weight::SEMI_BOLD, Width::NORMAL, Slant::Upright));
        style.set_font_families(&[&colors::active_theme().font, crate::theme::DEFAULT_FONT]);
        style.set_color(ink(at));
        builder.push_style(&style);
        builder.add_text(letter.to_string());
        builder.pop();
    }
    let mut paragraph = builder.build();
    paragraph.layout(2000.);
    paragraph
}

/// Your name as others see it over your head in game
#[derive(PartialEq)]
struct NameTag {
    name: String,
    /// Empty for none
    badge: &'static str,
    look: Look,
}

impl Component for NameTag {
    fn render(&self) -> impl IntoElement {
        let mut ms = use_state(|| 0u64);
        let looks = crate::motion::use_animations_enabled() && self.look.moves;
        let mut moves = use_state(|| looks);
        moves.set_if_modified(looks);
        use_hook(move || {
            spawn(async move {
                let start = Instant::now();
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                    if *moves.peek() {
                        ms.set(start.elapsed().as_millis() as u64);
                    }
                }
            });
        });
        let inks = letters(&self.look, self.name.chars().count(), *ms.read());
        let (name, badge) = (self.name.clone(), self.badge);
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            const TAG: f32 = 46.;
            const BADGE: f32 = 40.;
            const PAD: f32 = 6.;
            let RenderTarget::Background { canvas, font_collection } = &mut ctx.target else {
                return;
            };
            let p = Painter::new(canvas);
            let (w, h) = (ctx.size.width, ctx.size.height);
            let sky = [(0., rgb(0x6f, 0x9f, 0xe8)), (1., rgb(0xa9, 0xc8, 0xf5))];
            p.round(0., 0., w, h, 8., linear((0., 0.), (0., h), &sky));
            let of = |at: usize| inks.get(at).copied().unwrap_or([255; 3]);
            let text = name_line(font_collection, &name, |at| {
                let [r, g, b] = of(at);
                rgb(r, g, b)
            });
            let shadow = name_line(font_collection, &name, |at| {
                let [r, g, b] = of(at);
                rgb(r / 4, g / 4, b / 4) // as the game does it
            });
            let badge_w = if badge.is_empty() { 0. } else { BADGE + PAD };
            let wide = text.max_intrinsic_width() + badge_w + 2. * PAD;
            let (x, y) = (((w - wide) / 2.).round(), ((h - TAG) / 2.).round());
            p.rect(x, y, wide, TAG, rgba(0, 0, 0, 90));
            let density = canvas.local_to_device_as_3x3().scale_x().max(0.5);
            if let Some(picture) = badge_picture(badge, BADGE * density) {
                let side = (x + PAD, y + (TAG - BADGE) / 2.);
                p.image(&picture, side.0, side.1, BADGE, BADGE);
            }
            let at = (x + PAD + badge_w, y + (TAG - text.height()) / 2.);
            shadow.paint(canvas, (at.0 + 2., at.1 + 2.));
            text.paint(canvas, at);
        });
        rect().width(Size::fill()).height(Size::px(84.)).background(render).a11y_role(AccessibilityRole::Image).a11y_alt(
            tf("brthrhd.extras.preview", &[&self.name]),
        )
    }
}

/// A strip of the colours a look has
fn swatch(look: &Look) -> Rect {
    let inks = letters(&Look { moves: false, ..look.clone() }, 13, 0);
    let mut strip = LinearGradient::new().angle(-90.);
    for (at, [r, g, b]) in inks.iter().enumerate() {
        strip = strip.stop((Color::from_rgb(*r, *g, *b), at as f32 / 12. * 100.));
    }
    rect()
        .width(Size::px(56.))
        .height(Size::px(20.))
        .corner_radius(rounded(5.))
        .border(border_all_color(1., colors::component_border()))
        .background(strip)
}

#[derive(PartialEq)]
pub struct SettingsExtras;

impl Component for SettingsExtras {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let view = use_social().view();
        let connected = view.is_connected();
        let certain = connected && client().is_some_and(|client| client.is_certain());
        let known = view.badge.is_some();
        let badge = view.badge.clone().unwrap_or_default();
        let ready = certain && known;
        let colourable = ready && badge.premium;

        let mut picked = use_state(Picked::default);
        let mut trouble = use_state(|| None::<String>);
        let code = use_state(String::new);
        let mut result = use_state(|| None::<(bool, String)>);
        let mut checking = use_state(|| false);
        // the badge is kept with your account on the party server, so it has the last word
        use_side_effect_with_deps(&badge, move |badge: &Badge| {
            let mut now = *picked.peek();
            now.follow(&parse(&badge.nametag));
            picked.set_if_modified(now);
        });
        use_side_effect(move || {
            let _ = code.read();
            result.set_if_modified(None);
        });

        let now = *picked.read();
        let server = badge.clone();
        // the lists and pickers that save are closed by then
        let here = current_scope_id();
        // what's picked, without holding on to it: `save` writes there
        let current = move || *picked.peek();
        let save = move |v: bool, stars: bool, now: Picked| {
            picked.set_if_modified(now);
            trouble.set_if_modified(None);
            let server = server.clone();
            let Some(client) = client() else { return };
            let work = async move { client.set_badge(v, stars, &now.look().to_string()).await };
            run_to_end_for(here, work, move |said| {
                if let Err(why) = said {
                    trouble.set(Some(tf("brthrhd.extras.unsaved", &[&why.to_string()])));
                    // back to what the server has
                    let mut now = *picked.peek();
                    now.follow(&parse(&server.nametag));
                    picked.set_if_modified(now);
                }
            });
        };
        let (is_v, stars) = (badge.is_v(), badge.stars);

        let hint = if let Some(trouble) = trouble.read().clone() {
            note(trouble, colors::danger())
        } else {
            let text = match () {
                () if !connected => t("brthrhd.extras.note.offline"),
                () if !known => t("brthrhd.extras.note.unknown"),
                () if !certain => t("brthrhd.extras.note.uncertain"),
                () if badge.premium => t("brthrhd.extras.note.premium"),
                () => t("brthrhd.extras.note.saved"),
            };
            note(text.to_owned(), if ready { colors::fg_secondary() } else { colors::brand() })
        };

        let v_name = if badge.premium { t("brthrhd.extras.badge.v") } else { t("brthrhd.extras.badge.v_locked") };
        let names = [t("brthrhd.extras.badge.star"), v_name];
        let badge_choice = {
            let mut save = save.clone();
            Dropdown::new(names[usize::from(is_v)], names.map(str::to_owned).to_vec())
                .width(settings_control_width())
                .height(Size::px(34.))
                .on_select(move |at: usize| match (at == 1, ready) {
                    (_, false) => {}
                    (true, _) if !colourable => trouble.set(Some(t("brthrhd.extras.needs_premium").to_owned())),
                    (v, _) => save(v, stars, current()),
                })
        };
        let stars_switch = {
            let mut save = save.clone();
            let toggle = move |()| {
                if ready {
                    save(true, !stars, current());
                }
            };
            toggle_controlled(stars, toggle.into())
        };
        let effect_choice = {
            let mut save = save.clone();
            Dropdown::new(now.effect.name(), Effect::ALL.map(|e| e.name().to_owned()).to_vec())
                .width(settings_control_width())
                .height(Size::px(34.))
                .on_select(move |at: usize| {
                    let effect = Effect::ALL[at];
                    if colourable {
                        save(is_v, stars, Picked { effect, ..current() });
                    } else if effect != Effect::White && ready {
                        trouble.set(Some(t("brthrhd.extras.needs_premium").to_owned()));
                    }
                })
        };
        let pickers = (0..now.count()).map(|i| {
            let mut save = save.clone();
            let [r, g, b] = now.colours[i];
            ColorPicker::new(Color::from_rgb(r, g, b), move |c: Color| {
                let mut now = *picked.peek();
                now.colours[i] = [c.r(), c.g(), c.b()];
                picked.set_if_modified(now); // for the picture above; saved when the picker closes
            })
            .on_close(move |c: Color| {
                let mut now = *picked.peek();
                now.colours[i] = [c.r(), c.g(), c.b()];
                save(is_v, stars, now);
            })
            .into_element()
        });
        let third = (now.effect == Effect::Gradient).then(|| {
            let mut save = save.clone();
            let tip = if now.third { t("brthrhd.extras.third.remove") } else { t("brthrhd.extras.third.add") };
            let sign = if now.third { IconType::Minus } else { IconType::Plus };
            Button::new()
                .secondary()
                .icon()
                .enabled(colourable)
                .tooltip(tip)
                .alt(tip)
                .on_press(move |_| save(is_v, stars, Picked { third: !now.third, ..current() }))
                .child(crate::components::Icon::new(sign).size(16.).color(colors::fg_primary()))
        });
        let colour_controls = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.)
            .children(pickers.collect::<Vec<Element>>())
            .maybe_child(third);
        let moving = {
            let mut save = save.clone();
            let toggle = move |()| {
                if colourable {
                    save(is_v, stars, Picked { moves: !now.moves, ..current() });
                }
            };
            toggle_controlled(now.moves, toggle.into())
        };
        let presets = PRESETS.map(|(name, look)| {
            let mut save = save.clone();
            let look = parse(look);
            Button::new()
                .secondary()
                .small()
                .tooltip(name)
                .alt(name)
                .on_press({
                    let look = look.clone();
                    move |_| {
                        let mut now = *picked.peek();
                        let moves = now.moves;
                        now.follow(&look);
                        now.moves = moves;
                        save(is_v, stars, now);
                    }
                })
                .child(swatch(&look))
                .into_element()
        });

        let send = move || {
            let typed = code.peek().trim().to_owned();
            if typed.is_empty() || !ready || *checking.peek() {
                return;
            }
            checking.set(true);
            result.set(None);
            let mut code = code;
            let work = async move {
                let client = client()?;
                Some(client.activate_premium(&typed).await)
            };
            run_to_end_for(here, work, move |said| {
                checking.set(false);
                let Some(said) = said else { return };
                match said {
                    Ok(()) => code.set(String::new()),
                    Err(why) => result.set(Some((false, why.to_string()))),
                }
            });
        };
        let mut pressed = send;
        let mut entered = send;
        let premium = if badge.premium {
            note(t("brthrhd.extras.premium.active").to_owned(), colors::success())
        } else {
            settings_row(
                IconType::Key01,
                t("brthrhd.extras.premium.title"),
                t("brthrhd.extras.premium.about"),
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(
                        TextInput::new(code)
                            .placeholder(t("brthrhd.extras.premium.code"))
                            .compact()
                            .width(settings_control_width())
                            .on_submit(move |_| entered()),
                    )
                    .child(
                        Button::new()
                            .primary()
                            .small()
                            .enabled(ready && !*checking.read() && !code.read().trim().is_empty())
                            .text(if *checking.read() {
                                t("brthrhd.extras.premium.checking")
                            } else {
                                t("brthrhd.extras.premium.activate")
                            })
                            .on_press(move |_| pressed()),
                    ),
            )
            .into_element()
        };

        let name = if view.me.name.is_empty() { t("brthrhd.lobby.you").to_owned() } else { view.me.name.clone() };
        let shown = if ready { badge.picture() } else { "" };
        let has_colours = now.count() > 0;
        let can_move = matches!(now.effect, Effect::Gradient | Effect::Rainbow);
        settings_page()
            .child(first_section_header(t("brthrhd.extras.section.name")))
            .child(settings_row(
                IconType::Eye,
                t("brthrhd.extras.show.title"),
                t("brthrhd.extras.show.description"),
                edit.switch(ours.cosmetics.show_badges, |s, on| s.cosmetics.show_badges = on),
            ))
            .child(NameTag { name, badge: shown, look: if ready { now.look() } else { Look::default() } })
            .child(hint)
            .child(settings_row(
                IconType::CheckCircle,
                t("brthrhd.extras.badge.title"),
                t("brthrhd.extras.badge.description"),
                badge_choice,
            ))
            .maybe_child(is_v.then(|| {
                settings_row(
                    IconType::DotsGrid,
                    t("brthrhd.extras.stars.title"),
                    t("brthrhd.extras.stars.description"),
                    stars_switch,
                )
            }))
            .child(settings_row(
                IconType::Colors,
                t("brthrhd.extras.effect.title"),
                if badge.premium || !ready {
                    t("brthrhd.extras.effect.description")
                } else {
                    t("brthrhd.extras.effect.locked")
                },
                effect_choice,
            ))
            .maybe_child((has_colours && colourable).then(|| {
                settings_row(
                    IconType::PaintPour,
                    t("brthrhd.extras.colours.title"),
                    t("brthrhd.extras.colours.description"),
                    colour_controls,
                )
            }))
            .maybe_child((can_move && colourable).then(|| {
                settings_row(
                    IconType::RefreshCw01,
                    t("brthrhd.extras.moving.title"),
                    t("brthrhd.extras.moving.description"),
                    moving,
                )
            }))
            .maybe_child(colourable.then(|| {
                settings_row(
                    IconType::Brush01,
                    t("brthrhd.extras.presets.title"),
                    t("brthrhd.extras.presets.description"),
                    rect()
                        .horizontal()
                        .width(Size::px(330.))
                        .main_align(Alignment::End)
                        .content(Content::wrap_spacing(6.))
                        .spacing(6.)
                        .children(presets),
                )
            }))
            .child(section_header(t("brthrhd.extras.section.premium")))
            .child(premium)
            .maybe_child(result.read().clone().map(|(good, text)| {
                note(text, if good { colors::success() } else { colors::danger() })
            }))
            .into_element()
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.extras.badge",
        icon: IconType::CheckCircle,
        title: "brthrhd.extras.badge.title",
        description: "brthrhd.extras.badge.description",
        keywords: &["star", "v", "badge", "icon", "name tag"],
        route: Route::SettingsExtras {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.extras.colours",
        icon: IconType::Colors,
        title: "brthrhd.extras.effect.title",
        description: "brthrhd.extras.effect.description",
        keywords: &["colour", "color", "gradient", "rainbow", "name tag"],
        route: Route::SettingsExtras {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.extras.premium",
        icon: IconType::Key01,
        title: "brthrhd.extras.premium.title",
        description: "brthrhd.extras.premium.about",
        keywords: &["premium", "activate", "code", "unlock"],
        route: Route::SettingsExtras {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_there_and_back() {
        for text in ["", "ff8800", "ff0000-0000ff", "ff0000-00ff00-0000ff~", "rainbow", "rainbow~"] {
            let mut picked = Picked::default();
            picked.follow(&parse(text));
            assert_eq!(picked.look().to_string(), text);
        }
    }

    #[test]
    fn colours_are_remembered() {
        let mut picked = Picked::default();
        picked.follow(&parse("ff0000-00ff00-0000ff~"));
        picked.follow(&parse(""));
        assert_eq!(picked.look(), Look::default());
        picked.effect = Effect::Gradient;
        assert_eq!(picked.look().to_string(), "ff0000-00ff00-0000ff~");
    }

    #[test]
    fn presets_are_gradients() {
        for (name, look) in PRESETS {
            assert_eq!(Effect::of(&parse(look)), Effect::Gradient, "{name}");
        }
        for picture in ["star", "v", "v_stars"] {
            for side in [40., 50., 81., 400.] {
                assert!(badge_picture(picture, side).is_some());
            }
        }
        assert!(badge_picture("", 40.).is_none());
    }
}
