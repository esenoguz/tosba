use crate::{
    live,
    model::*,
    peer::{self, Peer, PeerEvent},
    screen, ui,
    wire::*,
};
use anyhow::{Result, anyhow, ensure};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{ClientConfig, RootCertStore},
};
use tokio_tungstenite::{WebSocketStream, client_async, tungstenite::Message};

pub(crate) type Socket = WebSocketStream<TlsStream<TcpStream>>;
const CHUNK: usize = 12_000;
const SPEAKING: u64 = 1 << 63;

#[derive(Clone, Copy, Default)]
struct Snapshot {
    ping: Option<Duration>,
    voice_received: u64,
    voice_expected: u64,
    up: f64,
    down: f64,
    routes: [usize; 3],
    seconds: u64,
}
static STATS: Mutex<Option<Snapshot>> = Mutex::new(None);

/// Application media bytes, excluding TLS, SCTP, ICE, and IP overhead.
pub fn stats() -> Vec<(String, String)> {
    let Some(s) = *STATS.lock().unwrap() else {
        return vec![("Durum".into(), "Bağlı değil".into())];
    };
    let [direct, turn, server] = s.routes;
    let loss = if s.voice_expected == 0 {
        "—".into()
    } else {
        let lost = s.voice_expected.saturating_sub(s.voice_received);
        format!("%{:.2}", 100.0 * lost as f64 / s.voice_expected as f64)
    };
    vec![
        (
            "Sunucu gecikmesi".into(),
            s.ping
                .map_or_else(|| "Ölçülüyor…".into(), |d| format!("{} ms", d.as_millis())),
        ),
        ("Gelen ses paket kaybı".into(), loss),
        ("Medya gönderimi".into(), format!("{:.1} kbit/sn", s.up)),
        ("Medya alımı".into(), format!("{:.1} kbit/sn", s.down)),
        (
            "Ses bağlantıları".into(),
            format!("P2P {direct} · TURN {turn} · WSS {server}"),
        ),
        (
            "Oturum süresi".into(),
            format!(
                "{:02}:{:02}:{:02}",
                s.seconds / 3600,
                s.seconds / 60 % 60,
                s.seconds % 60
            ),
        ),
    ]
}

/// Per sender, remember 128 sequence numbers so reordered packets repair
/// gaps but duplicates never mask losses. New subscriptions start fresh.
#[derive(Default)]
struct VoiceWindow {
    first: u64,
    high: u64,
    seen: u128,
}
impl VoiceWindow {
    fn record(&mut self, seq: u64, stats: &mut Snapshot) {
        if self.seen == 0 || seq.saturating_sub(self.high) > 4096 {
            self.first = seq;
            self.high = seq;
            self.seen = 1;
            stats.voice_expected += 1;
        } else if seq > self.high {
            let delta = seq - self.high;
            self.seen = self.seen.checked_shl(delta as u32).unwrap_or(0) | 1;
            stats.voice_expected += delta;
            self.high = seq;
        } else {
            if seq < self.first || self.high - seq >= 128 {
                return;
            }
            let bit = 1u128 << (self.high - seq);
            if self.seen & bit != 0 {
                return;
            }
            self.seen |= bit;
        }
        stats.voice_received += 1;
    }
}

struct Metrics {
    snapshot: Snapshot,
    started: Instant,
    sampled: Instant,
    nonce: u64,
    probing: Option<Instant>,
    sent: Arc<AtomicU64>,
    received: u64,
    voices: HashMap<u8, VoiceWindow>,
}
impl Metrics {
    fn new() -> Self {
        let now = Instant::now();
        *STATS.lock().unwrap() = Some(Snapshot::default());
        Self {
            snapshot: Snapshot::default(),
            started: now,
            sampled: now,
            nonce: 0,
            probing: None,
            sent: Default::default(),
            received: 0,
            voices: HashMap::new(),
        }
    }
    fn pong(&mut self, payload: &[u8]) {
        if payload == self.nonce.to_be_bytes() {
            if let Some(when) = self.probing.take() {
                self.snapshot.ping = Some(when.elapsed());
            }
        }
    }
    fn probe(&mut self) -> Option<Message> {
        if self
            .probing
            .is_some_and(|when| when.elapsed() < Duration::from_secs(9))
        {
            return None;
        }
        if self.probing.is_some() {
            self.snapshot.ping = None;
        }
        self.nonce += 1;
        self.probing = Some(Instant::now());
        Some(Message::Ping(self.nonce.to_be_bytes().to_vec().into()))
    }
}
impl Drop for Metrics {
    fn drop(&mut self) {
        *STATS.lock().unwrap() = None;
    }
}

pub(crate) async fn secure() -> Result<TlsStream<TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots.add(include_bytes!("server.der").to_vec().into())?;
    let config = ClientConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let stream = TcpStream::connect((HOST, PORT)).await?;
    stream.set_nodelay(true)?;
    let secure = TlsConnector::from(Arc::new(config))
        .connect("ses.internal".try_into()?, stream)
        .await?;
    Ok(secure)
}
async fn connect() -> Result<Socket> {
    let secure = secure().await?;
    Ok(client_async("wss://ses.internal/room", secure).await?.0)
}

struct Route {
    peer: Peer,
    session: u64,
    path: Option<VoicePath>,
}

#[derive(Default)]
struct Picture {
    sequence: u64,
    parts: Vec<Option<Vec<u8>>>,
}

impl Picture {
    fn accept(&mut self, seq: u64, packet: &[u8]) -> Option<Vec<u8>> {
        if packet.len() < 3 || packet.len() > CHUNK + 2 || seq < self.sequence {
            return None;
        }
        let index = packet[0] as usize;
        let count = packet[1] as usize;
        if index >= count || count > 400000usize.div_ceil(CHUNK) {
            return None;
        }
        if seq > self.sequence {
            self.sequence = seq;
            self.parts = vec![None; count];
        }
        if self.parts.len() != count {
            return None;
        }
        self.parts[index] = Some(packet[2..].to_vec());
        if self.parts.iter().any(Option::is_none) {
            return None;
        }
        Some(self.parts.drain(..).flatten().flatten().collect())
    }
}

struct Room {
    active: i64,
    switching: bool,
    server_only: bool,
    metrics: Metrics,
    id: u8,
    turn: (String, String),
    ui: mpsc::Sender<Event>,
    users: Vec<User>,
    peers: HashMap<u8, Route>,
    speakers: HashMap<u8, Instant>,
    mic: Option<live::Live>,
    capture: Option<screen::Capture>,
    window: Option<isize>,
    monitor: Option<screen::Monitor>,
    wants_share: bool,
    viewer: Option<screen::Viewer>,
    picture: Picture,
    audio_seq: u64,
    video_seq: u64,
    pending: Vec<Message>,
}

impl Room {
    fn sample(&mut self) {
        let m = &mut self.metrics;
        let now = Instant::now();
        let elapsed = now.duration_since(m.sampled).as_secs_f64();
        if elapsed < 1.0 {
            return;
        }
        m.sampled = now;
        let s = &mut m.snapshot;
        s.seconds = now.duration_since(m.started).as_secs();
        s.up = m.sent.swap(0, Ordering::Relaxed) as f64 * 0.008 / elapsed;
        s.down = m.received as f64 * 0.008 / elapsed;
        m.received = 0;
        s.routes = [0; 3];
        if self.users.iter().any(|u| u.id == self.id && u.voice) {
            for user in self.users.iter().filter(|u| u.id != self.id && u.voice) {
                match self.peers.get(&user.id).and_then(|p| p.path) {
                    Some(VoicePath::Direct) => s.routes[0] += 1,
                    Some(VoicePath::Turn) => s.routes[1] += 1,
                    Some(VoicePath::Checking) => {}
                    _ => s.routes[2] += 1,
                }
            }
        }
        *STATS.lock().unwrap() = Some(*s);
    }
    fn emit(&self, event: Event) {
        let _ = self.ui.send(event);
    }
    fn command(&mut self, request: Request) {
        self.pending.push(json(&request));
    }
    fn members(&self) {
        let in_voice = self.users.iter().any(|u| u.id == self.id && u.voice);
        self.emit(Event::Members(
            self.users
                .iter()
                .map(|u| Member {
                    path: (in_voice && u.voice && u.id != self.id).then(|| {
                        self.peers
                            .get(&u.id)
                            .and_then(|p| p.path)
                            .unwrap_or(VoicePath::Server)
                    }),
                    name: u.name.clone(),
                    voice: u.voice,
                    muted: u.muted,
                    sharing: u.sharing,
                    speaking: u.voice && !u.muted && self.speakers.contains_key(&u.id),
                })
                .collect(),
        ));
    }
    fn apply(&mut self, users: Vec<User>) {
        let Some(me) = users.iter().find(|u| u.id == self.id) else {
            return;
        };
        let watching = me.watching;
        let publishing = me.sharing && users.iter().any(|u| u.watching);
        self.metrics.voices.retain(|id, _| {
            me.voice
                && users.iter().any(|u| {
                    u.id == *id
                        && u.voice
                        && !u.muted
                        && self
                            .users
                            .iter()
                            .any(|old| old.id == *id && old.session == u.session)
                })
        });
        let wanted = |u: &User| {
            !self.server_only
                && u.id != self.id
                && ((me.voice && u.voice)
                    || (me.sharing && u.watching)
                    || (me.watching && u.sharing))
        };
        self.peers.retain(|id, link| {
            users
                .iter()
                .any(|u| u.id == *id && u.session == link.session && wanted(u))
        });
        for u in users.iter().filter(|u| wanted(u)) {
            self.peers.entry(u.id).or_insert_with(|| Route {
                session: u.session,
                path: None,
                peer: peer::start(
                    self.id < u.id,
                    HOST.into(),
                    self.turn.0.clone(),
                    self.turn.1.clone(),
                    self.metrics.sent.clone(),
                ),
            });
        }
        self.users = users;
        if !publishing || !self.wants_share {
            self.capture = None;
        } else if self.capture.is_none() {
            let capture = match (self.window, self.monitor.as_ref()) {
                (Some(hwnd), _) => screen::capture_window(hwnd),
                (_, Some(m)) => screen::capture_monitor(m.clone()),
                _ => screen::capture(),
            };
            match capture {
                Ok(c) => self.capture = Some(c),
                Err(e) => {
                    self.emit(Event::Status(e.to_string()));
                    self.command(Request::Share(false));
                }
            }
        }
        if !watching {
            self.viewer = None;
            self.picture = Picture::default();
        }
        self.emit(Event::Watching(watching));
        self.members();
    }

    fn change_space(&mut self, cmd: Request) {
        // End both directions of the old call before sending the switch.
        self.mic = None;
        self.peers.clear();
        self.speakers.clear();
        self.capture = None;
        self.window = None;
        self.monitor = None;
        self.viewer = None;
        self.picture = Picture::default();
        self.wants_share = false;
        self.pending.retain(|msg| !msg.is_binary());
        self.command(Request::Voice(false));
        self.command(Request::Share(false));
        self.command(Request::Watch(false));
        self.switching = true;
        self.command(cmd);
    }
    fn action(&mut self, action: Action) -> Result<()> {
        if self.switching {
            return Ok(());
        }
        match action {
            Action::CreateSpace(name) => {
                self.change_space(Request::CreateSpace(name));
                return Ok(());
            }
            Action::JoinSpace(code) => {
                self.change_space(Request::JoinSpace(code));
                return Ok(());
            }
            Action::SwitchSpace(id) => {
                self.change_space(Request::SwitchSpace(id));
                return Ok(());
            }
            _ => {}
        }
        let cmd = match action {
            Action::Photo(value) => Request::Photo(value),
            Action::Send(text) => Request::Chat(text),
            Action::Voice(on) => {
                self.mic = if on {
                    let mic = live::start()?;
                    let muted = self.users.iter().any(|u| u.id == self.id && u.muted);
                    mic.muted.store(muted, Ordering::Release);
                    Some(mic)
                } else {
                    None
                };
                Request::Voice(on)
            }
            Action::Mute(b) => {
                if let Some(mic) = &self.mic {
                    mic.muted.store(b, Ordering::Release);
                }
                Request::Mute(b)
            }
            Action::ShareWindow(hwnd) => {
                self.monitor = None;
                self.window = Some(hwnd);
                self.wants_share = true;
                Request::Share(true)
            }
            Action::ShareMonitor(m) => {
                self.window = None;
                self.monitor = Some(m);
                self.wants_share = true;
                Request::Share(true)
            }
            Action::Share(b) => {
                self.monitor = None;
                self.wants_share = b;
                self.window = None;
                if !b {
                    self.capture = None;
                }
                Request::Share(b)
            }
            Action::Watch(b) => {
                self.viewer = if b { Some(screen::view()?) } else { None };
                Request::Watch(b)
            }
            _ => return Ok(()),
        };
        self.command(cmd);
        Ok(())
    }

    fn spoke(&mut self, id: u8) {
        if self.speakers.insert(id, Instant::now()).is_none() {
            self.members();
        }
    }
    fn receive(&mut self, sender: u8, data: &[u8], direct: bool) {
        let Some((kind, _, seq, payload)) = unpack(data) else {
            return;
        };
        let Some(user) = self
            .users
            .iter()
            .find(|u| u.id == sender && sender != self.id)
        else {
            return;
        };
        self.metrics.received += data.len() as u64;
        if kind == VOICE && user.voice && !user.muted {
            if let Some(mic) = &self.mic {
                self.metrics
                    .voices
                    .entry(sender)
                    .or_default()
                    .record(seq & !SPEAKING, &mut self.metrics.snapshot);
                let _ =
                    mic.incoming
                        .try_send((user.name.clone(), seq & !SPEAKING, payload.to_vec()));
                if seq & SPEAKING != 0 {
                    self.spoke(sender);
                }
            }
        } else if kind == SCREEN && user.sharing {
            if let Some(view) = &self.viewer {
                let frame = if direct {
                    self.picture.accept(seq, payload)
                } else {
                    Some(payload.to_vec())
                };
                if let Some(frame) = frame {
                    let _ = view.frames.try_send(frame);
                }
            }
        }
    }

    fn transmit(&mut self, kind: u8, body: Vec<u8>, speaking: bool) {
        let mut seq = if kind == VOICE {
            self.audio_seq += 1;
            self.audio_seq
        } else {
            self.video_seq += 1;
            self.video_seq
        };
        if speaking {
            seq |= SPEAKING;
            self.spoke(self.id);
        }
        let multi = kind == SCREEN && self.users.iter().filter(|u| u.watching).count() > 1;
        let mut through_server = 0u16;
        for u in &self.users {
            if u.id == self.id || (kind == VOICE && !u.voice) || (kind == SCREEN && !u.watching) {
                continue;
            }
            if let Some(route) = self.peers.get(&u.id).filter(|p| p.path.is_some() && !multi) {
                if kind == VOICE {
                    if route
                        .peer
                        .outgoing
                        .try_send(media(kind, 0, seq, &body))
                        .is_ok()
                    {
                        continue;
                    }
                } else {
                    let count = body.len().div_ceil(CHUNK);
                    if route.peer.outgoing.capacity() >= count + 2 {
                        for (index, part) in body.chunks(CHUNK).enumerate() {
                            let mut packet = media(kind, 0, seq, &[index as u8, count as u8]);
                            packet.extend_from_slice(part);
                            let _ = route.peer.outgoing.try_send(packet);
                        }
                        continue;
                    }
                }
            }
            through_server |= 1 << u.id;
        }
        if through_server != 0 {
            self.pending
                .push(Message::binary(media(kind, through_server, seq, &body)));
        }
    }

    fn reply(&mut self, msg: Message) -> Result<()> {
        match msg {
            Message::Text(data) => match serde_json::from_str(&data)? {
                Reply::Update(json) => crate::upgrade::offer(json),
                Reply::Spaces { active, items } => {
                    self.switching = false;
                    self.active = active;
                    self.emit(Event::Spaces { active, items });
                }
                Reply::Notice(text) => self.emit(Event::Status(text)),
                _ if self.switching => {}
                Reply::Photos(p) => self.emit(Event::Photos(p)),
                Reply::Users(users) => self.apply(users),
                Reply::Chat(name, text) => self.emit(Event::Message { name, text }),
                Reply::Signal(id, s, value) => {
                    if let Some(route) = self.peers.get(&id).filter(|r| r.session == s) {
                        let _ = route.peer.signals.try_send(value);
                    }
                }

                _ => {}
            },
            Message::Binary(bytes) if !self.switching => {
                if let Some((_, id, _, _)) = unpack(&bytes) {
                    if id < 10 {
                        self.receive(id as u8, &bytes, false);
                    }
                }
            }
            Message::Pong(bytes) => self.metrics.pong(&bytes),
            Message::Close(_) => return Err(anyhow!("Bağlantı kapandı")),
            _ => {}
        }
        Ok(())
    }

    fn tick(&mut self) {
        let mut changed = false;
        let mut received = Vec::new();
        for (&id, route) in &mut self.peers {
            while let Ok(event) = route.peer.events.try_recv() {
                match event {
                    PeerEvent::Signal(value) => {
                        self.pending
                            .push(json(&Request::Signal(id, route.session, value)))
                    }
                    PeerEvent::Open(path) => {
                        route.path = Some(path);
                        changed = true;
                    }
                    PeerEvent::Closed => {
                        route.path = None;
                        changed = true;
                    }
                    PeerEvent::Data(packet) => received.push((id, packet)),
                }
            }
        }
        for (id, data) in received {
            self.receive(id, &data, true);
        }
        let mut changes = Vec::new();
        if let Some(mic) = &self.mic {
            if let Ok(reason) = mic.errors.try_recv() {
                changes.push((Action::Voice(false), reason));
            }
            let muted = mic.muted.load(Ordering::Acquire);
            let packets: Vec<_> = mic.outgoing.try_iter().collect();
            if !muted {
                for (speaking, packet) in packets {
                    self.transmit(VOICE, packet, speaking);
                }
            }
        }
        if let Some(cap) = &self.capture {
            if let Ok(reason) = cap.errors.try_recv() {
                changes.push((Action::Share(false), reason));
            }
            if let Ok(frame) = cap.frames.try_recv() {
                self.transmit(SCREEN, frame, false);
            }
        }
        if let Some(view) = &self.viewer {
            if let Ok(reason) = view.errors.try_recv() {
                changes.push((Action::Watch(false), reason));
            }
        }
        for (action, reason) in changes {
            let _ = self.action(action);
            self.emit(Event::Status(reason));
        }
        let before = self.speakers.len();
        self.speakers
            .retain(|_, at| at.elapsed() < Duration::from_millis(300));
        if changed || before != self.speakers.len() {
            self.members();
        }
    }
}

type LoggedIn = (Socket, u8, String, String);

#[derive(Debug)]
struct LoginDenied(String);
impl std::fmt::Display for LoginDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for LoginDenied {}

#[cfg(test)]
pub(crate) fn test_prefix() -> String {
    let prefix = format!("SesRegTest{:08x}", rand::random::<u32>());
    eprintln!("Geçici test hesapları: {prefix}*");
    prefix
}

#[cfg(test)]
pub(crate) async fn register_test(name: &str) -> Result<LoggedIn> {
    authenticate(Request::Account {
        name: name.to_owned(),
        password: format!("{:032x}aA7!", rand::random::<u128>()),
        register: true,
        rename: None,
    })
    .await
    .map(|(session, _)| session)
}

async fn authenticate(request: Request) -> Result<(LoggedIn, String)> {
    let mut socket = connect().await?;
    socket.send(json(&request)).await?;
    let msg = socket
        .next()
        .await
        .ok_or_else(|| anyhow!("Sunucu bağlantıyı kapattı"))??;
    match serde_json::from_str(msg.to_text()?)? {
        Reply::Welcome {
            name,
            id,
            turn_user,
            turn_pass,
        } => Ok(((socket, id, turn_user, turn_pass), name)),
        Reply::Notice(reason) => Err(LoginDenied(reason).into()),
        _ => Err(anyhow!("Beklenmeyen giriş yanıtı")),
    }
}

// Keep the last confirmed credential name until the server accepts a rename.
// Registration is a one-shot action. Reconnects always authenticate normally.
struct Credentials {
    name: String,
    password: String,
    register: bool,
    rename: Option<String>,
}
impl Credentials {
    fn request_rename(&mut self, next: &str) {
        let next = next.trim();
        self.rename = (!next.is_empty() && next != self.name).then(|| next.to_owned());
    }
    async fn sign_in(&mut self) -> Result<LoggedIn> {
        let (session, canonical) = authenticate(Request::Account {
            name: self.name.clone(),
            password: self.password.clone(),
            register: self.register,
            rename: self.rename.clone(),
        })
        .await?;
        self.register = false;
        self.rename = None;
        self.name = canonical;
        Ok(session)
    }
}

struct App {
    active: i64,
    commands: mpsc::Receiver<Action>,
    ui: mpsc::Sender<Event>,
    muted: bool,
    voice: bool,
}

enum SessionExit {
    Quit,
    Reconnect(String),
}

impl App {
    async fn session(
        &mut self,
        credentials: &mut Credentials,
        connected: &mut bool,
        restored: bool,
    ) -> Result<SessionExit> {
        let (mut socket, id, user, pass) =
            timeout(Duration::from_secs(12), credentials.sign_in()).await??;
        *connected = true;
        let mut room = Room {
            active: 1,
            switching: false,
            server_only: crate::settings::get().server_only,
            metrics: Metrics::new(),
            id,
            turn: (user, pass),
            ui: self.ui.clone(),
            users: Vec::new(),
            peers: HashMap::new(),
            speakers: HashMap::new(),
            mic: None,
            capture: None,
            window: None,
            monitor: None,
            wants_share: false,
            viewer: None,
            picture: Picture::default(),
            audio_seq: 0,
            video_seq: 0,
            pending: Vec::new(),
        };
        room.emit(Event::Connected(credentials.name.clone()));
        room.emit(Event::Status(
            if restored {
                "Yeni adla bağlanılamadı. Önceki adınla devam ediyorsun."
            } else {
                "Bağlandı"
            }
            .into(),
        ));
        room.command(Request::Spaces);
        // Never reconnect an interrupted private microphone to the public room.
        let mut restore = (self.active > 1).then_some(self.active);
        if restore.is_some() {
            self.voice = false;
        }
        if self.muted {
            room.command(Request::Mute(true));
        }
        if self.voice {
            match live::start() {
                Ok(mic) => {
                    mic.muted.store(self.muted, Ordering::Release);
                    room.mic = Some(mic);
                    room.command(Request::Voice(true));
                }
                Err(e) => {
                    self.voice = false;
                    room.emit(Event::Status(e.to_string()));
                }
            }
        }
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut updates = tokio::time::interval(Duration::from_secs(3600));
        updates.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut ping = tokio::time::interval(Duration::from_secs(3));
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last = Instant::now();
        loop {
            tokio::select! {
                _=updates.tick()=>room.command(Request::CheckUpdate),
                _=ping.tick()=>{
                    if let Some(probe)=room.metrics.probe(){
                        timeout(Duration::from_secs(4),socket.send(probe)).await??;
                    }
                }
                packet=socket.next()=>{
                    last=Instant::now();
                    let packet=packet.ok_or_else(||anyhow!("Sunucu bağlantısı kapandı"))??;
                    if let Some(target)=restore {
                        if let Message::Text(text)=&packet {
                            if matches!(serde_json::from_str::<Reply>(text),Ok(Reply::Spaces{..})) {
                                restore=None;
                                room.change_space(Request::SwitchSpace(target));
                            }
                        }
                        continue;
                    }
                    room.reply(packet)?;
                    self.active=room.active;
                }
                _=tick.tick()=>{
                    ensure!(last.elapsed()<Duration::from_secs(30),"Bağlantı zaman aşımı");
                    while let Ok(action)=self.commands.try_recv(){
                        if matches!(action,Action::Quit){return Ok(SessionExit::Quit)}
                        if let Action::Reconnect(next)=action {
                            for pending in room.pending.drain(..).filter(|p|p.is_text()){
                                timeout(Duration::from_secs(4),socket.send(pending)).await??;
                            }
                            let _=timeout(Duration::from_secs(1),socket.close(None)).await;
                            return Ok(SessionExit::Reconnect(next));
                        }
                        if restore.is_some(){continue;}
                        if let Action::Mute(value)=action {self.muted=value;}
                        if let Err(e)=room.action(action){room.emit(Event::Status(e.to_string()));}
                    }
                    room.tick();
                    room.sample();
                    self.voice=room.mic.is_some();
                    if !room.pending.is_empty(){
                        timeout(Duration::from_secs(4),async {
                            let mut sent=0;
                            for message in room.pending.drain(..){
                                if message.is_binary() {sent+=message.len() as u64;}
                                socket.feed(message).await?;
                            }
                            socket.flush().await?;
                            room.metrics.sent.fetch_add(sent,Ordering::Relaxed);
                            Ok::<(),tokio_tungstenite::tungstenite::Error>(())
                        }).await??;
                    }
                }
            }
        }
    }

    async fn serve(mut self) {
        while let Ok(action) = self.commands.recv() {
            let Action::Login {
                name,
                password,
                register,
            } = action
            else {
                if matches!(action, Action::Quit) {
                    return;
                }
                continue;
            };
            self.active = 1;
            let mut credentials = Credentials {
                name: name.trim().to_owned(),
                password,
                register,
                rename: None,
            };
            let mut restored = false;
            let mut retries = 0;
            loop {
                let mut joined = false;
                let err = match self.session(&mut credentials, &mut joined, restored).await {
                    Ok(SessionExit::Quit) => return,
                    Ok(SessionExit::Reconnect(next)) => {
                        restored = false;
                        credentials.request_rename(&next);
                        retries = 1;
                        let _ = self.ui.send(Event::Status("Yeniden bağlanıyor…".into()));
                        continue;
                    }
                    Err(err) => err,
                };
                if joined {
                    retries = 0;
                    restored = false;
                } else if credentials.rename.take().is_some() {
                    restored = true;
                    continue;
                }
                if (!joined && retries == 0) || retries >= 5 {
                    let _ = self.ui.send(Event::Disconnected(format!("{err}")));
                    self.voice = false;
                    break;
                }
                let _ = self.ui.send(Event::Status("Yeniden bağlanıyor…".into()));
                retries += 1;
                tokio::time::sleep(Duration::from_secs(2)).await;
                while let Ok(command) = self.commands.try_recv() {
                    match command {
                        Action::Quit => return,
                        Action::Mute(muted) => self.muted = muted,
                        Action::Voice(false) => self.voice = false,
                        Action::Reconnect(next) => {
                            credentials.request_rename(&next);
                            restored = false;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

pub fn run() -> Result<()> {
    let (actions, commands) = mpsc::channel();
    let (ui, events) = mpsc::channel();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    std::thread::spawn(move || {
        runtime.block_on(
            App {
                active: 1,
                commands,
                ui,
                muted: false,
                voice: false,
            }
            .serve(),
        )
    });
    ui::run(Bridge { actions, events })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "Registers and renames a disposable account on the SES test host"]
    async fn account_registration() -> Result<()> {
        async fn accepted(credentials: &mut Credentials) -> Result<()> {
            let (mut socket, _, _, _) =
                timeout(Duration::from_secs(15), credentials.sign_in()).await??;
            socket.close(None).await?;
            drop(socket);
            tokio::time::sleep(Duration::from_millis(250)).await;
            Ok(())
        }
        async fn denied(credentials: &mut Credentials) -> Result<()> {
            match timeout(Duration::from_secs(15), credentials.sign_in()).await? {
                Err(error) if error.is::<LoginDenied>() => Ok(()),
                Err(error) => Err(error),
                Ok(_) => Err(anyhow!("Geçersiz hesap isteği kabul edildi")),
            }
        }
        let prefix = test_prefix();
        let original = format!("{prefix}A");
        let renamed = format!("{prefix}B");
        let password = format!(" aA7!{:032x} ", rand::random::<u128>());
        let mut account = Credentials {
            name: original.clone(),
            password: password.clone(),
            register: true,
            rename: None,
        };
        accepted(&mut account).await?;
        ensure!(!account.register, "Kayıt bayrağı sıfırlanmadı");
        // Auth failures count only when explicitly rejected by the server.
        account.register = true;
        denied(&mut account).await?;
        account.register = false;
        account.password = password.trim().to_owned();
        denied(&mut account).await?;
        account.password = password;
        accepted(&mut account).await?;
        account.request_rename(&renamed);
        accepted(&mut account).await?;
        ensure!(
            account.name == renamed && account.rename.is_none(),
            "Yeni ad saklanmadı"
        );
        account.name = original;
        denied(&mut account).await?;
        account.name = renamed;
        accepted(&mut account).await?;
        Ok(())
    }

    #[test]
    fn voice_loss_handles_duplicate_late_and_reordered_packets() {
        let mut total = Snapshot::default();
        let mut window = VoiceWindow::default();
        for seq in [100, 101, 104, 103, 103, 100, 98] {
            window.record(seq, &mut total);
        }
        assert_eq!((total.voice_received, total.voice_expected), (4, 5));
        window.record(102, &mut total);
        assert_eq!((total.voice_received, total.voice_expected), (5, 5));
        window.record(300, &mut total);
        window.record(105, &mut total); // outside the reorder window
        assert_eq!((total.voice_received, total.voice_expected), (6, 201));
        window.record(u64::MAX >> 1, &mut total); // discontinuity
        assert_eq!((total.voice_received, total.voice_expected), (7, 202));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "Registers ten accounts and uses all slots on an idle test server"]
    async fn ten_participants() -> Result<()> {
        let prefix = test_prefix();
        let mut peers = Vec::new();
        for index in 0..10 {
            let (mut socket, id, _, _) = register_test(&format!("{prefix}{index}")).await?;
            socket.send(json(&Request::Voice(true))).await?;
            if index == 0 {
                socket.send(json(&Request::Share(true))).await?;
                loop {
                    let msg = next_data(&mut socket).await?;
                    if let Reply::Users(users) = serde_json::from_str(msg.to_text()?)? {
                        if users.iter().any(|u| u.sharing) {
                            break;
                        }
                    }
                }
            } else {
                socket.send(json(&Request::Watch(true))).await?;
            }
            peers.push((id, socket));
        }
        ensure!(peers.len() == 10, "10 oturum gerekli");
        let broadcaster = peers[0].0;
        let mut jobs = Vec::new();
        let ready = Arc::new(tokio::sync::Barrier::new(10));
        for (id, mut socket) in peers {
            let ready = ready.clone();
            jobs.push(tokio::spawn(async move{
                ready.wait().await;
                let mut timer=tokio::time::interval(Duration::from_millis(20));
                let mut count=0;
                let mut audio=0;
                let mut video=0;
                while count < 850 {
                    tokio::select!{
                        _=timer.tick()=>{
                            if count<750 {
                                socket.send(Message::binary(media(VOICE,1023,count,&[0;80]))).await?;
                                if id==broadcaster && count%5==0{
                                    socket.send(Message::binary(media(SCREEN,1023,count,&[0;25000]))).await?;
                                }
                            }
                            count+=1;
                        }
                        frame=socket.next()=>{
                            let msg=frame.ok_or_else(||anyhow!("Kapandı"))??;
                            if let Message::Binary(data)=msg{
                                let (kind,source,_,_)=unpack(&data).ok_or_else(||anyhow!("Paket"))?;
                                ensure!(source!=u16::from(id),"Ses döngüsü");
                                if kind==VOICE {audio+=1;} else {video+=1;}
                            }
                        }
                    }
                }
                let _=socket.close(None).await;
                Ok::<_,anyhow::Error>((audio,video))
            }));
        }
        let (mut audio, mut video) = (0, 0);
        for job in jobs {
            let (a, v) = job.await??;
            audio += a;
            video += v;
        }
        println!("10 istemci, 15 sn, ses {audio}/67500, görüntü {video}/1350");
        ensure!(audio >= 66825 && video >= 1282, "Aktarım hedef altında");
        Ok(())
    }

    async fn next_data(socket: &mut Socket) -> Result<Message> {
        loop {
            let msg = timeout(Duration::from_secs(5), socket.next())
                .await?
                .ok_or_else(|| anyhow!("EOF"))??;
            if msg.is_text() || msg.is_binary() {
                return Ok(msg);
            }
        }
    }

    #[tokio::test]
    #[ignore = "Registers two accounts on the SES test host"]
    async fn oracle_relay() -> Result<()> {
        let prefix = test_prefix();
        let first = format!("{prefix}A");
        let (mut a, aid, _, _) = register_test(&first).await?;
        let (mut b, bid, _, _) = register_test(&format!("{prefix}B")).await?;
        let mut metrics = Metrics::new();
        a.send(metrics.probe().unwrap()).await?;
        timeout(Duration::from_secs(6), async {
            while metrics.snapshot.ping.is_none() {
                if let Message::Pong(payload) = a.next().await.ok_or_else(|| anyhow!("EOF"))?? {
                    metrics.pong(&payload);
                }
            }
            Ok::<(), anyhow::Error>(())
        })
        .await??;
        if let Ok(marker) = std::env::var("SES_TEST_MESSAGE") {
            a.send(json(&Request::Chat(marker.clone()))).await?;
            loop {
                let msg = next_data(&mut b).await?;
                if let Reply::Chat(name, body) = serde_json::from_str(msg.to_text()?)? {
                    if name == first && body == marker {
                        break;
                    }
                }
            }
        }
        a.send(json(&Request::Voice(true))).await?;
        b.send(json(&Request::Voice(true))).await?;
        loop {
            let msg = next_data(&mut a).await?;
            if let Reply::Users(users) = serde_json::from_str(msg.to_text()?)? {
                if users.iter().filter(|u| u.voice).count() == 2 {
                    break;
                }
            }
        }
        for (kind, size) in [(VOICE, 80usize), (SCREEN, 28_000)] {
            if kind == SCREEN {
                a.send(json(&Request::Share(true))).await?;
                loop {
                    let msg = next_data(&mut b).await?;
                    if let Reply::Users(users) = serde_json::from_str(msg.to_text()?)? {
                        if users.iter().any(|u| u.sharing) {
                            break;
                        }
                    }
                }
                b.send(json(&Request::Watch(true))).await?;
                loop {
                    let msg = next_data(&mut a).await?;
                    if let Reply::Users(users) = serde_json::from_str(msg.to_text()?)? {
                        if users.iter().any(|u| u.watching) {
                            break;
                        }
                    }
                }
            }
            let data = vec![23; size];
            a.send(Message::binary(media(kind, 1 << bid, 17, &data)))
                .await?;
            loop {
                let msg = next_data(&mut b).await?;
                if let Message::Binary(buf) = msg {
                    ensure!(
                        unpack(&buf) == Some((kind, aid as u16, 17, data.as_slice())),
                        "relay mismatch"
                    );
                    break;
                }
            }
        }
        a.close(None).await?;
        b.close(None).await?;
        Ok(())
    }
}

#[cfg(test)]
mod spaces_test;
