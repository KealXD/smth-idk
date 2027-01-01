//! The launch sequences: they cover the launcher while a game starts, and follow what it does.
mod draw;
mod show;
mod strike;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use brthrhd::settings::LaunchStyle;
use freya::prelude::*;
use oneclient_events::GameEvent;

use crate::brthrhd::paint::Dice;
use crate::hooks::{
    settled_or_loading, use_clusters, use_overlay_claim_when, use_overlay_claims, use_settings_snapshot,
};
use show::{Flight, Livery, Show};
pub use draw::still;
pub use show::Style;
use strike::Ground;

const FRAME: Duration = Duration::from_millis(16);

/// What was asked for
#[derive(Clone, Copy, PartialEq)]
enum What {
    Launch(i64),
    Preview(LaunchStyle),
}

#[derive(Clone, Copy, PartialEq)]
struct Wish {
    what: What,
    /// Every one is another, so the same game can be started again while the last sequence fades.
    number: u32,
    /// 0..1, decides on a random style
    dice: f32,
}

thread_local! {
    /// Everything about the window happens on one thread, so a launch can say so from anywhere on it.
    static WISH: RefCell<Option<State<Option<Wish>>>> = const { RefCell::new(None) };
    /// Which game is followed, and what it did since the last frame
    static HEARD: RefCell<(Option<i64>, Vec<GameEvent>)> = const { RefCell::new((None, Vec::new())) };
}

fn wish(what: What) {
    if let Some(mut wish) = WISH.with_borrow(|wish| *wish) {
        let number = uuid::Uuid::new_v4().as_u128() as u32;
        wish.set(Some(Wish { what, number, dice: Dice::new(number).roll() }));
    }
}

/// A game was asked to start from this window
pub fn begins(cluster_id: i64) {
    HEARD.set((Some(cluster_id), Vec::new()));
    wish(What::Launch(cluster_id));
}

pub fn preview(style: LaunchStyle) {
    wish(What::Preview(style));
}

/// Something about a game. The one that's shown takes note.
pub fn heard(event: &GameEvent) {
    let of = match event {
        GameEvent::Stage { cluster_id, .. } | GameEvent::Log { cluster_id, .. } | GameEvent::Failed { cluster_id, .. } => {
            *cluster_id
        }
        GameEvent::Crashed(crash) => crash.cluster_id,
    };
    HEARD.with_borrow_mut(|(followed, events)| {
        if *followed == Some(of) {
            events.push(event.clone());
        }
    });
}

/// Covers the window while a sequence plays
#[derive(PartialEq)]
pub struct LaunchShow;

impl Component for LaunchShow {
    fn render(&self) -> impl IntoElement {
        let mut wish = use_state(|| None::<Wish>);
        use_hook(move || WISH.set(Some(wish)));
        use_drop(|| WISH.set(None));
        let settings = use_settings_snapshot().settings.brthrhd;
        let clusters = settled_or_loading(&use_clusters()).unwrap_or_default();

        let wished = *wish.read();
        let show = wished.and_then(|Wish { what, dice, .. }| match what {
            What::Preview(style) => Style::picked(style, dice).map(|style| (None, style)),
            What::Launch(id) => {
                let cluster = clusters.iter().find(|cluster| cluster.id == id);
                let flight = cluster.map(|cluster| {
                    let loader = cluster.mc_loader.is_modded().then(|| cluster.mc_loader.to_string().to_uppercase());
                    let loader = loader.unwrap_or_default();
                    Flight {
                        name: cluster.display_name().to_uppercase(),
                        version: format!("{} {loader}", cluster.mc_version).trim_end().to_uppercase(),
                        loader,
                    }
                });
                Style::picked(settings.launch_style, dice).map(|style| (Some(flight.unwrap_or_default()), style))
            }
        });
        let look = settings.look;
        rect().maybe_child(show.map(|(flight, style)| Playing {
            number: wished.map_or(0, |wish| wish.number),
            make: Rc::new(move || match &flight {
                Some(flight) => Show::new(style, Livery::of(look), flight.clone()),
                None => Show::demo(style, Livery::of(look)),
            }),
            over: (move |()| {
                HEARD.set((None, Vec::new()));
                wish.set(None);
            })
            .into(),
        }))
    }
}

struct Playing {
    number: u32,
    make: Rc<dyn Fn() -> Show>,
    over: EventHandler<()>,
}

impl PartialEq for Playing {
    /// One that plays isn't disturbed by news about the settings.
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

impl Component for Playing {
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.number)
    }

    fn render(&self) -> impl IntoElement {
        let mut frame = use_state(|| 0u32);
        let show = use_hook(|| Rc::new(RefCell::new((self.make)())));
        let ground = use_hook(|| Rc::new(RefCell::new(Ground::default())));
        let over = self.over.clone();
        let followed = show.clone();
        let claims = use_overlay_claims();
        let ended = use_hook(|| Rc::new(Cell::new(false)));
        let ends = ended.clone();
        use_hook(move || {
            spawn(async move {
                let mut last = Instant::now();
                while !ends.get() {
                    tokio::time::sleep(FRAME).await;
                    let ms = last.elapsed().as_secs_f32() * 1000.;
                    last = Instant::now();
                    let events = HEARD.with_borrow_mut(|(_, events)| std::mem::take(events));
                    let on = {
                        let mut show = followed.borrow_mut();
                        if !show.is_demo() {
                            events.iter().for_each(|event| show.heard(event));
                        }
                        show.advance(ms)
                    };
                    if !on {
                        ends.set(true);
                        over.call(());
                        return;
                    }
                    let next = frame.peek().wrapping_add(1);
                    frame.set(next);
                }
            });
        });
        // a question about the launch is more important than the show
        let away = claims.any_dialog();
        use_overlay_claim_when(!away);

        let a11y = use_a11y();
        use_side_effect_with_deps(&away, move |away| {
            if !away {
                a11y.request_focus();
            }
        });
        let now = *frame.read();
        if away {
            return rect().into_element();
        }

        let painted = show.clone();
        let render = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let _ = now;
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            draw::paint(canvas, (ctx.size.width, ctx.size.height), &painted.borrow(), &mut ground.borrow_mut());
        });
        let skip = move || show.borrow_mut().skip();
        let (by_mouse, by_key) = (skip.clone(), skip);
        rect()
            .position(Position::new_global().top(0.).left(0.))
            .layer(Layer::Overlay)
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.))
            .background(render)
            .a11y_id(a11y)
            .a11y_focusable(true)
            .a11y_alt(crate::i18n::t("brthrhd.launch.skip"))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                by_mouse();
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                e.stop_propagation();
                by_key();
            })
            .into_element()
    }
}
