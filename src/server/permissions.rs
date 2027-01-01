use super::*;

pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS voice_mutes(space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,name_key TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,PRIMARY KEY(space_id,name_key));
CREATE TABLE IF NOT EXISTS voice_rights(space_id INTEGER PRIMARY KEY REFERENCES spaces(id) ON DELETE CASCADE, admins INTEGER NOT NULL, members INTEGER NOT NULL, readers INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS space_roles(
        space_id INTEGER NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
        name_key TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
        role TEXT NOT NULL CHECK(role IN ('owner','admin','member','readonly')),
        PRIMARY KEY(space_id,name_key)
    );
    CREATE UNIQUE INDEX IF NOT EXISTS one_owner ON space_roles(space_id) WHERE role='owner';
    INSERT OR IGNORE INTO space_roles(space_id,name_key,role)
        SELECT m.space_id,m.name_key,'owner' FROM space_members m
        WHERE m.space_id<>1 AND m.rowid IN (SELECT min(rowid) FROM space_members GROUP BY space_id);")?;
    ensure_public_owner(db)
}

pub(super) fn ensure_public_owner(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO space_roles(space_id,name_key,role)
        SELECT 1,name_key,'owner' FROM accounts
        WHERE NOT EXISTS(SELECT 1 FROM space_roles WHERE space_id=1 AND role='owner')
        ORDER BY rowid LIMIT 1",
        [],
    )?;
    Ok(())
}

fn parse_role(value: &str) -> Role {
    match value {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        "readonly" => Role::ReadOnly,
        _ => Role::Member,
    }
}

impl Link {
    pub(super) fn can_manage(&self) -> bool {
        matches!(self.role, Role::Owner | Role::Admin)
    }
}

impl Room {
    pub(super) fn muted_in(&self, space: i64, key: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM voice_mutes WHERE space_id=? AND name_key=?)",
            (space, key),
            |r| r.get(0),
        )?)
    }
    pub(super) fn voice_rights(&self, space: i64) -> Result<VoiceRights> {
        Ok(self
            .db
            .query_row(
                "SELECT admins,members,readers FROM voice_rights WHERE space_id=?",
                [space],
                |r| Ok(VoiceRights([r.get(0)?, r.get(1)?, r.get(2)?])),
            )
            .optional()?
            .unwrap_or_default())
    }
    pub(super) fn set_voice_right(
        &mut self,
        id: u8,
        space: i64,
        role: Role,
        bit: u8,
        on: bool,
    ) -> Result<()> {
        let a = &self.members[&id];
        if a.space != space
            || a.role != Role::Owner
            || role == Role::Owner
            || !matches!(bit, 1 | 2 | 4)
        {
            return a.notice("Bu yetkiyi yalnızca sunucu sahibi değiştirebilir.");
        }
        let VoiceRights(mut masks) = self.voice_rights(space)?;
        let m = &mut masks[match role {
            Role::Admin => 0,
            Role::Member => 1,
            _ => 2,
        }];
        if on {
            *m |= bit
        } else {
            *m &= !bit
        }
        self.db.execute(
            "INSERT OR REPLACE INTO voice_rights VALUES(?,?,?,?)",
            (space, masks[0], masks[1], masks[2]),
        )?;
        self.roster(space);
        Ok(())
    }
    pub(super) fn moderate(
        &mut self,
        id: u8,
        target: u8,
        session: u64,
        op: VoiceAdmin,
    ) -> Result<()> {
        let a = &self.members[&id];
        let space = a.space;
        let bit = match op {
            VoiceAdmin::Mute(_) => 1,
            VoiceAdmin::Disconnect => 2,
            VoiceAdmin::Move(_) => 4,
        };
        if self.voice_rights(space)?.mask(a.role) & bit == 0
            || id == target
            || !self.members.get(&target).is_some_and(|t| {
                t.media_space() == space
                    && t.user.session == session
                    && t.user.voice
                    && t.media_role() != Role::Owner
                    && (t.media_role() != Role::Admin || a.role == Role::Owner)
            })
        {
            return a.notice("Yetkin yok veya üye ses kanalından ayrıldı.");
        }
        let to = match op {
            VoiceAdmin::Mute(b) => {
                let key = self.members[&target].user.name.to_lowercase();
                self.db.execute(
                    if b {
                        "INSERT OR IGNORE INTO voice_mutes VALUES(?,?)"
                    } else {
                        "DELETE FROM voice_mutes WHERE space_id=? AND name_key=?"
                    },
                    (space, key),
                )?;
                self.members.get_mut(&target).unwrap().user.server_muted = b;
                self.show(&self.members[&target], if b { 49 } else { 50 }, None);
                self.roster(space);
                return self.members[&target].notice(if b {
                    "Sunucuda susturuldun."
                } else {
                    "Sunucu susturması kaldırıldı."
                });
            }
            VoiceAdmin::Disconnect => -1,
            VoiceAdmin::Move(c)
                if c >= 0
                    && self.channel_valid(space, c, true)?
                    && self.members[&target].user.voice_channel != c =>
            {
                c
            }
            _ => return a.notice("Geçersiz ses kanalı."),
        };
        let u = &mut self.members.get_mut(&target).unwrap().user;
        u.sharing = false;
        u.watching = false;
        if to < 0 && self.members[&target].anchor.is_some() {
            self.release_anchor(target)?;
            self.roster(self.members[&target].space);
            self.roster(space);
        } else {
            self.enter_voice(target, to);
        }
        self.members[&target].notice(if to < 0 {
            "Ses kanalından çıkarıldın."
        } else {
            "Başka bir ses kanalına taşındın."
        })
    }

    pub(super) fn role_for(&self, space: i64, key: &str) -> Result<Role> {
        let role = self
            .db
            .query_row(
                "SELECT role FROM space_roles WHERE space_id=?1 AND name_key=?2",
                (space, key),
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(role.as_deref().map(parse_role).unwrap_or_default())
    }

    pub(super) fn admin(&self, id: u8) -> Result<()> {
        let actor = &self.members[&id];
        if !actor.can_manage() {
            return actor.notice("Bu işlem için yönetici yetkisi gerekiyor.");
        }
        let mut stmt=self.db.prepare_cached(
            "SELECT a.name,coalesce(r.role,'member') FROM accounts a
             LEFT JOIN space_roles r ON r.name_key=a.name_key AND r.space_id=?1
             WHERE ?1=1 OR EXISTS(SELECT 1 FROM space_members m WHERE m.space_id=?1 AND m.name_key=a.name_key)
             ORDER BY CASE r.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 ELSE 2 END,a.name_key LIMIT 500"
        )?;
        let rows = stmt.query_map([actor.space], |row| {
            Ok((row.get(0)?, parse_role(&row.get::<_, String>(1)?)))
        })?;
        actor.send(Reply::Admin {
            space: actor.space,
            members: rows.collect::<rusqlite::Result<_>>()?,
        })
    }

    pub(super) fn rename_space(&self, id: u8, name: &str) -> Result<()> {
        let actor = &self.members[&id];
        if actor.role != Role::Owner {
            return actor.notice("Sunucu adını yalnızca sahibi değiştirebilir.");
        }
        let name = name.trim();
        if !(1..=32).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return actor.notice("Sunucu adı 1–32 karakter olmalı.");
        }
        self.db
            .execute("UPDATE spaces SET name=?1 WHERE id=?2", (name, actor.space))?;
        for online in self.members.values().filter(|l| l.opted_in) {
            let items = self.spaces(&online.user.name.to_lowercase())?;
            if items.iter().any(|s| s.id == actor.space) {
                let _ = online.send(Reply::Membership(items));
            }
        }
        actor.notice("Sunucu adı güncellendi.")
    }

    pub(super) fn set_role(&mut self, id: u8, name: &str, role: Role) -> Result<()> {
        let actor = &self.members[&id];
        if actor.role != Role::Owner {
            return actor.notice("Rolleri yalnızca sunucu sahibi değiştirebilir.");
        }
        let space = actor.space;
        let key = name.trim().to_lowercase();
        if self.account(name)?.is_none() || !self.spaces(&key)?.iter().any(|s| s.id == space) {
            return actor.notice("Üye bulunamadı.");
        }
        let db_role = match role {
            Role::Owner => return actor.notice("Sunucu sahibi değiştirilemez."),
            Role::Admin => "admin",
            Role::Member => "member",
            Role::ReadOnly => "readonly",
        };
        if self.role_for(space, &key)? == Role::Owner {
            return actor.notice("Sunucu sahibi değiştirilemez.");
        }
        self.db.execute(
            "INSERT INTO space_roles(space_id,name_key,role) VALUES (?1,?2,?3)
            ON CONFLICT(space_id,name_key) DO UPDATE SET role=excluded.role",
            (space, &key, db_role),
        )?;
        if let Some(target) = self.members.values_mut().find(|l| {
            (l.space == space || l.media_space() == space) && l.user.name.to_lowercase() == key
        }) {
            let id = target.user.id;
            let chat = target.space;
            let media = target.media_space();
            if chat == space {
                target.role = role;
                let _ = target.send(Reply::Role { space, role });
            }
            if media == space {
                if let Some(anchor) = &mut target.anchor {
                    anchor.1 = role;
                }
                if role == Role::ReadOnly {
                    target.user.session = rand::random();
                    target.user.voice = false;
                    target.user.voice_channel = -1;
                    target.user.voice_since = 0;
                    target.user.sharing = false;
                    target.user.watching = false;
                    if chat != space {
                        self.release_anchor(id)?;
                        self.roster(chat);
                    }
                }
            }
            if role == Role::ReadOnly && chat == space {
                self.cancel_channel_upload(id)?;
            }
        }
        self.roster(space);
        self.admin(id)
    }
}
