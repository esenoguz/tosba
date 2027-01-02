use crate::wire::*;
use anyhow::{Context,Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use futures_util::{SinkExt, StreamExt};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc},
    time::timeout,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
};
use tokio_tungstenite::{
    accept_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

type Auth = Arc<RwLock<HashMap<String, String>>>;
type Shared = Arc<Mutex<Room>>;
const PUBLIC: i64 = 1;
const MAX_SPACES: usize = 8;
// One monotonic timeline for all rooms. The first minute is reserved for zero/legacy state.
fn crew_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    60_000 + START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

struct Media {
    from: u8,
    source: u64,
    target: u64,
    packet: Message,
}

#[path = "server/channels.rs"]
mod channels;
#[path = "server/files.rs"]
mod files;
#[path = "server/messages.rs"]
mod messages;
#[path = "server/permissions.rs"]
mod permissions;

#[path = "server/economy.rs"]
mod economy;
#[path = "server/rpg.rs"]
mod rpg;
#[path = "server/theatre.rs"]
mod theatre;
struct Link {
    hero: Option<crate::game::Hero>,
    deal: Option<crate::game::Trade>,
    game_time: u64,
    desktop: Option<bool>,
    game_dirty:std::cell::Cell<bool>,
    player: theatre::Player,
    // Only set while browsing another space during an active call or stream.
    anchor: Option<(i64, Role)>,
    role: Role,
    user: User,
    space: i64,
    text_channel: i64,
    opted_in: bool,
    crew: bool,
    shared_crew: bool,
    last_expression: u64,
    photo: String,
    control: mpsc::Sender<Message>,
    audio: mpsc::Sender<Media>,
    video: mpsc::Sender<Media>,
}

struct Room {
    engine: rpg::Engine,
    db: Connection,
    members: HashMap<u8, Link>,
    auth: Auth,
}

impl Room {
    fn roster(&mut self, space: i64) {
        let sharing: Vec<_> = self
            .members
            .values()
            .filter(|l| l.media_space() == space && l.user.sharing)
            .map(Link::lobby)
            .collect();
        let mut released = Vec::new();
        for (&id, l) in &mut self.members {
            if l.media_space() == space && l.user.watching && !sharing.contains(&l.lobby()) {
                l.user.watching = false;
                if l.anchor.is_some() && !l.user.voice && !l.user.sharing {
                    released.push(id);
                }
            }
        }
        for id in released {
            if self.release_anchor(id).is_ok() {
                let l = &self.members[&id];
                let _ = l.send(self.users(l));
            }
        }
        for l in self
            .members
            .values()
            .filter(|l| l.space == space || l.media_space() == space)
        {
            let _ = l.send(self.users(l));
        }
    }
    fn release_anchor(&mut self, id: u8) -> Result<()> {
        let l = &self.members[&id];
        if l.anchor.is_none() {
            return Ok(());
        }
        let muted = self.muted_in(l.space, &l.user.name.to_lowercase())?;
        let l = self.members.get_mut(&id).unwrap();
        l.anchor = None;
        l.user.server_muted = muted;
        l.user.session = rand::random();
        l.user.voice = false;
        l.user.voice_channel = -1;
        l.user.voice_since = 0;
        l.user.sharing = false;
        l.user.watching = false;
        Ok(())
    }
    fn visible_users(&self, viewer: &Link, space: i64) -> Vec<User> {
        let rights = self.voice_rights(space).unwrap_or_default();
        let mut users: Vec<_> = self
            .members
            .values()
            .filter(|l| l.space == space || l.media_space() == space)
            .map(|l| {
                let mut u = l.user.clone();
                u.voice_rights = rights;
                u.protected = matches!(l.media_role(), Role::Owner | Role::Admin)
                    && (viewer.role != Role::Owner || l.media_role() == Role::Owner);
                if l.media_space() != space {
                    u.voice_channel = -1;
                    u.server_muted = false;
                    u.muted = false;
                    u.protected = false;
                }
                u.muted |= u.server_muted;
                let same = viewer.media_space() == space && viewer.shares_lobby(l);
                u.voice = same && viewer.user.voice && u.voice;
                if !u.voice {
                    u.voice_since = 0;
                }
                if !same {
                    u.sharing = false;
                    u.watching = false;
                }
                u
            })
            .collect();
        users.sort_by_key(|u| u.id);
        users
    }
    fn users(&self, viewer: &Link) -> Reply {
        let chat = self.visible_users(viewer, viewer.space);
        if let Some((media_space, media_role)) = viewer.anchor {
            let channel = if viewer.user.voice_channel <= 0 {
                "genel".into()
            } else {
                self.db
                    .query_row(
                        "SELECT name FROM channels WHERE space_id=? AND id=?",
                        (media_space, viewer.user.voice_channel),
                        |r| r.get(0),
                    )
                    .unwrap_or_default()
            };
            Reply::Browsing {
                media_space,
                media_role,
                channel,
                media: self.visible_users(viewer, media_space),
                chat,
            }
        } else {
            Reply::Users(chat)
        }
    }
    fn handle(&mut self, id: u8, req: Request) -> Result<()> {
        // Ephemeral animation events bypass the roster and persistent room state.
        match req {
            Request::Game(cmd) => return economy::command(self, id, cmd),
            Request::Theatre(personality) => {
                let first=self.members.get(&id).is_some_and(|l|!l.player.enabled);
                if let Some(l) = self.members.get_mut(&id) {
                    l.player.enabled = true;
                    l.player.personality = personality.min(9);
                }
                if first {self.space_scene(id,2,0);}
                return Ok(());
            }
            Request::GestureFx(k) => {
                if let Some(l) = self.members.get_mut(&id) {
                    let now = crew_ms();
                    if matches!(k, 42 | 45) {
                        l.player.deaf_at = if k == 42 { now } else { 0 };
                    }
                    if l.user.voice
                        && matches!(k, 42 | 45 | 48)
                        && now.saturating_sub(l.player.hint.get()) > 500
                    {
                        l.player.hint.set(now);

                        self.show(&self.members[&id], k, None);
                    }
                }
                return Ok(());
            }
            Request::CrewHello | Request::SharedCrew => {
                if let Some(link) = self.members.get_mut(&id) {
                    link.crew = true;
                    link.shared_crew |= matches!(req, Request::SharedCrew);
                }
                return Ok(());
            }
            Request::Expression(level) => {
                self.expression(id, level, crew_ms());
                return Ok(());
            }
            _ => {}
        }
        let Some(link) = self.members.get(&id) else {
            return Ok(());
        };
        let user = link.user.clone();
        let space = link.space;
        let media = link.media_space();
        match req {
            Request::AssistanceReady => {
                if user.assistance == Some(true) {
                    return Ok(());
                }
                self.members.get_mut(&id).unwrap().user.assistance = Some(true);
            }
            Request::Control(dest, session, nonce, event) => {
                if let Some(other) = self.members.get(&dest) {
                    let peer = &other.user;
                    let host = user.sharing && peer.watching;
                    let viewer = user.watching && peer.sharing;
                    let valid = match &event {
                        Control::Offer => host,
                        Control::Accept => viewer,
                        Control::Input(batch) => {
                            viewer && !batch.is_empty() && batch.len() <= CONTROL_BATCH
                        }
                        Control::Alive | Control::End => host || viewer,
                    };
                    if valid
                        && nonce != 0
                        && dest != id
                        && user.assistance == Some(true)
                        && peer.assistance == Some(true)
                        && user.voice
                        && peer.voice
                        && user.voice_channel == peer.voice_channel
                        && peer.session == session
                        && link.can_signal(other)
                    {
                        let kind = match &event {
                            Control::Offer => 66,
                            Control::Accept => 67,
                            Control::End => 68,
                            _ => 0,
                        };
                        other.send(Reply::Control(id, user.session, nonce, event))?;
                        if kind != 0 {
                            self.show(link, kind, Some(dest));
                        }
                    }
                }
                return Ok(());
            }
            Request::SetVoiceRight(space, role, bit, on) => {
                return self.set_voice_right(id, space, role, bit, on);
            }
            Request::Moderate(target, session, op) => {
                return self.moderate(id, target, session, op);
            }
            Request::Admin => return self.admin(id),
            Request::RenameSpace(name) => return self.rename_space(id, &name),
            Request::SetRole { name, role } => return self.set_role(id, &name, role),
            Request::Delete(message) => return self.delete_message(id, message),
            Request::Upload { .. }
            | Request::Part { .. }
            | Request::Cancel(_)
            | Request::Download { .. } => return self.file(id, req),
            Request::Share(true) if link.media_role() == Role::ReadOnly => {
                return link.notice("Bu sunucuda yayın yapamazsın.");
            }
            Request::CheckUpdate => {
                if let Ok(manifest) = std::fs::read_to_string("/var/lib/ses-updates/latest.json") {
                    if manifest.len() < 4096 {
                        link.control.try_send(json(&Reply::Update(manifest)))?;
                    }
                }
            }
            Request::Browse(_)
            | Request::CreateAndBrowse(_)
            | Request::Spaces
            | Request::CreateSpace(_)
            | Request::SwitchSpace(_) => {
                return self.change_space(id, req);
            }
            Request::AddMember(name) => return self.add_member(id, &name),
            Request::Inbox => return self.inbox(id),
            Request::OpenDm(peer) => return self.open_dm(id, &peer),
            Request::Direct { to, text } => return self.send_text(id, Some(&to), &text),
            Request::CreateChannel { name, voice } => return self.create_channel(id, &name, voice),
            Request::OpenText(channel) => return self.open_text(id, channel),
            Request::Voice(on) => return self.join_voice(id, if on { 0 } else { -1 }),
            Request::VoiceChannel(channel) => {
                return self.join_voice(id, if channel < 0 { -2 } else { channel });
            }
            Request::Photo(photo) => return self.set_photo(id, photo),
            Request::Skin(skin) => {
                if skin > 9 {
                    link.control
                        .try_send(json(&Reply::Notice("Geçersiz karakter seçimi.".into())))?;
                    return Ok(());
                }
                if user.skin == Some(skin) {
                    return Ok(());
                }
                if self
                    .db
                    .execute(
                        "INSERT INTO account_skins(name_key,skin) VALUES (?1,?2)
                     ON CONFLICT(name_key) DO UPDATE SET skin=excluded.skin",
                        (user.name.to_lowercase(), skin),
                    )
                    .is_err()
                {
                    link.control.try_send(json(&Reply::Notice(
                        "Karakter seçimi kaydedilemedi.".into(),
                    )))?;
                    return Ok(());
                }
                self.members.get_mut(&id).unwrap().user.skin = Some(skin);
            }
            Request::Chat(text) => return self.send_text(id, None, &text),
            Request::Signal(destination, session, value) => {
                if destination != id && value.len() <= 65536 {
                    if let Some(remote) = self.members.get(&destination) {
                        if remote.user.session == session && link.can_signal(remote) {
                            let _ = remote.control.try_send(json(&Reply::Signal(
                                id,
                                user.session,
                                value,
                            )));
                        }
                    }
                }
                return Ok(());
            }
            Request::Share(true)
                if self
                    .members
                    .values()
                    .any(|l| l.shares_lobby(link) && l.user.sharing) =>
            {
                let _ = link
                    .control
                    .try_send(json(&Reply::Notice("Aktif bir yayın var.".into())));
            }
            Request::Watch(true)
                if user.sharing
                    || !self
                        .members
                        .values()
                        .any(|l| l.shares_lobby(link) && l.user.sharing) => {}
            _ => {
                let k = match &req {
                    Request::Mute(b)
                        if *b != user.muted
                            && link.player.deaf_at == 0
                            && crew_ms().saturating_sub(link.player.hint.get()) > 500 =>
                    {
                        if *b {
                            41
                        } else {
                            45
                        }
                    }
                    Request::Share(b) if *b != user.sharing => {
                        if *b {
                            63
                        } else {
                            70
                        }
                    }
                    Request::Watch(true) if !user.watching => {
                        if self
                            .members
                            .values()
                            .any(|m| m.user.watching && link.shares_lobby(m))
                        {
                            61
                        } else {
                            64
                        }
                    }
                    _ => 0,
                };
                if k != 0 {
                    self.show(link, k, None);
                }
                let actor = self.members.get_mut(&id).unwrap();
                if let Request::Mute(true) = req {
                    actor.player.muted_at = crew_ms();
                }
                let u = &mut actor.user;
                match req {
                    Request::SetPresence(value) => u.presence = value,
                    Request::Mute(b) => u.muted = b,
                    Request::Watch(b) => u.watching = b,
                    Request::Share(b) => {
                        u.sharing = b;
                        u.watching = false;
                    }
                    _ => return Ok(()),
                }
            }
        }
        if media != space {
            let u = &self.members[&id].user;
            if !u.voice && !u.sharing && !u.watching {
                self.release_anchor(id)?;
            }
            self.roster(media);
        }
        self.roster(space);
        Ok(())
    }

    fn expression(&mut self, id: u8, level: u8, at: u64) {
        let Some(sender) = self.members.get_mut(&id) else {
            return;
        };
        if sender.media_role() == Role::ReadOnly
            || !sender.crew
            || !sender.user.voice
            || sender.user.server_muted
            || sender.user.muted
            || !(1..=3).contains(&level)
            || at.saturating_sub(sender.last_expression) < 140
        {
            return;
        }
        let old = sender.last_expression;
        let prev = sender.player.level;
        if at.saturating_sub(old) > 800 {
            sender.player.began = at;
        }
        sender.player.level = level;
        sender.last_expression = at;
        let space = sender.media_space();
        let channel = sender.user.voice_channel;
        let packet = json(&Reply::Expression {
            name: sender.user.name.clone(),
            at,
            level,
        });
        for receiver in self.members.values() {
            if receiver.crew
                && receiver.media_space() == space
                && receiver.user.voice
                && receiver.user.voice_channel == channel
            {
                let _ = receiver.control.try_send(packet.clone());
            }
        }
        self.speech(id, at, old, prev);
        if at.saturating_sub(old) > 800 {
            self.members.get_mut(&id).unwrap().player.last_turn = at;
        }
    }

    fn forward(&self, id: u8, buf: &[u8]) {
        let Some((kind, mask, seq, body)) = unpack(buf) else {
            return;
        };
        let Some(sender) = self.members.get(&id) else {
            return;
        };
        if sender.media_role() == Role::ReadOnly {
            return;
        }
        let source = &sender.user;
        if (kind == VOICE && (!source.voice || source.server_muted || source.muted))
            || (kind == SCREEN && !source.sharing)
        {
            return;
        }
        let msg = Message::binary(media(kind, id.into(), seq, body));
        for (&other, link) in &self.members {
            if other == id || !link.shares_lobby(sender) || mask & (1 << other) == 0 {
                continue;
            }
            let packet = Media {
                from: id,
                source: source.session,
                target: link.user.session,
                packet: msg.clone(),
            };
            if kind == VOICE && link.user.voice {
                let _ = link.audio.try_send(packet);
            } else if kind == SCREEN && link.user.watching {
                let _ = link.video.try_send(packet);
            }
        }
    }

    // Audio/video queues are independent of the control queue. A queued frame
    // may outlive a switch, even if both ends later return to the original space.
    fn current_media(&self, id: u8, msg: &Media) -> bool {
        let (Some(src), Some(dest)) = (self.members.get(&msg.from), self.members.get(&id)) else {
            return false;
        };
        let Message::Binary(data) = &msg.packet else {
            return false;
        };
        src.shares_lobby(dest)
            && src.user.session == msg.source
            && dest.user.session == msg.target
            && match data.first().copied() {
                Some(VOICE) => {
                    src.user.voice && !src.user.server_muted && !src.user.muted && dest.user.voice
                }
                Some(SCREEN) => src.user.sharing && dest.user.watching,
                _ => false,
            }
    }
}

impl Room {
    fn spaces(&self, key: &str) -> Result<Vec<Space>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT id,name FROM spaces
             WHERE id=1 OR id IN (SELECT space_id FROM space_members WHERE name_key=?1)
             ORDER BY id",
        )?;
        let items = stmt.query_map([key], |row| {
            Ok(Space {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        Ok(items.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn destination(&mut self, key: &str, items: &[Space], req: Request) -> Result<i64> {
        let id = match req {
            Request::CreateSpace(name) => {
                let name = name.trim();
                ensure!(
                    (1..=32).contains(&name.chars().count()) && !name.chars().any(char::is_control),
                    "Sunucu adı 1–32 karakter olmalı."
                );
                ensure!(
                    items.len() < MAX_SPACES,
                    "En fazla 8 sunucuya katılabilirsin."
                );
                let tx = self.db.transaction()?;
                tx.execute("INSERT INTO spaces(name) VALUES (?1)", [name])?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO space_members(space_id,name_key) VALUES (?1,?2)",
                    (id, key),
                )?;
                tx.execute(
                    "INSERT INTO space_roles(space_id,name_key,role) VALUES (?1,?2,'owner')",
                    (id, key),
                )?;
                tx.commit()?;
                id
            }
            Request::SwitchSpace(id) => {
                ensure!(items.iter().any(|s| s.id == id), "Bu sunucuya katılmadın.");
                id
            }
            _ => anyhow::bail!("Geçersiz sunucu işlemi."),
        };
        Ok(id)
    }

    fn change_space(&mut self, id: u8, req: Request) -> Result<()> {
        let link = &self.members[&id];
        let old = link.space;
        let media = link.media_space();
        let keep = matches!(&req, Request::Browse(_) | Request::CreateAndBrowse(_))
            && (link.user.voice || link.user.sharing || link.user.watching);
        let anchor = (media, link.media_role());
        let req = match req {
            Request::Browse(i) => Request::SwitchSpace(i),
            Request::CreateAndBrowse(n) => Request::CreateSpace(n),
            r => r,
        };
        let initial = !link.opted_in;
        let control = link.control.clone();
        let key = link.user.name.to_lowercase();
        let mut items = self.spaces(&key)?;
        let active = if matches!(req, Request::Spaces) {
            old
        } else if initial {
            control.try_send(json(&Reply::Notice("Önce sunucu listesini aç.".into())))?;
            return Ok(());
        } else {
            match self.destination(&key, &items, req) {
                Ok(next) => {
                    if !items.iter().any(|s| s.id == next) {
                        items = self.spaces(&key)?;
                    }
                    next
                }
                Err(e) => {
                    let message = if e.is::<rusqlite::Error>() {
                        "Sunucu işlemi tamamlanamadı.".into()
                    } else {
                        e.to_string()
                    };
                    control.try_send(json(&Reply::Notice(message)))?;
                    old
                }
            }
        };
        // Queued control messages for the old space precede the barrier.
        // Fail closed if the client cannot receive this acknowledgement.
        control.try_send(json(&Reply::Spaces { active, items }))?;
        let role = self.role_for(active, &key)?;
        let muted = self.muted_in(active, &key)?;
        if active != old {
            self.cancel_channel_upload(id)?;
            economy::cancel(self, id);
            self.space_scene(id,100,0);
        }
        let link = self.members.get_mut(&id).unwrap();
        link.role = role;
        link.opted_in = true;
        if active != old {
            link.space = active;
            link.text_channel = 0;
            link.anchor = (keep && media != active).then_some(anchor);
            if !keep {
                link.user.voice_channel = -1;
                link.user.session = rand::random();
                link.user.voice = false;
                link.user.voice_since = 0;
                link.user.server_muted = muted;
                link.user.sharing = false;
                link.user.watching = false;
            }
            if media != old && media != active && !keep {
                self.roster(media);
            }
            self.roster(old);
            self.send_channels(id)?;
            control.try_send(json(&Reply::Role {
                space: active,
                role,
            }))?;
            self.history(active, 0, &control)?;
            self.roster(active);
            self.space_scene(id,2,1300);
            self.announce_photo(id, false);
        } else {
            self.send_channels(id)?;
            control.try_send(json(&Reply::Role {
                space: active,
                role,
            }))?;
            control.try_send(json(&self.users(&self.members[&id])))?;
        }
        if initial || active != old {
            self.photos(id)?;
            economy::push(self, id, "");
        }
        Ok(())
    }

    fn announce_photo(&self, id: u8, changed: bool) {
        let sender = &self.members[&id];
        if sender.photo.is_empty() && !changed {
            return;
        }
        let packet = json(&Reply::Photos(vec![(
            sender.user.name.clone(),
            sender.photo.clone(),
        )]));
        for (&other, link) in &self.members {
            if link.space == sender.space && link.opted_in && (changed || other != id) {
                let _ = link.control.try_send(packet.clone());
            }
        }
    }

    fn photos(&self, id: u8) -> Result<()> {
        let link = &self.members[&id];
        let query="SELECT DISTINCT name FROM (
            SELECT coalesce(a.name,m.author) AS name FROM messages m LEFT JOIN accounts a ON a.name_key=m.sender
            WHERE m.space_id=?1 AND m.channel_id IS nullif(?2,0) AND m.received=m.file_size
            ORDER BY m.id DESC LIMIT 100)";
        let mut names: std::collections::HashSet<_> = self
            .members
            .values()
            .filter(|l| l.space == link.space || l.media_space() == link.media_space())
            .map(|l| l.user.name.clone())
            .collect();
        let mut stmt = self.db.prepare_cached(query)?;
        for name in stmt.query_map((link.space, link.text_channel), |r| r.get::<_, String>(0))? {
            names.insert(name?);
        }
        let mut photo = self.db.prepare_cached(
            "SELECT p.photo FROM account_photos p JOIN accounts a USING(name_key)
            WHERE p.name_key=?1 AND a.name=?2 AND p.photo<>''",
        )?;
        // At most four RGB avatars per envelope, even with 100 distinct authors.
        let mut batch = Vec::new();
        for name in names {
            if let Some(value) = photo
                .query_row((name.to_lowercase(), &name), |r| r.get::<_, String>(0))
                .optional()?
            {
                batch.push((name, value));
                if batch.len() == 4 {
                    link.control
                        .try_send(json(&Reply::Photos(std::mem::take(&mut batch))))?;
                }
            }
        }
        if !batch.is_empty() {
            link.control.try_send(json(&Reply::Photos(batch)))?;
        }
        Ok(())
    }

    fn set_photo(&mut self, id: u8, photo: String) -> Result<()> {
        let link = self.members.get_mut(&id).unwrap();
        let notice = |message: &str| -> Result<()> {
            link.control
                .try_send(json(&Reply::Notice(message.into())))?;
            Ok(())
        };
        if !link.opted_in {
            return notice("Önce sunucu listesini aç.");
        }
        if !photo.is_empty()
            && (photo.len() != 16384
                || !photo
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/')))
        {
            return notice("Geçersiz profil fotoğrafı.");
        }
        if link.photo == photo {
            return Ok(());
        }
        let result = self.db.execute(
            "INSERT INTO account_photos(name_key,photo,updated_at) VALUES (?1,?2,unixepoch())
            ON CONFLICT(name_key) DO UPDATE SET photo=excluded.photo,updated_at=excluded.updated_at
            WHERE account_photos.updated_at<=unixepoch()-2",
            (link.user.name.to_lowercase(), &photo),
        );
        match result {
            Ok(1) => {
                link.photo = photo;
                self.announce_photo(id, true);
                Ok(())
            }
            Ok(_) => notice("Fotoğrafı değiştirmeden önce 2 saniye bekle."),
            Err(_) => notice("Fotoğraf kaydedilemedi."),
        }
    }
}

#[test]
fn crew_expressions_are_ephemeral_scoped_and_rate_limited() -> Result<()> {
    let mut room = Room {
        engine: Default::default(),
        db: Connection::open_in_memory()?,
        members: HashMap::new(),
        auth: Default::default(),
    };
    let mut inboxes = Vec::new();
    for id in 0u8..5 {
        let (control, inbox) = mpsc::channel(12);
        inboxes.push(inbox);
        room.members.insert(
            id,
            Link {
                hero: None,
                deal: None,
                game_time: 0, desktop:None,game_dirty:Default::default(),
                player: Default::default(),
                anchor: None,
                role: Role::Member,
                user: User {
                    id,
                    session: 42,
                    name: format!("user{id}"),
                    skin: None,
                    voice: id != 3,
                    voice_channel: if id == 3 { -1 } else { 0 },
                    assistance: Some(false),
                    server_muted: false,
                    protected: false,
                    voice_rights: VoiceRights::default(),
                    presence: Default::default(),
                    voice_since: 0,
                    muted: false,
                    sharing: false,
                    watching: false,
                },
                text_channel: 0,
                space: if id == 4 { 2 } else { PUBLIC },
                opted_in: true,
                crew: false,
                shared_crew: false,
                last_expression: 0,
                photo: String::new(),
                control,
                audio: mpsc::channel(1).0,
                video: mpsc::channel(1).0,
            },
        );
        if id != 2 {
            room.handle(id, Request::CrewHello)?;
        }
    }
    room.handle(0, Request::Expression(0))?;
    room.handle(0, Request::Expression(4))?;
    room.handle(2, Request::Expression(1))?; // Client without CrewHello.
    room.handle(3, Request::Expression(1))?; // Outside voice.
    room.members.get_mut(&0).unwrap().user.muted = true;
    room.handle(0, Request::Expression(1))?;
    room.members.get_mut(&0).unwrap().user.muted = false;
    assert!(inboxes.iter().all(|inbox| inbox.is_empty()));
    room.handle(0, Request::Expression(1))?;
    let start = room.members[&0].last_expression;
    assert!(start >= 60_000);
    room.expression(0, 2, start + 139);
    room.handle(0, Request::CrewHello)?;
    room.expression(0, 2, start + 139);
    room.expression(0, 3, start + 140);
    for inbox in &mut inboxes[..2] {
        for (time, expected) in [(start, 1), (start + 140, 3)] {
            let packet = inbox.try_recv()?;
            let Reply::Expression { name, at, level } = serde_json::from_str(packet.to_text()?)?
            else {
                panic!("Unexpected roster or other event")
            };
            assert_eq!((name.as_str(), at, level), ("user0", time, expected));
        }
    }
    assert!(inboxes.iter().all(|inbox| inbox.is_empty()));
    Ok(())
}

struct Session {
    id: u8,
    room: Shared,
    username: String,
}
impl Drop for Session {
    fn drop(&mut self) {
        let mut room = self.room.lock().unwrap();
        room.auth.write().unwrap().remove(&self.username);
        if room.members.contains_key(&self.id) {
            economy::logout(&mut room, self.id);
            room.space_scene(self.id,100,0);
            room.exit_scene(self.id, true);
        }
        if let Some(old) = room.members.remove(&self.id) {
            let _ = room.db.execute(
                "DELETE FROM messages WHERE sender=?1 AND received<file_size",
                [old.user.name.to_lowercase()],
            );
            room.roster(old.space);
            if old.media_space() != old.space {
                room.roster(old.media_space());
            }
        }
    }
}

fn join(
    shared: &Shared,
    req: Request,
    control: mpsc::Sender<Message>,
    audio: mpsc::Sender<Media>,
    video: mpsc::Sender<Media>,
) -> Result<Session> {
    let Request::Account {
        name,
        password,
        register,
        rename,..
    } = req
    else {
        anyhow::bail!("Giriş gerekli.")
    };
    let valid_name = |s: &str| {
        (1..=20).contains(&s.chars().count())
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    };
    let name = name.trim();
    let desired = rename.as_deref().unwrap_or(name).trim();
    ensure!(
        valid_name(name) && valid_name(desired) && !(register && rename.is_some()),
        "Geçersiz kullanıcı adı."
    );
    ensure!(
        (10..=128).contains(&password.chars().count()) && !password.trim().is_empty(),
        "Parola 10–128 karakter olmalı."
    );
    let key = name.to_lowercase();
    let next = desired.to_lowercase();
    const DENIED: &str = "Kullanıcı adı veya parola hatalı.";
    const TAKEN: &str = "Bu kullanıcı adı alınmış.";
    const DB: &str = "Hesap işlemi tamamlanamadı.";
    let stored: Option<(String, String)> = {
        let room = shared.lock().unwrap();
        room.db
            .query_row(
                "SELECT name,password_hash FROM accounts WHERE name_key=?1",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| anyhow::anyhow!(DB))?
    };
    // This runs on a bounded blocking worker, never under the room mutex.
    let hasher = Argon2::default();
    let (display, new_hash) = if register {
        ensure!(stored.is_none(), TAKEN);
        let salt =
            SaltString::encode_b64(&rand::random::<[u8; 16]>()).map_err(|_| anyhow::anyhow!(DB))?;
        let hash = hasher
            .hash_password(password.as_bytes(), &salt)
            .map_err(|_| anyhow::anyhow!(DB))?
            .to_string();
        (name.to_owned(), Some(hash))
    } else {
        let (original, hash) = stored.ok_or_else(|| anyhow::anyhow!(DENIED))?;
        let parsed = PasswordHash::new(&hash).map_err(|_| anyhow::anyhow!(DB))?;
        ensure!(
            hasher.verify_password(password.as_bytes(), &parsed).is_ok(),
            DENIED
        );
        (
            if rename.is_some() {
                desired.to_owned()
            } else {
                original
            },
            None,
        )
    };
    let mut room = shared.lock().unwrap();
    ensure!(
        !room
            .members
            .values()
            .any(|l| l.user.name.to_lowercase() == key),
        "Bu hesap zaten bağlı."
    );
    let id = (0u8..10)
        .find(|id| !room.members.contains_key(id))
        .ok_or_else(|| anyhow::anyhow!("Oda dolu. Aynı anda 10 kişi bağlanabilir."))?;
    if let Some(hash) = new_hash {
        let n=room.db.execute("INSERT INTO accounts(name_key,name,password_hash) VALUES(?1,?2,?3) ON CONFLICT(name_key) DO NOTHING",(&key,&display,&hash)).map_err(|_|anyhow::anyhow!(DB))?;
        ensure!(n == 1, TAKEN);
    } else if rename.is_some() {
        let n = room
            .db
            .execute(
                "UPDATE OR IGNORE accounts SET name_key=?1,name=?2 WHERE name_key=?3",
                (&next, &display, &key),
            )
            .map_err(|_| anyhow::anyhow!(DB))?;
        ensure!(n == 1, TAKEN);
    }
    permissions::ensure_public_owner(&room.db)?;
    let role = room.role_for(PUBLIC, &next)?;
    let name = display;
    let skin = room
        .db
        .query_row(
            "SELECT skin FROM account_skins WHERE name_key=?1",
            [&next],
            |r| r.get::<_, u8>(0),
        )
        .optional()
        .map_err(|_| anyhow::anyhow!(DB))?;
    let username = format!("{:032x}", rand::random::<u128>());
    let pass = format!("{:032x}", rand::random::<u128>());
    control.try_send(json(&Reply::Welcome {
        name: name.clone(),
        id,
        turn_user: username.clone(),
        turn_pass: pass.clone(),
    }))?;
    control.try_send(json(&Reply::Role {
        space: PUBLIC,
        role,
    }))?;
    room.history(PUBLIC, 0, &control)?;
    let photo = room
        .db
        .query_row(
            "SELECT photo FROM account_photos WHERE name_key=?1",
            [&next],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default();
    let user = User {
        id,
        session: rand::random(),
        name: name.to_owned(),
        skin,
        voice: false,
        voice_channel: -1,
        assistance: Some(false),
        server_muted: room.muted_in(PUBLIC, &next)?,
        protected: false,
        voice_rights: VoiceRights::default(),
        presence: Default::default(),
        voice_since: 0,
        muted: false,
        sharing: false,
        watching: false,
    };
    room.auth.write().unwrap().insert(username.clone(), pass);
    room.members.insert(
        id,
        Link {
            hero: None,
            deal: None,
            game_time: 0, desktop:None,game_dirty:Default::default(),
            player: Default::default(),
            anchor: None,
            role,
            user,
            space: PUBLIC,
            text_channel: 0,
            opted_in: false,
            crew: false,
            shared_crew: false,
            last_expression: 0,
            photo,
            control,
            audio,
            video,
        },
    );
    room.roster(PUBLIC);
    room.announce_photo(id, false);
    Ok(Session {
        id,
        room: shared.clone(),
        username,
    })
}

fn update_required(version:&str,latest:&str)->Result<bool>{
    fn number(value:&str)->Result<[u32;3]>{
        let mut it=value.split('.');
        let mut out=[0;3];
        for v in &mut out{*v=it.next().context("Sürüm eksik")?.parse()?;}
        ensure!(it.next().is_none());Ok(out)
    }
    // Legacy clients first learn of updates after login.
    let current=if version.is_empty(){"0.14.4"}else{version};
    Ok(number(current)?<number(latest)?)
}
#[test]
fn enforce_login_version(){
    assert!(update_required("0.14.9","0.14.10").unwrap());
    assert!(!update_required("0.14.10","0.14.9").unwrap());
    assert!(!update_required("0.14.5","0.14.5").unwrap());
    assert!(update_required("","0.14.5").unwrap());
    assert!(update_required("bad","0.14.5").is_err());
}
async fn serve(stream: TcpStream, tls: TlsAcceptor, shared: Shared) -> Result<()> {
    stream.set_nodelay(true)?;
    let limit = Duration::from_secs(10);
    let mut socket = timeout(limit, async {
        let tls = tls.accept(stream).await?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(410000))
            .max_frame_size(Some(410000));
        Ok::<_, anyhow::Error>(accept_async_with_config(tls, Some(config)).await?)
    })
    .await??;
    let hello = timeout(limit, socket.next())
        .await?
        .ok_or_else(|| anyhow::anyhow!("EOF"))??;
    ensure!(hello.len() <= 4096, "Giriş sınırı");
    let request:Request=serde_json::from_str(hello.to_text()?)?;
    let manifest=std::fs::read_to_string("/var/lib/ses-updates/latest.json")?;
    ensure!(manifest.len()<=4096);
    if matches!(request,Request::CheckUpdate){
        socket.send(json(&Reply::Update(manifest))).await?;
        return Ok(());
    }
    if let Request::Account{version,..}=&request{
        let data:serde_json::Value=serde_json::from_str(&manifest)?;
        let latest=data["version"].as_str().context("Sürüm bilgisi eksik")?;
        if update_required(version,latest)?{
            socket.send(json(&Reply::Notice(format!("Tosba {latest} gerekli. Uygulamayı yeniden aç veya github.com/esenoguz/tosba/releases/latest adresinden indir.")))).await?;
            return Ok(());
        }
    }
    let (control, mut commands) = mpsc::channel(160);
    let (audio, mut packets) = mpsc::channel(64);
    let (video, mut frames) = mpsc::channel(1);
    // Serialise credential changes and bound the memory used by Argon2.
    static AUTH_GATE: Semaphore = Semaphore::const_new(1);
    let permit = timeout(Duration::from_secs(8), AUTH_GATE.acquire()).await??;
    let account_room = shared.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        join(&account_room, request, control, audio, video)
    })
    .await?;
    let session = match result {
        Ok(s) => s,
        Err(e) => {
            socket.send(json(&Reply::Notice(e.to_string()))).await?;
            return Ok(());
        }
    };
    let (mut sink, mut source) = socket.split();
    let writer = async {
        let mut ping = tokio::time::interval(Duration::from_secs(10));
        loop {
            let msg = tokio::select! {
                biased;
                Some(c)=commands.recv()=>c,
                _=ping.tick()=>{shared.lock().unwrap().beat(session.id);Message::Ping(crew_ms().to_be_bytes().to_vec().into())},
                Some(a)=packets.recv()=>if shared.lock().unwrap().current_media(session.id,&a){a.packet}else{continue},
                Some(f)=frames.recv()=>if shared.lock().unwrap().current_media(session.id,&f){f.packet}else{continue},
            };
            timeout(limit, sink.send(msg)).await??;
        }
        #[allow(unreachable_code)]
        Ok::<(), anyhow::Error>(())
    };
    let reader = async {
        let mut epoch = Instant::now();
        let (mut requests, mut bytes, mut uploads, mut downloads) = (0, 0, 0, 0);
        while let Some(msg) = timeout(Duration::from_secs(35), source.next()).await? {
            let msg = msg?;
            if epoch.elapsed() >= Duration::from_secs(1) {
                epoch = Instant::now();
                requests = 0;
                bytes = 0;
                uploads = 0;
                downloads = 0;
            }
            match msg {
                Message::Binary(buf) => {
                    bytes += buf.len();
                    ensure!(bytes <= 3_000_000, "limit");
                    shared.lock().unwrap().forward(session.id, &buf);
                }
                Message::Text(s) => {
                    requests += 1;
                    ensure!(
                        requests <= 160 && s.len() <= FILE_CHUNK.div_ceil(3) * 4 + 1024,
                        "limit"
                    );
                    let req = serde_json::from_str::<Request>(&s)?;
                    match &req {
                        Request::Part { .. } => {
                            uploads += 1;
                            ensure!(uploads <= 48, "upload limit");
                        }
                        Request::Download { .. } => {
                            downloads += 1;
                            ensure!(downloads <= 48, "download limit");
                        }
                        _ => {
                            bytes += s.len();
                            ensure!(bytes <= 3_000_000 && s.len() <= 70000, "limit");
                        }
                    }
                    shared.lock().unwrap().handle(session.id, req)?;
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        Ok::<(), anyhow::Error>(())
    };
    tokio::select! { r=writer=>r,r=reader=>r }
}

fn init_schema(db: &mut Connection) -> Result<()> {
    theatre::schema(db)?;
    db.execute(
        "CREATE TABLE IF NOT EXISTS chat (name TEXT NOT NULL, body TEXT NOT NULL)",
        [],
    )?;
    // Foreign keys must be disabled before starting a SQLite table rebuild.
    // This is the only connection; no sessions can start until verification.
    db.execute_batch("PRAGMA foreign_keys=OFF;")?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('spaces') WHERE name='invite')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        tx.execute_batch("CREATE TABLE spaces_next(id INTEGER PRIMARY KEY AUTOINCREMENT,name TEXT NOT NULL);
            INSERT INTO spaces_next(id,name) SELECT id,name FROM spaces;
            UPDATE sqlite_sequence SET seq=max(seq,coalesce((SELECT seq FROM sqlite_sequence WHERE name='spaces'),0))
                WHERE name='spaces_next';
            DROP TABLE spaces;
            ALTER TABLE spaces_next RENAME TO spaces;")?;
    }
    tx.execute_batch("
        CREATE TABLE IF NOT EXISTS accounts (
          name_key TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, password_hash TEXT NOT NULL,
          created_at INTEGER NOT NULL DEFAULT (unixepoch())
        );
        CREATE TABLE IF NOT EXISTS ses_meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
        INSERT OR IGNORE INTO ses_meta(key,value) SELECT 'public_history_start',COALESCE(MAX(rowid),0) FROM chat;
        CREATE TABLE IF NOT EXISTS spaces(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL
        );
        INSERT OR IGNORE INTO spaces(id,name) VALUES(1,'Tosba');
        CREATE TABLE IF NOT EXISTS space_members(
            name_key TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
            space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
            PRIMARY KEY(name_key,space_id)
        );
        CREATE TABLE IF NOT EXISTS account_photos(
            name_key TEXT PRIMARY KEY NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
            photo TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS account_skins(
            name_key TEXT PRIMARY KEY NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
            skin INTEGER NOT NULL CHECK(typeof(skin)='integer' AND skin BETWEEN 0 AND 9)
        );
        CREATE TABLE IF NOT EXISTS space_chat(
            space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            body TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS space_history ON space_chat(space_id);
        CREATE TABLE IF NOT EXISTS channels(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
            name TEXT NOT NULL, voice INTEGER NOT NULL CHECK(voice IN (0,1)),
            UNIQUE(space_id,voice,name)
        );
        CREATE TABLE IF NOT EXISTS channel_chat(
            channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
            name TEXT NOT NULL, body TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS channel_history ON channel_chat(channel_id);
        CREATE TABLE IF NOT EXISTS direct_messages(
            sender TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
            recipient TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
            body TEXT NOT NULL,
            CHECK(sender<>recipient)
        );
        CREATE INDEX IF NOT EXISTS direct_history ON direct_messages(sender,recipient);
        CREATE INDEX IF NOT EXISTS direct_recipient ON direct_messages(recipient,sender);")?;
    ensure!(
        tx.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
            .optional()?
            .is_none(),
        "Veritabanı ilişkileri doğrulanamadı."
    );
    permissions::schema(&tx)?;
    economy::schema(&tx)?;
    messages::schema(&tx)?;
    ensure!(
        tx.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
            .optional()?
            .is_none(),
        "Mesaj ilişkileri doğrulanamadı."
    );
    tx.commit()?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    ensure!(
        db.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, bool>(0))?,
        "Veritabanı ilişkileri etkinleştirilemedi."
    );
    Ok(())
}

pub async fn run() -> Result<()> {
    let tls = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![std::fs::read("/etc/ses/tls.der")?.into()],
            PrivatePkcs8KeyDer::from(std::fs::read("/etc/ses/key.der")?).into(),
        )?;
    let tls = TlsAcceptor::from(Arc::new(tls));
    let auth: Auth = Default::default();
    let _turn = crate::relay::start(auth.clone()).await?;
    let mut db = Connection::open("/var/lib/ses/chat.sqlite")?;
    init_schema(&mut db)?;
    let shared = Arc::new(Mutex::new(Room {
        engine: Default::default(),
        db,
        members: HashMap::new(),
        auth,
    }));
    let games = shared.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut t = 0u64;
        loop {
            ticker.tick().await;
            t += 1;
            let mut room = games.lock().unwrap();
            if !room
                .members
                .values()
                .any(rpg::visible)
            {
                room.engine = Default::default();
                continue;
            }
            if let Err(e) = rpg::tick(&mut room) {
                eprintln!("rpg {e}")
            }
            if t % 10 == 0 {
                economy::checkpoint(&room)
            }
        }
    });
    let cleanup = shared.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let room = cleanup.lock().unwrap();
            let _ = room.db.execute(
                "DELETE FROM messages WHERE received<file_size AND changed_at<unixepoch()-120",
                [],
            );
        }
    });
    let listener = TcpListener::bind(("127.0.0.1", 8443)).await?;
    let slots = Arc::new(Semaphore::new(24));
    loop {
        let (stream, _) = listener.accept().await?;
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let task = serve(stream, tls.clone(), shared.clone());
        tokio::spawn(async move {
            let _guard = permit;
            let _ = task.await;
        });
    }
}
