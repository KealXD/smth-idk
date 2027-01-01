use brthrhd::settings::{FollowLeader, PARTY_SERVER, WorldAccess};
use freya::prelude::*;

use super::{use_ours, use_text_setting};
use crate::Route;
use crate::components::{Button, IconType, TextInput};
use crate::i18n::{t, tf};
use crate::layout::SearchItem;
use crate::theme::colors;
use crate::ui::note;
use crate::view::app::settings::{
    first_section_header, section_header, settings_control_width, settings_page, settings_row,
};

#[derive(PartialEq)]
pub struct SettingsParty;

#[derive(Clone, PartialEq)]
enum Test {
    None,
    Running,
    Good(String),
    Bad(String),
}

impl Component for SettingsParty {
    fn render(&self) -> impl IntoElement {
        let (ours, edit) = use_ours();
        let party = ours.party.clone();
        let mut test = use_state(|| Test::None);

        let server = use_text_setting(
            &edit,
            {
                let now = party.server.clone().unwrap_or_default();
                move || now
            },
            |s, typed| s.party.server = (!typed.is_empty()).then(|| typed.to_owned()),
        );
        let address = party.server_url().to_owned();
        let try_it = move |_| {
            if *test.peek() == Test::Running {
                return;
            }
            let Ok(state) = crate::launcher::state() else { return };
            let address = address.clone();
            test.set(Test::Running);
            spawn(async move {
                let http = state.services.requester.http().clone();
                let said = brthrhd::party::check_server(&http, &address).await;
                test.set(match said {
                    Ok(name) => Test::Good(name),
                    Err(why) => Test::Bad(why),
                });
            });
        };
        let outcome = match test.read().clone() {
            Test::None => None,
            Test::Running => Some(note(t("brthrhd.settings.party.server.testing").to_owned(), colors::fg_secondary())),
            Test::Good(name) => Some(note(tf("brthrhd.settings.party.server.good", &[&name]), colors::brand())),
            Test::Bad(why) => Some(note(tf("brthrhd.settings.party.server.bad", &[&why]), colors::danger())),
        };

        settings_page()
            .child(first_section_header(t("brthrhd.settings.party.section.together")))
            .child(settings_row(
                IconType::Play,
                t("brthrhd.settings.party.follow.title"),
                t("brthrhd.settings.party.follow.description"),
                edit.choice(
                    party.follow_leader,
                    FollowLeader::ALL,
                    |v| match v {
                        FollowLeader::Ask => t("brthrhd.settings.party.follow.ask"),
                        FollowLeader::Auto => t("brthrhd.settings.party.follow.auto"),
                        FollowLeader::Ignore => t("brthrhd.settings.party.follow.ignore"),
                    },
                    |s, v| s.party.follow_leader = v,
                ),
            ))
            .child(settings_row(
                IconType::Globe01,
                t("brthrhd.settings.party.world.title"),
                t("brthrhd.settings.party.world.description"),
                edit.choice(
                    party.world_access,
                    WorldAccess::ALL,
                    |v| match v {
                        WorldAccess::Friends => t("brthrhd.settings.party.world.friends"),
                        WorldAccess::Party => t("brthrhd.settings.party.world.party"),
                        WorldAccess::Nobody => t("brthrhd.settings.party.world.nobody"),
                    },
                    |s, v| s.party.world_access = v,
                ),
            ))
            .child(settings_row(
                IconType::Link03,
                t("brthrhd.settings.party.direct.title"),
                t("brthrhd.settings.party.direct.description"),
                edit.switch(party.direct_worlds, |s, on| s.party.direct_worlds = on),
            ))
            .child(settings_row(
                IconType::Eye,
                t("brthrhd.settings.party.share_server.title"),
                t("brthrhd.settings.party.share_server.description"),
                edit.switch(party.share_server, |s, on| s.party.share_server = on),
            ))
            .child(section_header(t("brthrhd.settings.party.section.oneclient")))
            .child(note(t("brthrhd.settings.party.oneclient.body").to_owned(), colors::fg_secondary()))
            .child(section_header(t("brthrhd.settings.party.section.notices")))
            .child(settings_row(
                IconType::Bell01,
                t("brthrhd.settings.party.toasts.title"),
                t("brthrhd.settings.party.toasts.description"),
                edit.switch(party.toasts, |s, on| s.party.toasts = on),
            ))
            .child(settings_row(
                IconType::LayoutTop,
                t("brthrhd.settings.party.desktop.title"),
                t("brthrhd.settings.party.desktop.description"),
                edit.switch(party.message_desktop, |s, on| s.party.message_desktop = on),
            ))
            .child(settings_row(
                IconType::MessageTextSquare01,
                t("brthrhd.settings.party.in_game.title"),
                t("brthrhd.settings.party.in_game.description"),
                edit.switch(party.message_in_game, |s, on| s.party.message_in_game = on),
            ))
            .child(section_header(t("brthrhd.settings.party.section.server")))
            .child(settings_row(
                IconType::RefreshCw01,
                t("brthrhd.settings.party.connect.title"),
                t("brthrhd.settings.party.connect.description"),
                edit.switch(party.auto_connect, |s, on| s.party.auto_connect = on),
            ))
            .child(settings_row(
                IconType::Database01,
                t("brthrhd.settings.party.server.title"),
                t("brthrhd.settings.party.server.description"),
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(TextInput::new(server).placeholder(PARTY_SERVER).width(settings_control_width()))
                    .child(
                        Button::new()
                            .secondary()
                            .small()
                            .on_press(try_it)
                            .text(t("brthrhd.settings.party.server.test")),
                    ),
            ))
            .maybe_child(outcome)
            .into_element()
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.party.follow",
        icon: IconType::Play,
        title: "brthrhd.settings.party.follow.title",
        description: "brthrhd.settings.party.follow.description",
        keywords: &["party", "leader", "launch", "follow"],
        route: Route::SettingsParty {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.party.world",
        icon: IconType::Globe01,
        title: "brthrhd.settings.party.world.title",
        description: "brthrhd.settings.party.world.description",
        keywords: &["lan", "world", "join", "friends", "share"],
        route: Route::SettingsParty {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.party.toasts",
        icon: IconType::Bell01,
        title: "brthrhd.settings.party.toasts.title",
        description: "brthrhd.settings.party.toasts.description",
        keywords: &["notifications", "invites", "messages", "toast"],
        route: Route::SettingsParty {},
    }
}

inventory::submit! {
    SearchItem {
        id: "brthrhd.party.server",
        icon: IconType::Database01,
        title: "brthrhd.settings.party.server.title",
        description: "brthrhd.settings.party.server.description",
        keywords: &["party", "server", "address", "url", "host"],
        route: Route::SettingsParty {},
    }
}
