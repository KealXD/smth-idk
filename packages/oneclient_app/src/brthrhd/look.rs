//! The launcher's finish: Tungsten and Platinum are themes that bring their own emblem, name and lobby along.

use brthrhd::settings::{BeforeLook, Look};
use bytes::Bytes;
use freya::prelude::*;
use oneclient_core::settings::{DEFAULT_THEME, LauncherSettings};

use crate::theme::{Theme, colors, resolve_theme};
use crate::view::app::settings::appearance_picker::{compose_theme, split_theme};

const TUNGSTEN: &str = "tungsten-dark";
const PLATINUM: &str = "platinum-dark";

/// A copy someone made their own is a theme like any other
#[must_use]
pub fn of(theme: &Theme) -> Look {
    match theme.id.as_str() {
        _ if !theme.is_builtin() => Look::Standard,
        TUNGSTEN | "tungsten-light" => Look::Tungsten,
        PLATINUM | "platinum-light" => Look::Platinum,
        _ => Look::Standard,
    }
}

#[must_use]
pub fn active() -> Look {
    of(&colors::active_theme())
}

/// Changes the theme for the look, staying with dark, light or the system's. What was there before comes back with
/// the standard look.
pub fn switch(settings: &mut LauncherSettings, to: Look) {
    let (family, mode) = split_theme(&settings.theme);
    let from = of(&resolve_theme(&family));
    if from == to {
        return;
    }
    let before = &mut settings.brthrhd.before_look;
    let (family, accent) = match to {
        Look::Standard => {
            let before = before.take().unwrap_or_default();
            (before.theme, before.accent)
        }
        look => {
            if from == Look::Standard {
                *before = Some(BeforeLook { theme: family, accent: settings.accent_color.take() });
            }
            (if look == Look::Tungsten { TUNGSTEN } else { PLATINUM }.to_owned(), None)
        }
    };
    settings.accent_color = accent;
    settings.theme = Some(family)
        .filter(|family| crate::theme::is_known(family))
        .and_then(|family| compose_theme(&family, mode))
        .or_else(|| compose_theme(DEFAULT_THEME, mode))
        .unwrap_or_else(|| DEFAULT_THEME.to_owned());
}

/// The picture of the name
#[must_use]
pub fn logo() -> &'static str {
    match active() {
        Look::Standard => "logo.svg",
        Look::Tungsten => "logo-tungsten.svg",
        Look::Platinum => "logo-platinum.svg",
    }
}

fn emblem_art(look: Look) -> Option<(&'static str, &'static [u8])> {
    let name = match look {
        Look::Standard => return None,
        Look::Tungsten => "art/emblem-tungsten.png",
        Look::Platinum => "art/emblem-platinum.png",
    };
    Some((name, brthrhd::bundled::get(name)?))
}

/// What stands by the name instead of the one-colour star
#[must_use]
pub fn emblem(size: f32) -> Option<Element> {
    let (name, png) = emblem_art(active())?;
    Some(
        ImageViewer::new((name, Bytes::from_static(png)))
            .width(Size::px(size))
            .height(Size::px(size))
            .corner_radius(CornerRadius::new_all(size * 0.22))
            .into_element(),
    )
}

/// Keeps the window's icon to the look. Where the system takes it from the installed program (Wayland), it stays.
pub fn use_window_icon() {
    let look = active();
    let shown = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(Look::Standard)));
    use_side_effect_with_deps(&look, move |look| {
        if shown.replace(*look) == *look {
            return;
        }
        let icon = LaunchConfig::window_icon(
            emblem_art(*look).map_or(include_bytes!("../../icons/128x128.png").as_slice(), |(_, png)| png),
        );
        Platform::get().with_window(Platform::window_id(), move |win| win.set_window_icon(Some(icon)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(theme: &str) -> LauncherSettings {
        LauncherSettings { theme: theme.into(), accent_color: Some("#ff0000".into()), ..LauncherSettings::default() }
    }

    fn now(s: &LauncherSettings) -> (&str, Option<&str>) {
        (&s.theme, s.accent_color.as_deref())
    }

    #[test]
    fn a_look_takes_the_mode_along_and_gives_back_what_was_there() {
        for (theme, tungsten, platinum) in [
            ("ocean-dark", "tungsten-dark", "platinum-dark"),
            ("light", "tungsten-light", "platinum-light"),
            ("system:minecraft-dark", "system:tungsten-dark", "system:platinum-dark"),
        ] {
            let mut s = with(theme);
            switch(&mut s, Look::Tungsten);
            assert_eq!(now(&s), (tungsten, None));
            switch(&mut s, Look::Platinum);
            assert_eq!(now(&s), (platinum, None));
            switch(&mut s, Look::Standard);
            assert_eq!((now(&s), &s.brthrhd.before_look), ((theme, Some("#ff0000")), &None));
        }
    }

    #[test]
    fn picked_as_a_theme_it_goes_back_to_the_usual_one() {
        let mut s = with("platinum-light");
        switch(&mut s, Look::Platinum);
        assert_eq!(now(&s), ("platinum-light", Some("#ff0000")), "nothing to do");
        switch(&mut s, Look::Standard);
        assert_eq!(now(&s), ("midnight-light", None));
    }

    #[test]
    fn a_theme_that_is_gone_is_not_gone_back_to() {
        let mut s = with("tungsten-dark");
        s.brthrhd.before_look = Some(BeforeLook { theme: "deleted-dark".into(), accent: None });
        switch(&mut s, Look::Standard);
        assert_eq!(s.theme, "midnight-dark");
    }

    #[test]
    fn every_look_has_its_art() {
        for look in Look::ALL {
            assert_eq!(emblem_art(*look).is_some(), *look != Look::Standard);
        }
    }
}
