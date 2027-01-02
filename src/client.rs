use crate::{
    live,
    model::*,
    peer::{self, Peer, PeerEvent},
    screen, ui,
    wire::*,
};
use anyhow::{Context,Result, anyhow, ensure};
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

mod control;
mod files;
use files::Transfer;

pub(crate) type Socket = WebSocketStream<TlsStream<TcpStream>>;
const CHUNK: usize = 12_000;
const SPEAKING: u64 = 1 << 63;
// The microphone gate already keeps syllables connected for 220 ms. Allow
// a few more 20 ms packets here solely for jitter or a lost packet.
const SPEECH_GRACE: Duration = Duration::from_millis(100);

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
pub(crate) async fn check_update()->Result<String>{
    let mut socket=connect().await?;
    socket.send(json(&Request::CheckUpdate)).await?;
    let msg=socket.next().await.context("Güncelleme bağlantısı kapandı")??;
    ensure!(msg.len()<=16384,"Güncelleme yanıtı çok büyük");
    match serde_json::from_str(msg.to_text()?)?{
        Reply::Update(json)=>Ok(json),
        _=>anyhow::bail!("Güncelleme bilgisi alınamadı"),
    }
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

enum TextChange {
    Open(i64),
    Create,
    Metadata,
}

struct Browsing {
    space: i64,
    role: Role,
    channel: String,
    chat: Vec<Member>,
}
struct Room {
    browsing: Option<Browsing>,
    remote: Option<control::Session>,
    active: i64,
    role: Role,
    transfer: Option<Transfer>,
    switching: bool,
    text_channel: i64,
    text_pending: std::collections::VecDeque<TextChange>,
    in_dm: bool,
    voice_pending: std::collections::VecDeque<i64>,
    deafened: bool,
    requested_muted: bool,
    server_only: bool,
    metrics: Metrics,
    id: u8,
    turn: (String, String),
    ui: mpsc::Sender<Event>,
    users: Vec<User>,
    peers: HashMap<u8, Route>,
    speakers: HashMap<u8, Instant>,
    last_expression: Option<(u8, Instant)>,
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
    fn new(id: u8, turn: (String, String), ui: mpsc::Sender<Event>, server_only: bool) -> Self {
        Self {
            remote: None,
            active: 1,
            role: Role::Member,
            transfer: None,
            browsing: None,
            switching: false,
            text_channel: 0,
            text_pending: Default::default(),
            in_dm: false,
            voice_pending: Default::default(),
            deafened: false,
            requested_muted: false,
            server_only,
            metrics: Metrics::new(),
            id,
            turn,
            ui,
            users: Vec::new(),
            peers: HashMap::new(),
            speakers: HashMap::new(),
            last_expression: None,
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
        }
    }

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
        let media = self.member_list(&self.users);
        if let Some(b) = &self.browsing {
            self.emit(Event::Browsing {
                space: b.space,
                channel: b.channel.clone(),
                chat: b.chat.clone(),
                media,
            })
        } else {
            self.emit(Event::Members(media))
        }
    }
    fn media_role(&self) -> Role {
        self.browsing.as_ref().map_or(self.role, |b| b.role)
    }
    fn member_list(&self, users: &[User]) -> Vec<Member> {
        let in_voice = users.iter().any(|u| u.id == self.id && u.voice);
        users
            .iter()
            .map(|u| Member {
                path: (in_voice && u.voice && u.id != self.id).then(|| {
                    self.peers
                        .get(&u.id)
                        .and_then(|p| p.path)
                        .unwrap_or(VoicePath::Server)
                }),
                name: u.name.clone(),
                skin: u.skin,
                presence: u.presence,
                seat: (u.id, u.session),
                server_muted: u.server_muted,
                deafened: u.id == self.id && self.deafened,
                protected: u.protected,
                voice_rights: u.voice_rights,
                watcher: (u.voice
                    && u.watching
                    && u.assistance == Some(true)
                    && self.monitor.is_some()
                    && self.capture.is_some())
                .then_some((u.id, u.session)),
                voice_since: u.voice_since,
                voice: u.voice,
                voice_channel: u.voice_channel,
                muted: u.muted || (u.id == self.id && self.deafened),
                sharing: u.sharing,
                speaking: in_voice && u.voice && !u.muted && self.speakers.contains_key(&u.id),
            })
            .collect()
    }
    fn apply(&mut self, users: Vec<User>) {
        let Some(me) = users.iter().find(|u| u.id == self.id) else {
            return;
        };
        if let Some(mic) = &self.mic {
            mic.muted.store(
                self.requested_muted || self.deafened || me.server_muted,
                Ordering::Release,
            );
        }
        if self.voice_pending.is_empty()
            && self
                .users
                .iter()
                .any(|u| u.id == self.id && u.voice && u.voice_channel != me.voice_channel)
        {
            let mic = self.mic.take();
            if let Some(m) = &mic {
                for _ in m.outgoing.try_iter() {}
            }
            self.stop_media();
            if me.voice {
                self.mic = mic;
            }
        }
        if me.assistance == Some(false) && (me.sharing || me.watching) {
            self.command(Request::AssistanceReady);
        }
        if self.users.iter().any(|old| {
            old.id == self.id
                && (old.session != me.session || old.voice_channel != me.voice_channel)
        }) {
            self.peers.clear();
            self.metrics.voices.clear();
            self.speakers.clear();
            self.last_expression = None;
        }
        // Only the dedicated acknowledgement may resume media. Roster
        // broadcasts can race a switch and still describe the previous room.
        if !self.voice_pending.is_empty() {
            self.users = users;
            return;
        }
        if !me.sharing && self.wants_share && self.media_role() == Role::ReadOnly {
            self.stop_media();
        }
        let watching = me.watching;
        let publishing = me.sharing && users.iter().any(|u| u.watching);
        let still_active = |id: &u8| {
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
        };
        self.metrics.voices.retain(|id, _| still_active(id));
        // Seats are recycled. Never carry activity across mute/unmute,
        // leaving voice or a different session reusing the same seat.
        self.speakers.retain(|id, _| still_active(id));
        let media_role = self.media_role();
        let wanted = |u: &User| {
            !self.server_only
                && media_role != Role::ReadOnly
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
        self.control_tick();
        self.members();
    }

    fn stop_media(&mut self) {
        self.end_control();
        self.mic = None;
        self.peers.clear();
        self.metrics.voices.clear();
        self.speakers.clear();
        self.last_expression = None;
        self.capture = None;
        self.window = None;
        self.monitor = None;
        self.viewer = None;
        self.picture = Picture::default();
        self.wants_share = false;
        self.pending.retain(|msg| !msg.is_binary());
        self.command(Request::Share(false));
        self.command(Request::Watch(false));
        self.emit(Event::Watching(false));
    }

    fn change_space(&mut self, cmd: Request) {
        // Chat navigation must not revoke the independent media session.
        self.text_pending.clear();
        self.switching = true;
        self.command(cmd);
    }

    fn change_voice(&mut self, target: i64, command: Request) {
        if target >= 0
            && self.browsing.is_none()
            && self.mic.is_some()
            && self.voice_pending.is_empty()
            && self
                .users
                .iter()
                .any(|u| u.id == self.id && u.voice_channel == target)
        {
            return;
        }
        self.stop_media();
        self.voice_pending.push_back(target);
        self.command(command);
    }

    fn voice_ready(&mut self, active: i64) -> Result<()> {
        let Some(target) = self.voice_pending.pop_front() else {
            return Ok(());
        };
        if !self.voice_pending.is_empty() {
            return Ok(());
        }
        let me = self
            .users
            .iter()
            .find(|m| m.id == self.id)
            .ok_or_else(|| anyhow!("Ses üyeliği doğrulanamadı."))?;
        if self.browsing.is_some()
            || active != target
            || me.voice_channel != target
            || me.voice != (target >= 0)
        {
            // Never re-open the microphone in an old or rejected channel.
            if active >= 0 {
                self.change_voice(-1, Request::Voice(false));
            } else {
                self.members();
            }
            return Ok(());
        }
        if active >= 0 {
            match live::start() {
                Ok(mic) => {
                    mic.muted.store(
                        self.requested_muted || self.deafened || me.server_muted,
                        Ordering::Release,
                    );
                    self.mic = Some(mic);
                }
                Err(e) => {
                    self.change_voice(-1, Request::Voice(false));
                    self.emit(Event::Status(e.to_string()));
                    return Ok(());
                }
            }
        }
        self.apply(self.users.clone());
        Ok(())
    }
    fn action(&mut self, action: Action) -> Result<()> {
        if let Action::OfferControl(id, session, permit) = action {
            return self.offer_control(id, session, permit);
        }
        if matches!(
            action,
            Action::Share(_) | Action::Watch(_) | Action::ShareMonitor(_) | Action::ShareWindow(_)
        ) {
            self.end_control()
        }
        if self.switching {
            return Ok(());
        }
        if (self.role == Role::ReadOnly
            && matches!(
                &action,
                Action::Send(_)
                    | Action::Upload { peer: None, .. }
                    | Action::Voice(true)
                    | Action::VoiceChannel(_)
            ))
            || (self.media_role() == Role::ReadOnly
                && matches!(
                    &action,
                    Action::Share(true) | Action::ShareWindow(_) | Action::ShareMonitor(_)
                ))
        {
            return Err(anyhow!("Bu sunucuda yalnızca okuma iznin var."));
        }
        match action {
            Action::CreateSpace(name) => {
                self.change_space(Request::CreateAndBrowse(name));
                return Ok(());
            }
            Action::SwitchSpace(id) => {
                self.change_space(Request::Browse(id));
                return Ok(());
            }
            _ => {}
        }
        let cmd = match action {
            Action::Game(c) => Request::Game(c),
            Action::SetPresence(value) => Request::SetPresence(value),
            Action::Moderate(i, t, op) => Request::Moderate(i, t, op),
            Action::SetVoiceRight(space, role, b, on) => Request::SetVoiceRight(space, role, b, on),
            Action::Admin => Request::Admin,
            Action::RenameSpace(name) => Request::RenameSpace(name),
            Action::SetRole { name, role } => Request::SetRole { name, role },
            Action::Delete(id) => Request::Delete(id),
            Action::Upload {
                source,
                peer,
                space,
                channel,
            } => {
                ensure!(self.transfer.is_none(), "Başka bir dosya aktarımı sürüyor.");
                ensure!(
                    if let Some(name) = &peer {
                        self.in_dm && !name.trim().is_empty()
                    } else {
                        !self.in_dm
                            && self.text_pending.is_empty()
                            && self.active == space
                            && self.text_channel == channel
                    },
                    "Gönderilecek sohbet değişti. Dosyayı yeniden seç."
                );
                let (transfer, request) = match source {
                    crate::model::UploadSource::File(path) => {
                        Transfer::upload(path, peer, space, channel)?
                    }
                    crate::model::UploadSource::Image(bytes) => {
                        Transfer::image(bytes, peer, space, channel)?
                    }
                };
                self.transfer = Some(transfer);
                self.emit(Event::Status("Dosya gönderiliyor…".into()));
                request
            }
            Action::Download { id, size, path } => {
                ensure!(self.transfer.is_none(), "Başka bir dosya aktarımı sürüyor.");
                let (transfer, request) = Transfer::download(path, id, size)?;
                self.transfer = Some(transfer);
                self.emit(Event::Status("Dosya indiriliyor…".into()));
                request
            }
            Action::Photo(value) => Request::Photo(value),
            Action::Personality(v) => Request::Theatre(v),
            Action::Skin(value) => Request::Skin(value),
            Action::AddMember(name) => Request::AddMember(name),
            Action::CreateChannel { name, voice } => {
                self.text_pending.push_back(if voice {
                    TextChange::Metadata
                } else {
                    TextChange::Create
                });
                Request::CreateChannel { name, voice }
            }
            Action::OpenText(id) => {
                self.text_pending.push_back(TextChange::Open(id));
                self.in_dm = false;
                Request::OpenText(id)
            }
            Action::Inbox => {
                self.in_dm = true;
                Request::Inbox
            }
            Action::OpenDm(peer) => {
                self.in_dm = true;
                Request::OpenDm(peer)
            }
            Action::Direct { to, text } => Request::Direct { to, text },
            Action::Send(text) => {
                ensure!(
                    !self.in_dm && self.text_pending.is_empty(),
                    "Göndermeden önce metin kanalını aç."
                );
                Request::Chat(text)
            }
            Action::VoiceChannel(id) => {
                ensure!(id >= 0, "Geçersiz ses kanalı.");
                self.change_voice(id, Request::VoiceChannel(id));
                return Ok(());
            }
            Action::Voice(on) => {
                self.change_voice(if on { 0 } else { -1 }, Request::Voice(on));
                return Ok(());
            }
            Action::Mute(_) | Action::Deafen(_) => {
                match action {
                    Action::Mute(b) => self.requested_muted = b,
                    Action::Deafen(b) => {
                        self.deafened = b;
                        self.command(Request::GestureFx(if b { 42 } else { 45 }));
                    }
                    _ => unreachable!(),
                }
                let b = self.requested_muted || self.deafened;
                let blocked = self.users.iter().any(|u| u.id == self.id && u.server_muted);
                if let Some(mic) = &self.mic {
                    mic.muted.store(b || blocked, Ordering::Release);
                }
                if b && self.speakers.remove(&self.id).is_some() {
                    self.members();
                }
                Request::Mute(b)
            }
            Action::ShareWindow(_)
            | Action::ShareMonitor(_)
            | Action::Share(true)
            | Action::Watch(true)
                if !self.voice_pending.is_empty() =>
            {
                return Err(anyhow!("Ses kanalı değişiyor."));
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

    fn note_voice(&mut self, id: u8, seq: u64) {
        if seq & SPEAKING != 0 && self.speakers.insert(id, Instant::now()).is_none() {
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
        if kind == VOICE && !self.deafened && user.voice && !user.muted {
            if let Some(mic) = &self.mic {
                self.metrics
                    .voices
                    .entry(sender)
                    .or_default()
                    .record(seq & !SPEAKING, &mut self.metrics.snapshot);
                let _ =
                    mic.incoming
                        .try_send((user.name.clone(), seq & !SPEAKING, payload.to_vec()));
                self.note_voice(sender, seq);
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
        if kind == VOICE && speaking {
            seq |= SPEAKING;
            // Drive the local avatar from the same gate as remote avatars,
            // independent of whether there is another listener yet.
            self.note_voice(self.id, seq);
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

    fn transfer_failed(&mut self, error: anyhow::Error) {
        if let Some(cancel) = self.transfer.take().and_then(|transfer| transfer.cancel()) {
            self.command(cancel);
        }
        self.emit(Event::Status(format!("Dosya aktarımı durdu. {error}")));
    }

    fn accept_file(&mut self, id: i64, offset: u64, data: Option<String>) {
        let Some(transfer) = self.transfer.as_mut() else {
            if offset == 0 && data.is_none() {
                self.command(Request::Cancel(id));
            }
            return;
        };
        match transfer.accept(id, offset, data) {
            Ok(done) => {
                let progress = transfer.progress();
                if done {
                    self.transfer = None;
                }
                if let Some(status) = progress {
                    self.emit(Event::Status(status));
                }
            }
            Err(error) => self.transfer_failed(error),
        }
    }

    fn reply(&mut self, msg: Message) -> Result<()> {
        match msg {
            Message::Text(data) => match serde_json::from_str(&data)? {
                Reply::Battle(b) => self.emit(Event::Battle(b)),
                Reply::Profile(p) if p.space == self.active => self.emit(Event::Profile(p)),
                Reply::Update(json) => crate::upgrade::offer(json),
                Reply::Ready { id, offset } => self.accept_file(id, offset, None),
                Reply::Data { id, offset, data } => self.accept_file(id, offset, Some(data)),
                Reply::FileError(reason) => {
                    self.transfer = None;
                    self.emit(Event::Status(reason));
                }
                Reply::Deleted(id) => self.emit(Event::Deleted(id)),
                Reply::Spaces { active, items } => {
                    self.switching = false;
                    if self.active != active {
                        self.in_dm = false;
                        self.text_channel = 0;
                        self.role = Role::Member;
                    }
                    self.active = active;
                    self.emit(Event::Spaces { active, items });
                }
                Reply::Membership(items) => self.emit(Event::Membership(items)),
                Reply::Inbox(items) => self.emit(Event::Inbox(items)),
                Reply::Direct { peer, post } => self.emit(Event::Direct { peer, post }),
                Reply::DmHistory { peer, items } if self.in_dm => {
                    self.emit(Event::DmHistory { peer, items })
                }
                Reply::Notice(text) => self.emit(Event::Status(text)),
                Reply::Users(users) => {
                    self.browsing = None;
                    self.apply(users)
                }
                Reply::Browsing {
                    media_space,
                    media_role,
                    channel,
                    media,
                    chat,
                } => {
                    self.browsing = Some(Browsing {
                        space: media_space,
                        role: media_role,
                        channel,
                        chat: self.member_list(&chat),
                    });
                    self.apply(media);
                }
                ref r
                    if self.switching
                        && !matches!(
                            r,
                            Reply::VoiceReady(_)
                                | Reply::Control(..)
                                | Reply::Signal(..)
                                | Reply::Expression { .. }
                                | Reply::Whisper { .. }
                        ) => {}
                Reply::Admin { space, members } if space == self.active => {
                    self.emit(Event::Admin { space, members })
                }
                Reply::Role { space, role } if space == self.active => {
                    self.role = role;
                    if role == Role::ReadOnly && self.browsing.is_none() {
                        self.voice_pending.clear();
                    }
                    self.emit(Event::Role { space, role });
                }
                Reply::Scene(scene) => self.emit(Event::Scene(scene)),
                Reply::Whisper { from, to, at } => self.emit(Event::Whisper { from, to, at }),
                Reply::Mention(channel) => self.emit(Event::Mention(channel)),
                Reply::TextReady(active) => {
                    let reload = match self.text_pending.pop_front() {
                        Some(TextChange::Open(target)) => target == active,
                        Some(TextChange::Create) => active != self.text_channel,
                        _ => false,
                    };
                    if reload && !self.in_dm {
                        self.emit(Event::TextReady(active));
                    }
                }
                Reply::Channels { active, items } => {
                    self.text_channel = active;
                    self.emit(Event::Channels { active, items });
                }
                Reply::VoiceReady(active) => self.voice_ready(active)?,
                Reply::Expression { name, at, level } => {
                    self.emit(Event::Expression { name, at, level })
                }
                Reply::Photos(p) => self.emit(Event::Photos(p)),

                Reply::Past(post)
                    if !self.in_dm
                        && !self
                            .text_pending
                            .iter()
                            .any(|p| matches!(p, TextChange::Open(_))) =>
                {
                    self.emit(Event::Past(post))
                }
                Reply::Chat(post)
                    if !self.in_dm
                        && !self
                            .text_pending
                            .iter()
                            .any(|p| matches!(p, TextChange::Open(_))) =>
                {
                    self.emit(Event::Message(post))
                }
                Reply::Control(id, s, nonce, event) => self.control_message(id, s, nonce, event),
                Reply::Signal(id, s, value) => {
                    if let Some(route) = self.peers.get(&id).filter(|r| r.session == s) {
                        let _ = route.peer.signals.try_send(value);
                    }
                }

                _ => {}
            },
            Message::Binary(bytes) => {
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
        self.control_tick();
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
            if muted && mic.muted_peak.swap(false, Ordering::Relaxed) {
                if let Some(m) = self.users.iter().find(|u| u.id == self.id && u.voice) {
                    self.emit(Event::Scene(Scene {
                        id: 43,
                        at: 0,
                        cast: vec![(m.name.clone(), 0)],
                        friends: false,
                    }));
                }
            }
            let packets: Vec<_> = mic.outgoing.try_iter().collect();
            if !muted {
                let now = Instant::now();
                for (speaking, level, packet) in packets {
                    if speaking
                        && level != 0
                        && self.last_expression.is_none_or(|(prev, t)| {
                            now.duration_since(t)
                                >= Duration::from_millis(if prev == level { 340 } else { 160 })
                        })
                    {
                        if crate::settings::get().ptt
                            && self
                                .last_expression
                                .is_none_or(|(_, t)| now.duration_since(t).as_secs() >= 2)
                        {
                            self.command(Request::GestureFx(48));
                        }
                        self.command(Request::Expression(level));
                        self.last_expression = Some((level, now));
                    }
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
        self.speakers.retain(|_, at| at.elapsed() < SPEECH_GRACE);
        if changed || before != self.speakers.len() {
            self.members();
        }
        if let Some(transfer) = self.transfer.as_mut() {
            match transfer.next() {
                Ok(Some(request)) => self.command(request),
                Ok(None) => {}
                Err(e) => self.transfer_failed(e),
            }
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
        version:env!("CARGO_PKG_VERSION").into(),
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
        version:env!("CARGO_PKG_VERSION").into(),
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
    deafened: bool,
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
        let created = credentials.register;
        let (mut socket, id, user, pass) =
            timeout(Duration::from_secs(12), credentials.sign_in()).await??;
        *connected = true;
        let mut room = Room::new(
            id,
            (user, pass),
            self.ui.clone(),
            crate::settings::get().server_only,
        );
        room.emit(Event::Connected {
            name: credentials.name.clone(),
            created,
        });
        if restored {
            room.emit(Event::Status(
                "Yeni adla bağlanılamadı. Önceki adınla devam ediyorsun.".into(),
            ));
        }
        room.command(Request::Spaces);
        room.command(Request::SharedCrew);
        room.command(Request::Game(crate::game::Cmd::Desktop(crate::settings::get().rpg)));
        room.command(Request::Game(crate::game::Cmd::Sync));
        room.command(Request::Theatre(crate::settings::get().personality));
        // Restore the space only. Rejoining voice requires a fresh explicit action.
        let mut restore = (self.active > 1).then_some(self.active);
        room.requested_muted = self.muted;
        room.deafened = self.deafened;
        if self.muted || self.deafened {
            if self.deafened {
                room.command(Request::GestureFx(42));
            }
            room.command(Request::Mute(true));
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
            if let Message::Ping(bytes)=&packet {
              if let Ok(data)=<[u8;8]>::try_from(bytes.as_ref()) {
                let delay=room.metrics.snapshot.ping.unwrap_or_default().as_millis().min(1000) as u64 /2;
                room.emit(Event::Clock(u64::from_be_bytes(data).saturating_add(delay),Instant::now()));
              }
            }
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
                                   if let Action::Mute(value)=action {self.muted=value;} if let Action::Deafen(value)=action{self.deafened=value;}
                                   if let Err(e)=room.action(action){room.emit(Event::Status(e.to_string()));}
                               }
                               room.tick();
                               room.sample();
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
                    break;
                }
                let _ = self.ui.send(Event::Status("Yeniden bağlanıyor…".into()));
                retries += 1;
                tokio::time::sleep(Duration::from_secs(2)).await;
                while let Ok(command) = self.commands.try_recv() {
                    match command {
                        Action::Quit => return,
                        Action::Mute(muted) => self.muted = muted,
                        Action::Deafen(b) => self.deafened = b,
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
                deafened: false,
            }
            .serve(),
        )
    });
    ui::run(Bridge { actions, events })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice_user(id: u8) -> User {
        User {
            id,
            session: 1,
            name: format!("test{id}"),
            skin: Some(id),
            assistance: Some(false),
            server_muted: false,
            protected: false,
            voice_rights: VoiceRights::default(),
            presence: Default::default(),
            voice_since: 60000,
            voice: true,
            voice_channel: 0,
            muted: false,
            sharing: false,
            watching: false,
        }
    }

    #[test]
    fn only_the_invited_watcher_can_activate_control_and_leaving_revokes_it() -> Result<()> {
        let mut room = Room::new(0, Default::default(), mpsc::channel().0, true);
        room.users = (0..3).map(voice_user).collect();
        for u in &mut room.users {
            u.assistance = Some(true);
            u.watching = u.id != 0;
        }
        room.users[0].sharing = true;
        room.capture = Some(screen::mock_capture());
        let denied = crate::control::Permit::default();
        assert!(room.offer_control(1, 1, denied.clone()).is_err() && denied.stopped());
        room.monitor = Some(screen::monitors().into_iter().next().unwrap());
        let permit = crate::control::Permit::default();
        room.offer_control(1, 1, permit.clone())?;
        let Request::Control(1, 1, nonce, Control::Offer) =
            serde_json::from_str(room.pending[0].to_text()?)?
        else {
            unreachable!()
        };
        room.control_message(2, 1, nonce, Control::Accept);
        room.control_message(1, 2, nonce, Control::Accept);
        room.control_message(1, 1, nonce ^ 1, Control::Accept);
        assert!(!permit.active());
        room.control_message(1, 1, nonce, Control::Accept);
        assert!(permit.active());
        room.users[1].watching = false;
        room.control_tick();
        assert!(permit.stopped() && room.remote.is_none());
        room.control_message(1, 1, nonce, Control::Accept);
        assert!(!permit.active());
        Ok(())
    }
    fn roster(events: &mpsc::Receiver<Event>) -> Vec<Member> {
        events
            .try_iter()
            .filter_map(|e| match e {
                Event::Members(members) => Some(members),
                _ => None,
            })
            .last()
            .expect("Missing member update")
    }

    #[test]
    fn unsolicited_channels_cannot_unlock_chat_and_dm_never_becomes_chat() -> Result<()> {
        let channel_post = |text: &str| {
            json(&Reply::Chat(Post {
                id: 1,
                name: "x".into(),
                text: text.into(),
                file: None,
            }))
        };
        let (ui, events) = mpsc::channel();
        let mut room = Room::new(0, Default::default(), ui, true);
        room.action(Action::OpenDm("peer".into()))?;
        room.action(Action::Direct {
            to: "peer".into(),
            text: "private".into(),
        })?;
        assert!(
            matches!(serde_json::from_str::<Request>(room.pending.last().unwrap().to_text()?)?,
            Request::Direct{to,text} if to=="peer" && text=="private")
        );
        assert!(room.action(Action::Send("private".into())).is_err());
        room.reply(channel_post("hidden"))?;
        assert!(events.try_recv().is_err());
        room.action(Action::OpenText(5))?;
        room.reply(json(&Reply::Channels {
            active: 0,
            items: Vec::new(),
        }))?;
        room.reply(channel_post("old"))?;
        assert!(room.action(Action::Send("premature".into())).is_err());
        assert!(matches!(
            events.try_recv(),
            Ok(Event::Channels { active: 0, .. })
        ));
        assert!(events.try_recv().is_err());
        room.reply(json(&Reply::TextReady(5)))?;
        room.reply(json(&Reply::Channels {
            active: 5,
            items: Vec::new(),
        }))?;
        room.reply(channel_post("new"))?;
        assert!(matches!(events.try_recv(), Ok(Event::TextReady(5))));
        assert!(matches!(
            events.try_recv(),
            Ok(Event::Channels { active: 5, .. })
        ));
        assert!(matches!(events.try_recv(), Ok(Event::Message(post)) if post.text=="new"));
        room.action(Action::Send("out".into()))?;
        assert!(
            matches!(serde_json::from_str::<Request>(room.pending.last().unwrap().to_text()?)?,Request::Chat(text) if text=="out")
        );
        Ok(())
    }

    #[test]
    fn membership_preserves_call_and_cancelled_voice_switch_cannot_start_mic() -> Result<()> {
        let (ui, events) = mpsc::channel();
        let mut room = Room::new(0, Default::default(), ui, true);
        room.apply(vec![voice_user(0)]);
        room.note_voice(0, SPEAKING | 1);
        room.action(Action::AddMember("guest".into()))?;
        room.reply(json(&Reply::Membership(vec![])))?;
        assert!(!room.switching && room.speakers.contains_key(&0));
        room.action(Action::VoiceChannel(3))?;
        assert!(room.speakers.is_empty());
        room.action(Action::Voice(false))?;
        room.reply(json(&Reply::VoiceReady(3)))?;
        assert!(room.mic.is_none());
        let mut user = voice_user(0);
        user.voice = false;
        user.voice_channel = -1;
        room.apply(vec![user]);
        room.reply(json(&Reply::VoiceReady(-1)))?;
        assert!(room.mic.is_none() && room.voice_pending.is_empty());
        assert_eq!(roster(&events)[0].voice_channel, -1);
        Ok(())
    }

    #[test]
    fn solo_voice_uses_the_microphone_gate_and_mute_clears_immediately() -> Result<()> {
        let (ui, events) = mpsc::channel();
        let mut room = Room::new(0, Default::default(), ui, true);
        room.apply(vec![voice_user(0)]);
        let initial = roster(&events);
        assert_eq!(initial[0].skin, Some(0));
        assert!(!initial[0].speaking);
        room.transmit(VOICE, vec![1], false);
        assert!(room.speakers.is_empty());
        room.transmit(VOICE, vec![1], true);
        assert!(roster(&events)[0].speaking);
        assert!(room.pending.is_empty(), "No recipients in a solo call");
        room.action(Action::Mute(true))?;
        assert!(!roster(&events)[0].speaking);
        room.action(Action::Skin(1))?;
        assert!(matches!(
            serde_json::from_str::<Request>(room.pending.last().unwrap().to_text()?)?,
            Request::Skin(1)
        ));
        Ok(())
    }

    #[test]
    fn browsing_and_dm_preserve_call_until_explicit_join() -> Result<()> {
        let mut room = Room::new(0, Default::default(), mpsc::channel().0, true);
        room.active = 1;
        let mut media = vec![voice_user(0), voice_user(1)];
        media[0].sharing = true;
        media[0].assistance = Some(true);
        media[1].watching = true;
        room.wants_share = true;
        room.capture = Some(screen::mock_capture());
        room.apply(media.clone());
        room.note_voice(1, SPEAKING | 1);
        room.action(Action::SwitchSpace(2))?;
        assert_eq!(room.pending.len(), 1);
        assert!(matches!(
            serde_json::from_str::<Request>(room.pending[0].to_text()?)?,
            Request::Browse(2)
        ));
        room.reply(json(&Reply::Spaces {
            active: 2,
            items: vec![],
        }))?;
        room.reply(json(&Reply::Role {
            space: 2,
            role: Role::ReadOnly,
        }))?;
        let mut chat = vec![voice_user(0)];
        chat[0].voice = false;
        chat[0].voice_channel = -1;
        room.reply(json(&Reply::Browsing {
            media_space: 1,
            media_role: Role::Member,
            channel: "genel".into(),
            media,
            chat,
        }))?;
        room.action(Action::Inbox)?;
        room.action(Action::OpenDm("test1".into()))?;
        assert!(room.capture.is_some() && room.wants_share && room.speakers.contains_key(&1));
        assert!(room.action(Action::VoiceChannel(0)).is_err());
        room.role = Role::Member;
        room.action(Action::VoiceChannel(0))?;
        assert!(room.capture.is_none() && !room.wants_share && !room.voice_pending.is_empty());
        Ok(())
    }
    #[test]
    fn deafen_restores_personal_mute_and_external_move_drops_sharing() -> Result<()> {
        let mut room = Room::new(0, Default::default(), mpsc::channel().0, true);
        room.apply(vec![voice_user(0)]);
        for original in [true, false] {
            room.action(Action::Mute(original))?;
            for on in [true, false] {
                room.action(Action::Deafen(on))?;
                assert_eq!(room.requested_muted, original);
                assert!(
                    matches!(serde_json::from_str::<Request>(room.pending.last().unwrap().to_text()?)?,Request::Mute(v) if v==(on||original))
                );
            }
        }
        room.capture = Some(screen::mock_capture());
        room.wants_share = true;
        let mut moved = voice_user(0);
        moved.voice_channel = 12;
        moved.session += 1;
        room.apply(vec![moved]);
        assert!(!room.wants_share && room.capture.is_none());
        Ok(())
    }
    #[test]
    fn remote_voice_expires_and_is_not_inherited_by_a_new_session() {
        let (ui, events) = mpsc::channel();
        let mut room = Room::new(0, Default::default(), ui, true);
        let mut users = vec![voice_user(0), voice_user(1)];
        room.apply(users.clone());
        room.note_voice(1, 123);
        assert!(!roster(&events)[1].speaking);
        room.note_voice(1, 124 | SPEAKING);
        assert!(roster(&events)[1].speaking);
        room.speakers.insert(1, Instant::now() - SPEECH_GRACE);
        room.tick();
        assert!(!roster(&events)[1].speaking);
        room.note_voice(1, 125 | SPEAKING);
        users[1].muted = true;
        room.apply(users.clone());
        users[1].muted = false;
        room.apply(users.clone());
        assert!(!roster(&events)[1].speaking);
        room.note_voice(1, 126 | SPEAKING);
        users[1].session += 1;
        room.apply(users.clone());
        assert!(!roster(&events)[1].speaking);
        room.note_voice(1, 1 | SPEAKING);
        users[0].voice = false;
        room.apply(users);
        assert!(!roster(&events)[1].speaking);
        assert!(room.speakers.is_empty());
    }

    #[tokio::test]
    #[ignore = "Two disposable accounts verify matching sprite rosters and server clocks"]
    async fn live_sprite_clock() -> Result<()> {
        async fn read(s: &mut Socket, a: u8, b: u8) -> Result<(u64, u64)> {
            let mut clock = false;
            let mut roster = None;
            loop {
                match s.next().await.ok_or_else(|| anyhow!("EOF"))?? {
                    Message::Ping(bytes) if bytes.len() == 8 => {
                        clock = u64::from_be_bytes(bytes[..].try_into()?) >= 60000;
                    }
                    Message::Text(text) => {
                        if let Reply::Users(users) = serde_json::from_str::<Reply>(&text)? {
                            if let (Some(x), Some(y)) = (
                                users.iter().find(|u| u.id == a),
                                users.iter().find(|u| u.id == b),
                            ) {
                                if x.voice && y.voice && x.skin == Some(4) && y.skin == Some(7) {
                                    roster = Some((x.voice_since, y.voice_since));
                                }
                            }
                        }
                    }
                    _ => {}
                }
                if let (true, Some(pair)) = (clock, roster) {
                    return Ok(pair);
                }
            }
        }
        let prefix = test_prefix();
        let (mut a, id1, _, _) = register_test(&format!("{prefix}A")).await?;
        let (mut b, id2, _, _) = register_test(&format!("{prefix}B")).await?;
        for (s, id) in [(&mut a, 4), (&mut b, 7)] {
            s.send(json(&Request::CrewHello)).await?;
            s.send(json(&Request::Skin(id))).await?;
            s.send(json(&Request::Voice(true))).await?;
        }
        let (left, right) = timeout(Duration::from_secs(14), async {
            tokio::try_join!(read(&mut a, id1, id2), read(&mut b, id1, id2))
        })
        .await??;
        ensure!(left == right && left.0 >= 60000 && left.1 >= 60000);
        async fn expression(s: &mut Socket) -> Result<(String, u64, u8)> {
            loop {
                if let Message::Text(text) = next_data(s).await? {
                    if let Reply::Expression { name, at, level } = serde_json::from_str(&text)? {
                        return Ok((name, at, level));
                    }
                }
            }
        }
        a.send(json(&Request::Expression(3))).await?;
        let (mine, theirs) = timeout(Duration::from_secs(5), async {
            tokio::try_join!(expression(&mut a), expression(&mut b))
        })
        .await??;
        ensure!(
            mine == theirs && mine.0 == format!("{prefix}A") && mine.1 >= left.0 && mine.2 == 3
        );
        a.close(None).await?;
        b.close(None).await?;
        Ok(())
    }

    #[tokio::test]
    #[ignore = "Registers a disposable account and verifies its saved character after reconnect"]
    async fn skin_persistence() -> Result<()> {
        async fn expect_skin(socket: &mut Socket, id: u8, expected: Option<u8>) -> Result<()> {
            loop {
                let frame = next_data(socket).await?;
                let Message::Text(text) = frame else { continue };
                match serde_json::from_str::<Reply>(&text)? {
                    Reply::Users(users) => {
                        let own = users
                            .iter()
                            .find(|u| u.id == id)
                            .ok_or_else(|| anyhow!("Missing test member"))?;
                        if own.skin == expected {
                            return Ok(());
                        }
                    }
                    Reply::Notice(_) => return Err(anyhow!("Character update rejected")),
                    _ => {}
                }
            }
        }
        let name = format!("{}K", test_prefix());
        eprintln!("Geçici karakter test hesabı: {name}");
        let mut credentials = Credentials {
            name,
            password: format!("{:032x}aA7!", rand::random::<u128>()),
            register: true,
            rename: None,
        };
        timeout(Duration::from_secs(35), async {
            let (mut first, id, _, _) = credentials.sign_in().await?;
            expect_skin(&mut first, id, None).await?;
            first.send(json(&Request::Skin(1))).await?;
            expect_skin(&mut first, id, Some(1)).await?;
            first.close(None).await?;
            drop(first);
            tokio::time::sleep(Duration::from_millis(300)).await;
            ensure!(!credentials.register);
            let (mut second, id, _, _) = credentials.sign_in().await?;
            expect_skin(&mut second, id, Some(1)).await?;
            second.close(None).await?;
            Ok::<(), anyhow::Error>(())
        })
        .await?
    }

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
                if let Reply::Chat(post) = serde_json::from_str(msg.to_text()?)? {
                    if post.name == first && post.text == marker {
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
#[cfg(test)]
mod transfer_test;
