// Obrazki: ikony z tarkov.dev, zdjęcia przedmiotów i kawałki map. Powstają w tle, a okno dostaje gotowe.
use crate::{app::hub::Hub, data::pack::Chart, map::geo::plan_rect};
use gpui_kit::{Context, RenderImage};
use image::{Frame, RgbaImage, imageops};
use resvg::{tiny_skia::{IntSize, Pixmap, PixmapPaint, Transform}, usvg::{self, roxmltree}};
use std::{collections::HashMap, hash::Hash, sync::{Arc, Condvar, Mutex}, thread, time::{Duration, Instant}};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};

/// Bok kawałka rysunku na ekranie. Obrazek ma z każdej strony jeszcze piksel zapasu, żeby przy skalowaniu nie było widać szwów.
pub const PART: f32 = 510.;
/// Po takim czasie próbujemy jeszcze raz pobrać to, co się nie udało.
pub const RETRY: Duration = Duration::from_secs(15);
/// Tyle bajtów kawałków map trzymamy w pamięci ponad to, co widać.
const SPARE: usize = 12 << 20;
/// Rysunek mapy, na którą nikt już nie patrzy, znika po takim czasie.
const SPARE_DRAWING: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pic {
    /// Obrazek z tarkov.dev (`icon/lock`, `category/<id>` albo `item/<id>`) wpisany w kwadrat o tym boku. `alpha` to krycie w procentach.
    Icon { name: Arc<str>, px: u16, outline: bool, alpha: u8 },
    /// Kawałek rysunku mapy. `scale` to piksele na metr, zapisane bitami.
    Drawn { address: Arc<str>, group: Arc<str>, scale: u32, x: i32, y: i32 },
    /// Kawałek zdjęcia z góry, zmniejszony o połowę tyle razy, ile mówi `halve`.
    Photo { url: Arc<str>, place: Arc<str>, halve: u8 },
}

enum Slot<T> {
    Waiting,
    Ready(T, Instant),
    Failed(Instant),
}

enum Done {
    Picture(Pic, Option<RgbaImage>),
    Drawing(Arc<str>, Option<Arc<Drawing>>),
}

pub struct Art {
    hub: Arc<Hub>,
    pictures: HashMap<Pic, Slot<Arc<RenderImage>>>,
    drawings: HashMap<Arc<str>, Slot<Arc<Drawing>>>,
    /// Pobieranie czeka na sieć, więc nie może stać w jednej kolejce z rysowaniem.
    load: Pool,
    draw: Pool,
    done: async_channel::Sender<Done>,
}

impl Art {
    pub fn new(hub: Arc<Hub>, cx: &mut Context<Self>) -> Self {
        let (done, results) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = results.recv().await {
                let change = this.update(cx, |art: &mut Art, cx| {
                    art.take(first);
                    while let Ok(next) = results.try_recv() {
                        art.take(next);
                    }
                    cx.notify();
                });
                if change.is_err() {
                    return;
                }
            }
        }).detach();
        // Nieudane pobrania dostają drugą szansę, gdy okno narysuje się znowu.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(RETRY).await;
            if this.update(cx, |art: &mut Art, cx| if art.trouble() { cx.notify() }).is_err() {
                return;
            }
        }).detach();
        let half = thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 4);
        Art { hub, pictures: HashMap::new(), drawings: HashMap::new(), load: Pool::new("load", 6), draw: Pool::new("draw", half), done }
    }

    fn take(&mut self, done: Done) {
        fn slot<T>(made: Option<T>) -> Slot<T> {
            made.map_or_else(|| Slot::Failed(Instant::now()), |t| Slot::Ready(t, Instant::now()))
        }
        match done {
            Done::Picture(pic, image) => {
                self.pictures.insert(pic, slot(image.map(|i| Arc::new(RenderImage::new(vec![Frame::new(i)])))));
            }
            Done::Drawing(address, drawing) => {
                self.drawings.insert(address, slot(drawing));
            }
        }
    }

    fn trouble(&self) -> bool {
        self.pictures.values().any(|s| matches!(s, Slot::Failed(_))) || self.drawings.values().any(|s| matches!(s, Slot::Failed(_)))
    }

    /// Obrazek, jeśli jest gotowy. Jeśli nie, zamawia go.
    pub fn get(&mut self, pic: &Pic) -> Option<Arc<RenderImage>> {
        match self.pictures.get_mut(pic) {
            Some(Slot::Ready(image, used)) => {
                *used = Instant::now();
                return Some(image.clone());
            }
            Some(Slot::Waiting) => return None,
            Some(Slot::Failed(at)) if at.elapsed() < RETRY => return None,
            _ => {}
        }
        let (hub, done, key) = (self.hub.clone(), self.done.clone(), pic.clone());
        let pool = match pic {
            Pic::Drawn { address, group, scale, x, y } => {
                let Some(Slot::Ready(drawing, _)) = self.drawings.get(address) else { return None };
                let (drawing, group, scale, x, y) = (drawing.clone(), group.clone(), f32::from_bits(*scale), *x, *y);
                self.draw.add(Some(pic.clone()), move || {
                    let _ = done.send_blocking(Done::Picture(key, Some(drawing.part(&group, scale, x, y))));
                });
                None
            }
            Pic::Icon { name, px, outline, alpha } => {
                let (url, px, outline, alpha) = (address(name), *px as u32, *outline, *alpha as u32);
                Some(Box::new(move || {
                    let Ok(bytes) = hub.data.picture(&url, "") else { return None };
                    let mut image = bytes.and_then(|b| icon(&b, px, outline)).unwrap_or_else(|| dot(px));
                    image.pixels_mut().for_each(|p| p.0[3] = (p.0[3] as u32 * alpha / 100) as u8);
                    Some(image)
                }) as Box<dyn FnOnce() -> Option<RgbaImage> + Send>)
            }
            Pic::Photo { url, place, halve } => {
                let (url, place, halve) = (url.clone(), place.clone(), *halve);
                Some(Box::new(move || photo(&hub.data.picture(&url, &place).ok()??, halve)) as _)
            }
        };
        if let Some(make) = pool {
            let done = self.done.clone();
            let key = pic.clone();
            self.load.add(Some(pic.clone()), move || {
                let _ = done.send_blocking(Done::Picture(key, make()));
            });
        }
        self.pictures.insert(pic.clone(), Slot::Waiting);
        None
    }

    /// Rysunek mapy: `Err`, gdy nie udało się go pobrać.
    pub fn drawing(&mut self, chart: &Chart, address: &Arc<str>) -> Result<Option<Arc<Drawing>>, ()> {
        match self.drawings.get_mut(address) {
            Some(Slot::Ready(drawing, used)) => {
                *used = Instant::now();
                return Ok(Some(drawing.clone()));
            }
            Some(Slot::Waiting) => return Ok(None),
            Some(Slot::Failed(at)) if at.elapsed() < RETRY => return Err(()),
            _ => {}
        }
        let again = self.drawings.insert(address.clone(), Slot::Waiting).is_some();
        let (hub, done, chart, address) = (self.hub.clone(), self.done.clone(), chart.clone(), address.clone());
        self.load.add(None, move || {
            let drawing = hub.data.picture(&address, &place(&chart)).ok().flatten().and_then(|svg| Drawing::read(std::str::from_utf8(&svg).ok()?, &chart));
            let _ = done.send_blocking(Done::Drawing(address, drawing.map(Arc::new)));
        });
        if again { Err(()) } else { Ok(None) }
    }

    pub fn failed(&self, pic: &Pic) -> bool {
        matches!(self.pictures.get(pic), Some(Slot::Failed(_)))
    }

    /// Kawałki, na które nikt już nie czeka.
    pub fn cancel<'a>(&mut self, pics: impl Iterator<Item = &'a Pic>) {
        for pic in pics {
            if matches!(self.pictures.get(pic), Some(Slot::Waiting)) && (self.draw.remove(pic) || self.load.remove(pic)) {
                self.pictures.remove(pic);
            }
        }
    }

    /// Zwalnia to, co najdawniej było widać. Okno trzyma to, na co patrzy, więc tego nie rusza.
    pub fn tidy(&mut self) {
        let mut parts: Vec<(Instant, usize, Pic)> = self.pictures.iter().filter_map(|(p, s)| match (p, s) {
            (Pic::Drawn { .. } | Pic::Photo { .. }, Slot::Ready(image, used)) if Arc::strong_count(image) == 1 => Some((*used, weight(image), p.clone())),
            _ => None,
        }).collect();
        let mut sum: usize = parts.iter().map(|p| p.1).sum();
        if sum > SPARE {
            parts.sort_by_key(|p| p.0);
            for (_, bytes, pic) in parts {
                if sum <= SPARE {
                    break;
                }
                self.pictures.remove(&pic);
                sum -= bytes;
            }
        }
        self.drawings.retain(|_, s| !matches!(s, Slot::Ready(d, used) if Arc::strong_count(d) == 1 && used.elapsed() > SPARE_DRAWING));
    }
}

fn weight(image: &RenderImage) -> usize {
    let size = image.size(0);
    size.width.0 as usize * size.height.0 as usize * 4
}

/// Gdy tarkov.dev przerysuje mapę w innych granicach, stary obrazek nie może trafić pod nowe znaczniki.
pub fn place(chart: &Chart) -> String {
    let bounds = chart.tiles.as_ref().map(|t| t.bounds);
    format!("{} {:?} {} {bounds:?}", chart.slug, chart.bounds, chart.rotation)
}

fn address(name: &str) -> String {
    match name.split_once('/') {
        Some(("item", id)) => format!("https://assets.tarkov.dev/{id}-base-image.webp"),
        Some(("category", id)) => format!("https://assets.tarkov.dev/handbook-category-{id}-icon.webp"),
        _ => format!("https://tarkov.dev/maps/interactive/{}.png", name.trim_start_matches("icon/")),
    }
}

// --- praca w tle ---

type Job = Box<dyn FnOnce() + Send>;
struct Pool {
    queue: Arc<(Mutex<Vec<(Option<Pic>, Job)>>, Condvar)>,
}
impl Pool {
    fn new(name: &str, threads: usize) -> Pool {
        let queue: Arc<(Mutex<Vec<(Option<Pic>, Job)>>, Condvar)> = Default::default();
        for _ in 0..threads {
            let queue = queue.clone();
            thread::Builder::new().name(name.into()).spawn(move || {
                // Gra ma pierwszeństwo.
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                loop {
                    // Najpierw to, o co okno poprosiło ostatnio.
                    let (_, job) = queue.1.wait_while(queue.0.lock().unwrap(), |q| q.is_empty()).unwrap().pop().unwrap();
                    job();
                }
            }).unwrap();
        }
        Pool { queue }
    }
    fn add(&self, pic: Option<Pic>, job: impl FnOnce() + Send + 'static) {
        self.queue.0.lock().unwrap().push((pic, Box::new(job)));
        self.queue.1.notify_one();
    }
    fn remove(&self, pic: &Pic) -> bool {
        let mut queue = self.queue.0.lock().unwrap();
        let before = queue.len();
        queue.retain(|(p, _)| p.as_ref() != Some(pic));
        queue.len() != before
    }
}

// --- ikony i zdjęcia ---

/// GPUI chce kolejności BGRA i kolorów nieprzemnożonych przez przezroczystość.
fn ready(mut image: RgbaImage) -> RgbaImage {
    for p in image.pixels_mut() {
        let a = p.0[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p.0[..3] {
                *c = (*c as u32 * 255 / a).min(255) as u8;
            }
        }
        p.0.swap(0, 2);
    }
    image
}

/// Obrazek wpisany w kwadrat. Zdjęcia przedmiotów na mapie dostają białą obwódkę, żeby się od niej odcinały.
fn icon(bytes: &[u8], px: u32, outline: bool) -> Option<RgbaImage> {
    let mut image = image::load_from_memory(bytes).ok()?.to_rgba8();
    for p in image.pixels_mut() {
        let a = p.0[3] as u32;
        p.0[..3].iter_mut().for_each(|c| *c = (*c as u32 * a / 255) as u8);
    }
    let k = px as f32 / image.width().max(image.height()) as f32;
    let (w, h) = (((image.width() as f32 * k).round() as u32).max(1), ((image.height() as f32 * k).round() as u32).max(1));
    let small = imageops::resize(&image, w, h, imageops::FilterType::CatmullRom);
    let side = px + 2 * outline as u32;
    let mut out = RgbaImage::new(side, side);
    imageops::replace(&mut out, &small, ((side - w) / 2) as i64, ((side - h) / 2) as i64);
    if outline {
        let plain = out.clone();
        for (x, y, p) in out.enumerate_pixels_mut() {
            let near = (y.saturating_sub(1)..=(y + 1).min(side - 1)).flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(side - 1)).map(move |x| (x, y)));
            let white = near.map(|(x, y)| plain.get_pixel(x, y).0[3]).max().unwrap_or(0) as u32 * (255 - p.0[3] as u32) / 255;
            p.0.iter_mut().for_each(|c| *c = (*c as u32 + white).min(255) as u8);
        }
    }
    Some(ready(out))
}

/// Kropka zamiast ikony, której tarkov.dev nie ma.
fn dot(px: u32) -> RgbaImage {
    let middle = (px as f32 - 1.) / 2.;
    RgbaImage::from_fn(px, px, |x, y| {
        let far = (x as f32 - middle).hypot(y as f32 - middle);
        image::Rgba([0x98, 0xa5, 0xaa, ((px as f32 * 0.21 + 0.5 - far).clamp(0., 1.) * 255.) as u8])
    })
}

/// Kawałek zdjęcia z powtórzonym brzegiem. Dzięki temu na styku kawałków nie widać linii.
fn photo(bytes: &[u8], halve: u8) -> Option<RgbaImage> {
    let mut image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = (image.width() >> halve, image.height() >> halve);
    if halve > 0 && w > 0 && h > 0 {
        image = imageops::resize(&image, w, h, imageops::FilterType::Triangle);
    }
    let (w, h) = image.dimensions();
    let mut out = RgbaImage::from_fn(w + 2, h + 2, |x, y| *image.get_pixel(x.clamp(1, w) - 1, y.clamp(1, h) - 1));
    out.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(out)
}

// --- rysunek mapy ---

// Wszystkie rysunki z tarkov.dev mają te same klasy, więc jeden zestaw kolorów pasuje do każdej mapy. Oryginał jest dużo ciemniejszy.
// Linie energetyczne są tam żółte i przerywane, czyli jak trasa do celu, więc tu są szare. Cień rysujemy sami, bo tak jest szybciej.
const COLORS: &str = ".land{fill:#a3d5d9}.trees{fill:#8cc4c4}.water{fill:#83a4c2}.rock{fill:#d6cea9}.gravel{fill:#c5a073}.wood{fill:#c9a77c}\
.cement{fill:#c5c0b8}.tarmac{fill:#a7a59f}.building{fill:#b3aca0}.structure{fill:#b9b3a9}.floor{fill:#cfcac0}.locked{fill:#a39c90}\
.plane{fill:#efece6}.misc{fill:#a7a59f}.chopper{fill:#6d675e}.task{fill:#6d675e}.stairs{fill:#e3c65f}\
.road_tarmac{stroke:#9d9488}.road_gravel{stroke:#c5a073}.railroad{stroke:#a8604b}.fence{stroke:#6b7f78}.map_border{stroke:#4d4a44}.wall{stroke:#4d4a44}\
.powerline{stroke:#93a5a1}.shadow{filter:none}";

/// Rysunek mapy, rozłożony na poziom główny i piętra.
pub struct Drawing {
    sheets: Vec<Sheet>,
    /// Lewy górny róg mapy na planie. Od niego liczą się kawałki.
    corner: [f32; 2],
    /// Ile metrów ma jednostka rysunku i gdzie na planie zaczyna się rysunek.
    unit: f32,
    start: [f32; 2],
    /// Tylko to, co faktycznie narysowane na poziomie głównym. Rysunki mają szerokie marginesy.
    pub content: [f32; 4],
}
struct Sheet {
    group: String,
    shadow: bool,
    tree: usvg::Tree,
}

impl Drawing {
    pub fn read(svg: &str, chart: &Chart) -> Option<Drawing> {
        // Rysunek pochodzi z sieci, więc nie może wskazywać plików z dysku.
        let mut options = usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options.image_href_resolver.resolve_data = Box::new(|_, _, _| None);

        let doc = roxmltree::Document::parse(svg).ok()?;
        let root = doc.root_element();
        let open = &svg[root.range().start..root.first_child()?.range().start];
        let of = |tag: &'static str| root.children().filter(move |c| c.has_tag_name((root.tag_name().namespace().unwrap_or_default(), tag)));
        let style: String = of("style").filter_map(|s| s.text()).collect();
        let defs: String = of("defs").map(|d| &svg[d.range()]).collect();
        let mut sheets = Vec::new();
        let mut content = None;
        for g in of("g") {
            let id = g.attribute("id").unwrap_or_default();
            // Część grup nie jest osobnym piętrem, tylko należy do innej.
            let group = g.attribute("data-keep-with-group").unwrap_or(id);
            let base = chart.base.as_deref() == Some(group);
            if !base && !chart.floors.iter().any(|f| f.group.as_deref() == Some(group)) {
                continue;
            }
            let own = format!("{open}<style><![CDATA[{style}{COLORS}]]></style>{defs}{}</svg>", &svg[g.range()]);
            let tree = usvg::Tree::from_str(&own, &options).ok()?;
            if base && group == id {
                content = Some(tree.root().abs_bounding_box());
            }
            sheets.push(Sheet { group: group.into(), shadow: g.attribute("class").is_some_and(|c| c.split(' ').any(|c| c == "shadow")), tree });
        }
        let size = sheets.first()?.tree.size();
        let rect @ [u0, v0, u1, v1] = plan_rect(chart.bounds, chart.rotation);
        let unit = ((u1 - u0) / size.width()).min((v1 - v0) / size.height());
        let start = [(u0 + u1 - size.width() * unit) / 2., (v0 + v1 - size.height() * unit) / 2.];
        let content = content.filter(|b| b.width() > 0.).map_or(rect, |b| {
            [start[0] + b.left() * unit, start[1] + b.top() * unit, start[0] + b.right() * unit, start[1] + b.bottom() * unit]
        });
        Some(Drawing { sheets, corner: [u0, v0], unit, start, content })
    }

    /// Kawałek rysunku w `scale` pikselach na metr.
    pub fn part(&self, group: &str, scale: f32, x: i32, y: i32) -> RgbaImage {
        const SIDE: u32 = PART as u32 + 2;
        let k = self.unit * scale;
        let at = [(self.start[0] - self.corner[0]) * scale + 1. - x as f32 * PART, (self.start[1] - self.corner[1]) * scale + 1. - y as f32 * PART];
        let mut out = Pixmap::new(SIDE, SIDE).unwrap();
        let mut empty = true;
        for sheet in self.sheets.iter().filter(|s| s.group == group) {
            // Cień ma 2 jednostki rysunku, jak na tarkov.dev.
            let blur = if sheet.shadow { 2. * k } else { 0. };
            let room = (blur * 3.).ceil().min(128.) as u32;
            let (b, far) = (sheet.tree.root().abs_layer_bounding_box(), room as f32 + 1.);
            if b.right() * k + at[0] < -far || b.left() * k + at[0] > SIDE as f32 + far || b.bottom() * k + at[1] < -far || b.top() * k + at[1] > SIDE as f32 + far {
                continue;
            }
            empty = false;
            let place = |room: u32| Transform::from_row(k, 0., 0., k, at[0] + room as f32, at[1] + room as f32);
            if room == 0 {
                resvg::render(&sheet.tree, place(0), &mut out.as_mut());
                continue;
            }
            let side = SIDE + 2 * room;
            let mut layer = Pixmap::new(side, side).unwrap();
            resvg::render(&sheet.tree, place(room), &mut layer.as_mut());
            for picture in [shadow(&layer, blur), layer] {
                out.draw_pixmap(-(room as i32), -(room as i32), picture.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
        }
        if empty {
            return RgbaImage::new(1, 1);
        }
        ready(RgbaImage::from_raw(SIDE, SIDE, out.take()).unwrap())
    }
}

/// Czarny, rozmyty kształt obrazka.
fn shadow(of: &Pixmap, blur: f32) -> Pixmap {
    let (w, h) = (of.width() as usize, of.height() as usize);
    let mut a: Vec<u8> = of.data().iter().skip(3).step_by(4).copied().collect();
    // Trzy zwykłe uśrednienia wyglądają prawie jak rozmycie Gaussa, a kosztują tyle samo przy każdej sile.
    let half = ((blur * 1.88 - 1.) / 2.).round().max(0.) as usize;
    let mut line = vec![0u32; w.max(h)];
    let mut smooth = |start: usize, step: usize, n: usize| {
        for _ in 0..3 {
            (0..n).for_each(|i| line[i] = a[start + i * step] as u32);
            let mut sum: u32 = line[..half.min(n)].iter().sum();
            for i in 0..n {
                sum += if i + half < n { line[i + half] } else { 0 };
                sum -= if i > half { line[i - half - 1] } else { 0 };
                a[start + i * step] = (sum / (2 * half as u32 + 1)) as u8;
            }
        }
    };
    (0..h).for_each(|y| smooth(y * w, 1, w));
    (0..w).for_each(|x| smooth(x, w, h));
    Pixmap::from_vec(a.into_iter().flat_map(|a| [0, 0, 0, a]).collect(), IntSize::from_wh(w as u32, h as u32).unwrap()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pack::Floor;

    fn chart() -> Chart {
        let floor = Floor { name: "2nd Floor".into(), group: Some("Second".into()), tiles: None, extents: vec![] };
        Chart { bounds: [[0., 0.], [100., -100.]], base: Some("Ground".into()), floors: vec![floor], ..Default::default() }
    }
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 100 100">
        <style>.land { fill:#000 } .shadow { filter:drop-shadow(0 0 2px #000) }</style><defs><rect id="r" width="10" height="10"/></defs>
        <g id="Ground"><rect class="land" x="20" y="20" width="60" height="60"/><image href="C:/x.png" width="9" height="9"/></g>
        <g id="First" class="shadow" data-keep-with-group="Ground"><use xlink:href="#r" x="40" y="40" fill="#f00"/></g>
        <g id="Second"><rect x="0" y="0" width="5" height="5" fill="#0f0"/></g><g id="Other"/></svg>"##;

    #[test]
    fn a_drawing_splits_into_floors() {
        let d = Drawing::read(SVG, &chart()).unwrap();
        assert_eq!(d.sheets.iter().map(|s| (s.group.as_str(), s.shadow)).collect::<Vec<_>>(), [("Ground", false), ("Ground", true), ("Second", false)]);
        assert_eq!(d.content, [20., 20., 80., 80.]);
        // 5 pikseli na metr: cała mapa to 500 pikseli, więc mieści się w jednym kawałku.
        let at = |i: &RgbaImage, m: [f32; 2]| i.get_pixel((m[0] * 5.) as u32 + 1, (m[1] * 5.) as u32 + 1).0;
        let ground = d.part("Ground", 5., 0, 0);
        assert_eq!(at(&ground, [30., 30.]), [0xd9, 0xd5, 0xa3, 255], "kolor lądu zamiast czarnego z pliku, w kolejności BGRA");
        assert_eq!(at(&ground, [45., 45.]), [0, 0, 255, 255]);
        assert_eq!(at(&ground, [10., 10.])[3], 0);
        let shade = at(&ground, [39., 45.]);
        assert!(shade[0] < 0xd9 && shade[0] > 0, "cień obok piętra: {shade:?}");
        assert_eq!(at(&d.part("Second", 5., 0, 0), [2., 2.]), [0, 255, 0, 255]);
        assert_eq!(d.part("Second", 5., 1, 0).dimensions(), (1, 1), "pusty kawałek nic nie waży");
    }

    #[test]
    fn parts_meet_without_a_seam() {
        let d = Drawing::read(SVG, &chart()).unwrap();
        let (a, b) = (d.part("Ground", 10., 0, 0), d.part("Ground", 10., 1, 0));
        // Zapas z prawej strony jednego kawałka to pierwszy piksel następnego.
        assert!((0..512).all(|y| a.get_pixel(511, y) == b.get_pixel(1, y) && a.get_pixel(510, y) == b.get_pixel(0, y)));
    }

    #[test]
    fn icons_fit_their_box() {
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(64, 32, image::Rgba([255, 0, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let out = icon(png.get_ref(), 24, true).unwrap();
        assert_eq!(out.dimensions(), (26, 26));
        assert_eq!(out.get_pixel(13, 13).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(13, 6).0, [255, 255, 255, 255], "biała obwódka");
        assert_eq!(out.get_pixel(13, 2).0[3], 0);
        assert_eq!(photo(png.get_ref(), 1).unwrap().dimensions(), (34, 18));
    }

    /// Prawdziwe rysunki, gdy leżą obok: `MAPS=<folder> cargo test real_maps -- --nocapture`.
    #[test]
    fn real_maps() {
        let Ok(dir) = std::env::var("MAPS") else { return };
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let svg = std::fs::read_to_string(file.path()).unwrap();
            let doc = roxmltree::Document::parse(&svg).unwrap();
            let groups: Vec<_> = doc.root_element().children().filter(|c| c.has_tag_name(("http://www.w3.org/2000/svg", "g"))).filter_map(|g| g.attribute("id")).collect();
            let base = groups.iter().find(|g| g.starts_with("Ground")).unwrap();
            let floors = groups.iter().filter(|g| *g != base).map(|g| Floor { name: g.to_string(), group: Some(g.to_string()), tiles: None, extents: vec![] }).collect();
            let size: Vec<f32> = doc.root_element().attribute("viewBox").unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
            let chart = Chart { bounds: [[0., 0.], [size[2], -size[3]]], base: Some(base.to_string()), floors, ..Default::default() };
            let t = Instant::now();
            let d = Drawing::read(&svg, &chart).unwrap();
            let read = t.elapsed();
            let mut times = Vec::new();
            for scale in [0.8, 2., 8.] {
                let (nx, ny) = ((size[2] * scale / PART).ceil() as i32, (size[3] * scale / PART).ceil() as i32);
                let middle: Vec<_> = (0..nx.min(3)).flat_map(|x| (0..ny.min(3)).map(move |y| (nx / 3 + x, ny / 3 + y))).collect();
                let t = Instant::now();
                let parts: Vec<_> = middle.iter().map(|(x, y)| d.part(base, scale, *x, *y)).collect();
                times.push(format!("x{scale}: {:.1} ms", t.elapsed().as_secs_f32() * 1000. / parts.len() as f32));
                if let Ok(out) = std::env::var("OUT") && scale == 0.8 {
                    let mut p = parts[0].clone();
                    p.pixels_mut().for_each(|p| p.0.swap(0, 2));
                    p.save(format!("{out}/{}.png", file.file_name().to_string_lossy())).unwrap();
                }
            }
            println!("{:<22} {:>4} KB, wczytanie {:>5.1} ms, kawałek {}", file.file_name().to_string_lossy(), svg.len() / 1024, read.as_secs_f32() * 1000., times.join(", "));
        }
    }
}
