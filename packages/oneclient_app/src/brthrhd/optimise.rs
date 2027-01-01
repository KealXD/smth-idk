use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use brthrhd::optimise::{Candidate, Group, Kind, memory_is_off};
use freya::prelude::*;
use oneclient_common::domain::GameLoader;
use oneclient_core::clusters::Cluster;
use oneclient_core::optimise::{Choice, Progress, Report, Status, Survey, apply, survey};

use super::dialog::{dialog, height_left};
use super::lobby::{card, heading};
use crate::components::{Button, ScrollArea, checkbox_with};
use crate::i18n::{t, tf};
use crate::theme::{colors, text_size};

fn about(mod_: &Candidate) -> &'static str {
    match mod_.slug {
        "sodium" => t("brthrhd.optimise.mod.sodium"),
        "embeddium" => t("brthrhd.optimise.mod.embeddium"),
        "entityculling" => t("brthrhd.optimise.mod.entityculling"),
        "moreculling" => t("brthrhd.optimise.mod.moreculling"),
        "immediatelyfast" => t("brthrhd.optimise.mod.immediatelyfast"),
        "asyncparticles" => t("brthrhd.optimise.mod.asyncparticles"),
        "ebe" => t("brthrhd.optimise.mod.ebe"),
        "exordium" => t("brthrhd.optimise.mod.exordium"),
        "lithium" => t("brthrhd.optimise.mod.lithium"),
        "c2me-fabric" => t("brthrhd.optimise.mod.c2me_fabric"),
        "scalablelux" => t("brthrhd.optimise.mod.scalablelux"),
        "noisium" => t("brthrhd.optimise.mod.noisium"),
        "badoptimizations" => t("brthrhd.optimise.mod.badoptimizations"),
        "clumps" => t("brthrhd.optimise.mod.clumps"),
        "ferrite-core" => t("brthrhd.optimise.mod.ferrite_core"),
        "modernfix" => t("brthrhd.optimise.mod.modernfix"),
        "krypton" => t("brthrhd.optimise.mod.krypton"),
        "dynamic-fps" => t("brthrhd.optimise.mod.dynamic_fps"),
        "fastquit" => t("brthrhd.optimise.mod.fastquit"),
        "emotecraft" => t("brthrhd.optimise.mod.emotecraft"),
        "chatting" => t("brthrhd.optimise.mod.chatting"),
        "vanillahud" => t("brthrhd.optimise.mod.vanillahud"),
        "evergreenhud" => t("brthrhd.optimise.mod.evergreenhud"),
        "polynametag" => t("brthrhd.optimise.mod.polynametag"),
        "polysprint" => t("brthrhd.optimise.mod.polysprint"),
        "crashpatch" => t("brthrhd.optimise.mod.crashpatch"),
        "polyweather" => t("brthrhd.optimise.mod.polyweather"),
        "polytime" => t("brthrhd.optimise.mod.polytime"),
        "polyblur" => t("brthrhd.optimise.mod.polyblur"),
        "overflowparticles" => t("brthrhd.optimise.mod.overflowparticles"),
        "redaction" => t("brthrhd.optimise.mod.redaction"),
        _ => "",
    }
}

fn title_of(group: Group) -> &'static str {
    match group {
        Group::Rendering => t("brthrhd.optimise.group.rendering"),
        Group::GameLogic => t("brthrhd.optimise.group.logic"),
        Group::Memory => t("brthrhd.optimise.group.memory"),
        Group::Network => t("brthrhd.optimise.group.network"),
        Group::Background => t("brthrhd.optimise.group.background"),
        Group::Emotes => t("brthrhd.optimise.group.emotes"),
        Group::Chat => t("brthrhd.optimise.group.chat"),
        Group::Gameplay => t("brthrhd.optimise.group.gameplay"),
        Group::World => t("brthrhd.optimise.group.world"),
    }
}

#[derive(Clone, PartialEq)]
enum Phase {
    Looking,
    /// It couldn't even be looked at
    Broken(String),
    Ready,
    Busy(Progress),
    Done(Report),
}

/// What's ticked
#[derive(Clone, Default, PartialEq)]
struct Ticks {
    mods: BTreeSet<&'static str>,
    loader: bool,
    memory: bool,
    collector: bool,
}

impl Ticks {
    fn first(found: &Survey) -> Self {
        let mods = found.rows.iter().filter(|row| match &row.status {
            Status::Installed | Status::Included => true,
            // only an alpha build for this version: offered, but not ticked
            Status::Available(release) => row.mod_.on && release.version_type != "alpha",
            _ => false,
        });
        Self {
            mods: mods.map(|row| row.mod_.slug).collect(),
            loader: true,
            memory: memory_is_off(found.memory.current_mb, found.memory.recommended_mb),
            collector: true,
        }
    }
}

fn words(progress: &Progress) -> String {
    match progress {
        Progress::Resolving => t("brthrhd.optimise.resolving").to_owned(),
        Progress::Downloading { name, done, of } => tf("brthrhd.optimise.downloading", &[name, &(done + 1), of]),
        Progress::Installing => t("brthrhd.optimise.installing").to_owned(),
    }
}

/// What came of it, in a few sentences
fn summary(report: &Report, loader: GameLoader, kind: Kind) -> String {
    let mut said = vec![match report.installed.len() {
        0 if !report.failed.is_empty() => String::new(),
        0 => t("brthrhd.optimise.done.none").to_owned(),
        1 => t("brthrhd.optimise.done.one").to_owned(),
        n => tf("brthrhd.optimise.done.some", &[&n]),
    }];
    if let Some(version) = &report.loader {
        said.push(tf("brthrhd.optimise.done.loader", &[&loader, version]));
    }
    if report.java && kind == Kind::Optimise {
        said.push(t("brthrhd.optimise.done.java").to_owned());
    }
    if !report.failed.is_empty() {
        said.push(tf("brthrhd.optimise.done.failed", &[&report.failed.join(", ")]));
    }
    said.extend(report.notes.iter().cloned());
    said.retain(|line| !line.is_empty());
    said.join(" ")
}

/// Offers mods that suit an instance, and puts the picked ones in
#[derive(PartialEq)]
pub struct ModSetDialog {
    pub cluster: Cluster,
    pub kind: Kind,
    pub on_close: EventHandler<()>,
}

impl Component for ModSetDialog {
    fn render(&self) -> impl IntoElement {
        let (cluster, kind) = (&self.cluster, self.kind);
        let extras = kind == Kind::Extras;
        let mut phase = use_state(|| Phase::Looking);
        let mut found = use_state(|| None::<Rc<Survey>>);
        let mut ticks = use_state(Ticks::default);
        let open = use_hook(|| Rc::new(Cell::new(true)));
        use_drop({
            let open = open.clone();
            move || open.set(false)
        });

        let cluster_id = cluster.id;
        use_hook(move || {
            spawn(async move {
                let looked = crate::launcher::off_ui(async move {
                    let state = crate::launcher::state()?;
                    survey(&state, cluster_id, kind).await
                });
                match looked.await {
                    Ok(survey) => {
                        ticks.set(Ticks::first(&survey));
                        found.set(Some(Rc::new(survey)));
                        phase.set(Phase::Ready);
                    }
                    Err(err) => phase.set(Phase::Broken(err.to_string())),
                }
            });
        });

        let name = cluster.display_name();
        let go = {
            let name = name.clone();
            move |_| {
                let Some(survey) = found.peek().clone() else { return };
                let picked = ticks.peek().clone();
                let choice = Choice {
                    mods: picked.mods.iter().copied().collect(),
                    loader: picked.loader,
                    memory: picked.memory && !extras,
                    collector: picked.collector && !extras,
                };
                phase.set(Phase::Busy(Progress::Resolving));
                let (open, name) = (open.clone(), name.clone());
                // goes on when the dialog is closed
                spawn_global(async move {
                    let loader = survey.cluster.mc_loader;
                    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
                    let work = {
                        let survey = Survey::clone(&survey);
                        crate::launcher::off_ui(async move {
                            let state = crate::launcher::state()?;
                            apply(&state, &survey, &choice, move |progress| drop(tell.send(progress))).await
                        })
                    };
                    let watch = async {
                        while let Some(progress) = told.recv().await {
                            if open.get() {
                                phase.set(Phase::Busy(progress));
                            }
                        }
                    };
                    let (result, ()) = tokio::join!(work, watch);
                    let report = result.unwrap_or_else(|err| Report { failed: vec![err.to_string()], ..Report::default() });
                    crate::hooks::invalidate_cluster_queries().await;
                    crate::hooks::invalidate_profile_queries().await;
                    if open.get() {
                        phase.set(Phase::Done(report));
                    } else if let Ok(state) = crate::launcher::state() {
                        state
                            .services
                            .events
                            .notify(tf("brthrhd.optimise.done.toast", &[&name]))
                            .body(summary(&report, loader, kind))
                            .send();
                    }
                });
            }
        };

        let now = phase.read().clone();
        let survey = found.read().clone();
        let subtitle = format!("{name} \u{2022} {} {}", cluster.mc_version, cluster.mc_loader);
        let intro = t(if extras { "brthrhd.optimise.extras.intro" } else { "brthrhd.optimise.intro" });
        let status = match (&now, &survey) {
            (Phase::Broken(why), _) => tf("brthrhd.optimise.failed", &[why]),
            (Phase::Busy(progress), _) => words(progress),
            (Phase::Done(report), _) => summary(report, cluster.mc_loader, kind),
            (Phase::Ready, Some(found)) => counts(found),
            _ => t("brthrhd.optimise.checking").to_owned(),
        };
        let done = matches!(now, Phase::Done(_));
        let ready = done
            || now == Phase::Ready
                && survey.as_ref().is_some_and(|found| {
                    let loader = found.loader.as_ref().is_some_and(|l| l.newest.is_some());
                    !extras || loader || found.rows.iter().any(|row| matches!(row.status, Status::Available(_)))
                });
        let fraction = match &now {
            Phase::Busy(Progress::Downloading { done, of, .. }) => *done as f32 / (*of).max(1) as f32,
            Phase::Busy(Progress::Installing) | Phase::Done(_) => 1.,
            _ => 0.,
        };

        let finish = self.on_close.clone();
        let footer = rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(12.)
            .child(muted(status, 12.5).width(Size::flex(1.)))
            .child(if done {
                Button::new().primary().on_press(move |_| finish.call(())).text(t("oneclient.common.done"))
            } else {
                Button::new().primary().enabled(ready).on_press(go).text(t(if extras {
                    "brthrhd.optimise.extras.go"
                } else {
                    "brthrhd.optimise.go"
                }))
            });
        let list = ScrollArea::new().width(Size::fill()).height(Size::px(height_left(430., 216.))).child(
            rect()
                .vertical()
                .width(Size::fill())
                .spacing(10.)
                .padding(Gaps::new(0., 10., 0., 0.))
                .children(survey.iter().flat_map(|found| sections(found, &now, ticks))),
        );
        dialog(
            760.,
            tf(if extras { "brthrhd.optimise.extras.title" } else { "brthrhd.optimise.title" }, &[&name]),
            Some(subtitle),
            self.on_close.clone(),
            [
                muted(intro.to_owned(), 12.5).into_element(),
                list.into_element(),
                bar(fraction).into_element(),
                footer.into_element(),
            ],
        )
    }
}

fn muted(text: String, size: f32) -> Label {
    label().text(text).font_size(text_size(size)).color(colors::fg_secondary())
}

fn bar(fraction: f32) -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::px(4.))
        .corner_radius(2.)
        .overflow(Overflow::Clip)
        .background(colors::component_bg())
        .child(rect().width(Size::percent(fraction * 100.)).height(Size::fill()).background(colors::brand()))
}

fn counts(found: &Survey) -> String {
    let extras = found.kind == Kind::Extras;
    if found.rows.is_empty() {
        return t(if extras { "brthrhd.optimise.extras.nothing" } else { "brthrhd.optimise.only_java" }).to_owned();
    }
    if found.offline {
        return t(if extras { "brthrhd.optimise.extras.offline" } else { "brthrhd.optimise.offline" }).to_owned();
    }
    let count = |of: fn(&Status) -> bool| found.rows.iter().filter(|row| of(&row.status)).count();
    let installed = count(|s| matches!(s, Status::Installed | Status::Included));
    tf("brthrhd.optimise.counts", &[&installed, &count(|s| matches!(s, Status::Available(_)))])
}

/// A box to tick with a line under it, and how things are with it on the right
fn option(
    ticked: bool,
    on: Option<EventHandler<()>>,
    title: String,
    about: String,
    status: Option<(String, Color)>,
) -> Element {
    rect()
        .horizontal()
        .width(Size::fill())
        .content(Content::Flex)
        .cross_align(Alignment::Center)
        .spacing(12.)
        .child(
            rect()
                .vertical()
                .width(Size::flex(1.))
                .spacing(2.)
                .child(checkbox_with(ticked, title, on))
                .child(rect().padding(Gaps::new(0., 0., 0., 26.)).child(muted(about, 11.5))),
        )
        .maybe_child(status.map(|(text, ink)| {
            rect().width(Size::px(180.)).child(
                label()
                    .text(text)
                    .width(Size::fill())
                    .max_lines(2)
                    .text_overflow(TextOverflow::Ellipsis)
                    .text_align(TextAlign::Right)
                    .font_size(text_size(12.))
                    .color(ink),
            )
        }))
        .into_element()
}

fn section(title: &'static str, rows: Vec<Element>) -> Element {
    card()
        .vertical()
        .width(Size::fill())
        .padding(Gaps::new_symmetric(12., 16.))
        .spacing(10.)
        .child(heading(title))
        .children(rows)
        .into_element()
}

fn sections(found: &Rc<Survey>, now: &Phase, ticks: State<Ticks>) -> Vec<Element> {
    let extras = found.kind == Kind::Extras;
    let set = ticks.read().clone();
    let ready = *now == Phase::Ready;
    let on = |change: fn(&mut Ticks)| -> Option<EventHandler<()>> {
        let mut ticks = ticks;
        ready.then(|| EventHandler::new(move |()| change(&mut ticks.write())))
    };
    let (done, loader_now) = match now {
        Phase::Done(report) => (report.done.clone(), report.loader.clone()),
        _ => (Vec::new(), None),
    };
    let grey = colors::fg_secondary();
    let mut out = Vec::new();

    if found.rows.is_empty() {
        let text = t(if extras { "brthrhd.optimise.extras.no_loader" } else { "brthrhd.optimise.no_loader" });
        out.push(
            card()
                .width(Size::fill())
                .padding(Gaps::new_symmetric(14., 16.))
                .child(muted(text.to_owned(), 12.5))
                .into_element(),
        );
    }
    if let Some(loader) = &found.loader {
        let current = loader_now.as_ref().unwrap_or(&loader.current);
        let status = match loader.newest.as_ref().filter(|_| loader_now.is_none()) {
            Some(newest) => (format!("{current} \u{2192} {newest}"), grey),
            None => (tf("brthrhd.optimise.loader.newest", &[current]), colors::success()),
        };
        out.push(section(
            t("brthrhd.optimise.loader"),
            vec![option(
                set.loader,
                on(|ticks| ticks.loader = !ticks.loader).filter(|_| loader.newest.is_some()),
                tf("brthrhd.optimise.loader.update", &[&found.cluster.mc_loader]),
                t("brthrhd.optimise.loader.hint").to_owned(),
                Some(status),
            )],
        ));
    }

    let mut groups: Vec<(Group, Vec<Element>)> = Vec::new();
    for row in &found.rows {
        let mod_ = row.mod_;
        let installed = row.status == Status::Installed || done.contains(&mod_.slug);
        let status = match &row.status {
            _ if installed => (t("brthrhd.optimise.status.installed").to_owned(), colors::success()),
            Status::Included => (t("brthrhd.optimise.status.included").to_owned(), colors::success()),
            Status::NotNeeded(other) => (tf("brthrhd.optimise.status.not_needed", &[other]), grey),
            Status::Unknown(_) => (t("brthrhd.optimise.status.unknown").to_owned(), colors::danger()),
            Status::Available(release) if release.version_type == "release" => {
                (tf("brthrhd.optimise.status.will", &[&release.version_number]), grey)
            }
            Status::Available(release) => {
                (tf("brthrhd.optimise.status.early", &[&release.version_type, &release.version_number]), grey)
            }
            _ => (tf("brthrhd.optimise.status.unavailable", &[&found.cluster.mc_version]), grey),
        };
        let mut ticks = ticks;
        let press = (ready && matches!(row.status, Status::Available(_))).then(|| {
            EventHandler::new(move |()| {
                let mut ticks = ticks.write();
                if !ticks.mods.remove(mod_.slug) {
                    ticks.mods.insert(mod_.slug);
                }
            })
        });
        let line = option(
            installed || set.mods.contains(mod_.slug),
            press,
            mod_.title.to_owned(),
            about(&mod_).to_owned(),
            Some(status),
        );
        match groups.iter_mut().find(|(group, _)| *group == mod_.group) {
            Some((_, lines)) => lines.push(line),
            None => groups.push((mod_.group, vec![line])),
        }
    }
    out.extend(groups.into_iter().map(|(group, lines)| section(title_of(group), lines)));

    if !extras {
        let memory = found.memory;
        let wanted = memory.recommended_mb;
        let title = match memory.mods {
            1 => tf("brthrhd.optimise.memory.one", &[&wanted]),
            mods => tf("brthrhd.optimise.memory", &[&wanted, &mods]),
        };
        let hint = tf(
            "brthrhd.optimise.memory.hint",
            &[&format!("{:.1}", f64::from(memory.total_mb) / 1024.), &memory.current_mb],
        );
        out.push(section(
            t("brthrhd.optimise.java"),
            vec![
                option(set.memory, on(|ticks| ticks.memory = !ticks.memory), title, hint, None),
                option(
                    set.collector,
                    on(|ticks| ticks.collector = !ticks.collector),
                    t("brthrhd.optimise.gc").to_owned(),
                    t("brthrhd.optimise.gc.hint").to_owned(),
                    None,
                ),
            ],
        ));
    }
    out
}
