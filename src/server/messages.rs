use super::*;

pub(super) fn schema(db: &Connection) -> Result<()> {
    // Stable IDs are shared by every conversation. Only the FK, never a
    // displayed name, is used to authorize deletion. The enclosing schema
    // transaction retires copied rows together with their migration.
    db.execute_batch("CREATE TABLE IF NOT EXISTS messages(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        space_id INTEGER REFERENCES spaces(id) ON DELETE CASCADE,
        channel_id INTEGER REFERENCES channels(id) ON DELETE CASCADE,
        sender TEXT REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
        recipient TEXT REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
        author TEXT NOT NULL,body TEXT NOT NULL,
        file_name TEXT,file_size INTEGER NOT NULL DEFAULT 0,received INTEGER NOT NULL DEFAULT 0,
        changed_at INTEGER NOT NULL DEFAULT (unixepoch()),
        CHECK((space_id IS NOT NULL AND recipient IS NULL) OR
              (space_id IS NULL AND channel_id IS NULL AND sender IS NOT NULL AND recipient IS NOT NULL AND sender<>recipient)),
        CHECK(received BETWEEN 0 AND file_size AND file_size BETWEEN 0 AND 20971520)
    );
    CREATE INDEX IF NOT EXISTS posts_by_channel ON messages(space_id,channel_id,id);
    CREATE INDEX IF NOT EXISTS posts_by_sender ON messages(sender,recipient,id);
    CREATE INDEX IF NOT EXISTS posts_by_recipient ON messages(recipient,sender,id);
    CREATE INDEX IF NOT EXISTS files_by_owner ON messages(sender,file_size) WHERE file_size>0;
    CREATE UNIQUE INDEX IF NOT EXISTS one_upload ON messages(sender) WHERE received<file_size;
    CREATE TABLE IF NOT EXISTS message_parts(
        message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        offset INTEGER NOT NULL, data BLOB NOT NULL CHECK(length(data) BETWEEN 1 AND 196608),
        PRIMARY KEY(message_id,offset)
    ) WITHOUT ROWID;
    INSERT INTO messages(space_id,sender,author,body)
        SELECT 1,a.name_key,c.name,c.body FROM chat c LEFT JOIN accounts a ON a.name=c.name
        WHERE c.rowid>(SELECT value FROM ses_meta WHERE key='public_history_start') ORDER BY c.rowid;
    DELETE FROM chat WHERE rowid>(SELECT value FROM ses_meta WHERE key='public_history_start');
    INSERT INTO messages(space_id,sender,author,body)
        SELECT c.space_id,a.name_key,c.name,c.body FROM space_chat c LEFT JOIN accounts a ON a.name=c.name ORDER BY c.rowid;
    DELETE FROM space_chat;
    INSERT INTO messages(space_id,channel_id,sender,author,body)
        SELECT h.space_id,h.id,a.name_key,c.name,c.body FROM channel_chat c
        JOIN channels h ON h.id=c.channel_id LEFT JOIN accounts a ON a.name=c.name ORDER BY c.rowid;
    DELETE FROM channel_chat;
    INSERT INTO messages(sender,recipient,author,body)
        SELECT d.sender,d.recipient,a.name,d.body FROM direct_messages d JOIN accounts a ON a.name_key=d.sender ORDER BY d.rowid;
    DELETE FROM direct_messages;
    DELETE FROM message_parts WHERE message_id IN(SELECT id FROM messages WHERE received<file_size);
    DELETE FROM messages WHERE received<file_size;")?;
    Ok(())
}

fn post(row: &rusqlite::Row<'_>) -> rusqlite::Result<Post> {
    let size: u64 = row.get(4)?;
    Ok(Post {
        id: row.get(0)?,
        name: row.get(1)?,
        text: row.get(2)?,
        file: if size > 0 {
            Some(Attachment {
                name: row.get(3)?,
                size,
            })
        } else {
            None
        },
    })
}

impl Link {
    pub(super) fn at_channel(&self, space: i64, channel: i64) -> bool {
        self.space == space && self.text_channel == channel
    }
}

impl Room {
    pub(super) fn history(
        &self,
        space: i64,
        channel: i64,
        control: &mpsc::Sender<Message>,
    ) -> Result<()> {
        let mut stmt = self.db.prepare_cached(
            "SELECT m.id,coalesce(a.name,m.author),m.body,m.file_name,m.file_size FROM messages m
             LEFT JOIN accounts a ON a.name_key=m.sender
             WHERE m.space_id=?1 AND m.channel_id IS nullif(?2,0) AND m.received=m.file_size
             ORDER BY m.id DESC LIMIT 100",
        )?;
        let posts = stmt
            .query_map((space, channel), post)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for item in posts.into_iter().rev() {
            control.try_send(json(&Reply::Past(item)))?;
        }
        Ok(())
    }

    pub(super) fn open_dm(&self, id: u8, name: &str) -> Result<()> {
        let link = &self.members[&id];
        let Some(peer) = self.account(name)? else {
            return link.notice("Kullanıcı bulunamadı.");
        };
        if peer == link.user.name {
            return link.notice("Kendine mesaj gönderemezsin.");
        }
        let mut stmt = self.db.prepare_cached(
            "SELECT m.id,a.name,m.body,m.file_name,m.file_size FROM messages m
             JOIN accounts a ON a.name_key=m.sender
             WHERE ((m.sender=?1 AND m.recipient=?2) OR (m.sender=?2 AND m.recipient=?1))
             AND m.received=m.file_size ORDER BY m.id DESC LIMIT 100",
        )?;
        let mut items = stmt
            .query_map((link.user.name.to_lowercase(), peer.to_lowercase()), post)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        items.reverse();
        link.send(Reply::DmHistory { peer, items })
    }

    pub(super) fn send_text(&self, id: u8, peer: Option<&str>, text: &str) -> Result<()> {
        let l = &self.members[&id];
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 1000 || text.contains('\0') {
            return l.notice("Mesaj 1–1000 karakter olmalı.");
        }
        let target = if let Some(peer) = peer {
            let Some(name) = self.account(peer)? else {
                return l.notice("Kullanıcı bulunamadı.");
            };
            if l.user.name == name {
                return l.notice("Kendine mesaj gönderemezsin.");
            }
            Some(name)
        } else {
            if l.role == Role::ReadOnly {
                return l.notice("Bu sunucuda yalnızca okuma yetkin var.");
            }
            None
        };
        let message_id = self.new_message(l, target.as_deref(), text, None, 0)?;
        self.deliver(
            l,
            target,
            Post {
                id: message_id,
                name: l.user.name.clone(),
                text: text.to_owned(),
                file: None,
            },
        )
    }

    pub(super) fn new_message(
        &self,
        link: &Link,
        target: Option<&str>,
        text: &str,
        file: Option<&str>,
        size: u64,
    ) -> Result<i64> {
        let space = target.is_none().then_some(link.space);
        let channel = space.and_then(|_| (link.text_channel != 0).then_some(link.text_channel));
        self.db.execute("INSERT INTO messages(space_id,channel_id,sender,recipient,author,body,file_name,file_size)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",(space,channel,link.user.name.to_lowercase(),target.map(str::to_lowercase),&link.user.name,text,file,size))?;
        Ok(self.db.last_insert_rowid())
    }

    pub(super) fn deliver(&self, link: &Link, target: Option<String>, post: Post) -> Result<()> {
        if let Some(peer) = target {
            if let Some(other) = self.members.values().find(|l| l.user.name == peer) {
                // Broadcast only a gesture to this voice room. Never serialize the post here.
                if link.user.voice && other.user.voice && link.shares_lobby(other) {
                    self.show(link, 31 + (crew_ms() % 10) as u8, Some(other.user.id));
                    let gesture = json(&Reply::Whisper {
                        from: link.user.name.clone(),
                        to: peer.clone(),
                        at: crew_ms(),
                    });
                    for viewer in self
                        .members
                        .values()
                        .filter(|l| l.shared_crew && l.user.voice && l.shares_lobby(link))
                    {
                        let _ = viewer.control.try_send(gesture.clone());
                    }
                }
                let _ = other.send(Reply::Direct {
                    peer: link.user.name.clone(),
                    post: post.clone(),
                });
            }
            return link.send(Reply::Direct { peer, post });
        }
        self.chat_scene(link, &post);
        let packet = json(&Reply::Chat(post.clone()));
        for other in self.members.values().filter(|l| l.space == link.space) {
            if other.text_channel == link.text_channel {
                let _ = other.control.try_send(packet.clone());
            } else if mentions(&post.text, &other.user.name) {
                let _ = other.send(Reply::Mention(link.text_channel));
            }
        }
        Ok(())
    }

    pub(super) fn delete_message(&self, id: u8, message_id: i64) -> Result<()> {
        let l = &self.members[&id];
        let me = l.user.name.to_lowercase();
        let deleted = self
            .db
            .query_row(
                "DELETE FROM messages WHERE id=?1 AND received=file_size AND (
                (recipient IS NOT NULL AND sender=?2) OR
                (space_id=?3 AND channel_id IS nullif(?4,0) AND (sender=?2 OR ?5)))
                RETURNING recipient",
                (message_id, &me, l.space, l.text_channel, l.can_manage()),
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?;
        let Some(target) = deleted else {
            return l.notice("Bu mesajı silemezsin.");
        };
        if target.is_none() && l.media_space() == l.space {
            self.show(l, 56, None);
        }
        for other in self.members.values() {
            let visible = match &target {
                Some(peer) => other.user.id == id || other.user.name.to_lowercase() == *peer,
                None => other.at_channel(l.space, l.text_channel),
            };
            if visible {
                let _ = other.send(Reply::Deleted(message_id));
            }
        }
        Ok(())
    }
}
