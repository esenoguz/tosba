use crate::wire::*;
use anyhow::{Result, ensure};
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

struct Media {
    from: u8,
    source: u64,
    target: u64,
    packet: Message,
}

struct Link {
    user: User,
    space: i64,
    opted_in: bool,
    photo: String,
    control: mpsc::Sender<Message>,
    audio: mpsc::Sender<Media>,
    video: mpsc::Sender<Media>,
}

struct Room {
    db: Connection,
    members: HashMap<u8, Link>,
    history_start: i64,
    auth: Auth,
}

impl Room {
    fn broadcast(&self, space: i64, event: Reply) {
        let packet = json(&event);
        for link in self.members.values().filter(|l| l.space == space) {
            let _ = link.control.try_send(packet.clone());
        }
    }

    fn roster(&mut self, space: i64) {
        if !self
            .members
            .values()
            .any(|l| l.space == space && l.user.sharing)
        {
            for link in self.members.values_mut().filter(|l| l.space == space) {
                link.user.watching = false;
            }
        }
        self.broadcast(space, self.users(space));
    }

    fn users(&self, space: i64) -> Reply {
        let mut users: Vec<_> = self
            .members
            .values()
            .filter(|l| l.space == space)
            .map(|l| l.user.clone())
            .collect();
        users.sort_by_key(|u| u.id);
        Reply::Users(users)
    }

    fn handle(&mut self, id: u8, req: Request) -> Result<()> {
        let Some(link) = self.members.get(&id) else {
            return Ok(());
        };
        let user = link.user.clone();
        let space = link.space;
        match req {
            Request::CheckUpdate => {
                if let Ok(manifest) = std::fs::read_to_string("/var/lib/ses-updates/latest.json") {
                    if manifest.len() < 4096 {
                        link.control.try_send(json(&Reply::Update(manifest)))?;
                    }
                }
            }
            Request::Spaces
            | Request::CreateSpace(_)
            | Request::JoinSpace(_)
            | Request::SwitchSpace(_) => {
                return self.change_space(id, req);
            }
            Request::Photo(photo) => return self.set_photo(id, photo),
            Request::Chat(text) => {
                let text = text.trim();
                if text.is_empty() || text.chars().count() > 1000 || text.contains('\0') {
                    return Ok(());
                }
                if space == PUBLIC {
                    self.db.execute(
                        "INSERT INTO chat (name, body) VALUES (?1, ?2)",
                        (&user.name, text),
                    )?;
                } else {
                    self.db.execute(
                        "INSERT INTO space_chat(space_id,name,body) VALUES (?1,?2,?3)",
                        (space, &user.name, text),
                    )?;
                }
                self.broadcast(space, Reply::Chat(user.name, text.to_owned()));
                return Ok(());
            }
            Request::Signal(destination, session, value) => {
                if destination != id && value.len() <= 65536 {
                    if let Some(remote) = self.members.get(&destination) {
                        if remote.space == space && remote.user.session == session {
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
                    .any(|l| l.space == space && l.user.sharing) =>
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
                        .any(|l| l.space == space && l.user.sharing) => {}
            _ => {
                let u = &mut self.members.get_mut(&id).unwrap().user;
                match req {
                    Request::Voice(b) => u.voice = b,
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
        self.roster(space);
        Ok(())
    }

    fn forward(&self, id: u8, buf: &[u8]) {
        let Some((kind, mask, seq, body)) = unpack(buf) else {
            return;
        };
        let Some(sender) = self.members.get(&id) else {
            return;
        };
        let source = &sender.user;
        if (kind == VOICE && (!source.voice || source.muted)) || (kind == SCREEN && !source.sharing)
        {
            return;
        }
        let msg = Message::binary(media(kind, id.into(), seq, body));
        for (&other, link) in &self.members {
            if other == id || link.space != sender.space || mask & (1 << other) == 0 {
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
        src.space == dest.space && src.user.session == msg.source && dest.user.session == msg.target
    }
}

impl Room {
    fn history(&self, space: i64, control: &mpsc::Sender<Message>) -> Result<()> {
        let (query, parameter) = if space == PUBLIC {
            (
                "SELECT name,body FROM (SELECT rowid,name,body FROM chat WHERE rowid>?1 ORDER BY rowid DESC LIMIT 100) ORDER BY rowid",
                self.history_start,
            )
        } else {
            (
                "SELECT name,body FROM (SELECT rowid,name,body FROM space_chat WHERE space_id=?1 ORDER BY rowid DESC LIMIT 100) ORDER BY rowid",
                space,
            )
        };
        let mut stmt = self.db.prepare_cached(query)?;
        for item in stmt.query_map([parameter], |row| Ok(Reply::Chat(row.get(0)?, row.get(1)?)))? {
            control.try_send(json(&item?))?;
        }
        Ok(())
    }

    fn spaces(&self, key: &str) -> Result<Vec<Space>> {
        let mut stmt = self.db.prepare_cached(
            "SELECT id,name,invite FROM spaces
             WHERE id=1 OR id IN (SELECT space_id FROM space_members WHERE name_key=?1)
             ORDER BY id",
        )?;
        let items = stmt.query_map([key], |row| {
            Ok(Space {
                id: row.get(0)?,
                name: row.get(1)?,
                invite: row.get(2)?,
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
                let invite = format!("{:024x}", rand::random::<u128>() >> 32);
                let tx = self.db.transaction()?;
                tx.execute(
                    "INSERT INTO spaces(name,invite) VALUES (?1,?2)",
                    (name, invite),
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO space_members(space_id,name_key) VALUES (?1,?2)",
                    (id, key),
                )?;
                tx.commit()?;
                id
            }
            Request::JoinSpace(code) => {
                let code = code.trim();
                ensure!(
                    code.len() == 24 && code.bytes().all(|c| c.is_ascii_hexdigit()),
                    "Geçersiz sunucu kodu."
                );
                let id = self
                    .db
                    .query_row(
                        "SELECT id FROM spaces WHERE invite=?1 AND id<>1",
                        [code.to_ascii_lowercase()],
                        |row| row.get::<_, i64>(0),
                    )
                    .optional()?
                    .ok_or_else(|| anyhow::anyhow!("Geçersiz sunucu kodu."))?;
                if !items.iter().any(|s| s.id == id) {
                    ensure!(
                        items.len() < MAX_SPACES,
                        "En fazla 8 sunucuya katılabilirsin."
                    );
                    self.db.execute(
                        "INSERT INTO space_members(space_id,name_key) VALUES (?1,?2)",
                        (id, key),
                    )?;
                }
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
        let link = self.members.get_mut(&id).unwrap();
        link.opted_in = true;
        if active != old {
            link.space = active;
            link.user.session = rand::random();
            link.user.voice = false;
            link.user.sharing = false;
            link.user.watching = false;
            self.roster(old);
            self.history(active, &control)?;
            self.roster(active);
            self.announce_photo(id, false);
        } else {
            control.try_send(json(&self.users(active)))?;
        }
        if initial || active != old {
            self.photos(id)?;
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
        let (query, param) = if link.space == PUBLIC {
            (
                "SELECT DISTINCT name FROM (SELECT name FROM chat WHERE rowid>?1 ORDER BY rowid DESC LIMIT 100)",
                self.history_start,
            )
        } else {
            (
                "SELECT DISTINCT name FROM (SELECT name FROM space_chat WHERE space_id=?1 ORDER BY rowid DESC LIMIT 100)",
                link.space,
            )
        };
        let mut names: std::collections::HashSet<_> = self
            .members
            .values()
            .filter(|l| l.space == link.space)
            .map(|l| l.user.name.clone())
            .collect();
        let mut stmt = self.db.prepare_cached(query)?;
        for name in stmt.query_map([param], |r| r.get::<_, String>(0))? {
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

struct Session {
    id: u8,
    room: Shared,
    username: String,
}
impl Drop for Session {
    fn drop(&mut self) {
        let mut room = self.room.lock().unwrap();
        room.auth.write().unwrap().remove(&self.username);
        if let Some(old) = room.members.remove(&self.id) {
            room.roster(old.space);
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
        rename,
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
    let name = display;
    let username = format!("{:032x}", rand::random::<u128>());
    let pass = format!("{:032x}", rand::random::<u128>());
    control.try_send(json(&Reply::Welcome {
        name: name.clone(),
        id,
        turn_user: username.clone(),
        turn_pass: pass.clone(),
    }))?;
    room.history(PUBLIC, &control)?;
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
        voice: false,
        muted: false,
        sharing: false,
        watching: false,
    };
    room.auth.write().unwrap().insert(username.clone(), pass);
    room.members.insert(
        id,
        Link {
            user,
            space: PUBLIC,
            opted_in: false,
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
    let request = serde_json::from_str(hello.to_text()?)?;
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
                _=ping.tick()=>Message::Ping(Default::default()),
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
        let (mut requests, mut bytes) = (0, 0);
        while let Some(msg) = timeout(Duration::from_secs(35), source.next()).await? {
            let msg = msg?;
            if epoch.elapsed() >= Duration::from_secs(1) {
                epoch = Instant::now();
                requests = 0;
                bytes = 0;
            }
            bytes += msg.len();
            ensure!(bytes <= 3_000_000, "limit");
            match msg {
                Message::Binary(buf) => shared.lock().unwrap().forward(session.id, &buf),
                Message::Text(s) => {
                    requests += 1;
                    ensure!(requests <= 120 && s.len() <= 70000, "limit");
                    shared
                        .lock()
                        .unwrap()
                        .handle(session.id, serde_json::from_str(&s)?)?;
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        Ok::<(), anyhow::Error>(())
    };
    tokio::select! { r=writer=>r,r=reader=>r }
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
    let db = Connection::open("/var/lib/ses/chat.sqlite")?;
    db.execute(
        "CREATE TABLE IF NOT EXISTS chat (name TEXT NOT NULL, body TEXT NOT NULL)",
        [],
    )?;
    db.execute_batch("PRAGMA foreign_keys=ON;
        BEGIN IMMEDIATE;
        CREATE TABLE IF NOT EXISTS accounts (
          name_key TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, password_hash TEXT NOT NULL,
          created_at INTEGER NOT NULL DEFAULT (unixepoch())
        );
        CREATE TABLE IF NOT EXISTS ses_meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
        INSERT OR IGNORE INTO ses_meta(key,value) SELECT 'public_history_start',COALESCE(MAX(rowid),0) FROM chat;
        CREATE TABLE IF NOT EXISTS spaces(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            invite TEXT NOT NULL UNIQUE
        );
        INSERT OR IGNORE INTO spaces(id,name,invite) VALUES(1,'Tosba','');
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
        CREATE TABLE IF NOT EXISTS space_chat(
            space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            body TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS space_history ON space_chat(space_id);
        COMMIT;")?;
    let history_start = db.query_row(
        "SELECT value FROM ses_meta WHERE key='public_history_start'",
        [],
        |row| row.get(0),
    )?;
    let shared = Arc::new(Mutex::new(Room {
        db,
        members: HashMap::new(),
        history_start,
        auth,
    }));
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
