use freya::prelude::*;

use crate::components::{Button, Icon, IconType, OVERLAY_BASE_LEVEL, OverlayPopup};
use crate::i18n::t;
use crate::theme::{colors, text_size};
use crate::ui::border_all_color;

/// The frame around our dialogs: a title, a line under it, a way out and room for the rest
pub fn dialog(
    width: f32,
    title: impl Into<String>,
    subtitle: Option<String>,
    on_close: impl Into<EventHandler<()>>,
    content: impl IntoIterator<Item = Element>,
) -> OverlayPopup {
    let on_close: EventHandler<()> = on_close.into();
    let (outside, cross) = (on_close.clone(), on_close.clone());
    let line = |text: String, size: f32| label().text(text).font_size(text_size(size));
    let head = rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .spacing(12.)
        .child(
            rect()
                .vertical()
                .width(Size::flex(1.))
                .spacing(2.)
                .child(line(title.into(), 17.).font_weight(FontWeight::SEMI_BOLD).color(colors::fg_primary()))
                .maybe_child(subtitle.map(|text| line(text, 12.5).color(colors::fg_secondary()))),
        )
        .child(
            Button::new()
                .ghost()
                .icon()
                .alt(t("oneclient.common.close"))
                .on_press(move |_| cross.call(()))
                .child(Icon::new(IconType::XClose).size(16.).color(colors::fg_secondary())),
        );
    OverlayPopup::new().overlay_level(OVERLAY_BASE_LEVEL + 2).on_close(move |()| on_close.call(())).child(
        rect()
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .center()
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                outside.call(());
            })
            .child(
                crate::theme::glass::popup_panel(rect(), 16., colors::page())
                    .vertical()
                    .width(Size::px(width))
                    .max_width(Size::window_percent(95.))
                    .max_height(Size::window_percent(94.))
                    .padding(Gaps::new_all(20.))
                    .spacing(14.)
                    .border(border_all_color(1., colors::component_border()))
                    .a11y_focusable(false)
                    .on_press(|e: Event<PressEventData>| e.stop_propagation())
                    .child(head)
                    .children(content),
            ),
    )
}
