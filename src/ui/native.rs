// To, czego GPUI nie umie, a Windows tak.
use crate::game::files::{now, to_clock};
use gpui_kit::{App, Bounds, CursorStyle, DisplayId, Pixels, Point, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{fs, hash::{DefaultHasher, Hash, Hasher}, io::Write, mem::transmute, panic, path::{Path, PathBuf}, sync::atomic::{AtomicIsize, Ordering::Relaxed}, thread};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::Threading::CreateMutexW, UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*}}, core::{HSTRING, w}};

/// „1.0”, a nie „1.0.0”, jak chce Rust.
pub fn version() -> &'static str {
    let full = env!("CARGO_PKG_VERSION");
    full.strip_suffix(".0").unwrap_or(full)
}

fn handle(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as _)),
        _ => None,
    }
}

/// Drugie uruchomienie pokazuje okno, które już działa. Dwa naraz nadpisywałyby sobie postępy.
pub fn already_running(data: &Path) -> bool {
    let mut hash = DefaultHasher::new();
    data.to_string_lossy().to_lowercase().hash(&mut hash);
    unsafe {
        // Uchwyt ma żyć tak długo jak program, więc nikt go nie zamyka.
        let lock = CreateMutexW(None, false, &HSTRING::from(format!("TarkovCompass-{:x}", hash.finish())));
        if lock.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if cfg!(feature = "driver") {
            return true;
        }
        if let Ok(hwnd) = FindWindowW(w!("Zed::Window"), w!("Tarkov Compass")) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
    true
}

/// Okno ma stanąć tam, gdzie ostatnio, o ile ten monitor nadal jest. GPUI trzeba powiedzieć, który to.
pub fn place(saved: Option<[f32; 4]>, cx: &App) -> Option<(Bounds<Pixels>, DisplayId)> {
    let [x, y, w, h] = saved?;
    let place = Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    cx.displays().iter().find(|d| d.bounds().contains(&place.center())).map(|d| (place, d.id()))
}

/// Program bez konsoli znikałby bez słowa. Zostawia plik, który można wysłać komuś, kto to naprawi.
pub fn note_crashes(dir: PathBuf) {
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |crash| {
        usual(crash);
        let ([year, month, day, h, m], file) = (to_clock(now()), dir.join("crash.log"));
        let text = format!("{year}-{month:02}-{day:02} {h:02}:{m:02}, Tarkov Compass {}\n{crash}\n\n", version());
        let _ = fs::create_dir_all(&dir);
        let _ = fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut f| f.write_all(text.as_bytes()));
        if !cfg!(feature = "driver") && thread::current().name() == Some("main") {
            let text = HSTRING::from(format!("Tarkov Compass has stopped working. Your progress is saved.\n\nDetails: {}", file.display()));
            // W osobnym wątku, bo komunikat przekazywałby zdarzenia oknom programu, który właśnie padł.
            let _ = thread::spawn(move || unsafe { MessageBoxW(None, &text, w!("Tarkov Compass"), MB_ICONERROR | MB_SETFOREGROUND) }).join();
        }
    }));
}

// --- minimapa ---

/// Bok minimapy przy skali 100%: na początek i najmniejszy. Największy to pół wysokości ekranu, bo od całej mapy jest duże okno.
const USUAL: i32 = 300;
const LEAST: f32 = 180.;

/// Monitor, na którym leży ten punkt, bez paska zadań. Bez punktu chodzi o główny.
fn screen(at: Option<POINT>) -> Option<RECT> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let other = if at.is_some() { MONITOR_DEFAULTTONULL } else { MONITOR_DEFAULTTOPRIMARY };
    unsafe { GetMonitorInfoW(MonitorFromPoint(at.unwrap_or_default(), other), &mut info) }.as_bool().then_some(info.rcWork)
}
fn most([x, y, w, h]: [i32; 4]) -> Option<i32> {
    screen(Some(POINT { x: x + w / 2, y: y + h / 2 })).map(|s| (s.bottom - s.top) / 2)
}

/// Uchwyt minimapy. Po jej zamknięciu nie wskazuje już żadnego okna.
static MINIMAP: AtomicIsize = AtomicIsize::new(0);
/// Zwykła obsługa okien z GPUI, ta sama dla każdego.
static USUAL_PROC: AtomicIsize = AtomicIsize::new(0);
/// Kliknięcie w minimapę nie zabiera grze fokusu.
unsafe extern "system" fn calm(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { CallWindowProcW(transmute::<isize, WNDPROC>(USUAL_PROC.load(Relaxed)), hwnd, message, w, l) }
}

/// Robi z okna minimapę: gołą ramkę nad wszystkim, która nie bierze fokusu.
/// Staje tam, gdzie ostatnio, a na początku przy lewym brzegu. Nad tym miejscem gra pokazuje zdrowie, a po prawej wyjścia i łup.
pub fn float(window: &Window, saved: Option<[f32; 4]>, cx: &App) {
    let Some(hwnd) = handle(window) else { return };
    MINIMAP.store(hwnd.0 as isize, Relaxed);
    // GPUI przyjmuje zmiany tylko wtedy, gdy nikt akurat nie trzyma okna.
    cx.spawn(async move |_| unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPSIBLINGS).0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize);
        USUAL_PROC.store(SetWindowLongPtrW(hwnd, GWLP_WNDPROC, calm as *const () as isize), Relaxed);
        if cfg!(feature = "driver") {
            return;
        }
        // GPUI nie ustawia miejsca okna, które powstało ukryte: miałoby domyślny rozmiar Windowsa, czyli prawie cały ekran.
        let put = |[x, y, w, h]: [i32; 4], show| { let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED | show); };
        let home = screen(None).unwrap_or_default();
        let saved = saved.map(|p| p.map(|n| n as i32)).filter(|p| most(*p).is_some_and(|most| p[2].max(p[3]) <= most));
        // Skala zależy od monitora, więc okno musi się na nim znaleźć, zanim dostanie rozmiar.
        let [x, y, ..] = saved.unwrap_or([home.left, home.top, 1, 1]);
        put([x, y, 1, 1], Default::default());
        let [side, gap] = [USUAL, 16].map(|n| n * GetDpiForWindow(hwnd) as i32 / 96);
        let place = saved.unwrap_or([home.left + gap, home.top + (home.bottom - home.top) / 5, side, side]);
        put(place, SWP_SHOWWINDOW);
        put(place, Default::default());
    }).detach();
    #[cfg(feature = "driver")]
    aside(window, [USUAL, USUAL], cx);
}

/// Przyciski minimapy widać tylko pod myszą. Okno testowe stoi poza ekranem, więc myszy nigdy nad nim nie ma.
pub fn hovered(window: &Window) -> bool {
    window.is_window_hovered() || cfg!(feature = "driver")
}

/// Gdzie stoi minimapa, w pikselach ekranu: x, y, szerokość, wysokość.
pub fn spot(window: &Window) -> Option<[i32; 4]> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(handle(window)?, &mut r) }.ok()?;
    Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
}

/// Czy minimapa zasłania ten kawałek ekranu: x, y, szerokość, wysokość.
pub fn covered([x, y, w, h]: [i32; 4]) -> bool {
    let (mut mini, area) = (RECT::default(), RECT { left: x, top: y, right: x + w, bottom: y + h });
    unsafe { GetWindowRect(HWND(MINIMAP.load(Relaxed) as _), &mut mini).is_ok() && IntersectRect(&mut RECT::default(), &mini, &area).as_bool() }
}

/// Minimapa złapana myszą, cała albo za krawędź. Przesuwanie z Windowsa wymaga belki i zabiera grze fokus.
#[derive(Clone, Copy)]
pub struct Grip {
    /// Która krawędź: lewa i górna to -1, prawa i dolna to 1, a 0 żadna.
    side: [i32; 2],
    /// Złapany punkt, liczony od tej krawędzi.
    at: [f32; 2],
}
impl Grip {
    pub fn new(window: &Window, at: Point<Pixels>) -> Grip {
        let size = window.viewport_size();
        let (at, size) = ([at.x, at.y].map(f32::from), [size.width, size.height].map(f32::from));
        let near = |band: f32| [0, 1].map(|i| if at[i] < band { -1 } else if at[i] > size[i] - band { 1 } else { 0 });
        // Za róg łapie się łatwiej niż za samą krawędź.
        let side = if near(6.) == [0, 0] { [0, 0] } else { near(16.) };
        Grip { side, at: [0, 1].map(|i| if side[i] > 0 { at[i] - size[i] } else { at[i] }) }
    }
    pub fn cursor(self) -> Option<CursorStyle> {
        match self.side {
            [0, 0] => None,
            [0, _] => Some(CursorStyle::ResizeUpDown),
            [_, 0] => Some(CursorStyle::ResizeLeftRight),
            [x, y] if x == y => Some(CursorStyle::ResizeUpLeftDownRight),
            _ => Some(CursorStyle::ResizeUpRightDownLeft),
        }
    }
    /// Okno idzie za myszą tak, żeby trzymała ten sam punkt.
    pub fn pull(self, window: &Window, to: Point<Pixels>, cx: &App) {
        let (Some(hwnd), Some([x, y, w, h])) = (handle(window), spot(window)) else { return };
        let scale = window.scale_factor();
        let whole = |n: f32| (n * scale).round() as i32;
        let (at, to, least) = (self.at.map(whole), [to.x, to.y].map(|n| whole(n.into())), whole(LEAST));
        let limits = [least, most([x, y, w, h]).unwrap_or(w.max(h)).max(least)];
        let along = |i: usize, now: [i32; 2]| if self.side[i] == 0 && self.side != [0, 0] { now } else { pulled(now, self.side[i], at[i], to[i], limits) };
        let ([x, w], [y, h]) = (along(0, [x, w]), along(1, [y, h]));
        cx.spawn(async move |_| { let _ = unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) }; }).detach();
    }
}
/// Nowy początek i długość okna na jednej osi, gdy punkt `at`, liczony od krawędzi `side`, ma trafić pod mysz w `to`.
fn pulled([start, long]: [i32; 2], side: i32, at: i32, to: i32, [least, most]: [i32; 2]) -> [i32; 2] {
    match side {
        0 => [start + to - at, long],
        1 => [start, (to - at).clamp(least, most)],
        _ => {
            let new = (long - to + at).clamp(least, most);
            [start + long - new, new]
        }
    }
}

#[cfg(feature = "driver")]
pub fn test_size(usual: [i32; 2]) -> [i32; 2] {
    let wanted = std::env::var("TC_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])));
    wanted.unwrap_or(usual)
}

/// Okna testowe powstają ukryte i pokazują się dopiero poza ekranem, bez fokusu i bez przycisku na pasku zadań.
/// GPUI przeniosłoby je na główny monitor, a jego `resize` i ShowWindow zabierają fokus.
/// TC_DPI=144 udaje monitor ze skalą 150%.
#[cfg(feature = "driver")]
pub fn aside(window: &Window, [w, h]: [i32; 2], cx: &App) {
    let Some(hwnd) = handle(window) else { return };
    let dpi = std::env::var("TC_DPI").ok().and_then(|d| d.parse().ok()).unwrap_or(96);
    // GPUI przyjmuje nowy rozmiar tylko wtedy, gdy nikt akurat nie trzyma okna.
    cx.spawn(async move |_| unsafe {
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        let (mut outer, mut inner) = Default::default();
        let _ = GetWindowRect(hwnd, &mut outer);
        let _ = GetClientRect(hwnd, &mut inner);
        let (w, h) = (w * dpi / 96 + outer.right - outer.left - inner.right, h * dpi / 96 + outer.bottom - outer.top - inner.bottom);
        if dpi != 96 {
            let to = RECT { left: -8000, top: 100, right: w - 8000, bottom: h + 100 };
            SendMessageW(hwnd, WM_DPICHANGED, Some(WPARAM((dpi << 16 | dpi) as usize)), Some(LPARAM(&raw const to as isize)));
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_APPWINDOW.0 as isize) | WS_EX_TOOLWINDOW.0 as isize);
        let _ = SetWindowPos(hwnd, None, -8000, 100, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
    }).detach();
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_minimap_follows_the_mouse_within_limits() {
        let pull = |side, at, to| super::pulled([100, 300], side, at, to, [180, 500]);
        assert_eq!([pull(0, 40, 55), pull(0, 40, 40)], [[115, 300], [100, 300]]);
        // Za prawą krawędź, 3 piksele od niej.
        assert_eq!([pull(1, -3, 347), pull(1, -3, 20), pull(1, -3, 900)], [[100, 350], [100, 180], [100, 500]]);
        // Za lewą krawędź: prawa stoi w miejscu.
        assert_eq!([pull(-1, 3, -47), pull(-1, 3, 290), pull(-1, 3, -900)], [[50, 350], [220, 180], [-100, 500]]);
    }

    #[test]
    fn a_crash_leaves_a_note() {
        let dir = std::env::temp_dir().join(format!("compass-crash-{}", std::process::id()));
        super::note_crashes(dir.clone());
        let _ = std::thread::spawn(|| panic!("a broken thing")).join();
        let _ = std::panic::take_hook();
        let note = std::fs::read_to_string(dir.join("crash.log")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(["Tarkov Compass 1.", "native.rs", "a broken thing"].iter().all(|part| note.contains(part)), "{note}");
    }
}
