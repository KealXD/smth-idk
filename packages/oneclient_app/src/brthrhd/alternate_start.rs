//! Opening the BRTHRHD Client in place of this launcher when it starts, with a moment to say no. Without that
//! moment nobody could ever get back here to turn it off.

use std::sync::OnceLock;
use std::time::Duration;

use brthrhd::alternate;
use freya::prelude::*;
use tokio::sync::watch;

use crate::AppAssets;
use crate::components::Button;
use crate::i18n::{t, tf};
use crate::theme::{colors, text_size};

const SECONDS: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// This launcher as usual
    Here,
    Counting(u8),
    Opening,
}

fn step() -> &'static watch::Sender<Step> {
    static STEP: OnceLock<watch::Sender<Step>> = OnceLock::new();
    STEP.get_or_init(|| watch::channel(Step::Here).0)
}

/// To call before the first window is drawn
pub fn announce() {
    step().send_replace(Step::Counting(SECONDS));
}

/// Whether the other launcher was opened, so this one doesn't have to start anymore
pub async fn hand_over(path: Option<std::path::PathBuf>) -> bool {
    let found = tokio::task::spawn_blocking(move || alternate::find(path.as_deref())).await.unwrap_or_default();
    let Some(found) = found else {
        tracing::warn!("the BRTHRHD Client is to be opened, but it isn't here anymore");
        step().send_replace(Step::Here);
        return false;
    };
    for left in (1..=SECONDS).rev() {
        step().send_replace(Step::Counting(left));
        let mut said = step().subscribe();
        let stay = said.wait_for(|now| *now == Step::Here);
        if tokio::time::timeout(Duration::from_secs(1), stay).await.is_ok() {
            return false;
        }
    }
    step().send_replace(Step::Opening);
    match found.open() {
        Ok(()) => true,
        Err(err) => {
            tracing::error!("couldn't open {}: {err}", found.place);
            step().send_replace(Step::Here);
            false
        }
    }
}

/// Covers the whole window while it counts
#[derive(PartialEq)]
pub struct AlternateStart;

impl Component for AlternateStart {
    fn render(&self) -> impl IntoElement {
        let mut now = use_state(|| *step().borrow());
        use_hook(move || {
            spawn(async move {
                let mut said = step().subscribe();
                loop {
                    now.set_if_modified(*said.borrow_and_update());
                    if said.changed().await.is_err() {
                        return;
                    }
                }
            });
        });
        let text = match *now.read() {
            Step::Here => return rect().into_element(),
            Step::Counting(left) => tf("brthrhd.alternate.start.counting", &[&left]),
            Step::Opening => t("brthrhd.alternate.start.opening").to_owned(),
        };
        rect()
            .position(Position::new_global().top(0.).left(0.))
            .layer(Layer::OverlayLevel(200))
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .center()
            .spacing(18.)
            .background(colors::page())
            .on_press(|event: Event<PressEventData>| event.stop_propagation())
            .child(
                SvgViewer::new(("logo.svg", AppAssets::get_bytes("logo.svg").unwrap_or_default()))
                    .show_loader(false)
                    .width(Size::px(288.))
                    .height(Size::px(60.))
                    .color(colors::fg_primary()),
            )
            .child(label().text(text).font_size(text_size(16.)).color(colors::fg_primary()))
            .child(
                Button::new()
                    .secondary()
                    .large()
                    .on_press(|_| {
                        step().send_replace(Step::Here);
                    })
                    .text(t("brthrhd.alternate.start.stay")),
            )
            .into_element()
    }
}
