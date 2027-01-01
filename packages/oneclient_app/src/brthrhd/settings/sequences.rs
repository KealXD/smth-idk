//! Choosing a launch sequence by its picture
use std::rc::Rc;

use brthrhd::settings::{LaunchStyle, Look};
use freya::prelude::*;
use skia_safe::Image;

use super::use_ours;
use crate::brthrhd::launch_show::{self, Style};
use crate::brthrhd::paint::Painter;
use crate::components::Button;
use crate::i18n::t;
use crate::theme::{colors, rounded, text_size};
use crate::ui::border_all_color;

const WIDE: f32 = 208.;
const HIGH: f32 = 117.;

const CARDS: [(LaunchStyle, Style); 4] = [
    (LaunchStyle::Jet, Style::Jet),
    (LaunchStyle::Cannon, Style::Cannon),
    (LaunchStyle::Elevator, Style::Elevator),
    (LaunchStyle::Strike, Style::Strike),
];

fn about(style: Style) -> &'static str {
    match style {
        Style::Jet => t("brthrhd.launch.jet.about"),
        Style::Cannon => t("brthrhd.launch.cannon.about"),
        Style::Elevator => t("brthrhd.launch.elevator.about"),
        Style::Strike => t("brthrhd.launch.strike.about"),
    }
}

/// The four of them below each other. A click picks one.
#[derive(PartialEq)]
pub(super) struct Sequences;

impl Component for Sequences {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let mut pictures = use_state(|| None::<Rc<Vec<Option<Image>>>>);
        use_side_effect_with_deps(&ours.look, move |look: &Look| {
            let look = *look;
            spawn(async move {
                let draw = move || {
                    let size = ((WIDE * 2.) as i32, (HIGH * 2.) as i32);
                    CARDS.map(|(_, style)| launch_show::still(style, look, size)).to_vec()
                };
                pictures.set(Some(Rc::new(crate::launcher::off_ui_blocking(draw).await)));
            });
        });

        let mut list = rect().vertical().width(Size::fill()).spacing(8.);
        for (at, (choice, style)) in CARDS.into_iter().enumerate() {
            let edit = edit.clone();
            let picture = pictures.read().as_ref().and_then(|all| all[at].clone());
            list = list.child(Card {
                choice,
                style,
                picked: ours.launch_style == choice,
                picture: Picture(picture),
                on_pick: (move |()| edit.change(|s| s.launch_style = choice)).into(),
            });
        }
        list
    }
}

#[derive(Clone)]
struct Picture(Option<Image>);

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_ref().map(Image::unique_id) == other.0.as_ref().map(Image::unique_id)
    }
}

#[derive(PartialEq)]
struct Card {
    choice: LaunchStyle,
    style: Style,
    picked: bool,
    picture: Picture,
    on_pick: EventHandler<()>,
}

impl Component for Card {
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&(self.style as usize))
    }

    fn render(&self) -> impl IntoElement {
        let mut hovered = use_state(|| false);
        let (choice, picked) = (self.choice, self.picked);
        let name = super::lobby::launch_name(choice);
        let picture = self.picture.0.clone();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let (RenderTarget::Background { canvas, .. }, Some(picture)) = (&mut ctx.target, &picture) {
                Painter::new(canvas).image(picture, 0., 0., ctx.size.width, ctx.size.height);
            }
        });
        let edge = match (picked, *hovered.read()) {
            (true, _) => colors::brand(),
            (false, true) => colors::fg_secondary().with_a(120),
            (false, false) => colors::component_border(),
        };
        let pick = self.on_pick.clone();
        rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(14.)
            .padding(Gaps::new_all(10.))
            .corner_radius(rounded(12.))
            .background(colors::component_bg())
            .border(border_all_color(if picked { 2. } else { 1. }, edge))
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::RadioButton)
            .a11y_focusable(true)
            .a11y_alt(name)
            .on_pointer_enter(move |_| hovered.set_if_modified(true))
            .on_pointer_leave(move |_| hovered.set_if_modified(false))
            .on_press(move |_| pick.call(()))
            .child(
                rect()
                    .width(Size::px(WIDE))
                    .height(Size::px(HIGH))
                    .corner_radius(rounded(8.))
                    .overflow(Overflow::Clip)
                    .background(Color::BLACK)
                    .child(rect().width(Size::fill()).height(Size::fill()).background(render)),
            )
            .child(
                rect()
                    .vertical()
                    .width(Size::flex(1.))
                    .spacing(6.)
                    .child(
                        label()
                            .text(name)
                            .font_size(text_size(14.))
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(colors::fg_primary()),
                    )
                    .child(
                        label()
                            .text(about(self.style))
                            .max_lines(5)
                            .font_size(text_size(12.))
                            .color(colors::fg_secondary()),
                    )
                    .child(
                        Button::new()
                            .secondary()
                            .small()
                            .on_press(move |e: Event<PressEventData>| {
                                e.stop_propagation();
                                launch_show::preview(choice);
                            })
                            .text(t("brthrhd.settings.lobby.launch.preview")),
                    ),
            )
    }
}
