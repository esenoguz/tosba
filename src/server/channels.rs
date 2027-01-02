use super::*;

impl Link {
    pub(super) fn media_space(&self) -> i64 {
        self.anchor.map_or(self.space, |a| a.0)
    }
    pub(super) fn media_role(&self) -> Role {
        self.anchor.map_or(self.role, |a| a.1)
    }
    // Users not in voice may still watch or share in the default screen lobby.
    pub(super) fn lobby(&self) -> i64 {
        self.user.voice_channel.max(0)
    }
    pub(super) fn shares_lobby(&self, other: &Link) -> bool {
        self.media_space() == other.media_space() && self.lobby() == other.lobby()
    }
    pub(super) fn can_signal(&self, other: &Link) -> bool {
        self.media_role() != Role::ReadOnly
            && other.media_role() != Role::ReadOnly
            && self.shares_lobby(other)
            && (self.user.voice && other.user.voice
                || self.user.sharing && other.user.watching
                || other.user.sharing && self.user.watching)
    }
    pub(super) fn send(&self, reply: Reply) -> Result<()> {
        self.control.try_send(json(&reply))?;
        Ok(())
    }
    pub(super) fn notice(&self, text: &str) -> Result<()> {
        self.send(Reply::Notice(text.to_owned()))
    }
}

impl Room {
    pub(super) fn account(&self, name: &str) -> Result<Option<String>> {
        if !(1..=20).contains(&name.trim().chars().count()) {
            return Ok(None);
        }
        Ok(self
            .db
            .query_row(
                "SELECT name FROM accounts WHERE name_key=?1",
                [name.trim().to_lowercase()],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub(super) fn add_member(&self, id: u8, name: &str) -> Result<()> {
        let sender = &self.members[&id];
        if !sender.can_manage() {
            return sender.notice("Üye eklemek için yönetici yetkisi gerekiyor.");
        }
        if sender.space == PUBLIC {
            return sender.notice("Genel sunucuya herkes erişebilir.");
        }
        let Some(target) = self.account(name)? else {
            return sender.notice("Kullanıcı bulunamadı.");
        };
        let key = target.to_lowercase();
        let spaces = self.spaces(&key)?;
        if spaces.iter().any(|s| s.id == sender.space) {
            return sender.notice("Kullanıcı zaten bu sunucuda.");
        }
        if spaces.len() >= MAX_SPACES {
            return sender.notice("Kullanıcının sunucu sınırı dolu.");
        }
        self.db.execute(
            "INSERT INTO space_members(space_id,name_key) VALUES (?1,?2)",
            (sender.space, &key),
        )?;
        // Membership is not a switch acknowledgement. The new member keeps
        // their current text view, voice channel, and media session.
        if let Some(link) = self
            .members
            .values()
            .find(|l| l.opted_in && l.user.name == target)
        {
            let _ = link.send(Reply::Membership(self.spaces(&key)?));
        }
        sender.notice(&format!("{target} sunucuya eklendi."))?;
        self.admin(id)
    }

    fn channels(&self, space: i64) -> Result<Vec<Channel>> {
        let mut stmt = self
            .db
            .prepare_cached("SELECT id,name,voice FROM channels WHERE space_id=?1 ORDER BY id")?;
        let rows = stmt.query_map([space], |r| {
            Ok(Channel {
                id: r.get(0)?,
                name: r.get(1)?,
                voice: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn send_channels(&self, id: u8) -> Result<()> {
        let l = &self.members[&id];
        l.send(Reply::Channels {
            active: l.text_channel,
            items: self.channels(l.space)?,
        })
    }

    pub(super) fn channel_valid(&self, space: i64, channel: i64, voice: bool) -> Result<bool> {
        if channel <= 0 {
            return Ok(channel == 0);
        }
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM channels WHERE id=?1 AND space_id=?2 AND voice=?3)",
            (channel, space, voice),
            |r| r.get(0),
        )?)
    }

    fn text_error(&self, id: u8, message: &str) -> Result<()> {
        let l = &self.members[&id];
        l.notice(message)?;
        l.send(Reply::TextReady(l.text_channel))?;
        self.send_channels(id)
    }

    pub(super) fn create_channel(&mut self, id: u8, name: &str, voice: bool) -> Result<()> {
        if !self.members[&id].can_manage() {
            return self.text_error(id, "Kanal açmak için yönetici yetkisi gerekiyor.");
        }
        let name = name.trim();
        if !(1..=32).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return self.text_error(id, "Kanal adı 1–32 karakter olmalı.");
        }
        let space = self.members[&id].space;
        let channels = self.channels(space)?;
        let same_kind = channels.iter().filter(|c| c.voice == voice);
        if same_kind.clone().count() >= 12 {
            return self.text_error(id, "Bu türden en fazla 12 özel kanal açılabilir.");
        }
        let folded = name.to_lowercase();
        if folded == "genel"
            || same_kind
                .into_iter()
                .any(|c| c.name.to_lowercase() == folded)
        {
            return self.text_error(id, "Bu kanal adı kullanımda.");
        }
        self.db.execute(
            "INSERT INTO channels(space_id,name,voice) VALUES (?1,?2,?3)",
            (space, name, voice),
        )?;
        let new_id = self.db.last_insert_rowid();
        if !voice {
            self.cancel_channel_upload(id)?;
        }
        let l = self.members.get_mut(&id).unwrap();
        if !voice {
            l.text_channel = new_id;
        }
        l.send(Reply::TextReady(l.text_channel))?;
        let items = self.channels(space)?;
        for (&other, link) in &self.members {
            if other != id && link.space == space && link.opted_in {
                let _ = link.send(Reply::Channels {
                    active: link.text_channel,
                    items: items.clone(),
                });
            }
        }
        let l = &self.members[&id];
        l.send(Reply::Channels {
            active: l.text_channel,
            items,
        })
    }

    pub(super) fn open_text(&mut self, id: u8, channel: i64) -> Result<()> {
        let space = self.members[&id].space;
        if !self.channel_valid(space, channel, false)? {
            return self.text_error(id, "Metin kanalı bulunamadı.");
        }
        if self.members[&id].text_channel != channel {
            self.cancel_channel_upload(id)?;
        }
        let l = self.members.get_mut(&id).unwrap();
        l.text_channel = channel;
        l.send(Reply::TextReady(channel))?;
        self.send_channels(id)?;
        self.history(space, channel, &self.members[&id].control)?;
        self.photos(id)
    }

    pub(super) fn join_voice(&mut self, id: u8, channel: i64) -> Result<()> {
        let space = self.members[&id].space;
        if channel != -1 && self.members[&id].role == Role::ReadOnly {
            let l = &self.members[&id];
            l.notice("Bu sunucuda ses kanalına katılamazsın.")?;
            l.send(self.users(l))?;
            return l.send(Reply::VoiceReady(l.user.voice_channel));
        }
        if channel != -1 && !self.channel_valid(space, channel, true)? {
            let l = &self.members[&id];
            l.notice("Ses kanalı bulunamadı.")?;
            l.send(self.users(l))?;
            return l.send(Reply::VoiceReady(l.user.voice_channel));
        }
        let old = self.members[&id].media_space();
        if self.members[&id].anchor.is_some() {
            self.exit_scene(id, false);
        }
        self.release_anchor(id)?;
        self.enter_voice(id, channel);
        if old != space {
            self.roster(old);
        }
        self.members[&id].send(Reply::VoiceReady(channel))
    }
    pub(super) fn enter_voice(&mut self, id: u8, channel: i64) {
        let changed = self.members[&id].user.voice_channel != channel;
        if changed {
            self.exit_scene(id, false);
        }
        let space = self.members[&id].media_space();
        let l = self.members.get_mut(&id).unwrap();
        if l.user.voice_channel != channel {
            if l.lobby() != channel.max(0) {
                l.user.sharing = false;
                l.user.watching = false;
            }
            l.last_expression = 0;
            l.player.level = 0;
            l.player.began = 0;
            l.user.voice_channel = channel;
            l.user.voice = channel >= 0;
            l.user.voice_since = if l.user.voice { crew_ms() } else { 0 };
            l.user.session = rand::random();
        }
        self.roster(space);
        if changed && channel >= 0 {
            self.entry(id);
        }
    }

    pub(super) fn inbox(&self, id: u8) -> Result<()> {
        let l = &self.members[&id];
        // Only accounts created during authenticated sessions are listed.
        // No private memberships, photos or voice state are exposed here.
        let mut stmt = self.db.prepare_cached(
            "WITH recent(peer,seq) AS (
               SELECT sender,id FROM messages WHERE recipient=?1 AND received=file_size
               UNION ALL SELECT recipient,id FROM messages WHERE sender=?1 AND recipient IS NOT NULL AND received=file_size
             )
             SELECT a.name FROM accounts a LEFT JOIN recent r ON r.peer=a.name_key
             WHERE a.name_key<>?1 GROUP BY a.name_key
             ORDER BY MAX(r.seq) DESC,a.name_key LIMIT 100",
        )?;
        let names = stmt.query_map([l.user.name.to_lowercase()], |r| r.get(0))?;
        l.send(Reply::Inbox(names.collect::<rusqlite::Result<_>>()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Receiver {
        events: mpsc::Receiver<Message>,
        audio: mpsc::Receiver<Media>,
        video: mpsc::Receiver<Media>,
    }
    impl Receiver {
        fn drain(&mut self) -> Vec<Reply> {
            let mut events = Vec::new();
            while let Ok(msg) = self.events.try_recv() {
                events.push(serde_json::from_str(msg.to_text().unwrap()).unwrap());
            }
            events
        }
    }

    #[test]
    fn bag_pages_requirements_and_persistence() -> Result<()> {
        use crate::game::{Cmd, Item};
        let (mut r, _rx) = fixture()?;
        for c in [Cmd::Sync, Cmd::Class(0)] {
            r.handle(0, Request::Game(c))?;
        }
        let h = r.members.get_mut(&0).unwrap().hero.as_mut().unwrap();
        h.items = vec![
            Item {
                id: 11,
                slot: 5,
                plus: 4,
                ..Default::default()
            },
            Item {
                id: 12,
                slot: 5,
                ..Default::default()
            },
        ];
        h.prepare_bag();
        for c in [
            Cmd::MoveItem(11, 119),
            Cmd::MoveItem(12, 119),
            Cmd::MoveItem(11, 120),
            Cmd::Equip(11),
        ] {
            r.handle(0, Request::Game(c))?;
        }
        let h = r.members.get_mut(&0).unwrap().hero.as_mut().unwrap();
        assert_eq!(h.items[0].cell, Some(1));
        assert_eq!(h.items[1].cell, Some(119));
        assert!(!h.items[0].equipped);
        h.level = 5;
        r.handle(0, Request::Game(Cmd::Equip(11)))?;
        let h = r.members.get_mut(&0).unwrap().hero.as_mut().unwrap();
        assert!(!h.items[0].equipped);
        h.level = 8;
        r.handle(0, Request::Game(Cmd::Equip(11)))?;
        assert!(r.members[&0].hero.as_ref().unwrap().items[0].equipped);
        r.handle(0, Request::Game(Cmd::MoveItem(11, 90)))?;
        economy::logout(&mut r, 0);
        r.members.get_mut(&0).unwrap().hero = None;
        r.handle(0, Request::Game(Cmd::Sync))?;
        let h = r.members[&0].hero.as_ref().unwrap();
        assert_eq!(h.items[0].cell, Some(90));
        assert_eq!(h.items[1].cell, Some(119));
        Ok(())
    }
    #[test]
    fn mixed_levels_share_the_scene_but_not_unearned_rewards() -> Result<()> {
        use crate::game::{Cmd, MOBS};
        let (mut room, mut clients) = fixture()?;
        for id in 0..2 {
            room.handle(id, Request::Game(Cmd::Sync))?;
            room.handle(id, Request::Game(Cmd::Class(id)))?;
            room.handle(id, Request::Voice(true))?;
        }
        let high = room.members.get_mut(&1).unwrap().hero.as_mut().unwrap();
        high.level = 60;
        high.area = 5;
        high.hp = high.max_hp();
        for c in &mut clients {
            c.drain();
        }
        let mut encounters = vec![];
        for second in 1..=850 {
            rpg::tick_at(&mut room, second * 1000)?;
            let mut scenes = Vec::new();
            for client in &mut clients {
                for reply in client.drain() {
                    if let Reply::Battle(b) = reply {
                        if b.max_hp > 0 {
                            scenes.push((b.monster, b.hp, b.position, b.at));
                        }
                        if b.max_hp > 0 && b.hp == 0 && scenes.len() == 1 {
                            encounters.push(MOBS[b.monster as usize].5);
                            if encounters.len() == 1 {
                                assert_eq!(b.party.len(), 1);
                                assert_eq!(b.spectators[0].level, 60);
                                assert_eq!(room.members[&1].hero.as_ref().unwrap().xp, 0);
                                assert!(economy::ground(&room.db, "user1", 1)?.is_empty());
                            } else {
                                assert_eq!(b.party.len(), 2);
                            }
                        }
                    }
                }
            }
            if !scenes.is_empty() {
                assert_eq!(scenes.len(), 2);
                assert_eq!(scenes[0], scenes[1]);
            }
            if encounters.len() == 2 {
                break;
            }
        }
        assert_eq!(encounters, [1, 60]);
        assert_eq!(room.members[&0].hero.as_ref().unwrap().xp, 18);
        assert_eq!(room.members[&1].hero.as_ref().unwrap().xp, 68);
        assert_eq!(economy::ground(&room.db, "user0", 0)?.len(), 2);
        assert_eq!(economy::ground(&room.db, "user1", 1)?.len(), 1);
        Ok(())
    }
    #[test]
    fn loot_requires_a_real_hit_and_survives_logout() -> Result<()> {
        use crate::game::Cmd::*;
        let (mut r, mut rx) = fixture()?;
        for id in 0..3 {
            r.handle(id, Request::Game(Sync))?;
            r.handle(id, Request::Game(Class(id)))?;
            if id < 2 {
                r.handle(id, Request::Voice(true))?;
            }
        }
        r.handle(1, Request::Game(Enable(false)))?;
        for tick in 0..420 {
            rpg::tick_at(&mut r, 1000 * (tick + 1))?;
            for a in &mut rx {
                a.drain();
            }
            if !economy::ground(&r.db, "user0", 0)?.is_empty() {
                break;
            }
        }
        let first = economy::ground(&r.db, "user0", 0)?.remove(0);
        r.handle(2, Request::Voice(true))?;
        for id in 1..=2 {
            assert!(economy::ground(&r.db, &format!("user{id}"), id)?.is_empty());
            r.handle(id, Request::Game(Collect(first.id, 0)))?;
            assert_eq!(r.members[&id].hero.as_ref().unwrap().gold, 100);
        }
        economy::logout(&mut r, 0);
        r.members.get_mut(&0).unwrap().hero = None;
        r.handle(0, Request::Game(Sync))?;
        assert_eq!(r.members[&0].hero.as_ref().unwrap().gold, 100);
        assert_eq!(
            economy::ground(&r.db, "user0", 0)?[0].position,
            first.position
        );
        r.handle(0, Request::Game(Collect(first.id, 0)))?;
        assert_eq!(r.members[&0].hero.as_ref().unwrap().gold, 105);
        Ok(())
    }
    #[test]
    fn immutable_appearance_and_reset_keeps_items_across_relogin() -> Result<()> {
        use crate::game::Cmd::*;
        let (mut r, _rx) = fixture()?;
        let act = |r: &mut Room, cmd| {
            r.members.get_mut(&0).unwrap().game_time = 0;
            r.handle(0, Request::Game(cmd))
        };
        let hero = |r: &Room| r.members[&0].hero.clone().unwrap();
        act(&mut r, Sync)?;
        act(&mut r, Create(3, 2))?;
        let first = hero(&r);
        act(&mut r, Look(0))?;
        act(&mut r, Create(3, 1))?;
        assert_eq!(hero(&r).look, 2);
        let old = first.incarnation;
        act(&mut r, DeleteHero(3, old))?;
        assert_eq!(hero(&r).level, 0);
        r.members.get_mut(&0).unwrap().hero = None;
        act(&mut r, Sync)?;
        assert_eq!(hero(&r).level, 0);
        act(&mut r, Create(2, 3))?;
        let next = hero(&r);
        assert_eq!((next.level, next.class, next.look), (1, 2, 3));
        assert_eq!(next.gold, first.gold);
        assert_eq!(next.chests, first.chests);
        assert_eq!(next.items.len(), 2);
        for (it, prev) in next.items.iter().zip(&first.items) {
            assert!(!it.equipped);
            assert_eq!(it.id, prev.id);
        }
        act(&mut r, DeleteHero(2, old))?;
        assert_eq!(hero(&r).level, 1);
        Ok(())
    }
    #[test]
    fn world_boss_loot_scales_once_per_account() -> Result<()> {
        use crate::game::{Battle, Loot};
        let (room, _) = fixture_size(10)?;
        let mut hits: Vec<_> = (0..10).map(|i| (format!("user{i}"), 0)).collect();
        hits.push(("user0".into(), 1));
        let b = Battle {
            position: 250,
            boss: true,
            world_boss: true,
            ..Default::default()
        };
        economy::reward(&room.db, &hits, false, &b)?;
        let rows = room
            .db
            .prepare("SELECT data FROM game_ground")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(rows.len(), 7);
        let mut totals = [0; 4];
        for row in rows {
            let items: Vec<Option<Loot>> = serde_json::from_str(&row)?;
            assert!(items.len() <= 5);
            for it in items.into_iter().flatten() {
                totals[match it {
                    Loot::Gold(_) => 0,
                    Loot::Gems(_) => 1,
                    Loot::Chest(_) => 2,
                    Loot::Gear(x) => {
                        assert!(x.class.is_some_and(|v| v < 4));
                        3
                    }
                }] += 1;
            }
        }
        assert_eq!(totals, [1, 1, 20, 10]);
        for (name, c) in hits {
            assert_eq!(economy::ground(&room.db, &name, c)?[0].count, 7);
        }
        Ok(())
    }
    #[test]
    fn foreign_gear_can_be_collected_but_not_equipped() -> Result<()> {
        use crate::game::*;
        let (mut r, _) = fixture()?;
        r.handle(0, Request::Game(Cmd::Sync))?;
        r.handle(0, Request::Game(Cmd::Class(0)))?;
        let hero = r.members.get_mut(&0).unwrap().hero.as_mut().unwrap();
        assert!(hero.items.iter().all(|x| x.class == Some(0)));
        hero.level = 100;
        let it = Item {
            id: 133,
            class: Some(2),
            slot: 5,
            ..Default::default()
        };
        r.db.execute(
            "INSERT INTO game_ground(position,data) VALUES(400,?)",
            [serde_json::to_string(&[Some(Loot::Gear(it))])?],
        )?;
        let key = r.db.last_insert_rowid();
        r.db.execute(
            "INSERT INTO game_rights(box,name,class) VALUES(?,'user0',0)",
            [key],
        )?;
        for cmd in [Cmd::Collect(key, 0), Cmd::Equip(133)] {
            r.handle(0, Request::Game(cmd))?;
        }
        let h = r.members[&0].hero.as_ref().unwrap();
        assert!(
            h.items
                .iter()
                .any(|x| x.id == 133 && x.class == Some(2) && !x.equipped)
        );
        assert!(h.items[0].equipped);
        Ok(())
    }
    #[test]
    fn separate_classes_and_shared_loot() -> Result<()> {
        use crate::game::{Battle, Cmd::*};
        let (mut r, _rx) = fixture()?;
        for id in 0..3 {
            for cmd in [Sync, Class(0)] {
                r.handle(id, Request::Game(cmd))?;
            }
        }
        let hero = |r: &Room, id: u8| r.members[&id].hero.clone().unwrap();
        let mut h = hero(&r, 0);
        h.level = 7;
        h.items[0].plus = 6;
        h.items[0].peak = 7;
        let weapon = h.items[0].id;
        r.members.get_mut(&0).unwrap().hero = Some(h.clone());
        let b = Battle {
            position: 275,
            boss: true,
            world_boss: true,
            ..Default::default()
        };
        economy::reward(
            &r.db,
            &[("user0".into(), 0), ("user2".into(), 0)],
            false,
            &b,
        )?;
        assert!(economy::ground(&r.db, "user1", 0)?.is_empty());
        assert_eq!(economy::ground(&r.db, "user2", 0)?.len(), 1);
        let key: i64 =
            r.db.query_row("SELECT id FROM game_ground", [], |r| r.get(0))?;
        assert_eq!(hero(&r, 0).gold, 100);
        r.handle(1, Request::Game(Collect(key, 0)))?;
        assert_eq!(hero(&r, 1).gold, 100);
        r.handle(0, Request::Game(Class(1)))?;
        let rogue = hero(&r, 0);
        assert_eq!(rogue.level, 1);
        assert_ne!(rogue.items[0].id, weapon);
        r.handle(0, Request::Game(Collect(key, 0)))?;
        assert_eq!(hero(&r, 0).gold, 100);
        r.members.get_mut(&0).unwrap().hero = None;
        r.handle(0, Request::Game(Sync))?;
        r.handle(0, Request::Game(Class(0)))?;
        let warrior = hero(&r, 0);
        assert_eq!(warrior.level, 7);
        assert_eq!(warrior.items[0].id, weapon);
        assert_eq!(warrior.items[0].peak, 7);
        for _ in 0..2 {
            r.handle(0, Request::Game(Collect(key, 0)))?;
        }
        r.handle(2, Request::Game(Collect(key, 0)))?;
        assert_eq!(hero(&r, 2).gold, 100);
        r.handle(2, Request::Game(Collect(key, 4)))?;
        assert_eq!(hero(&r, 2).items.len(), 3);
        r.members.get_mut(&0).unwrap().game_time = 0;
        for i in 1..=4 {
            r.handle(0, Request::Game(Collect(key, i)))?;
        }
        let extra = economy::ground(&r.db, "user2", 0)?;
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].contents.len(), 3);
        assert_ne!(extra[0].id, key);
        assert!(economy::ground(&r.db, "user1", 0)?.is_empty());
        for i in 0..3 {
            r.handle(2, Request::Game(Collect(extra[0].id, i)))?;
        }
        assert!(economy::ground(&r.db, "user2", 0)?.is_empty());
        let paid = hero(&r, 0);
        assert_eq!(paid.gold, 145);
        assert_eq!(paid.items.len(), 2);
        r.members.get_mut(&0).unwrap().game_time = 0;
        assert_eq!(paid.gems, 3);
        r.handle(0, Request::Game(Class(1)))?;
        assert_eq!(hero(&r, 0).items[0].id, rogue.items[0].id);
        assert_eq!(hero(&r, 0).gold, 100);
        Ok(())
    }
    #[test]
    fn rpg_trade_reconfirmation_and_persistence() -> Result<()> {
        use crate::game::Cmd::*;
        let (mut r, _rx) = fixture()?;
        for id in 0..2 {
            for cmd in [Sync, Class(id), Open(0)] {
                r.handle(id, Request::Game(cmd))?;
            }
        }
        let offer = r.members[&0].hero.as_ref().unwrap().items[2].id;
        let want = r.members[&1].hero.as_ref().unwrap().items[2].id;
        r.handle(0, Request::Game(Offer(offer, "User1".into())))?;
        let old = r.members[&0].deal.as_ref().unwrap().revision;
        r.handle(0, Request::Game(Confirm(old)))?;
        r.handle(1, Request::Game(Counter(old, Some(want))))?;
        let rev = r.members[&0].deal.as_ref().unwrap().revision;
        assert_ne!(rev, old);
        r.handle(1, Request::Game(Confirm(rev)))?;
        r.handle(0, Request::Game(Confirm(old)))?;
        assert!(r.members[&0].deal.is_some());
        r.handle(0, Request::Game(Confirm(rev)))?;
        for (id, key) in [(0, want), (1, offer)] {
            let l = r.members.get_mut(&id).unwrap();
            assert!(l.deal.is_none());
            l.hero = None;
            r.handle(id, Request::Game(Sync))?;
            assert_eq!(r.members[&id].hero.as_ref().unwrap().items[2].id, key);
        }
        Ok(())
    }
    #[test]
    fn guild_vault_and_wars() -> Result<()> {
        use crate::game::Cmd::*;
        let (mut r, mut rx) = fixture()?;
        for id in 0..2 {
            for cmd in [Sync, Class(id)] {
                r.handle(id, Request::Game(cmd))?;
            }
        }
        r.handle(1, Request::Game(Open(0)))?;
        let key = r.members[&1].hero.as_ref().unwrap().items[2].id;
        r.handle(1, Request::Game(Deposit(key)))?;
        r.handle(1, Request::Game(Withdraw(key)))?;
        assert_eq!(r.members[&1].hero.as_ref().unwrap().items.len(), 2);
        r.handle(0, Request::Game(Withdraw(key)))?;
        assert_eq!(r.members[&0].hero.as_ref().unwrap().items.len(), 3);
        r.handle(0, Request::Game(War))?;
        r.handle(1, Request::CreateSpace("guild2".into()))?;
        r.handle(1, Request::Game(War))?;
        assert!(rx[0].drain().iter().any(|v|matches!(v,Reply::Profile(p) if p.guild.war.contains("Zafer")||p.guild.war.contains("Yenilgi"))));
        Ok(())
    }
    #[test]
    #[ignore = "Measured in-memory server simulation"]
    fn rpg_load() -> Result<()> {
        use crate::game::Cmd;
        let (mut r, mut rx) = fixture_size(10)?;
        for id in 0..10 {
            for cmd in [Cmd::Sync, Cmd::Class(id % 4)] {
                r.handle(id, Request::Game(cmd))?;
            }
            r.handle(id, Request::Voice(true))?;
        }
        for a in &mut rx {
            a.drain();
        }
        let start = Instant::now();
        let mut bytes = 0;
        for i in 1..=2400 {
            rpg::tick_at(&mut r, i * 1000)?;
            if i % 10 == 0 {
                economy::checkpoint(&r)
            }
            for a in &mut rx {
                while let Ok(m) = a.events.try_recv() {
                    bytes += m.len();
                }
            }
        }
        assert!(
            r.members
                .values()
                .all(|l| l.hero.as_ref().unwrap().bosses > 0)
        );
        println!(
            "2400 simulated seconds, 10 players: {:?}, {} bytes/s/player",
            start.elapsed(),
            bytes / 24000
        );
        Ok(())
    }
    fn fixture() -> Result<(Room, Vec<Receiver>)> {
        fixture_size(3)
    }
    fn fixture_size(count: u8) -> Result<(Room, Vec<Receiver>)> {
        let mut db = Connection::open_in_memory()?;
        init_schema(&mut db)?;
        let mut room = Room {
            engine: Default::default(),
            db,
            members: HashMap::new(),
            auth: Default::default(),
        };
        let mut streams = Vec::new();
        for id in 0u8..count {
            let name = format!("User{id}");
            room.db.execute(
                "INSERT INTO accounts(name_key,name,password_hash) VALUES (?1,?2,'test')",
                (name.to_lowercase(), &name),
            )?;
            let (control, events) = mpsc::channel(128);
            let (audio, a) = mpsc::channel(8);
            let (video, v) = mpsc::channel(8);
            room.members.insert(
                id,
                Link {
                    hero: None,
                    deal: None,
                    game_time: 0,
                    desktop: None,
                    game_dirty: Default::default(),
                    player: Default::default(),
                    anchor: None,
                    role: if id == 0 { Role::Owner } else { Role::Member },
                    user: User {
                        id,
                        session: 42,
                        name,
                        skin: None,
                        voice: false,
                        voice_channel: -1,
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
                    space: PUBLIC,
                    text_channel: 0,
                    opted_in: true,
                    crew: true,
                    shared_crew: true,
                    last_expression: 0,
                    photo: String::new(),
                    control,
                    audio,
                    video,
                },
            );
            streams.push(Receiver {
                events,
                audio: a,
                video: v,
            });
        }
        permissions::ensure_public_owner(&room.db)?;
        Ok((room, streams))
    }

    #[test]
    fn migration_preserves_membership_and_text_isolation() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        r.db.execute_batch(
            "ALTER TABLE spaces ADD COLUMN invite TEXT NOT NULL DEFAULT '';
            INSERT INTO spaces(id,name) VALUES(8,'Private');
            INSERT INTO space_members(name_key,space_id) VALUES ('user0',8);
            INSERT INTO space_chat(space_id,name,body) VALUES(8,'User0','old');",
        )?;
        init_schema(&mut r.db)?;
        init_schema(&mut r.db)?;
        assert_eq!(r.spaces("user0")?.len(), 2);
        assert_eq!(r.spaces("user1")?.len(), 1);
        r.handle(0, Request::SwitchSpace(8))?;
        assert!(
            matches!(rx[0].drain().as_slice(),[Reply::Spaces{active:8,..},Reply::Channels{active:0,..},Reply::Role{role:Role::Owner,..},Reply::Past(post),..] if post.text=="old")
        );
        rx[1].drain();
        r.handle(0, Request::AddMember("USER1".into()))?;
        assert!(matches!(rx[1].drain().as_slice(),[Reply::Membership(items)] if items.len()==2));
        assert_eq!(r.members[&1].space, PUBLIC);
        r.handle(1, Request::SwitchSpace(8))?;
        r.handle(
            0,
            Request::CreateChannel {
                name: "Side".into(),
                voice: false,
            },
        )?;
        let channel = r.members[&0].text_channel;
        assert!(channel > 0);
        for s in &mut rx {
            s.drain();
        }
        r.handle(0, Request::Chat("hidden".into()))?;
        assert!(rx[1].events.is_empty() && rx[2].events.is_empty());
        r.handle(0, Request::Chat("@User1 @User2".into()))?;
        assert!(matches!(rx[1].drain().as_slice(),[Reply::Mention(c)] if *c==channel));
        assert!(rx[2].events.is_empty());
        r.handle(2, Request::OpenText(channel))?;
        assert_eq!(r.members[&2].text_channel, 0);
        assert!(!rx[2].drain().iter().any(|e| matches!(e, Reply::Past(..))));
        r.handle(1, Request::OpenText(channel))?;
        assert!(
            matches!(rx[1].drain().as_slice(),[Reply::TextReady(_),Reply::Channels{..},Reply::Past(post),Reply::Past(..)] if post.text=="hidden")
        );
        Ok(())
    }

    #[test]
    fn offline_status_keeps_voice_connected() -> Result<()> {
        let (mut room, mut rx) = fixture()?;
        room.handle(0, Request::Voice(true))?;
        room.handle(1, Request::Voice(true))?;
        rx[1].drain();
        room.handle(0, Request::SetPresence(Presence::Offline))?;
        assert!(rx[1].drain().iter().any(|m|matches!(m,Reply::Users(users) if users.iter().any(|u|u.name=="User0"&&u.voice&&u.presence==Presence::Offline))));
        room.handle(0, Request::SetPresence(Presence::Online))?;
        assert!(room.members[&0].user.voice);
        Ok(())
    }
    #[test]
    fn unique_broadcast_is_scoped_and_only_after_opening_once() -> Result<()> {
        use crate::game::Cmd;
        let (mut r, mut rx) = fixture()?;
        r.handle(2, Request::CreateSpace("Elsewhere".into()))?;
        r.handle(0, Request::Game(Cmd::Sync))?;
        r.handle(0, Request::Game(Cmd::Class(0)))?;
        r.members.get_mut(&0).unwrap().hero.as_mut().unwrap().chests[6] = 1;
        for x in &mut rx {
            x.drain();
        }
        let count = |x: &mut Receiver| {
            x.drain().iter().filter(|m|matches!(m,Reply::Battle(b) if b.unique.as_ref().is_some_and(|d|d.source.contains("User0")&&d.plus>=3))).count()
        };
        r.handle(0, Request::Game(Cmd::Open(6)))?;
        assert_eq!(rx.iter_mut().map(count).collect::<Vec<_>>(), [1, 1, 0]);
        r.handle(0, Request::Game(Cmd::Open(6)))?;
        assert_eq!(rx.iter_mut().map(count).sum::<usize>(), 0);
        Ok(())
    }
    #[test]
    fn transitions_belong_to_server_not_voice() -> Result<()> {
        use crate::game::Cmd;
        let (mut room, mut rx) = fixture()?;
        for id in 0..2 {
            for cmd in [Cmd::Sync, Cmd::Class(0)] {
                room.handle(id, Request::Game(cmd))?;
            }
            room.handle(id, Request::Theatre(0))?;
        }
        let is_visit = |r: &Reply| matches!(r,Reply::Scene(s) if matches!(s.id,2|100));
        assert!(rx[0].drain().iter().any(is_visit));
        rx[1].drain();
        room.handle(1, Request::Voice(true))?;
        room.handle(1, Request::Voice(false))?;
        assert!(!rx[1].drain().iter().any(is_visit));
        room.handle(1, Request::CreateSpace("Workshop".into()))?;
        let events = rx[1].drain();
        let transitions: Vec<_> = events
            .iter()
            .filter_map(|r| {
                if let Reply::Scene(s) = r {
                    Some(s.id)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(transitions, [100, 2]);
        assert!(
            rx[0]
                .drain()
                .iter()
                .any(|r| matches!(r,Reply::Scene(s) if s.id==100))
        );
        Ok(())
    }
    #[test]
    fn theatre_memory_and_isolation() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        for id in 0..3 {
            r.handle(id, Request::Theatre(id))?;
        }
        for id in 0..2 {
            r.handle(id, Request::Voice(true))?;
        }
        for stream in &mut rx {
            stream.drain();
        }
        let old = r.members[&0].user.voice_since;
        r.members.get_mut(&0).unwrap().last_expression = old;
        r.members.get_mut(&1).unwrap().crew = true;
        r.expression(1, 2, old + 300);
        let turns: i64 =
            r.db.query_row("SELECT turns FROM crew_bonds", [], |r| r.get(0))?;
        assert_eq!(turns, 1);
        r.db.execute("UPDATE crew_bonds SET seconds=210", [])?;
        r.handle(1, Request::Voice(false))?;
        r.handle(1, Request::Voice(true))?;
        for s in &mut rx[..2] {
            assert!(
                s.drain()
                    .iter()
                    .any(|p| matches!(p,Reply::Scene(v) if v.friends&&v.id==9&&v.cast[0].1==1))
            );
        }
        assert!(!rx[2].drain().iter().any(|r| matches!(r, Reply::Scene(_))));
        Ok(())
    }
    #[test]
    fn browsing_and_dm_keep_voice_screen_and_role_isolation() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        r.handle(0, Request::CreateSpace("Private".into()))?;
        let private = r.members[&0].space;
        r.handle(0, Request::AddMember("User1".into()))?;
        r.handle(1, Request::SwitchSpace(private))?;
        for i in 0..3 {
            r.handle(i, Request::Voice(true))?;
        }
        r.handle(0, Request::Share(true))?;
        r.handle(1, Request::Watch(true))?;
        let session = r.members[&1].user.session;
        r.handle(1, Request::Browse(PUBLIC))?;
        r.handle(1, Request::Inbox)?;
        r.handle(1, Request::OpenDm("User2".into()))?;
        let b = &r.members[&1];
        assert_eq!(session, b.user.session);
        assert!(b.can_signal(&r.members[&0]) && !b.can_signal(&r.members[&2]));
        let Reply::Browsing { media, chat, .. } = r.users(b) else {
            panic!()
        };
        assert!(media[0].sharing && media[1].watching && media[1].voice);
        assert!(
            chat.iter()
                .all(|u| !u.voice && !u.sharing && !u.watching && u.id != 0)
        );
        r.forward(0, &media_packet(VOICE));
        r.forward(0, &media_packet(SCREEN));
        let a = rx[1].audio.try_recv()?;
        let v = rx[1].video.try_recv()?;
        assert!(r.current_media(1, &a) && r.current_media(1, &v));
        assert!(rx[2].audio.is_empty() && rx[2].video.is_empty());
        r.handle(0, Request::Moderate(1, session, VoiceAdmin::Mute(true)))?;
        assert!(r.members[&1].user.server_muted);
        r.handle(1, Request::Browse(private))?;
        assert_eq!(session, r.members[&1].user.session);
        r.handle(1, Request::Browse(PUBLIC))?;
        r.handle(1, Request::VoiceChannel(0))?;
        assert_ne!(session, r.members[&1].user.session);
        assert!(
            !r.members[&1].user.server_muted && !r.current_media(1, &a) && !r.current_media(1, &v)
        );
        Ok(())
    }
    fn media_packet(kind: u8) -> Vec<u8> {
        media(kind, 6, 1, &[1])
    }
    #[test]
    fn voice_switch_invalidates_queued_media_and_scopes_signals() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        r.handle(
            0,
            Request::CreateChannel {
                name: "Voice".into(),
                voice: true,
            },
        )?;
        let channel = r.channels(PUBLIC)?[0].id;
        for id in 0..3 {
            r.handle(id, Request::Voice(true))?;
        }
        r.handle(0, Request::Share(true))?;
        r.handle(1, Request::Watch(true))?;
        let voice = media(VOICE, 2, 1, &[1]);
        let screen = media(SCREEN, 2, 1, &[1]);
        r.forward(0, &voice);
        r.forward(0, &screen);
        let a = rx[1].audio.try_recv()?;
        let v = rx[1].video.try_recv()?;
        assert!(r.current_media(1, &a) && r.current_media(1, &v));
        r.handle(1, Request::VoiceChannel(channel))?;
        assert!(!r.current_media(1, &a) && !r.current_media(1, &v));
        let Reply::Users(users) = r.users(&r.members[&0]) else {
            panic!()
        };
        assert!(!users[1].voice && !users[1].watching);
        assert_eq!(users[1].voice_channel, channel);
        rx[1].drain();
        let session = r.members[&1].user.session;
        r.handle(0, Request::Signal(1, session, "test".into()))?;
        r.handle(0, Request::Expression(2))?;
        r.forward(0, &voice);
        r.forward(0, &screen);
        assert!(rx[1].events.is_empty() && rx[1].audio.is_empty() && rx[1].video.is_empty());
        r.handle(1, Request::VoiceChannel(0))?;
        assert!(!r.current_media(1, &a));
        Ok(())
    }

    #[test]
    fn whisper_observer_only_gets_motion_in_same_call() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        for i in 0..3 {
            r.handle(i, Request::Voice(true))?;
        }
        for x in &mut rx {
            x.drain();
        }
        let dm = || Request::Direct {
            to: "User1".into(),
            text: "private contents".into(),
        };
        r.handle(0, dm())?;
        let observer = rx[2].drain();
        assert!(
            matches!(observer.as_slice(),[Reply::Whisper{from,to,..}] if from=="User0"&&to=="User1")
        );
        for x in &mut rx[..2] {
            assert!(matches!(
                x.drain().as_slice(),
                [Reply::Whisper { .. }, Reply::Direct { .. }]
            ));
        }
        r.members.get_mut(&2).unwrap().user.voice_channel = 8;
        r.handle(0, dm())?;
        assert!(rx[2].drain().is_empty());
        r.members.get_mut(&2).unwrap().user.voice_channel = 0;
        r.members.get_mut(&2).unwrap().space = 8;
        r.handle(0, dm())?;
        assert!(rx[2].drain().is_empty());
        Ok(())
    }
    #[test]
    fn direct_messages_are_private_and_follow_renames() -> Result<()> {
        let (mut r, mut rx) = fixture()?;
        r.handle(
            0,
            Request::Direct {
                to: "USER1".into(),
                text: "hello".into(),
            },
        )?;
        assert!(matches!(rx[0].drain().as_slice(),[Reply::Direct{peer,..}] if peer=="User1"));
        assert!(matches!(rx[1].drain().as_slice(),[Reply::Direct{peer,..}] if peer=="User0"));
        assert!(rx[2].events.is_empty());
        r.handle(2, Request::OpenDm("User0".into()))?;
        assert!(
            matches!(rx[2].drain().as_slice(),[Reply::DmHistory{items,..}] if items.is_empty())
        );
        r.members.remove(&0);
        r.db.execute(
            "UPDATE accounts SET name='New',name_key='new' WHERE name_key='user0'",
            [],
        )?;
        r.handle(1, Request::OpenDm("new".into()))?;
        assert!(
            matches!(rx[1].drain().as_slice(),[Reply::DmHistory{items,..}] if items.len()==1 && items[0].name=="New" && items[0].text=="hello")
        );
        Ok(())
    }

    #[test]
    fn roles_revoke_media_and_protect_deletion() -> Result<()> {
        let (mut room, mut rx) = fixture()?;
        room.handle(
            2,
            Request::SetRole {
                name: "User2".into(),
                role: Role::Admin,
            },
        )?;
        assert_eq!(room.members[&2].role, Role::Member);
        room.handle(1, Request::Voice(true))?;
        room.handle(1, Request::Share(true))?;
        room.handle(
            0,
            Request::SetRole {
                name: "User1".into(),
                role: Role::ReadOnly,
            },
        )?;
        assert!(!room.members[&1].user.voice && !room.members[&1].user.sharing);
        room.handle(1, Request::Voice(true))?;
        room.handle(1, Request::Share(true))?;
        room.handle(1, Request::Chat("rejected".into()))?;
        assert!(!room.members[&1].user.voice && !room.members[&1].user.sharing);
        assert_eq!(
            room.db
                .query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))?,
            0
        );
        room.handle(2, Request::Chat("original".into()))?;
        let message = room.db.last_insert_rowid();
        room.handle(1, Request::Delete(message))?;
        assert!(
            rx[1]
                .drain()
                .iter()
                .all(|r| !matches!(r, Reply::Deleted(_)))
        );
        room.handle(
            0,
            Request::SetRole {
                name: "User1".into(),
                role: Role::Admin,
            },
        )?;
        room.handle(1, Request::Delete(message))?;
        assert!(
            rx[2]
                .drain()
                .iter()
                .any(|r| matches!(r,Reply::Deleted(n) if *n==message))
        );
        Ok(())
    }

    #[test]
    fn attachments_are_private_until_complete_and_deleted_with_post() -> Result<()> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let (mut room, mut rx) = fixture()?;
        let size = FILE_CHUNK as u64 + 1;
        room.handle(
            1,
            Request::Upload {
                peer: Some("User2".into()),
                name: "demo.bin".into(),
                size,
                space: PUBLIC,
                channel: 0,
            },
        )?;
        let message = room.db.last_insert_rowid();
        room.handle(
            1,
            Request::Part {
                id: message,
                offset: 0,
                data: STANDARD.encode(vec![7; FILE_CHUNK]),
            },
        )?;
        room.handle(
            2,
            Request::Download {
                id: message,
                offset: 0,
            },
        )?;
        assert!(matches!(rx[2].drain().as_slice(), [Reply::FileError(_)]));
        room.handle(
            1,
            Request::Part {
                id: message,
                offset: size - 1,
                data: STANDARD.encode([8]),
            },
        )?;
        assert!(
            matches!(rx[2].drain().as_slice(),[Reply::Direct{post,..}] if post.id==message && post.file.as_ref().unwrap().size==size)
        );
        room.handle(
            0,
            Request::Download {
                id: message,
                offset: 0,
            },
        )?;
        room.handle(0, Request::Delete(message))?;
        assert!(matches!(
            rx[0].drain().as_slice(),
            [Reply::FileError(_), Reply::Notice(_)]
        ));
        room.handle(
            2,
            Request::Download {
                id: message,
                offset: size - 1,
            },
        )?;
        assert!(matches!(rx[2].drain().as_slice(),[Reply::Data{data,..}] if data=="CA=="));
        room.handle(1, Request::Delete(message))?;
        assert!(matches!(rx[2].drain().as_slice(),[Reply::Deleted(n)] if *n==message));
        assert_eq!(
            room.db
                .query_row("SELECT count(*) FROM message_parts", [], |r| r
                    .get::<_, i64>(0))?,
            0
        );
        Ok(())
    }
}
