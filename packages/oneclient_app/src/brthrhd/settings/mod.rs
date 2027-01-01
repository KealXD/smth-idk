//! Our own pages in the settings

mod about;
mod alternate;
mod extras;
mod game;
mod lobby;
mod party;

pub use about::SettingsAbout;
pub use alternate::SettingsAlternateVersion;
pub use extras::SettingsExtras;
pub use game::SettingsGame;
pub use lobby::SettingsLobby;
pub use party::SettingsParty;

use brthrhd::settings::{Look, Settings};
use freya::prelude::*;

use crate::components::{Dropdown, ToggleControlled, toggle_controlled};
use crate::hooks::{Actions, use_dispatch, use_settings_snapshot};
use crate::view::app::settings::settings_control_width;

/// Our settings as they are now, and the way to change them
pub(super) fn use_ours() -> (Settings, Edit) {
    (use_settings_snapshot().settings.brthrhd, Edit(use_dispatch()))
}

#[derive(Clone)]
pub(super) struct Edit(Actions);

impl Edit {
    pub(super) fn change(&self, change: impl FnOnce(&mut Settings)) {
        self.0.edit_settings(|s| change(&mut s.brthrhd));
    }

    pub(super) fn switch(&self, on: bool, set: impl Fn(&mut Settings, bool) + 'static) -> ToggleControlled {
        let edit = self.clone();
        toggle_controlled(on, (move |()| edit.change(|s| set(s, !on))).into())
    }

    pub(super) fn choice<T: Copy + PartialEq + 'static>(
        &self,
        now: T,
        all: &'static [T],
        name: impl Fn(T) -> &'static str,
        set: impl Fn(&mut Settings, T) + 'static,
    ) -> Element {
        let edit = self.clone();
        Dropdown::new(name(now), all.iter().map(|v| name(*v).to_owned()).collect())
            .width(settings_control_width())
            .height(Size::px(34.))
            .on_select(move |at: usize| {
                if let Some(picked) = all.get(at) {
                    edit.change(|s| set(s, *picked));
                }
            })
            .into_element()
    }

    /// The launcher's finish, which is in its theme
    pub(super) fn look(&self, now: Look, name: impl Fn(Look) -> &'static str) -> Element {
        let actions = self.0.clone();
        Dropdown::new(name(now), Look::ALL.iter().map(|v| name(*v).to_owned()).collect())
            .width(settings_control_width())
            .height(Size::px(34.))
            .on_select(move |at: usize| {
                if let Some(picked) = Look::ALL.get(at) {
                    actions.edit_settings(|s| super::look::switch(s, *picked));
                }
            })
            .into_element()
    }

    /// Out of a few numbers, like a percentage
    pub(super) fn step(
        &self,
        now: u32,
        steps: &'static [u32],
        unit: &'static str,
        set: impl Fn(&mut Settings, u32) + 'static,
    ) -> Element {
        let edit = self.clone();
        Dropdown::new(format!("{now}{unit}"), steps.iter().map(|v| format!("{v}{unit}")).collect())
            .width(settings_control_width())
            .height(Size::px(34.))
            .on_select(move |at: usize| {
                if let Some(picked) = steps.get(at) {
                    edit.change(|s| set(s, *picked));
                }
            })
            .into_element()
    }
}

/// A text that is saved as it's typed. `set` gets it without spaces around it.
pub(super) fn use_text_setting(
    edit: &Edit,
    now: impl FnOnce() -> String + 'static,
    set: impl Fn(&mut Settings, &str) + 'static,
) -> State<String> {
    let text = use_state(now);
    let edit = edit.clone();
    let mut first = use_state(|| true);
    use_side_effect(move || {
        let typed = text.read().trim().to_owned();
        if *first.peek() {
            first.set(false);
            return;
        }
        edit.change(|s| set(s, &typed));
    });
    text
}
