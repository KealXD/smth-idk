//! Signing in with an Ely.by account: the launcher shows a code, and the player confirms it on their site.

use freya::prelude::*;
use freya::text_edit::Clipboard;
use oneclient_auth::{AuthError, DeviceCodeLogin};

use crate::components::{Button, Icon, IconType, OverlayPopup, Spinner};
use crate::hooks::{account_added, run_to_end_for};
use crate::i18n::t;
use crate::platform;
use crate::theme::{colors, rounded, text_size};
use crate::ui::border_all_color;

#[derive(Clone, Copy, PartialEq)]
pub struct ElybyLogin {
    login: State<Option<DeviceCodeLogin>>,
    busy: State<bool>,
    error: State<Option<String>>,
    /// What it's shown on, which can outlive the button that was pressed
    owner: ScopeId,
}

impl ElybyLogin {
    #[must_use]
    pub fn pending(&self) -> bool {
        *self.busy.read()
    }

    #[must_use]
    pub fn error(&self) -> Option<String> {
        self.error.read().clone()
    }

    pub fn start(&self) {
        let Self { mut login, mut busy, mut error, owner } = *self;
        if *busy.peek() {
            return;
        }
        let Ok(state) = crate::launcher::state() else { return };
        busy.set(true);
        error.set(None);
        let sign_in = async move {
            let started = match state.auth.begin_elyby_login().await {
                Ok(started) => started,
                Err(err) => {
                    error.set(Some(err.to_string()));
                    busy.set(false);
                    return;
                }
            };
            platform::open_url(&page_of(&started));
            login.set(Some(started.clone()));
            // someone who leaves this page to look something up can still finish in the browser
            let work = async move {
                let result = state.auth.finish_elyby_login(started).await;
                if let Ok(account) = &result {
                    account_added(account).await;
                }
                result
            };
            run_to_end_for(owner, work, move |result| {
                login.set(None);
                busy.set(false);
                error.set(match result {
                    Ok(_) | Err(AuthError::LoginCancelled) => None,
                    Err(err) => Some(err.to_string()),
                });
            });
        };
        spawn_in_scope(sign_in, owner);
    }

    fn cancel(&self) {
        let mut login = self.login;
        if let (Some(started), Ok(state)) = (login.peek().clone(), crate::launcher::state()) {
            state.auth.cancel_elyby_login(&started.device_code);
        }
        login.set(None);
    }

    #[must_use]
    pub fn popup(&self) -> Option<Element> {
        let started = self.login.read().clone()?;
        Some(dialog(&started, *self))
    }
}

pub fn use_elyby_login() -> ElybyLogin {
    ElybyLogin { login: use_state(|| None), busy: use_state(|| false), error: use_state(|| None), owner: current_scope_id() }
}

/// Their page takes the code from the address, so there's nothing to type. Mostly it's in there already.
fn page_of(login: &DeviceCodeLogin) -> String {
    let page = &login.verification_uri;
    if page.contains("user_code=") {
        return page.clone();
    }
    let separator = if page.contains('?') { '&' } else { '?' };
    format!("{page}{separator}user_code={}", login.user_code)
}

fn dialog(login: &DeviceCodeLogin, handle: ElybyLogin) -> Element {
    let page = page_of(login);
    let code = login.user_code.clone();
    let copied = code.clone();
    OverlayPopup::new()
        .on_close(move |()| handle.cancel())
        .child(
            rect().width(Size::window_percent(100.)).height(Size::window_percent(100.)).center().child(
                rect()
                    .vertical()
                    .width(Size::px(420.))
                    .max_width(Size::window_percent(90.))
                    .cross_align(Alignment::Center)
                    .spacing(18.)
                    .padding(Gaps::new_all(28.))
                    .corner_radius(rounded(16.))
                    .background(colors::page_elevated())
                    .border(border_all_color(1., colors::component_border()))
                    .child(
                        label()
                            .text(t("brthrhd.elyby.title"))
                            .font_size(text_size(18.))
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(colors::fg_primary()),
                    )
                    .child(
                        label()
                            .text(t("brthrhd.elyby.body"))
                            .width(Size::fill())
                            .text_align(TextAlign::Center)
                            .font_size(text_size(13.))
                            .color(colors::fg_secondary()),
                    )
                    .child(
                        rect()
                            .width(Size::fill())
                            .center()
                            .padding(Gaps::new_symmetric(20., 16.))
                            .corner_radius(rounded(14.))
                            .background(colors::component_bg())
                            .border(border_all_color(1., colors::brand()))
                            .child(
                                label()
                                    .text(code)
                                    .font_size(text_size(40.))
                                    .font_weight(FontWeight::BOLD)
                                    .max_lines(1)
                                    .color(colors::fg_primary()),
                            ),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .spacing(8.)
                            .child(
                                Button::new()
                                    .secondary()
                                    .on_press(move |_| {
                                        if let Err(err) = Clipboard::set(copied.clone()) {
                                            tracing::warn!("clipboard copy failed: {err:?}");
                                        }
                                    })
                                    .child(Icon::new(IconType::Copy01).size(16.))
                                    .text(t("brthrhd.elyby.copy_code")),
                            )
                            .child(
                                Button::new()
                                    .primary()
                                    .on_press(move |_| platform::open_url(&page))
                                    .child(Icon::new(IconType::LinkExternal01).size(16.))
                                    .text(t("brthrhd.elyby.open_page")),
                            ),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .spacing(8.)
                            .child(Spinner::new(14.))
                            .child(
                                label()
                                    .text(t("brthrhd.elyby.waiting"))
                                    .font_size(text_size(12.))
                                    .color(colors::fg_secondary()),
                            ),
                    )
                    .child(
                        Button::new().ghost().on_press(move |_| handle.cancel()).text(t("oneclient.common.cancel")),
                    ),
            ),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_gets_the_code_once() {
        for (given, opened) in [
            ("https://e/code", "https://e/code?user_code=ABCD"),
            ("https://e/code?lang=en", "https://e/code?lang=en&user_code=ABCD"),
            ("https://e/code?user_code=ABCD", "https://e/code?user_code=ABCD"),
        ] {
            let login = DeviceCodeLogin {
                user_code: "ABCD".into(),
                device_code: String::new(),
                verification_uri: given.into(),
                expires_in: 600,
                interval: 5,
                message: String::new(),
            };
            assert_eq!(page_of(&login), opened);
        }
    }
}
