// Z surowych danych tarkov.dev wybiera to, czego potrzebuje aplikacja: mapy, warstwy znaczników, questy i przedmioty.
use crate::{data::{exits::{Rule, exit_rule, transit_rule}, raw}, map::geo::Rect};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};

pub const VERSION: u32 = 5;

// Mapy, których tarkov.dev nie rysuje osobno, a są tym samym miejscem.
const SAME_PLACE: &[(&str, &str)] = &[("ground-zero-tutorial", "ground-zero"), ("the-lab-dark", "the-lab"), ("night-factory", "factory")];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct At {
    pub x: f32,
    pub y: Option<f32>,
    pub z: f32,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Pack {
    pub version: u32,
    pub mode: String,
    /// Kiedy pobrane, w milisekundach od 1970 roku.
    pub at: i64,
    pub maps: Vec<Map>,
    pub charts: Vec<Chart>,
    pub quests: Vec<Quest>,
    pub traders: HashMap<String, String>,
    pub layers: Vec<Layer>,
    pub items: Vec<Item>,
    /// Ile doświadczenia trzeba mieć na kolejne poziomy gracza, od pierwszego.
    pub levels: Vec<u32>,
    #[serde(skip)]
    quest_at: HashMap<String, usize>,
    #[serde(skip)]
    goal_at: HashMap<String, (usize, usize)>,
}

#[derive(Serialize, Deserialize)]
pub struct Map {
    pub id: String,
    pub slug: String,
    pub name_id: Option<String>,
    pub scene: Option<String>,
    /// Numer rysunku na liście `charts`.
    pub chart: Option<u8>,
    pub name: String,
    pub exits: Vec<Exit>,
    pub marks: Vec<Mark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Pmc,
    Scav,
    Shared,
    Transit,
}

#[derive(Serialize, Deserialize)]
pub struct Exit {
    pub name: String,
    pub side: Side,
    pub at: At,
    pub need: Vec<Need>,
    pub steps: Vec<String>,
    pub note: String,
}

/// Wystarczy jeden z tych przedmiotów (numery na liście `items`). `count` to 0, gdy chodzi o jedną sztukę.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub any: Vec<u16>,
    pub count: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub size: [u8; 2],
}

#[derive(Serialize, Deserialize)]
pub struct Layer {
    pub key: String,
    pub group: Group,
    pub name: String,
    /// Obrazek z tarkov.dev, np. `icon/lock` albo `category/<id>`.
    pub icon: Option<String>,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Group {
    Exits,
    Quests,
    Usable,
    Hazards,
    Containers,
    Loot,
    Spawns,
    Places,
}

#[derive(Serialize, Deserialize)]
pub struct Mark {
    /// Numery warstw. Przy loocie bywa ich kilka.
    pub layers: Vec<u8>,
    pub at: At,
    pub about: About,
}

#[derive(Serialize, Deserialize)]
pub enum About {
    Plain,
    Named(String),
    Lock { kind: String, key: Need },
    Switch { name: String, by: Option<String>, turns: Vec<String> },
    Area(Zone),
    Who(Vec<Foe>),
    Loot(Vec<u16>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Foe {
    pub name: String,
    pub chance: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    /// Obrys w metrach. Pusty, gdy znany jest tylko środek.
    pub shape: Vec<[f32; 2]>,
    pub top: Option<f32>,
    pub bottom: Option<f32>,
}

#[derive(Serialize, Deserialize)]
pub struct Quest {
    pub id: String,
    pub name: String,
    pub trader: String,
    pub faction: Option<String>,
    /// Od którego poziomu gracza można go dostać.
    pub level: u8,
    pub needs: Vec<QuestNeed>,
    pub wiki: Option<String>,
    pub goals: Vec<Goal>,
}
impl Quest {
    /// Czy to quest drugiej frakcji, którego gracz z tej (`side`) nigdy nie dostanie.
    pub fn is_foreign(&self, side: Option<&str>) -> bool {
        side.zip(self.faction.as_deref()).is_some_and(|(own, faction)| !own.eq_ignore_ascii_case(faction))
    }
}

#[derive(Serialize, Deserialize)]
pub struct QuestNeed {
    pub id: String,
    pub status: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub optional: bool,
    pub count: u32,
    /// Numery map, na których da się go zrobić. Pusta lista to dowolna.
    pub maps: Vec<u8>,
    pub points: Vec<Place>,
    /// Podpowiedzi, gdy tarkov.dev nie zna miejsca.
    pub hints: Vec<Place>,
    pub need: Vec<Need>,
    pub find: Option<Need>,
    /// Co na koniec oddaje się handlarzowi.
    pub give: Option<Need>,
    /// Mapy, na których leży to, czego się szuka. Najpierw ta, na której najłatwiej na to trafić.
    pub loose: Vec<u8>,
    /// Rodzaje skrzynek, w których najłatwiej to znaleźć, od najlepszego.
    pub boxes: Vec<String>,
    /// Ma to przy sobie tylu różnych bossów i strażników, że nie ma co zaznaczać ich na mapie.
    pub carried: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub map: u8,
    pub at: At,
    pub zone: Zone,
    /// Kto tu bywa i z jaką szansą. Szansa 0 znaczy, że nie jest znana.
    pub who: Option<Foe>,
    /// Wiadomo tylko, że to gdzieś w okolicy.
    pub near: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Chart {
    pub slug: String,
    pub rotation: f32,
    pub bounds: Rect,
    pub svg: Option<String>,
    pub base: Option<String>,
    pub base_name: Option<String>,
    pub base_height: Option<f32>,
    pub tiles: Option<Tiles>,
    pub floors: Vec<Floor>,
    pub labels: Vec<Label>,
    pub author: Option<String>,
    pub also: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Tiles {
    pub url: String,
    pub size: f32,
    pub transform: [f32; 4],
    pub min: u8,
    pub max: u8,
    pub bounds: Rect,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Floor {
    pub name: String,
    /// Grupa w rysunku.
    pub group: Option<String>,
    /// Adres zdjęć.
    pub tiles: Option<String>,
    pub extents: Vec<Extent>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Extent {
    pub height: [f32; 2],
    #[serde(default)]
    pub bounds: Option<Vec<Corners>>,
}

/// Dwa rogi prostokąta. W danych bywa za nimi jeszcze nazwa miejsca, niepotrzebna.
#[derive(Clone, Serialize)]
pub struct Corners(pub Rect);

impl<'de> Deserialize<'de> for Corners {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let all = Vec::<serde_json::Value>::deserialize(d)?;
        let corner = |i: usize| all.get(i).and_then(|v| serde_json::from_value::<[f32; 2]>(v.clone()).ok());
        Ok(Corners([corner(0), corner(1)].map(|c| c.unwrap_or_default())))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Label {
    pub at: [f32; 2],
    pub text: String,
    pub size: f32,
}

impl Pack {
    /// Spisy do szukania po numerach z gry. Nie zapisują się na dysku, więc po wczytaniu trzeba je zbudować.
    pub fn index(mut self) -> Pack {
        self.quest_at = self.quests.iter().enumerate().map(|(i, q)| (q.id.clone(), i)).collect();
        self.goal_at = self.quests.iter().enumerate().flat_map(|(i, q)| q.goals.iter().enumerate().map(move |(j, g)| (g.id.clone(), (i, j)))).collect();
        self
    }
    /// Poziom gracza, który ma tyle doświadczenia.
    pub fn level(&self, xp: u32) -> Option<u8> {
        Some(self.levels.partition_point(|need| *need <= xp) as u8).filter(|l| *l > 0)
    }
    pub fn quest_no(&self, id: &str) -> Option<usize> {
        self.quest_at.get(id).copied()
    }
    pub fn goal(&self, id: &str) -> Option<(&Quest, &Goal)> {
        self.goal_at.get(id).map(|&(i, j)| (&self.quests[i], &self.quests[i].goals[j]))
    }
    pub fn map(&self, id: &str) -> Option<usize> {
        self.maps.iter().position(|m| m.id == id)
    }
    /// Mapa, od której rysunek ma nazwę. Warianty, np. Ground Zero od 21 poziomu, mają ten sam rysunek.
    pub fn main_map(&self, chart: u8) -> usize {
        let slug = &self.charts[chart as usize].slug;
        self.maps.iter().position(|m| m.slug == *slug).or_else(|| self.maps.iter().position(|m| m.chart == Some(chart))).unwrap_or(0)
    }
}

// Cele bez współrzędnych, w których sama treść mówi, gdzie to jest: mapa, nazwa wyjścia, przejścia albo podpisu z mapy (lub numer rodzaju skrzynki)
// i czy to dokładnie tam, czy tylko w okolicy.
const KNOWN: &[(&str, &str, &str, bool)] = &[
    ("608a94ae1a66564e74191fc6", "reserve", "EXFIL_Bunker_D2", true),             // Back Door
    ("6a8731e6baeab185affc4b4a", "lighthouse", "tr_lighthouse_reserve_DESC", false), // Information Source
    ("5975de1f86f7744ca53b7c82", "customs", "5937ef2b86f77408a47244b3", true),    // Background Check
    ("66aba85403e0ee3101042878", "streets-of-tarkov", "STR_TRANSIT_5_DESC", false), // Beneath The Streets
    ("6a763f75f576e81b8e6b8f67", "lighthouse", "EXFIL_Train", false),             // Scope the Clearing
    ("6a763f7f1ededcaf200ca692", "lighthouse", "EXFIL_Train", false),
    ("6a763f8ad239ab959b01b406", "lighthouse", "Woods", false),
    ("6a7644d7cd5859d2bae67b94", "lighthouse", "Island", false), // Ease the Move
    ("6a7644e7e4bd2d87892d3cfb", "lighthouse", "Island", false),
    ("6a7644f49281c8eb4d773659", "lighthouse", "Grotto", false),
];
// Strefy bossów, których tarkov.dev nie umieszcza na mapie, i podpisy, przy których leżą.
const BOSS_ZONES: &[(&str, &str)] = &[("ZoneDormitory", "Dorms"), ("ZoneGasStation", "New Gas"), ("ZonePort", "Pier")];

// Te warstwy są na początku wyłączone, bo jest ich dużo, a rzadko o nie chodzi.
const QUIET: &[&str] = &[
    "extract_scav", "extract_transit", "place-names", "stationarygun", "spawn_pmc", "spawn_scav",
    "container_duffle-bag", "container_wooden-ammo-box", "container_grenade-box", "container_weapon-box", "container_wooden-crate",
    "container_plastic-suitcase", "container_dead-scav", "container_cash-register",
    "loot_battle-pass-documents", "loot_info-items", "loot_others", "loot_injectors", "loot_household-materials", "loot_energy-elements",
];

// Bossowie, którzy na tarkov.dev mają osobną warstwę i ikonę.
const OWN_SPAWN: &[&str] = &["cultist-priest", "rogue", "black-div", "af", "bloodhound"];
const CONTAINER_ICONS: &[(&str, &str)] = &[
    ("bank-cash-register", "cash-register"), ("bank-safe", "safe"), ("pmc-body", "dead-scav"), ("civilian-body", "dead-scav"), ("scav-body", "dead-scav"),
    ("lab-technician-body", "dead-scav"), ("medical-supply-crate", "crate"), ("ration-supply-crate", "crate"), ("technical-supply-crate", "crate"), ("shturmans-stash", "weapon-box"),
];

fn look<'a>(table: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn round(n: f32) -> f32 {
    (n as f64 * 100.).round() as f32 / 100.
}
fn place(p: raw::Spot) -> At {
    At { x: round(p.x), y: p.y.map(round), z: round(p.z) }
}
fn zone(a: &raw::Area) -> Zone {
    let shape = if a.outline.len() > 2 { a.outline.iter().map(|c| [round(c.x), round(c.z)]).collect() } else { vec![] };
    Zone { shape, top: a.top, bottom: a.bottom.or(a.botom) }
}
fn spot(map: u8, at: At) -> Place {
    Place { map, at, zone: Zone::default(), who: None, near: false }
}
/// Punkt najbliższy wszystkim pozostałym.
fn middle(all: &[raw::Spot]) -> Option<raw::Spot> {
    let far = |a: &raw::Spot| all.iter().map(|b| (a.x - b.x).hypot(a.z - b.z)).sum::<f32>();
    all.iter().min_by(|a, b| far(a).total_cmp(&far(b))).copied()
}

pub fn build_charts(groups: &[raw::Group]) -> Vec<Chart> {
    let mut charts = Vec::new();
    for group in groups {
        let Some(m) = group.maps.iter().find(|m| m.projection == "interactive") else { continue };
        let Some(bounds) = m.svg_bounds.filter(|_| m.svg_path.is_some()).or(m.bounds) else { continue };
        charts.push(Chart {
            slug: group.normalized_name.clone(),
            rotation: m.coordinate_rotation.unwrap_or(0.),
            bounds,
            svg: m.svg_path.clone(),
            base: m.svg_layer.clone(),
            base_name: m.layer_label.clone(),
            base_height: m.height_range.as_ref().and_then(|h| h.first().copied()),
            tiles: m.tile_path.as_ref().zip(m.transform).map(|(url, transform)| Tiles {
                url: url.clone(),
                size: m.tile_size.unwrap_or(256.),
                transform,
                min: m.min_zoom.unwrap_or(1),
                max: m.max_zoom.unwrap_or(5),
                bounds: m.bounds.unwrap_or(bounds),
            }),
            floors: m.layers.iter().map(|l| Floor { name: l.name.clone(), group: l.svg_layer.clone(), tiles: l.tile_path.clone(), extents: l.extents.to_vec() }).collect(),
            labels: m.labels.iter().map(|l| Label { at: l.position, text: l.text.clone(), size: l.size.unwrap_or(100.) }).collect(),
            author: m.author.clone(),
            also: m.alt_maps.clone().unwrap_or_default(),
        });
    }
    charts
}

pub struct Raw {
    pub tasks: raw::Tasks,
    pub tasks_en: raw::Texts,
    pub maps: raw::Maps,
    pub maps_en: raw::Texts,
    pub traders: raw::Many<raw::Trader>,
    pub traders_en: raw::Texts,
    pub items: raw::Items,
    pub items_en: raw::Texts,
}

/// Przedmioty, o których coś mówi mapa albo quest. Nazwy przedmiotów z questów są przy questach.
struct Shelf<'a> {
    raw: &'a Raw,
    sizes: HashMap<&'a str, [u8; 2]>,
    items: Vec<Item>,
    ids: HashMap<&'a str, Option<u16>>,
}

impl<'a> Shelf<'a> {
    fn item(&mut self, id: &'a str) -> Option<u16> {
        if let Some(known) = self.ids.get(id) {
            return *known;
        }
        let key = format!("{id} Name");
        let name = self.raw.items_en.get(&key).or_else(|| self.raw.tasks_en.get(&key)).filter(|n| !n.is_empty());
        let no = name.and_then(|name| {
            self.items.push(Item { id: id.into(), name: name.into(), size: self.sizes.get(id).copied().unwrap_or([1, 1]) });
            u16::try_from(self.items.len() - 1).ok()
        });
        self.ids.insert(id, no);
        no
    }
    fn any(&mut self, ids: impl IntoIterator<Item = &'a str>, count: f64) -> Option<Need> {
        let any: Vec<u16> = ids.into_iter().filter_map(|id| self.item(id)).collect();
        (!any.is_empty()).then_some(Need { any, count: if count > 1. { count as u32 } else { 0 } })
    }
    fn exit(&mut self, e: &'a raw::Exit, side: Side, name: &Option<String>, rule: Rule) -> Exit {
        let mut need: Vec<Need> = rule.need.iter().filter_map(|ids| self.any(ids.iter().copied(), 1.)).collect();
        need.extend(e.transfer_item.as_ref().and_then(|pay| self.any([pay.item.as_str()], pay.count)));
        Exit { name: self.raw.maps_en.say(name), side, at: place(e.position), need, steps: rule.steps.iter().map(|s| s.to_string()).collect(), note: rule.note.into() }
    }
}

/// Warstwy jak na tarkov.dev, w kolejności, w jakiej trafiają się na mapach.
#[derive(Default)]
struct Layers(Vec<Layer>);

impl Layers {
    fn add(&mut self, group: Group, key: &str, name: &str, icon: Option<String>) -> u8 {
        let at = self.0.iter().position(|l| l.key == key).unwrap_or_else(|| {
            self.0.push(Layer { key: key.into(), group, name: name.into(), icon, on: !QUIET.contains(&key) });
            self.0.len() - 1
        });
        at as u8
    }
    fn own(&mut self, group: Group, key: &str, name: &str) -> u8 {
        self.add(group, key, name, Some(format!("icon/{key}")))
    }
}

pub fn build(raw: &Raw, charts: Vec<Chart>, mode: &str, at: i64) -> Pack {
    let sizes = raw.items.items.iter().chain(raw.tasks.quest_items.iter()).map(|i| (i.id.as_str(), [i.width.unwrap_or(1), i.height.unwrap_or(1)])).collect();
    let mut shelf = Shelf { raw, sizes, items: vec![], ids: HashMap::new() };
    let chart_of = |slug: &str| {
        let find = |s: &str| charts.iter().position(|c| c.slug == s);
        find(slug).or_else(|| find(look(SAME_PLACE, slug)?)).or_else(|| charts.iter().position(|c| c.also.iter().any(|a| a == slug))).map(|i| i as u8)
    };

    let mut maps: Vec<Map> = Vec::new();
    for m in raw.maps.maps.iter() {
        let chart = chart_of(&m.normalized_name);
        let slug = chart.map_or("", |c| charts[c as usize].slug.as_str());
        let mut exits: Vec<Exit> = Vec::new();
        for e in m.extracts.iter() {
            let side = match e.faction.as_deref() {
                Some("pmc") => Side::Pmc,
                Some("scav") => Side::Scav,
                _ => Side::Shared,
            };
            exits.push(shelf.exit(e, side, &e.name, exit_rule(slug, e.name.as_deref().unwrap_or_default())));
        }
        for t in m.transits.iter() {
            exits.push(shelf.exit(t, Side::Transit, &t.description, transit_rule(slug, t.description.as_deref().unwrap_or_default())));
        }
        maps.push(Map { id: m.id.clone(), slug: m.normalized_name.clone(), name_id: m.name_id.clone(), scene: m.scene_path.clone(), chart, name: raw.maps_en.say(&m.name), exits, marks: vec![] });
    }

    let quests = Clues::new(raw, &charts, &maps).quests(&mut shelf);
    let mut layers = Layers::default();
    for (key, name) in [("extract_pmc", "PMC"), ("extract_scav", "Scav"), ("extract_shared", "Shared"), ("extract_transit", "Transits")] {
        layers.own(Group::Exits, key, name);
    }
    layers.add(Group::Quests, "quest_own", "Your quests", None);
    layers.add(Group::Quests, "quest_other", "Other quests", Some("icon/quest_objective".into()));
    for (i, m) in raw.maps.maps.iter().enumerate() {
        if let Some(chart) = maps[i].chart {
            maps[i].marks = marks(raw, m, charts[chart as usize].bounds, &mut layers, &mut shelf);
        }
    }
    layers.add(Group::Places, "place-names", "Place names", None);

    let traders = raw.traders.iter().filter_map(|t| Some((t.id.clone(), raw.traders_en.get(&format!("{} Nickname", t.id))?.to_owned()))).collect();
    let items = shelf.items;
    let levels = raw.items.player_levels.iter().scan(0, |sum, l| { *sum += l.exp; Some(*sum) }).collect();
    Pack { version: VERSION, mode: mode.into(), at, maps, charts, quests, traders, layers: layers.0, items, levels, ..Default::default() }.index()
}

/// Znaczniki jednej mapy. Te spoza rysunku odpadają.
fn marks<'a>(raw: &'a Raw, m: &'a raw::Map, bounds: Rect, layers: &mut Layers, shelf: &mut Shelf<'a>) -> Vec<Mark> {
    let mut out: Vec<Mark> = Vec::new();
    let text = |key: &Option<String>| raw.maps_en.say(key);
    let mut put = |layers: Vec<u8>, p: raw::Spot, about: About| {
        if crate::map::geo::in_box(p.x, p.z, bounds) {
            out.push(Mark { layers, at: place(p), about });
        }
    };

    for l in m.locks.iter() {
        if let Some(key) = l.key.as_deref().and_then(|k| shelf.any([k], 1.)) {
            put(vec![layers.own(Group::Usable, "lock", "Locks")], l.position, About::Lock { kind: l.lock_type.clone(), key });
        }
    }
    let switches: HashMap<&str, String> = m.switches.iter().map(|s| (s.id.as_str(), text(&s.name))).collect();
    for s in m.switches.iter() {
        let turns = s.activates.iter().filter_map(|a| switches.get(a.switch.as_str()).filter(|n| !n.is_empty()).cloned()).collect();
        let by = s.activated_by.as_str().and_then(|id| switches.get(id)).cloned();
        put(vec![layers.own(Group::Usable, "switch", "Switches")], s.position, About::Switch { name: text(&s.name), by, turns });
    }
    for w in m.stationary_weapons.iter() {
        let gun = raw.maps.stationary_weapons.iter().find(|g| g.id.as_deref() == Some(&w.stationary_weapon));
        put(vec![layers.own(Group::Usable, "stationarygun", "Stationary guns")], w.position, About::Named(gun.map(|g| text(&g.name)).unwrap_or_default()));
    }

    for h in m.hazards.iter() {
        let name = match h.hazard_type.as_str() {
            "minefield" => "Minefields",
            "sniper" => "Border snipers",
            "hazard" => "Other",
            other => other,
        };
        put(vec![layers.add(Group::Hazards, &format!("hazard_{}", h.hazard_type), name, Some("icon/hazard".into()))], h.position, About::Area(zone(h)));
    }
    for h in m.artillery.iter().flat_map(|a| a.zones.iter()) {
        put(vec![layers.own(Group::Hazards, "hazard_mortar", "Mortar shelling")], h.position, About::Area(zone(h)));
    }

    for s in m.spawns.iter() {
        let is = |c: &str| s.categories.iter().any(|x| x == c);
        let side = |c: &str| s.sides.iter().any(|x| x == c);
        if is("boss") {
            // Kto może się pojawić w tej strefie.
            let mut who: Vec<(&str, Foe)> = Vec::new();
            for b in m.bosses.iter() {
                let Some(mob) = raw.maps.mobs.get(&b.mob) else { continue };
                if who.iter().any(|(n, _)| *n == mob.normalized_name) || !b.spawn_locations.iter().any(|l| Some(&l.spawn_key) == s.zone_name.as_ref()) {
                    continue;
                }
                who.push((&mob.normalized_name, Foe { name: text(&mob.name), chance: (b.spawn_chance * 100.).round() as u8 }));
            }
            if let Some((first, foe)) = who.first() {
                let layer = if who.len() == 1 && OWN_SPAWN.contains(first) {
                    layers.own(Group::Spawns, &format!("spawn_{first}"), &foe.name)
                } else {
                    layers.own(Group::Spawns, "spawn_boss", "Bosses")
                };
                put(vec![layer], s.position, About::Who(who.into_iter().map(|(_, foe)| foe).collect()));
            } else if is("bot") && side("scav") {
                put(vec![layers.own(Group::Spawns, "spawn_scav", "Scavs")], s.position, About::Plain);
            }
        } else if is("player") {
            if side("pmc") || side("all") {
                put(vec![layers.own(Group::Spawns, "spawn_pmc", "PMC")], s.position, About::Plain);
            }
        } else if is("sniper") {
            put(vec![layers.own(Group::Spawns, "spawn_sniper_scav", "Sniper Scavs")], s.position, About::Plain);
        } else if side("scav") && (is("bot") || is("all")) {
            put(vec![layers.own(Group::Spawns, "spawn_scav", "Scavs")], s.position, About::Plain);
        }
    }

    for c in m.loot_containers.iter() {
        let Some(kind) = raw.maps.loot_containers.iter().find(|t| t.id.as_deref() == Some(&c.loot_container)) else { continue };
        let slug = kind.normalized_name.as_str();
        let icon = format!("icon/container_{}", look(CONTAINER_ICONS, slug).unwrap_or(slug));
        put(vec![layers.add(Group::Containers, &format!("container_{slug}"), &text(&kind.name), Some(icon))], c.position, About::Plain);
    }
    let categories: HashMap<&str, &raw::Category> = raw.items.handbook_categories.iter().map(|c| (c.id.as_str(), c)).collect();
    let category: HashMap<&str, &raw::Category> = raw.items.items.iter().filter_map(|i| Some((i.id.as_str(), *categories.get(i.handbook_categories.as_ref()?.first()?.as_str())?))).collect();
    for l in m.loot_loose.iter() {
        let mut seen = HashSet::new();
        let (mut loot, mut on) = (Vec::new(), Vec::new());
        for id in l.items.iter().filter(|id| seen.insert(id.as_str())) {
            let (Some(c), Some(item)) = (category.get(id.as_str()), shelf.item(id)) else { continue };
            // Kategorie kluczy noszą samą nazwę mapy, więc dostają dopisek.
            let is_key = c.parent.as_deref().and_then(|p| categories.get(p)).is_some_and(|p| p.normalized_name.ends_with("-keys"));
            let name = format!("{}{}", raw.items_en.get(&c.name).unwrap_or_default(), if is_key { " keys" } else { "" });
            let layer = layers.add(Group::Loot, &format!("loot_{}", c.normalized_name), &name, Some(format!("category/{}", c.id)));
            loot.push(item);
            if !on.contains(&layer) {
                on.push(layer);
            }
        }
        if !loot.is_empty() {
            put(on, l.position, About::Loot(loot));
        }
    }
    for b in m.btr_stops.iter() {
        put(vec![layers.add(Group::Places, "btr-stop", "BTR stops", Some("icon/btr_stop".into()))], b.at, About::Named(text(&b.name)));
    }
    out
}

/// Co bywa w jakiej skrzynce, z tabel lootu na Escape from Tarkov Wiki (CC BY-NC-SA).
/// W pliku są najpierw rodzaje skrzynek i ile różnych rzeczy się w nich trafia, a po pustej linii przedmioty z literami skrzynek: a to pierwszy rodzaj, b drugi i tak dalej.
struct Boxes {
    kinds: Vec<(&'static str, f32)>,
    of: HashMap<&'static str, &'static str>,
}

impl Boxes {
    fn read() -> Boxes {
        let mut lines = include_str!("../../assets/boxes.txt").lines().map(|l| l.split_once(' ').unwrap_or_default());
        let kinds = lines.by_ref().take_while(|l| !l.0.is_empty()).map(|(kind, n)| (kind, n.parse().unwrap_or(f32::MAX))).collect();
        Boxes { kinds, of: lines.collect() }
    }

    /// Gdzie najłatwiej o którąś z tych rzeczy. Im mniej innych trafia się w skrzynce, tym lepiej.
    fn best(&self, ids: &[&str]) -> Vec<String> {
        let odds = |(i, (kind, all)): (usize, &(&'static str, f32))| {
            let letter = (b'a' + i as u8) as char;
            (*kind, ids.iter().filter(|id| self.of.get(*id).is_some_and(|of| of.contains(letter))).count() as f32 / all)
        };
        let mut odds: Vec<(&str, f32)> = self.kinds.iter().enumerate().map(odds).filter(|o| o.1 > 0.).collect();
        odds.sort_by(|a, b| b.1.total_cmp(&a.1));
        let enough = odds.first().map_or(0., |o| o.1 / 3.);
        odds.into_iter().take(3).filter(|o| o.1 >= enough).map(|(kind, _)| kind.into()).collect()
    }
}

/// Szuka miejsc do celów, przy których tarkov.dev ich nie podaje.
struct Clues<'a, 'm> {
    raw: &'a Raw,
    charts: &'m [Chart],
    maps: &'m [Map],
    /// Luźny loot: przedmiot i suma szans na każdej mapie, że w jakimś miejscu leży właśnie on.
    odds: HashMap<&'a str, Vec<(u8, f32)>>,
    /// Przedmiot i bossowie albo strażnicy, którzy mogą go mieć.
    carried: HashMap<&'a str, HashSet<&'a String>>,
    boxes: Boxes,
}

fn all(ids: &Option<Vec<String>>) -> Vec<&str> {
    ids.iter().flatten().map(String::as_str).collect()
}
fn one(id: &Option<String>) -> Vec<&str> {
    id.as_deref().into_iter().collect()
}

impl<'a, 'm> Clues<'a, 'm> {
    fn new(raw: &'a Raw, charts: &'m [Chart], maps: &'m [Map]) -> Self {
        let mut odds: HashMap<&str, Vec<(u8, f32)>> = HashMap::new();
        for (i, m) in raw.maps.maps.iter().enumerate().filter(|(i, _)| maps[*i].chart.is_some()) {
            for l in m.loot_loose.iter() {
                let pool: HashSet<&str> = l.items.iter().map(String::as_str).collect();
                for id in &pool {
                    let on = odds.entry(id).or_default();
                    if on.last().is_none_or(|(map, _)| *map != i as u8) {
                        on.push((i as u8, 0.));
                    }
                    on.last_mut().unwrap().1 += 1. / pool.len() as f32;
                }
            }
        }
        let alive: HashSet<&str> = raw.maps.maps.iter().flat_map(|m| m.bosses.iter()).flat_map(|b| b.escorts.iter().map(|e| e.mob.as_str()).chain([b.mob.as_str()])).collect();
        let mut carried: HashMap<&str, HashSet<&String>> = HashMap::new();
        for (mob, has) in raw.maps.mobs.iter().filter(|(mob, _)| alive.contains(mob.as_str())) {
            for held in has.equipment.iter().flat_map(|e| e.contains.iter().chain([e])).chain(has.items.iter()) {
                carried.entry(&held.item).or_default().insert(mob);
            }
        }
        Clues { raw, charts, maps, odds, carried, boxes: Boxes::read() }
    }

    fn map_no(&self, id: &str) -> Option<u8> {
        self.maps.iter().position(|m| m.id == id).map(|i| i as u8)
    }

    /// Mapy celu, a gdy cel ich nie podaje, to wszystkie.
    fn maps_for(&self, ids: &'a Option<Vec<String>>) -> impl Iterator<Item = (u8, &'a raw::Map)> + use<'a, 'm> {
        let ids = ids.as_deref().unwrap_or_default();
        self.raw.maps.maps.iter().enumerate().filter(move |(_, m)| ids.is_empty() || ids.contains(&m.id)).map(|(i, m)| (i as u8, m))
    }

    fn label(&self, map: u8, name: &str) -> Option<At> {
        let l = self.charts[self.maps[map as usize].chart? as usize].labels.iter().find(|l| l.text == name)?;
        Some(At { x: round(l.at[0]), y: None, z: round(l.at[1]) })
    }

    /// Wyjście albo przejście, które cel wymienia: w danych albo tylko w treści.
    fn exits(&self, o: &'a raw::Objective) -> Vec<Place> {
        let words = self.raw.tasks_en.say(&o.description);
        let mut out = Vec::new();
        for (map, m) in self.maps_for(&o.maps) {
            let here = self.raw.maps_en.say(&m.name);
            let is_it = |e: &raw::Exit| match (&e.name, &e.description) {
                (Some(name), _) => o.exit_name.as_ref() == Some(name) || words.contains(&format!("{here} through {}", self.raw.maps_en.say(&e.name))),
                (None, Some(to)) => {
                    o.exit_name.as_ref().is_some_and(|x| *to == format!("{x}_DESC"))
                        || words.contains(&format!("transit from {here} to {}", self.raw.maps_en.say(&e.description).replace("Transit to ", "")))
                }
                _ => false,
            };
            out.extend(m.extracts.iter().chain(m.transits.iter()).filter(|e| is_it(e)).map(|e| spot(map, place(e.position))));
        }
        out
    }

    /// Gdzie pojawia się boss albo jego straż: jedno miejsce na strefę i szansa, że będzie właśnie tam. Dla Scava snajpera każde jego stanowisko.
    fn foes(&self, names: &[String], ids: &'a Option<Vec<String>>) -> Vec<Place> {
        let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
        let is = |mob: &str| wanted.contains(&mob.to_lowercase());
        let mut out = Vec::new();
        for (map, m) in self.maps_for(ids) {
            let mut zones: Vec<(String, Place)> = Vec::new();
            for b in m.bosses.iter().filter(|b| is(&b.mob) || b.escorts.iter().any(|e| is(&e.mob))) {
                let name = self.raw.maps.mobs.get(&b.mob).map(|x| self.raw.maps_en.say(&x.name)).unwrap_or_default();
                for l in b.spawn_locations.iter() {
                    let (key, chance) = (format!("{} {}", b.mob, l.spawn_key), (b.spawn_chance * l.chance * 100.).round() as u8);
                    let known = middle(&l.positions).map(place);
                    let Some(at) = known.or_else(|| self.label(map, look(BOSS_ZONES, &l.spawn_key)?)) else { continue };
                    let here = Place { who: Some(Foe { name: name.clone(), chance }), near: known.is_none(), ..spot(map, at) };
                    match zones.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, old)) if old.who.as_ref().is_some_and(|w| w.chance >= chance) => {}
                        Some((_, old)) => *old = here,
                        None => zones.push((key, here)),
                    }
                }
            }
            out.extend(zones.into_iter().map(|(_, p)| p));
            if is("marksman") && !is("savage") {
                let snipers = m.spawns.iter().filter(|s| s.categories.iter().any(|c| c == "sniper"));
                out.extend(snipers.map(|s| Place { who: Some(Foe { name: "Sniper Scav".into(), chance: 0 }), ..spot(map, place(s.position)) }));
            }
        }
        out
    }

    fn known(&self, goal: &str) -> Option<Place> {
        let (_, slug, name, exact) = KNOWN.iter().find(|n| n.0 == goal)?;
        let (map, m) = self.raw.maps.maps.iter().enumerate().find(|(_, m)| m.normalized_name == *slug)?;
        let says = |key: &Option<String>| key.as_ref().is_some_and(|k| k.contains(name) || self.raw.maps_en.get(k).is_some_and(|t| t.contains(name)));
        let exit = m.extracts.iter().chain(m.transits.iter()).find(|e| says(&e.name) || says(&e.description));
        let lid = || m.loot_containers.iter().find(|c| c.loot_container == *name).map(|c| place(c.position));
        let at = exit.map(|e| place(e.position)).or_else(lid).or_else(|| self.label(map as u8, name))?;
        Some(Place { near: !exact, ..spot(map as u8, at) })
    }

    /// Mapy, na których leży któraś z tych rzeczy. Całe kategorie, np. leki, pokazują już warstwy loota.
    fn loose_on(&self, ids: &[&str]) -> Vec<u8> {
        if ids.len() > 4 {
            return vec![];
        }
        let mut sum: Vec<(u8, f32)> = Vec::new();
        for (map, n) in ids.iter().filter_map(|id| self.odds.get(id)).flatten() {
            match sum.iter_mut().find(|(m, _)| m == map) {
                Some(s) => s.1 += n,
                None => sum.push((*map, *n)),
            }
        }
        sum.sort_by(|a, b| b.1.total_cmp(&a.1));
        sum.into_iter().map(|(map, _)| map).collect()
    }

    fn quests(&self, shelf: &mut Shelf<'a>) -> Vec<Quest> {
        let mut out = Vec::new();
        for t in self.raw.tasks.tasks.iter() {
            // Gdy quest ma osobno „znajdź” i „oddaj” tę samą rzecz, szuka się jej tylko przy pierwszym.
            let looked: HashSet<&str> = t.objectives.iter().filter(|o| o.kind == "findItem").flat_map(|o| all(&o.items)).collect();
            out.push(Quest {
                id: t.id.clone(),
                name: self.raw.tasks_en.say(&t.name),
                trader: t.trader.clone().unwrap_or_default(),
                faction: t.faction_name.clone().filter(|f| f != "Any"),
                level: t.min_player_level.unwrap_or(0),
                needs: t.task_requirements.iter().map(|r| QuestNeed { id: r.task.clone(), status: r.status.clone() }).collect(),
                wiki: t.wiki_link.clone(),
                goals: t.objectives.iter().map(|o| self.goal(o, &looked, shelf)).collect(),
            });
        }
        out
    }

    fn goal(&self, o: &'a raw::Objective, looked: &HashSet<&str>, shelf: &mut Shelf<'a>) -> Goal {
        let mut points: Vec<Place> = Vec::new();
        let mut add = |map: Option<u8>, p: raw::Spot, zone: Zone| {
            let Some(map) = map else { return };
            let at = place(p);
            let same = |a: At, b: At| a.x.round() == b.x.round() && a.z.round() == b.z.round() && a.y.unwrap_or(0.).round() == b.y.unwrap_or(0.).round();
            if !points.iter().any(|q| q.map == map && same(q.at, at)) {
                points.push(Place { zone, ..spot(map, at) });
            }
        };
        for z in o.zones.iter() {
            add(z.map.as_deref().and_then(|m| self.map_no(m)), z.position, zone(z));
        }
        for l in o.possible_locations.iter() {
            for p in l.positions.iter() {
                add(self.map_no(&l.map), *p, Zone::default());
            }
        }

        // Co trzeba mieć przy sobie, a czego się szuka. Rzeczy oddawane handlarzowi nie są potrzebne w rajdzie.
        let own = match o.kind.as_str() {
            "mark" => one(&o.marker_item),
            "plantItem" => all(&o.items),
            "plantQuestItem" => one(&o.quest_item),
            "useItem" => all(&o.use_any),
            _ => vec![],
        };
        let sought = match o.kind.as_str() {
            "findItem" => all(&o.items),
            "findQuestItem" => one(&o.quest_item),
            "giveItem" if o.found_in_raid == Some(true) && !all(&o.items).iter().any(|id| looked.contains(id)) => all(&o.items),
            _ => vec![],
        };
        let blank = points.is_empty();
        let mut hints: Vec<Place> = if blank { self.known(&o.id).into_iter().collect() } else { vec![] };
        if blank && hints.is_empty() {
            hints = if o.kind == "extract" { self.exits(o) } else { o.target_names.as_ref().map(|names| self.foes(names, &o.maps)).unwrap_or_default() };
        }
        // Czego szukać: luzem, w skrzynkach, a gdy tam tego nie ma, to przy bossach.
        let (loose, boxes) = if blank { (self.loose_on(&sought), self.boxes.best(&sought)) } else { Default::default() };
        let mut carried: Vec<String> = Vec::new();
        if blank && hints.is_empty() && loose.is_empty() && boxes.is_empty() {
            let mobs: HashSet<&String> = sought.iter().filter_map(|id| self.carried.get(id)).flatten().copied().collect();
            carried = mobs.into_iter().cloned().collect();
        }
        let many = carried.len() > 6;
        if !many && !carried.is_empty() {
            hints = self.foes(&carried, &o.maps);
        }
        let count = o.count.unwrap_or(0.);
        let mut need: Vec<Need> = o.required_keys.iter().filter_map(|ids| shelf.any(ids.iter().map(String::as_str), 1.)).collect();
        need.extend(shelf.any(own, count));
        Goal {
            id: o.id.clone(),
            kind: o.kind.clone(),
            text: self.raw.tasks_en.say(&o.description),
            optional: o.optional,
            count: if count > 1. { count as u32 } else { 0 },
            maps: o.maps.iter().flatten().filter_map(|id| self.map_no(id)).collect(),
            loose,
            boxes,
            carried: many,
            points,
            hints,
            need,
            find: shelf.any(sought, count),
            give: shelf.any(if o.kind == "giveItem" { all(&o.items) } else { vec![] }, count),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Boxes;

    #[test]
    fn containers_come_from_the_wiki_table() {
        let boxes = Boxes::read();
        let names = |ids: &[&str]| boxes.best(ids).join(", ");
        assert_eq!(names(&["573477e124597737dd42e191"]), "pc-block"); // procesor
        assert_eq!(names(&["590c621186f774138d11ea29"]), "pc-block, safe"); // pendrive
        assert_eq!(names(&["57347cd0245977445a2d6ff1"]), "toolbox, technical-supply-crate"); // wtyczka
        assert_eq!(names(&["nie ma takiej rzeczy"]), "");
    }
}
