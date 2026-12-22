// Składa zdarzenia z logów i zrzutów ekranu w jeden stan: rajd, pozycja, questy, cel. Tu też leżą Twoje zapisane zmiany.
use crate::{app::sight::quest_name, data::{pack::{At, Goal, Group, Pack, Quest, Side}, tarkovtracker::{Account, Links}}, game::{files::{Event, Folders, Found, Ms, Shot, What, now}, quest_list::Scan}, map::geo::in_zone, prices::rules::{Access, Goods}};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use std::{array::from_fn, collections::{BTreeMap, BTreeSet, HashMap, HashSet}, fs, path::PathBuf, sync::Arc};

const LONGEST_RAID: Ms = 60 * 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    #[serde(rename = "regular")]
    Regular,
    #[serde(rename = "pve")]
    Pve,
    #[serde(rename = "pvp-season")]
    Season,
}

impl Mode {
    pub fn from_log(raw: &str) -> Mode {
        let raw = raw.trim().to_lowercase();
        if raw == "pve" {
            Mode::Pve
        } else if raw.contains("season") {
            Mode::Season
        } else {
            Mode::Regular
        }
    }
    /// Nazwa w adresach tarkov.dev.
    pub fn slug(self) -> &'static str {
        match self {
            Mode::Regular => "regular",
            Mode::Pve => "pve",
            Mode::Season => "pvp-season",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Regular => "PvP",
            Mode::Pve => "PvE",
            Mode::Season => "seasonal PvP",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Active,
    Done,
    Failed,
    #[default]
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Tracker,
    Log,
    User,
    /// Wniosek z tego, że masz quest, który tego wymaga.
    Guess,
    Zone,
}

/// Starsza wersja zapisywała czas z ułamkiem.
pub fn whole<'de, D: Deserializer<'de>>(d: D) -> Result<Ms, D::Error> {
    f64::deserialize(d).map(|n| n as Ms)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub status: Status,
    #[serde(deserialize_with = "whole")]
    pub at: Ms,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tick {
    pub done: bool,
    #[serde(deserialize_with = "whole")]
    pub at: Ms,
    pub by: By,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub quests: BTreeMap<String, Entry>,
    pub goals: BTreeMap<String, Tick>,
    /// Poziom gracza i lojalność handlarzy, odczytane z ekranu gry albo ustawione ręcznie. Puste, gdy jeszcze ich nie znamy.
    pub level: Option<u8>,
    pub level_at: Ms,
    pub traders: [Option<u8>; 9],
    /// Kiedy ostatnio poznaliśmy lojalność.
    pub traders_at: Ms,
    /// Centrum wywiadowcze na trzecim poziomie.
    pub intel: bool,
    pub profile: Option<Profile>,
}

/// Profil gracza z tarkov.dev.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// „Usec” albo „Bear”.
    pub side: String,
    /// Doświadczenie. Z niego wynika poziom.
    pub xp: u32,
    /// Kiedy zapisało go tarkov.dev.
    pub at: Ms,
}

/// Czytanie profilu z tarkov.dev.
#[derive(Clone, Default)]
pub struct Reading {
    no: u32,
    pub busy: bool,
    /// Profil otwiera się w przeglądarce, więc czekamy na nowszy.
    pub opened: bool,
    pub problem: Option<String>,
}

/// Miejsce, do którego prowadzi aplikacja.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub x: f32,
    #[serde(default)]
    pub y: Option<f32>,
    pub z: f32,
    pub map_id: String,
    pub label: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub quest_id: Option<String>,
    #[serde(default)]
    pub goal_id: Option<String>,
}
impl Target {
    pub fn at(&self) -> At {
        At { x: self.x, y: self.y, z: self.z }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Warstwy włączone albo wyłączone inaczej niż na początku.
    pub layers: BTreeMap<String, bool>,
    /// Skrzynki potrzebne do questów, których mimo to nie chcesz widzieć.
    pub unwanted: BTreeSet<String>,
    pub satellite: bool,
    pub folders: Folders,
    /// Numer gracza, którego profil czytamy z tarkov.dev.
    pub player: Option<u64>,
    pub panel_hidden: bool,
    /// Położenie i rozmiar okna: x, y, szerokość, wysokość. To samo dla minimapy, ale w pikselach ekranu.
    pub window: Option<[f32; 4]>,
    pub maximized: bool,
    pub minimap: Option<[f32; 4]>,
    /// Przybliżenie minimapy w pikselach na metr.
    pub minimap_zoom: Option<f32>,
    /// Ekran pierwszego uruchomienia już był.
    pub set_up: bool,
    /// Numer zakładki w panelu.
    pub tab: u8,
    /// Rozwinięte grupy warstw. Puste pole znaczy, że nic tu jeszcze nie zmieniałeś.
    pub open_groups: Option<Vec<Group>>,
    /// Wyłączone ceny w grze: wszystkie albo tylko te przy rzeczach leżących na ziemi.
    pub prices_off: bool,
    pub ground_off: bool,
}

/// Wszystko, co zapisuje się na dysku poza kontem TarkovTrackera.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub modes: BTreeMap<Mode, Progress>,
    pub target: Option<Target>,
}

/// Plik JSON, zapisywany zawsze w całości.
pub struct JsonFile<T> {
    path: PathBuf,
    pub data: T,
    dirty: bool,
}

impl<T: Default + Serialize + DeserializeOwned> JsonFile<T> {
    pub fn load(path: PathBuf) -> Self {
        let data = match fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text).inspect_err(|_| {
                // Uszkodzonego pliku nie nadpisujemy: odkładamy go na bok i zaczynamy od nowa.
                let _ = fs::rename(&path, path.with_extension(format!("damaged-{}.json", now())));
            }).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Zaczęcie od zera nadpisałoby postępy, które tam są.
            Err(e) => panic!("{} can't be read: {e}", path.display()),
        };
        JsonFile { path, data: data.unwrap_or_default(), dirty: false }
    }
    pub fn touch(&mut self) -> &mut T {
        self.dirty = true;
        &mut self.data
    }
    /// Zapisuje, jeśli coś się zmieniło. Przy błędzie spróbuje znowu za chwilę.
    pub fn flush(&mut self) {
        if self.dirty {
            let tmp = self.path.with_extension("tmp");
            let write = || {
                fs::create_dir_all(self.path.parent().unwrap())?;
                fs::write(&tmp, serde_json::to_vec_pretty(&self.data)?)?;
                fs::rename(&tmp, &self.path)
            };
            self.dirty = write().is_err();
        }
    }
}

// --- questy ---

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuestState {
    pub status: Status,
    pub at: Ms,
    pub by: By,
}
/// Stan każdego questa z paczki, w tej samej kolejności.
pub type Quests = Vec<Option<QuestState>>;
type Entries = BTreeMap<String, Entry>;

/// Stan questów z trzech źródeł: logi gry, Twoje zmiany i TarkovTracker (gdy go połączysz).
/// - Nowsza zmiana wygrywa, obojętnie skąd pochodzi.
/// - Czas 0 z TarkovTrackera znaczy „tylko dostępny”. To nie jest Twój quest, dopóki go nie przyjmiesz.
/// - Gra nie zapisuje w logach każdego questa. Skoro masz albo skończyłeś quest B, to wymagany przed nim A jest ukończony.
pub fn resolve<'a>(pack: &Pack, remote: impl Iterator<Item = (&'a String, Entry)>, log: &Entries, manual: &Entries) -> Quests {
    let mut out: Quests = vec![None; pack.quests.len()];
    let sources = remote.filter(|(_, e)| e.at != 0).map(|(id, e)| (id, e, By::Tracker))
        .chain(log.iter().map(|(id, e)| (id, *e, By::Log)))
        .chain(manual.iter().map(|(id, e)| (id, *e, By::User)));
    for (id, Entry { status, at }, by) in sources {
        if let Some(i) = pack.quest_no(id) && out[i].is_none_or(|old| at >= old.at) {
            out[i] = Some(QuestState { status, at, by });
        }
    }
    let mut known: Vec<(Ms, usize)> = out.iter().enumerate().filter_map(|(i, s)| s.filter(|s| matches!(s.status, Status::Active | Status::Done)).map(|s| (s.at, i))).collect();
    known.sort();
    while !known.is_empty() {
        for (at, i) in std::mem::take(&mut known) {
            for need in pack.quests[i].needs.iter().filter(|n| n.status == ["complete"]) {
                let Some(before) = pack.quest_no(&need.id) else { continue };
                // Twój nowszy wpis jest ważniejszy niż wniosek.
                if out[before].is_some_and(|s| s.status != Status::Active || (s.by == By::User && s.at >= at)) {
                    continue;
                }
                out[before] = Some(QuestState { status: Status::Done, at, by: By::Guess });
                known.push((at, before));
            }
        }
    }
    out
}

/// Questy, które mogły się odblokować po tym, co już zrobione, od najświeższych. To podpowiedź, nie pewność.
/// Gdy znamy poziom i frakcję gracza, odpadają te, których i tak nie dostanie.
pub fn next_quests(pack: &Pack, state: &Quests, level: Option<u8>, side: Option<&str>) -> Vec<usize> {
    let mut out: Vec<(Ms, usize)> = Vec::new();
    let open = |q: &Quest| !q.needs.is_empty() && level.is_none_or(|l| l >= q.level) && !q.is_foreign(side);
    'quests: for (i, q) in pack.quests.iter().enumerate().filter(|(i, q)| state[*i].is_none() && open(q)) {
        let mut since = 0;
        for need in &q.needs {
            let Some(have) = pack.quest_no(&need.id).and_then(|n| state[n]) else { continue 'quests };
            let met = need.status.iter().any(|s| match s.as_str() {
                "complete" => have.status == Status::Done,
                "active" => matches!(have.status, Status::Active | Status::Done),
                "failed" => have.status == Status::Failed,
                _ => false,
            });
            if !met {
                continue 'quests;
            }
            since = since.max(have.at);
        }
        out.push((since, i));
    }
    out.sort_by_key(|(since, _)| std::cmp::Reverse(*since));
    out.into_iter().map(|(_, i)| i).collect()
}

// --- rajd ---

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Menu,
    Loading,
    Raid,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Raid {
    pub phase: Phase,
    pub map: Option<String>,
    /// Pmc albo Scav. Puste, gdy gra tego nie zapisała.
    pub side: Option<Side>,
    pub online: bool,
    pub started: Option<Ms>,
}

#[derive(Clone)]
struct PastRaid {
    map: Option<String>,
    from: Ms,
    to: Option<Ms>,
    online: bool,
    side: Option<Side>,
    mode: Mode,
}

/// Gdzie stoisz: z ostatniego zrzutu ekranu.
#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub shot: Shot,
    pub map: Option<String>,
}

pub struct Core {
    pub saved: JsonFile<Saved>,
    pub links: JsonFile<Links>,
    pub account: Account,
    pub scan: Option<Scan>,
    pub pack: Option<Arc<Pack>>,
    pub data_error: Option<String>,
    pub goods: Option<Arc<Goods>>,
    pub goods_error: Option<String>,
    /// Windows nie ma czym czytać tekstu z ekranu.
    pub no_reader: bool,
    /// Numery przedmiotów, których cenę ostatnio było widać w grze, od najnowszego.
    pub recent: Vec<String>,
    pub found: Found,
    pub shots_found: bool,
    pub mode: Mode,
    /// Historia wczytana, dalej tylko nowe zdarzenia.
    pub live: bool,
    log: HashMap<Mode, Entries>,
    /// Kiedy gra ostatnio pobierała towar każdego handlarza.
    opened: HashMap<Mode, [Ms; 9]>,
    raid: Raid,
    raids: Vec<PastRaid>,
    position: Option<Position>,
    /// Numer Twojego PMC w tej sesji. Inny numer w rajdzie to Scav.
    pmc: Option<String>,
    /// Numer konta z logów gry. Taki sam jest w linku do profilu na tarkov.dev.
    own: Option<u64>,
    reading: Reading,
}

/// To, co widzi okno.
#[derive(Clone, Default)]
pub struct View {
    pub pack: Option<Arc<Pack>>,
    pub data_error: Option<String>,
    pub goods: Option<Arc<Goods>>,
    pub goods_error: Option<String>,
    pub no_reader: bool,
    pub access: Access,
    pub traders_known: bool,
    pub recent: Vec<String>,
    pub live: bool,
    pub mode: Mode,
    pub own: Option<u64>,
    pub profile: Option<Profile>,
    pub profile_level: Option<u8>,
    pub reading: Reading,
    pub raid: Raid,
    pub position: Option<Position>,
    pub quests: Quests,
    pub done: HashSet<String>,
    /// Cele, które zaliczył zrzut ekranu z ich miejsca.
    pub seen: HashSet<String>,
    pub next: Vec<usize>,
    pub target: Option<Target>,
    pub scan: Option<Scan>,
    pub account: crate::data::tarkovtracker::View,
    pub settings: Settings,
    pub found: Found,
    pub shots_found: bool,
}

impl Core {
    pub fn new(dir: PathBuf) -> Core {
        let saved = JsonFile::load(dir.join("stan.json"));
        let links = JsonFile::load(dir.join("tarkovtracker.json"));
        Core {
            saved, links, account: Account::default(), scan: None, pack: None, data_error: None, goods: None, goods_error: None, no_reader: false, recent: vec![], found: Found::default(), shots_found: false,
            mode: Mode::Regular, live: false, log: HashMap::new(), opened: HashMap::new(), raid: Raid::default(), raids: vec![], position: None, pmc: None, own: None, reading: Reading::default(),
        }
    }

    pub fn flush(&mut self) {
        self.saved.flush();
        self.links.flush();
    }

    /// Zapomina to, co wiedziała z logów i zrzutów, bo zaraz przeczyta je od nowa z innego folderu.
    pub fn forget(&mut self) {
        self.log.clear();
        self.opened.clear();
        self.raids.clear();
        (self.raid, self.position, self.pmc, self.own, self.mode, self.live) = (Raid::default(), None, None, None, Mode::Regular, false);
    }

    fn map_by(&self, is: impl Fn(&crate::data::pack::Map) -> bool) -> Option<String> {
        Some(self.pack.as_ref()?.maps.iter().find(|m| is(m))?.id.clone())
    }

    pub fn on_log(&mut self, events: Vec<Event>) {
        for Event { at, what } in events {
            match what {
                What::Session => {
                    self.end_raid(at);
                    self.pmc = None;
                }
                What::Mode(mode) => self.mode = mode,
                What::Profile(id, account) => {
                    self.own = account.or(self.own);
                    // Pierwszy profil w sesji to PMC. Ponowne wczytanie profilu po starcie rajdu oznacza powrót do menu.
                    self.pmc.get_or_insert(id);
                    if self.raid.phase == Phase::Raid {
                        self.end_raid(at);
                    }
                }
                What::Scene(scene) => {
                    let Some(map) = self.map_by(|m| m.scene.as_ref().is_some_and(|s| s.eq_ignore_ascii_case(&scene))) else { continue };
                    self.end_raid(at);
                    self.raid = Raid { phase: Phase::Loading, map: Some(map), ..Default::default() };
                    self.position = None;
                }
                What::Server { location, profile } => {
                    if let Some(map) = self.map_by(|m| m.name_id.as_ref().is_some_and(|n| n.eq_ignore_ascii_case(&location))) {
                        self.raid.map = Some(map);
                    }
                    self.raid.online = true;
                    self.raid.side = self.pmc.as_ref().filter(|_| !profile.is_empty()).map(|pmc| if *pmc == profile { Side::Pmc } else { Side::Scav });
                }
                What::Trader(t) => self.opened.entry(self.mode).or_default()[t as usize] = at,
                What::Started => {
                    if self.raid.phase == Phase::Loading {
                        self.raid.phase = Phase::Raid;
                        self.raid.started = Some(at);
                        self.raids.push(PastRaid { map: self.raid.map.clone(), from: at, to: None, online: self.raid.online, side: self.raid.side, mode: self.mode });
                    }
                }
                // W menu i przy wczytywaniu nic nie znaczy.
                What::Left if self.raid.phase != Phase::Raid => {}
                What::Left | What::Over | What::Cancelled => self.end_raid(at),
                What::Quest(id, status) => {
                    let log = self.log.entry(self.mode).or_default();
                    if log.get(&id).is_none_or(|old| at >= old.at) {
                        log.insert(id.clone(), Entry { status, at });
                    }
                    if status != Status::Active {
                        self.drop_target(|t| t.quest_id.as_ref() == Some(&id));
                    }
                }
            }
        }
    }

    fn end_raid(&mut self, at: Ms) {
        if self.raid.phase == Phase::Raid && let Some(last) = self.raids.last_mut() {
            last.to.get_or_insert(at);
        }
        self.raid.phase = Phase::Menu;
        self.raid.started = None;
    }

    fn raid_at(&self, at: Ms) -> Option<usize> {
        self.raids.iter().rposition(|r| r.from - 5000 <= at && at <= r.to.unwrap_or(r.from + LONGEST_RAID) + 5000)
    }

    pub fn on_shot(&mut self, shot: Shot) {
        let raid = self.raid_at(shot.at).map(|i| self.raids[i].clone());
        let map = raid.as_ref().map_or(&self.raid.map, |r| &r.map).clone();
        self.position = Some(Position { shot, map });
        if let Some(raid) = raid {
            self.check_visits(&[(shot, raid)]);
        }
    }

    /// Stare zrzuty: pozycja tylko z ostatniego rajdu, a odwiedzone miejsca questów ze wszystkich.
    pub fn on_old_shots(&mut self, shots: Vec<Shot>) {
        let mut taken = Vec::new();
        for shot in shots {
            let Some(i) = self.raid_at(shot.at) else { continue };
            if i + 1 == self.raids.len() {
                self.position = Some(Position { shot, map: self.raids[i].map.clone() });
            }
            taken.push((shot, self.raids[i].clone()));
        }
        self.check_visits(&taken);
    }

    /// Cel „dotrzyj do miejsca” zalicza samo wejście w strefę, więc zrzut zrobiony w środku wystarcza za dowód.
    fn check_visits(&mut self, shots: &[(Shot, PastRaid)]) {
        let Some(pack) = self.pack.clone() else { return };
        let (state, mode) = (self.quests(), self.mode);
        for (shot, raid) in shots.iter().filter(|(_, r)| r.online && r.side != Some(Side::Scav) && r.mode == mode) {
            let Some(map) = raid.map.as_ref().and_then(|id| pack.map(id)) else { continue };
            for (quest, _) in pack.quests.iter().zip(&state).filter(|(_, s)| s.is_some_and(|s| s.status == Status::Active && s.at <= shot.at)) {
                for goal in quest.goals.iter().filter(|g| g.kind == "visit") {
                    let known = self.saved.data.modes.get(&mode).is_some_and(|p| p.goals.contains_key(&goal.id));
                    if !known && goal.points.iter().any(|p| p.map as usize == map && in_zone(&p.zone, shot.pos)) {
                        self.progress().goals.insert(goal.id.clone(), Tick { done: true, at: shot.at, by: By::Zone });
                        self.drop_target(|t| t.goal_id.as_ref() == Some(&goal.id));
                    }
                }
            }
        }
    }

    /// Twoje postępy w tym trybie gry, do zmiany.
    pub fn progress(&mut self) -> &mut Progress {
        self.saved.touch().modes.entry(self.mode).or_default()
    }

    pub fn quests(&self) -> Quests {
        let Some(pack) = &self.pack else { return vec![] };
        let none = Entries::new();
        let manual = self.saved.data.modes.get(&self.mode).map_or(&none, |p| &p.quests);
        let remote = self.links.data.get(&self.mode).into_iter().flat_map(|l| l.entries());
        resolve(pack, remote, self.log.get(&self.mode).unwrap_or(&none), manual)
    }

    pub fn set_quest(&mut self, id: &str, status: Status) {
        self.progress().quests.insert(id.into(), Entry { status, at: now() });
        if status != Status::Active {
            self.drop_target(|t| t.quest_id.as_deref() == Some(id));
        }
    }

    pub fn set_goal(&mut self, id: &str, done: bool) {
        self.progress().goals.insert(id.into(), Tick { done, at: now(), by: By::User });
        if done {
            self.drop_target(|t| t.goal_id.as_deref() == Some(id));
        }
    }

    // --- ceny ---

    /// Ceny z tego trybu gry, w którym teraz grasz.
    pub fn goods(&self) -> Option<Arc<Goods>> {
        self.goods.clone().filter(|g| g.mode == self.mode)
    }
    /// Poziom z ekranu gry albo z profilu na tarkov.dev, zależnie od tego, co nowsze. Na końcu ten z TarkovTrackera.
    fn level(&self) -> Option<u8> {
        let known = self.saved.data.modes.get(&self.mode);
        let seen = known.and_then(|k| Some((k.level_at, k.level?)));
        let profile = self.profile().and_then(|p| Some((p.at, self.pack.as_ref()?.level(p.xp)?)));
        seen.max(profile).map(|(_, level)| level).or_else(|| self.links.data.get(&self.mode)?.level)
    }
    /// Co masz odblokowane. Gdy czegoś nie wiemy, przyjmujemy to, co ma nowy gracz.
    pub fn access(&self) -> Access {
        let (none, start) = (Progress::default(), Access::default());
        let known = self.saved.data.modes.get(&self.mode).unwrap_or(&none);
        let opened = self.opened.get(&self.mode).copied().unwrap_or_default();
        Access {
            level: self.level().unwrap_or(start.level),
            traders: from_fn(|t| match known.traders[t] {
                Some(0) if opened[t] > known.traders_at => 1,
                Some(level) => level,
                None => start.traders[t].max((opened[t] > 0) as u8),
            }),
            intel: known.intel,
        }
    }
    /// Czy lojalność pochodzi z gry albo od Ciebie, a nie z domysłu.
    pub fn traders_known(&self) -> bool {
        self.saved.data.modes.get(&self.mode).is_some_and(|p| p.traders_at > 0)
    }
    /// Lojalność i poziom odczytane z ekranu handlarzy.
    pub fn on_traders(&mut self, traders: [u8; 9], level: Option<u8>) {
        let known = self.progress();
        (known.traders, known.traders_at) = (traders.map(Some), now());
        if let Some(level) = level {
            self.set_level(level);
        }
    }
    pub fn set_level(&mut self, level: u8) {
        let known = self.progress();
        (known.level, known.level_at) = (Some(level), now());
    }
    pub fn set_loyalty(&mut self, trader: usize, level: u8) {
        // Pozostali zostają tacy, jakich właśnie widać w panelu.
        let mut traders = self.access().traders;
        traders[trader] = level;
        self.on_traders(traders, None);
    }

    // --- profil z tarkov.dev ---

    fn profile(&self) -> Option<&Profile> {
        self.saved.data.modes.get(&self.mode)?.profile.as_ref()
    }
    /// Frakcja gracza, jeśli ją znamy.
    pub fn side(&self) -> Option<&str> {
        Some(&self.profile()?.side)
    }

    /// Zaczyna czytać profil. Oddaje numer tego czytania i tryb gry, z którego ma być profil.
    pub fn start_reading(&mut self, opened: bool) -> (u32, Mode) {
        self.reading = Reading { no: self.reading.no + 1, busy: true, opened, problem: None };
        (self.reading.no, self.mode)
    }
    pub fn stop_reading(&mut self, no: u32) {
        if self.reading.no == no {
            (self.reading.busy, self.reading.opened) = (false, false);
        }
    }
    /// Wynik czytania. Oddaje true, gdy przyszło coś nowego albo zaczęło się już następne czytanie.
    pub fn on_profile(&mut self, no: u32, mode: Mode, player: u64, got: Result<Option<Profile>, String>) -> bool {
        if self.reading.no != no {
            return true;
        }
        self.reading.problem = got.as_ref().err().cloned();
        let Ok(profile) = got else { return false };
        if self.saved.data.settings.player != Some(player) {
            self.disconnect_player();
            self.saved.touch().settings.player = Some(player);
        }
        let old = self.saved.data.modes.get(&mode).and_then(|p| p.profile.as_ref()).map_or(0, |p| p.at);
        let Some(profile) = profile.filter(|p| p.at > old) else { return false };
        self.saved.touch().modes.entry(mode).or_default().profile = Some(profile);
        self.stop_reading(no);
        true
    }
    pub fn disconnect_player(&mut self) {
        let saved = self.saved.touch();
        saved.settings.player = None;
        saved.modes.values_mut().for_each(|p| p.profile = None);
    }

    /// Quest, do którego ta rzecz jest Ci jeszcze potrzebna.
    pub fn quest_for(&self, item: &str) -> Option<String> {
        let pack = self.pack.as_ref()?;
        let item = pack.items.iter().position(|i| i.id == item)? as u16;
        let goals = self.saved.data.modes.get(&self.mode).map(|p| &p.goals);
        let left = |g: &&Goal| !goals.and_then(|all| all.get(&g.id)).is_some_and(|g| g.done);
        let asks = |g: &Goal| g.need.iter().chain(&g.find).chain(&g.give).any(|n| n.any.contains(&item));
        let active = pack.quests.iter().zip(self.quests()).filter(|(_, s)| s.is_some_and(|s| s.status == Status::Active));
        active.map(|(q, _)| q).find(|q| q.goals.iter().filter(left).any(asks)).map(quest_name)
    }
    /// Zapamiętuje przedmiot, którego cena właśnie pokazała się w grze.
    pub fn on_item(&mut self, id: &str) {
        self.recent.retain(|r| r != id);
        self.recent.insert(0, id.into());
        self.recent.truncate(6);
    }

    pub fn set_target(&mut self, target: Option<Target>) {
        self.saved.touch().target = target;
    }

    fn drop_target(&mut self, is: impl Fn(&Target) -> bool) {
        if self.saved.data.target.as_ref().is_some_and(is) {
            self.set_target(None);
        }
    }

    /// Prowadzenie do questa, którego już nie masz, albo do zrobionego celu nie ma sensu.
    pub fn tidy_target(&mut self) {
        let Some((pack, target)) = self.pack.clone().zip(self.saved.data.target.clone()) else { return };
        let state = self.quests();
        let active = target.quest_id.is_none_or(|id| pack.quest_no(&id).and_then(|i| state[i]).is_some_and(|s| s.status == Status::Active));
        let done = target.goal_id.is_some_and(|id| self.saved.data.modes.get(&self.mode).and_then(|p| p.goals.get(&id)).is_some_and(|g| g.done));
        if !active || done {
            self.set_target(None);
        }
    }

    /// Rajd nie trwa dłużej niż godzinę. Gdy gra padła, w logu nie ma jego końca.
    fn raid_now(&self) -> Raid {
        let phase = if self.raid.started.is_some_and(|t| now() - t > LONGEST_RAID) { Phase::Menu } else { self.raid.phase };
        Raid { phase, ..self.raid.clone() }
    }
    /// Czy możesz być teraz w rajdzie. Bez logów gry nie da się tego wykluczyć.
    pub fn maybe_raid(&self) -> bool {
        self.found.logs.is_none() || self.raid_now().phase == Phase::Raid
    }

    pub fn view(&self) -> View {
        let quests = self.quests();
        let goals = || self.saved.data.modes.get(&self.mode).into_iter().flat_map(|p| &p.goals).filter(|(_, g)| g.done);
        View {
            next: self.pack.as_ref().map(|p| next_quests(p, &quests, self.level(), self.side())).unwrap_or_default(),
            account: self.account_view(&quests),
            pack: self.pack.clone(),
            data_error: self.data_error.clone(),
            goods: self.goods(),
            goods_error: self.goods_error.clone(),
            no_reader: self.no_reader,
            access: self.access(),
            traders_known: self.traders_known(),
            recent: self.recent.clone(),
            live: self.live,
            mode: self.mode,
            own: self.own,
            profile: self.profile().cloned(),
            profile_level: self.profile().and_then(|p| self.pack.as_ref()?.level(p.xp)),
            reading: self.reading.clone(),
            raid: self.raid_now(),
            position: self.position.clone(),
            quests,
            done: goals().map(|(id, _)| id.clone()).collect(),
            seen: goals().filter(|(_, g)| g.by == By::Zone).map(|(id, _)| id.clone()).collect(),
            target: self.saved.data.target.clone(),
            scan: self.scan.clone(),
            settings: self.saved.data.settings.clone(),
            found: self.found.clone(),
            shots_found: self.shots_found,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::data::pack::{Goal, Map, Place, Quest, QuestNeed, Zone};

    pub fn quest(id: &str, needs: &[(&str, &str)], goals: Vec<Goal>) -> Quest {
        let needs = needs.iter().map(|(id, s)| QuestNeed { id: id.to_string(), status: vec![s.to_string()] }).collect();
        Quest { id: id.into(), name: id.into(), trader: String::new(), faction: None, level: 0, needs, wiki: None, goals }
    }
    pub fn goal(id: &str, kind: &str, map: Option<u8>) -> Goal {
        let zone = Zone { shape: vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]], top: Some(2.), bottom: Some(0.) };
        let points = map.map(|map| Place { map, at: At { x: 5., y: Some(0.), z: 5. }, zone, who: None, near: false }).into_iter().collect();
        Goal { id: id.into(), kind: kind.into(), text: id.into(), optional: false, count: 0, maps: vec![], points, hints: vec![], need: vec![], find: None, give: None, loose: vec![], boxes: vec![], carried: false }
    }
    pub fn pack(quests: Vec<Quest>) -> Pack {
        let map = |id: &str, name_id: &str| Map { id: id.into(), slug: id.into(), name_id: Some(name_id.into()), scene: Some(format!("maps/{id}_preset.bundle")), chart: None, name: id.into(), exits: vec![], marks: vec![] };
        let mut pack = Pack::default();
        pack.maps = vec![map("customs", "bigmap"), map("woods", "Woods")];
        pack.quests = quests;
        pack.index()
    }
    fn chain() -> Pack {
        pack(vec![
            quest("a", &[], vec![]), quest("b", &[("a", "complete")], vec![]), quest("c", &[("b", "complete")], vec![]),
            quest("gdy-aktywny", &[("b", "active")], vec![]), quest("gdy-nieudany", &[("a", "failed")], vec![]),
        ])
    }
    use Status::{Active, Done, Failed};
    fn entries(rows: &[(&str, Status, Ms)]) -> Entries {
        rows.iter().map(|(id, status, at)| (id.to_string(), Entry { status: *status, at: *at })).collect()
    }
    fn state(pack: &Pack, log: &[(&str, Status, Ms)], manual: &[(&str, Status, Ms)]) -> Quests {
        resolve(pack, std::iter::empty(), &entries(log), &entries(manual))
    }
    fn status(pack: &Pack, state: &Quests, id: &str) -> Status {
        state[pack.quest_no(id).unwrap()].map_or(Status::None, |s| s.status)
    }

    #[test]
    fn wymagane_przed_questem_sa_ukonczone() {
        let p = chain();
        let s = state(&p, &[("c", Active, 10)], &[]);
        assert_eq!(["a", "b", "c", "gdy-aktywny"].map(|id| status(&p, &s, id)), [Done, Done, Active, Status::None]);
        // Gra zapisała tylko przyjęcie „a”, a potem od razu „b”.
        let s = state(&p, &[("a", Active, 5), ("b", Active, 10)], &[]);
        assert_eq!(["a", "b"].map(|id| status(&p, &s, id)), [Done, Active]);
    }

    #[test]
    fn nowszy_wpis_wygrywa() {
        let p = chain();
        for (log, manual, want) in [(("b", Active, 10), ("a", Active, 20), Active), (("b", Active, 10), ("a", Active, 5), Done), (("a", Done, 30), ("a", Active, 20), Done)] {
            assert_eq!(status(&p, &state(&p, &[log], &[manual]), "a"), want);
        }
    }

    #[test]
    fn podpowiedzi_od_ostatnio_odblokowanych() {
        let p = chain();
        let next = |rows: &[(&str, Status, Ms)]| next_quests(&p, &state(&p, rows, &[]), None, None).into_iter().map(|i| p.quests[i].id.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(next(&[]), "", "quest bez wymagań nie jest podpowiedzią");
        assert_eq!(next(&[("a", Done, 1)]), "b");
        assert_eq!(next(&[("a", Done, 1), ("b", Done, 2)]), "c gdy-aktywny");
        assert_eq!(next(&[("a", Failed, 1)]), "gdy-nieudany");
        let two = pack(vec![quest("x", &[], vec![]), quest("y", &[], vec![]), quest("po-x", &[("x", "complete")], vec![]), quest("po-y", &[("y", "complete")], vec![])]);
        assert_eq!(next_quests(&two, &state(&two, &[("x", Done, 1), ("y", Done, 2)], &[]), None, None), [3, 2]);
    }

    pub fn core(pack: Pack) -> Core {
        let mut core = Core::new(std::env::temp_dir().join("tarkov-compass-nic-tu-nie-ma"));
        core.pack = Some(Arc::new(pack));
        core
    }
    fn scout() -> Core {
        core(pack(vec![quest("zwiad", &[], vec![goal("wejdz", "visit", Some(0)), goal("oddaj", "giveItem", Some(0))]), quest("inny", &[], vec![goal("wejdz-w-lesie", "visit", Some(1))])]))
    }
    fn ev(at: Ms, what: What) -> Event {
        Event { at, what }
    }
    const START: Ms = 1_000_000;
    fn menu(accepted: Option<Ms>) -> Vec<Event> {
        let mut out = vec![ev(0, What::Session), ev(1, What::Mode(Mode::Regular)), ev(2, What::Profile("pmc".into(), Some(7)))];
        out.extend(accepted.map(|at| ev(at, What::Quest("zwiad".into(), Active))));
        out
    }
    /// Zdarzenia rajdu: wczytanie mapy, serwer, start.
    fn raid(at: Ms, map: &str, location: &str, profile: Option<&str>) -> Vec<Event> {
        let mut out = vec![ev(at, What::Scene(format!("maps/{map}_preset.bundle")))];
        out.extend(profile.map(|p| ev(at + 1, What::Server { location: location.into(), profile: p.into() })));
        out.push(ev(at + 2, What::Started));
        out
    }
    fn shot(x: f32, at: Ms) -> Shot {
        Shot { pos: At { x, y: Some(1.5), z: 5. }, heading: 0., at }
    }
    fn done(core: &Core) -> Vec<String> {
        let mut ids: Vec<_> = core.view().done.into_iter().collect();
        ids.sort();
        ids
    }

    #[test]
    fn rajd_od_wczytania_mapy_do_menu() {
        let mut c = scout();
        let at = now();
        let customs = raid(at, "customs", "bigmap", Some("pmc"));
        c.on_log(menu(None));
        c.on_log(customs[..1].to_vec());
        assert_eq!((c.view().raid.phase, c.view().raid.map.as_deref()), (Phase::Loading, Some("customs")));
        c.on_log(customs[1..].to_vec());
        assert_eq!((c.view().raid.phase, c.view().raid.side, c.view().raid.online), (Phase::Raid, Some(Side::Pmc), true));
        c.on_log(vec![ev(at + 1000, What::Profile("pmc".into(), None))]);
        assert_eq!(c.view().raid.phase, Phase::Menu);
        c.on_log(raid(at + 2000, "woods", "Woods", Some("scav")));
        assert_eq!((c.view().raid.map.as_deref(), c.view().raid.side), (Some("woods"), Some(Side::Scav)));
    }

    #[test]
    fn rajd_treningowy_konczy_sie_bez_wiadomosci() {
        let mut c = scout();
        let at = now();
        let practice = raid(at, "customs", "", None);
        c.on_log(menu(None));
        c.on_log(vec![ev(at - 10, What::Left), practice[0].clone(), ev(at + 1, What::Left)]);
        assert_eq!(c.view().raid.phase, Phase::Loading);
        c.on_log(vec![practice[1].clone()]);
        assert_eq!((c.view().raid.phase, c.view().raid.online), (Phase::Raid, false));
        c.on_log(vec![ev(at + 5000, What::Left)]);
        assert_eq!((c.view().raid.phase, c.view().raid.started), (Phase::Menu, None));
    }

    fn target(goal: &str) -> Option<Target> {
        Some(Target { x: 5., y: None, z: 5., map_id: "customs".into(), label: "Zwiad".into(), kind: None, quest_id: Some("zwiad".into()), goal_id: Some(goal.into()) })
    }

    #[test]
    fn zrzut_w_strefie_zalicza_cel() {
        let mut c = scout();
        c.on_log(menu(Some(3)));
        c.on_log(raid(START, "customs", "bigmap", Some("pmc")));
        c.set_target(target("wejdz"));
        c.on_shot(shot(50., START + 100));
        assert!(done(&c).is_empty() && c.view().target.is_some());
        c.on_shot(shot(5., START + 200));
        assert_eq!(done(&c), ["wejdz"], "tylko „dotrzyj”, a nie „oddaj” ani cel z innej mapy");
        assert_eq!(c.view().target, None);
    }

    #[test]
    fn scav_trening_i_pozniejszy_quest_nie_zaliczaja() {
        for (name, accepted, profile) in [("Scav", Some(3), Some("scav")), ("trening", Some(3), None), ("przyjęty później", Some(START + 5000), Some("pmc")), ("nieprzyjęty", None, Some("pmc"))] {
            let mut c = scout();
            c.on_log(menu(accepted));
            c.on_log(raid(START, "customs", "bigmap", profile));
            c.on_shot(shot(5., START + 100));
            assert!(done(&c).is_empty(), "{name}");
            assert_eq!(c.view().position.unwrap().map.as_deref(), Some("customs"), "pozycja i tak jest znana");
        }
    }

    #[test]
    fn stare_zrzuty_po_uruchomieniu() {
        let mut c = scout();
        let (first, second) = (START, START + 3 * 3_600_000);
        c.on_log(menu(Some(3)));
        c.on_log(raid(first, "customs", "bigmap", Some("pmc")));
        c.on_log(vec![ev(first + 60_000, What::Over)]);
        c.on_log(raid(second, "woods", "Woods", Some("pmc")));
        c.on_old_shots(vec![shot(5., first + 500), shot(77., first + 5_400_000), shot(99., second + 500)]);
        assert_eq!(done(&c), ["wejdz"]);
        let v = c.view();
        assert_eq!((v.position.as_ref().unwrap().shot.pos.x, v.position.unwrap().map.as_deref()), (99., Some("woods")));
    }

    #[test]
    fn ukonczony_quest_konczy_prowadzenie() {
        let mut c = scout();
        c.on_log(menu(Some(3)));
        c.set_target(target("oddaj"));
        c.on_log(vec![ev(10, What::Quest("inny".into(), Done))]);
        assert!(c.view().target.is_some());
        c.on_log(vec![ev(11, What::Quest("zwiad".into(), Done))]);
        assert_eq!(c.view().target, None);
    }

    #[test]
    fn tryby_maja_osobne_postepy() {
        let mut c = scout();
        c.on_log(menu(Some(3)));
        c.set_goal("oddaj", true);
        assert_eq!((c.view().quests[0].unwrap().status, done(&c).len()), (Active, 1));
        c.on_log(vec![ev(20, What::Mode(Mode::Pve))]);
        assert_eq!((c.view().quests[0], done(&c).len()), (None, 0));
    }

    #[test]
    fn stan_ze_starej_wersji_i_uszkodzony_plik() {
        let dir = std::env::temp_dir().join(format!("tarkov-compass-test-{}-stan", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let old = r#"{"settings":{"layers":{"lock":false}},"modes":{"regular":{"quests":{"q":{"status":"active","at":5}},"goals":{"g":{"done":true,"at":1766380000123.4567,"by":"zone"}}}},"target":{"x":1,"z":2,"y":null,"mapId":"m","label":"L","kind":null,"questId":"q","goalId":null}}"#;
        fs::write(dir.join("stan.json"), old).unwrap();
        let mut c = Core::new(dir.clone());
        let p = &c.saved.data.modes[&Mode::Regular];
        assert_eq!((p.quests["q"].status, p.goals["g"].at, c.saved.data.target.as_ref().unwrap().map_id.as_str(), c.saved.data.settings.layers["lock"]), (Active, 1_766_380_000_123, "m", false));
        c.set_quest("r", Done);
        c.flush();
        assert_eq!(Core::new(dir.clone()).saved.data.modes[&Mode::Regular].quests.len(), 2);
        fs::write(dir.join("stan.json"), "{\"settings\"").unwrap();
        assert!(Core::new(dir.clone()).saved.data.modes.is_empty());
        assert!(fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("stan.damaged-")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn poziom_i_lojalnosc_z_kilku_zrodel() {
        let mut c = core(pack(vec![]));
        assert_eq!((c.access().level, c.access().traders, c.traders_known()), (1, [0, 1, 1, 0, 0, 0, 1, 0, 0], false), "nowy gracz");
        c.on_log(vec![ev(1, What::Trader(3))]);
        assert_eq!(c.access().traders[3], 1, "gra pobierała towar Skiera");
        c.on_traders([2, 2, 1, 0, 0, 0, 1, 0, 0], Some(12));
        assert_eq!((c.access().level, c.access().traders, c.traders_known()), (12, [2, 2, 1, 0, 0, 0, 1, 0, 0], true), "ekran w grze jest ważniejszy niż stary log");
        c.on_log(vec![ev(now() + 1000, What::Trader(5))]);
        assert_eq!(c.access().traders[5], 1, "a nowy log odwołuje zamknięcie");
        c.set_loyalty(3, 2);
        assert_eq!((c.access().level, c.access().traders), (12, [2, 2, 1, 2, 0, 1, 1, 0, 0]), "ręczna zmiana nie rusza pozostałych");
        c.mode = Mode::Pve;
        assert_eq!(c.access().level, 1, "każdy tryb gry ma osobny poziom");
    }

    #[test]
    fn profil_z_tarkov_dev() {
        let after = |id: &str| quest(id, &[("a", "complete")], vec![]);
        let mut p = pack(vec![quest("a", &[], vec![]), Quest { level: 3, ..after("od-3-poziomu") }, Quest { faction: Some("BEAR".into()), ..after("dla-bear") }]);
        p.levels = vec![0, 1000, 3000, 7500];
        let mut c = core(p);
        let profile = |xp, at| Ok(Some(Profile { name: "Gracz".into(), side: "Usec".into(), xp, at }));
        c.set_quest("a", Done);
        assert_eq!((c.access().level, c.view().next.len()), (1, 2), "bez profilu niczego nie ukrywa");

        let (no, mode) = c.start_reading(false);
        assert!(c.on_profile(no, mode, 5, profile(2999, 1000)));
        assert_eq!((c.access().level, c.view().next.len(), c.view().reading.busy, c.saved.data.settings.player), (2, 0, false, Some(5)));
        c.on_traders([1; 9], Some(3));
        assert_eq!((c.access().level, c.view().next), (3, vec![1]), "poziom z ekranu gry jest nowszy");

        let (no, _) = c.start_reading(true);
        assert!(!c.on_profile(no, mode, 5, profile(2999, 1000)) && c.view().reading.busy, "w przeglądarce jeszcze się nie odświeżył");
        assert!(c.on_profile(no, mode, 5, profile(7500, now() + 1000)));
        assert_eq!((c.access().level, c.view().reading.busy), (4, false));

        let ((late, _), (no, _)) = (c.start_reading(false), c.start_reading(false));
        assert!(c.on_profile(late, mode, 6, profile(0, now() + 2000)), "spóźniona odpowiedź przepada");
        assert!(!c.on_profile(no, mode, 6, Err("no connection".into())));
        assert_eq!((c.access().level, c.saved.data.settings.player, c.view().reading.problem.is_some()), (4, Some(5), true));
        assert!(!c.on_profile(no, mode, 6, Ok(None)));
        assert_eq!((c.access().level, c.saved.data.settings.player, c.view().profile), (3, Some(6), None), "profil innego gracza zastępuje poprzedni");
    }

    #[test]
    fn rzecz_potrzebna_do_questa() {
        let mut find = goal("znajdz", "findItem", None);
        find.find = Some(crate::data::pack::Need { any: vec![0], count: 0 });
        let mut give = goal("oddaj", "giveItem", None);
        give.give = Some(crate::data::pack::Need { any: vec![0, 1], count: 0 });
        let mut p = pack(vec![quest("zbior", &[], vec![find, give]), quest("inny", &[], vec![])]);
        p.items = ["gazak", "sruba", "mleko"].map(|id| crate::data::pack::Item { id: id.into(), name: id.into(), size: [1, 1] }).into();
        let mut c = core(p);
        assert_eq!(c.quest_for("gazak"), None, "tego questa jeszcze nie masz");
        c.set_quest("zbior", Active);
        assert_eq!(["gazak", "sruba", "mleko", "nieznany"].map(|id| c.quest_for(id)), [Some("zbior".into()), Some("zbior".into()), None, None]);
        c.set_goal("znajdz", true);
        assert!(c.quest_for("gazak").is_some(), "trzeba ją jeszcze oddać");
        c.set_goal("oddaj", true);
        assert_eq!(c.quest_for("gazak"), None);
    }
}
