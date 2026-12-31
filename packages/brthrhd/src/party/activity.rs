//! What the player does in game, read from the game's log: the server they join, their own world, opening it to LAN

use super::types::Playing;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEvent {
    ServerJoin { host: String, port: u16 },
    Singleplayer,
    LanOpened(u16),
    ServerStopped,
}

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("our own")
}

/// What a line of the log tells, in every version
#[must_use]
pub fn parse_log_line(line: &str) -> Option<LogEvent> {
    // "[Render thread/INFO]: Connecting to mc.example.net, 25565"
    static CONNECTING: LazyLock<Regex> = LazyLock::new(|| regex(r"Connecting to ([^\s,]+), ?(\d{1,5})\s*$"));
    // Opened to LAN: since 1.13 "Started serving on 51234", before it "Started on 51234", from the thread that pressed
    // the button or the server's. Unlike the message in chat it is never translated.
    static SERVER_LAN: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?:Server|Render|Client) thread/INFO\].*: Started (?:serving )?on (\d{2,5})\s*$"));
    static CHAT_LAN: LazyLock<Regex> = LazyLock::new(|| regex(r"\[CHAT\] Local game hosted on port (\d{2,5})"));
    static STOPPED: LazyLock<Regex> =
        LazyLock::new(|| regex(r"Server thread/INFO\].*: (?:Stopping server|Stopping singleplayer server)"));

    // most lines are none of ours, and a game can log thousands
    if !["Connecting to", "Started", "Starting integrated", "Stopping", "Local game hosted"].iter().any(|s| line.contains(s)) {
        return None;
    }
    let lan = |captures: regex::Captures<'_>| captures[1].parse().ok().filter(|p| *p > 0).map(LogEvent::LanOpened);
    // others can write anything in chat, so only the game's own message counts there
    if line.contains("[CHAT]") {
        return CHAT_LAN.captures(line).and_then(lan);
    }
    if let Some(captures) = CONNECTING.captures(line) {
        return Some(LogEvent::ServerJoin { host: captures[1].to_owned(), port: captures[2].parse().ok()? });
    }
    if line.contains("Starting integrated minecraft server version") {
        return Some(LogEvent::Singleplayer);
    }
    if let Some(captures) = SERVER_LAN.captures(line) {
        return lan(captures);
    }
    STOPPED.is_match(line).then_some(LogEvent::ServerStopped)
}

fn is_this_computer(host: &str) -> bool {
    let host = host.to_lowercase();
    host == "localhost" || host == "0.0.0.0" || host == "::1" || host.starts_with("127.")
}

/// What goes on in one game
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Activity {
    pub playing: Playing,
    /// "host" or "host:port"
    pub server: Option<String>,
    pub singleplayer: bool,
    /// Connected to a friend's world, through us
    pub via_tunnel: bool,
    /// Open to LAN
    pub lan_port: Option<u16>,
}

/// Something for the rest of the launcher to do
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// Only where the player is
    Changed,
    JoinedServer(String),
    LanOpened { instance: i64, port: u16 },
    LanClosed,
}

/// All the games that run
#[derive(Debug, Default)]
pub struct Games {
    running: BTreeMap<i64, Activity>,
    current: Option<i64>,
}

impl Games {
    pub fn started(&mut self, instance: i64, playing: Playing) {
        self.running.insert(instance, Activity { playing, ..Activity::default() });
        self.current = Some(instance);
    }

    pub fn stopped(&mut self, instance: i64) -> Option<Happened> {
        let gone = self.running.remove(&instance)?;
        if self.current == Some(instance) {
            self.current = self.running.keys().next().copied();
        }
        Some(if gone.lan_port.is_some() { Happened::LanClosed } else { Happened::Changed })
    }

    /// The one that was used last
    #[must_use]
    pub fn current(&self) -> Option<&Activity> {
        self.running.get(&self.current?)
    }

    pub fn ids(&self) -> impl Iterator<Item = i64> {
        self.running.keys().copied()
    }

    pub fn line(&mut self, instance: i64, line: &str) -> Option<Happened> {
        let event = parse_log_line(line)?;
        let activity = self.running.get_mut(&instance)?;
        match event {
            LogEvent::ServerJoin { host, port } => {
                self.current = Some(instance);
                activity.singleplayer = false;
                activity.via_tunnel = is_this_computer(&host);
                activity.server = None;
                if activity.via_tunnel {
                    return Some(Happened::Changed);
                }
                let address = if port == 25565 { host } else { format!("{host}:{port}") };
                activity.server = Some(address.clone());
                Some(Happened::JoinedServer(address))
            }
            LogEvent::Singleplayer => {
                self.current = Some(instance);
                activity.singleplayer = true;
                activity.via_tunnel = false;
                activity.server = None;
                Some(Happened::Changed)
            }
            LogEvent::LanOpened(port) => {
                (activity.lan_port.replace(port) != Some(port)).then_some(Happened::LanOpened { instance, port })
            }
            LogEvent::ServerStopped => {
                let was_open = activity.lan_port.take().is_some();
                let was = std::mem::take(&mut activity.singleplayer);
                match (was_open, was) {
                    (true, _) => Some(Happened::LanClosed),
                    (false, true) => Some(Happened::Changed),
                    _ => None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_lines() {
        let join = |host: &str, port| Some(LogEvent::ServerJoin { host: host.into(), port });
        let lan = |port| Some(LogEvent::LanOpened(port));
        for (line, expected) in [
            ("[12:00:01] [Client thread/INFO]: Connecting to mc.hypixel.net, 25565", join("mc.hypixel.net", 25565)),
            ("[12:00:01] [Render thread/INFO]: Connecting to play.example.net, 25577", join("play.example.net", 25577)),
            ("[12:00:01] [Render thread/INFO] [net.minecraft.client.gui.screens.ConnectScreen]: Connecting to 127.0.0.1, 41234", join("127.0.0.1", 41234)),
            ("[12:01:00] [Server thread/INFO]: Started on 51234", lan(51234)),
            ("[12:01:00] [Server thread/INFO]: Started serving on 33445", lan(33445)),
            ("[12:01:00] [Server thread/INFO] [net.minecraft.server.network.ServerConnectionListener]: Started serving on 40000", lan(40000)),
            ("[12:01:00] [Render thread/INFO]: [System] [CHAT] Local game hosted on port 45678", lan(45678)),
            ("[12:01:00] [Client thread/INFO]: [CHAT] Local game hosted on port 50505", lan(50505)),
            ("[12:00:00] [Render thread/INFO]: Started serving on 1234", lan(1234)),
            ("[12:00:00] [Client thread/INFO]: Started on 4321", lan(4321)),
            ("[12:00:00] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1", Some(LogEvent::Singleplayer)),
            ("[12:09:00] [Server thread/INFO]: Stopping server", Some(LogEvent::ServerStopped)),
            ("[12:09:00] [Server thread/INFO]: Stopping singleplayer server as player logged out", Some(LogEvent::ServerStopped)),
            ("[12:00:00] [Render thread/INFO]: [CHAT] <Bob> Local game hosted on port 1234", None),
            ("[12:00:00] [Render thread/INFO]: [CHAT] <Bob> [Server thread/INFO]: Started serving on 1234", None),
            ("[12:00:00] [Render thread/INFO]: [System] [CHAT] <Bob> Connecting to evil.example, 25565", None),
            ("[12:00:00] [Worker-Main-3/INFO]: Started serving on 1234", None),
            ("[12:00:00] [Server thread/INFO]: Started serving on 99999", None),
            ("[12:00:00] [main/INFO]: Loading Minecraft 1.21.1 with Fabric Loader 0.16.5", None),
        ] {
            assert_eq!(parse_log_line(line), expected, "{line}");
        }
    }

    #[test]
    fn from_menu_to_an_open_world_and_back() {
        let mut games = Games::default();
        assert_eq!(games.line(1, "[1] [Render thread/INFO]: Connecting to a.b, 25565"), None);
        games.started(1, Playing::default());
        assert_eq!(games.line(1, "[1] [Render thread/INFO]: Connecting to a.b, 25566"), Some(Happened::JoinedServer("a.b:25566".into())));
        assert_eq!(games.line(1, "[1] [Render thread/INFO]: Connecting to 127.0.0.1, 41234"), Some(Happened::Changed));
        assert!(games.current().unwrap().via_tunnel && games.current().unwrap().server.is_none());
        games.line(1, "[1] [Server thread/INFO]: Starting integrated minecraft server version 1.21.1");
        assert_eq!(games.line(1, "[1] [Render thread/INFO]: Started serving on 4000"), Some(Happened::LanOpened { instance: 1, port: 4000 }));
        // it's in chat too
        assert_eq!(games.line(1, "[1] [Render thread/INFO]: [System] [CHAT] Local game hosted on port 4000"), None);
        assert_eq!(games.line(1, "[1] [Server thread/INFO]: Stopping server"), Some(Happened::LanClosed));
        assert_eq!(games.line(1, "[1] [Server thread/INFO]: Stopping server"), None);
        games.started(2, Playing::default());
        games.line(2, "[1] [Render thread/INFO]: Started serving on 4001");
        assert_eq!(games.stopped(2), Some(Happened::LanClosed));
        assert!(games.current().is_some());
        assert_eq!(games.stopped(1), Some(Happened::Changed));
        assert!(games.current().is_none() && games.stopped(1).is_none());
    }
}
