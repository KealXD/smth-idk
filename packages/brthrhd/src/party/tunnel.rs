//! A friend's game in your world, or yours in theirs, without port forwarding. Both launchers connect to the party
//! server's relay, which passes on what the games send each other. The games do their own encryption, end to end.
//!
//! Where both sides can (`v=2`), a connection to the relay that drops is made anew, and what got lost is sent again: every
//! message begins with its position in the stream, and the two sides tell each other how far they are.

use bytes::{Buf, Bytes, BytesMut};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use reqwest_websocket::{CloseCode, Message, Upgrade, WebSocket};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

/// The game isn't read any further while this much waits to be sent, so its own TCP connection slows the world down. Else
/// what a world sends while chunks load would queue up here, later and later, until the game times out.
const HIGH_WATER: usize = 256 * 1024;
/// Small, so that a burst doesn't hold up what comes after it
const CHUNK: usize = 32 * 1024;
/// Sent, and not known to have arrived
const MAX_UNCONFIRMED: usize = 8 * 1024 * 1024;
const CONFIRM_EVERY: u64 = 64 * 1024;
/// For this long a connection that dropped is made anew
const RESUME_WINDOW: Duration = Duration::from_secs(20);
/// Without a word from the relay for this long it's gone, even if nobody said so
const SILENT: Duration = Duration::from_secs(25);

const LOST: &str = "Lost the connection to the party relay.";

#[derive(Default)]
struct Stream {
    /// What the other side hasn't confirmed yet, from `base`
    kept: BytesMut,
    base: u64,
    sent: u64,
    received: u64,
    confirmed: u64,
    /// The other side told where to go on
    going: bool,
    /// The game hung up: only what's here still has to go
    done: bool,
    /// Where we are has to be told
    tell_position: bool,
}

impl Stream {
    fn end(&self) -> u64 {
        self.base + self.kept.len() as u64
    }

    fn waiting(&self) -> usize {
        (self.end() - self.sent) as usize
    }

    fn confirmed_up_to(&mut self, position: u64) {
        if position > self.base && position <= self.end() {
            let _ = self.kept.split_to((position - self.base) as usize);
            self.base = position;
            // after resuming, something from before the drop can still arrive there: no need to send that again
            self.sent = self.sent.max(position);
        }
    }
}

struct Pipe {
    stream: Mutex<Stream>,
    resumable: bool,
    /// Something to send
    work: Notify,
    /// Room for more from the game
    room: Notify,
}

/// How one connection to the relay ended
enum End {
    /// On purpose
    Closed,
    Dropped,
    Broken,
}

async fn open(sockets: &reqwest::Client, relay: &str) -> Result<WebSocket, String> {
    let describe = |err: reqwest_websocket::Error| match err {
        reqwest_websocket::Error::Handshake(reqwest_websocket::HandshakeError::UnexpectedStatusCode(status)) => status.as_u16().to_string(),
        // an address would show the connection's secret
        reqwest_websocket::Error::Reqwest(err) => oneclient_net::error_chain(&err.without_url()),
        err => err.to_string(),
    };
    let answer = sockets.get(format!("{relay}&v=2")).upgrade().send().await.map_err(describe)?;
    answer.into_websocket().await.map_err(describe)
}

/// Waits until the other side is there too. Whether both can resume.
async fn paired(socket: &mut WebSocket) -> Result<bool, String> {
    let mut ping = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            _ = ping.tick() => socket.send(Message::Text("ping".into())).await.map_err(|err| err.to_string())?,
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) if text == "paired v2" => return Ok(true),
                Some(Ok(Message::Text(text))) if text == "paired" => return Ok(false),
                Some(Ok(Message::Close { code, reason })) => {
                    return Err(if reason.is_empty() { u16::from(code).to_string() } else { reason });
                }
                Some(Ok(_)) => {}
                Some(Err(err)) => return Err(err.to_string()),
                None => return Err("it hung up".into()),
            },
        }
    }
}

/// The game's side: keeps what it sends until it's confirmed
async fn read_game(pipe: &Pipe, mut game: impl AsyncReadExt + Unpin) {
    let mut chunk = vec![0; CHUNK];
    loop {
        loop {
            let room = pipe.room.notified();
            {
                let stream = pipe.stream.lock();
                if stream.waiting() < HIGH_WATER && stream.kept.len() < MAX_UNCONFIRMED {
                    break;
                }
            }
            room.await;
        }
        let read = game.read(&mut chunk).await.unwrap_or(0);
        let mut stream = pipe.stream.lock();
        stream.kept.extend_from_slice(&chunk[..read]);
        stream.done = read == 0;
        drop(stream);
        pipe.work.notify_one();
        if read == 0 {
            return;
        }
    }
}

enum Next {
    Text(String),
    Data(u64, Bytes),
    Close,
}

fn next_to_send(pipe: &Pipe) -> Option<Next> {
    let mut stream = pipe.stream.lock();
    if std::mem::take(&mut stream.tell_position) {
        stream.confirmed = stream.received;
        return Some(Next::Text(format!("resume {}", stream.received)));
    }
    if pipe.resumable && stream.received - stream.confirmed >= CONFIRM_EVERY {
        stream.confirmed = stream.received;
        return Some(Next::Text(format!("ack {}", stream.received)));
    }
    if !stream.going {
        return None;
    }
    let (position, from) = (stream.sent, (stream.sent - stream.base) as usize);
    let length = (stream.kept.len() - from).min(CHUNK);
    if length == 0 {
        return stream.done.then_some(Next::Close);
    }
    let data = Bytes::copy_from_slice(&stream.kept[from..from + length]);
    stream.sent += length as u64;
    if !pipe.resumable {
        let sent = stream.sent;
        stream.confirmed_up_to(sent);
    }
    Some(Next::Data(position, data))
}

async fn send(pipe: &Pipe, mut socket: SplitSink<WebSocket, Message>) -> End {
    let mut ping = tokio::time::interval(Duration::from_secs(5));
    let mut confirm = tokio::time::interval(Duration::from_millis(500));
    loop {
        let work = pipe.work.notified();
        let message = match next_to_send(pipe) {
            Some(Next::Text(text)) => Message::Text(text),
            Some(Next::Data(position, data)) => {
                pipe.room.notify_one();
                if pipe.resumable {
                    let mut framed = BytesMut::with_capacity(8 + data.len());
                    framed.extend_from_slice(&position.to_be_bytes());
                    framed.extend_from_slice(&data);
                    Message::Binary(framed.freeze())
                } else {
                    Message::Binary(data)
                }
            }
            Some(Next::Close) => {
                let _ = socket.send(Message::Close { code: CloseCode::Normal, reason: String::new() }).await;
                let _ = timeout(Duration::from_secs(5), socket.close()).await;
                return End::Closed;
            }
            None => tokio::select! {
                () = work => continue,
                _ = ping.tick() => Message::Text("ping".into()),
                _ = confirm.tick() => {
                    let mut stream = pipe.stream.lock();
                    if !pipe.resumable || stream.received == stream.confirmed {
                        continue;
                    }
                    stream.confirmed = stream.received;
                    Message::Text(format!("ack {}", stream.received))
                }
            },
        };
        if socket.send(message).await.is_err() {
            return End::Dropped;
        }
    }
}

fn tell_position(pipe: &Pipe) {
    let mut stream = pipe.stream.lock();
    stream.tell_position = true;
    stream.going = false;
    drop(stream);
    pipe.work.notify_one();
}

async fn receive(pipe: &Pipe, mut socket: SplitStream<WebSocket>, game: &mut (impl AsyncWriteExt + Unpin)) -> End {
    loop {
        let message = match timeout(SILENT, socket.next()).await {
            Ok(Some(Ok(message))) => message,
            Ok(Some(Err(_)) | None) | Err(_) => return End::Dropped,
        };
        match message {
            Message::Text(text) => {
                if text == "paired v2" {
                    // the other side came back
                    tell_position(pipe);
                } else if let Some(position) = text.strip_prefix("ack ").and_then(|n| n.parse().ok()) {
                    pipe.stream.lock().confirmed_up_to(position);
                    pipe.room.notify_one();
                } else if let Some(position) = text.strip_prefix("resume ").and_then(|n| n.parse().ok()) {
                    let mut stream = pipe.stream.lock();
                    if position < stream.base || position > stream.end() {
                        tracing::warn!(position, base = stream.base, end = stream.end(), "the relay wants what is gone");
                        return End::Broken;
                    }
                    stream.confirmed_up_to(position);
                    stream.sent = position;
                    stream.going = true;
                    drop(stream);
                    pipe.work.notify_one();
                    pipe.room.notify_one();
                }
            }
            Message::Binary(data) => {
                let mut new = if pipe.resumable {
                    let Some((position, rest)) = data.split_first_chunk() else {
                        continue;
                    };
                    let position = u64::from_be_bytes(*position);
                    let received = pipe.stream.lock().received;
                    // after a gap, resuming brings it again; what came before is skipped
                    if position > received || position + rest.len() as u64 <= received {
                        continue;
                    }
                    data.slice(8 + (received - position) as usize..)
                } else {
                    data
                };
                // The connection can drop while the game is still taking this in, which ends this function where it
                // waits. So only what the game really took counts as received, and resuming brings the rest.
                while !new.is_empty() {
                    let Ok(taken @ 1..) = game.write(&new).await else {
                        return End::Closed;
                    };
                    new.advance(taken);
                    let mut stream = pipe.stream.lock();
                    stream.received += taken as u64;
                    if pipe.resumable && stream.received - stream.confirmed >= CONFIRM_EVERY {
                        drop(stream);
                        pipe.work.notify_one();
                    }
                }
            }
            Message::Close { code: CloseCode::Normal, .. } => return End::Closed,
            Message::Close { .. } => return End::Dropped,
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }
}

async fn connection(pipe: &Pipe, socket: WebSocket, game: &mut (impl AsyncWriteExt + Unpin)) -> End {
    let (sink, stream) = socket.split();
    tokio::select! {
        end = send(pipe, sink) => end,
        end = receive(pipe, stream, game) => end,
    }
}

/// Passes on what the game and the relay send, until one of them is done
async fn run(sockets: &reqwest::Client, relay: &str, mut socket: WebSocket, resumable: bool, game: TcpStream) -> Result<(), String> {
    let pipe = Pipe {
        stream: Mutex::new(Stream { going: !resumable, tell_position: resumable, ..Stream::default() }),
        resumable,
        work: Notify::new(),
        room: Notify::new(),
    };
    let (game_in, mut game_out) = game.into_split();
    let relaying = async {
        let mut dropped: Option<Instant> = None;
        loop {
            match connection(&pipe, socket, &mut game_out).await {
                End::Closed => return Ok(()),
                End::Broken => return Err(LOST.to_owned()),
                // without resuming there's no telling what arrived
                End::Dropped if !pipe.resumable => return Ok(()),
                End::Dropped => {}
            }
            if pipe.stream.lock().done {
                return Ok(());
            }
            let since = *dropped.get_or_insert_with(Instant::now);
            tracing::warn!("the relay connection dropped, making a new one");
            socket = loop {
                if since.elapsed() >= RESUME_WINDOW {
                    return Err(LOST.to_owned());
                }
                sleep(Duration::from_millis(if since.elapsed() < Duration::from_secs(2) { 300 } else { 1500 })).await;
                let again = async {
                    let mut socket = open(sockets, relay).await?;
                    paired(&mut socket).await?;
                    Ok::<_, String>(socket)
                };
                match timeout(RESUME_WINDOW.saturating_sub(since.elapsed()), again).await {
                    Ok(Ok(socket)) => break socket,
                    Ok(Err(err)) => tracing::debug!("the relay isn't back: {err}"),
                    Err(_) => return Err(LOST.to_owned()),
                }
            };
            dropped = None;
            tell_position(&pipe);
        }
    };
    tokio::select! {
        result = relaying => result,
        never = async { read_game(&pipe, game_in).await; std::future::pending().await } => never,
    }
}

async fn meet(sockets: &reqwest::Client, relay: &str, patience: Duration) -> Result<(WebSocket, bool), String> {
    let both = async {
        let mut socket = open(sockets, relay).await?;
        let resumable = paired(&mut socket).await?;
        Ok((socket, resumable))
    };
    timeout(patience, both).await.unwrap_or_else(|_| Err("timeout".into()))
}

/// The game that wants to join: straight to the host where one of `direct` works, else through the relay
pub(super) async fn guest(sockets: &reqwest::Client, relay: &str, direct: &[(String, u16)], mut game: TcpStream) -> Result<(), String> {
    let _ = game.set_nodelay(true);
    for (host, port) in direct {
        if let Ok(Ok(mut world)) = timeout(Duration::from_millis(1500), TcpStream::connect((host.as_str(), *port))).await {
            tracing::info!("joined a friend's world directly");
            let _ = world.set_nodelay(true);
            let _ = tokio::io::copy_bidirectional(&mut game, &mut world).await;
            return Ok(());
        }
    }
    let (socket, resumable) = meet(sockets, relay, Duration::from_secs(25)).await.map_err(|err| {
        if err == "timeout" {
            "The party relay did not answer in time.".to_owned()
        } else {
            format!("Could not reach the party relay: {err}")
        }
    })?;
    run(sockets, relay, socket, resumable, game).await
}

/// Lets one guest into the world that's open on `port`
pub(super) async fn host(sockets: &reqwest::Client, relay: &str, port: u16) -> Result<(), String> {
    // nobody comes when the guest found a direct way
    let Ok((socket, resumable)) = meet(sockets, relay, Duration::from_secs(70)).await else {
        return Ok(());
    };
    let game = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| format!("Your LAN world is not reachable on port {port} any more."))?;
    let _ = game.set_nodelay(true);
    run(sockets, relay, socket, resumable, game).await
}

#[cfg(test)]
mod tests;
