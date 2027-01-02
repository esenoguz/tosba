include!("bestiary.rs");
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Loot {
    Gold(u32),
    Gems(u32),
    Chest(u8),
    Gear(Item),
}
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Hero {
    pub incarnation: u64,
    pub look: u8,
    pub enabled: bool,
    pub class: u8,
    pub level: u32,
    pub xp: u32,
    pub gold: u32,
    pub gems: u32,
    pub kills: u32,
    pub bosses: u32,
    pub deaths: u32,
    pub area: u8,
    pub pet: u8,
    pub pet_xp: u32,
    pub resting_xp: [u32; 8],
    pub chests: [u32; 7],
    pub items: Vec<Item>,
    pub hp: u32,
    pub skill: u8,
    pub opened: u32,
    pub donated: u32,
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub struct Item {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<u8>,
    pub id: u64,
    pub slot: u8,
    pub rarity: u8,
    pub plus: u8,
    #[serde(default)]
    pub peak: u8,
    pub kind: u8,
    pub equipped: bool,
    pub locked: bool,
    pub owner: String,
    pub found: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Guild {
    pub level: u32,
    pub xp: u32,
    pub gold: u32,
    pub castle: u32,
    pub wins: u32,
    pub vault: Vec<Item>,
    pub war: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Trade {
    pub revision: u64,
    pub from: String,
    pub to: String,
    pub offer: Item,
    pub want: Option<Item>,
    pub confirmed: bool,
    #[serde(default)]
    pub partner_confirmed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct GroundLoot {
    pub contents: Vec<Option<Loot>>,
    pub id: i64,
    pub position: u16,
    pub count: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Profile {
    #[serde(default)]
    pub slots: [Option<(u32, u8)>; 4],
    #[serde(default)]
    pub ground: Vec<GroundLoot>,
    pub hero: Hero,
    pub guild: Guild,
    pub trade: Option<Trade>,
    pub ranks: Vec<(String, u32, u32)>,
    pub log: String,
    pub space: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Cmd {
    Desktop(bool),
    Sync,
    Class(u8),
    Create(u8, u8),
    DeleteHero(u8, u64),
    Look(u8),
    Enable(bool),
    Area(u8),
    Pet(u8),
    Skill(u8),
    Equip(u64),
    MoveItem(u64, u8),
    Lock(u64),
    Sell(u64),
    Upgrade(u64),
    Collect(i64, u8),
    Open(u8),
    Donate,
    Castle,
    Deposit(u64),
    Withdraw(u64),
    War,
    Offer(u64, String),
    Counter(u64, Option<u64>),
    Confirm(u64),
    Cancel,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Fighter {
    #[serde(default)]
    pub look: u8,
    pub name: String,
    pub class: u8,
    pub level: u32,
    pub hp: u32,
    pub max_hp: u32,
    pub damage: u32,
    pub heal: u32,
    pub skill: u8,
    pub crit: bool,
    pub pet: u8,
    pub evolution: u8,
    pub gear: [Option<(u8, u8, u8)>; 15],
    pub friend: bool,
    #[serde(default)]
    pub bond: u8,
    #[serde(default)]
    pub partner: Option<u8>,
    #[serde(default)]
    pub effects: u16,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Battle {
    #[serde(default)]
    pub spectators: Vec<Fighter>,
    #[serde(default)]
    pub solo: bool,
    /// Horizontal location on the work area in thousandths.
    #[serde(default)]
    pub position: u16,
    #[serde(default)]
    pub approach_at: u64,
    pub at: u64,
    pub area: u8,
    pub monster: u8,
    pub boss: bool,
    pub hp: u32,
    pub max_hp: u32,
    pub party: Vec<Fighter>,
    pub drops: Vec<(String, u8)>,
    pub chest: Option<(String, u8)>,
    #[serde(default)]
    pub world_boss: bool,
    #[serde(default)]
    pub entrance: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<(String, String)>,
}

pub const CLASSES: [&str; 4] = ["Warrior", "Rogue", "Mage", "Priest"];
pub const AREAS: [&str; 10] = [
    "Yeşil Vadi",
    "Bambu Ormanı",
    "Kayalık Geçit",
    "Yüksek Yayla",
    "Yırtıcılar Vadisi",
    "Devler Ovası",
    "Buz Krallığı",
    "Kadim Dünya",
    "Lanetli Hisar",
    "Tanrılar Diyarı",
];
pub const PETS: [&str; 8] = [
    "Ejderha", "Kurt", "Kedi", "Tilki", "Hayalet", "Tosba", "Unicorn", "Civciv",
];
pub const SLOTS: [&str; 15] = [
    "Kask",
    "Zırh",
    "Eldiven",
    "Pantolon",
    "Bot",
    "Silah",
    "Sol el",
    "Pelerin",
    "Kanat",
    "Kolye",
    "Yüzük",
    "Yüzük II",
    "Küpe",
    "Tılsım",
    "Aura",
];
pub const RARITIES: [&str; 7] = [
    "Common",
    "Uncommon",
    "Rare",
    "Epic",
    "Legendary",
    "Mythic",
    "Unique",
];
pub const CHESTS: [&str; 7] = [
    "Ahşap", "Gümüş", "Altın", "Kristal", "Cehennem", "Ejderha", "Kozmik",
];
pub const LEVELS: [u32; 6] = [1, 5, 15, 30, 50, 75];
pub const SKILLS: [[&str; 6]; 4] = [
    [
        "Ezici Darbe",
        "Meydan Oku",
        "Demir Duvar",
        "Kan Yemini",
        "Yer Sarsıntısı",
        "Son Kale",
    ],
    [
        "Hızlı Kesik",
        "Çifte Hançer",
        "Zehirli Uç",
        "Sis Adımı",
        "Kusursuz Vuruş",
        "Gece İnfazı",
    ],
    [
        "Kıvılcım",
        "Kor Mührü",
        "Kırağı",
        "Zincir Yıldırım",
        "Buz Hapishanesi",
        "Göktaşı",
    ],
    [
        "Şifa",
        "Bahar Duası",
        "Kutsal Siper",
        "Can Nefesi",
        "Şafak Patlaması",
        "Yeniden Doğuş",
    ],
];
pub const DESCRIPTIONS: [[&str; 6]; 4] = [
    [
        "Güçlü yakın dövüş darbesi",
        "Düşmanı üzerine çek, hasarı azalt",
        "Ekibine kalkan ver",
        "Darbe ile can yenile",
        "Hedefi sersemlet",
        "Ekibi koru ve düşmanı üzerine çek",
    ],
    [
        "Hızlı bir saldırı yap",
        "İki kez vur",
        "Zamanla hasar ver",
        "Saldırıdan kaçın",
        "Kesin kritik vuruş",
        "Canı %35 altındaki hedefe ağır hasar",
    ],
    [
        "Enerji oku fırlat",
        "Düşmanı yak",
        "Hedefi yavaşlat",
        "Zincirleme elektrik hasarı",
        "Düşmanı dondur",
        "Ağır hasar ver ve yak",
    ],
    [
        "En yaralı dostunu iyileştir",
        "Ekibin canını yenile",
        "Ekibin aldığı hasarı azalt",
        "Düşen bir dostunu kaldır",
        "Hasar ver ve ekibi iyileştir",
        "Dirilt ve ekibe şifa ver",
    ],
];
pub const UNIQUE: [&str; 8] = [
    "Gece Yiyen",
    "Yıldırımın Öfkesi",
    "Ölümsüzün Tacı",
    "Ejderha Kalbi",
    "Hayalet Adımı",
    "Midas'ın Eldiveni",
    "Zaman Kırıcı",
    "Tosba'nın Kabuğu",
];
pub const EFFECTS: [&str; 8] = [
    "Can çalma",
    "Yıldırım",
    "Diriliş",
    "Ejder ateşi",
    "Gölge saldırısı",
    "Altın bonusu",
    "Dondurma",
    "Takım kalkanı",
];
pub const BAG_PAGES: usize = 5;
pub const BAG_PAGE: usize = 24;
pub const CAPACITY: usize = BAG_PAGES * BAG_PAGE;
impl Item {
    pub fn required_level(&self) -> u32 {
        [1, 2, 5, 12, 24, 40, 60][self.rarity.min(6) as usize] + u32::from(self.plus).pow(2) / 4
    }
    pub fn needs_attack(&self) -> bool {
        matches!(self.slot, 5 | 6 | 8 | 10 | 11 | 13 | 14)
    }
    pub fn required_stat(&self) -> u32 {
        let lv = self.required_level();
        let extra = u32::from(self.plus) / 2;
        if self.needs_attack() {
            12 + lv * 3 + 3 * extra
        } else {
            3 + lv + extra
        }
    }
    pub fn name(&self) -> String {
        if self.rarity == 6 {
            return UNIQUE[self.kind as usize % 8].into();
        }
        format!(
            "{} {}",
            [
                "Çayır", "Ayaz", "Safir", "Gölge", "Güneş", "Alev", "Bulut", "Yıldız"
            ][self.kind as usize % 8],
            SLOTS[self.slot as usize]
        )
    }
    pub fn power(&self) -> u32 {
        2 + self.rarity as u32 * 3 + self.plus as u32 * 2
    }
    pub fn cost(&self) -> u32 {
        (self.plus as u32 + 1) * 25 * (self.rarity as u32 + 1)
    }
    pub fn price(&self) -> u32 {
        self.power() * 4
    }
    pub fn after_failure(&self) -> u8 {
        self.plus.max(self.peak).saturating_sub(1).min(self.plus)
    }
    pub fn upgrade(&mut self, roll: u32) -> bool {
        self.peak = self.peak.max(self.plus);
        if roll < self.chance() {
            self.plus += 1;
            self.peak = self.peak.max(self.plus);
            true
        } else {
            self.plus = self.after_failure();
            false
        }
    }
    pub fn chance(&self) -> u32 {
        [95, 90, 85, 75, 65, 55, 45, 35, 25, 15, 0][self.plus.min(10) as usize]
    }
}
// XP to advance from levels 1..99. Calibrated in PROGRESSION.md for one 3h session per day.
const LEVEL_XP: [u32; 99] = [
    60, 92, 116, 143, 172, 203, 238, 275, 314, 391, 487, 590, 700, 819, 945, 1079, 1221, 1370,
    1528, 1693, 1865, 2046, 2234, 2430, 2634, 2845, 3064, 3291, 3526, 3768, 4019, 4276, 4542, 4815,
    5097, 5385, 5682, 5986, 6299, 6618, 6946, 7281, 7624, 7975, 8334, 8700, 9074, 9456, 9845,
    10243, 10648, 11060, 11481, 11909, 12345, 12789, 13240, 13700, 14167, 14791, 15678, 16635,
    17644, 18698, 19793, 20927, 22097, 23303, 24544, 25820, 27129, 28471, 29847, 31255, 32697,
    34170, 35676, 37215, 38785, 40388, 42022, 43689, 45387, 47117, 48880, 50674, 52499, 54357,
    56247, 58168, 60121, 62106, 64123, 66172, 68252, 70365, 72509, 74685, 76893,
];
#[test]
fn progression_milestones() {
    assert!(LEVEL_XP.windows(2).all(|a| a[0] < a[1]));
    for (level, total) in [(10, 1613), (60, 289675), (100, 1959504)] {
        assert_eq!(LEVEL_XP[..level - 1].iter().sum::<u32>(), total);
    }
}
impl Hero {
    // The old piece in the same slot must never qualify its replacement.
    pub fn available_stat(&self, it: &Item) -> u32 {
        let old = self.items.iter().find(|x| x.equipped && x.slot == it.slot);
        if it.needs_attack() {
            self.attack().saturating_sub(old.map_or(0, |x| {
                if x.slot == 5 {
                    x.power()
                } else {
                    x.power() / 5
                }
            }))
        } else {
            3 + self.level
                + u32::from(self.pet == 5) * 3
                + self
                    .items
                    .iter()
                    .filter(|x| x.equipped && x.slot != 5 && x.slot != it.slot)
                    .map(Item::power)
                    .sum::<u32>()
                    / 2
        }
    }
    pub fn qualifies(&self, it: &Item) -> bool {
        self.level >= it.required_level() && self.available_stat(it) >= it.required_stat()
    }
    pub fn prepare_bag(&mut self) -> usize {
        let mut removed = 0;
        while let Some(i) = self
            .items
            .iter()
            .position(|x| x.equipped && !self.qualifies(x))
        {
            self.items[i].equipped = false;
            removed += 1;
        }
        let mut taken = [false; CAPACITY];
        for x in &mut self.items {
            if x.equipped {
                x.cell = None;
                continue;
            }
            if let Some(c) = x.cell
                && (c as usize) < CAPACITY
                && !taken[c as usize]
            {
                taken[c as usize] = true;
            } else {
                x.cell = None;
            }
        }
        let mut free = (0..CAPACITY).filter(|&i| !taken[i]);
        for x in self
            .items
            .iter_mut()
            .filter(|x| !x.equipped && x.cell.is_none())
        {
            x.cell = free.next().map(|i| i as u8);
        }
        removed
    }
    pub fn hunt_level(&self) -> u32 {
        let level = self.level.clamp(1, 100);
        let cap = (u32::from(self.area) + 1) * 10;
        if level <= cap + 2 {
            level.min(cap)
        } else {
            level
        }
    }
    pub fn can_hunt_in(&self, region: u8) -> bool {
        let first = u32::from(region) * 10 + 1;
        region < 10 && (first..=first + 11).contains(&self.level)
    }
    pub fn new(class: u8) -> Self {
        let mut v = Self {
            incarnation: rand::random::<u64>().max(1),
            enabled: true,
            level: 1,
            class,
            gold: 100,
            chests: [2, 1, 0, 0, 0, 0, 0],
            skill: 255,
            ..Default::default()
        };
        v.hp = v.max_hp();
        v
    }
    pub fn attack(&self) -> u32 {
        12 + self.level * 3
            + self
                .items
                .iter()
                .filter(|x| x.equipped)
                .map(|x| {
                    if x.slot == 5 {
                        x.power()
                    } else {
                        x.power() / 5
                    }
                })
                .sum::<u32>()
            + self.evolution() as u32 * 3
            + u32::from(self.pet <= 1) * 2
    }
    pub fn defense(&self) -> u32 {
        3 + self.level
            + self
                .items
                .iter()
                .filter(|x| x.equipped && x.slot != 5)
                .map(Item::power)
                .sum::<u32>()
                / 2
            + u32::from(self.pet == 5) * 3
    }
    pub fn max_hp(&self) -> u32 {
        110 + self.level * 12 + if self.class == 0 { 35 } else { 0 } + self.defense() * 2
    }
    pub fn pet_level(&self, pet: u8) -> u32 {
        let xp = if pet == self.pet {
            self.pet_xp
        } else {
            self.resting_xp[usize::from(pet.min(7))]
        };
        (1 + xp / 20).min(100)
    }
    pub fn choose_pet(&mut self, pet: u8) {
        if pet != self.pet && pet < 8 {
            self.resting_xp[usize::from(self.pet.min(7))] = self.pet_xp;
            self.pet_xp = self.resting_xp[usize::from(pet)];
            self.pet = pet;
        }
    }
    pub fn evolution(&self) -> u8 {
        match self.pet_xp {
            0..=99 => 0,
            100..=499 => 1,
            _ => 2,
        }
    }
    pub fn highest_skill(&self) -> u8 {
        LEVELS
            .iter()
            .rposition(|l| *l <= self.level)
            .unwrap_or_default() as u8
    }
    pub fn next_xp(&self) -> u32 {
        LEVEL_XP[(self.level.clamp(1, 99) - 1) as usize]
    }
    pub fn unique(&self, k: u8) -> bool {
        self.items
            .iter()
            .any(|i| i.equipped && i.rarity == 6 && i.kind == k)
    }
}
#[cfg(test)]
mod progression_tests {
    use super::*;
    #[test]
    fn pet_experience_survives_switch_and_reload() {
        let mut hero = Hero::new(0);
        hero.pet_xp = 500;
        hero.choose_pet(1);
        assert_eq!(hero.evolution(), 0);
        hero.pet_xp = 105;
        let mut hero: Hero = serde_json::from_slice(&serde_json::to_vec(&hero).unwrap()).unwrap();
        hero.choose_pet(0);
        assert_eq!((hero.evolution(), hero.pet_level(1)), (2, 6));
        hero.choose_pet(1);
        assert_eq!(hero.pet_xp, 105);
    }
    #[test]
    fn chosen_gallery_roster() {
        let mut expected = [
            396, 291, 466, 186, 361, 221, 4, 292, 257, 362, 6, 302, 301, 336, 342, 237, 272, 238,
            309, 274, 310, 345, 311, 241, 277, 242, 312, 278, 282, 246, 401, 365, 366, 368, 439,
            369, 371, 373, 374, 411, 445, 412, 448, 384, 418, 386, 420, 422, 387, 423, 457, 459,
            390, 392, 462, 430, 465, 395, 393, 463,
        ];
        let mut actual = MOBS[..60].iter().map(|mob| mob.4).collect::<Vec<_>>();
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(actual, expected);
        for lv in 1..=100 {
            assert_eq!(MOBS.iter().filter(|m| m.5 == lv).count(), 2);
        }
        for lv in 1..=100 {
            assert_eq!(MOBS.iter().filter(|m| m.5 == lv).count(), 2);
        }
        for area in 0..10 {
            assert_eq!(MOBS.iter().filter(|m| m.2 == area && m.3).count(), 1);
            assert!(MOBS.iter().filter(|m| m.2 == area && !m.3).count() >= 5);
            assert!(
                MOBS.iter()
                    .any(|m| m.2 == area && !m.3 && m.5 == area * 10 + 1)
            );
            assert!(
                MOBS.iter()
                    .filter(|m| m.2 == area)
                    .all(|m| (m.5 - 1) / 10 == area)
            );
        }
    }
}
