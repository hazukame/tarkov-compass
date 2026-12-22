// Pobiera dane, mapy i obrazki z tarkov.dev i trzyma ich kopię na dysku.
use crate::{app::tracker::{Mode, Profile}, data::{pack::{Pack, Raw, VERSION, build, build_charts}, raw}, game::files::{Ms, ms, now}, prices::rules::{self, Goods}};
use serde::de::DeserializeOwned;
use std::{fs, hash::{DefaultHasher, Hash, Hasher}, path::{Path, PathBuf}, sync::{Mutex, OnceLock, mpsc}, thread, time::Duration};

const HOUR: Ms = 3_600_000;
const PACK_AGE: Ms = 12 * HOUR;
const PICTURE_AGE: Ms = 7 * 24 * HOUR;
const PICTURE_FORGET: Ms = 30 * 24 * HOUR;

pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // Szyfrowanie i certyfikaty z Windowsa, więc działa też za firmowym albo antywirusowym pośrednikiem.
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        // Bez przekierowań, żeby kod TarkovTrackera nie trafił pod inny adres.
        let config = ureq::Agent::config_builder().tls_config(tls).user_agent("tarkov-compass/1.0").http_status_as_error(false).max_redirects(0).timeout_global(Some(Duration::from_secs(45)));
        config.build().into()
    })
}

/// Okna testowe rozmawiają z udawanym serwerem na tym komputerze. Zwykły program zna tylko prawdziwy adres.
pub fn server(test: &str, real: &str) -> String {
    let test = if cfg!(feature = "driver") { std::env::var(test).ok() } else { None };
    test.filter(|url| url.starts_with("http://127.0.0.1:")).unwrap_or(real.into())
}

/// Treść spod adresu. Nic, gdy serwer mówi, że takiego pliku nie ma.
fn download(url: &str) -> Result<Option<Vec<u8>>, String> {
    let mut error = String::new();
    for _ in 0..2 {
        match agent().get(url).config().max_redirects(5).build().call() {
            Ok(mut res) => match res.status().as_u16() {
                200 => match res.body_mut().with_config().limit(200 << 20).read_to_vec() {
                    Ok(body) => return Ok(Some(body)),
                    Err(e) => error = e.to_string(),
                },
                404 => return Ok(None),
                status => {
                    error = format!("error {status}");
                    if status < 500 {
                        break;
                    }
                }
            },
            Err(ureq::Error::Io(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed) => error = "no connection".into(),
            Err(ureq::Error::Timeout(_)) => error = "it took too long".into(),
            Err(e) => error = e.to_string(),
        }
    }
    let host = url.split('/').nth(2).unwrap_or(url);
    Err(format!("{host}: {error}"))
}

fn json<T: DeserializeOwned>(url: &str) -> Result<T, String> {
    let text = download(url)?.ok_or_else(|| format!("{url} is gone"))?;
    serde_json::from_slice(&text).map_err(|e| format!("{url}: {e}"))
}

/// Dane gry z tarkov.dev, osobne dla każdego trybu.
fn get<T: DeserializeOwned>(mode: Mode, name: &str) -> Result<T, String> {
    #[derive(serde::Deserialize)]
    struct Data<T> {
        data: T,
    }
    json::<Data<T>>(&format!("https://json.tarkov.dev/{}/{name}", mode.slug())).map(|d| d.data)
}

/// Numer gracza z linku do jego profilu na tarkov.dev albo podany bez linku.
pub fn player_in(text: &str) -> Option<u64> {
    let path = text.split(['?', '#']).next()?.trim().trim_end_matches('/');
    let last = if path.contains("tarkov.dev/play") { path.rsplit('/').next()? } else { path };
    last.parse().ok().filter(|n| *n > 0)
}

/// Profil gracza zapisany na tarkov.dev. Nic, gdy nikt go tam jeszcze nie otworzył w tym trybie gry.
pub fn profile(mode: Mode, player: u64) -> Result<Option<Profile>, String> {
    let place = if mode == Mode::Regular { "profile" } else { mode.slug() };
    // Pod zwykłym adresem serwer przez dobę oddaje tę samą kopię. Z inną końcówką daje to, co ma teraz.
    let url = format!("{}/{place}/{player}.json?now={}", server("TC_PLAYERS", "https://players.tarkov.dev"), now() / 1000);
    let Some(body) = download(&url)? else { return Ok(None) };
    let raw::Player { info, updated } = serde_json::from_slice(&body).map_err(|_| "this version can't read it")?;
    Ok(Some(Profile { name: info.nickname, side: info.side, xp: info.experience, at: updated }))
}

/// Opis map z wersji, która akurat działa na tarkov.dev. Nową mapę wdrażają czasem, zanim jej opis trafi do gałęzi main,
/// i od razu kasują stare obrazki. Gdy GitHub nie poda działającej wersji, bierzemy main.
fn download_charts() -> Result<Vec<raw::Group>, String> {
    #[derive(serde::Deserialize)]
    struct Live {
        sha: String,
    }
    const REPO: &str = "the-hideout/tarkov-dev";
    let from = |version: &str| json(&format!("https://raw.githubusercontent.com/{REPO}/{version}/src/data/maps.json"));
    let live: Result<Vec<Live>, _> = json(&format!("https://api.github.com/repos/{REPO}/deployments?environment=production&per_page=1"));
    let sha = live.ok().and_then(|l| l.into_iter().next()).map(|l| l.sha).filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    sha.and_then(|s| from(&s).ok()).map_or_else(|| from("main"), Ok)
}

fn write(file: &Path, body: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, body)?;
    fs::rename(tmp, file)
}

/// Odświeża stare obrazki po jednym, w swoim wątku.
fn refresh_later(url: String, file: PathBuf) {
    static QUEUE: OnceLock<Mutex<mpsc::Sender<(String, PathBuf)>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (send, todo) = mpsc::channel::<(String, PathBuf)>();
        thread::spawn(move || {
            for (url, file) in todo {
                if let Ok(Some(body)) = download(&url) {
                    let _ = write(&file, &body);
                }
            }
        });
        Mutex::new(send)
    });
    let _ = queue.lock().unwrap().send((url, file));
}

pub struct GameData {
    dir: PathBuf,
}

impl GameData {
    pub fn new(dir: PathBuf) -> Self {
        GameData { dir }
    }

    fn pack_file(&self, mode: Mode) -> PathBuf {
        self.dir.join(format!("pack-{}.json", mode.slug()))
    }

    /// Kopia z dysku wystarcza na start. Starszą niż 12 h trzeba odświeżyć w tle.
    pub fn cached(&self, mode: Mode) -> Option<Pack> {
        let pack: Pack = serde_json::from_slice(&fs::read(self.pack_file(mode)).ok()?).ok()?;
        (pack.version == VERSION).then(|| pack.index())
    }
    pub fn is_old(pack: &Pack) -> bool {
        now() - pack.at > PACK_AGE
    }

    pub fn download(&self, mode: Mode) -> Result<Pack, String> {
        // Dwa duże pliki idą obok siebie, a małe po kolei.
        let (raw, charts) = thread::scope(|s| {
            let items = s.spawn(|| get(mode, "items"));
            let maps = s.spawn(|| get(mode, "maps"));
            let (tasks, tasks_en, maps_en, traders) = (get(mode, "tasks")?, get(mode, "tasks_en")?, get(mode, "maps_en")?, get(mode, "traders")?);
            let (traders_en, items_en, charts) = (get(mode, "traders_en")?, get(mode, "items_en")?, download_charts()?);
            Ok::<_, String>((Raw { items: items.join().unwrap()?, maps: maps.join().unwrap()?, tasks, tasks_en, maps_en, traders, traders_en, items_en }, charts))
        })?;
        let pack = build(&raw, build_charts(&charts), mode.slug(), now());
        if pack.maps.is_empty() || pack.quests.is_empty() || pack.charts.is_empty() {
            return Err("tarkov.dev sent data this version can't read".into());
        }
        let _ = write(&self.pack_file(mode), &serde_json::to_vec(&pack).unwrap_or_default());
        // Skoro przedmioty już są, ceny nie muszą iść drugi raz.
        self.keep_goods(&Goods::build(&raw.items, &raw.items_en, &raw.traders, mode, now()));
        Ok(pack)
    }

    fn goods_file(&self, mode: Mode) -> PathBuf {
        self.dir.join(format!("prices-{}.json", mode.slug()))
    }
    fn keep_goods(&self, goods: &Goods) {
        let _ = write(&self.goods_file(goods.mode), &serde_json::to_vec(goods).unwrap_or_default());
    }
    pub fn cached_goods(&self, mode: Mode) -> Option<Goods> {
        let goods: Goods = serde_json::from_slice(&fs::read(self.goods_file(mode)).ok()?).ok()?;
        (goods.version == rules::VERSION).then_some(goods)
    }
    /// tarkov.dev sprawdza ceny mniej więcej co godzinę, więc częściej nie ma po co pytać.
    pub fn is_stale(at: Ms) -> bool {
        now() - at > HOUR
    }
    pub fn download_goods(&self, mode: Mode) -> Result<Goods, String> {
        let traders: raw::Many<raw::Trader> = get(mode, "traders")?;
        let goods = Goods::build(&get(mode, "items")?, &get(mode, "items_en")?, &traders, mode, now());
        if goods.items.is_empty() {
            return Err("tarkov.dev sent prices this version can't read".into());
        }
        self.keep_goods(&goods);
        Ok(goods)
    }

    fn picture_file(&self, url: &str, place: &str) -> PathBuf {
        let mut hash = DefaultHasher::new();
        (url, place).hash(&mut hash);
        self.dir.join("pictures").join(format!("{:016x}", hash.finish()))
    }

    /// Obrazek z kopii na dysku albo z tarkov.dev. Nic, gdy takiego nie ma.
    /// Nazwa pliku wynika z adresu i położenia mapy (`place`), więc gdy tarkov.dev przerysuje mapę w innych granicach,
    /// stary obrazek nie trafi pod nowe znaczniki. Kopię starszą niż tydzień odświeżamy w tle.
    pub fn picture(&self, url: &str, place: &str) -> Result<Option<Vec<u8>>, String> {
        if !["https://assets.tarkov.dev/", "https://maps.tarkov.dev/", "https://tarkov.dev/maps/interactive/"].iter().any(|start| url.starts_with(start)) {
            return Err("Not a tarkov.dev picture".into());
        }
        let file = self.picture_file(url, place);
        if let Ok(copy) = fs::read(&file) {
            if fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| now() - ms(t) > PICTURE_AGE) {
                refresh_later(url.into(), file);
            }
            return Ok(Some(copy));
        }
        let body = download(url)?;
        if let Some(body) = &body {
            let _ = write(&file, body);
        }
        Ok(body)
    }

    /// Oglądane mapy odświeżają się co tydzień, więc plik sprzed miesiąca to mapa, na którą nikt nie patrzy.
    pub fn tidy(&self) {
        for e in fs::read_dir(self.dir.join("pictures")).into_iter().flatten().flatten() {
            if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| now() - ms(t) > PICTURE_FORGET) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numer_z_linku_do_profilu() {
        let ok = ["https://tarkov.dev/players/regular/1234567", " https://tarkov.dev/players/pve/1234567/?a=1#b ", "tarkov.dev/player/1234567", "1234567"];
        assert!(ok.iter().all(|link| super::player_in(link) == Some(1_234_567)));
        let bad = ["", "0", "https://tarkov.dev/players/regular/Nick", "https://tarkov.dev/players", "https://tarkovtracker.org/profile/1234567", "https://tarkov.dev/item/1234567"];
        assert!(bad.iter().all(|link| super::player_in(link).is_none()));
    }
}
