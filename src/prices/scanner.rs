// Skaner cen. Gdy najedziesz w grze na rzecz albo staniesz przed nią, czyta jej nazwę z ekranu i dokleja do niej kartę z ceną.
// Widzi tylko obraz, tak jak program do nagrywania. Nie zagląda do gry, nic w niej nie klika i nie zapisuje żadnego obrazu.
use crate::{app::hub::Hub, game::text::{Picture, Reader, join_rows}, prices::{card::{Card, Row, Tone, paint}, finder, rules::{Access, Goods, Names, Sale, Worth, roubles, thousands, worth}}, ui::native};
use std::{collections::VecDeque, sync::Arc, thread, time::{Duration, Instant}};

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
/// Tak często patrzymy, czy gra jest na wierzchu.
const AWAY: Duration = ms(400);
/// Tyle kursor ma stać w miejscu, zanim warto patrzeć. Gra i tak pokazuje nazwę dopiero po chwili.
const STILL: Duration = ms(50);
/// Ramkę z nazwą gra pokazuje zaraz po najechaniu. Potem wystarczy zaglądać rzadziej.
const SOON: Duration = ms(1500);
/// Pasek handlarzy zmienia się rzadko.
const TRADERS: Duration = ms(1000);
const KEEP: usize = 24;

/// Które punkty napisu są jasne. Po nich widać, że to wciąż ten sam napis, bez czytania go od nowa.
#[derive(PartialEq)]
struct Ink {
    w: usize,
    dots: Vec<bool>,
}
impl Ink {
    fn of(p: &Picture, [x, y, w, h]: [usize; 4]) -> Ink {
        Ink { w, dots: (y..y + h).flat_map(|py| (x..x + w).map(move |px| (px, py))).map(|(px, py)| p.light(px, py) > 110).collect() }
    }
    fn is(&self, other: &Ink, slack: usize) -> bool {
        self.w == other.w && self.dots.len() == other.dots.len() && self.dots.iter().zip(&other.dots).filter(|(a, b)| a != b).count() <= slack
    }
}

/// Zamienia nazwę na obrazie na przedmioty z listy cen.
#[derive(Default)]
struct Eyes {
    reader: Option<Reader>,
    names: Names,
    /// Ostatnio odczytane napisy. Pusta lista to napis, który nie jest nazwą przedmiotu.
    seen: VecDeque<(bool, Ink, Vec<u16>)>,
}

impl Eyes {
    fn learn(&mut self, goods: &Goods) {
        self.names = Names::new(goods);
        self.seen.clear();
    }
    /// `short` to krótka nazwa z pola pod dłonią, a nie pełna z ramki przy kursorze.
    fn read(&mut self, p: &Picture, area: [usize; 4], short: bool, s: f32) -> Vec<u16> {
        let ink = Ink::of(p, area);
        // Pod napisem na ziemi lekko prześwituje tło, więc pojedyncze punkty mogą się różnić.
        let slack = if short { 2 } else { 0 };
        if let Some((_, _, found)) = self.seen.iter().find(|(kind, old, _)| *kind == short && old.is(&ink, slack)) {
            return found.clone();
        }
        // Powiększenia sprawdzone na obrazach z gry. Drugie próbujemy tylko wtedy, gdy po pierwszym nazwa nie zgadza się co do litery.
        let tries = if short { [4, 3] } else if s > 1.6 { [2, 3] } else { [3, 2] };
        let mut best: Option<(usize, Vec<u16>)> = None;
        for times in tries {
            let lines = self.lines(p, area, times, if short { 2 } else { 1 });
            let next = if short { self.names.short(&lines) } else { self.names.long(&lines.join(" ")) };
            if next.as_ref().is_some_and(|(far, _)| best.as_ref().is_none_or(|b| *far < b.0)) {
                best = next;
            }
            if best.as_ref().is_some_and(|b| b.0 == 0) {
                break;
            }
        }
        let found = best.map(|b| b.1).unwrap_or_default();
        self.seen.push_front((short, ink, found.clone()));
        self.seen.truncate(KEEP);
        found
    }
    fn lines(&self, p: &Picture, area: [usize; 4], times: usize, copies: usize) -> Vec<String> {
        let words = self.reader.as_ref().and_then(|r| r.picture(&p.page(area, times, copies)).ok());
        join_rows(words.unwrap_or_default())
    }
    fn level(&self, p: &Picture, left: f32, s: f32, seen: impl Fn([usize; 4]) -> bool) -> Option<u8> {
        let [line, plate] = finder::levels(left, s);
        let read = |area, times, copies| seen(area).then(|| self.lines(p, area, times, copies))?.iter().find_map(|l| finder::number(l));
        read(line, 3, 2).or_else(|| read(plate, 4, 3))
    }
}

/// Co napisać na karcie. `found` to przedmioty o tej nazwie, zwykle jeden, a `quest` to quest, do którego będą potrzebne.
/// W rajdzie pytanie brzmi, czy brać. W schowku wystarczy, u kogo sprzedać. Dopóki nie wiemy, kogo masz odblokowanego (`known`), karta to mówi.
fn tell(goods: &Goods, found: &[u16], me: &Access, known: bool, raid: bool, quest: Option<String>) -> Vec<Row> {
    let quiet = |text: &str| vec![(text.to_owned(), Tone::Quiet)];
    let mut all: Vec<_> = found.iter().filter_map(|i| goods.items.get(*i as usize)).map(|g| (goods.best(g, me), g)).collect();
    let price = |sale: Option<Sale>| sale.map_or(0, |s| s.price);
    all.sort_by_key(|(sale, _)| price(*sale));
    let (Some(&(sale, good)), Some(&(top, _))) = (all.first(), all.last()) else { return vec![] };
    // Kilka rzeczy o tej samej nazwie, na przykład klucze „Safe”, bywa wartych zupełnie co innego.
    let alike = price(top) as f32 <= price(sale) as f32 * 1.25;
    let mut rows = vec![match sale.filter(|_| alike) {
        Some(sale) => vec![(roubles(sale.price), Tone::Price), (sale.place().into(), Tone::Quiet)],
        None if price(top) > 0 => vec![(format!("{} to {}", thousands(price(sale)), roubles(price(top))), Tone::Price)],
        None if all.iter().any(|(_, g)| !goods.sales(g, me).is_empty()) => quiet("None of your traders buys it"),
        None => quiet("Can't be sold"),
    }];

    let marks = goods.marks(me);
    // Stos nabojów zajmuje jedną kratkę, więc liczy się cały.
    let mut verdicts = all.iter().map(|(sale, g)| worth(price(*sale) * g.stack as u32, g.slots, marks));
    let first = verdicts.next().filter(|first| raid && price(top) > 0 && verdicts.all(|v| v == *first));
    let mut second: Row = vec![];
    if let Some(quest) = quest {
        // Rzeczy do questa i tak nie sprzedasz, więc cena za kratkę nie ma już znaczenia.
        second.push((format!("{} {quest}", if all.len() == 1 { "Keep for" } else { "May be needed for" }), Tone::Good));
    } else {
        second.extend(first.map(|w| (w.words().to_owned(), match w {
            Worth::Take => Tone::Good,
            Worth::Maybe => Tone::Light,
            Worth::Leave => Tone::Quiet,
        })));
        if !alike && second.is_empty() {
            second = quiet("Several items share this name");
        } else if let Some(sale) = sale.filter(|_| alike) {
            second.extend(good.each(sale.price).map(|each| (each, Tone::Quiet)));
        }
    }
    rows.extend((!second.is_empty()).then_some(second));
    rows.extend((alike && good.plates).then(|| quiet("Plates not counted")));
    rows.extend((!known).then(|| quiet("Open Traders once to get your prices")));
    rows
}

/// Gdzie postawić kartę: na ramce z gry, wspólną krawędzią. Gdy nad nią nie ma miejsca, to obok niej.
/// Wszystko w punktach ekranu jako x, y, szerokość, wysokość.
fn beside(spot: [i32; 4], [w, h]: [i32; 2], screen: [i32; 4]) -> [i32; 2] {
    let [x, y, sw, _] = spot;
    let right = screen[0] + screen[2];
    if y - (h - 1) >= screen[1] {
        [x.min(right - w).max(screen[0]), y - (h - 1)]
    } else if x + sw - 1 + w <= right {
        [x + sw - 1, y]
    } else {
        [x - (w - 1), y]
    }
}

/// Karta, którą teraz widać.
struct Shown {
    ink: Ink,
    /// Gdzie był wtedy kursor i gdzie na ekranie stała ramka z nazwą, razem z krawędziami. Bez niej karta jest pod dłonią.
    at: [i32; 2],
    spot: Option<[i32; 4]>,
    corner: [i32; 2],
}

struct Lens {
    hub: Arc<Hub>,
    card: Card,
    eyes: Eyes,
    screen: screen::Screen,
    goods: Option<Arc<Goods>>,
    raid: bool,
    shown: Option<Shown>,
    /// Ostatnie miejsce kursora i odkąd w nim stoi.
    cursor: ([i32; 2], Instant),
    asked: Option<Instant>,
    /// Lojalność z poprzedniego odczytu paska handlarzy i poziom z obrazem, z którego pochodzi.
    traders: Option<[u8; 9]>,
    level: Option<(Ink, Option<u8>)>,
    looked: Instant,
    /// Ostatnia kopia ekranu przy kursorze.
    copied: Instant,
}

/// Osobny wątek na cały czas pracy programu.
pub fn run(hub: Arc<Hub>) {
    let Some(card) = Card::new() else { return };
    let now = Instant::now();
    let mut lens = Lens { hub, card, eyes: Eyes::default(), screen: Default::default(), goods: None, raid: false, shown: None, cursor: ([0, 0], now), asked: None, traders: None, level: None, looked: now, copied: now };
    loop {
        lens.card.pump();
        let wait = lens.step();
        thread::sleep(wait);
    }
}

impl Lens {
    fn hide(&mut self) {
        self.shown = None;
        self.card.hide();
    }

    /// Jedno spojrzenie. Zwraca, ile odczekać do następnego.
    fn step(&mut self) -> Duration {
        let (off, on_ground, raid, goods) = self.hub.peek(|c| (c.saved.data.settings.prices_off, !c.saved.data.settings.ground_off, c.maybe_raid(), c.goods()));
        let Some(area) = (!off).then(|| self.screen.game()).flatten() else {
            self.hide();
            self.traders = None;
            return AWAY;
        };
        self.raid = raid;
        if self.asked.is_none_or(|t| t.elapsed() > ms(5000)) {
            self.asked = Some(Instant::now());
            self.hub.want_goods();
        }
        if self.eyes.reader.is_none() {
            self.eyes.reader = Reader::new().ok().flatten();
            let missing = self.eyes.reader.is_none();
            self.hub.act(|c| c.no_reader = missing);
            if missing {
                return ms(10_000);
            }
        }
        // Interfejs gry rośnie razem z ekranem, a na szerokim stoi na środku.
        let s = (area[2] as f32 / 1920.).min(area[3] as f32 / 1080.);
        let (at, visible) = self.screen.cursor();
        // Bez logów gry nie wiadomo, czy to rajd, ale ekran handlarzy i tak ma kursor.
        if (visible || !raid) && self.looked.elapsed() >= TRADERS {
            self.looked = Instant::now();
            self.see_traders(area, s);
        }
        let Some(goods) = goods else {
            self.hide();
            return AWAY;
        };
        if self.goods.as_ref().is_none_or(|g| !Arc::ptr_eq(g, &goods)) {
            self.eyes.learn(&goods);
            self.goods = Some(goods);
        }

        let middle = [area[0] + area[2] / 2, area[1] + area[3] / 2];
        if !visible {
            if on_ground && self.at_hand(middle, area, s) {
                return ms(70);
            }
            // W czasie rajdu kursor jest ukryty i stoi na środku. Gdyby gra rysowała własny, to ukryty będzie też w ekwipunku, ale nie na środku.
            if at[0].abs_diff(middle[0]).max(at[1].abs_diff(middle[1])) as f32 <= 20. * s {
                self.hide();
                return ms(140);
            }
        }
        self.at_cursor(at, area, s)
    }

    /// Ekwipunek i schowek: ramka z pełną nazwą obok kursora.
    fn at_cursor(&mut self, at: [i32; 2], area: [i32; 4], s: f32) -> Duration {
        let moved = at != self.cursor.0;
        if moved {
            self.cursor = (at, Instant::now());
        }
        if self.shown.as_ref().is_some_and(|now| now.spot.is_none()) {
            self.hide();
        }
        if let Some(now) = &self.shown {
            // Ramka z gry chodzi za kursorem, więc karta razem z nią. Dalej niż pół kratki zaczyna się już inna rzecz.
            let by = [at[0] - now.at[0], at[1] - now.at[1]];
            if by[0].abs().max(by[1].abs()) as f32 > 30. * s {
                self.hide();
            } else if moved {
                self.card.place([now.corner[0] + by[0], now.corner[1] + by[1]]);
                return ms(12);
            }
        }
        // Obraz gry spóźnia się za kursorem o klatkę lub dwie, więc w ruchu nie ma czego sprawdzać.
        let still = self.cursor.1.elapsed();
        if still < STILL {
            return ms(16);
        }
        // Skoro od dłuższej chwili nic tu nie ma, obraz sprawdzamy rzadziej, ale kursor dalej na bieżąco.
        if self.shown.is_none() && still > SOON && self.copied.elapsed() < AWAY {
            return ms(40);
        }
        self.copied = Instant::now();

        let around = [at[0] - (330. * s) as i32, at[1] - (130. * s) as i32, (660. * s) as i32, (220. * s) as i32];
        let Some((mut p, corner)) = self.screen.copy(around, area, &self.card) else { return AWAY };
        if let (Some([x, y, w, h]), Some(now)) = (self.card.area, &self.shown) {
            // Karta też jest na kopii ekranu. Zostaje z niej tylko brzeg wspólny z ramką gry.
            let by = [at[0] - now.at[0], at[1] - now.at[1]];
            let [sx, sy, sw, sh] = now.spot.unwrap_or_default();
            let shared = |px: i32, py: i32| (sx + by[0]..sx + by[0] + sw).contains(&px) && (sy + by[1]..sy + by[1] + sh).contains(&py);
            for (px, py) in (y..y + h).flat_map(|py| (x..x + w).map(move |px| (px, py))) {
                let (ox, oy) = (px - corner[0], py - corner[1]);
                if ox >= 0 && oy >= 0 && (ox as usize) < p.w && (oy as usize) < p.h && !shared(px, py) {
                    let i = (oy as usize * p.w + ox as usize) * 4;
                    p.px[i..i + 3].fill(255);
                }
            }
        }
        // Ramka zaczyna się tuż na prawo od kursora i kończy tuż nad nim.
        let near = |b: &[usize; 4]| (corner[0] + b[0] as i32).abs_diff(at[0] + 6) + (corner[1] + (b[1] + b[3]) as i32).abs_diff(at[1] - 10);
        let Some(found) = finder::boxes(&p, s).into_iter().min_by_key(near) else {
            self.hide();
            return ms(90);
        };
        let [x, y, w, h] = found;
        let spot = [corner[0] + x as i32 - 1, corner[1] + y as i32 - 1, w as i32 + 2, h as i32 + 2];
        self.price(&p, found, Some(spot), at, area, s);
        ms(if still < SOON { 50 } else { 90 })
    }

    /// Rzecz leżąca na ziemi: krótka nazwa pod dłonią na środku ekranu.
    fn at_hand(&mut self, middle: [i32; 2], area: [i32; 4], s: f32) -> bool {
        let half = (130. * s) as i32;
        let around = [middle[0] - half, middle[1] - (50. * s) as i32, half * 2, (97. * s) as i32];
        let found = self.screen.copy(around, area, &self.card).and_then(|(p, corner)| {
            let label = finder::label(&p, [(middle[0] - corner[0]) as usize, (middle[1] - corner[1]) as usize], s)?;
            Some((p, label))
        });
        match found {
            Some((p, label)) => self.price(&p, label, None, middle, area, s),
            None => self.hide(),
        }
        self.shown.is_some()
    }

    /// Czyta nazwę i pokazuje przy niej cenę. Ten sam napis co przed chwilą zostawia kartę, najwyżej ją przesuwa.
    fn price(&mut self, p: &Picture, name: [usize; 4], spot: Option<[i32; 4]>, at: [i32; 2], area: [i32; 4], s: f32) {
        let ink = Ink::of(p, name);
        let mut card = None;
        let same = self.shown.as_ref().is_some_and(|now| now.spot.is_some() == spot.is_some() && now.ink.is(&ink, if spot.is_none() { 2 } else { 0 }));
        if !same {
            let found = self.eyes.read(p, name, spot.is_none(), s);
            let rows = match &self.goods {
                Some(goods) if !found.is_empty() => {
                    if let [one] = found[..] {
                        self.hub.act(|c| c.on_item(&goods.items[one as usize].id));
                    }
                    let (me, known, quest) = self.hub.peek(|c| (c.access(), c.traders_known(), found.iter().find_map(|i| c.quest_for(&goods.items[*i as usize].id))));
                    tell(goods, &found, &me, known, self.raid, quest)
                }
                _ => vec![],
            };
            card = (!rows.is_empty()).then(|| paint(&rows, s, spot.map_or(0, |b| b[2] as usize))).flatten();
            if card.is_none() {
                self.hide();
                return;
            }
        }
        let size = card.as_ref().map_or(self.card.size, |c| [c.w as i32, c.h as i32]);
        // Pod dłonią zostaje odstęp, żeby karta nie weszła na kawałek ekranu, na który patrzymy.
        let corner = spot.map_or([at[0] - size[0] / 2, at[1] + (49. * s) as i32], |spot| beside(spot, size, area));
        match card {
            Some(card) => self.card.show(card, corner),
            None => self.card.place(corner),
        }
        self.shown = Some(Shown { ink, at, spot, corner });
    }

    /// Ekran handlarzy mówi wszystko, od czego zależą ceny: kogo masz odblokowanego, na jakim poziomie, i jaki masz poziom sam.
    fn see_traders(&mut self, area: [i32; 4], s: f32) {
        let top = [area[0], area[1], area[2], (176. * s) as i32];
        let Some((p, _)) = self.screen.copy(top, area, &self.card) else { return };
        let left = (area[2] as f32 - 1920. * s) / 2.;
        // Minimapa też jest na kopii ekranu. Zasłonięta w połowie „27” byłaby poziomem 2.
        let seen = |[x, y, w, h]: [usize; 4]| !native::covered([area[0] + x as i32, area[1] + y as i32, w as i32, h as i32]);
        let loyalty = finder::loyalty(&p, left, s).filter(|_| seen(finder::strip(left, s)));
        let before = std::mem::replace(&mut self.traders, loyalty);
        // Pasek pojawia się stopniowo, więc liczą się dwa takie same odczyty z rzędu.
        let Some(loyalty) = loyalty.filter(|_| before == loyalty) else { return };
        let ink = Ink::of(&p, finder::levels(left, s)[0]);
        if self.level.as_ref().is_none_or(|(old, _)| *old != ink) {
            self.level = Some((ink, self.eyes.level(&p, left, s, seen)));
        }
        let level = self.level.as_ref().and_then(|l| l.1);
        let known = self.hub.peek(|c| c.access());
        if known.traders != loyalty || level.is_some_and(|l| l != known.level) {
            self.hub.act(|c| c.on_traders(loyalty, level));
        }
    }
}

/// Skąd skaner bierze obraz i kursor.
#[cfg(not(feature = "driver"))]
mod screen {
    use crate::{game::text::Picture, prices::card::{Card, Sheet}};
    use windows::Win32::{Foundation::{POINT, RECT}, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

    #[derive(Default)]
    pub struct Screen(Option<Sheet>);

    impl Screen {
        /// Wnętrze okna gry na ekranie, gdy gra jest na wierzchu. Tytuł okna trzyma Windows, więc gra o tym pytaniu nie wie.
        pub fn game(&mut self) -> Option<[i32; 4]> {
            let (mut title, mut size, mut corner) = ([0; 32], RECT::default(), POINT::default());
            unsafe {
                let hwnd = GetForegroundWindow();
                let n = GetWindowTextW(hwnd, &mut title) as usize;
                if String::from_utf16_lossy(&title[..n]) != "EscapeFromTarkov" {
                    return None;
                }
                GetClientRect(hwnd, &mut size).ok()?;
                ClientToScreen(hwnd, &mut corner).ok().ok()?;
            }
            (size.right >= 800 && size.bottom >= 600).then_some([corner.x, corner.y, size.right, size.bottom])
        }

        /// Gdzie jest kursor i czy go widać.
        pub fn cursor(&self) -> ([i32; 2], bool) {
            let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            let known = unsafe { GetCursorInfo(&mut info) }.is_ok();
            ([info.ptScreenPos.x, info.ptScreenPos.y], known && info.flags == CURSOR_SHOWING)
        }

        /// Kopia kawałka ekranu, przycięta do okna gry, i jej lewy górny róg.
        pub fn copy(&mut self, [x, y, w, h]: [i32; 4], area: [i32; 4], _: &Card) -> Option<(Picture, [i32; 2])> {
            let (x0, y0) = (x.max(area[0]), y.max(area[1]));
            let (w, h) = ((x + w).min(area[0] + area[2]) - x0, (y + h).min(area[1] + area[3]) - y0);
            if w < 8 || h < 8 {
                return None;
            }
            let (w, h) = (w as usize, h as usize);
            if self.0.as_ref().is_none_or(|s| s.w < w || s.h < h) {
                let (old_w, old_h) = self.0.take().map_or((0, 0), |s| (s.w, s.h));
                self.0 = Sheet::new(old_w.max(w), old_h.max(h));
            }
            let sheet = self.0.as_mut()?;
            unsafe {
                let screen = GetDC(None);
                let done = BitBlt(sheet.dc, 0, 0, w as i32, h as i32, Some(screen), x0, y0, SRCCOPY);
                ReleaseDC(None, screen);
                done.ok()?;
            }
            let row = sheet.w * 4;
            let px = sheet.px().chunks_exact(row).take(h).flat_map(|r| &r[..w * 4]).copied().collect();
            Some((Picture { w, h, px }, [x0, y0]))
        }
    }
}

/// W testach obraz gry pochodzi z pliku, a prawdziwego ekranu nikt nie ogląda.
/// TC_SCREEN wskazuje plik z jednym wierszem: obraz, x i y kursora oraz 1, gdy kursor widać.
#[cfg(feature = "driver")]
mod screen {
    use crate::{game::text::Picture, prices::card::Card};

    #[derive(Default)]
    pub struct Screen {
        scene: String,
        cursor: ([i32; 2], bool),
        picture: Option<Picture>,
    }

    impl Screen {
        pub fn game(&mut self) -> Option<[i32; 4]> {
            let scene = std::fs::read_to_string(std::env::var("TC_SCREEN").ok()?).ok()?;
            let parts: Vec<&str> = scene.trim().split('|').collect();
            let [file, x, y, seen] = parts[..] else { return None };
            self.cursor = ([x.parse().ok()?, y.parse().ok()?], seen == "1");
            if self.scene != file {
                self.picture = super::open(file.as_ref());
                self.scene = file.into();
            }
            self.picture.as_ref().map(|p| [0, 0, p.w as i32, p.h as i32])
        }
        pub fn cursor(&self) -> ([i32; 2], bool) {
            self.cursor
        }
        /// Tak jak prawdziwy ekran, kopia zawiera też kartę.
        pub fn copy(&mut self, [x, y, w, h]: [i32; 4], area: [i32; 4], card: &Card) -> Option<(Picture, [i32; 2])> {
            let p = self.picture.as_ref()?;
            let (x0, y0) = (x.max(0), y.max(0));
            let (w, h) = ((x + w).min(area[2]) - x0, (y + h).min(area[3]) - y0);
            let mut out = Picture { w: w as usize, h: h as usize, px: vec![] };
            for (px, py) in (y0..y0 + h).flat_map(|py| (x0..x0 + w).map(move |px| (px, py))) {
                let (from, cx, cy) = match (card.area, &card.picture) {
                    (Some([cx, cy, cw, ch]), Some(c)) if (cx..cx + cw).contains(&px) && (cy..cy + ch).contains(&py) => (c, px - cx, py - cy),
                    _ => (p, px, py),
                };
                let i = (cy as usize * from.w + cx as usize) * 4;
                out.px.extend_from_slice(&from.px[i..i + 4]);
            }
            Some((out, [x0, y0]))
        }
    }
}

/// Obraz z pliku, do testów.
#[cfg(any(test, feature = "driver"))]
fn open(file: &std::path::Path) -> Option<Picture> {
    let image = image::open(file).ok()?.to_rgba8();
    let (w, h) = (image.width() as usize, image.height() as usize);
    let mut px = image.into_raw();
    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Some(Picture { w, h, px })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prices::rules::tests::{goods, good};

    #[test]
    fn karta_mowi_najwazniejsze() {
        let mut g = goods();
        g.items.extend([good("Key to a safe", "Safe", 2_000, 1, &[(1, 0.51)], None), good("Key to another safe", "Safe", 40_000, 1, &[(1, 0.51)], None)]);
        g.items.push(good("Ammo", "BP", 1_000, 1, &[(5, 0.45)], None));
        g.items.push(good("Coin", "GP", 7_500, 1, &[], None));
        let last = g.items.len() as u16 - 1;
        g.items[last as usize - 1].stack = 60;
        let say = |found: &[u16], level: u8, raid: bool, quest: Option<&str>| {
            let me = Access { level, traders: [1, 1, 1, 0, 0, 1, 1, 0, 0], intel: false };
            tell(&g, found, &me, true, raid, quest.map(String::from)).iter().map(|r| r.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" / ")
        };
        assert_eq!(say(&[1], 10, true, None), "5,610 ₽ Mechanic / If you have room");
        assert_eq!(say(&[0], 10, true, None), "100,980 ₽ Therapist / Take it 50,490 ₽ per slot");
        assert_eq!(say(&[0], 10, false, None), "100,980 ₽ Therapist / 50,490 ₽ per slot");
        assert_eq!(say(&[1], 10, false, None), "5,610 ₽ Mechanic");
        assert_eq!(say(&[1], 10, true, Some("Shortage")), "5,610 ₽ Mechanic / Keep for Shortage");
        assert_eq!(say(&[4, 5], 10, false, None), "1,020 to 20,400 ₽ / Several items share this name");
        assert_eq!(say(&[4, 5], 10, true, Some("Checking")), "1,020 to 20,400 ₽ / May be needed for Checking");
        assert_eq!(say(&[last - 1], 10, false, None), "450 ₽ Mechanic / 27,000 ₽ per stack of 60");
        assert_eq!(say(&[last], 10, true, None), "Can't be sold");
        let nobody = Access { level: 1, traders: [0; 9], intel: false };
        let rows = tell(&g, &[1], &nobody, false, true, None);
        assert_eq!([&rows[0][0].0, &rows[rows.len() - 1][0].0], ["None of your traders buys it", "Open Traders once to get your prices"]);
    }

    #[test]
    fn karta_styka_sie_z_ramka_i_miesci_na_ekranie() {
        let screen = [0, 0, 1920, 1080];
        assert_eq!(beside([312, 663, 244, 39], [244, 64], screen), [312, 600], "nad ramką, wspólny wiersz krawędzi");
        assert_eq!(beside([1700, 663, 200, 39], [300, 64], screen), [1620, 600], "nie wystaje w prawo");
        assert_eq!(beside([312, 20, 244, 39], [244, 64], screen), [555, 20], "u góry staje obok");
        assert_eq!(beside([1676, 20, 244, 39], [244, 64], screen), [1433, 20]);
        assert_eq!(beside([-1600, 10, 244, 39], [244, 64], [-1920, 0, 1920, 1080]), [-1357, 10], "drugi monitor");
    }

    /// Prawdziwy ekran, którego kopia nigdzie się nie zapisuje.
    #[test]
    #[ignore]
    #[cfg(not(feature = "driver"))]
    fn kopiuje_ekran() {
        let (card, mut screen, area) = (Card::new().unwrap(), screen::Screen::default(), [0, 0, 800, 600]);
        let (p, corner) = screen.copy([-50, -20, 660, 220], area, &card).unwrap();
        assert_eq!((p.w, p.h, p.px.len(), corner), (610, 200, 610 * 200 * 4, [0, 0]), "przycięta do okna gry");
        assert!(p.px.chunks_exact(4).any(|c| c[..3] != p.px[..3]), "niepusta");
        let (small, _) = screen.copy([0, 0, 100, 50], area, &card).unwrap();
        let same = (0..5000).filter(|i| small.light(i % 100, i / 100) == p.light(i % 100, i / 100)).count();
        assert!(small.w == 100 && same > 4500, "mniejszy kawałek z tego samego bufora: {same}");
    }

    /// Prawdziwe obrazy: folder z plikami PNG i plik z cenami. Zapisuje obok obrazy z doklejoną kartą.
    #[test]
    #[ignore]
    fn na_obrazach_z_gry() {
        let var = |name: &str| std::env::var(name).unwrap();
        let goods: Goods = serde_json::from_slice(&std::fs::read(var("TC_GOODS")).unwrap()).unwrap();
        crate::prices::card::load_font();
        let mut eyes = Eyes { reader: Reader::new().unwrap(), ..Default::default() };
        eyes.learn(&goods);
        let me = Access { level: var("TC_LEVEL").parse().unwrap(), traders: [2, 2, 1, 1, 1, 1, 2, 1, 0], intel: false };
        let mut files: Vec<_> = std::fs::read_dir(var("TC_PICTURES")).unwrap().filter_map(|f| Some(f.ok()?.path())).filter(|f| f.extension().is_some_and(|e| e == "png")).collect();
        files.sort();
        let (mut n, mut longest) = (0, Duration::ZERO);
        for file in files {
            let mut p = open(&file).unwrap();
            let s = (p.w as f32 / 1920.).min(p.h as f32 / 1080.);
            let start = Instant::now();
            let spot = finder::boxes(&p, s).first().copied();
            let Some(name) = spot.or_else(|| finder::label(&p, [p.w / 2, p.h / 2], s)) else { continue };
            let found = eyes.read(&p, name, spot.is_none(), s);
            let rows = tell(&goods, &found, &me, true, true, None);
            let card = paint(&rows, s, spot.map_or(0, |b| b[2] + 2));
            longest = longest.max(start.elapsed());
            let say = rows.iter().map(|r| r.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" / ");
            let names: Vec<_> = found.iter().take(3).map(|i| goods.items[*i as usize].name.as_str()).collect();
            n += 1;
            println!("{} {}x{} {}: {names:?}: {say}", file.file_name().unwrap().to_string_lossy(), p.w, p.h, if spot.is_some() { "ramka" } else { "ziemia" });
            let Some(card) = card.filter(|_| !rows.is_empty()) else { continue };
            let [x, y] = match spot {
                Some([x, y, w, h]) => beside([x as i32 - 1, y as i32 - 1, w as i32 + 2, h as i32 + 2], [card.w as i32, card.h as i32], [0, 0, p.w as i32, p.h as i32]),
                None => [p.w as i32 / 2 - card.w as i32 / 2, p.h as i32 / 2 + (49. * s) as i32],
            };
            for row in 0..card.h {
                let to = ((y as usize + row) * p.w + x as usize) * 4;
                p.px[to..to + card.w * 4].copy_from_slice(&card.px[row * card.w * 4..][..card.w * 4]);
            }
            p.px.chunks_exact_mut(4).for_each(|c| (c[0], c[2], c[3]) = (c[2], c[0], 255));
            image::save_buffer(std::path::Path::new(&var("TC_OUT")).join(file.file_name().unwrap()), &p.px, p.w as u32, p.h as u32, image::ColorType::Rgba8).unwrap();
        }
        println!("nazw {n}, najdłużej {longest:?}");
    }
}
