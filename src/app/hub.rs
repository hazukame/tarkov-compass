// Praca w tle: pilnuje logów i zrzutów, pobiera dane, synchronizuje konto. Okno bierze stąd gotowy stan i od razu tu zmienia.
use crate::{app::tracker::{Core, Mode, View}, data::{download::{self, GameData}, pack::Pack, tarkovtracker}, game::{files::{Folders, Found, Logs, NewShot, Shots, What, locate}, quest_list}, prices::scanner};
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}, mpsc}, thread, time::{Duration, Instant}};
use windows::{Win32::{Foundation::{HANDLE, WAIT_OBJECT_0}, Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification}, System::Threading::WaitForSingleObject}, core::HSTRING};

const TICK: Duration = Duration::from_secs(1);
const SYNC_EVERY: Duration = Duration::from_secs(3 * 60);
/// Czekamy chwilę, żeby kilka zmian poszło jednym zapisem.
const GATHER: Duration = Duration::from_secs(4);
const RETRY: Duration = Duration::from_secs(15);
const RETRY_REFRESH: Duration = Duration::from_secs(10 * 60);
/// Co ile i ile razy zaglądamy, czy profil otwarty w przeglądarce już się zmienił. Razem trzy minuty.
const LOOK_EVERY: Duration = Duration::from_secs(10);
const LOOKS: usize = 18;

enum Job {
    Changed,
    Sync,
    SendOlder,
    Connect(String),
}

pub struct Hub {
    core: Mutex<Core>,
    pub data: GameData,
    changed: async_channel::Sender<()>,
    jobs: mpsc::Sender<Job>,
    refreshing: AtomicBool,
    /// Trwa pobieranie cen.
    pricing: AtomicBool,
    /// Foldery podane przy starcie, do testów.
    fixed: Folders,
}

impl Hub {
    /// Drugi element budzi się, gdy zmieni się stan.
    pub fn start(dir: PathBuf, fixed: Folders) -> (Arc<Hub>, async_channel::Receiver<()>) {
        let (changed, on_change) = async_channel::bounded(1);
        let (jobs, todo) = mpsc::channel();
        let hub = Arc::new(Hub { core: Mutex::new(Core::new(dir.clone())), data: GameData::new(dir.join("cache")), changed, jobs, refreshing: AtomicBool::new(false), pricing: AtomicBool::new(false), fixed });
        let (a, b, c) = (hub.clone(), hub.clone(), hub.clone());
        thread::Builder::new().name("watch".into()).spawn(move || a.watch()).unwrap();
        thread::Builder::new().name("sync".into()).spawn(move || b.sync(todo)).unwrap();
        thread::Builder::new().name("lens".into()).spawn(move || scanner::run(c)).unwrap();
        (hub, on_change)
    }

    pub fn view(&self) -> View {
        self.core.lock().unwrap().view()
    }

    /// Tylko patrzy, więc nikogo nie budzi.
    pub fn peek<R>(&self, look: impl FnOnce(&Core) -> R) -> R {
        look(&self.core.lock().unwrap())
    }

    /// Zmienia stan i daje znać oknu oraz synchronizacji. W środku nie wolno czekać na sieć ani dysk.
    pub fn act<R>(&self, change: impl FnOnce(&mut Core) -> R) -> R {
        let out = change(&mut self.core.lock().unwrap());
        let _ = self.changed.try_send(());
        let _ = self.jobs.send(Job::Changed);
        out
    }

    pub fn connect(&self, token: String) {
        self.act(|c| c.account.busy = true);
        let _ = self.jobs.send(Job::Connect(token));
    }
    pub fn send_older(&self) {
        let _ = self.jobs.send(Job::SendOlder);
    }
    pub fn flush(&self) {
        self.core.lock().unwrap().flush();
    }

    // --- konto TarkovTrackera ---

    fn sync(&self, todo: mpsc::Receiver<Job>) {
        let client = tarkovtracker::Client { core: &self.core, net: &tarkovtracker::net };
        let (mut next, mut push): (Option<Instant>, Option<Instant>) = (None, None);
        loop {
            let due = [next, push].into_iter().flatten().min().unwrap_or_else(|| Instant::now() + SYNC_EVERY);
            match todo.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(Job::Changed) => {
                    if self.core.lock().unwrap().has_news() {
                        push = Some(Instant::now() + GATHER);
                    }
                    continue;
                }
                Ok(Job::Connect(token)) => client.connect(&token),
                Ok(Job::SendOlder) => client.send(true),
                Err(mpsc::RecvTimeoutError::Timeout) if push.is_some_and(|t| t <= Instant::now()) => {
                    push = None;
                    client.send(false);
                }
                Ok(Job::Sync) | Err(mpsc::RecvTimeoutError::Timeout) => {
                    client.sync();
                    next = Some(Instant::now() + SYNC_EVERY);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let _ = self.changed.try_send(());
        }
    }

    // --- logi, zrzuty i dane ---

    fn watch(self: Arc<Self>) {
        self.data.tidy();
        loop {
            self.watch_folders();
        }
    }

    fn folders(&self) -> Folders {
        let chosen = self.core.lock().unwrap().saved.data.settings.folders.clone();
        Folders { game: self.fixed.game.clone().or(chosen.game), logs: self.fixed.logs.clone().or(chosen.logs), shots: self.fixed.shots.clone().or(chosen.shots) }
    }

    /// Czyta wszystko od początku, a potem to, co dochodzi. Wraca, gdy trzeba czytać z innych folderów.
    fn watch_folders(self: &Arc<Self>) {
        let folders = self.folders();
        let found: Found = locate(&folders);
        let (mut logs, mut shots) = (found.logs.clone().map(Logs::new), found.shots.clone().map(Shots::new));
        self.act(|c| {
            c.forget();
            c.found = found.clone();
            c.shots_found = shots.as_ref().is_some_and(|s| s.found);
        });
        let events = logs.as_mut().map(Logs::history).unwrap_or_default();
        // Bez listy map nie da się rozpoznać rajdu, więc najpierw dane, potem historia.
        let mode = events.iter().rev().find_map(|e| if let What::Mode(m) = e.what { Some(m) } else { None }).unwrap_or_default();
        while !self.load(mode) {
            for _ in 0..RETRY.as_secs() {
                thread::sleep(TICK);
                if self.folders() != folders {
                    return;
                }
            }
        }
        let old = shots.as_mut().map(Shots::fresh).unwrap_or_default();
        self.act(|c| {
            c.on_log(events);
            c.on_old_shots(old.into_iter().filter_map(|s| s.shot).collect());
            c.live = true;
        });
        let _ = self.jobs.send(Job::Sync);
        self.read_own_profile();

        let mut bell = Bell::new(found.shots.as_deref());
        let mut refreshed = Instant::now() - RETRY_REFRESH;
        for tick in 1u64.. {
            let rang = bell.wait(TICK);
            if self.folders() != folders {
                return;
            }
            if !rang {
                if let Some(events) = logs.as_mut().map(Logs::poll).filter(|e| !e.is_empty()) {
                    let mode = self.act(|c| {
                        c.on_log(events);
                        c.mode
                    });
                    let other = self.core.lock().unwrap().pack.as_ref().is_some_and(|p| p.mode != mode.slug());
                    if other && self.load(mode) {
                        let _ = self.jobs.send(Job::Sync);
                        self.read_own_profile();
                    }
                }
                self.flush();
            }
            // Windows zwykle zgłasza nowy plik od razu. Co 2 s i tak sprawdzamy sami, gdyby zgłoszenie przepadło.
            if let Some(shots) = shots.as_mut().filter(|_| rang || tick % 2 == 0) {
                let (before, fresh) = (shots.found, shots.fresh());
                if !fresh.is_empty() || shots.found != before {
                    self.act(|c| {
                        c.shots_found = shots.found;
                        fresh.iter().filter_map(|s| s.shot).for_each(|s| c.on_shot(s));
                    });
                    fresh.into_iter().for_each(|s| self.scan(s));
                }
                if bell.handle.is_none() && shots.found {
                    bell = Bell::new(found.shots.as_deref());
                }
            }
            // Gra bywa zainstalowana albo uruchomiona po raz pierwszy już po starcie aplikacji.
            if logs.is_none() && tick % 10 == 0 && locate(&folders).logs.is_some() {
                return;
            }
            let old = self.core.lock().unwrap().pack.as_ref().is_some_and(|p| GameData::is_old(p));
            if old && refreshed.elapsed() >= RETRY_REFRESH {
                refreshed = Instant::now();
                self.refresh();
                self.read_own_profile();
            }
        }
    }

    fn set_pack(&self, pack: Pack) {
        self.act(|c| {
            c.data_error = None;
            c.pack = Some(Arc::new(pack));
        });
    }

    /// Kopia z dysku, a gdy jej nie ma, to z sieci. Na nic innego i tak nie ma co wtedy czekać.
    fn load(&self, mode: Mode) -> bool {
        match self.data.cached(mode).map_or_else(|| self.data.download(mode), Ok) {
            Ok(pack) => self.set_pack(pack),
            Err(e) => {
                self.act(|c| c.data_error = Some(e));
                return false;
            }
        }
        true
    }

    fn refresh(self: &Arc<Self>) {
        if self.refreshing.swap(true, Relaxed) {
            return;
        }
        let hub = self.clone();
        thread::spawn(move || {
            let mode = hub.core.lock().unwrap().mode;
            let pack = hub.data.download(mode);
            let still = hub.core.lock().unwrap().mode == mode;
            if let Some(pack) = pack.ok().filter(|_| still) {
                hub.set_pack(pack);
            }
            hub.refreshing.store(false, Relaxed);
        });
    }

    /// Czyta z tarkov.dev profil gracza o tym numerze. Gdy właśnie otwiera się tam w przeglądarce (`opened`), zagląda, aż się zmieni.
    pub fn read_profile(self: &Arc<Self>, player: u64, opened: bool) {
        let (hub, (no, mode)) = (self.clone(), self.act(|c| c.start_reading(opened)));
        thread::spawn(move || {
            for _ in 0..if opened { LOOKS } else { 1 } {
                if opened {
                    thread::sleep(LOOK_EVERY);
                }
                let got = download::profile(mode, player);
                if hub.act(|c| c.on_profile(no, mode, player, got)) {
                    return;
                }
            }
            hub.act(|c| c.stop_reading(no));
        });
    }
    fn read_own_profile(self: &Arc<Self>) {
        if let Some(player) = self.peek(|c| c.saved.data.settings.player) {
            self.read_profile(player, false);
        }
    }

    /// Ceny są teraz potrzebne. Najpierw bierze kopię z dysku, a starszą niż godzina odświeża w tle.
    pub fn want_goods(self: &Arc<Self>) {
        let (mode, at) = {
            let core = self.core.lock().unwrap();
            (core.mode, core.goods.as_ref().filter(|g| g.mode == core.mode).map(|g| g.at))
        };
        if at.is_some_and(|at| !GameData::is_stale(at)) || self.pricing.swap(true, Relaxed) {
            return;
        }
        let hub = self.clone();
        thread::spawn(move || {
            let copy = if at.is_none() { hub.data.cached_goods(mode) } else { None };
            let fresh = copy.map_or_else(|| hub.data.download_goods(mode), Ok);
            let failed = fresh.is_err();
            hub.act(|c| match fresh {
                Ok(goods) if c.mode == mode => (c.goods, c.goods_error) = (Some(Arc::new(goods)), None),
                Ok(_) => {}
                Err(e) => c.goods_error = Some(e),
            });
            if failed {
                thread::sleep(if at.is_none() { RETRY } else { RETRY_REFRESH });
            }
            hub.pricing.store(false, Relaxed);
            // Otwarta zakładka z cenami sprawdzi teraz, czy trzeba pobrać jeszcze raz.
            let _ = hub.changed.try_send(());
        });
    }

    /// Szuka na nowym zrzucie listy questów, jeśli o to poprosisz.
    fn scan(self: &Arc<Self>, shot: NewShot) {
        let Some((pack, side)) = self.act(|c| {
            c.scan.as_mut()?.busy = true;
            Some((c.pack.clone()?, c.side().map(str::to_owned)))
        }) else { return };
        let hub = self.clone();
        thread::spawn(move || {
            let result = quest_list::read(&shot.file, &pack, side.as_deref());
            hub.act(|c| {
                let Some(scan) = &mut c.scan else { return };
                scan.busy = false;
                match result {
                    Ok(found) => {
                        scan.shots += 1;
                        scan.error = None;
                        for f in found {
                            if !scan.found.iter().any(|old| old.ids == f.ids) {
                                scan.found.push(f);
                            }
                        }
                    }
                    Err(text) => scan.error = Some(text),
                }
            });
        });
    }
}

/// Budzik Windowsa na nowy plik w folderze.
struct Bell {
    handle: Option<HANDLE>,
}
impl Bell {
    fn new(dir: Option<&Path>) -> Bell {
        Bell { handle: dir.and_then(|d| unsafe { FindFirstChangeNotificationW(&HSTRING::from(d), false, FILE_NOTIFY_CHANGE_FILE_NAME).ok() }) }
    }
    /// Czy doszedł plik. Bez folderu po prostu czeka.
    fn wait(&self, time: Duration) -> bool {
        let Some(handle) = self.handle else {
            thread::sleep(time);
            return false;
        };
        let rang = unsafe { WaitForSingleObject(handle, time.as_millis() as u32) } == WAIT_OBJECT_0;
        if rang && unsafe { FindNextChangeNotification(handle) }.is_err() {
            thread::sleep(time);
        }
        rang
    }
}
impl Drop for Bell {
    fn drop(&mut self) {
        if let Some(handle) = self.handle {
            let _ = unsafe { FindCloseChangeNotification(handle) };
        }
    }
}
