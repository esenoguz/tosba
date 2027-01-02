use super::*;
use crate::game::*;
use anyhow::Context;

pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS game_reserves(
 name TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
 class INTEGER NOT NULL,level INTEGER NOT NULL,look INTEGER NOT NULL,data TEXT NOT NULL,PRIMARY KEY(name,class));
 CREATE TABLE IF NOT EXISTS game_ground(
 id INTEGER PRIMARY KEY AUTOINCREMENT,position INTEGER NOT NULL,data TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS game_rights(
 box INTEGER NOT NULL REFERENCES game_ground(id) ON DELETE CASCADE,
 name TEXT NOT NULL REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE,
 class INTEGER NOT NULL,PRIMARY KEY(name,class,box));
 CREATE TABLE IF NOT EXISTS game_heroes(name TEXT PRIMARY KEY REFERENCES accounts(name_key) ON UPDATE CASCADE ON DELETE CASCADE, data TEXT NOT NULL, level INTEGER,kills INTEGER);
 CREATE TABLE IF NOT EXISTS game_guilds(space INTEGER PRIMARY KEY REFERENCES spaces(id) ON DELETE CASCADE, data TEXT NOT NULL,queued INTEGER DEFAULT 0);")?;
    Ok(())
}
pub(super) fn save(db: &Connection, name: &str, h: &Hero) -> Result<()> {
    if h.level > 0 || h.incarnation != 0 {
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
        let mut stmt=room.db.prepare_cached("SELECT a.name,g.level,g.kills FROM game_heroes g JOIN accounts a ON a.name_key=g.name WHERE g.level>0 AND (?1=1 OR EXISTS(SELECT 1 FROM space_members m WHERE m.space_id=?1 AND m.name_key=g.name)) ORDER BY g.level DESC,g.kills DESC,a.name LIMIT 10")?;
        Ok(stmt
            .query_map([space], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let key = l.user.name.to_lowercase();
    let mut slots = [None; 4];
    if h.level > 0 {
        slots[h.class as usize] = Some((h.level, h.look));
    }
    if let Ok(mut stmt) = room
        .db
        .prepare_cached("SELECT class,level,look FROM game_reserves WHERE name=?1")
        && let Ok(rows) = stmt.query_map([&key], |r| {
            Ok((r.get::<_, usize>(0)?, r.get(1)?, r.get(2)?))
        })
    {
        for (i, level, look) in rows.flatten() {
            if let Some(slot) = slots.get_mut(i) {
                *slot = Some((level, look));
            }
        }
    }
    let ground = if h.level == 0 {
        Vec::new()
    } else {
        ground(&room.db, &key, h.class).unwrap_or_default()
    };
    let _ = l.send(Reply::Profile(Profile {
        ground,
        slots,
        hero: h.clone(),
        guild: guild(&room.db, space).unwrap_or_default(),
        trade: l.deal.clone(),
        ranks: ranks().unwrap_or_default(),
        log: msg.into(),
        space,
    }));
}
pub(super) fn checkpoint(room: &Room) {
    if !room.members.values().any(|l| l.game_dirty.get()) {
        return;
    }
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
        eprintln!("RPG save: {e}");
        return;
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
        class: Some(rand::random_range(0..4)),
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
fn loot_level(tier: u8, n: u32) -> u8 {
    let bonus = match n {
        0..=3999 => 0,
        4000..=6999 => 1,
        7000..=8799 => 2,
        8800..=9599 => 3,
        9600..=9899 => 4,
        9900..=9989 => 5,
        _ => 6,
    };
    tier.min(6) / 2 + bonus
}
fn rolled_item(name: &str, tier: u8) -> Item {
    let plus = loot_level(tier, roll(10000));
    Item {
        plus,
        peak: plus,
        ..item(name, tier)
    }
}
#[test]
fn levels_and_upgrade_floor() {
    for tier in 0..7 {
        assert!(loot_level(tier, 0) < loot_level(tier, 9999));
        assert!(loot_level(tier, 9999) < 10);
    }
    let mut it = Item::default();
    for plus in 0..10 {
        assert_eq!(it.plus, plus);
        let chance = it.chance();
        assert!(chance < 100 && chance > 0);
        assert!(it.upgrade(chance - 1));
        assert!(it.chance() < chance);
    }
    let mut old = Item {
        plus: 7,
        ..Default::default()
    };
    assert!(!old.upgrade(99));
    assert_eq!(old.plus, 6);
    for _ in 0..10 {
        assert!(!old.upgrade(99));
        assert_eq!(old.plus, 6);
    }
    assert!(old.upgrade(0));
    assert!(old.upgrade(0));
    assert!(!old.upgrade(99));
    assert_eq!(old.plus, 7);
}
// Cumulative weights per million, rarest first. Boss and chest floors apply afterwards.
const GEAR_ODDS: u32 = 5;
const CHEST_ODDS: u32 = 12;
fn rarity_at(n: u32) -> u8 {
    for (tier, limit) in [
        (6, 1318),
        (5, 5467),
        (4, 28517),
        (3, 81986),
        (2, 210312),
        (1, 440812),
    ] {
        if n < limit {
            return tier;
        }
    }
    0
}
fn rarity() -> u8 {
    rarity_at(rand::random_range(0..1_000_000))
}
#[test]
fn annual_unique_and_daily_mid_tier_targets() {
    let mut counts = [0; 7];
    for n in 0..1_000_000 {
        counts[rarity_at(n) as usize] += 1
    }
    assert_eq!(counts, [559188, 230500, 128326, 53469, 23050, 4149, 1318]);
    let p = counts[6] as f64 / 1e6;
    let gear = 15516.4 / GEAR_ODDS as f64 + 2920.;
    let chests = 15516.4 / CHEST_ODDS as f64 + 2920.;
    let expected = (gear + 730. + 3.) * p + chests * p * (2. - p);
    assert!((expected - 20.).abs() < 0.01);
    let middle = gear * f64::from(counts[2] + counts[3]) / 1e6 / 365.;
    assert!((middle - 3.).abs() < 0.001);
}
pub(super) fn announce(r: &Room, space: i64, source: String, it: &Item, class: u8, at: u64) {
    if it.rarity != 6 {
        return;
    }
    let Ok(title) =
        r.db.query_row("SELECT name FROM spaces WHERE id=?1", [space], |row| {
            row.get::<_, String>(0)
        })
    else {
        return;
    };
    let packet = json(&Reply::Battle(Battle {
        at,
        // Older viewers treat a chest-only frame as cosmetic, never as a combat reset.
        chest: Some((String::new(), 6)),
        unique: Some(UniqueDrop {
            space: title,
            source,
            slot: it.slot,
            kind: it.kind,
            plus: it.plus,
            class: it.class.unwrap_or(class),
        }),
        ..Default::default()
    }));
    for l in r
        .members
        .values()
        .filter(|l| l.space == space || l.media_space() == space)
    {
        let _ = l.control.try_send(packet.clone());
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
pub(super) fn ground(db: &Connection, key: &str, class: u8) -> Result<Vec<GroundLoot>> {
    let mut stmt = db.prepare_cached(
        "SELECT g.id,g.position,q.n,g.data FROM game_ground g JOIN
       (SELECT MIN(id) AS first,COUNT(*) AS n FROM game_ground JOIN game_rights ON box=id
        WHERE name=?1 AND class=?2 GROUP BY position) q ON g.id=q.first ORDER BY g.id",
    )?;
    let rows = stmt.query_map((key, class), |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, position, count, data) = row?;
        out.push(GroundLoot {
            id,
            position,
            count,
            contents: serde_json::from_str(&data)?,
        });
    }
    Ok(out)
}
pub(super) fn reward(
    db: &Connection,
    hitters: &[(String, u8)],
    bonus: bool,
    b: &Battle,
) -> Result<Vec<Item>> {
    if hitters.is_empty() {
        return Ok(Vec::new());
    }
    let gold = (b.area as u32 + 1) * if b.boss { 45 } else { 5 };
    let mut items = vec![Some(Loot::Gold(if bonus { gold * 2 } else { gold }))];
    if b.boss {
        items.push(Some(Loot::Gems(if b.world_boss { 3 } else { 1 })))
    }
    // One shared roll per distinct contributor, never a private copy.
    // A player switching characters mid-fight still contributes just once.
    for (i, (name, _)) in hitters.iter().enumerate() {
        if hitters[..i].iter().any(|(prior, _)| prior == name) {
            continue;
        }
        if b.boss || roll(CHEST_ODDS) == 0 {
            items.push(Some(Loot::Chest(rarity().max(if b.boss {
                1 + b.area / 4
            } else {
                0
            }))))
        }
        if b.world_boss {
            items.push(Some(Loot::Chest(3)))
        }
        if b.boss || roll(GEAR_ODDS) == 0 {
            items.push(Some(Loot::Gear(rolled_item(
                "",
                rarity().max(u8::from(b.boss)),
            ))))
        }
    }
    // The desktop has five clickable rows. Stack overflow boxes at the same
    // position so existing FIFO and atomic collection rules cover every row.
    for page in items.chunks(5) {
        db.execute(
            "INSERT INTO game_ground(position,data) VALUES(?1,?2)",
            (b.position, serde_json::to_string(page)?),
        )?;
        let id = db.last_insert_rowid();
        for (name, class) in hitters {
            db.execute(
                "INSERT INTO game_rights(box,name,class) VALUES(?1,?2,?3)",
                (id, name, class),
            )?;
        }
    }
    Ok(items
        .into_iter()
        .filter_map(|loot| match loot {
            Some(Loot::Gear(it)) if it.rarity == 6 => Some(it),
            _ => None,
        })
        .collect())
}
fn collect(
    db: &Connection,
    name: &str,
    h: &mut Hero,
    id: i64,
    slot: u8,
    notify: &mut Vec<String>,
) -> Result<String> {
    let key = name.to_lowercase();
    let raw:String=db.query_row("SELECT data FROM game_ground JOIN game_rights ON box=id WHERE id=?1 AND name=?2 AND class=?3",(id,key,h.class),|r|r.get(0)).optional()?.context("Bu kutu boş veya bu karakterin ganimet hakkı yok.")?;
    let mut contents: Vec<Option<Loot>> = serde_json::from_str(&raw)?;
    let prize = contents
        .get_mut(slot as usize)
        .and_then(Option::take)
        .context("Bu ganimet zaten alındı.")?;
    let msg = match prize {
        Loot::Gold(n) => {
            h.gold = h.gold.saturating_add(n);
            format!("+{n} altın")
        }
        Loot::Gems(n) => {
            h.gems = h.gems.saturating_add(n);
            format!("+{n} kristal")
        }
        Loot::Chest(t) => {
            let n = &mut h.chests[t as usize];
            *n = n.saturating_add(1);
            format!("{} sandık aldın", CHESTS[t as usize])
        }
        Loot::Gear(mut it) => {
            ensure!(
                h.items.len() < CAPACITY,
                "Çantan dolu. Yer açıp tekrar dene."
            );
            it.owner = name.into();
            let label = format!("{} +{} aldın", it.name(), it.plus);
            h.items.push(it);
            label
        }
    };
    *notify = db
        .prepare("SELECT DISTINCT name FROM game_rights WHERE box=?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if contents.iter().all(Option::is_none) {
        db.execute("DELETE FROM game_ground WHERE id=?1", [id])?;
    } else {
        db.execute(
            "UPDATE game_ground SET data=?1 WHERE id=?2",
            (serde_json::to_string(&contents)?, id),
        )?;
    }
    Ok(msg)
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
                    ensure!(b.items.len() < CAPACITY, "Çanta dolu");
                    b.items.push(give);
                    a.prepare_bag();
                    b.prepare_bag();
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
                    if left.user.voice
                        && right.user.voice
                        && left.shares_lobby(right)
                        && left.media_space() == left.space
                    {
                        let at = crew_ms() + 150;
                        for viewer in r.members.values().filter(|v| {
                            v.user.voice
                                && v.shares_lobby(left)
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
            let mut hero: Hero = match raw {
                Some(s) => serde_json::from_str(&s)?,
                None => Hero::default(),
            };
            hero.prepare_bag();
            r.members.get_mut(&id).unwrap().hero = Some(hero);
        }
        return Ok(String::new());
    }
    let mut h = l.hero.clone().context("Profil yükleniyor")?;
    ensure!(
        h.level > 0 || matches!(cmd, Cmd::Class(_) | Cmd::Look(_) | Cmd::Create(..)),
        "Önce sınıf seç"
    );
    let mut msg = String::new();
    let mut notify = Vec::new();
    let mut chest = None;
    let mut unique = None;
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
    let creating = match &cmd {
        Cmd::Create(_, n) => {
            ensure!(*n < 4, "Geçersiz görünüm");
            Some(*n)
        }
        _ => None,
    };
    match cmd {
        Cmd::DeleteHero(c, token) => {
            ensure!(h.class == c && token == h.incarnation, "Karakter değişti");
            ensure!(l.deal.is_none(), "Önce takası tamamla veya iptal et");
            for item in &mut h.items {
                item.equipped = false;
            }
            h = Hero {
                incarnation: rand::random::<u64>().max(1),
                class: c,
                items: h.items,
                gold: h.gold,
                gems: h.gems,
                chests: h.chests,
                ..Default::default()
            };
            msg = "Karakter silindi. Eşyaların yeni karakterin için saklandı.".into();
        }
        Cmd::Look(n) if n < 4 && h.level == 0 => h.look = n,
        Cmd::Class(c) | Cmd::Create(c, _) if c < 4 => {
            ensure!(
                creating.is_none() || h.level == 0 || h.class != c,
                "Bu sınıfta zaten bir karakterin var"
            );
            if h.level == 0 || h.class != c {
                ensure!(l.deal.is_none(), "Önce takası tamamla veya iptal et");
                let key = name.to_lowercase();
                let enabled = h.level == 0 || h.enabled;
                if h.level > 0 {
                    tx.execute("INSERT INTO game_reserves(name,class,level,look,data) VALUES(?1,?2,?3,?4,?5)",(&key,h.class,h.level,h.look,serde_json::to_string(&h)?))?;
                }
                let raw: Option<String> = tx
                    .query_row(
                        "SELECT data FROM game_reserves WHERE name=?1 AND class=?2",
                        (&key, c),
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(raw) = raw {
                    ensure!(creating.is_none(), "Bu sınıfta zaten bir karakterin var");
                    ensure!(
                        h.level > 0 || h.incarnation == 0,
                        "Önce yeni karakterini oluştur"
                    );
                    h = serde_json::from_str(&raw)?;
                    ensure!(h.class == c && h.level > 0, "Karakter kaydı geçersiz");
                    tx.execute(
                        "DELETE FROM game_reserves WHERE name=?1 AND class=?2",
                        (&key, c),
                    )?;
                } else {
                    let reset = h.level == 0 && h.incarnation != 0;
                    let mut fresh = Hero {
                        look: creating.unwrap_or(h.look),
                        ..Hero::new(c)
                    };
                    if reset {
                        fresh.items = h.items;
                        fresh.gold = h.gold;
                        fresh.gems = h.gems;
                        fresh.chests = h.chests;
                    } else {
                        for slot in [5, 1] {
                            fresh.items.push(Item {
                                slot,
                                equipped: true,
                                class: Some(c),
                                ..item(&name, 0)
                            });
                        }
                    }
                    h = fresh;
                    h.hp = h.max_hp();
                }
                h.enabled = enabled;
                msg = format!("{} · Seviye {}", CLASSES[c as usize], h.level);
            }
        }
        Cmd::Collect(key, slot) => {
            collect(&tx, &name, &mut h, key, slot, &mut notify)?;
        }
        Cmd::Skill(v) if v == 255 || v <= h.highest_skill() => h.skill = v,
        Cmd::Area(a) if h.can_hunt_in(a) => h.area = a,
        Cmd::Enable(v) => h.enabled = v,
        Cmd::MoveItem(k, cell) => {
            ensure!((cell as usize) < CAPACITY, "Geçersiz çanta gözü");
            let i = index(&h, k)?;
            let from = h.items[i].cell;
            if let Some(j) = h
                .items
                .iter()
                .position(|x| !x.equipped && x.cell == Some(cell))
            {
                h.items[j].cell = from;
            }
            h.items[i].equipped = false;
            h.items[i].cell = Some(cell);
        }
        Cmd::Equip(k) => {
            let i = index(&h, k)?;
            let slot = h.items[i].slot;
            let active = !h.items[i].equipped;
            let it = &h.items[i];
            ensure!(
                !active || it.fits(h.class),
                "Bu eşyayı yalnızca {} kuşanabilir.",
                it.class_name()
            );
            ensure!(
                !active || h.qualifies(it),
                "Gereken seviye {} · {} {}",
                it.required_level(),
                if it.needs_attack() {
                    "Saldırı"
                } else {
                    "Savunma"
                },
                it.required_stat()
            );
            let old_cell = it.cell;
            for x in &mut h.items {
                if x.slot == slot {
                    if active && x.equipped {
                        x.cell = old_cell;
                    }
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
            let before = x.plus;
            if x.upgrade(roll(100)) {
                msg = format!("{} +{}", x.name(), x.plus)
            } else {
                msg = if before == x.plus {
                    format!("Başarısız · +{} korundu", x.plus)
                } else {
                    format!(
                        "Başarısız · +{} → +{} (en yüksek +{})",
                        before, x.plus, x.peak
                    )
                }
            }
        }
        Cmd::Open(v) if v < 7 => {
            ensure!(h.items.len() < CAPACITY, "Çantada yer aç");
            let count = &mut h.chests[v as usize];
            ensure!(*count > 0, "Sandık yok");
            *count -= 1;
            h.opened += 1;
            let x = rolled_item(&name, v.max(rarity()));
            chest = Some(x.rarity);
            if x.rarity == 6 {
                unique = Some((x.clone(), h.class));
            }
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
                            ensure!(h.items.len() < CAPACITY, "Çanta dolu");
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
    let removed = h.prepare_bag();
    if removed > 0 {
        msg.push_str(&format!(
            "  Koşulu karşılanmayan {removed} parça çantaya döndü."
        ));
    }
    h.hp = h.hp.min(h.max_hp());
    save(&tx, &name, &h)?;
    tx.commit()?;
    r.members.get_mut(&id).unwrap().hero = Some(h);
    let l = &r.members[&id];
    let at = crew_ms() + 150;
    if let Some((it, class)) = unique {
        announce(r, space, format!("{name} · Sandık"), &it, class, at);
    }
    for (&k, other) in &r.members {
        if id != k && !notify.is_empty() && notify.contains(&other.user.name.to_lowercase()) {
            push(r, k, "Ortak ganimet güncellendi.");
        }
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
    if let Cmd::Desktop(show) = cmd {
        l.desktop = Some(show);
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
