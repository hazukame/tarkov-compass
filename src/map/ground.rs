// Sama mapa, bez znaczników: rysunek albo zdjęcie z tarkov.dev, a na wierzchu wybrane piętro.
use crate::{data::pack::Chart, map::{art::{Art, Drawing, PART, Pic, place}, geo::plan_rect}, ui::look::{self, color}};
use gpui_kit::{Bounds, Corners, Pixels, RenderImage, Window, fill, point, px, size};
use std::{sync::Arc, time::{Duration, Instant}};

/// Ostry obraz rysujemy dopiero, gdy mapa przestanie się przybliżać.
const STILL: Duration = Duration::from_millis(120);
/// Cała mapa w najwyżej tylu kawałkach leży zawsze pod spodem.
const WHOLE_DRAWN: f32 = 2.;
const WHOLE_PARTS: usize = 16;

/// Na co patrzymy: środek na planie i piksele okna na metr.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    pub u: f32,
    pub v: f32,
    pub k: f32,
}
impl Eye {
    pub fn screen(&self, f: &Field, u: f32, v: f32) -> [f32; 2] {
        [(u - self.u) * self.k + f.x + f.w / 2., (v - self.v) * self.k + f.y + f.h / 2.]
    }
    pub fn plan(&self, f: &Field, x: f32, y: f32) -> [f32; 2] {
        [(x - f.x - f.w / 2.) / self.k + self.u, (y - f.y - f.h / 2.) / self.k + self.v]
    }
    /// Mapa przesuwa się o całe piksele ekranu, więc jest ostra, a znaczniki nie drżą względem niej.
    pub fn snapped(self, f: &Field, [u, v, ..]: [f32; 4]) -> Eye {
        let [x, y] = self.screen(f, u, v).map(|n| n * f.dpr);
        let step = self.k * f.dpr;
        Eye { u: self.u - (x.round() - x) / step, v: self.v - (y.round() - y) / step, k: self.k }
    }
}

/// Pole okna, w którym leży mapa.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Field {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub dpr: f32,
}
impl Field {
    pub fn new(b: Bounds<Pixels>, dpr: f32) -> Field {
        Field { x: b.left().into(), y: b.top().into(), w: b.size.width.into(), h: b.size.height.into(), dpr }
    }
    pub fn bounds(&self) -> Bounds<Pixels> {
        rect(self.x, self.y, self.w, self.h)
    }
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// Jeden obraz mapy: rysunek w danej skali albo zdjęcie w danym przybliżeniu.
#[derive(Clone, PartialEq)]
enum Cut {
    Drawn { address: Arc<str>, group: Arc<str>, scale: f32 },
    Photo { url: Arc<str>, place: Arc<str>, z: u8, halve: u8 },
}

type Tile = (Arc<RenderImage>, [f32; 4]);

impl Cut {
    fn same_source(&self, other: &Cut) -> bool {
        match (self, other) {
            (Cut::Drawn { address: a, group: b, .. }, Cut::Drawn { address: c, group: d, .. }) => (a, b) == (c, d),
            (Cut::Photo { url: a, place: b, .. }, Cut::Photo { url: c, place: d, .. }) => (a, b) == (c, d),
            _ => false,
        }
    }
    /// Kawałki, które pokrywają ten prostokąt planu.
    fn parts(&self, chart: &Chart, [u0, v0, u1, v1]: [f32; 4]) -> Vec<(Pic, [f32; 4])> {
        let ([ou, ov], [su, sv]) = match self {
            Cut::Drawn { scale, .. } => {
                let [u, v, ..] = plan_rect(chart.bounds, chart.rotation);
                ([u, v], [PART / scale; 2])
            }
            Cut::Photo { z, .. } => {
                let t = chart.tiles.as_ref().unwrap();
                let ([sx, mx, sy, my], step) = (t.transform, t.size / (1u32 << z) as f32);
                ([-mx / sx, -my / sy], [step / sx, step / sy])
            }
        };
        let first = |n: f32| (n + 0.01).floor() as i32;
        let last = |n: f32| (n - 0.01).ceil() as i32;
        let mut out = Vec::new();
        for y in first((v0 - ov) / sv)..last((v1 - ov) / sv) {
            for x in first((u0 - ou) / su)..last((u1 - ou) / su) {
                let pic = match self {
                    Cut::Drawn { address, group, scale } => Pic::Drawn { address: address.clone(), group: group.clone(), scale: scale.to_bits(), x, y },
                    Cut::Photo { .. } if x < 0 || y < 0 => continue,
                    Cut::Photo { url, place, z, halve } => {
                        let url = url.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
                        Pic::Photo { url: url.into(), place: place.clone(), halve: *halve }
                    }
                };
                let (u, v) = (ou + x as f32 * su, ov + y as f32 * sv);
                out.push((pic, [u, v, u + su, v + sv]));
            }
        }
        out
    }
}

#[derive(Default)]
struct Layer {
    cut: Option<Cut>,
    tiles: Vec<Tile>,
    /// Poprzednie kawałki znikają dopiero, gdy nowe są gotowe. Inaczej mapa migałaby przy każdym ruchu.
    before: Vec<Tile>,
    /// Cała mapa w małej dokładności.
    whole: Vec<Tile>,
    whole_cut: Option<Cut>,
    asked: Vec<Pic>,
}

struct Look<'a> {
    chart: &'a Chart,
    eye: Eye,
    field: &'a Field,
    /// Cała mapa i to, co z niej widać.
    all: [f32; 4],
    seen: [f32; 4],
    still: bool,
}

impl Layer {
    /// Zwraca, czy wszystko już widać.
    fn paint(&mut self, art: &mut Art, look: &Look, want: Cut, whole: Option<Cut>, window: &mut Window) -> bool {
        if self.whole_cut != whole {
            (self.whole, self.whole_cut) = (vec![], whole);
        }
        if let Some(cut) = &self.whole_cut {
            let parts = cut.parts(look.chart, look.all);
            if self.whole.len() < parts.len() {
                self.whole = parts.iter().filter_map(|(pic, at)| Some((art.get(pic)?, *at))).collect();
            }
        }
        if self.cut.as_ref() != Some(&want) {
            let same = self.cut.as_ref().is_some_and(|c| c.same_source(&want));
            if !same || look.still {
                let old = std::mem::take(&mut self.tiles);
                if !same {
                    self.before.clear();
                } else if self.asked.is_empty() {
                    self.before = old;
                } else {
                    self.before.extend(old);
                }
                self.cut = Some(want.clone());
            }
        }
        let current = self.cut.as_ref() == Some(&want);
        if current {
            let mut missing = Vec::new();
            self.tiles = want.parts(look.chart, look.seen).into_iter().filter_map(|(pic, at)| match art.get(&pic) {
                Some(image) => Some((image, at)),
                None => {
                    missing.push(pic);
                    None
                }
            }).collect();
            art.cancel(self.asked.iter().filter(|p| !missing.contains(p)));
            self.asked = missing;
        }
        let ready = current && self.asked.is_empty();
        if ready {
            self.before.clear();
        } else {
            window.paint_layer(|window| self.whole.iter().for_each(|t| tile(t, look, window)));
            window.paint_layer(|window| self.before.iter().for_each(|t| tile(t, look, window)));
        }
        window.paint_layer(|window| self.tiles.iter().for_each(|t| tile(t, look, window)));
        ready
    }
}

/// Kawałek mapy na swoim miejscu. Brzeg zapasu zostaje poza kadrem, ale wygładza styk z sąsiadem.
fn tile((image, [u0, v0, u1, v1]): &Tile, look: &Look, window: &mut Window) {
    let dpr = look.field.dpr;
    let [l, t] = look.eye.screen(look.field, *u0, *v0).map(|n| (n * dpr).round());
    let [r, b] = look.eye.screen(look.field, *u1, *v1).map(|n| (n * dpr).round());
    let (w, h) = (image.size(0).width.0 as f32 - 2., image.size(0).height.0 as f32 - 2.);
    if w < 1. || r <= l || b <= t {
        return;
    }
    let (bw, bh) = ((r - l) / w, (b - t) / h);
    let at = |l: f32, t: f32, r: f32, b: f32| rect(l / dpr, t / dpr, (r - l) / dpr, (b - t) / dpr);
    let _ = window.paint_image(at(l, t, r, b), at(l - bw, t - bh, r + bw, b + bh), Corners::default(), image.clone(), 0, false);
}

#[derive(Default)]
pub struct Ground {
    base: Layer,
    over: Layer,
    k: f32,
    since: Option<Instant>,
    /// Dopóki okno trzyma rysunek, nie zniknie z pamięci.
    drawing: Option<Arc<Drawing>>,
    /// Mapy nie udało się pobrać.
    pub failed: bool,
}

impl Ground {
    /// To, co faktycznie jest na mapie. Rysunki mają szerokie, puste marginesy.
    pub fn content(&mut self, art: &mut Art, chart: &Chart) -> [f32; 4] {
        match (&chart.svg, &chart.tiles) {
            (None, Some(t)) => plan_rect(t.bounds, chart.rotation),
            (None, None) => plan_rect(chart.bounds, chart.rotation),
            (Some(svg), _) => {
                self.drawing = art.drawing(chart, &svg.as_str().into()).ok().flatten();
                self.drawing.as_ref().map_or_else(|| plan_rect(chart.bounds, chart.rotation), |d| d.content)
            }
        }
    }

    /// Rysuje mapę. Zwraca, za ile spojrzeć jeszcze raz, żeby ją wyostrzyć.
    pub fn paint(&mut self, art: &mut Art, chart: &Chart, satellite: bool, floor: i32, eye: Eye, field: &Field, small: bool, window: &mut Window) -> Option<Duration> {
        let scale = eye.k * field.dpr;
        if self.k != scale {
            // Pierwszy obraz ma być od razu ostry.
            self.since = (self.k != 0.).then(Instant::now);
            self.k = scale;
        }
        let wait = self.since.and_then(|t| STILL.checked_sub(t.elapsed()));

        let photo = chart.tiles.is_some() && (satellite || chart.svg.is_none());
        let picked = usize::try_from(floor).ok().and_then(|i| chart.floors.get(i));
        // Piętro w tym samym wyglądzie co reszta mapy, a gdy go tam nie ma, to w drugim.
        let shot = picked.and_then(|f| f.tiles.as_ref()).filter(|_| chart.tiles.is_some());
        let group = picked.and_then(|f| f.group.as_ref()).filter(|_| chart.svg.is_some() && !(photo && shot.is_some()));
        let shot = shot.filter(|_| group.is_none());

        let place: Arc<str> = place(chart).into();
        let paper = plan_rect(chart.bounds, chart.rotation);
        let mut drawing = None;
        if let Some(svg) = chart.svg.as_ref().filter(|_| !photo || group.is_some()) {
            let address: Arc<str> = svg.as_str().into();
            let found = art.drawing(chart, &address);
            self.failed = !photo && found.is_err();
            drawing = found.ok().flatten().map(|d| (address, d));
            self.drawing = drawing.as_ref().map(|(_, d)| d.clone());
        }
        let all = match (&drawing, photo) {
            (_, true) => plan_rect(chart.tiles.as_ref().unwrap().bounds, chart.rotation),
            (Some((_, d)), _) => { // rysunek bywa odrobinę większy niż jego kartka
                let c = d.content;
                [paper[0].min(c[0]), paper[1].min(c[1]), paper[2].max(c[2]), paper[3].max(c[3])]
            }
            _ => paper,
        };
        let ([u0, v0], [u1, v1]) = (eye.plan(field, field.x, field.y), eye.plan(field, field.x + field.w, field.y + field.h));
        let seen = |all: [f32; 4]| [all[0].max(u0), all[1].max(v0), all[2].min(u1), all[3].min(v1)];
        let look = Look { chart, eye, field, all, seen: seen(all), still: wait.is_none() };

        let mut ready = true;
        let shoot = |url: &str, rough: bool| {
            let t = chart.tiles.as_ref().unwrap();
            let cut = |z: u8| {
                // Zdjęcie dużo gęstsze niż ekran trzeba zmniejszyć, inaczej iskrzy.
                let dense = (256. * (1u32 << z) as f32 * t.transform[0] / t.size / scale).log2().floor();
                Cut::Photo { url: url.into(), place: place.clone(), z, halve: dense.clamp(0., 6.) as u8 }
            };
            let mut whole = t.min;
            while rough && whole < t.max && cut(whole + 1).parts(chart, all).len() <= WHOLE_PARTS {
                whole += 1;
            }
            let sharp = ((scale * t.size / 256. / t.transform[0]).log2() - 0.3).ceil();
            let z = (sharp.max(whole as f32) as u8).min(t.max);
            let under = Cut::Photo { url: url.into(), place: place.clone(), z: whole, halve: 0 };
            (cut(z), (rough && z > whole).then_some(under))
        };
        if photo {
            let (want, whole) = shoot(&chart.tiles.as_ref().unwrap().url, !small);
            ready &= self.base.paint(art, &look, want, whole, window);
            self.failed = self.base.tiles.is_empty() && self.base.whole.is_empty() && !self.base.asked.is_empty() && self.base.asked.iter().all(|p| art.failed(p));
        } else if let (Some((address, _)), Some(base)) = (&drawing, &chart.base) {
            let cut = |scale| Cut::Drawn { address: address.clone(), group: base.as_str().into(), scale };
            let rough = (WHOLE_DRAWN * PART / (all[2] - all[0])).min(WHOLE_DRAWN * PART / (all[3] - all[1])) * 0.999;
            ready &= self.base.paint(art, &look, cut(scale), (!small && scale > rough).then(|| cut(rough)), window);
        }
        if group.is_some() || shot.is_some() {
            window.paint_quad(fill(field.bounds(), color(look::GROUND).opacity(0.58)));
            let look = Look { all: paper, seen: seen(paper), ..look };
            if let (Some(group), Some((address, _))) = (group, &drawing) {
                ready &= self.over.paint(art, &look, Cut::Drawn { address: address.clone(), group: group.as_str().into(), scale }, None, window);
            } else if let Some(url) = shot {
                ready &= self.over.paint(art, &look, shoot(url, false).0, None, window);
            }
        } else if self.over.cut.is_some() {
            self.over = Layer::default();
        }
        if ready {
            art.tidy();
        }
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pack::Tiles;

    #[test]
    fn the_map_moves_by_whole_pixels() {
        let f = Field { x: 340., y: 48., w: 901., h: 700., dpr: 1.25 };
        let eye = Eye { u: 12.34, v: -56.78, k: 1.7 }.snapped(&f, [-300., -200., 300., 200.]);
        let [x, y] = eye.screen(&f, -300., -200.).map(|n| n * f.dpr);
        assert!((x - x.round()).abs() < 0.01 && (y - y.round()).abs() < 0.01, "{x} {y}");
        assert!((eye.u - 12.34).abs() < 0.3 && eye.k == 1.7);
        let [u, v] = eye.plan(&f, 500., 300.);
        let back = eye.screen(&f, u, v);
        assert!((back[0] - 500.).abs() < 1e-2 && (back[1] - 300.).abs() < 1e-2);
    }

    #[test]
    fn parts_cover_what_is_seen() {
        let bounds = [[0., 0.], [1000., -1000.]];
        let tiles = Tiles { url: "https://assets.tarkov.dev/m/{z}/{x}/{y}.png".into(), size: 256., transform: [0.25, 0., 0.25, 0.], min: 1, max: 5, bounds };
        let chart = Chart { bounds, tiles: Some(tiles), ..Default::default() };
        let drawn = Cut::Drawn { address: "a".into(), group: "g".into(), scale: 1.02 };
        // Kawałek ma 500 m, więc 600 m w bok to dwa, a w dół jeden.
        let at: Vec<_> = drawn.parts(&chart, [100., 100., 700., 400.]).into_iter().map(|(_, at)| at).collect();
        assert_eq!(at, [[0., 0., 500., 500.], [500., 0., 1000., 500.]]);
        let photo = Cut::Photo { url: chart.tiles.as_ref().unwrap().url.as_str().into(), place: "p".into(), z: 2, halve: 0 };
        // Przy z=2 kwadrat ma 64 jednostki zdjęcia, czyli 256 m. Ujemnych numerów nie ma.
        let all = photo.parts(&chart, [-100., 300., 300., 500.]);
        assert_eq!(all.iter().map(|(p, _)| if let Pic::Photo { url, .. } = p { &url[28..] } else { "" }).collect::<Vec<_>>(), ["2/0/1.png", "2/1/1.png"]);
    }
}
