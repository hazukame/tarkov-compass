// Szuka folderów gry i czyta z nich logi oraz nazwy zrzutów ekranu. Niczego tam nie zmienia i nie dotyka procesu gry.
use crate::{app::tracker::{Mode, Status}, data::pack::At, prices::rules::BUYERS};
use std::{collections::{HashMap, HashSet}, fs, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use windows::Win32::{Foundation::{FILETIME, SYSTEMTIME}, Storage::FileSystem::GetDriveTypeW, System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime}};

// --- czas ---

/// Milisekundy od 1970 roku.
pub type Ms = i64;
/// Tyle milisekund dzieli rok 1601, od którego liczy Windows, od 1970.
const EPOCH: i64 = 11_644_473_600_000;

pub fn ms(t: SystemTime) -> Ms {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}
pub fn now() -> Ms {
    ms(SystemTime::now())
}

/// Data i godzina z zegara tego komputera, a gdy `zone` jest podane, to z tej strefy (w minutach).
fn from_clock(date: [u16; 7], zone: Option<i64>) -> Ms {
    let [y, mo, d, h, mi, s, milli] = date;
    let local = SYSTEMTIME { wYear: y, wMonth: mo, wDay: d, wHour: h, wMinute: mi, wSecond: s, wMilliseconds: milli, ..Default::default() };
    let (mut utc, mut ft) = (local, FILETIME::default());
    unsafe {
        if zone.is_none() && TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_err() || SystemTimeToFileTime(&utc, &mut ft).is_err() {
            return 0;
        }
    }
    (((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64) / 10_000 - EPOCH - zone.unwrap_or(0) * 60_000
}

/// Chwila na zegarze tego komputera: rok, miesiąc, dzień, godzina, minuta.
pub fn to_clock(at: Ms) -> [u16; 5] {
    let t = (at + EPOCH) * 10_000;
    let ft = FILETIME { dwHighDateTime: (t >> 32) as u32, dwLowDateTime: t as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut here);
    }
    [here.wYear, here.wMonth, here.wDay, here.wHour, here.wMinute]
}

// --- gdzie jest gra ---

/// Czas startu sesji z nazwy folderu, np. log_2026.12.21_1-42-37_1.3.5.1.49322
fn session_time(name: &str) -> Option<Ms> {
    let (date, _) = name.strip_prefix("log_")?.rsplit_once('_')?;
    let mut n = date.split(['.', '_', '-']).map(|p| p.parse::<u16>().ok());
    let mut next = || n.next().flatten();
    Some(from_clock([next()?, next()?, next()?, next()?, next()?, next()?, 0], None))
}

pub struct Session {
    pub dir: PathBuf,
    pub at: Ms,
}

/// Sesje w folderze logów, od najstarszej.
pub fn sessions(logs: &Path) -> Vec<Session> {
    let names = fs::read_dir(logs).into_iter().flatten().flatten();
    let mut all: Vec<Session> = names.filter_map(|e| Some(Session { at: session_time(e.file_name().to_str()?)?, dir: e.path() })).collect();
    all.sort_by_key(|s| s.at);
    all
}

/// Folder logów w folderze gry. Wystarczy też wskazać sam folder logów albo jedną sesję. Gdy są dwa, wygrywa ten z nowszą sesją.
fn logs_in(dir: &Path) -> Option<PathBuf> {
    let mut places = vec![dir.join("build/Logs"), dir.join("Logs"), dir.to_owned()];
    places.extend(dir.parent().map(Path::to_owned));
    places.into_iter().filter_map(|p| Some((sessions(&p).last()?.at, p))).max_by_key(|(at, _)| *at).map(|(_, p)| p)
}

/// Ścieżki bibliotek z libraryfolders.vdf. Gra bywa na innym dysku niż Steam.
fn steam_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines().filter_map(|l| l.trim().strip_prefix("\"path\"")?.trim().strip_prefix('"')?.strip_suffix('"')).map(|p| p.replace("\\\\", "\\").into()).collect()
}

/// Foldery, w których bywa gra: ze Steama, z instalatora BSG i zwykłe miejsca na każdym dysku.
fn game_dirs() -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let read = |root: &windows_registry::Key, path: &str, name: &str| root.open(path).and_then(|k| k.get_string(name)).ok().map(PathBuf::from);
    let mut dirs = Vec::new();
    if let Some(steam) = read(CURRENT_USER, r"Software\Valve\Steam", "SteamPath") {
        let vdf = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        dirs.extend([steam].into_iter().chain(steam_libraries(&vdf)).map(|lib| lib.join("steamapps/common/Escape from Tarkov")));
    }
    for uninstall in [r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\EscapeFromTarkov", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\EscapeFromTarkov"] {
        dirs.extend(read(LOCAL_MACHINE, uninstall, "InstallLocation"));
    }
    const FIXED: u32 = 3;
    for drive in ('A'..='Z').map(|d| format!("{d}:\\")).filter(|d| unsafe { GetDriveTypeW(&windows::core::HSTRING::from(d.as_str())) } == FIXED) {
        for place in ["Battlestate Games/Escape from Tarkov", "Battlestate Games/EFT", "Games/Escape from Tarkov", "Escape from Tarkov", "SteamLibrary/steamapps/common/Escape from Tarkov"] {
            dirs.push(Path::new(&drive).join(place));
        }
    }
    dirs
}

/// Foldery wybrane ręcznie. Puste pole znaczy, że aplikacja ma szukać sama.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Folders {
    pub game: Option<PathBuf>,
    pub logs: Option<PathBuf>,
    pub shots: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Game,
    Logs,
    Shots,
}

impl Folders {
    pub fn of(&mut self, kind: Kind) -> &mut Option<PathBuf> {
        match kind {
            Kind::Game => &mut self.game,
            Kind::Logs => &mut self.logs,
            Kind::Shots => &mut self.shots,
        }
    }
}

/// Dlaczego wskazany folder się nie nadaje. Zrzuty mogą leżeć gdziekolwiek, także w pustym folderze.
pub fn refuse(kind: Kind, dir: &Path) -> Option<&'static str> {
    let has_game = |d: PathBuf| d.join("EscapeFromTarkov.exe").is_file();
    match kind {
        Kind::Game if logs_in(dir).is_none() && !has_game(dir.to_owned()) && !has_game(dir.join("build")) => Some("The game isn't in that folder. Choose the one with EscapeFromTarkov.exe."),
        Kind::Logs if logs_in(dir).is_none() => Some("There are no game logs in that folder. Choose the one named Logs in the game folder."),
        _ => None,
    }
}

/// Foldery, z których aplikacja naprawdę czyta.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub game: Option<PathBuf>,
    pub logs: Option<PathBuf>,
    pub shots: Option<PathBuf>,
    /// Klawisz zrzutu ekranu ustawiony w grze.
    pub key: Option<String>,
}

pub fn locate(chosen: &Folders) -> Found {
    let tidy = |p: PathBuf| PathBuf::from(p.to_string_lossy().replace('/', "\\"));
    // Wskazany folder logów wygrywa z folderem gry, a ten z szukaniem. Gdy we wskazanym nic nie ma, szukamy dalej.
    let logs = chosen.logs.as_deref().and_then(logs_in).or_else(|| chosen.game.as_deref().and_then(logs_in)).or_else(|| {
        let all = game_dirs().into_iter().filter_map(|d| logs_in(&d));
        all.max_by_key(|l| sessions(l).last().map(|s| s.at))
    });
    let game = chosen.game.clone().filter(|g| g.is_dir()).or_else(|| {
        let up = logs.as_ref()?.parent()?;
        Some(if up.ends_with("build") { up.parent()? } else { up }.to_owned())
    }).or_else(|| game_dirs().into_iter().find(|d| d.is_dir()));
    let inner = |d: PathBuf| Some(d.join("Screenshots")).filter(|s| s.is_dir()).unwrap_or(d);
    let shots = chosen.shots.clone().filter(|s| s.is_dir()).map(inner).or_else(|| Some(dirs::document_dir()?.join("Escape from Tarkov/Screenshots")));
    Found { game: game.map(tidy), logs: logs.map(tidy), shots: shots.map(tidy), key: screenshot_key() }
}

fn screenshot_key() -> Option<String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Bind {
        key_name: String,
        #[serde(default)]
        variants: Vec<Variant>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Variant {
        #[serde(default)]
        key_code: Vec<String>,
    }
    let text = fs::read_to_string(dirs::config_dir()?.join("Battlestate Games/Escape from Tarkov/Settings/Control.ini")).ok()?;
    let control: HashMap<String, serde_json::Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let binds = control.into_values().filter_map(|v| v.as_array().cloned()).flatten().filter_map(|v| serde_json::from_value::<Bind>(v).ok());
    let keys = binds.into_iter().find(|b| b.key_name == "MakeScreenshot")?.variants.into_iter().find(|v| !v.key_code.is_empty())?.key_code;
    Some(keys.iter().map(|k| if k == "SysReq" || k == "Print" { "Print Screen" } else { k }).collect::<Vec<_>>().join(" + "))
}

// --- logi ---

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Nowe uruchomienie gry.
    Session,
    Mode(Mode),
    /// Numer postaci i numer konta.
    Profile(String, Option<u64>),
    Scene(String),
    Server { location: String, profile: String },
    Started,
    Cancelled,
    /// Gra włącza sprzątanie pamięci, gdy rajd się kończy. To jedyny ślad po końcu rajdu treningowego.
    Left,
    Over,
    Quest(String, Status),
    /// Numer handlarza, którego towar gra właśnie pobiera. Robi to tylko u tych, których masz otwartych.
    Trader(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub at: Ms,
    pub what: What,
}

/// Data na początku wpisu, np. „2026-12-21 18:03:11.482 +01:00|”, i wszystko za kreską.
fn head(line: &[u8]) -> Option<([u16; 7], Option<i64>)> {
    const SHAPE: &[u8] = b"0000-00-00 00:00:00.000";
    let start = line.get(..SHAPE.len())?;
    if !start.iter().zip(SHAPE).all(|(b, s)| if *s == b'0' { b.is_ascii_digit() } else { b == s }) {
        return None;
    }
    let n = |r: std::ops::Range<usize>| start[r].iter().fold(0, |n, b| n * 10 + (b - b'0') as u16);
    let date = [n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19), n(20..23)];
    match &line[SHAPE.len()..] {
        [b'|', ..] => Some((date, None)),
        [b' ', sign @ (b'+' | b'-'), h1, h2, b':', m1, m2, b'|', ..] if [h1, h2, m1, m2].iter().all(|b| b.is_ascii_digit()) => {
            let d = |b: &u8| (b - b'0') as i64;
            let zone = (d(h1) * 10 + d(h2)) * 60 + d(m1) * 10 + d(m2);
            Some((date, Some(if *sign == b'-' { -zone } else { zone })))
        }
        _ => None,
    }
}

/// Wartość pola z wiersza, np. „Location: bigmap,”.
fn field(line: &str, name: &str) -> String {
    let (_, rest) = line.split_once(name).unwrap_or_default();
    rest.split([',', '\'']).next().unwrap_or_default().trim().to_owned()
}

fn has_message(line: &str) -> bool {
    line.contains("Got notification | ChatMessageReceived")
}
fn message(body: &str) -> Option<serde_json::Value> {
    serde_json::from_str(&body[body.find('{')?..]).ok()
}

/// Zamienia wpis logu na zdarzenie, które obchodzi aplikację.
fn event(entry: &[u8]) -> Option<Event> {
    let (date, zone) = head(entry)?;
    let text = String::from_utf8_lossy(entry);
    let (line, body) = text.split_once('\n').unwrap_or((&text, ""));
    let after = |mark: &str| line.split_once(mark).map(|(_, rest)| rest.trim_end());
    let mut at = None;
    let what = if line.contains("|application|") {
        if let Some(rest) = after("|scene preset path:") {
            What::Scene(rest[..rest.find(".bundle")? + 7].to_owned())
        } else if let Some(rest) = after("|TRACE-NetworkGameCreate profileStatus:") {
            What::Server { location: field(rest, " Location: "), profile: field(rest, "Profileid: ") }
        } else if after("|GameStarted:").is_some() {
            What::Started
        } else if let Some(rest) = after("|PrepareSelectedProfile").or_else(|| after("|CompleteSelectedProfile")) {
            let (_, ids) = rest.split_once(" ProfileId:")?;
            let (id, account) = ids.split_once(" AccountId:").unwrap_or((ids, ""));
            What::Profile(id.to_owned(), account.parse().ok().filter(|n| *n > 0))
        } else if after("|Network game matching cancelled").is_some() {
            What::Cancelled
        } else if after("|GC mode switched to Enabled").is_some() {
            What::Left
        } else {
            What::Mode(Mode::from_log(after("|Session mode: ")?))
        }
    } else if let Some(rest) = after("|backend|---> Request") {
        let (_, id) = rest.split_once("/client/trading/api/getTraderAssort/")?;
        What::Trader(BUYERS.iter().position(|b| id.starts_with(b.0))? as u8)
    } else if line.contains("Got notification | UserMatchOver") {
        What::Over
    } else if has_message(line) {
        let all = message(body)?;
        let msg = all.get("message")?;
        // Wiadomości od handlarzy: 10 = quest przyjęty, 11 = nieudany, 12 = ukończony.
        let status = match msg.get("type")?.as_i64()? {
            10 => Status::Active,
            11 => Status::Failed,
            12 => Status::Done,
            _ => return None,
        };
        let quest = msg.get("templateId")?.as_str()?.get(..24).filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))?;
        at = msg.get("dt").and_then(|t| t.as_i64()).map(|s| s * 1000);
        What::Quest(quest.to_owned(), status)
    } else {
        return None;
    };
    Some(Event { at: at.unwrap_or_else(|| from_clock(date, zone)), what })
}

/// Jeden plik logu. Każde `read` zwraca tylko to, co doszło od ostatniego razu.
#[derive(Default)]
struct LogFile {
    pos: u64,
    /// Ostatni wpis, jeśli gra jeszcze go nie dopisała.
    rest: Vec<u8>,
}

impl LogFile {
    fn read(&mut self, file: &Path) -> io::Result<Vec<Event>> {
        let mut f = fs::File::open(file)?;
        let size = f.metadata()?.len();
        if size < self.pos {
            *self = LogFile::default();
        }
        if size == self.pos {
            return Ok(vec![]);
        }
        f.seek(SeekFrom::Start(self.pos))?;
        let mut text = std::mem::take(&mut self.rest);
        self.pos += f.take(size - self.pos).read_to_end(&mut text)? as u64;

        let mut out = Vec::new();
        let mut entry = None;
        for (i, _) in std::iter::once((0, ())).chain(memchr::memchr_iter(b'\n', &text).map(|i| (i + 1, ()))) {
            if head(&text[i..]).is_some() && let Some(from) = entry.replace(i) {
                out.extend(event(&text[from..i]));
            }
        }
        let last = &text[entry.unwrap_or(0)..];
        let done = entry.is_some() && last.iter().position(|b| *b == b'\n').is_some_and(|end| {
            !has_message(&String::from_utf8_lossy(&last[..end])) || message(&String::from_utf8_lossy(&last[end..])).is_some()
        });
        if done {
            out.extend(event(last));
        } else {
            self.rest = last.to_owned();
        }
        Ok(out)
    }
}

/// Pilnuje folderu logów. Zdarzenia oddaje w kolejności czasu.
pub struct Logs {
    dir: PathBuf,
    files: HashMap<PathBuf, LogFile>,
    current: Option<Session>,
}

impl Logs {
    pub fn new(dir: PathBuf) -> Self {
        Logs { dir, files: HashMap::new(), current: None }
    }

    fn read_current(&mut self) -> Vec<Event> {
        let Some(session) = &self.current else { return vec![] };
        let wanted = |n: &str| n.ends_with(".log") && ["application_", "push-notifications_", "backend_"].iter().any(|kind| n.contains(kind));
        let mut files: Vec<PathBuf> = fs::read_dir(&session.dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(wanted)).map(|e| e.path()).collect();
        files.sort();
        // Pliku, którego nie da się teraz otworzyć, próbujemy znowu za chwilę.
        let mut events: Vec<Event> = files.into_iter().flat_map(|f| self.files.entry(f.clone()).or_default().read(&f).unwrap_or_default()).collect();
        events.sort_by_key(|e| e.at);
        events
    }

    fn enter(&mut self, session: Session) -> Vec<Event> {
        self.files.clear();
        let mut events = vec![Event { at: session.at, what: What::Session }];
        self.current = Some(session);
        events.extend(self.read_current());
        events
    }

    /// Wszystko, co gra zapisała do tej pory.
    pub fn history(&mut self) -> Vec<Event> {
        sessions(&self.dir).into_iter().flat_map(|s| self.enter(s)).collect()
    }

    /// To, co doszło od ostatniego razu.
    pub fn poll(&mut self) -> Vec<Event> {
        let at = self.current.as_ref().map(|s| s.at);
        match sessions(&self.dir).pop() {
            Some(newest) if at.is_none_or(|at| newest.at > at) => self.enter(newest),
            _ => self.read_current(),
        }
    }
}

// --- zrzuty ekranu ---

/// Pozycja i kierunek patrzenia w stopniach: 0 = +Z, 90 = +X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub pos: At,
    pub heading: f32,
    pub at: Ms,
}

/// Gra wpisuje pozycję i kierunek w nazwę pliku: „2026-12-21[18-03]_x, y, z_qx, qy, qz, qw_6.88 (0).png”.
fn parse_shot(name: &str) -> Option<(At, f32)> {
    let (_, rest) = name.strip_suffix(").png")?.split_once("]_")?;
    let mut parts = rest.split(" (").next()?.split('_');
    let mut numbers = |n| parts.next()?.split(", ").map(|v| v.parse().ok()).collect::<Option<Vec<f32>>>().filter(|v| v.len() == n);
    let (p, q) = (numbers(3)?, numbers(4)?);
    let (fx, fz) = (2. * (q[0] * q[2] + q[3] * q[1]), 1. - 2. * (q[0] * q[0] + q[1] * q[1]));
    Some((At { x: p[0], y: Some(p[1]), z: p[2] }, fx.atan2(fz).to_degrees().rem_euclid(360.)))
}

/// Pilnuje folderu zrzutów ekranu.
pub struct Shots {
    dir: PathBuf,
    seen: HashSet<String>,
    pub found: bool,
}

/// Nowy plik. `shot` jest pusty, gdy zrzut nie pochodzi z rajdu.
pub struct NewShot {
    pub file: PathBuf,
    pub shot: Option<Shot>,
    at: Ms,
}

impl Shots {
    pub fn new(dir: PathBuf) -> Self {
        let found = dir.is_dir();
        Shots { dir, seen: HashSet::new(), found }
    }

    /// Pliki, których jeszcze nie było, od najstarszego.
    pub fn fresh(&mut self) -> Vec<NewShot> {
        let list = fs::read_dir(&self.dir);
        self.found = list.is_ok();
        let mut out = Vec::new();
        for e in list.into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".png") || self.seen.contains(&name) {
                continue;
            }
            // Skasowany w międzyczasie nie ma już czasu i odpada.
            let Ok(at) = e.metadata().and_then(|m| m.modified()).map(ms) else { continue };
            out.push(NewShot { file: e.path(), shot: parse_shot(&name).map(|(pos, heading)| Shot { pos, heading, at }), at });
            self.seen.insert(name);
        }
        out.sort_by_key(|s| s.at);
        out
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const PMC: &str = "aaaaaaaaaaaaaaaaaaaaaaaa";
    const SCAV: &str = "bbbbbbbbbbbbbbbbbbbbbbbb";
    const QUEST: &str = "0123456789abcdef01234567";

    fn stamp(at: Ms) -> String {
        let [y, mo, d, h, mi] = to_clock(at);
        format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}:{:02}.{:03}", at / 1000 % 60, at % 1000)
    }
    pub fn line(at: Ms, kind: &str, text: &str) -> String {
        format!("{}|1.0.0.0.1|Info|{kind}|{text}\r\n", stamp(at))
    }
    pub fn app(at: Ms, text: &str) -> String {
        line(at, "application", text)
    }
    fn quest_line(at: Ms, kind: i32, text: &str) -> String {
        let json = serde_json::json!({ "type": "new_message", "message": { "_id": "m", "type": kind, "dt": at / 1000, "text": text, "templateId": format!("{QUEST} description") } });
        line(at, "push-notifications", "Got notification | ChatMessageReceived") + &serde_json::to_string_pretty(&json).unwrap().replace('\n', "\r\n") + "\r\n"
    }
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tarkov-compass-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn read(text: &str) -> Vec<Event> {
        let file = dir("read").join(format!("{:?}.log", std::thread::current().id()));
        fs::write(&file, text).unwrap();
        LogFile::default().read(&file).unwrap()
    }
    const T: Ms = 1_767_605_400_000;

    #[test]
    fn rajd_i_questy_w_logach() {
        let text = app(T, "Session mode: Pve")
            + &app(T + 1, &format!("PrepareSelectedProfileLocally ProfileId:{PMC} AccountId:1"))
            + &app(T + 2, "scene preset path:maps/customs_preset.bundle rcid:x.ScenesPreset.asset")
            + &app(T + 3, &format!("TRACE-NetworkGameCreate profileStatus: 'Profileid: {SCAV}, Status: Busy, RaidMode: Online, Ip: 10.0.0.1, Port: 1, Location: bigmap, Sid: x, GameMode: deathmatch, shortId: X'"))
            + &app(T + 4, "GameStarted:59.94(11.48) real:71.19(12.04) diff:11.25")
            + &app(T + 5, "coś zupełnie innego")
            + &app(T + 6, "GC mode switched to Enabled")
            + &line(T + 7, "push-notifications", "Got notification | UserMatchOver")
            + &line(T + 7, "backend", "---> Request HTTPS, id [65]: URL: https://example.test/client/trading/api/getTraderAssort/54cb57776803fa99248b456e.")
            + &line(T + 7, "backend", "<--- Response HTTPS, id [65]: URL: https://example.test/client/trading/api/getTraderAssort/54cb57776803fa99248b456e.")
            + &quest_line(T + 8000, 12, "Zażółć")
            + &quest_line(T + 9000, 4, "sprzedaż na pchlim targu");
        let got = read(&text);
        let what: Vec<What> = got.iter().map(|e| e.what.clone()).collect();
        assert_eq!(what, [
            What::Mode(Mode::Pve), What::Profile(PMC.into(), Some(1)), What::Scene("maps/customs_preset.bundle".into()),
            What::Server { location: "bigmap".into(), profile: SCAV.into() }, What::Started, What::Left, What::Over, What::Trader(1), What::Quest(QUEST.into(), Status::Done),
        ]);
        assert_eq!(got.iter().map(|e| e.at - T).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 6, 7, 7, 8000]);
        // Ta sama chwila zapisana ze strefą czasową.
        let zoned = read("2026-01-05 12:30:00.250 +03:00|1|Info|application|GameStarted:1\r\n");
        assert_eq!(zoned[0].at, 1_767_605_400_250);
    }

    #[test]
    fn folder_wskazany_recznie() {
        let game = dir("picked");
        let logs = game.join("build").join("Logs");
        fs::create_dir_all(logs.join("log_2026.12.21_1-42-37_1.3.5.1.49322")).unwrap();
        fs::create_dir_all(game.join("Photos").join("Screenshots")).unwrap();
        // Wystarczy każdy z tych folderów, a program i tak dojdzie do właściwego.
        for picked in [game.clone(), game.join("build"), logs.clone(), logs.join("log_2026.12.21_1-42-37_1.3.5.1.49322")] {
            assert_eq!((refuse(Kind::Logs, &picked), logs_in(&picked)), (None, Some(logs.clone())));
        }
        assert_eq!(refuse(Kind::Game, &game), None);
        assert!(refuse(Kind::Game, &game.join("Photos/Screenshots")).is_some() && refuse(Kind::Logs, &game.join("Photos/Screenshots")).is_some());
        assert_eq!(refuse(Kind::Shots, &game), None);
        let found = locate(&Folders { game: Some(game.clone()), logs: None, shots: Some(game.join("Photos")) });
        assert_eq!((found.logs, found.shots), (Some(logs), Some(game.join("Photos").join("Screenshots"))));
        // Gra zainstalowana, ale jeszcze nieuruchomiona, nie ma logów.
        fs::write(game.join("Photos/EscapeFromTarkov.exe"), "").unwrap();
        assert_eq!(refuse(Kind::Game, &game.join("Photos")), None);
    }

    #[test]
    fn niedopisany_wpis_czeka_na_reszte() {
        let file = dir("half").join("push-notifications_000.log");
        let whole = quest_line(T, 10, "Zażółć gęślą jaźń").into_bytes();
        let cut = whole.windows(2).position(|w| w == "ż".as_bytes()).unwrap() + 1; // w środku litery
        fs::write(&file, &whole[..cut]).unwrap();
        let mut log = LogFile::default();
        assert_eq!(log.read(&file).unwrap(), []);
        fs::write(&file, &whole).unwrap();
        assert_eq!(log.read(&file).unwrap(), [Event { at: T, what: What::Quest(QUEST.into(), Status::Active) }]);
        assert_eq!(log.read(&file).unwrap(), []);
    }

    #[test]
    fn sesje_ida_wedlug_czasu() {
        let game = dir("sessions");
        let logs = game.join("build/Logs");
        let add = |name: &str, text: &str| {
            let d = logs.join(format!("log_2026.01.05_{name}_1.0.0.0.1"));
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(format!("2026.01.05_{name}_1.0.0.0.1 application_000.log")), text).unwrap();
            d
        };
        // Alfabetycznie „10-00” stoi przed „9-00”.
        let late = add("10-00-00", &app(T, "GameStarted:1"));
        add("9-00-00", &app(T, "Session mode: Regular"));
        fs::create_dir_all(logs.join("coś innego")).unwrap();
        let mut watch = Logs::new(logs_in(&game).unwrap());
        let names = |events: Vec<Event>| events.into_iter().map(|e| format!("{:?}", e.what)).collect::<Vec<_>>().join(" ");
        assert_eq!(names(watch.history()), "Session Mode(Regular) Session Started");
        assert_eq!(sessions(&logs)[0].at, from_clock([2026, 1, 5, 9, 0, 0, 0], None));
        assert_eq!(names(watch.poll()), "");
        fs::write(late.join("2026.01.05_10-00-00_1.0.0.0.1 application_000.log"), app(T, "GameStarted:1") + &app(T, "GC mode switched to Enabled")).unwrap();
        assert_eq!(names(watch.poll()), "Left");
        add("11-00-00", &app(T, "Session mode: Pve"));
        assert_eq!(names(watch.poll()), "Session Mode(Pve)");
        // Da się wskazać sam folder logów, a nawet jedną sesję.
        assert_eq!(logs_in(&logs), Some(logs.clone()));
        assert_eq!(logs_in(&late), Some(logs));
    }

    #[test]
    fn nazwa_zrzutu_daje_pozycje_i_kierunek() {
        for heading in [0f32, 45., 90., 180., 271.5] {
            let half = heading.to_radians() / 2.;
            let (pos, got) = parse_shot(&format!("2026-01-05[09-30]_-12.50, 3.25, 140.00_0.00000, {:.5}, 0.00000, {:.5}_6.88 (2).png", half.sin(), half.cos())).unwrap();
            assert_eq!(pos, At { x: -12.5, y: Some(3.25), z: 140. });
            assert!(((got - heading + 540.) % 360. - 180.).abs() < 0.01, "{got} zamiast {heading}");
        }
        assert!(parse_shot("2026-01-05[09-30]_1.00, 2.00, 3.00_0.00000, 0.00000, 0.00000, 1.00000 (0).png").is_some(), "starsza nazwa bez dodatkowej liczby");
        assert!(parse_shot("2026-01-05[09-30] (0).png").is_none(), "zrzut z menu");
    }

    #[test]
    fn zrzuty_przychodza_raz_i_wedlug_czasu() {
        let d = dir("shots");
        let add = |n: i32, at: Ms| {
            let f = fs::File::create(d.join(format!("2026-01-05[09-30]_{n}.00, 0.00, 0.00_0.00000, 0.00000, 0.00000, 1.00000_6.88 ({n}).png"))).unwrap();
            f.set_modified(UNIX_EPOCH + std::time::Duration::from_millis(at as u64)).unwrap();
        };
        let mut watch = Shots::new(d.clone());
        let mut xs = || watch.fresh().iter().map(|s| s.shot.map(|s| s.pos.x)).collect::<Vec<_>>();
        add(2, T + 2000);
        add(1, T + 1000);
        assert_eq!(xs(), [Some(1.), Some(2.)]);
        assert_eq!(xs(), []);
        fs::write(d.join("2026-01-05[09-31] (0).png"), "").unwrap();
        assert_eq!(xs(), [None], "zrzut z menu też się liczy, bo może być na nim lista questów");
    }

    #[test]
    fn biblioteki_steama() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Gry\"\n\t}\n}\n";
        assert_eq!(steam_libraries(vdf), [PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\Gry")]);
    }
}
