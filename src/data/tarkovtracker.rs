// Łączy aplikację z kontem na TarkovTracker.org: pobiera ukończone questy i cele, odsyła nowe postępy.
// Kod wklejasz w oknie. Leży tylko na tym dysku, zaszyfrowany przez Windows, i idzie wyłącznie do TarkovTrackera.
use crate::{app::tracker::{By, Core, Entry, Mode, Quests, Status, Tick, whole}, data::pack::Pack, game::files::{Ms, now, to_clock}};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap, HashSet}, sync::{Mutex, MutexGuard}};

pub const URL: &str = "https://api.tarkovtracker.org";
// TarkovTracker prosi o pytanie nie częściej niż co minutę, a darmowe konto ma 1000 odczytów i 100 zapisów dziennie.
const JUST_SENT: Ms = 60_000;
const AFTER_ERROR: Ms = 2 * 60_000;
const KEEP_WRITES: i64 = 10;
const REFUSED: &str = "TarkovTracker didn't accept this token. Copy it again or create a new one.";

pub type Links = BTreeMap<Mode, Link>;

/// Połączenie z kontem dla jednego trybu gry.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    #[serde(with = "secret")]
    token: String,
    /// Kiedy połączono. Służy też za numer połączenia.
    #[serde(deserialize_with = "whole")]
    since: Ms,
    write: bool,
    #[serde(skip)]
    bad: bool,
    #[serde(default)]
    synced: Option<f64>,
    /// Co jest na koncie według ostatniego pobrania.
    #[serde(default)]
    quests: BTreeMap<String, There>,
    #[serde(default)]
    goals: BTreeMap<String, bool>,
    /// Co już wysłaliśmy, żeby nie wysyłać drugi raz.
    #[serde(default)]
    sent: BTreeMap<String, String>,
    /// Poziom gracza wpisany na koncie.
    #[serde(default)]
    pub level: Option<u8>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct There {
    status: Status,
    #[serde(deserialize_with = "whole")]
    at: Ms,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sent_at: Option<f64>,
}

/// Kod na dysku szyfruje Windows, więc odczyta go tylko to samo konto na tym samym komputerze.
mod secret {
    use serde::{Deserialize, Deserializer, Serializer, ser::Error};
    use windows::Win32::{Foundation::{HLOCAL, LocalFree}, Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData}};

    const MARK: &str = "windows:";

    fn convert(data: &[u8], lock: bool) -> Option<Vec<u8>> {
        let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut to = CRYPT_INTEGER_BLOB::default();
        unsafe {
            if lock { CryptProtectData(&from, None, None, None, None, 0, &mut to) } else { CryptUnprotectData(&from, None, None, None, None, 0, &mut to) }.ok()?;
            let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
            LocalFree(Some(HLOCAL(to.pbData as *mut _)));
            Some(out)
        }
    }
    pub fn serialize<S: Serializer>(token: &str, s: S) -> Result<S::Ok, S::Error> {
        let locked = convert(token.as_bytes(), true).ok_or_else(|| S::Error::custom("Windows didn't encrypt the token"))?;
        s.serialize_str(&locked.iter().fold(MARK.to_owned(), |out, b| out + &format!("{b:02x}")))
    }
    /// Pusty kod znaczy, że nie da się go tu odczytać i trzeba wkleić go znowu. Starsza wersja trzymała kod bez szyfrowania.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        let text = String::deserialize(d)?;
        let Some(hex) = text.strip_prefix(MARK) else { return Ok(text) };
        let bytes: Option<Vec<u8>> = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
        Ok(bytes.and_then(|b| String::from_utf8(convert(&b, false)?).ok()).unwrap_or_default())
    }
}

fn token_mode(token: &str) -> Option<Mode> {
    let (kind, code) = token.split_once('_')?;
    if !(8..=64).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    match kind {
        "PVP" => Some(Mode::Regular),
        "PVE" => Some(Mode::Pve),
        "SZN" => Some(Mode::Season),
        _ => None,
    }
}

impl Link {
    fn new(token: String) -> Link {
        Link { token, since: now(), write: false, bad: false, synced: None, quests: BTreeMap::new(), goals: BTreeMap::new(), sent: BTreeMap::new(), level: None }
    }
    /// Questy z konta. Czas 0 znaczy „tylko dostępny”.
    pub fn entries(&self) -> impl Iterator<Item = (&String, Entry)> {
        self.quests.iter().map(|(id, q)| (id, Entry { status: q.status, at: q.at }))
    }

    /// Wpisuje to, co zmieniło się w TarkovTrackerze od ostatniego razu.
    /// Czas 0 dostaje quest, który jest tam tylko „dostępny”. Których z nich naprawdę podjąłeś się w grze, TarkovTracker
    /// nie podaje, a nowy gracz ma dostępnych ponad sto. Pamiętamy je po to, żeby niczego nie wysyłać na darmo.
    /// Zwraca false, gdy coś pominięto i trzeba zajrzeć jeszcze raz.
    fn take_quests(&mut self, tasks: &[Task], knows_available: bool, now: Ms) -> bool {
        let seen: HashMap<&str, Status> = tasks.iter().filter(|t| !t.invalid).map(|t| (t.id.as_str(), t.status())).collect();
        let ids: HashSet<String> = seen.keys().map(|id| id.to_string()).chain(self.quests.keys().cloned()).collect();
        let mut complete = true;
        for id in ids {
            let status = seen.get(id.as_str()).copied().unwrap_or_default();
            let old = self.quests.get(&id).copied();
            let before = old.map_or(Status::None, |o| o.status);
            if status == before {
                continue;
            }
            if now - old.and_then(|o| o.sent_at).unwrap_or(0.) as Ms <= JUST_SENT {
                complete = false;
            } else if status == Status::None && before == Status::Active {
                if knows_available {
                    self.quests.remove(&id);
                }
            } else {
                let at = if status == Status::Active && before == Status::None { old.map_or(0, |o| o.at) } else { now };
                self.quests.insert(id, There { status, at, sent_at: None });
            }
        }
        complete
    }
}

// --- odpowiedzi TarkovTrackera ---

#[derive(Default, Deserialize)]
#[serde(default)]
struct Reply {
    data: Data,
    meta: Meta,
    permissions: Option<Vec<String>>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Data {
    tasks_progress: Vec<Task>,
    task_objectives_progress: Vec<Task>,
    player_level: Option<f64>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Meta {
    task_availability: Option<String>,
}
/// Quest albo pojedynczy cel.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Task {
    id: String,
    complete: bool,
    failed: bool,
    active: bool,
    invalid: bool,
}
impl Task {
    fn status(&self) -> Status {
        match self {
            Task { failed: true, .. } => Status::Failed,
            Task { complete: true, .. } => Status::Done,
            Task { active: true, .. } => Status::Active,
            _ => Status::None,
        }
    }
}

pub struct Ask<'a> {
    pub token: &'a str,
    pub route: &'a str,
    /// Treść zapisu. Bez niej to zwykły odczyt.
    pub body: Option<String>,
    pub etag: Option<String>,
}
#[derive(Default)]
pub struct Answer {
    pub status: u16,
    pub etag: Option<String>,
    pub left: Option<i64>,
    pub reset: Option<i64>,
    pub retry_after: Option<i64>,
    pub body: String,
}
/// Wysyła jedno pytanie. Nic, gdy nie ma połączenia.
pub type Net = dyn Fn(Ask) -> Option<Answer> + Send + Sync;

pub fn net(ask: Ask) -> Option<Answer> {
    let (url, bearer) = (format!("{}{}", crate::data::download::server("TC_TRACKER", URL), ask.route), format!("Bearer {}", ask.token));
    let agent = crate::data::download::agent();
    let sent = match ask.body {
        Some(body) => agent.post(url).header("Authorization", bearer).header("Accept", "application/json").header("Content-Type", "application/json").send(body),
        None => {
            let get = agent.get(url).header("Authorization", bearer).header("Accept", "application/json");
            ask.etag.into_iter().fold(get, |get, etag| get.header("If-None-Match", etag)).call()
        }
    };
    let mut res = sent.ok()?;
    let head = |name: &str| res.headers().get(name)?.to_str().ok().map(str::to_owned);
    let number = |name: &str| head(name)?.parse().ok();
    let answer = Answer { status: res.status().as_u16(), etag: head("etag"), left: number("x-ratelimit-remaining"), reset: number("x-ratelimit-reset"), retry_after: number("retry-after"), body: String::new() };
    Some(Answer { body: res.body_mut().read_to_string().ok()?, ..answer })
}

// --- synchronizacja ---

/// To, czego nie trzeba pamiętać po zamknięciu.
#[derive(Default)]
pub struct Account {
    error: Option<String>,
    paused_until: Ms,
    retry_at: Ms,
    /// Ile zapisów zostało na dziś i kiedy limit się odnowi.
    writes: Option<(i64, Ms)>,
    /// Etykieta ostatniej odpowiedzi i cele, które wtedy nas obchodziły.
    last: HashMap<Mode, (String, Vec<String>)>,
    pulled: HashSet<Mode>,
    pub busy: bool,
    /// Wynik łączenia albo wysyłania: czy się udało i co napisać.
    pub notice: Option<(bool, String)>,
}

#[derive(Clone, Default)]
pub struct View {
    pub linked: bool,
    pub write: bool,
    pub bad: bool,
    pub at: Option<Ms>,
    pub error: Option<String>,
    /// Tyle rzeczy aplikacja wiedziała przed połączeniem i może wysłać po kliknięciu.
    pub waiting: usize,
    pub busy: bool,
    pub notice: Option<(bool, String)>,
}

#[derive(Clone, Debug, PartialEq)]
enum To {
    Quest(Status),
    Goal(bool),
}
#[derive(Clone, Debug, PartialEq)]
struct Change {
    id: String,
    to: To,
    at: Ms,
}
impl Change {
    fn mark(&self) -> String {
        match &self.to {
            To::Quest(s) => format!("{}@{}", format!("{s:?}").to_lowercase(), self.at),
            To::Goal(done) => format!("{done}@{}", self.at),
        }
    }
    fn is_quest(&self) -> bool {
        matches!(self.to, To::Quest(_))
    }
}

impl Core {
    fn active_goals(&self, pack: &Pack, quests: &Quests) -> Vec<String> {
        let active = pack.quests.iter().zip(quests).filter(|(_, s)| s.is_some_and(|s| s.status == Status::Active));
        active.flat_map(|(q, _)| q.goals.iter().map(|g| g.id.clone())).collect()
    }

    /// To, o czym aplikacja wie więcej niż TarkovTracker.
    fn changes(&self, link: &Link, quests: &Quests) -> Vec<Change> {
        let Some(pack) = &self.pack else { return vec![] };
        let mut out = Vec::new();
        for (q, s) in pack.quests.iter().zip(quests).filter_map(|(q, s)| Some((q, (*s)?))).filter(|(_, s)| s.by != By::Tracker) {
            let there = link.quests.get(&q.id).map_or(Status::None, |t| t.status);
            let same = s.status == there || (s.status == Status::None && there == Status::Active) || (s.by == By::Guess && there == Status::Failed);
            if !same {
                out.push(Change { id: q.id.clone(), to: To::Quest(s.status), at: s.at });
            }
        }
        let active: HashSet<String> = self.active_goals(pack, quests).into_iter().collect();
        for (id, g) in self.saved.data.modes.get(&self.mode).into_iter().flat_map(|p| &p.goals) {
            if g.by != By::Tracker && active.contains(id) && g.done != link.goals.contains_key(id) {
                out.push(Change { id: id.clone(), to: To::Goal(g.done), at: g.at });
            }
        }
        out.retain(|c| link.sent.get(&c.id) != Some(&c.mark()));
        out
    }

    /// To, co można teraz wysłać. Końcówkę dziennego limitu zostawiamy na całe questy.
    fn sendable(&self, link: &Link, older: bool) -> Vec<Change> {
        let few = self.account.writes.is_some_and(|(left, reset)| left <= KEEP_WRITES && now() < reset);
        self.changes(link, &self.quests()).into_iter().filter(|c| (older || c.at > link.since) && (c.is_quest() || !few)).collect()
    }

    pub fn account_view(&self, quests: &Quests) -> View {
        let (busy, notice) = (self.account.busy, self.account.notice.clone());
        let Some(link) = self.links.data.get(&self.mode).filter(|l| !l.token.is_empty()) else { return View { busy, notice, ..Default::default() } };
        let waiting = if link.write && link.synced.is_some() { self.changes(link, quests).iter().filter(|c| c.at <= link.since).count() } else { 0 };
        View { linked: true, write: link.write, bad: link.bad, at: link.synced.map(|t| t as Ms), error: self.account.error.clone(), waiting, busy, notice }
    }

    pub fn disconnect(&mut self) {
        self.links.touch().remove(&self.mode);
        self.account.last.remove(&self.mode);
        self.account.pulled.remove(&self.mode);
        (self.account.error, self.account.notice) = (None, None);
    }

    /// Czy po ostatniej zmianie jest co wysłać.
    pub fn has_news(&self) -> bool {
        let link = self.links.data.get(&self.mode).filter(|l| l.write && !l.bad);
        link.is_some_and(|l| self.account.pulled.contains(&self.mode) && now() >= self.account.retry_at && !self.sendable(l, false).is_empty())
    }
}

/// Połączenie, na którym pracuje synchronizacja. Gdy w jej trakcie zmienisz tryb gry albo rozłączysz konto, reszta przepada.
#[derive(Clone, Copy)]
struct Job {
    mode: Mode,
    since: Ms,
}
impl Job {
    fn link<'a>(&self, core: &'a mut Core) -> Option<&'a mut Link> {
        if core.mode != self.mode {
            return None;
        }
        core.links.data.get_mut(&self.mode).filter(|l| l.since == self.since)
    }
}

pub struct Client<'a> {
    pub core: &'a Mutex<Core>,
    pub net: &'a Net,
}

type Done = Result<(), String>;

fn pause_text(until: Ms) -> String {
    let [.., h, m] = to_clock(until);
    format!("TarkovTracker's daily limit is used up. Syncing again at {h:02}:{m:02}.")
}

impl Client<'_> {
    fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap()
    }

    fn job(&self) -> Option<Job> {
        let core = self.lock();
        let link = core.links.data.get(&core.mode).filter(|l| !l.bad && !l.token.is_empty())?;
        (core.pack.as_ref()?.mode == core.mode.slug()).then_some(Job { mode: core.mode, since: link.since })
    }

    fn call(&self, ask: Ask) -> Result<Answer, (u16, String)> {
        let paused = self.lock().account.paused_until;
        if now() < paused {
            return Err((429, pause_text(paused)));
        }
        let writes = ask.body.is_some();
        let answer = (self.net)(ask).ok_or((0, "TarkovTracker isn't responding. Trying again in a few minutes.".to_owned()))?;
        let mut core = self.lock();
        if writes && let Some(left) = answer.left {
            core.account.writes = Some((left, answer.reset.unwrap_or(0) * 1000));
        }
        let text = match answer.status {
            200..=299 | 304 | 400 => return Ok(answer),
            401 => REFUSED.to_owned(),
            403 => "This token is read-only, so your progress can't be sent.".to_owned(),
            409 => "TarkovTracker has paused saving between seasons.".to_owned(),
            429 => {
                core.account.paused_until = now() + answer.retry_after.unwrap_or(0).max(60) * 1000;
                pause_text(core.account.paused_until)
            }
            other => format!("TarkovTracker answered with error {other}. Trying again in a few minutes."),
        };
        Err((answer.status, text))
    }

    /// Pytanie w ramach połączenia. Zapamiętuje, że kod jest zły albo tylko do odczytu.
    fn ask(&self, job: Job, route: &str, body: Option<String>, etag: Option<String>) -> Result<Answer, String> {
        let token = job.link(&mut self.lock()).map(|l| l.token.clone()).unwrap_or_default();
        if body.is_some() {
            // „Bez zmian” wystarcza tylko wtedy, gdy od ostatniego pobrania nic nie wysłaliśmy.
            self.lock().account.last.remove(&job.mode);
        }
        self.call(Ask { token: &token, route, body, etag }).map_err(|(status, text)| {
            if let Some(link) = job.link(&mut self.lock()) {
                link.bad |= status == 401;
                link.write &= status != 403;
            }
            text
        })
    }

    fn pull(&self, job: Job) -> Done {
        let etag = {
            let mut core = self.lock();
            if job.link(&mut core).is_none() {
                return Ok(());
            }
            let goals = core.pack.clone().map(|p| core.active_goals(&p, &core.quests()));
            // Doszedł quest, którego celów jeszcze nie braliśmy, więc „bez zmian” nie wystarczy.
            core.account.last.get(&job.mode).filter(|(_, g)| Some(g) == goals.as_ref()).map(|(etag, _)| etag.clone())
        };
        let answer = self.ask(job, "/progress", None, etag)?;
        let mut core = self.lock();
        let Some(link) = job.link(&mut core) else { return Ok(()) };
        if answer.status == 400 {
            return Err("TarkovTracker didn't understand the request. This app may need an update.".into());
        }
        if answer.status != 304 {
            let Reply { data, meta, .. } = serde_json::from_str(&answer.body).map_err(|_| "TarkovTracker gave an unexpected answer.")?;
            // Poziom 1 ma tam każdy, kto go nie wpisał.
            link.level = data.player_level.map(|l| l as u8).filter(|l| *l > 1);
            let all = link.take_quests(&data.tasks_progress, meta.task_availability.as_deref() != Some("unavailable"), now());
            let goals = core.pack.clone().map(|p| core.active_goals(&p, &core.quests())).unwrap_or_default();
            core.take_goals(job.mode, &data.task_objectives_progress, &goals);
            core.tidy_target();
            match answer.etag.filter(|_| all) {
                Some(etag) => core.account.last.insert(job.mode, (etag, goals)),
                None => core.account.last.remove(&job.mode),
            };
        }
        if let Some(link) = job.link(&mut core) {
            link.synced = Some(now() as f64);
        }
        core.account.pulled.insert(job.mode);
        Ok(())
    }

    fn sendable(&self, job: Job, older: bool) -> Vec<Change> {
        let mut core = self.lock();
        let Some(link) = job.link(&mut core).cloned() else { return vec![] };
        core.sendable(&link, older)
    }

    fn push(&self, job: Job, older: bool) -> Done {
        {
            let mut core = self.lock();
            if !job.link(&mut core).is_some_and(|l| l.write) || !core.account.pulled.contains(&job.mode) {
                return Ok(());
            }
        }
        let quests: Vec<Change> = self.sendable(job, older).into_iter().filter(Change::is_quest).collect();
        if !quests.is_empty() {
            self.send_quests(job, &quests)?;
        }
        while let Some(goal) = self.sendable(job, older).into_iter().find(|c| !c.is_quest()) {
            let done = goal.to == To::Goal(true);
            let body = serde_json::json!({ "state": if done { "completed" } else { "uncompleted" } }).to_string();
            let status = self.ask(job, &format!("/progress/task/objective/{}", goal.id), Some(body), None)?.status;
            let mut core = self.lock();
            let Some(link) = job.link(&mut core) else { return Ok(()) };
            link.sent.insert(goal.id.clone(), goal.mark());
            if status != 400 && done {
                link.goals.insert(goal.id, true);
            } else if status != 400 {
                link.goals.remove(&goal.id);
            }
        }
        Ok(())
    }

    fn send_quests(&self, job: Job, changes: &[Change]) -> Done {
        let state = |c: &Change| match c.to {
            To::Quest(Status::Done) => "completed",
            To::Quest(Status::Failed) => "failed",
            To::Quest(Status::Active) => "active",
            _ => "uncompleted",
        };
        let body: Vec<_> = changes.iter().map(|c| serde_json::json!({ "id": c.id, "state": state(c) })).collect();
        let status = self.ask(job, "/progress/tasks", Some(serde_json::Value::from(body).to_string()), None)?.status;
        // Jeden nieznany quest odrzuca całą paczkę, więc dzielimy ją na pół, aż zostanie tylko on.
        if status == 400 && changes.len() > 1 {
            let (a, b) = changes.split_at(changes.len() / 2);
            self.send_quests(job, a)?;
            return self.send_quests(job, b);
        }
        let mut core = self.lock();
        let Some(link) = job.link(&mut core) else { return Ok(()) };
        for c in changes {
            link.sent.insert(c.id.clone(), c.mark());
            if let (true, To::Quest(status)) = (status != 400, &c.to) {
                link.quests.insert(c.id.clone(), There { status: *status, at: c.at, sent_at: Some(now() as f64) });
            }
        }
        Ok(())
    }

    fn finish(&self, done: Done) {
        let mut core = self.lock();
        core.account.retry_at = if done.is_err() { now() + AFTER_ERROR } else { 0 };
        core.account.error = done.err();
        core.links.touch();
    }

    /// Pobiera i odsyła. Pobieranie i wysyłanie idą po kolei. Inaczej stara odpowiedź mogłaby cofnąć to, co właśnie wysłaliśmy.
    pub fn sync(&self) {
        match self.job() {
            Some(job) => self.finish(self.pull(job).and_then(|_| self.push(job, false))),
            None => {
                let mut core = self.lock();
                let bad = core.links.data.get(&core.mode).is_some_and(|l| l.bad);
                core.account.error = bad.then(|| REFUSED.to_owned());
            }
        }
    }

    /// Wysyła nowe zmiany. Z `older` także to, co aplikacja wiedziała przed połączeniem.
    pub fn send(&self, older: bool) {
        if let Some(job) = self.job() {
            self.finish(self.push(job, older));
        }
    }

    pub fn connect(&self, raw: &str) {
        self.lock().account.busy = true;
        let result = self.try_connect(raw.trim());
        let mut core = self.lock();
        core.account.busy = false;
        core.account.notice = match result {
            Ok(None) => core.account.error.clone().map(|e| (false, e)),
            Ok(Some(text)) => Some((true, text)),
            Err(text) => Some((false, text)),
        };
    }

    fn try_connect(&self, token: &str) -> Result<Option<String>, String> {
        let mode = token_mode(token).ok_or("This doesn't look like a TarkovTracker.org token. It should start with PVP_, PVE_ or SZN_.")?;
        self.lock().account.paused_until = 0;
        let answer = self.call(Ask { token, route: "/token", body: None, etag: None }).map_err(|(_, text)| text.replace("Trying again", "Try again"))?;
        let reply: Reply = serde_json::from_str(&answer.body).unwrap_or_default();
        let permissions = reply.permissions.filter(|_| answer.status != 400).ok_or("TarkovTracker gave an unexpected answer. Try again in a moment.")?;
        let may = |what: &str| permissions.iter().any(|p| p == what);
        if !may("GP") {
            return Err("This token can't read your progress. Create a new one with “Read personal progress”.".into());
        }
        let mut core = self.lock();
        core.links.touch().insert(mode, Link { write: may("WP"), ..Link::new(token.to_owned()) });
        core.account.last.remove(&mode);
        core.account.pulled.remove(&mode);
        if mode != core.mode {
            return Ok(Some(format!("Token saved. It's for {} and the game is now in {}. It will work once you switch the mode in the game.", mode.name(), core.mode.name())));
        }
        drop(core);
        self.sync();
        Ok(None)
    }
}

impl Core {
    /// Pojedyncze cele z konta, tylko z questów, które masz teraz aktywne.
    fn take_goals(&mut self, mode: Mode, there: &[Task], active: &[String]) {
        let Some(link) = self.links.data.get_mut(&mode) else { return };
        let active: HashSet<&String> = active.iter().collect();
        for o in there {
            if o.invalid || !active.contains(&o.id) || o.complete == link.goals.contains_key(&o.id) {
                continue;
            }
            if o.complete {
                link.goals.insert(o.id.clone(), true);
            } else {
                link.goals.remove(&o.id);
            }
            let known = self.saved.data.modes.get(&mode).and_then(|p| p.goals.get(&o.id)).is_some_and(|g| g.done);
            if known != o.complete {
                self.saved.touch().modes.entry(mode).or_default().goals.insert(o.id.clone(), Tick { done: o.complete, at: now(), by: By::Tracker });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::tracker::tests::{core, goal, pack, quest}, game::files::{Event, What}};
    use serde_json::{Value, json};
    use std::{sync::Arc, thread::sleep, time::Duration};

    const TOKEN: &str = "PVP_00000000000000test";
    /// Quest, wymagany przed nim quest i cele. „late” jest znany, ale nie pokazuje się jako dostępny.
    const CATALOG: &[(&str, Option<&str>, &[&str])] = &[("a", None, &["a1", "a2"]), ("b", Some("a"), &["b1"]), ("c", Some("b"), &[]), ("d", None, &[]), ("e", None, &[]), ("late", None, &[])];

    /// Udaje api.tarkovtracker.org według ich dokumentacji, żeby testy nie dotykały niczyjego konta.
    struct Fake {
        permissions: Vec<&'static str>,
        quests: BTreeMap<String, String>,
        goals: BTreeMap<String, bool>,
        requests: Vec<(String, Option<Value>)>,
        down: bool,
        limit: Option<i64>,
        left: i64,
    }
    impl Fake {
        fn answer(&mut self, ask: Ask) -> Answer {
            let body: Option<Value> = ask.body.map(|b| serde_json::from_str(&b).unwrap());
            self.requests.push((ask.route.into(), body.clone()));
            let mut a = Answer { status: 200, left: Some(self.left), reset: Some(now() / 1000 + 3600), ..Default::default() };
            let mut fail = |status| a.status = status;
            if self.down {
                fail(500);
            } else if ask.token != TOKEN && ask.token != "PVE_00000000000000test" {
                fail(401);
            } else if let Some(limit) = self.limit {
                fail(429);
                a.retry_after = Some(limit);
            } else if ask.route == "/token" {
                a.body = json!({ "success": true, "permissions": self.permissions }).to_string();
            } else if ask.route == "/progress" {
                let done = |id: &str| self.quests.get(id).is_some_and(|s| s == "completed");
                let tasks: Vec<Value> = CATALOG.iter().filter_map(|(id, need, _)| match self.quests.get(*id).map(String::as_str) {
                    Some("completed") => Some(json!({ "id": id, "complete": true })),
                    Some("failed") => Some(json!({ "id": id, "complete": true, "failed": true })),
                    _ if *id != "late" && need.is_none_or(done) => Some(json!({ "id": id, "complete": false, "active": true })),
                    Some(_) => Some(json!({ "id": id, "complete": false })),
                    None => None,
                }).collect();
                let goals: Vec<Value> = self.goals.iter().map(|(id, complete)| json!({ "id": id, "complete": complete })).collect();
                a.body = json!({ "success": true, "data": { "tasksProgress": tasks, "taskObjectivesProgress": goals, "playerLevel": 5 }, "meta": { "taskAvailability": "tracker" } }).to_string();
                a.etag = Some(a.body.clone());
                if ask.etag == a.etag {
                    (a.status, a.body) = (304, String::new());
                }
            } else if !self.permissions.contains(&"WP") {
                fail(403);
            } else {
                self.left -= 1;
                a.left = Some(self.left);
                let body = body.unwrap();
                if let Some(id) = ask.route.strip_prefix("/progress/task/objective/") {
                    self.goals.insert(id.into(), body["state"] == "completed");
                } else if body.as_array().unwrap().iter().any(|b| !CATALOG.iter().any(|(id, ..)| b["id"] == *id)) {
                    a.status = 400;
                } else {
                    for b in body.as_array().unwrap() {
                        let (id, state) = (b["id"].as_str().unwrap().to_owned(), b["state"].as_str().unwrap().to_owned());
                        if state == "uncompleted" { self.quests.remove(&id); } else { self.quests.insert(id, state); }
                    }
                }
            }
            a
        }
        fn writes(&self) -> Vec<Value> {
            self.requests.iter().filter_map(|(_, b)| b.clone()).collect()
        }
    }

    struct Setup {
        core: Arc<Mutex<Core>>,
        fake: Arc<Mutex<Fake>>,
        /// Wykonuje się, zanim odpowie TarkovTracker.
        meanwhile: Arc<Mutex<Option<Box<dyn FnMut(&mut Core) + Send>>>>,
        net: Box<Net>,
    }
    impl Setup {
        fn new(extra: &[&str]) -> Setup {
            let mut quests: Vec<_> = CATALOG.iter().map(|(id, need, goals)| {
                let needs: Vec<_> = need.iter().map(|n| (*n, "complete")).collect();
                quest(id, &needs, goals.iter().map(|g| goal(g, "visit", None)).collect())
            }).collect();
            quests.extend(extra.iter().map(|id| quest(id, &[], vec![])));
            let mut pack = pack(quests);
            pack.mode = "regular".into();
            let core = Arc::new(Mutex::new(core(pack)));
            let fake = Arc::new(Mutex::new(Fake { permissions: vec!["GP", "WP"], quests: BTreeMap::new(), goals: BTreeMap::new(), requests: vec![], down: false, limit: None, left: 100 }));
            let meanwhile: Arc<Mutex<Option<Box<dyn FnMut(&mut Core) + Send>>>> = Arc::default();
            let (c, f, m) = (core.clone(), fake.clone(), meanwhile.clone());
            let net = Box::new(move |ask: Ask| {
                if let Some(run) = m.lock().unwrap().as_mut() {
                    run(&mut c.lock().unwrap());
                }
                Some(f.lock().unwrap().answer(ask))
            });
            Setup { core, fake, meanwhile, net }
        }
        fn client(&self) -> Client<'_> {
            Client { core: &self.core, net: &*self.net }
        }
        fn connect(&self) -> &Self {
            self.client().connect(TOKEN);
            self
        }
        fn sync(&self) {
            self.client().sync();
        }
        fn log(&self, id: &str, status: Status, at: Ms) {
            self.core.lock().unwrap().on_log(vec![Event { at, what: What::Quest(id.into(), status) }]);
        }
        fn view(&self) -> crate::app::tracker::View {
            self.core.lock().unwrap().view()
        }
        fn state(&self, id: &str) -> Option<(Status, By)> {
            let v = self.view();
            v.quests[v.pack.unwrap().quest_no(id).unwrap()].map(|s| (s.status, s.by))
        }
        fn writes(&self) -> Vec<Value> {
            self.fake.lock().unwrap().writes()
        }
    }
    /// Chwilę po połączeniu.
    fn soon() -> Ms {
        now() + 5
    }

    #[test]
    fn kod_mowi_o_trybie_a_zly_kod_nic_nie_zapisuje() {
        assert_eq!(["PVP_00000000000000test", "PVE_00000000000000test", "SZN_00000000000000test", "AB12", "tt_stary"].map(token_mode), [Some(Mode::Regular), Some(Mode::Pve), Some(Mode::Season), None, None]);
        let s = Setup::new(&[]);
        s.client().connect("AB12");
        assert!(s.view().account.notice.unwrap().1.contains("PVP_") && s.fake.lock().unwrap().requests.is_empty());
        s.client().connect("PVP_99999999999999zzzz");
        let account = s.view().account;
        assert!(account.notice.is_some_and(|(ok, text)| !ok && text.contains("didn't accept")) && !account.linked);
    }

    #[test]
    fn przychodza_ukonczone_a_dostepne_nie_udaja_przyjetych() {
        let s = Setup::new(&[]);
        s.fake.lock().unwrap().quests.insert("a".into(), "completed".into());
        s.client().connect(" PVP_00000000000000test\n");
        assert_eq!(s.view().account.notice, None);
        assert_eq!(["a", "b", "d"].map(|id| s.state(id)), [Some((Status::Done, By::Tracker)), None, None]);
        assert_eq!(s.view().next, [1]);
        // Kod nie leży na dysku otwartym tekstem, ale da się go odczytać z powrotem.
        let text = serde_json::to_string(&s.core.lock().unwrap().links.data).unwrap();
        assert!(!text.contains("PVP_"));
        assert_eq!(serde_json::from_str::<Links>(&text).unwrap()[&Mode::Regular].token, TOKEN);
    }

    #[test]
    fn starsze_ida_po_kliknieciu_a_nowe_same_i_tylko_raz() {
        let s = Setup::new(&[]);
        s.log("a", Status::Done, now() - 60_000);
        s.connect().sync();
        assert_eq!((s.writes().len(), s.view().account.waiting), (0, 1));
        s.client().send(true);
        assert_eq!((s.writes(), s.view().account.waiting), (vec![json!([{ "id": "a", "state": "completed" }])], 0));
        s.log("d", Status::Done, soon());
        s.log("e", Status::Done, soon());
        assert!(s.core.lock().unwrap().has_news());
        s.sync();
        assert_eq!(s.writes()[1], json!([{ "id": "d", "state": "completed" }, { "id": "e", "state": "completed" }]));
        s.sync();
        assert_eq!(s.writes().len(), 2);
        // Ukończenie wynikające z przyjęcia następnego questa też idzie.
        s.log("c", Status::Active, soon());
        s.sync();
        assert_eq!(s.writes()[2], json!([{ "id": "b", "state": "completed" }, { "id": "c", "state": "active" }]));
    }

    #[test]
    fn nieznany_quest_nie_blokuje_reszty() {
        let s = Setup::new(&["nowy"]);
        s.connect();
        for id in ["a", "nowy", "d", "e", "late"] {
            s.log(id, if id == "late" { Status::Active } else { Status::Done }, soon());
        }
        s.sync();
        assert_eq!(s.fake.lock().unwrap().quests.keys().map(String::as_str).collect::<Vec<_>>(), ["a", "d", "e", "late"]);
        let sent = s.writes().len();
        for _ in 0..3 {
            s.sync();
        }
        assert_eq!(s.writes().len(), sent, "ani nieznany, ani niewidoczny jako dostępny nie idzie w kółko");
        assert_eq!(s.state("late").unwrap().0, Status::Active);
    }

    #[test]
    fn cofniecia_dzialaja_w_obie_strony() {
        let s = Setup::new(&[]);
        s.log("a", Status::Done, now() - 60_000);
        s.connect().client().send(true);
        s.core.lock().unwrap().links.data.get_mut(&Mode::Regular).unwrap().quests.get_mut("a").unwrap().sent_at = None;
        s.fake.lock().unwrap().quests.remove("a");
        s.sync();
        assert_eq!(s.state("a").unwrap().0, Status::Active);
        s.sync();
        assert_eq!(s.writes().len(), 1, "cofnięcie na stronie nie jest nadpisywane");
        sleep(Duration::from_millis(5));
        s.core.lock().unwrap().set_quest("a", Status::Done);
        s.sync();
        sleep(Duration::from_millis(5));
        s.core.lock().unwrap().set_quest("a", Status::Active);
        s.sync();
        assert_eq!(s.fake.lock().unwrap().quests["a"], "active");
        // Quest usunięty z listy nie wraca tylko dlatego, że jest dostępny.
        sleep(Duration::from_millis(5));
        s.core.lock().unwrap().set_quest("d", Status::None);
        let sent = s.writes().len();
        s.sync();
        assert_eq!((s.state("d").unwrap().0, s.writes().len()), (Status::None, sent));
    }

    #[test]
    fn cele_ida_w_obie_strony() {
        let s = Setup::new(&[]);
        s.fake.lock().unwrap().goals.insert("a1".into(), true);
        s.connect();
        assert!(s.view().done.is_empty(), "nie masz jeszcze tego questa");
        s.core.lock().unwrap().set_quest("a", Status::Active);
        s.sync();
        assert!(s.view().done.contains("a1"));
        sleep(Duration::from_millis(5));
        s.core.lock().unwrap().set_goal("a2", true);
        s.sync();
        assert!(s.fake.lock().unwrap().goals["a2"]);
        // Końcówka limitu zapisów zostaje na questy.
        s.fake.lock().unwrap().left = 10;
        s.log("d", Status::Done, soon());
        s.core.lock().unwrap().set_goal("a2", false);
        s.sync();
        assert!(s.fake.lock().unwrap().goals["a2"] && s.fake.lock().unwrap().quests.contains_key("d"));
    }

    #[test]
    fn odczyt_awaria_i_limit() {
        let s = Setup::new(&[]);
        s.fake.lock().unwrap().permissions = vec!["GP"];
        s.connect();
        s.log("a", Status::Done, soon());
        s.sync();
        assert_eq!((s.writes().len(), s.view().account.write), (0, false));

        let s = Setup::new(&[]);
        s.connect();
        s.fake.lock().unwrap().down = true;
        s.log("a", Status::Done, soon());
        s.sync();
        assert!(s.view().account.error.unwrap().contains("500"));
        assert!(!s.core.lock().unwrap().has_news(), "awaria nie wywołuje serii prób");
        s.fake.lock().unwrap().down = false;
        s.sync();
        assert_eq!((s.fake.lock().unwrap().quests["a"].as_str(), s.view().account.error), ("completed", None));

        s.fake.lock().unwrap().limit = Some(3600);
        s.sync();
        assert!(s.view().account.error.unwrap().contains("limit"));
        let asked = s.fake.lock().unwrap().requests.len();
        s.sync();
        assert_eq!(s.fake.lock().unwrap().requests.len(), asked);
    }

    #[test]
    fn zmiana_trybu_i_rozlaczenie_w_trakcie() {
        let s = Setup::new(&[]);
        s.connect();
        {
            let mut core = s.core.lock().unwrap();
            let pve = Link { token: "PVE_00000000000000test".into(), ..core.links.data[&Mode::Regular].clone() };
            core.links.data.insert(Mode::Pve, pve);
            core.account.pulled.insert(Mode::Pve);
        }
        s.fake.lock().unwrap().goals.insert("a1".into(), true); // żeby odpowiedź nie była „bez zmian”
        *s.meanwhile.lock().unwrap() = Some(Box::new(|core: &mut Core| {
            if core.mode == Mode::Regular {
                core.mode = Mode::Pve;
                core.on_log(vec![Event { at: soon(), what: What::Quest("a".into(), Status::Active) }, Event { at: soon(), what: What::Quest("d".into(), Status::Done) }]);
            }
        }));
        s.sync();
        let mode = s.core.lock().unwrap().mode;
        assert_eq!((mode, s.writes().len(), s.view().done.len()), (Mode::Pve, 0, 0));

        let s = Setup::new(&[]);
        s.connect();
        s.fake.lock().unwrap().quests.insert("d".into(), "completed".into());
        *s.meanwhile.lock().unwrap() = Some(Box::new(Core::disconnect));
        s.sync();
        assert_eq!((s.state("d"), s.view().account.linked), (None, false));
    }
}
