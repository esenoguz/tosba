use super::*;
use std::cell::Cell;

#[derive(Default)]
pub(super) struct Player {
    pub enabled: bool,
    pub personality: u8,
    pub level: u8,
    pub began: u64,
    pub last_turn: u64,
    pub muted_at: u64,
    pub deaf_at: u64,
    pub chats: Cell<(u64, u8)>,
    pub last: Cell<u64>,
    pub beat: Cell<u64>,
    pub hint: Cell<u64>,
    pub met: Cell<u64>,
    pub partner: Cell<Option<u8>>,
    pub score: Cell<u64>,
}
pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS crew_bonds(
 a TEXT REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
 b TEXT REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
 seconds INTEGER NOT NULL DEFAULT 0,turns INTEGER NOT NULL DEFAULT 0,
 PRIMARY KEY(a,b));
 CREATE TABLE IF NOT EXISTS crew_visits(name TEXT PRIMARY KEY REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE, seen INTEGER, lost INTEGER);")?;
    Ok(())
}
impl Room {
    pub(super) fn space_scene(&self, id: u8, kind: u8, delay: u64) {
        let l = &self.members[&id];
        if !l.player.enabled || !l.opted_in {
            return;
        }
        let Some(visitor) = rpg::visitor(l) else {
            return;
        };
        let packet = json(&Reply::Scene(Scene {
            visitor: Some(visitor),
            id: kind,
            at: crew_ms() + 120 + delay,
            cast: vec![(l.user.name.clone(), l.player.personality)],
            friends: false,
        }));
        for other in self
            .members
            .values()
            .filter(|other| other.space == l.space && other.player.enabled)
        {
            let _ = other.control.try_send(packet.clone());
        }
    }
    fn cast(&self, l: &Link) -> Vec<&Link> {
        let mut v: Vec<_> = self
            .members
            .values()
            .filter(|m| m.user.voice && l.shares_lobby(m))
            .collect();
        v.sort_by_key(|m| m.user.id);
        v
    }
    pub(super) fn show(&self, l: &Link, id: u8, peer: Option<u8>) {
        if !l.user.voice {
            return;
        }
        let now = crew_ms();
        let mut v = self.cast(l);
        if !v.iter().any(|m| m.player.enabled) {
            return;
        }
        if !matches!(id,1..=10|49|50|66..=68|92..=95|100)
            && now.saturating_sub(l.player.last.get()) < 220
        {
            return;
        }
        let partner = peer.or(l.player.partner.get());
        v.sort_by_key(|m| {
            if m.user.id == l.user.id {
                0
            } else if Some(m.user.id) == partner {
                1
            } else {
                2
            }
        });
        let friends = v.get(1).is_some_and(|m| {
            Some(m.user.id) == l.player.partner.get() && l.player.score.get() >= 180
        });
        let packet = json(&Reply::Scene(Scene {
            visitor: None,
            id,
            at: now + 120,
            cast: v
                .iter()
                .map(|m| (m.user.name.clone(), m.player.personality))
                .collect(),
            friends,
        }));
        for m in v {
            m.player.last.set(now);
            if m.player.enabled {
                let _ = m.control.try_send(packet.clone());
            }
        }
    }
    // Pair counters only. Never retain speech, text or the list of animation events.
    fn bond(&self, l: &Link, m: &Link, seconds: u64, turns: u64) {
        let mut a = l.user.name.to_lowercase();
        let mut b = m.user.name.to_lowercase();
        if b < a {
            std::mem::swap(&mut a, &mut b)
        }
        let score=self.db.query_row("INSERT INTO crew_bonds VALUES(?,?,?,?) ON CONFLICT(a,b) DO UPDATE SET seconds=seconds+excluded.seconds, turns=turns+excluded.turns RETURNING seconds+turns*12",(&a,&b,seconds,turns),|r|r.get::<_,u64>(0)).unwrap_or(0);
        for (x, y) in [(l, m), (m, l)] {
            if score >= x.player.score.get() {
                x.player.score.set(score);
                x.player.partner.set(Some(y.user.id));
            }
        }
    }
    fn accrue(&self, l: &Link, m: &Link, now: u64) {
        let prev = l
            .player
            .met
            .get()
            .max(m.player.met.get())
            .max(l.user.voice_since)
            .max(m.user.voice_since);
        self.bond(l, m, now.saturating_sub(prev) / 1000, 0);
    }
    pub(super) fn entry(&self, id: u8) {
        let l = &self.members[&id];
        let now = crew_ms();
        l.player.met.set(now);
        l.player.score.set(0);
        l.player.partner.set(None);
        let v = self.cast(l);
        for m in &v {
            if m.user.id != id {
                self.bond(l, m, 0, 0);
            }
        }
        // Voice changes are greetings, never server arrivals.
        let kind = match v.len() {
            0 | 1 => return,
            2 => 9,
            10 => 10,
            _ => 1,
        };
        self.show(l, kind, None);
    }
    pub(super) fn exit_scene(&self, id: u8, lost: bool) {
        let l = &self.members[&id];
        if !l.user.voice {
            return;
        }
        let now = crew_ms();
        let v = self.cast(l);
        if !lost && l.player.level == 3 && now.saturating_sub(l.last_expression) < 3000 {
            self.show(l, 93, None);
        }
        for m in v {
            if m.user.id != id {
                self.accrue(l, m, now);
                if m.player.partner.get() == Some(id) {
                    m.player.score.set(0);
                    m.player.partner.set(None);
                }
            }
        }
    }
    pub(super) fn beat(&self, id: u8) {
        let l = &self.members[&id];
        if !l.user.voice {
            return;
        }
        let v = self.cast(l);
        if v[0].user.id != id {
            return;
        }
        let now = crew_ms();
        if now.saturating_sub(l.player.beat.get()) >= 60000 {
            let Ok(tx) = self.db.unchecked_transaction() else {
                return;
            };
            for (i, a) in v.iter().enumerate() {
                for b in &v[i + 1..] {
                    self.accrue(a, b, now);
                }
            }
            if tx.commit().is_err() {
                return;
            }
            for a in &v {
                a.player.met.set(now);
                a.player.beat.set(now);
            }
        }
        if v.iter().any(|m| {
            now.saturating_sub(m.last_expression) < 2200
                || now.saturating_sub(m.player.last.get()) < 8500
        }) {
            return;
        }
        let seed = (now / 10000)
            .wrapping_mul(0x9e3779b97f4a7c15)
            .rotate_left(27);
        let n = v.len();
        let mut leader = v[seed as usize % n];
        let hour = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 3600
            + 3)
            % 24;
        let kind = if (3..6).contains(&hour) && seed % 5 == 0 {
            96
        } else if let Some(m) = v.iter().find(|m| m.player.deaf_at > 0 && seed % 3 == 0) {
            leader = m;
            46
        } else if let Some(m) = v.iter().find(|m| {
            m.user.muted && now.saturating_sub(m.player.muted_at) > 30000 && seed % 4 == 0
        }) {
            leader = m;
            44
        } else if seed % 17 == 0 {
            [91, 97, 98, 99][(seed % 4) as usize]
        } else if n == 1 {
            [72, 73, 74, 76, 77, 78, 79, 80][(seed % 8) as usize]
        } else if let Some(m) = v
            .iter()
            .find(|m| m.user.sharing && !v.iter().any(|a| a.user.watching))
        {
            leader = m;
            65
        } else if let Some(m) = v.iter().find(|m| m.user.watching) {
            leader = m;
            62
        } else if seed % 7 == 0 {
            [85, 74, 89, 77, 75, 86, 76, 83, 76, 88][leader.player.personality as usize]
        } else {
            let k = 71 + (seed % 20) as u8;
            if k == 80 {
                71
            } else if n < 3 && matches!(k, 87 | 90) {
                81
            } else {
                k
            }
        };
        self.show(leader, kind, None);
    }
    pub(super) fn speech(&self, id: u8, at: u64, old: u64, prev: u8) {
        let l = &self.members[&id];
        let p = &l.player;
        if !self
            .members
            .values()
            .any(|m| m.player.enabled && m.shares_lobby(l))
        {
            return;
        }
        let v = self.cast(l);
        let other = v
            .iter()
            .filter(|m| m.user.id != id && at.saturating_sub(m.last_expression) < 2500)
            .max_by_key(|m| m.last_expression)
            .copied();
        let gap = at.saturating_sub(old);
        if let Some(m) = other {
            if gap > 800 && m.last_expression > old && at.saturating_sub(p.last_turn) > 3500 {
                self.bond(l, m, 0, 1);
            }
        }
        let span = at.saturating_sub(p.began);
        if at.saturating_sub(p.last.get()) < if p.level == 3 && prev != 3 { 700 } else { 2700 } {
            return;
        }
        let k = if v
            .iter()
            .filter(|m| at.saturating_sub(m.last_expression) < 600)
            .count()
            >= 4
        {
            29
        } else if let Some(m) = v.iter().find(|m| m.player.deaf_at != 0 && m.user.id != id) {
            self.show(l, 47, Some(m.user.id));
            return;
        } else if p.level == 3 {
            if other.is_some_and(|m| m.player.level == 3) {
                11
            } else if prev == 2 && span > 1200 {
                20
            } else {
                [12, 13, 14, 15, 19][(at % 5) as usize]
            }
        } else if p.level == 1 {
            16
        } else if let Some(m) = other {
            let delta = at.saturating_sub(m.last_expression);
            if at.saturating_sub(m.player.began) < 350 && gap > 850 {
                if at % 2 == 0 { 17 } else { 30 }
            } else if delta < 450 && gap > 800 {
                26
            } else if gap > 700 {
                if at % 2 == 0 { 24 } else { 25 }
            } else {
                17
            }
        } else if gap > 15000 && old != 0 {
            18
        } else if span > 20000 {
            23
        } else if span > 12000 {
            22
        } else if span > 6000 {
            21
        } else if span > 2600 {
            if at % 2 == 0 { 27 } else { 28 }
        } else {
            return;
        };
        self.show(l, k, other.map(|m| m.user.id))
    }
    pub(super) fn chat_scene(&self, l: &Link, post: &Post) {
        if !l.user.voice || l.space != l.media_space() {
            return;
        }
        let now = crew_ms();
        let (last, n) = l.player.chats.get();
        let n = if now.saturating_sub(last) < 1800 {
            n.saturating_add(1)
        } else {
            1
        };
        l.player.chats.set((now, n));
        let t = post.text.to_lowercase();
        let tag = self.members.values().find(|m| {
            m.user.voice
                && l.shares_lobby(m)
                && m.user.id != l.user.id
                && mentions(&t, &m.user.name)
        });
        let id = if let Some(f) = &post.file {
            if ["png", "jpg", "jpeg", "bmp", "webp"]
                .contains(&f.name.to_lowercase().rsplit('.').next().unwrap_or(""))
            {
                57
            } else {
                58
            }
        } else if tag.is_some() {
            51
        } else if t.contains("??") {
            59
        } else if t.contains("😂") || t.contains("haha") || t.contains("ahah") {
            54
        } else if t.contains(['❤', '♥', '💖']) || t.contains("<3") {
            55
        } else if t.contains("asdasd")
            || t.split_whitespace()
                .any(|w| w.chars().count() >= 6 && w.chars().all(|c| "sdfghjklş".contains(c)))
        {
            60
        } else if t != post.text
            && post.text.chars().filter(|c| c.is_uppercase()).count() >= 3
            && !post.text.chars().any(char::is_lowercase)
        {
            53
        } else if n >= 3 {
            52
        } else {
            return;
        };
        self.show(l, id, tag.map(|m| m.user.id));
    }
}
