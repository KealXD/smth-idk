use brthrhd::party::Person;
use freya::prelude::*;

use crate::components::Avatar;
use crate::theme::colors;

/// Someone's head, with a dot that tells whether they're there
#[derive(PartialEq)]
pub struct Face {
    pub person: Person,
    pub size: f32,
    pub dot: bool,
}

impl Component for Face {
    fn render(&self) -> impl IntoElement {
        let dot = (self.size / 3.2).round();
        let colour = match (self.person.online, self.person.is_playing()) {
            (false, _) => colors::fg_secondary(),
            (true, false) => colors::success(),
            (true, true) => colors::brand(),
        };
        rect()
            .width(Size::px(self.size))
            .height(Size::px(self.size))
            .child(
                Avatar::new(self.person.uuid.clone())
                    .skin_url(crate::brthrhd::skins::of(&self.person))
                    .size(self.size)
                    .into_element(),
            )
            .maybe_child(self.dot.then(|| {
                rect()
                    .position(Position::new_absolute().right(-2.).bottom(-2.))
                    .width(Size::px(dot + 4.))
                    .height(Size::px(dot + 4.))
                    .center()
                    .corner_radius(dot)
                    .background(colors::page())
                    .child(
                        rect().width(Size::px(dot)).height(Size::px(dot)).corner_radius(dot).background(colour),
                    )
            }))
    }
}
