use super::*;
use crate::game::*;
use anyhow::Context;

pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS game_heroes(name TEXT PRIMARY KEY REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE, data TEXT NOT NULL, level INTEGER,kills INTEGER);
 CREATE TABLE IF NOT EXISTS game_guilds(space INTEGER PRIMARY KEY REFERENCES spaces(id) ON DELETE CASCADE, data TEXT NOT NULL,queued INTEGER DEFAULT 0);")?;
    Ok(())
}
fn save(db: &Connection, name: &str, h: &Hero) -> Result<()> {
    if h.level > 0 {
        db.execute(
            "INSERT OR REPLACE INTO game_heroes VALUES(?1,?2,?3,?4)",
            (
                name.to_lowercase(),
                serde_json::to_string(h)?,
                h.level,
                h.kills,
            ),
        )?;
    }
    Ok(())
}
fn guild(db: &Connection, space: i64) -> Result<Guild> {
    let raw: Option<String> = db
        .query_row(
            "SELECT data FROM game_guilds WHERE space=?1",
            [space],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match raw {
        Some(v) => serde_json::from_str(&v)?,
        None => Guild {
            level: 1,
            ..Default::default()
        },
    })
}
fn store(db: &Connection, space: i64, g: &Guild) -> Result<()> {
    db.execute("INSERT INTO game_guilds(space,data) VALUES(?1,?2) ON CONFLICT(space) DO UPDATE SET data=excluded.data",(space,serde_json::to_string(g)?))?;
    Ok(())
}
pub(super) fn push(room: &Room, id: u8, msg: &str) {
    let Some(l) = room.members.get(&id) else {
        return;
    };
    let Some(h) = &l.hero else { return };
    let space = l.space;
    let ranks = || -> Result<Vec<(String, u32, u32)>> {
        let mut stmt=room.db.prepare_cached("SELECT a.name,g.level,g.kills FROM game_heroes g JOIN accounts a ON a.name_key=g.name WHERE ?1=1 OR EXISTS(SELECT 1 FROM space_members m WHERE m.space_id=?1 AND m.name_key=g.name) ORDER BY g.level DESC,g.kills DESC,a.name LIMIT 10")?;
        Ok(stmt
            .query_map([space], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let _ = l.send(Reply::Profile(Profile {
        hero: h.clone(),
        guild: guild(&room.db, space).unwrap_or_default(),
        trade: l.deal.clone(),
        ranks: ranks().unwrap_or_default(),
        log: msg.into(),
        space,
    }));
}
pub(super) fn checkpoint(room: &Room) {
    if !room.members.values().any(|l|l.game_dirty.get()){return;}
    let flush = || -> Result<()> {
        let tx = room.db.unchecked_transaction()?;
        for l in room.members.values().filter(|l| l.game_dirty.get()) {
            if let Some(h) = &l.hero
                && h.enabled
            {
                save(&tx, &l.user.name, h)?;
            }
        }
        tx.commit()?;
        Ok(())
    };
    if let Err(e) = flush() {
        eprintln!("RPG save: {e}");return;
    }
    for (&id, l) in &room.members {
        if l.game_dirty.replace(false) {
            push(room, id, "")
        }
    }
}
pub(super) fn logout(r: &mut Room, id: u8) {
    cancel(r, id);
    if let Some(l) = r.members.get(&id)
        && let Some(h) = &l.hero
        && let Err(e) = save(&r.db, &l.user.name, h)
    {
        eprintln!("RPG logout: {e}")
    }
}
fn roll(n: u32) -> u32 {
    rand::random::<u32>() % n
}
fn item(name: &str, rarity: u8) -> Item {
    Item {
        id: rand::random::<u64>().max(1),
        slot: roll(15) as u8,
        kind: roll(8) as u8,
        owner: name.into(),
        found: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        rarity,
        ..Default::default()
    }
}
fn rarity() -> u8 {
    match roll(10000) {
        0..=4 => 6,
        5..=49 => 5,
        50..=299 => 4,
        300..=799 => 3,
        800..=1999 => 2,
        2000..=4499 => 1,
        _ => 0,
    }
}
pub(super) fn guild_xp(r: &Room, space: i64, boss: bool, size: u32) -> Result<()> {
    let mut g = guild(&r.db, space)?;
    g.xp += size * if boss { 10 } else { 1 };
    while g.xp >= 100 * g.level {
        g.xp -= 100 * g.level;
        g.level += 1;
    }
    store(&r.db, space, &g)
}
pub(super) fn reward(r: &mut Room, id: u8, boss: bool, area: u8) -> Option<u8> {
    let l = r.members.get_mut(&id)?;

    let h = l.hero.as_mut()?;
    let gold = (area as u32 + 1) * if boss { 45 } else { 5 };
    h.gold = h
        .gold
        .saturating_add(if h.unique(5) { gold * 2 } else { gold });
    if boss {
        h.gems = h.gems.saturating_add(1);
    }
    if boss || roll(12) == 0 {
        let c = rarity().max(if boss { 1 + area / 4 } else { 0 });
        h.chests[c as usize] = h.chests[c as usize].saturating_add(1);
    }
    if !boss && roll(5) != 0 {
        return None;
    }
    let tier = rarity().max(u8::from(boss));
    let drop = item(&l.user.name, tier);
    if h.items.len() < 60 {
        h.items.push(drop)
    } else {
        h.gold = h.gold.saturating_add(drop.price())
    }
    Some(tier)
}
fn index(h: &Hero, id: u64) -> Result<usize> {
    h.items
        .iter()
        .position(|x| x.id == id)
        .context("Eşya bulunamadı")
}
fn free(h: &Hero, id: u64) -> Result<usize> {
    let i = index(h, id)?;
    ensure!(
        !h.items[i].locked && !h.items[i].equipped,
        "Önce eşyayı çıkar ve kilidini aç"
    );
    Ok(i)
}
pub(super) fn cancel(r: &mut Room, id: u8) {
    if let Some(t) = r.members.get_mut(&id).and_then(|l| l.deal.take()) {
        for (&k, l) in &mut r.members {
            if l.deal.as_ref().is_some_and(|d| d.revision == t.revision) {
                l.deal = None;
                let other = k;
                push(r, other, "Takas kapandı");
                break;
            }
        }
    }
}
fn trade(r: &mut Room, id: u8, cmd: Cmd) -> Result<String> {
    let l = &r.members[&id];
    let mut h = l.hero.clone().context("Karakter seç")?;
    let mut t = if let Cmd::Offer(key, name) = &cmd {
        ensure!(l.deal.is_none(), "Önce açık takası kapat");
        Trade {
            from: l.user.name.clone(),
            to: name.clone(),
            offer: h.items[free(&h, *key)?].clone(),
            revision: rand::random(),
            ..Default::default()
        }
    } else {
        l.deal.clone().context("Teklif kapandı")?
    };
    let sender = t.from == l.user.name;
    let name = if sender { &t.to } else { &t.from };
    let (&k, other) = r
        .members
        .iter()
        .find(|(i, o)| **i != id && o.space == l.space && o.user.name == *name)
        .context("Oyuncu bu sunucuda değil")?;
    let mut partner = other
        .hero
        .clone()
        .filter(|v| v.level > 0)
        .context("Oyuncu henüz karakter açmadı")?;
    let mut theirs = t.clone();
    if matches!(cmd, Cmd::Offer(..)) {
        ensure!(other.deal.is_none(), "Oyuncu başka takasta")
    } else {
        let old = other
            .deal
            .as_ref()
            .filter(|v| v.revision == t.revision)
            .context("Teklif değişti")?;
        match cmd {
            Cmd::Counter(rev, key) => {
                ensure!(rev == t.revision, "Teklif değişti, tekrar bak");
                ensure!(!sender, "Yalnızca alıcı karşılık seçebilir");
                t.want = match key {
                    Some(key) => Some(h.items[free(&h, key)?].clone()),
                    None => None,
                };
                t.revision = rand::random();
                t.confirmed = false;
                t.partner_confirmed = false;
                theirs = t.clone();
            }
            Cmd::Confirm(rev) => {
                ensure!(rev == t.revision, "Teklif değişti, tekrar bak");
                if old.confirmed {
                    let (a, b) = if sender {
                        (&mut h, &mut partner)
                    } else {
                        (&mut partner, &mut h)
                    };
                    let i = free(a, t.offer.id)?;
                    ensure!(a.items[i].plus == t.offer.plus, "Eşya değişti");
                    let give = a.items.remove(i);
                    if let Some(x) = t.want {
                        let j = free(b, x.id)?;
                        ensure!(b.items[j].plus == x.plus, "Eşya değişti");
                        a.items.push(b.items.remove(j));
                    }
                    ensure!(b.items.len() < 60, "Çanta dolu");
                    b.items.push(give);
                    let tx = r.db.unchecked_transaction()?;
                    save(&tx, &l.user.name, &h)?;
                    save(&tx, &other.user.name, &partner)?;
                    tx.commit()?;
                    for (p, v) in [(id, h), (k, partner)] {
                        let link = r.members.get_mut(&p).unwrap();
                        link.hero = Some(v);
                        link.deal = None;
                    }
                    // The channel sees the handoff, never the private contents of the offer.
                    let left = &r.members[&id];
                    let right = &r.members[&k];
                    if left.user.voice && right.user.voice && left.shares_lobby(right)
                        && left.media_space() == left.space
                    {
                        let at = crew_ms() + 150;
                        for viewer in r.members.values().filter(|v| {
                            v.user.voice && v.shares_lobby(left)
                                && v.hero.as_ref().is_some_and(|h| h.enabled)
                        }) {
                            let _ = viewer.send(Reply::Battle(Battle {
                                at,
                                delivery: Some((t.from.clone(), t.to.clone())),
                                ..Default::default()
                            }));
                        }
                    }
                    push(r, k, "Takas tamamlandı");
                    return Ok("Takas tamamlandı".into());
                }
                t.confirmed = true;
                theirs = old.clone();
                theirs.partner_confirmed = true;
            }
            _ => anyhow::bail!("Geçersiz teklif"),
        }
    }
    r.members.get_mut(&id).unwrap().deal = Some(t);
    r.members.get_mut(&k).unwrap().deal = Some(theirs);
    push(r, k, "Takas güncellendi");
    Ok("Takas güncellendi".into())
}
fn war(db: &Connection, space: i64, g: &mut Guild) -> Result<Option<i64>> {
    let queued: bool = db.query_row(
        "SELECT coalesce((SELECT queued FROM game_guilds WHERE space=?1),0)",
        [space],
        |r| r.get(0),
    )?;
    if queued {
        db.execute("UPDATE game_guilds SET queued=0 WHERE space=?1", [space])?;
        g.war = "Sıradan ayrıldınız".into();
        return Ok(None);
    }
    let rival: Option<i64> = db
        .query_row(
            "SELECT space FROM game_guilds WHERE queued=1 LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(k) = rival {
        let mut b = guild(db, k)?;
        let power = |v: &Guild| v.castle * 4 + v.level * 2 + roll(50);
        let won = power(g) > power(&b);
        let victory = "Zafer! Hazineye 250 altın eklendi".to_string();
        let loss = "Yenilgi · kale hasar almadı".to_string();
        let (winner, loser) = if won { (g, &mut b) } else { (&mut b, g) };
        winner.gold = winner.gold.saturating_add(250);
        winner.wins += 1;
        winner.war = victory;
        loser.war = loss;
        store(db, k, &b)?;
        db.execute("UPDATE game_guilds SET queued=0 WHERE space=?1", [k])?;
    } else {
        g.war = "Sırada · rakip aranıyor".into();
        store(db, space, g)?;
        db.execute("UPDATE game_guilds SET queued=1 WHERE space=?1", [space])?;
    }
    Ok(rival)
}
fn apply(r: &mut Room, id: u8, cmd: Cmd) -> Result<String> {
    let l = &r.members[&id];
    let name = l.user.name.clone();
    let space = l.space;
    if matches!(cmd, Cmd::Sync) {
        if l.hero.is_none() {
            let raw: Option<String> =
                r.db.query_row(
                    "SELECT data FROM game_heroes WHERE name=?1",
                    [name.to_lowercase()],
                    |row| row.get(0),
                )
                .optional()?;
            let hero = match raw {
                Some(s) => serde_json::from_str(&s)?,
                None => Hero::default(),
            };
            r.members.get_mut(&id).unwrap().hero = Some(hero);
        }
        return Ok(String::new());
    }
    let mut h = l.hero.clone().context("Profil yükleniyor")?;
    ensure!(
        h.level > 0 || matches!(cmd, Cmd::Class(_) | Cmd::Look(_)),
        "Önce sınıf seç"
    );
    let mut msg = String::new();
    let mut chest = None;
    let mut rival = None;
    let group = matches!(
        cmd,
        Cmd::Donate | Cmd::Castle | Cmd::Deposit(_) | Cmd::Withdraw(_) | Cmd::War
    );
    if matches!(cmd, Cmd::Offer(..) | Cmd::Confirm(_) | Cmd::Counter(..)) {
        return trade(r, id, cmd);
    }
    if matches!(cmd, Cmd::Cancel) {
        cancel(r, id);
        return Ok("İptal edildi".into());
    }
    let tx = r.db.unchecked_transaction()?;
    match cmd {
        Cmd::Look(n) if n < 4 => h.look = n,
        Cmd::Class(c) if c < 4 => {
            if h.level == 0 {
                h = Hero {
                    look: h.look,
                    ..Hero::new(c)
                };
                for slot in [5, 1] {
                    h.items.push(Item {
                        slot,
                        equipped: true,
                        ..item(&name, 0)
                    })
                }
                h.hp = h.max_hp();
            } else {
                h.class = c;
                h.skill = 255
            }
        }
        Cmd::Skill(v) if v == 255 || v <= h.highest_skill() => h.skill = v,
        Cmd::Area(a) if a < 10 && h.level > a as u32 * 10 => h.area = a,
        Cmd::Enable(v) => h.enabled = v,
        Cmd::Pet(v) if v < 8 => h.choose_pet(v),
        Cmd::Equip(k) => {
            let i = index(&h, k)?;
            let slot = h.items[i].slot;
            let active = !h.items[i].equipped;
            for x in &mut h.items {
                if x.slot == slot {
                    x.equipped = active && x.id == k
                }
            }
        }
        Cmd::Lock(k) => {
            let i = index(&h, k)?;
            h.items[i].locked ^= true;
        }
        Cmd::Sell(k) => {
            let i = free(&h, k)?;
            h.gold = h.gold.saturating_add(h.items.remove(i).price());
        }
        Cmd::Upgrade(k) => {
            let i = index(&h, k)?;
            let x = &mut h.items[i];
            ensure!(x.plus < 10 && !x.locked, "Kilitli veya en üst seviyede");
            ensure!(h.gold >= x.cost(), "Altın yetersiz");
            h.gold -= x.cost();
            if roll(100) < x.chance() {
                x.plus += 1;
                msg = format!("{} +{}", x.name(), x.plus)
            } else {
                msg = "Geliştirme başarısız · eşyan korundu".into()
            }
        }
        Cmd::Open(v) if v < 7 => {
            ensure!(h.items.len() < 60, "Çantada yer aç");
            let count = &mut h.chests[v as usize];
            ensure!(*count > 0, "Sandık yok");
            *count -= 1;
            h.opened += 1;
            let x = item(&name, v.max(rarity()));
            msg = format!("{} · {}", RARITIES[x.rarity as usize], x.name());
            chest = Some(x.rarity);
            h.items.push(x);
        }
        _ if group => {
            let mut g = guild(&tx, space)?;
            match cmd {
                Cmd::Donate => {
                    ensure!(h.gold >= 100, "Altın yetersiz");
                    h.gold -= 100;
                    h.donated += 100;
                    g.gold += 100;
                }
                Cmd::Deposit(k) => {
                    ensure!(g.vault.len() < 40, "Kasa dolu");
                    let i = free(&h, k)?;
                    g.vault.push(h.items.remove(i));
                }
                _ => {
                    ensure!(l.can_manage(), "Yönetici yetkisi gerekiyor");
                    match cmd {
                        Cmd::Castle => {
                            let cost = g.level * 500;
                            ensure!(g.gold >= cost, "Lonca altını yetersiz");
                            g.gold -= cost;
                            g.castle += 1;
                        }
                        Cmd::Withdraw(k) => {
                            ensure!(h.items.len() < 60, "Çanta dolu");
                            let i = g
                                .vault
                                .iter()
                                .position(|x| x.id == k)
                                .context("Eşya bulunamadı")?;
                            h.items.push(g.vault.remove(i));
                        }
                        Cmd::War => {
                            rival = war(&tx, space, &mut g)?;
                            msg = g.war.clone();
                        }
                        _ => unreachable!(),
                    }
                }
            }
            store(&tx, space, &g)?;
        }
        _ => anyhow::bail!("Bu seçim henüz açık değil"),
    }
    h.hp = h.hp.min(h.max_hp());
    save(&tx, &name, &h)?;
    tx.commit()?;
    r.members.get_mut(&id).unwrap().hero = Some(h);
    let l = &r.members[&id];
    let at = crew_ms() + 150;
    for (&k, other) in &r.members {
        if group && id != k && (other.space == space || Some(other.space) == rival) {
            push(r, k, "")
        }
        if let Some(tier) = chest
            && other.hero.as_ref().is_some_and(|h| h.enabled)
            && (k == id || l.user.voice && other.user.voice && l.shares_lobby(other))
        {
            let _ = other.send(Reply::Battle(Battle {
                at,
                chest: Some((name.clone(), tier)),
                ..Default::default()
            }));
        }
    }
    Ok(msg)
}
pub(super) fn command(r: &mut Room, id: u8, cmd: Cmd) -> Result<()> {
    let Some(l) = r.members.get_mut(&id) else {
        return Ok(());
    };
    if let Cmd::Desktop(show)=cmd {
        l.desktop=Some(show);
        return Ok(());
    }
    let now = crew_ms();
    if l.game_time > now + 1000 {
        return Ok(());
    }
    l.game_time = l.game_time.max(now) + 100;
    let msg = apply(r, id, cmd).unwrap_or_else(|e| e.to_string());
    push(r, id, &msg);
    Ok(())
}
