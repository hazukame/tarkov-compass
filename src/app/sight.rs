// Co widać w oknie: mapa, warstwy, questy, cele i ich opisy. Sama logika, bez rysowania.
use crate::{app::tracker::{Phase, Settings, Status, Target, View}, data::pack::{About, At, Chart, Goal, Group, Map, Need, Pack, Place, Quest, Side, Zone}, game::files::Ms, map::geo::{distance, floor_at, floor_level, in_zone, to_plan, turn_to}};
use std::{collections::{BTreeMap, HashMap, HashSet}, sync::Arc};

/// Po takim czasie pozycja jest stara i strzałka szarzeje.
pub const FRESH: Ms = 90_000;
/// Do tylu przedmiotów do wyboru pokazujemy z nazwy.
pub const FEW: usize = 4;
const ARRIVED: f32 = 8.;

/// Znacznik na mapie. Miejsce na planie i piętro są policzone raz, bo mapa rysuje go co klatkę.
#[derive(Clone, Debug)]
pub struct Spot {
    pub src: Src,
    pub u: f32,
    pub v: f32,
    pub floor: Option<i32>,
    /// Numer na liście `Scene::icons`.
    pub icon: Option<u16>,
    /// Numer questa z panelu.
    pub number: Option<u8>,
    pub label: Arc<str>,
    /// Czy mapa podpisuje go nazwą.
    pub signed: bool,
    pub side: Option<Side>,
}

/// Skąd jest znacznik: numery z paczki.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Src {
    Goal(usize, usize, Where),
    Exit(usize),
    Mark(usize),
}
/// Miejsce celu: znane, z podpowiedzi albo znacznik na mapie, luźny loot lub skrzynka, w której to bywa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Where {
    Point(usize),
    Hint(usize),
    Loose(usize),
    Box(usize),
}

#[derive(Default)]
pub struct Scene {
    pub points: Vec<Spot>,
    pub exits: Vec<Spot>,
    pub marks: Vec<Spot>,
    /// Od tego numeru w `marks` zaczyna się to, co może się przydać do Twoich questów.
    pub useful: usize,
    pub icons: Vec<Arc<str>>,
    pub names: bool,
}

/// Treść dymka przy znaczniku.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    pub title: String,
    pub lines: Vec<String>,
    pub need: Vec<Need>,
    pub find: Option<Need>,
    pub steps: Vec<String>,
    pub note: Vec<String>,
    /// Co może tu leżeć, gdy jest tego więcej.
    pub loot: Vec<u16>,
    pub floor: Option<String>,
}

#[derive(Default)]
pub struct Lists {
    pub here: Vec<usize>,
    /// Inne mapy: numer rysunku i questy.
    pub other: Vec<(u8, Vec<usize>)>,
    pub nowhere: Vec<usize>,
}

#[derive(Clone, Copy)]
pub struct Me {
    pub at: At,
    pub heading: f32,
    pub old: bool,
}

/// Co mówi pasek prowadzenia.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub big: String,
    pub small: String,
    /// O ile stopni się obrócić. Puste, gdy nie wiadomo albo już jesteś na miejscu.
    pub turn: Option<f32>,
    pub label: String,
    pub age: String,
    pub old: bool,
    pub here: bool,
    /// Cel do odhaczenia przyciskiem „Done”.
    pub done: Option<String>,
}

#[derive(Default)]
pub struct Sight {
    pub view: View,
    /// Mapa wybrana z listy. Bez wyboru widać mapę rajdu.
    pub picked: Option<String>,
    /// Piętro wybrane przyciskiem, -1 to poziom główny. Bez wyboru decyduje wysokość, na której stoisz.
    pub floor: Option<i32>,
    raid_layers: HashMap<&'static str, bool>,
    /// Warstwy skrzynek, w których bywa coś do Twoich questów. Włączają się same.
    wanted: HashSet<u8>,
    pub scene: Arc<Scene>,
    pub lists: Lists,
    /// Dokąd iść z celami Twoich questów na tej mapie.
    places: HashMap<(usize, usize), Vec<Where>>,
}

/// Co się zmieniło na tyle, że mapa powinna się przesunąć.
#[derive(Debug, Default, PartialEq)]
pub struct News {
    pub moved: bool,
    pub new_raid: bool,
}

const SINGLE: &[(&str, &str)] = &[
    ("stationarygun", "Stationary gun"), ("hazard_minefield", "Minefield"), ("hazard_sniper", "Border sniper"), ("hazard_hazard", "Dangerous place"),
    ("spawn_scav", "Scav spawn"), ("spawn_pmc", "PMC spawn"), ("spawn_sniper_scav", "Sniper Scav"),
];

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
pub fn quest_name(q: &Quest) -> String {
    q.faction.as_ref().map_or_else(|| q.name.clone(), |f| format!("{} ({f})", q.name))
}
fn goal_text(g: &Goal, text: &str) -> String {
    if g.count > 0 { format!("{text} ({})", g.count) } else { text.into() }
}
pub fn exit_layer(side: Side) -> &'static str {
    match side {
        Side::Pmc => "extract_pmc",
        Side::Scav => "extract_scav",
        Side::Shared => "extract_shared",
        Side::Transit => "extract_transit",
    }
}
/// Do porównywania i szukania: małe litery i cyfry.
pub fn plain(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn floor_name(chart: &Chart, floor: i32) -> &str {
    usize::try_from(floor).ok().and_then(|i| chart.floors.get(i)).map_or(chart.base_name.as_deref().unwrap_or("Ground Floor"), |f| &f.name)
}

impl Sight {
    /// Nowy stan z tła. Zwraca, co się zmieniło.
    pub fn take(&mut self, next: View) -> News {
        let prev = std::mem::replace(&mut self.view, next);
        let now = &self.view;
        let new_raid = now.raid.phase == Phase::Loading && (prev.raid.phase != Phase::Loading || prev.raid.map != now.raid.map);
        if new_raid {
            (self.picked, self.floor) = (None, None);
        }
        // Na czas rajdu Scavem mapa sama pokazuje jego wyjścia zamiast Twoich zapisanych.
        let side = |v: &View| v.raid.side.filter(|_| v.raid.phase != Phase::Menu);
        if side(now) != side(&prev) {
            let scav = [("extract_scav", true), ("extract_pmc", false), ("extract_transit", false)];
            self.raid_layers = if side(now) == Some(Side::Scav) { scav.into() } else { HashMap::new() };
        }
        let at = |v: &View| v.position.as_ref().map(|p| p.shot.at);
        let moved = now.position.is_some() && at(now) != at(&prev);
        self.arrange();
        News { moved, new_raid }
    }

    /// Układa listy i znaczniki od nowa. Potrzebne po każdej zmianie stanu, mapy albo piętra.
    pub fn arrange(&mut self) {
        if self.view.pack.is_none() {
            return;
        }
        let kinds = self.active().flat_map(|q| &self.pack().quests[q].goals).flat_map(|g| self.searched(g));
        self.wanted = kinds.filter_map(|kind| self.box_layer(kind)).collect();
        self.places = self.active().flat_map(|q| (0..self.pack().quests[q].goals.len()).map(move |g| (q, g))).map(|k| (k, self.find_places(k))).collect();
        self.lists = self.sort_quests();
        self.scene = Arc::new(self.build_scene());
    }

    // --- mapa, na którą patrzymy ---

    pub fn pack(&self) -> &Pack {
        self.view.pack.as_ref().expect("dane są już wczytane")
    }
    /// Numer mapy na liście.
    pub fn map_no(&self) -> usize {
        let pack = self.pack();
        let raid = || pack.map(self.view.raid.map.as_deref()?).filter(|i| pack.maps[*i].chart.is_some());
        self.picked.as_ref().and_then(|id| pack.map(id)).or_else(raid)
            .or_else(|| pack.maps.iter().position(|m| m.slug == "ground-zero")).or_else(|| pack.maps.iter().position(|m| m.chart.is_some())).unwrap_or(0)
    }
    pub fn map(&self) -> &Map {
        &self.pack().maps[self.map_no()]
    }
    pub fn chart_no(&self) -> u8 {
        self.map().chart.unwrap_or(0)
    }
    pub fn chart(&self) -> &Chart {
        &self.pack().charts[self.chart_no() as usize]
    }
    fn here(&self, map: usize) -> bool {
        self.pack().maps.get(map).is_some_and(|m| m.chart.is_some() && m.chart == self.map().chart)
    }
    pub fn id_here(&self, id: &str) -> bool {
        self.pack().map(id).is_some_and(|m| self.here(m))
    }
    pub fn me(&self) -> Option<Me> {
        let p = self.view.position.as_ref().filter(|p| p.map.as_ref().is_some_and(|m| self.id_here(m)))?;
        Some(Me { at: p.shot.pos, heading: p.shot.heading, old: crate::game::files::now() - p.shot.at > FRESH })
    }
    pub fn target(&self) -> Option<&Target> {
        self.view.target.as_ref().filter(|t| self.id_here(&t.map_id))
    }
    pub fn floor_now(&self) -> i32 {
        self.floor.unwrap_or_else(|| self.me().map_or(-1, |me| floor_at(self.chart(), me.at)))
    }
    /// Piętra od najwyższego: numer i nazwa.
    pub fn floors(&self) -> Vec<(i32, &str)> {
        let chart = self.chart();
        let mut all: Vec<i32> = (-1..chart.floors.len() as i32).collect();
        all.sort_by(|a, b| floor_level(chart, *b).total_cmp(&floor_level(chart, *a)));
        all.into_iter().map(|i| (i, floor_name(chart, i))).collect()
    }
    /// Mapy do wyboru, po jednej na rysunek.
    pub fn maps(&self) -> Vec<usize> {
        let pack = self.pack();
        let mut all: Vec<usize> = (0..pack.charts.len()).map(|c| pack.main_map(c as u8)).collect();
        all.sort_by(|a, b| pack.maps[*a].name.cmp(&pack.maps[*b].name));
        all
    }

    // --- warstwy ---

    pub fn is_on(&self, layer: usize) -> bool {
        let (l, chosen) = (&self.pack().layers[layer], &self.view.settings);
        self.raid_layers.get(l.key.as_str()).copied().unwrap_or_else(|| if self.is_wanted(layer) {
            !chosen.unwanted.contains(&l.key)
        } else {
            chosen.layers.get(&l.key).copied().unwrap_or(l.on)
        })
    }
    /// Skrzynki, w których bywa coś do Twoich questów. Włączają się, choćbyś kiedyś wyłączył ich warstwę.
    pub fn is_wanted(&self, layer: usize) -> bool {
        self.wanted.contains(&(layer as u8)) && self.is_on_key("quest_own")
    }
    /// Zapisuje wybór warstwy. Ten na czas questa trzymamy osobno, więc po queście jest tak, jak było przedtem.
    pub fn choose(&self, settings: &mut Settings, key: &str, on: bool) {
        let Some(layer) = self.pack().layers.iter().position(|l| l.key == key) else { return };
        if self.is_wanted(layer) {
            if on { settings.unwanted.remove(key) } else { settings.unwanted.insert(key.into()) };
        } else if on == self.pack().layers[layer].on {
            settings.layers.remove(key);
        } else {
            settings.layers.insert(key.into(), on);
        }
    }
    /// Wyłączone skrzynki, których żaden quest już nie potrzebuje.
    pub fn not_needed(&self) -> Vec<String> {
        let wanted: Vec<&String> = self.wanted.iter().map(|l| &self.pack().layers[*l as usize].key).collect();
        self.view.settings.unwanted.iter().filter(|key| !wanted.contains(key)).cloned().collect()
    }
    fn is_on_key(&self, key: &str) -> bool {
        self.pack().layers.iter().position(|l| l.key == key).is_none_or(|i| self.is_on(i))
    }
    /// Własny wybór jest ważniejszy niż to, co warstwy robią same na czas rajdu.
    pub fn choose_layer(&mut self, key: &str) {
        self.raid_layers.remove(key);
    }
    /// Warstwy, które mają coś na tej mapie, po grupach.
    pub fn layers_here(&self) -> Vec<(Group, Vec<usize>)> {
        const ORDER: [Group; 8] = [Group::Exits, Group::Quests, Group::Usable, Group::Hazards, Group::Containers, Group::Loot, Group::Spawns, Group::Places];
        let (pack, map) = (self.pack(), self.map());
        let marks: HashSet<u8> = map.marks.iter().flat_map(|m| m.layers.iter().copied()).collect();
        let sides: HashSet<&str> = map.exits.iter().map(|e| exit_layer(e.side)).collect();
        let labels = !self.chart().labels.is_empty();
        let has = |i: usize| {
            let key = pack.layers[i].key.as_str();
            key.starts_with("quest_") || marks.contains(&(i as u8)) || sides.contains(key) || (key == "place-names" && labels)
        };
        ORDER.into_iter().map(|group| {
            let mut own: Vec<usize> = (0..pack.layers.len()).filter(|i| pack.layers[*i].group == group && has(*i)).collect();
            if matches!(group, Group::Containers | Group::Loot) {
                own.sort_by(|a, b| pack.layers[*a].name.cmp(&pack.layers[*b].name));
            }
            (group, own)
        }).filter(|(_, own)| !own.is_empty()).collect()
    }

    // --- questy ---

    fn status(&self, quest: usize) -> Status {
        self.view.quests.get(quest).copied().flatten().map_or(Status::None, |s| s.status)
    }
    pub fn is_active(&self, quest: usize) -> bool {
        self.status(quest) == Status::Active
    }
    fn active(&self) -> impl Iterator<Item = usize> {
        (0..self.pack().quests.len()).filter(|q| self.is_active(*q))
    }
    pub fn completed(&self) -> Vec<usize> {
        (0..self.pack().quests.len()).filter(|q| self.status(*q) == Status::Done).collect()
    }
    pub fn is_done(&self, goal: &Goal) -> bool {
        self.view.done.contains(&goal.id)
    }
    /// Kilka questów ma identyczną nazwę. Przy wyborze dopisujemy im pierwszy cel, żeby dało się je odróżnić.
    pub fn long_name(&self, quest: usize) -> String {
        let (quests, name) = (&self.pack().quests, quest_name(&self.pack().quests[quest]));
        match quests[quest].goals.first() {
            Some(g) if quests.iter().filter(|q| q.name == quests[quest].name && q.faction == quests[quest].faction).count() > 1 => format!("{name}: {}", goal_text(g, &g.text)),
            _ => name,
        }
    }
    pub fn trader(&self, quest: usize) -> &str {
        let pack = self.pack();
        pack.traders.get(&pack.quests[quest].trader).map_or("", |t| t)
    }
    /// W panelu cele stoją już pod nazwą mapy, więc nie powtarzają jej na końcu.
    pub fn short_text(&self, goal: &Goal) -> String {
        let end = format!(" on {}", self.pack().maps[self.pack().main_map(self.chart_no())].name);
        goal_text(goal, goal.text.strip_suffix(&end).unwrap_or(&goal.text)) + if goal.optional { " (optional)" } else { "" }
    }
    pub fn search(&self, text: &str) -> Vec<usize> {
        let text = plain(text);
        let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return vec![];
        }
        let (quests, side) = (&self.pack().quests, self.view.profile.as_ref().map(|p| p.side.as_str()));
        let mut hits: Vec<usize> = (0..quests.len()).filter(|i| !quests[*i].is_foreign(side)).filter(|i| { let name = plain(&quests[*i].name); words.iter().all(|w| name.contains(w)) }).collect();
        hits.sort_by_key(|i| quests[*i].name.len());
        hits.truncate(8);
        hits
    }

    /// Miejsca celu na tej mapie. Bywają podane osobno dla jej wariantów (np. Ground Zero od 21 poziomu).
    fn on_map(&self, places: &[Place]) -> Vec<usize> {
        let map = self.map_no();
        let pick = |is: &dyn Fn(&Place) -> bool| (0..places.len()).filter(|i| is(&places[*i])).collect::<Vec<_>>();
        let exact = pick(&|p| p.map as usize == map);
        if exact.is_empty() { pick(&|p| self.here(p.map as usize)) } else { exact }
    }

    /// Dokąd iść z tym celem: znane miejsca, a gdy tarkov.dev ich nie podaje, to podpowiedzi.
    fn find_places(&self, (q, g): (usize, usize)) -> Vec<Where> {
        let goal = &self.pack().quests[q].goals[g];
        let known = self.on_map(&goal.points);
        if !known.is_empty() {
            return known.into_iter().map(Where::Point).collect();
        }
        let hints = self.on_map(&goal.hints);
        if !hints.is_empty() {
            return hints.into_iter().map(Where::Hint).collect();
        }
        let kinds: Vec<u8> = self.searched(goal).iter().filter_map(|kind| self.box_layer(kind)).collect();
        let boxes = self.map().marks.iter().enumerate().filter(|(_, m)| kinds.contains(&m.layers[0])).map(|(i, _)| Where::Box(i));
        self.loose(goal).into_iter().map(Where::Loose).chain(boxes).collect()
    }
    /// Skrzynki, do których warto zajrzeć po to, czego chce cel. Żadne, gdy wiadomo, gdzie to jest.
    fn searched<'a>(&self, goal: &'a Goal) -> &'a [String] {
        if self.is_done(goal) || !goal.points.is_empty() || !goal.hints.is_empty() { &[] } else { &goal.boxes }
    }
    fn box_layer(&self, kind: &str) -> Option<u8> {
        self.pack().layers.iter().position(|l| l.key.strip_prefix("container_") == Some(kind)).map(|l| l as u8)
    }

    /// Gdzie na tej mapie może leżeć to, czego szukasz. Miejsca, w których trafia się rzadziej niż raz na dziesięć razy, wchodzą w grę dopiero, gdy lepszych nie ma.
    fn loose(&self, goal: &Goal) -> Vec<usize> {
        let Some(find) = goal.find.as_ref().filter(|_| !goal.loose.is_empty()) else { return vec![] };
        let share = |loot: &[u16]| loot.iter().filter(|i| find.any.contains(i)).count() as f32 / loot.len() as f32;
        let mut spots: Vec<(usize, f32)> = self.map().marks.iter().enumerate().filter_map(|(i, m)| if let About::Loot(loot) = &m.about { Some((i, share(loot))) } else { None }).filter(|(_, s)| *s > 0.).collect();
        if spots.iter().any(|(_, s)| *s >= 0.1) {
            spots.retain(|(_, s)| *s >= 0.1);
        } else {
            spots.sort_by(|a, b| b.1.total_cmp(&a.1));
            spots.truncate(5);
        }
        spots.into_iter().map(|(i, _)| i).collect()
    }

    pub fn places(&self, quest: usize, goal: usize) -> &[Where] {
        self.places.get(&(quest, goal)).map_or(&[], |p| p)
    }
    fn hint<'a>(&'a self, (q, g): (usize, usize), place: Where) -> (At, Option<&'a Place>) {
        let goal = &self.pack().quests[q].goals[g];
        match place {
            Where::Point(i) => (goal.points[i].at, Some(&goal.points[i])),
            Where::Hint(i) => (goal.hints[i].at, Some(&goal.hints[i])),
            Where::Loose(i) | Where::Box(i) => (self.map().marks[i].at, None),
        }
    }

    fn sort_quests(&self) -> Lists {
        let pack = self.pack();
        let mut lists = Lists::default();
        let mut active: Vec<usize> = self.active().collect();
        active.sort_by_cached_key(|q| quest_name(&pack.quests[*q]).to_lowercase());
        for q in active {
            let maps_of = |g: &Goal| -> Vec<u8> { if g.maps.is_empty() { g.points.iter().chain(&g.hints).map(|p| p.map).collect() } else { g.maps.clone() } };
            let open: Vec<(usize, &Goal)> = pack.quests[q].goals.iter().enumerate().filter(|(_, g)| !self.is_done(g)).collect();
            if open.iter().any(|(i, g)| maps_of(g).iter().any(|m| self.here(*m as usize)) || !self.places(q, *i).is_empty()) {
                lists.here.push(q);
                continue;
            }
            let mut charts: Vec<u8> = Vec::new();
            for chart in open.iter().flat_map(|(_, g)| maps_of(g)).filter_map(|m| pack.maps[m as usize].chart) {
                if !charts.contains(&chart) {
                    charts.push(chart);
                }
            }
            if charts.is_empty() {
                lists.nowhere.push(q);
            }
            for c in charts {
                match lists.other.iter_mut().find(|(chart, _)| *chart == c) {
                    Some((_, quests)) => quests.push(q),
                    None => lists.other.push((c, vec![q])),
                }
            }
        }
        // Najpierw questy, które mają tu swoje miejsce, potem te, do których tylko czegoś się szuka.
        lists.here.sort_by_key(|q| !(0..pack.quests[*q].goals.len()).any(|g| self.is_sure(*q, g)));
        lists
    }

    // --- droga ---

    /// W strefie questa jesteś już na miejscu, choćby do jej środka było daleko.
    fn way(&self, me: At, goal: (usize, usize), place: Where) -> f32 {
        let (at, known) = self.hint(goal, place);
        if known.is_some_and(|p| in_zone(&p.zone, me)) { 0. } else { distance(me, at) }
    }
    fn nearest(&self, all: impl Iterator<Item = ((usize, usize), Where)>) -> Option<((usize, usize), Where)> {
        let mut all = all.peekable();
        match self.me() {
            Some(me) => all.min_by(|a, b| self.way(me.at, a.0, a.1).total_cmp(&self.way(me.at, b.0, b.1))),
            None => all.next(),
        }
    }
    /// Najbliższe miejsce tego celu.
    pub fn way_to_goal(&self, quest: usize, goal: usize) -> Option<Target> {
        let key = (quest, goal);
        self.nearest(self.places(quest, goal).iter().map(|p| (key, *p))).map(|(key, p)| self.goal_target(key, p))
    }
    /// Odległość przy przycisku.
    pub fn how_far(&self, quest: usize, goal: usize) -> Option<String> {
        let me = self.me()?.at;
        let (key, place) = self.nearest(self.places(quest, goal).iter().map(|p| ((quest, goal), *p)))?;
        let (at, known) = self.hint(key, place);
        Some(if known.is_some_and(|p| in_zone(&p.zone, me)) { "in zone".into() } else { format!("{} m", distance(me, at).round()) })
    }
    /// Czy to otwarty cel, który ma tu swoje miejsce. Luźny loot i skrzynki są wszędzie, więc zawsze byłyby najbliżej.
    fn is_sure(&self, quest: usize, goal: usize) -> bool {
        !self.is_done(&self.pack().quests[quest].goals[goal]) && self.places(quest, goal).iter().any(|p| matches!(p, Where::Point(_) | Where::Hint(_)))
    }
    fn sure_goals(&self) -> impl Iterator<Item = (usize, usize)> {
        self.lists.here.iter().flat_map(|q| (0..self.pack().quests[*q].goals.len()).map(move |g| (*q, g))).filter(|(q, g)| self.is_sure(*q, *g))
    }
    pub fn has_nearest(&self) -> bool {
        self.sure_goals().nth(1).is_some()
    }
    pub fn way_to_nearest(&self) -> Option<Target> {
        let all = self.sure_goals().flat_map(|key| self.places(key.0, key.1).iter().map(move |p| (key, *p)));
        self.nearest(all).map(|(key, p)| self.goal_target(key, p))
    }
    fn goal_target(&self, key: (usize, usize), place: Where) -> Target {
        let (quest, at) = (&self.pack().quests[key.0], self.hint(key, place).0);
        Target { quest_id: Some(quest.id.clone()), goal_id: Some(quest.goals[key.1].id.clone()), ..self.target_at(at, quest_name(quest), "quest") }
    }
    pub fn target_at(&self, at: At, label: String, kind: &str) -> Target {
        Target { x: at.x, y: at.y, z: at.z, map_id: self.map().id.clone(), label, kind: Some(kind.into()), quest_id: None, goal_id: None }
    }
    /// Cel prowadzenia po kliknięciu znacznika. Do pola minowego nie prowadzimy.
    pub fn target_of(&self, spot: &Spot) -> Option<Target> {
        match spot.src {
            Src::Goal(q, g, place) => Some(self.goal_target((q, g), place)),
            Src::Exit(i) => Some(self.target_at(self.map().exits[i].at, spot.label.to_string(), "exit")),
            Src::Mark(i) => {
                let mark = &self.map().marks[i];
                (self.pack().layers[mark.layers[0] as usize].group != Group::Hazards).then(|| self.target_at(mark.at, spot.label.to_string(), "mark"))
            }
        }
    }

    /// Pozycja jest tylko w nazwie zrzutu ekranu z gry.
    pub fn ask(&self, why: &str) -> String {
        let key = self.view.found.key.as_ref().map_or(String::new(), |k| format!(" ({k})"));
        format!("Take a screenshot in the game{key} to {why}.")
    }
    pub fn guide(&self) -> Option<Guide> {
        let target = self.view.target.as_ref()?;
        let here = self.target().is_some();
        let mut out = Guide { big: String::new(), small: String::new(), turn: None, label: target.label.clone(), age: String::new(), old: false, here, done: None };
        if !here {
            out.big = self.pack().map(&target.map_id).map_or("Another map".into(), |m| self.pack().maps[m].name.clone());
            out.small = "The target is on another map.".into();
            return Some(out);
        }
        let Some(me) = self.me() else {
            out.big = "Where are you?".into();
            out.small = self.ask("see the way");
            return Some(out);
        };
        let at = target.at();
        let meters = distance(me.at, at).round();
        let goal = target.goal_id.as_ref().and_then(|id| self.pack().goal(id)).map(|(_, g)| g);
        let inside = goal.is_some_and(|g| g.points.iter().chain(&g.hints).any(|p| p.at.x == at.x && p.at.z == at.z && self.here(p.map as usize) && in_zone(&p.zone, me.at)));
        let near = inside || meters <= ARRIVED;
        let turn = turn_to(me.at, me.heading, at);
        let chart = self.chart();
        let mine = floor_at(chart, me.at);
        let floor = at.y.map_or(mine, |_| floor_at(chart, at));
        let climb = floor_level(chart, floor) - floor_level(chart, mine);
        out.big = if near { "You are there".into() } else { format!("{meters} m") };
        if climb != 0. {
            out.small = format!("{} to {}", if climb > 0. { "Up" } else { "Down" }, floor_name(chart, floor));
        }
        out.turn = (!near).then_some(turn);
        out.age = format!("Position: {}", ago_words(crate::game::files::now() - self.view.position.as_ref().unwrap().shot.at));
        out.old = me.old;
        out.done = target.goal_id.clone().filter(|_| near);
        Some(out)
    }

    // --- znaczniki ---

    fn build_scene(&self) -> Scene {
        let (pack, map, chart) = (self.pack(), self.map(), self.chart());
        let mut scene = Scene { names: self.is_on_key("place-names"), ..Default::default() };
        let mut known: HashMap<String, u16> = HashMap::new();
        let mut icon = |icons: &mut Vec<Arc<str>>, name: &str| *known.entry(name.into()).or_insert_with(|| {
            icons.push(name.into());
            icons.len() as u16 - 1
        });
        let spot = |src, at: At, label: Arc<str>| {
            let [u, v] = to_plan(at.x, at.z, chart.rotation);
            Spot { src, u, v, floor: at.y.map(|_| floor_at(chart, at)), icon: None, number: None, label, signed: false, side: None }
        };

        let mut sought: BTreeMap<usize, Spot> = BTreeMap::new(); // luźny loot, wśród którego może leżeć coś do questa
        if self.is_on_key("quest_own") {
            for (n, &q) in self.lists.here.iter().enumerate() {
                let label: Arc<str> = quest_name(&pack.quests[q]).into();
                let number = (n + 1).min(99) as u8;
                for (g, goal) in pack.quests[q].goals.iter().enumerate().filter(|(_, g)| !self.is_done(g)) {
                    let places = self.places(q, g);
                    for (j, place) in places.iter().enumerate() {
                        let s = spot(Src::Goal(q, g, *place), self.hint((q, g), *place).0, label.clone());
                        match *place {
                            Where::Box(_) => {} // skrzynki pokazuje ich własna warstwa
                            Where::Loose(i) => if let (About::Loot(loot), Some(find)) = (&map.marks[i].about, &goal.find) {
                                let picture = loot.iter().find(|l| find.any.contains(l)).map(|l| icon(&mut scene.icons, &format!("item/{}", pack.items[*l as usize].id)));
                                sought.entry(i).or_insert(Spot { icon: picture, ..s });
                            }
                            _ => scene.points.push(Spot { number: Some(number), signed: j == 0 || places.len() <= 6, ..s }),
                        }
                    }
                }
            }
        }
        if self.is_on_key("quest_other") {
            for (q, quest) in pack.quests.iter().enumerate().filter(|(q, _)| self.status(*q) == Status::None) {
                let mut label: Option<Arc<str>> = None;
                for (g, goal) in quest.goals.iter().enumerate() {
                    for i in self.on_map(&goal.points) {
                        let label = label.get_or_insert_with(|| quest_name(quest).into()).clone();
                        let name = if goal.kind == "findQuestItem" { "icon/quest_item" } else { "icon/quest_objective" };
                        let icon = Some(icon(&mut scene.icons, name));
                        scene.marks.push(Spot { icon, ..spot(Src::Goal(q, g, Where::Point(i)), goal.points[i].at, label) });
                    }
                }
            }
        }
        let on: Vec<bool> = (0..pack.layers.len()).map(|l| self.is_on(l)).collect();
        for (i, exit) in map.exits.iter().enumerate().filter(|(_, e)| self.is_on_key(exit_layer(e.side))) {
            let icon = Some(icon(&mut scene.icons, &format!("icon/{}", exit_layer(exit.side))));
            scene.exits.push(Spot { icon, side: Some(exit.side), ..spot(Src::Exit(i), exit.at, exit.name.as_str().into()) });
        }
        let names: Vec<Arc<str>> = pack.layers.iter().map(|l| SINGLE.iter().find(|(k, _)| *k == l.key).map_or(l.name.as_str(), |(_, one)| one).into()).collect();
        let mut above = Vec::new(); // to, co może się przydać do questów, leży na wierzchu
        for (i, mark) in map.marks.iter().enumerate().filter(|(i, m)| !sought.contains_key(i) && m.layers.iter().any(|l| on[*l as usize])) {
            let layer = &pack.layers[mark.layers[0] as usize];
            let label: Arc<str> = match &mark.about {
                About::Loot(loot) if loot.len() == 1 => pack.items[loot[0] as usize].name.as_str().into(),
                About::Loot(_) => "Loose loot".into(),
                About::Lock { kind, .. } => match kind.as_str() { "door" => "Locked door", "trunk" => "Locked car", _ => "Lock" }.into(),
                About::Who(who) => who.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ").into(),
                About::Switch { name, .. } => name.as_str().into(),
                About::Named(name) if layer.key == "btr-stop" => name.as_str().into(),
                _ => names[mark.layers[0] as usize].clone(),
            };
            let picture = match &mark.about {
                About::Loot(loot) if loot.len() == 1 => Some(icon(&mut scene.icons, &format!("item/{}", pack.items[loot[0] as usize].id))),
                About::Loot(_) if mark.layers.len() > 1 => Some(icon(&mut scene.icons, "icon/loose_loot")),
                _ => layer.icon.as_ref().map(|name| icon(&mut scene.icons, name)),
            };
            let list = if self.is_wanted(mark.layers[0] as usize) { &mut above } else { &mut scene.marks };
            list.push(Spot { icon: picture, signed: layer.key == "btr-stop", ..spot(Src::Mark(i), mark.at, label) });
        }
        scene.useful = scene.marks.len();
        scene.marks.extend(above.into_iter().chain(sought.into_values()));
        scene
    }

    /// Obrys strefy, którą oznacza znacznik.
    pub fn shape(&self, src: Src) -> &[[f32; 2]] {
        let zone: Option<&Zone> = match src {
            Src::Goal(q, g, place) => self.hint((q, g), place).1.map(|p| &p.zone),
            Src::Mark(i) => if let About::Area(zone) = &self.map().marks[i].about { Some(zone) } else { None },
            Src::Exit(_) => None,
        };
        zone.map_or(&[], |z| &z.shape)
    }

    /// Co powiedzieć po najechaniu.
    pub fn tip(&self, spot: &Spot) -> Tip {
        let (pack, map) = (self.pack(), self.map());
        let mut tip = Tip { title: spot.label.to_string(), ..Default::default() };
        tip.floor = spot.floor.filter(|f| *f != self.floor_now()).map(|f| floor_name(self.chart(), f).into());
        match spot.src {
            Src::Exit(i) => {
                let exit = &map.exits[i];
                tip.lines.extend(match exit.side { Side::Pmc => Some("PMC extract"), Side::Scav => Some("Scav extract"), Side::Shared => Some("Extract for PMCs and Scavs"), Side::Transit => None }.map(String::from));
                (tip.need, tip.steps) = (exit.need.clone(), exit.steps.clone());
                tip.note = exit.note.lines().map(String::from).collect();
            }
            Src::Goal(q, g, place) => {
                let goal = &pack.quests[q].goals[g];
                tip.lines.push(goal_text(goal, &goal.text));
                (tip.need, tip.find) = (goal.need.clone(), goal.find.clone());
                tip.note = self.hint_text(goal, (q, g), place);
            }
            Src::Mark(i) => match &map.marks[i].about {
                About::Plain => self.box_tip(i, &mut tip),
                About::Area(_) => {}
                About::Named(name) => tip.lines.push(if spot.signed { "BTR stop".into() } else { name.clone() }),
                About::Lock { key, .. } => tip.need = vec![key.clone()],
                About::Who(who) => tip.lines.extend(who.iter().map(|f| format!("{}{}% chance to be on this map", if who.len() > 1 { format!("{}: ", f.name) } else { String::new() }, f.chance))),
                About::Loot(loot) if loot.len() == 1 => tip.lines.push("Loose loot".into()),
                About::Loot(loot) => {
                    tip.lines.push("One of these can lie here".into());
                    tip.loot = loot.clone();
                }
                About::Switch { name, by, turns } => {
                    tip.lines.extend(by.as_ref().map(|by| format!("Turn on first: {by}")));
                    if !turns.is_empty() {
                        tip.lines.push(format!("Turns on: {}", turns.join(", ")));
                    }
                    if tip.lines.is_empty() && !name.to_lowercase().contains("switch") {
                        tip.lines.push("Switch".into());
                    }
                }
            },
        }
        tip.lines.retain(|l| !l.is_empty());
        tip
    }

    /// Co do Twoich questów może być w tej skrzynce.
    fn box_tip(&self, mark: usize, tip: &mut Tip) {
        let pack = self.pack();
        let Some(kind) = pack.layers[self.map().marks[mark].layers[0] as usize].key.strip_prefix("container_") else { return };
        let mut names = Vec::new();
        for quest in self.active().map(|q| &pack.quests[q]) {
            let goals: Vec<&Goal> = quest.goals.iter().filter(|g| self.searched(g).iter().any(|k| k == kind)).collect();
            if !goals.is_empty() {
                names.push(quest_name(quest));
            }
            for goal in goals {
                match goal.find.as_ref().filter(|f| f.any.len() <= FEW) {
                    Some(find) => tip.loot.extend(&find.any),
                    None => tip.note.push(goal_text(goal, &goal.text)),
                }
            }
        }
        if !names.is_empty() {
            tip.lines.push(format!("Can hold items for {}", names.join(", ")));
        }
        let mut seen = HashSet::new();
        tip.loot.retain(|i| seen.insert(*i));
    }

    /// Co mówi o sobie miejsce, które jest tylko podpowiedzią.
    fn hint_text(&self, goal: &Goal, key: (usize, usize), place: Where) -> Vec<String> {
        let mut out = Vec::new();
        if let Where::Loose(i) = place && let (About::Loot(loot), Some(find)) = (&self.map().marks[i].about, &goal.find) {
            out.push(if loot.iter().all(|l| find.any.contains(l)) {
                "If something lies here, it's this".into()
            } else if loot.len() == 2 {
                "This or one other item can lie here".into()
            } else {
                format!("This or one of {} other items can lie here", loot.len() - 1)
            });
        }
        if let Some(p) = self.hint(key, place).1 {
            out.extend(p.who.as_ref().map(|w| if w.chance > 0 { format!("{}: {}% chance to be here", w.name, w.chance) } else { format!("{} can appear here", w.name) }));
            if p.near {
                out.push("Somewhere around here. tarkov.dev has no exact spot.".into());
            }
        }
        out
    }

    /// To samo w skrócie, pod celem w panelu.
    pub fn where_text(&self, quest: usize, g: usize) -> Option<String> {
        let (pack, places) = (self.pack(), self.places(quest, g));
        let goal = &pack.quests[quest].goals[g];
        let known = places.first().and_then(|p| self.hint((quest, g), *p).1);
        if known.is_some_and(|p| p.who.is_some()) {
            let mut who: Vec<&str> = places.iter().filter_map(|p| self.hint((quest, g), *p).1?.who.as_ref()).map(|w| w.name.as_str()).collect();
            let mut seen = HashSet::new();
            who.retain(|w| seen.insert(*w));
            return Some(format!("{}: {}", if goal.find.is_some() { "Carried by" } else { "Can be here" }, who.join(", ")));
        }
        if let Some(p) = known {
            return if p.near { Some("The map shows the area, not the exact spot".into()) } else { goal.boxes.first().map(|_| "The map shows a jacket that holds nothing else".into()) };
        }
        if goal.carried {
            return Some("Bosses and their guards can carry it".into());
        }
        let lies = places.iter().filter(|p| matches!(p, Where::Loose(_))).count();
        let mut out = Vec::new();
        if lies > 0 {
            out.push(format!("Can lie in {} on this map", plural(lies, "place", "places")));
        } else if !goal.loose.is_empty() {
            let mut charts: Vec<u8> = goal.loose.iter().filter_map(|m| pack.maps[*m as usize].chart).collect();
            let mut seen = HashSet::new();
            charts.retain(|c| seen.insert(*c));
            let names: Vec<&str> = charts.iter().take(3).map(|c| pack.maps[pack.main_map(*c)].name.as_str()).collect();
            out.push(format!("Can lie on: {}", names.join(", ")));
        }
        let kinds: Vec<u8> = goal.boxes.iter().filter_map(|kind| self.box_layer(kind)).collect();
        if !kinds.is_empty() {
            let names: Vec<String> = kinds.iter().map(|l| inside(&pack.layers[*l as usize].name)).collect();
            let none = !self.map().marks.iter().any(|m| kinds.contains(&m.layers[0]));
            out.push(format!("{} in: {}{}", if out.is_empty() { "Look" } else { "Also look" }, names.join(", "), if none { " (none on this map)" } else { "" }));
        }
        (!out.is_empty()).then(|| out.join(". "))
    }

    // --- rajd ---

    /// Co się dzieje w grze i czy to na innej mapie niż oglądana.
    pub fn raid_text(&self) -> (String, bool) {
        let raid = &self.view.raid;
        let map = raid.map.as_ref().and_then(|id| self.pack().map(id));
        let name = map.map_or("the raid", |m| &self.pack().maps[m].name);
        let elsewhere = raid.phase != Phase::Menu && !map.is_some_and(|m| self.here(m));
        let kind = match raid.side { Some(Side::Scav) => "Scav raid", Some(Side::Pmc) => "PMC raid", _ => "Practice raid" };
        let text = match raid.phase {
            Phase::Raid if elsewhere => format!("{kind}, {name}"),
            Phase::Raid => kind.into(),
            Phase::Loading => format!("Loading {name}…"),
            Phase::Menu => "Waiting for a raid".into(),
        };
        (text, elsewhere)
    }
    pub fn clock(&self) -> Option<String> {
        let raid = &self.view.raid;
        let s = (crate::game::files::now() - raid.started.filter(|_| raid.phase == Phase::Raid)?).max(0) / 1000;
        Some(format!("{}:{:02}", s / 60, s % 60))
    }
}

/// Nazwa w środku zdania: „Safe” to „safe”, ale „PC block” zostaje.
fn inside(name: &str) -> String {
    let mut c = name.chars();
    match (c.next(), c.next()) {
        (Some(first), Some(second)) if second.is_lowercase() => format!("{}{}", first.to_lowercase(), &name[first.len_utf8()..]),
        _ => name.into(),
    }
}

pub fn ago_words(ms: Ms) -> String {
    let s = (ms.max(0) + 500) / 1000;
    let round = |by: i64| (s + by / 2) / by;
    match s {
        0..5 => "just now".into(),
        5..90 => format!("{s} s ago"),
        90..5400 => format!("{} min ago", round(60)),
        5400..129_600 => format!("{} h ago", round(3600)),
        _ => format!("{} days ago", round(86400)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::tracker::{By, Position, Profile, QuestState, Raid, tests::{goal, quest}}, data::pack::{Exit, Extent, Floor, Foe, Item, Label, Layer, Mark}, game::files::{Shot, now}};

    fn at(x: f32, z: f32) -> At {
        At { x, y: Some(0.), z }
    }
    /// Customs z trzema questami i Woods z jednym. Questy: 0 na Customs, 1 na Woods, 2 gdziekolwiek, 3 cudzy na Customs.
    fn sight() -> Sight {
        let mut pack = crate::app::tracker::tests::pack(vec![
            quest("B", &[], vec![goal("b1", "visit", Some(0)), goal("b2", "find", None)]),
            quest("W", &[], vec![goal("w1", "visit", Some(1))]),
            quest("N", &[], vec![goal("n1", "shoot", None)]),
            Quest { faction: Some("BEAR".into()), ..quest("Obcy", &[], vec![goal("o1", "findQuestItem", Some(0))]) },
        ]);
        let find = &mut pack.quests[0].goals[1];
        (find.find, find.loose, find.text) = (Some(Need { any: vec![0], count: 0 }), vec![0], "Find the wire on customs".into());
        let layer = |key: &str, group, on| Layer { key: key.into(), group, name: key.into(), icon: Some(format!("icon/{key}")), on };
        pack.layers = vec![
            layer("quest_own", Group::Quests, true), layer("quest_other", Group::Quests, true), layer("extract_pmc", Group::Exits, true), layer("extract_scav", Group::Exits, false),
            layer("loot_a", Group::Loot, false), layer("hazard_minefield", Group::Hazards, true), layer("loot_b", Group::Loot, true),
        ];
        pack.items = ["wire", "tape"].map(|n| Item { id: n.into(), name: n.into(), size: [1, 1] }).into();
        let upper = Floor { name: "2nd Floor".into(), group: None, tiles: None, extents: vec![Extent { height: [3., 6.], bounds: None }] };
        pack.charts = vec![Chart { slug: "customs".into(), floors: vec![upper], labels: vec![Label { at: [0., 0.], text: "Dorms".into(), size: 100. }], ..Default::default() }, Chart { slug: "woods".into(), ..Default::default() }];
        for i in 0..2 {
            pack.maps[i].chart = Some(i as u8);
        }
        let exit = |name: &str, side| Exit { name: name.into(), side, at: at(50., 0.), need: vec![], steps: vec![], note: String::new() };
        pack.maps[0].exits = vec![exit("ZB-1011", Side::Pmc), exit("Old gas", Side::Scav)];
        pack.maps[0].marks = vec![
            Mark { layers: vec![4], at: at(30., 0.), about: About::Loot(vec![0, 1]) },
            Mark { layers: vec![4, 6], at: at(31., 0.), about: About::Loot(vec![1, 1]) },
            Mark { layers: vec![5], at: at(60., 0.), about: About::Area(Zone::default()) },
        ];
        let active = Some(QuestState { status: Status::Active, at: 1, by: By::Log });
        let mut s = Sight { picked: Some("customs".into()), ..Default::default() };
        s.take(View { pack: Some(Arc::new(pack)), quests: vec![active, active, active, None], ..Default::default() });
        s
    }
    fn stand(s: &Sight, x: f32, z: f32, ago: Ms) -> View {
        let shot = Shot { pos: At { x, y: Some(1.5), z }, heading: 0., at: now() - ago };
        View { position: Some(Position { shot, map: Some("customs".into()) }), ..s.view.clone() }
    }

    #[test]
    fn quests_go_where_they_can_be_done() {
        let mut s = sight();
        assert_eq!((s.lists.here.clone(), s.lists.other.clone(), s.lists.nowhere.clone()), (vec![0], vec![(1, vec![1])], vec![2]));
        assert_eq!(s.places(0, 1), [Where::Loose(0)], "taśma to nie kabel");
        assert_eq!(s.short_text(&s.pack().quests[0].goals[1]), "Find the wire", "bez nazwy mapy, na którą patrzysz");
        assert_eq!(s.where_text(0, 1).unwrap(), "Can lie in 1 place on this map");
        s.picked = Some("woods".into());
        s.arrange();
        assert_eq!(s.lists.here, [1]);
        assert_eq!(s.lists.other, [(0, vec![0])]);
    }

    #[test]
    fn markers_follow_layers_and_quests() {
        let mut s = sight();
        let icons = |s: &Sight, all: &[Spot]| all.iter().map(|p| p.icon.map_or("", |i| &*s.scene.icons[i as usize]).to_string()).collect::<Vec<_>>();
        assert_eq!(s.scene.points.iter().map(|p| (p.icon, p.number, p.signed)).collect::<Vec<_>>(), [(None, Some(1), true)], "numer ma tylko pewne miejsce");
        // Kabel widać na wierzchu, choć jego warstwa jest wyłączona. Drugi loot jest w dwóch warstwach, z których jedna jest włączona.
        assert_eq!(icons(&s, &s.scene.marks), ["icon/quest_item", "icon/loose_loot", "icon/hazard_minefield", "item/wire"]);
        assert_eq!(s.scene.exits.iter().map(|e| &*e.label).collect::<Vec<_>>(), ["ZB-1011"]);
        assert!(s.target_of(&s.scene.marks[2]).is_none(), "do pola minowego nie prowadzimy");
        assert_eq!(s.target_of(&s.scene.points[0]).unwrap().goal_id.as_deref(), Some("b1"));
        // Rajd Scavem sam przełącza wyjścia, a własny wybór wygrywa.
        let scav = View { raid: Raid { phase: Phase::Raid, map: Some("customs".into()), side: Some(Side::Scav), online: true, started: Some(now()) }, ..s.view.clone() };
        s.take(scav);
        assert_eq!(s.scene.exits.iter().map(|e| &*e.label).collect::<Vec<_>>(), ["Old gas"]);
        s.choose_layer("extract_pmc");
        s.arrange();
        assert_eq!(s.scene.exits.len(), 2);
        assert_eq!(s.layers_here().iter().map(|(g, l)| (*g, l.len())).collect::<Vec<_>>(), [(Group::Exits, 2), (Group::Quests, 2), (Group::Hazards, 1), (Group::Loot, 2)]);
    }

    #[test]
    fn the_guide_shows_the_way() {
        let mut s = sight();
        let words = |s: &Sight| { let g = s.guide().unwrap(); (g.big, g.small) };
        assert!(s.guide().is_none());
        s.view.target = s.way_to_goal(0, 0);
        assert_eq!(words(&s), ("Where are you?".into(), "Take a screenshot in the game to see the way.".into()));
        assert_eq!(s.take(stand(&s, 105., 5., 0)), News { moved: true, new_raid: false });
        assert_eq!((words(&s), s.guide().unwrap().turn.map(f32::round)), (("100 m".into(), String::new()), Some(-90.)));
        let mut upstairs = stand(&s, 105., 5., 0);
        upstairs.position.as_mut().unwrap().shot.pos.y = Some(4.5);
        s.take(upstairs);
        assert_eq!(words(&s), ("100 m".into(), "Down to Ground Floor".into()));
        assert_eq!(s.how_far(0, 0).as_deref(), Some("100 m"));
        assert!(!s.guide().unwrap().old);
        s.take(stand(&s, 9., 1., 100_000)); // w strefie questa, ale stary zrzut
        let g = s.guide().unwrap();
        assert_eq!((g.big.as_str(), g.done.as_deref(), g.old, g.age.as_str()), ("You are there", Some("b1"), true, "Position: 2 min ago"));
        assert_eq!(s.how_far(0, 0).as_deref(), Some("in zone"));
        s.picked = Some("woods".into());
        assert_eq!(words(&s), ("customs".into(), "The target is on another map.".into()));
    }

    #[test]
    fn a_new_raid_brings_its_map_back() {
        let mut s = sight();
        (s.picked, s.floor) = (Some("customs".into()), Some(-1));
        let raid = |phase| Raid { phase, map: Some("woods".into()), side: Some(Side::Pmc), online: true, started: Some(now() - 65_000) };
        let news = s.take(View { raid: raid(Phase::Loading), ..s.view.clone() });
        assert!(news.new_raid && s.map().slug == "woods" && s.floor.is_none());
        assert_eq!(s.raid_text(), ("Loading woods…".into(), false));
        s.picked = Some("customs".into());
        assert!(!s.take(View { raid: raid(Phase::Raid), ..s.view.clone() }).new_raid);
        assert_eq!((s.raid_text(), s.clock().as_deref()), (("PMC raid, woods".into(), true), Some("1:05")));
    }

    #[test]
    fn quests_switch_on_the_containers_they_need() {
        let mut s = sight();
        let mut pack = Arc::into_inner(std::mem::take(&mut s.view.pack).unwrap()).unwrap();
        for (kind, name) in [("container_safe", "Safe"), ("container_pc", "PC block"), ("container_drawer", "Drawer")] {
            pack.layers.push(Layer { key: kind.into(), group: Group::Containers, name: name.into(), icon: Some(format!("icon/{kind}")), on: false });
        }
        let mark = |layer, x| Mark { layers: vec![layer], at: at(x, 9.), about: About::Plain };
        pack.maps[0].marks.extend([mark(7, 1.), mark(8, 2.), mark(9, 3.)]); // numery 3, 4 i 5
        pack.quests[2].goals[0].find = Some(Need { any: vec![1], count: 0 });
        pack.quests[2].goals[0].boxes = vec!["pc".into(), "safe".into()];
        s.take(View { pack: Some(Arc::new(pack)), ..s.view.clone() });
        assert_eq!(s.lists.here, [0, 2], "questy z miejscem na mapie są pierwsze");
        assert_eq!(s.places(2, 0), [Where::Box(3), Where::Box(4)]);
        assert_eq!(s.where_text(2, 0).unwrap(), "Look in: PC block, safe");
        let boxes = |s: &Sight| s.scene.marks.iter().filter(|m| ["Safe", "PC block", "Drawer"].contains(&&*m.label)).map(|m| (m.label.to_string(), m.number)).collect::<Vec<_>>();
        assert_eq!(boxes(&s), [("Safe".to_string(), None), ("PC block".to_string(), None)], "same się włączają, bez numerów");
        assert!(s.scene.marks[s.scene.useful..].iter().map(|m| &*m.label).take(2).eq(["Safe", "PC block"]), "minimapa pokazuje tylko je");
        let tip = s.tip(s.scene.marks.iter().find(|m| &*m.label == "Safe").unwrap());
        assert_eq!((tip.lines.as_slice(), tip.loot.as_slice()), (&["Can hold items for N".to_string()][..], &[1][..]));

        // Quest włącza też to, co kiedyś wyłączyłeś. Wyłączone w trakcie questa nie wraca, dopóki quest trwa.
        let mut chosen = Settings { layers: [("container_safe".into(), false)].into(), ..Default::default() };
        s.view.settings = chosen.clone();
        s.arrange();
        assert_eq!(boxes(&s).len(), 2);
        s.choose(&mut chosen, "container_safe", false);
        s.choose(&mut chosen, "container_drawer", true);
        assert_eq!((chosen.unwanted.len(), chosen.layers.len()), (1, 2));
        s.view.settings = chosen.clone();
        s.arrange();
        let names = |s: &Sight| boxes(s).into_iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!((names(&s), s.not_needed().len()), (vec!["Drawer".to_string(), "PC block".to_string()], 0));

        // Po queście jest tak, jak było przedtem.
        let quests = s.view.quests.clone();
        s.view.quests[2] = None;
        s.arrange();
        assert_eq!((names(&s), s.not_needed()), (vec!["Drawer".to_string()], vec!["container_safe".to_string()]));
        s.choose(&mut chosen, "container_drawer", false);
        assert_eq!(chosen.layers.len(), 1, "wybór zgodny z domyślnym nie zajmuje miejsca");
        s.view.quests = quests;
        s.picked = Some("woods".into());
        s.arrange();
        assert_eq!((s.lists.nowhere.clone(), s.where_text(2, 0).unwrap().as_str()), (vec![2], "Look in: PC block, safe (none on this map)"));
    }

    #[test]
    fn tips_explain_the_marker() {
        let s = sight();
        let tip = s.tip(&s.scene.marks[1]);
        assert_eq!((tip.title.as_str(), tip.lines.as_slice(), tip.loot.len()), ("Loose loot", &["One of these can lie here".to_string()][..], 2));
        let wire = s.tip(&s.scene.marks[3]);
        assert_eq!((wire.title.as_str(), wire.note.as_slice()), ("B", &["This or one other item can lie here".to_string()][..]));
        assert_eq!(s.tip(&s.scene.marks[2]).title, "Minefield");
        let _ = Foe { name: String::new(), chance: 0 };
    }

    #[test]
    fn words_for_time() {
        assert_eq!([0, 30_000, 120_000, 7_200_000, 200_000_000].map(ago_words), ["just now", "30 s ago", "2 min ago", "2 h ago", "2 days ago"]);
    }

    #[test]
    fn search_skips_quests_of_the_other_faction() {
        let mut s = sight();
        assert_eq!((s.search("ob"), s.search(" ")), (vec![3], vec![]));
        for (side, hits) in [("Bear", 1), ("Usec", 0)] {
            s.view.profile = Some(Profile { name: "Gracz".into(), side: side.into(), xp: 0, at: 0 });
            assert_eq!(s.search("ob").len(), hits, "{side}");
        }
    }
}
