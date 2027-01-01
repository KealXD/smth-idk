//! What happens in a launch sequence, without drawing any of it.
//!
//! All of them follow the real launch in the same three stages: checks while the launcher prepares, a build-up while the
//! game loads its mods, and a finale when the game opens its window.
//!
//! The words are part of the picture, like the paint on a cockpit, so they aren't translated.
use brthrhd::settings::{LaunchStyle, Look};
use oneclient_events::{GameEvent, LaunchStage};
use skia_safe::{Color, Image};

use super::strike::Strike;
use crate::brthrhd::paint::{self, Dice, ramp, rgb};

/// From the finale to the fade
pub const FINALE: f64 = 2300.;
const ABORT_HOLD: f64 = 2600.;
/// Between the lines of the checklist
const LINE_STEP: f64 = 210.;
/// The strike's blast plays before the emblem comes up
pub const BLAST: f64 = 900.;
/// A game that never says that its window is up shouldn't keep the launcher covered.
const LONGEST: f64 = 180_000.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// A fighter jet's engine start, with the afterburner on take-off
    Jet,
    /// A cannon that draws its power from a captive star and fires when the game opens
    Cannon,
    /// A climber on its way up a tether to a ring station
    Elevator,
    /// TNT dropped from orbit onto a landscape of blocks, set off when the game opens
    Strike,
}

impl Style {
    pub const ALL: [Self; 4] = [Self::Jet, Self::Cannon, Self::Elevator, Self::Strike];

    /// None is no sequence at all. `dice` is 0..1 and decides on a random one.
    pub fn picked(style: LaunchStyle, dice: f32) -> Option<Self> {
        Some(match style {
            LaunchStyle::Jet => Self::Jet,
            LaunchStyle::Cannon => Self::Cannon,
            LaunchStyle::Elevator => Self::Elevator,
            LaunchStyle::Strike => Self::Strike,
            LaunchStyle::Random => Self::ALL[((dice * 4.) as usize).min(3)],
            LaunchStyle::Off => return None,
        })
    }

    pub const fn pick<T: Copy>(self, of: [T; 4]) -> T {
        of[self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Checks,
    BuildUp,
    Finale,
    Abort,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub label: String,
    /// None is the read-out of the build-up, see [`Show::read_out`].
    pub value: Option<String>,
    /// When it starts to be typed
    pub at: f64,
    pub warn: bool,
    /// Still changing, so it blinks
    pub live: bool,
}

/// The colours and names of an edition
#[derive(Clone)]
pub struct Livery {
    pub hud: Color,
    pub accent: Color,
    pub flame: Color,
    pub core: Color,
    pub brand: &'static str,
    pub callsign: &'static str,
    pub emblem: Option<Image>,
}

impl Livery {
    pub fn of(look: Look) -> Self {
        match look {
            Look::Platinum => Self {
                hud: rgb(232, 236, 246),
                accent: rgb(235, 238, 245),
                flame: rgb(150, 140, 255),
                core: rgb(255, 255, 255),
                brand: "BRTHRHD // PLATINUM",
                callsign: "NOVASTAR",
                emblem: paint::art("emblem-platinum"),
            },
            Look::Tungsten => Self {
                hud: rgb(150, 200, 255),
                accent: rgb(90, 140, 240),
                flame: rgb(60, 130, 255),
                core: rgb(215, 238, 255),
                brand: "BRTHRHD // TUNGSTEN",
                callsign: "VLADISTAN-1",
                emblem: paint::art("emblem-tungsten"),
            },
            Look::Standard => Self {
                hud: rgb(255, 196, 64),
                accent: rgb(220, 30, 30),
                flame: rgb(255, 100, 24),
                core: rgb(255, 236, 180),
                brand: "BRTHRHD",
                callsign: "RED STAR",
                emblem: paint::art("emblem-normal"),
            },
        }
    }
}

/// What's being launched
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flight {
    pub name: String,
    /// "1.21.1 FABRIC"
    pub version: String,
    /// Empty for vanilla
    pub loader: String,
}

pub struct Show {
    pub style: Style,
    pub livery: Livery,
    pub flight: Flight,
    /// Milliseconds since it began
    pub now: f64,
    pub stage: Stage,
    pub stage_start: f64,
    pub lines: Vec<Line>,
    pub status: &'static str,
    pub reason: String,
    pub mods: Option<u32>,
    /// 0..1, how far the machine is up to speed
    pub spool: f32,
    pub fan: f32,
    /// How far the runway or the sky has gone by
    pub travel: f32,
    pub stars: Vec<[f32; 3]>,
    pub strike: Option<Strike>,
    /// When it started to go, and how long that takes
    fade: Option<(f64, f64)>,
    /// The place of the line about the checks
    checks: usize,
    /// How far up the climber was when the game opened
    docked_from: f32,
    demo: bool,
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 { 4. * t * t * t } else { 1. - (-2. * t + 2.).powi(3) / 2. }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The number in "Loading 77 mods"
fn mods_in(line: &str) -> Option<u32> {
    let (_, rest) = line.split_once("Loading ")?;
    let (number, rest) = rest.split_once(' ')?;
    rest.starts_with("mods").then(|| number.parse().ok()).flatten()
}

impl Show {
    pub fn new(style: Style, livery: Livery, flight: Flight) -> Self {
        // the same sky every time
        let mut dice = Dice::new(1977);
        let stars = (0..260)
            .map(|_| match style {
                Style::Elevator => [dice.roll(), dice.roll(), 0.25 + 0.75 * dice.roll()],
                _ => [dice.between(-1., 1.), dice.between(-1., 1.), 0.05 + dice.roll()],
            })
            .collect();
        let mut show = Self {
            style,
            livery,
            now: 0.,
            stage: Stage::Checks,
            stage_start: 0.,
            lines: Vec::new(),
            status: "",
            reason: String::new(),
            mods: None,
            spool: 0.,
            fan: 0.,
            travel: 0.,
            stars,
            strike: (style == Style::Strike).then(|| Strike::new(&flight.name)),
            flight,
            fade: None,
            checks: 0,
            docked_from: 0.,
            demo: false,
        };
        show.first_lines();
        show
    }

    /// A made-up launch of about twelve seconds
    pub fn demo(style: Style, livery: Livery) -> Self {
        let flight = Flight {
            name: "PREVIEW".into(),
            version: "1.21.1 FABRIC".into(),
            loader: "FABRIC".into(),
        };
        Self { demo: true, ..Self::new(style, livery, flight) }
    }

    pub const fn is_demo(&self) -> bool {
        self.demo
    }

    /// A moment in the middle of the build-up, for a picture of it
    pub fn still(style: Style, livery: Livery) -> Self {
        let mut show = Self::demo(style, livery);
        while show.now < 7600. {
            show.advance(16.);
        }
        show
    }

    fn first_lines(&mut self) {
        let Flight { name, version, .. } = self.flight.clone();
        let callsign = self.livery.callsign.to_owned();
        let grid = self.strike.as_ref().map(|s| format!("X {}  Z {}", s.grid.0, s.grid.1)).unwrap_or_default();
        let bay = self.strike.as_ref().map(|s| format!("{} x TNT", s.charges.len())).unwrap_or_default();
        let say = |label: &'static str, value: &str| (label, value.to_owned());
        let lines = match self.style {
            Style::Jet => vec![
                say("BATTERY", "ON"),
                say("MASTER ARM", "ON"),
                say("CANOPY", "CLOSED / LOCKED"),
                ("CALLSIGN", callsign),
                ("FLIGHT PLAN", name),
                ("AIRFRAME", version),
                say("JFS", "RUNNING"),
                say("PRE-FLIGHT", "IN PROGRESS"),
            ],
            Style::Cannon => vec![
                say("CONTAINMENT", "STABLE"),
                say("STELLAR CORE", "CAPTURED"),
                say("ACCELERATOR", "RINGS ALIGNED"),
                ("CALLSIGN", callsign),
                ("TARGET", name),
                ("FIRING SOLUTION", version),
                say("INTERLOCKS", "RELEASED"),
                say("PRE-FIRE", "IN PROGRESS"),
            ],
            Style::Elevator => vec![
                say("CABIN", "SEALED"),
                say("PRESSURE", "101.3 KPA"),
                say("TETHER", "TENSIONED"),
                ("CALLSIGN", callsign),
                ("MANIFEST", name),
                ("CARGO CLASS", version),
                say("MAGLEV", "LOCKED"),
                say("BOARDING", "IN PROGRESS"),
            ],
            Style::Strike => vec![
                say("UPLINK", "ESTABLISHED"),
                say("ORBIT", "412 KM / STABLE"),
                ("PAYLOAD BAY", bay),
                ("CALLSIGN", callsign),
                ("TARGET", name),
                ("GRID", grid),
                ("WORLD", version),
                say("TARGETING", "IN PROGRESS"),
            ],
        };
        for (label, value) in lines {
            if !value.is_empty() {
                self.say(label, value);
            }
        }
        self.checks = self.lines.len() - 1;
        self.lines[self.checks].live = true;
    }

    fn say(&mut self, label: &str, value: impl Into<String>) {
        let at = self.lines.last().map_or(250., |line| line.at + LINE_STEP).max(self.now);
        self.lines.push(Line {
            label: label.to_owned(),
            value: Some(value.into()),
            at,
            warn: false,
            live: false,
        });
    }

    fn warn(&mut self, label: &str, value: &str) {
        self.say(label, value);
        if let Some(line) = self.lines.last_mut() {
            line.warn = true;
        }
    }

    /// Milliseconds in this stage
    pub fn into_stage(&self) -> f32 {
        (self.now - self.stage_start) as f32
    }

    fn go_to(&mut self, stage: Stage) {
        self.stage = stage;
        self.stage_start = self.now;
        if matches!(stage, Stage::Finale | Stage::Abort) {
            // the finale doesn't wait for the typing
            for line in &mut self.lines {
                line.live = false;
                line.at = line.at.min(self.now);
            }
        }
    }

    /// The game's process is there.
    fn build_up(&mut self) {
        if self.stage != Stage::Checks {
            return;
        }
        self.go_to(Stage::BuildUp);
        let checks = &mut self.lines[self.checks];
        checks.value = Some("COMPLETE".into());
        checks.live = false;
        let (first, second, read_out) = match self.style {
            Style::Jet => (("THROTTLE", "IDLE"), ("IGNITION", "CONTACT"), "N2"),
            Style::Cannon => (("CORE TAP", "OPEN"), ("FIELD", "RISING"), "CHARGE"),
            Style::Elevator => (("CLAMPS", "RELEASED"), ("ASCENT", "ENGAGED"), "ALTITUDE"),
            Style::Strike => (("LOCK", "ACQUIRED"), ("BAY DOORS", "OPEN"), "DEPLOYED"),
        };
        self.say(first.0, first.1);
        self.say(second.0, second.1);
        if !self.flight.loader.is_empty() {
            self.say("LOADER", format!("{} ONLINE", self.flight.loader));
        }
        self.say(read_out, "");
        if let Some(line) = self.lines.last_mut() {
            line.value = None;
            line.live = true;
        }
    }

    /// The game's window is about to open.
    fn finale(&mut self) {
        if matches!(self.stage, Stage::Finale | Stage::Abort) {
            return;
        }
        self.build_up();
        self.docked_from = self.climbed();
        self.go_to(Stage::Finale);
        let (first, status) = match self.style {
            Style::Jet => (("THROTTLE", "MAX AFTERBURNER"), "CLEARED FOR TAKEOFF"),
            Style::Cannon => (("TRIGGER", "PULLED"), "FIRE"),
            Style::Elevator => (("DOCKING", "CAPTURED"), "WELCOME ABOARD"),
            Style::Strike => (("DETONATION", "ALL CHARGES"), "IMPACT"),
        };
        if let Some(strike) = &mut self.strike {
            strike.fire(self.now);
        }
        self.say(first.0, first.1);
        self.say("STATUS", status);
    }

    pub fn abort(&mut self, reason: &str) {
        if matches!(self.stage, Stage::Finale | Stage::Abort) {
            return;
        }
        self.go_to(Stage::Abort);
        let first = reason.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
        self.reason = first.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
        let reason = self.reason.clone();
        self.warn("ABORT", &reason);
        let (label, value) = self.style.pick([
            ("ENGINE", "SHUTDOWN"),
            ("CORE", "VENTED"),
            ("CLIMBER", "RETURNING TO BASE"),
            ("PAYLOAD", "DISARMED"),
        ]);
        self.warn(label, value);
    }

    pub fn heard(&mut self, event: &GameEvent) {
        match event {
            GameEvent::Stage { stage, .. } => match stage {
                LaunchStage::Checking => self.status = "CHECKING THE INSTANCE",
                LaunchStage::Waiting => self.status = "WAITING FOR ANOTHER LAUNCH",
                LaunchStage::Downloading => self.status = "DOWNLOADING",
                LaunchStage::Launching => self.status = "STARTING THE GAME",
                LaunchStage::Running => self.build_up(),
                LaunchStage::Exited if self.stage == Stage::Checks => self.abort("Launch cancelled"),
                LaunchStage::Exited => self.abort("Game closed"),
            },
            GameEvent::Log { line, .. } => self.read(line),
            GameEvent::Failed { message, .. } => self.abort(message),
            GameEvent::Crashed(_) => self.abort("The game crashed"),
        }
    }

    fn read(&mut self, line: &str) {
        if self.stage == Stage::Checks && (line.contains("/INFO]") || line.contains("/WARN]")) {
            self.build_up();
        }
        if self.stage != Stage::BuildUp {
            return;
        }
        if self.mods.is_none()
            && let Some(mods) = mods_in(line)
        {
            self.carry(mods);
        }
        const OPENS: [&str; 4] = ["Setting user:", "Backend library:", "LWJGL Version", "Sound engine started"];
        if OPENS.iter().any(|sign| line.contains(sign)) {
            self.finale();
        }
    }

    fn carry(&mut self, mods: u32) {
        self.mods = Some(mods);
        self.say("PAYLOAD", format!("{mods} MODS"));
    }

    fn act_out(&mut self) {
        match self.stage {
            Stage::Checks => {
                self.status = match self.now {
                    ..1200. => "CHECKING THE INSTANCE",
                    ..2400. => "DOWNLOADING",
                    _ => "STARTING THE GAME",
                };
                if self.now > 3400. {
                    self.build_up();
                }
            }
            Stage::BuildUp => {
                if self.mods.is_none() && self.now > 5200. {
                    self.carry(77);
                }
                if self.now > 10_000. {
                    self.finale();
                }
            }
            _ => {}
        }
    }

    /// Someone has seen enough. The launch carries on.
    pub fn skip(&mut self) {
        if self.fade.is_none() {
            self.fade = Some((self.now, 350.));
        }
    }

    /// False once it's over
    pub fn advance(&mut self, ms: f32) -> bool {
        let ms = ms.clamp(0., 100.);
        self.now += f64::from(ms);
        if self.demo {
            self.act_out();
        }
        let (dt, into) = (ms / 1000., self.into_stage());
        let target = match self.stage {
            Stage::Checks => 0.08 + 0.03 * self.wave(700., 0.),
            Stage::BuildUp => {
                0.30 + 0.50 * (1. - (-into / 6000.).exp()) + if self.mods.unwrap_or(0) > 0 { 0.05 } else { 0. }
            }
            Stage::Finale => 1.,
            Stage::Abort => 0.,
        };
        let pace = match self.stage {
            Stage::Finale => 380.,
            Stage::Abort => 700.,
            _ => 950.,
        };
        self.spool += (target - self.spool) * (ms / pace).min(1.);

        // the turbine turns as fast as an eye can follow; past that it blurs
        self.fan = (self.fan + dt * (0.5 + self.spool.min(0.55) * 9.)) % std::f32::consts::TAU;
        let finale = self.stage == Stage::Finale;
        self.travel += dt
            * match self.style {
                Style::Jet => {
                    let roll = if finale { 0.4 + 2.2 * ease_in_out(into / FINALE as f32) } else { 0. };
                    0.04 + self.spool * self.spool * 0.5 + roll
                }
                Style::Cannon => 0.2 + self.spool,
                // the sky slides down past the climber
                Style::Elevator => {
                    let slow = if finale { 1. - paint::ease_out(into / 900.) } else { 1. };
                    0.004 + (slow * self.spool).powi(2) * 0.12
                }
                Style::Strike => 0.,
            };
        if self.style == Style::Cannon {
            // stars rush by faster as it charges, and streak when it fires
            let shot = if finale { 2.5 * paint::ease_out(into / 500.) } else { 0. };
            let by = dt * (0.04 + self.spool * self.spool * 0.6 + shot);
            for star in &mut self.stars {
                star[2] -= by;
                if star[2] < 0.05 {
                    star[2] += 1.;
                }
            }
        }
        if let Some(strike) = &mut self.strike {
            let share = if self.stage == Stage::BuildUp { ramp(self.spool, 0.14, 0.84) } else { 0. };
            strike.drop_up_to(share, self.now);
        }

        if self.fade.is_none() {
            let hold = FINALE + if self.style == Style::Strike { BLAST } else { 0. };
            match self.stage {
                Stage::Finale if f64::from(into) > hold => self.fade = Some((self.now, 650.)),
                Stage::Abort if f64::from(into) > ABORT_HOLD => self.fade = Some((self.now, 900.)),
                Stage::BuildUp if f64::from(into) > LONGEST => self.finale(),
                _ => {}
            }
        }
        self.fade.is_none_or(|(from, takes)| self.now - from < takes)
    }

    pub fn opacity(&self) -> f32 {
        let out = self.fade.map_or(0., |(from, takes)| ease_in_out(((self.now - from) / takes) as f32));
        paint::ease_out((self.now / 300.) as f32) * (1. - out)
    }

    /// -1..1, once round in 2π times that many milliseconds
    pub fn wave(&self, ms: f64, shift: f64) -> f32 {
        (self.now / ms + shift).sin() as f32
    }

    /// 0..1, again and again
    pub fn round(&self, ms: f64) -> f32 {
        (self.now / ms).fract() as f32
    }

    /// Changes sides after this many milliseconds
    pub fn blink(&self, ms: f64) -> bool {
        ((self.now / ms) as u64).is_multiple_of(2)
    }

    fn climbed(&self) -> f32 {
        ramp(self.spool, 0.09, 0.91) * 0.9
    }

    /// Of the elevator: 0 on the ground, 1 docked
    pub fn altitude(&self) -> f32 {
        match self.stage {
            Stage::Checks => 0.,
            Stage::BuildUp | Stage::Abort => self.climbed(),
            Stage::Finale => lerp(self.docked_from, 1., ease_in_out(self.into_stage() / 900.)),
        }
    }

    /// Of the strike: 0 searching, 1 locked
    pub fn lock(&self) -> f32 {
        match self.stage {
            Stage::Checks => 0.,
            Stage::BuildUp => ease_in_out(self.into_stage() / 1300.),
            Stage::Finale | Stage::Abort => 1.,
        }
    }

    /// The last line of the build-up, which keeps changing
    pub fn read_out(&self) -> String {
        match (self.style, &self.strike) {
            (Style::Strike, Some(strike)) => format!("{} / {} TNT", strike.landed(self.now), strike.charges.len()),
            (Style::Elevator, _) => format!("{} KM", (self.altitude() * 35_786.) as i32),
            (Style::Jet, _) => format!("{:.1}%", self.spool * 104.),
            _ => format!("{:.1}%", self.spool * 100.),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(style: Style) -> Show {
        let flight = Flight { name: "MY WORLD".into(), version: "26.1 FABRIC".into(), loader: "FABRIC".into() };
        Show::new(style, Livery::of(Look::Standard), flight)
    }

    fn run(show: &mut Show, ms: f64) -> bool {
        let until = show.now + ms;
        while show.now < until {
            if !show.advance(16.) {
                return false;
            }
        }
        true
    }

    fn stage(stage: LaunchStage) -> GameEvent {
        GameEvent::Stage { cluster_id: 1, stage }
    }

    fn log(line: &str) -> GameEvent {
        GameEvent::Log { cluster_id: 1, line: line.into() }
    }

    #[test]
    fn follows_a_launch() {
        for style in Style::ALL {
            let mut show = show(style);
            show.heard(&stage(LaunchStage::Downloading));
            assert_eq!((show.stage, show.status), (Stage::Checks, "DOWNLOADING"));
            assert!(run(&mut show, 4000.) && show.spool < 0.2);
            show.heard(&stage(LaunchStage::Running));
            assert_eq!(show.stage, Stage::BuildUp);
            show.heard(&log("[12:00:00] [main/INFO]: Loading 77 mods:"));
            assert_eq!(show.mods, Some(77));
            assert!(show.lines.iter().any(|l| l.value.as_deref() == Some("77 MODS")));
            assert!(run(&mut show, 9000.) && show.spool > 0.6 && show.spool < 0.9);
            show.heard(&log("[12:00:09] [Render thread/INFO]: Backend library: LWJGL version 3.3.3"));
            assert_eq!(show.stage, Stage::Finale);
            // closing the game now doesn't take it back
            show.heard(&stage(LaunchStage::Exited));
            assert_eq!(show.stage, Stage::Finale);
            assert!(!run(&mut show, 5000.) && show.spool > 0.99, "{style:?} ends");
        }
    }

    #[test]
    fn a_launch_that_fails() {
        for style in Style::ALL {
            let mut show = show(style);
            run(&mut show, 500.);
            show.heard(&GameEvent::Failed { cluster_id: 1, message: "\nNo  internet\nmore".into() });
            assert_eq!((show.stage, show.reason.as_str()), (Stage::Abort, "NO INTERNET"));
            assert!(show.lines.iter().rev().take(2).all(|l| l.warn && !l.live));
            assert!(run(&mut show, 2000.));
            assert!(!run(&mut show, 2000.));
        }
        let mut cancelled = show(Style::Jet);
        cancelled.heard(&stage(LaunchStage::Exited));
        assert_eq!(cancelled.reason, "LAUNCH CANCELLED");
    }

    #[test]
    fn skipping_is_quick() {
        let mut show = show(Style::Cannon);
        run(&mut show, 1000.);
        assert!(show.opacity() > 0.99);
        show.skip();
        assert!(run(&mut show, 200.) && show.opacity() < 0.9);
        show.skip();
        assert!(!run(&mut show, 200.));
    }

    #[test]
    fn a_game_that_says_nothing_is_not_waited_for() {
        let mut show = show(Style::Strike);
        show.heard(&stage(LaunchStage::Running));
        assert!(!run(&mut show, LONGEST + FINALE + BLAST + 1000.));
    }

    #[test]
    fn a_demo_plays_by_itself() {
        for style in Style::ALL {
            let mut show = Show::demo(style, Livery::of(Look::Platinum));
            assert!(run(&mut show, 11_000.) && show.stage == Stage::Finale);
            assert!(!run(&mut show, 5000.));
            assert_eq!(Show::still(style, Livery::of(Look::Tungsten)).stage, Stage::BuildUp);
        }
    }

    #[test]
    fn mods_are_counted() {
        assert_eq!(mods_in("[main/INFO]: Loading 132 mods:"), Some(132));
        assert_eq!(mods_in("Loading 5 modules"), None);
        assert_eq!(mods_in("Loading many mods"), None);
        assert_eq!(mods_in("nothing"), None);
    }

    #[test]
    fn styles() {
        assert_eq!(Style::picked(LaunchStyle::Off, 0.), None);
        assert_eq!(Style::picked(LaunchStyle::Elevator, 0.9), Some(Style::Elevator));
        assert_eq!(Style::picked(LaunchStyle::Random, 0.99), Some(Style::Strike));
        assert_eq!(Style::picked(LaunchStyle::Random, 0.), Some(Style::Jet));
    }
}
