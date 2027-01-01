use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::broadcast;
use async_tungstenite::tungstenite::{self, Message as Frame, http};

/// Does what party-server/src/relay.js does
struct Relay {
    url: String,
    asked: Arc<Mutex<Vec<String>>>,
    /// Cuts every connection
    cut: broadcast::Sender<()>,
}

#[derive(Default)]
struct Room {
    sides: HashMap<String, tokio::sync::mpsc::UnboundedSender<Frame>>,
    /// Both have been here
    paired: bool,
    /// What a side sent before the other was there for the first time
    early: Vec<(String, Frame)>,
}

impl Relay {
    async fn new(resumable: bool, refuse: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/relay/conn1", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (cut, _) = broadcast::channel(4);
        let (log, cutter, room) = (Arc::clone(&asked), cut.clone(), Arc::new(Mutex::new(Room::default())));
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(Self::serve(tcp, Arc::clone(&log), cutter.subscribe(), Arc::clone(&room), resumable, refuse));
            }
        });
        Self { url, asked, cut }
    }

    async fn serve(tcp: TcpStream, log: Arc<Mutex<Vec<String>>>, mut cut: broadcast::Receiver<()>, room: Arc<Mutex<Room>>, resumable: bool, refuse: bool) {
        let mut role = String::new();
        let answer = |request: &tungstenite::handshake::server::Request, response| {
            let query = request.uri().query().unwrap_or_default().to_owned();
            role = if query.contains("role=host") { "host" } else { "guest" }.to_owned();
            log.lock().push(query);
            if refuse {
                return Err(http::Response::builder().status(403).body(None).unwrap());
            }
            Ok(response)
        };
        let Ok(socket) = async_tungstenite::tokio::accept_hdr_async(tcp, answer).await else {
            return;
        };
        let (tx, mut out) = tokio::sync::mpsc::unbounded_channel();
        {
            let mut room = room.lock();
            room.sides.insert(role.clone(), tx.clone());
            if room.sides.len() == 2 {
                for side in room.sides.values() {
                    let _ = side.send(Frame::text(if resumable { "paired v2" } else { "paired" }));
                }
                room.paired = true;
                for (from, early) in std::mem::take(&mut room.early) {
                    if from != role {
                        let _ = tx.send(early);
                    }
                }
            }
        }
        let (mut sink, mut stream) = socket.split();
        // Each way on its own, like the real one. In one loop a side that doesn't take anything in couldn't send either,
        // and with both directions full everyone would wait for everyone.
        let passes_on = async {
            while let Some(frame) = out.recv().await {
                let _ = sink.send(frame).await;
            }
        };
        let takes_in = async {
            loop {
                let Some(Ok(frame)) = stream.next().await else { break false };
                if frame.is_close() { break true }
                if frame.is_text() && !frame.to_text().is_ok_and(|t| t.starts_with("ack ") || t.starts_with("resume ")) { continue }
                let mut room = room.lock();
                let other = room.sides.iter().find(|(r, _)| **r != role).map(|(_, tx)| tx.clone());
                match other {
                    Some(other) => { let _ = other.send(frame); }
                    // who can resume sends it again once the other is back
                    None if room.paired || frame.is_text() => {}
                    None => room.early.push((role.clone(), frame)),
                }
            }
        };
        let normal = tokio::select! {
            _ = cut.recv() => false,
            () = passes_on => true,
            normal = takes_in => normal,
        };
        let mut room = room.lock();
        // it may have come back already
        if room.sides.get(&role).is_some_and(|side| side.same_channel(&tx)) {
            room.sides.remove(&role);
        }
        if normal {
            for other in room.sides.values() {
                let _ = other.send(Frame::Close(Some(tungstenite::protocol::CloseFrame { code: 1000.into(), reason: "".into() })));
            }
        }
    }

    fn side(&self, role: &str) -> String {
        format!("{}?role={role}&secret=s3cret", self.url)
    }
}

fn sockets() -> reqwest::Client {
    super::super::socket_client().unwrap()
}

/// Sends back what it gets
async fn echo_world() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (mut read, mut write) = socket.into_split();
                let _ = tokio::io::copy(&mut read, &mut write).await;
            });
        }
    });
    port
}

async fn game() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let game = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
    (game, listener.accept().await.unwrap().0)
}

fn traffic(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i * 31 + i / 7) as u8).collect()
}

async fn there_and_back(game: TcpStream, data: &[u8]) -> TcpStream {
    let (mut read, mut write) = game.into_split();
    let mut back = vec![0; data.len()];
    timeout(Duration::from_secs(30), async { tokio::try_join!(write.write_all(data), read.read_exact(&mut back)) }).await.unwrap().unwrap();
    assert!(back == data);
    read.reunite(write).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn carries_both_ways() {
    for resumable in [true, false] {
        let relay = Relay::new(resumable, false).await;
        let world = echo_world().await;
        let (mut game, accepted) = game().await;
        // the game talks before anything is connected
        game.write_all(b"hello").await.unwrap();
        let (guest_side, host_side) = (relay.side("guest"), relay.side("host"));
        let ours = sockets();
        let guest = tokio::spawn(async move { guest(&ours, &guest_side, &[], accepted).await });
        let host = tokio::spawn(async move { host(&sockets(), &host_side, world).await });
        let mut hello = [0; 5];
        timeout(Duration::from_secs(5), game.read_exact(&mut hello)).await.unwrap().unwrap();
        assert_eq!(&hello, b"hello");
        let game = there_and_back(game, &traffic(3 << 20)).await;
        assert!(relay.asked.lock().contains(&"role=guest&secret=s3cret&v=2".to_owned()));
        // both ends know when the game is over
        drop(game);
        assert_eq!(timeout(Duration::from_secs(10), guest).await.unwrap().unwrap(), Ok(()));
        assert_eq!(timeout(Duration::from_secs(10), host).await.unwrap().unwrap(), Ok(()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_lost_when_the_relay_drops() {
    let relay = Relay::new(true, false).await;
    let world = echo_world().await;
    let (game, accepted) = game().await;
    let (guest_side, host_side) = (relay.side("guest"), relay.side("host"));
    tokio::spawn(async move { guest(&sockets(), &guest_side, &[], accepted).await });
    tokio::spawn(async move { host(&sockets(), &host_side, world).await });
    let game = there_and_back(game, b"ready").await;
    let done = Arc::new(AtomicBool::new(false));
    let cuts = Arc::new(AtomicUsize::new(0));
    let cutting = tokio::spawn({
        let (done, cuts, cut) = (Arc::clone(&done), Arc::clone(&cuts), relay.cut.clone());
        async move {
            while !done.load(Ordering::Relaxed) && cuts.load(Ordering::Relaxed) < 4 {
                sleep(Duration::from_millis(40)).await;
                let _ = cut.send(());
                cuts.fetch_add(1, Ordering::Relaxed);
                sleep(Duration::from_millis(900)).await;
            }
        }
    });
    let mut game = game;
    for _ in 0..4 {
        game = there_and_back(game, &traffic(4 << 20)).await;
        sleep(Duration::from_millis(400)).await;
    }
    done.store(true, Ordering::Relaxed);
    cutting.await.unwrap();
    assert!(cuts.load(Ordering::Relaxed) >= 2);
    assert!(relay.asked.lock().len() > 4, "it connected anew");
}

/// A world that loads is more than a game takes at once, so there is always something half handed over when it drops.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_lost_when_the_game_is_slow() {
    let relay = Relay::new(true, false).await;
    let data = Arc::new(traffic(6 << 20));
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = world.local_addr().unwrap().port();
    let sent = Arc::clone(&data);
    tokio::spawn(async move {
        let (mut socket, _) = world.accept().await.unwrap();
        socket.write_all(&sent).await.unwrap();
        sleep(Duration::from_secs(60)).await;
    });
    let listener = TcpSocket::new_v4().unwrap();
    listener.set_send_buffer_size(8 * 1024).unwrap();
    listener.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = listener.listen(1).unwrap();
    let game = TcpSocket::new_v4().unwrap();
    game.set_recv_buffer_size(8 * 1024).unwrap();
    let mut game = game.connect(listener.local_addr().unwrap()).await.unwrap();
    let accepted = listener.accept().await.unwrap().0;
    let (guest_side, host_side) = (relay.side("guest"), relay.side("host"));
    tokio::spawn(async move { guest(&sockets(), &guest_side, &[], accepted).await });
    tokio::spawn(async move { host(&sockets(), &host_side, port).await });
    let cut = relay.cut.clone();
    let cutting = tokio::spawn(async move {
        for _ in 0..5 {
            sleep(Duration::from_millis(600)).await;
            let _ = cut.send(());
        }
    });
    let mut back = vec![0; data.len()];
    for (at, part) in back.chunks_mut(16 * 1024).enumerate() {
        timeout(Duration::from_secs(15), game.read_exact(part)).await.unwrap_or_else(|_| panic!("stuck at part {at}")).unwrap();
        assert!(*part == data[at * 16 * 1024..][..part.len()], "part {at} isn't what was sent");
        sleep(Duration::from_millis(8)).await;
    }
    cutting.await.unwrap();
    assert!(relay.asked.lock().len() > 4, "it connected anew");
}

/// After resuming, the other side can still get something from before the drop, and says so.
#[test]
fn what_arrived_late_is_not_sent_again() {
    let mut stream = Stream { going: true, sent: 300, ..Stream::default() };
    stream.kept.extend_from_slice(&traffic(300));
    let pipe = Pipe { stream: Mutex::new(stream), resumable: true, work: Notify::new(), room: Notify::new() };
    let is = |next: Option<Next>, from: u64, len: usize| matches!(next, Some(Next::Data(at, data)) if at == from && data == traffic(300)[from as usize..][..len]);
    {
        let mut stream = pipe.stream.lock();
        stream.confirmed_up_to(100);
        stream.sent = 100;
        stream.confirmed_up_to(250);
    }
    assert!(is(next_to_send(&pipe), 250, 50));
    assert!(next_to_send(&pipe).is_none());
    pipe.stream.lock().sent = 260;
    assert!(is(next_to_send(&pipe), 260, 40));
}

#[tokio::test]
async fn says_when_the_relay_refuses() {
    let relay = Relay::new(true, true).await;
    let (_game, accepted) = game().await;
    let err = guest(&sockets(), &relay.side("guest"), &[], accepted).await.unwrap_err();
    assert!(err.contains("403") && !err.contains("s3cret"), "{err}");
    // the guest hears about it, and the host needn't
    assert_eq!(host(&sockets(), &relay.side("host"), 1).await, Ok(()));
}

#[tokio::test]
async fn goes_straight_there_when_it_can() {
    let relay = Relay::new(true, false).await;
    let world = echo_world().await;
    let (game, accepted) = game().await;
    let side = relay.side("guest");
    let direct = vec![("127.0.0.1".to_owned(), 1), ("127.0.0.1".to_owned(), world)];
    tokio::spawn(async move { guest(&sockets(), &side, &direct, accepted).await });
    there_and_back(game, &traffic(1 << 20)).await;
    assert!(relay.asked.lock().is_empty());
}
