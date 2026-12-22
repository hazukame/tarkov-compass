// Mapa w oknie: rysunek z tarkov.dev, na nim znaczniki, trasa i Twoja pozycja. Ta sama obsługuje duże okno i minimapę.
// Minimapa zawsze patrzy na Ciebie i pokazuje tylko to, co prowadzi: cel, miejsca questów, wyjścia i skrzynki z rzeczami do questów.
use crate::{
    app::{desk::{Change, Desk}, sight::{FRESH, Me, Spot, Tip}, tracker::Target},
    data::pack::{At, Chart},
    map::{art::{Art, Pic}, geo::{floor_level, from_plan, plan_rect, screen_angle, to_plan}, ground::{Eye, Field, Ground, rect}},
    ui::{look::{self, Pictures, color, shape, side_color}, native::{self, Grip}},
};
use gpui_kit::{prelude::*, *};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::{Duration, Instant}};

const MAX_ZOOM: f32 = 24.;
/// Przybliżenie minimapy w pikselach na metr: na początek, czyli po 75 metrów w każdą stronę, i największe.
const NEAR: f32 = 2.;
const NEAREST: f32 = 10.;
/// Od tego przybliżenia na minimapie jest miejsce na skrzynki i nazwy.
const CLOSE: f32 = 1.2;
/// Ikony mają tyle co na tarkov.dev.
const ICON: f32 = 24.;
const SMALL_ICON: f32 = 16.;
const FLY: Duration = Duration::from_millis(260);
const GLIDE: Duration = Duration::from_millis(120);

/// Miejsca zasłonięte przyciskami. Napis, który by tam wszedł, staje z innej strony znacznika.
pub type Covers = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// Prawy przycisk myszy na mapie.
pub struct OpenMenu {
    pub at: Point<Pixels>,
    pub world: [f32; 2],
    pub spot: Option<Spot>,
}
impl EventEmitter<OpenMenu> for MapView {}

#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    Whole,
    Me,
    Route,
}

struct Edge {
    top: f32,
    side: f32,
    bottom: f32,
}

struct Flight {
    from: Eye,
    to: Eye,
    start: Instant,
    time: Duration,
    /// Punkt okna, który przy przybliżaniu zostaje pod kursorem.
    hold: Option<[f32; 2]>,
}
impl Flight {
    fn now(&self, f: &Field) -> (Eye, bool) {
        let t = (self.start.elapsed().as_secs_f32() / self.time.as_secs_f32()).min(1.);
        if t >= 1. {
            return (self.to, true);
        }
        let e = 1. - (1. - t).powi(3);
        let (a, b) = (self.from, self.to);
        let k = a.k * (b.k / a.k).powf(e);
        let eye = match self.hold {
            Some([x, y]) => {
                let [u, v] = a.plan(f, x, y);
                Eye { u: u - (x - f.x - f.w / 2.) / k, v: v - (y - f.y - f.h / 2.) / k, k }
            }
            None => Eye { u: a.u + (b.u - a.u) * e, v: a.v + (b.v - a.v) * e, k },
        };
        (eye, false)
    }
}

struct Drag {
    from: Point<Pixels>,
    eye: Eye,
    moved: bool,
    /// Minimapę ciągnie się razem z oknem.
    grip: Option<Grip>,
}

pub struct MapView {
    desk: Entity<Desk>,
    art: Entity<Art>,
    mini: bool,
    covers: Covers,
    pub focus: FocusHandle,
    ground: Ground,
    eye: Eye,
    field: Field,
    chart: Option<u8>,
    content: [f32; 4],
    pub whole: bool,
    /// Czy mapa jedzie za Tobą.
    pub follow: bool,
    want: Option<Want>,
    /// Wybrane kółkiem przybliżenie minimapy.
    pub near: f32,
    /// Jej krawędź pod myszą.
    edge: Option<CursorStyle>,
    flight: Option<Flight>,
    drag: Option<Drag>,
    mouse: Option<[f32; 2]>,
    hover: Option<(Spot, Option<Tip>)>,
    /// Ponowne rysowanie: gdy mapa ma się wyostrzyć i gdy pozycja się zestarzeje.
    sharpen: Option<Task<()>>,
    fade: Option<Task<()>>,
    _watch: [Subscription; 3],
}

impl MapView {
    pub fn new(desk: Entity<Desk>, art: Entity<Art>, mini: bool, covers: Covers, cx: &mut Context<Self>) -> Self {
        let watch = [
            cx.subscribe(&desk, |map, _, change, cx| {
                match change {
                    Change::Reset => (map.follow, map.want) = (true, Some(Want::Whole)),
                    Change::Route => map.want = Some(Want::Route),
                    Change::Moved => {
                        if map.follow {
                            map.want = Some(Want::Me);
                        }
                        map.fade_later(cx);
                    }
                }
                cx.notify();
            }),
            cx.observe(&desk, |map, _, cx| {
                map.hover = None;
                map.look_under(cx);
                cx.notify();
            }),
            cx.observe(&art, |_, _, cx| cx.notify()),
        ];
        let near = desk.read(cx).sight.view.settings.minimap_zoom.unwrap_or(NEAR);
        let mut map = MapView {
            desk, art, mini, covers, focus: cx.focus_handle(), ground: Ground::default(), eye: Eye::default(), field: Field::default(), chart: None, content: [0., 0., 1., 1.],
            whole: true, follow: true, want: None, near, edge: None, flight: None, drag: None, mouse: None, hover: None, sharpen: None, fade: None, _watch: watch,
        };
        map.fade_later(cx);
        map
    }

    pub fn failed(&self) -> bool {
        self.ground.failed
    }

    pub fn show(&mut self, want: Want, cx: &mut Context<Self>) {
        self.want = Some(want);
        self.follow = want != Want::Whole;
        cx.notify();
    }

    /// Strzałka szarzeje, gdy pozycja robi się stara.
    fn fade_later(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let Some(age) = desk.sight.view.position.as_ref().map(|p| crate::game::files::now() - p.shot.at).filter(|age| *age < FRESH) else { return };
        let wait = Duration::from_millis((FRESH - age) as u64 + 100);
        self.fade = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
    }

    // --- widok ---

    /// Miejsce na przyciski w rogach, gdy widać całą mapę.
    fn edge(&self) -> Edge {
        if self.mini { Edge { top: 14., side: 14., bottom: 14. } } else { Edge { top: 28., side: 60., bottom: 62. } }
    }
    fn whole_zoom(&self) -> f32 {
        let ([u0, v0, u1, v1], e) = (self.content, self.edge());
        ((self.field.w - 2. * e.side) / (u1 - u0)).min((self.field.h - e.top - e.bottom) / (v1 - v0)).max(0.02)
    }
    fn fit(&self) -> Eye {
        let ([u0, v0, u1, v1], e, k) = (self.content, self.edge(), self.whole_zoom());
        Eye { u: (u0 + u1) / 2., v: (v0 + v1) / 2. - (e.top - e.bottom) / 2. / k, k }
    }
    fn center(&self, [u, v]: [f32; 2], at_least: f32) -> Eye {
        Eye { u, v, k: self.eye.k.max(at_least) }
    }
    /// Pokazuje oba punkty tak, żeby się zmieściły. Na dole leży pasek prowadzenia, a obok celu jego nazwa.
    fn frame(&self, a: [f32; 2], b: [f32; 2]) -> Eye {
        let e = Edge { top: 90., side: 160., bottom: 170. };
        let room = ((self.field.w - 2. * e.side) / (a[0] - b[0]).abs().max(1.)).min((self.field.h - e.top - e.bottom) / (a[1] - b[1]).abs().max(1.));
        let k = room.min(5.).max(self.whole_zoom());
        Eye { u: (a[0] + b[0]) / 2., v: (a[1] + b[1]) / 2. + (e.bottom - e.top) / 2. / k, k }
    }
    fn aim(&self, want: Want, me: Option<[f32; 2]>, target: Option<[f32; 2]>) -> Option<Eye> {
        match (want, me, target) {
            (Want::Whole, ..) => Some(self.fit()),
            (Want::Me, Some(me), _) => Some(self.center(me, 3.)),
            (Want::Route, Some(me), Some(to)) => Some(self.frame(me, to)),
            (Want::Route, None, Some(to)) => Some(self.center(to, 2.2)),
            _ => None,
        }
    }

    fn zoom(&mut self, factor: f32, at: Option<[f32; 2]>, cx: &mut Context<Self>) {
        let f = self.field;
        if f.w < 1. {
            return;
        }
        if self.mini {
            let sight = &self.desk.read(cx).sight;
            // Dalej niż do całej mapy oddalić się nie da, więc kółko w drugą stronę od razu coś zmienia.
            let least = if sight.view.pack.is_some() && (sight.me().is_some() || sight.target().is_some()) { self.whole_zoom() } else { NEAR };
            self.near = (self.near.max(least) * factor * factor).clamp(least, NEAREST.max(least));
            cx.notify();
            return;
        }
        let [x, y] = at.unwrap_or([f.x + f.w / 2., f.y + f.h / 2.]);
        let aimed = self.flight.as_ref().filter(|f| f.hold.is_some()).map_or(self.eye.k, |f| f.to.k);
        let k = (aimed * factor).clamp(self.whole_zoom() * 0.7, MAX_ZOOM);
        let [u, v] = self.eye.plan(&f, x, y);
        let to = Eye { u: u - (x - f.x - f.w / 2.) / k, v: v - (y - f.y - f.h / 2.) / k, k };
        self.whole = false;
        if cx.reduce_motion() {
            (self.eye, self.flight) = (to, None);
        } else {
            self.flight = Some(Flight { from: self.eye, to, start: Instant::now(), time: GLIDE, hold: Some([x, y]) });
        }
        cx.notify();
    }

    fn shift(&mut self, from: Eye, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let [u0, v0, u1, v1] = self.content;
        // Mapy nie da się zgubić za krawędzią okna.
        self.eye = Eye { u: (from.u - dx / from.k).clamp(u0, u1), v: (from.v - dy / from.k).clamp(v0, v1), k: from.k };
        (self.whole, self.follow, self.flight) = (false, false, None);
        cx.notify();
    }

    // --- mysz i klawiatura ---

    pub fn press(&mut self, e: &MouseDownEvent, window: &Window) {
        if e.button == MouseButton::Left {
            self.flight = None;
            self.drag = Some(Drag { from: e.position, eye: self.eye, moved: false, grip: self.mini.then(|| Grip::new(window, e.position)) });
        }
    }

    fn moved(&mut self, e: &MouseMoveEvent, over: bool, window: &Window, cx: &mut Context<Self>) {
        self.mouse = over.then(|| [e.position.x.into(), e.position.y.into()]);
        if let Some(drag) = self.drag.as_mut().filter(|_| e.pressed_button == Some(MouseButton::Left)) {
            let (dx, dy): (f32, f32) = ((e.position.x - drag.from.x).into(), (e.position.y - drag.from.y).into());
            if drag.moved || dx.hypot(dy) >= 4. {
                drag.moved = true;
                let (from, grip) = (drag.eye, drag.grip);
                self.hover = None;
                match grip {
                    Some(grip) => grip.pull(window, e.position, cx),
                    None => self.shift(from, dx, dy, cx),
                }
            }
            return;
        }
        self.drag = None;
        let edge = if self.mini { Grip::new(window, e.position).cursor() } else { None };
        if edge != self.edge {
            self.edge = edge;
            cx.notify();
        }
        self.look_under(cx);
    }

    fn release(&mut self, e: &MouseUpEvent, over: bool, cx: &mut Context<Self>) {
        let at = [e.position.x.into(), e.position.y.into()];
        match e.button {
            MouseButton::Left => {
                if self.drag.take().is_some_and(|d| !d.moved) && over && let Some(spot) = self.hit(at, cx) {
                    // Na minimapie kliknięcie zawsze wybiera cel. Prowadzenie kończy tam przycisk na dole.
                    self.desk.update(cx, |desk, cx| match desk.sight.target_of(&spot) {
                        Some(to) if self.mini => desk.go(Some(to), cx),
                        _ => desk.pick(&spot, cx),
                    });
                }
            }
            MouseButton::Right if over => self.menu(at, cx),
            _ => {}
        }
    }

    fn menu(&mut self, at: [f32; 2], cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        if !desk.ready() {
            return;
        }
        let [u, v] = self.eye.plan(&self.field, at[0], at[1]);
        let world = from_plan(u, v, desk.sight.chart().rotation).map(|n| (n * 10.).round() / 10.);
        let spot = self.hit(at, cx);
        self.hover = None;
        cx.emit(OpenMenu { at: point(px(at[0]), px(at[1])), world, spot });
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        const STEP: f32 = 80.;
        let key = e.keystroke.key.as_str();
        match (key, e.keystroke.key_char.as_deref()) {
            ("left", _) => self.shift(self.eye, STEP, 0., cx),
            ("right", _) => self.shift(self.eye, -STEP, 0., cx),
            ("up", _) => self.shift(self.eye, 0., STEP, cx),
            ("down", _) => self.shift(self.eye, 0., -STEP, cx),
            ("=" | "+", _) | (_, Some("+" | "=")) => self.zoom(1.3, None, cx),
            ("-", _) | (_, Some("-")) => self.zoom(1. / 1.3, None, cx),
            ("menu", _) => self.menu([self.field.x + self.field.w / 2., self.field.y + self.field.h / 2.], cx),
            ("f10", _) if e.keystroke.modifiers.shift => self.menu([self.field.x + self.field.w / 2., self.field.y + self.field.h / 2.], cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Na oddalonej minimapie ikony i nazwy zlałyby się w jedną plamę.
    fn crowded(&self) -> bool {
        self.mini && self.eye.k < CLOSE
    }

    fn hovers(&self, spot: &Spot) -> bool {
        self.hover.as_ref().is_some_and(|(s, _)| s.src == spot.src)
    }

    /// Co leży pod kursorem. Twoje cele i wyjścia wygrywają z ikonami, a to piętro z innymi.
    fn hit(&self, [x, y]: [f32; 2], cx: &App) -> Option<Spot> {
        let sight = &self.desk.read(cx).sight;
        sight.view.pack.as_ref()?;
        let (scene, floor) = (&sight.scene, sight.floor_now());
        let nearest = |list: &[Spot], reach: f32, fits: &dyn Fn(&Spot) -> bool| {
            let far = |s: &Spot| { let [sx, sy] = self.eye.screen(&self.field, s.u, s.v); (sx - x).hypot(sy - y) };
            list.iter().filter(|s| fits(s)).map(|s| (far(s), s)).filter(|(d, _)| *d < reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, s)| s.clone())
        };
        let marks = if self.crowded() { &[] } else { &scene.marks[if self.mini { scene.useful } else { 0 }..] };
        nearest(&scene.points, 16., &|_| true).or_else(|| nearest(&scene.exits, 16., &|_| true))
            .or_else(|| nearest(marks, 13., &|s| s.floor == Some(floor))).or_else(|| nearest(marks, 13., &|s| !self.mini || s.floor.is_none()))
    }

    fn look_under(&mut self, cx: &mut Context<Self>) {
        let spot = self.mouse.and_then(|at| self.hit(at, cx));
        if spot.as_ref().map(|s| s.src) == self.hover.as_ref().map(|(s, _)| s.src) {
            return;
        }
        self.hover = spot.map(|spot| {
            let tip = (!self.mini).then(|| self.desk.read(cx).sight.tip(&spot));
            (spot, tip)
        });
        cx.notify();
    }

    // --- rysowanie ---

    fn paint(&mut self, bounds: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.art.clone();
        let desk = self.desk.read(cx);
        if !desk.ready() {
            return;
        }
        let s = &desk.sight;
        let (pack, scene, chart_no, floor, satellite) = (s.view.pack.clone().unwrap(), s.scene.clone(), s.chart_no(), s.floor_now(), s.view.settings.satellite);
        let (me, target) = (s.me(), s.target().cloned());
        let chart = &pack.charts[chart_no as usize];
        let shapes: Vec<Vec<[f32; 2]>> = {
            let own = scene.points.iter().map(|p| p.src);
            let hovered = self.hover.iter().map(|(s, _)| s.src).filter(|h| !scene.points.iter().any(|p| p.src == *h));
            own.chain(hovered).map(|src| s.shape(src)).filter(|z| z.len() > 2).map(|z| z.iter().map(|[x, z]| to_plan(*x, *z, chart.rotation)).collect()).collect()
        };
        let link = self.hover.as_ref().is_some_and(|(spot, _)| s.target_of(spot).is_some());
        if let Some(edge) = self.edge {
            window.set_window_cursor_style(edge);
        } else if link {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }

        let plan = |at: At| to_plan(at.x, at.z, chart.rotation);
        let moved = self.chart != Some(chart_no);
        let first = self.field.w < 1.;
        if moved {
            (self.chart, self.ground, self.hover, self.flight, self.whole) = (Some(chart_no), Ground::default(), None, None, !self.mini);
        }
        self.field = Field::new(bounds, window.scale_factor());
        self.content = store.update(cx, |art, _| self.ground.content(art, chart));
        let (here, there) = (me.map(|m| plan(m.at)), target.as_ref().map(|t| plan(t.at())));
        let to = if self.mini {
            let aimed = self.flight.as_ref().map_or(self.eye, |f| f.to);
            Some(around(self.fit(), here.or(there), self.near)).filter(|to| *to != aimed)
        } else {
            self.want.take().and_then(|want| {
                let to = self.aim(want, here, there)?;
                self.whole = want == Want::Whole;
                Some(to)
            })
        };
        if let Some(to) = to {
            if moved || first || cx.reduce_motion() {
                self.eye = to;
            } else {
                self.flight = Some(Flight { from: self.eye, to, start: Instant::now(), time: if self.mini { GLIDE } else { FLY }, hold: None });
            }
        }
        if let Some(flight) = &self.flight {
            let (eye, landed) = flight.now(&self.field);
            self.eye = eye;
            if landed {
                self.flight = None;
                self.look_under(cx);
            }
            window.request_animation_frame();
        } else if self.whole {
            self.eye = self.fit();
        }
        let eye = if self.flight.is_some() { self.eye } else { self.eye.snapped(&self.field, plan_rect(chart.bounds, chart.rotation)) };

        let (failed, field) = (self.ground.failed, self.field);
        let wait = store.update(cx, |art, _| self.ground.paint(art, chart, satellite, floor, eye, &field, false, window));
        if failed != self.ground.failed {
            window.request_animation_frame();
        }
        self.sharpen = wait.filter(|_| self.flight.is_none()).map(|wait| cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));

        let mut ink = Ink { map: self, eye, chart, floor, dpr: field.dpr, taken: self.covers.borrow().iter().map(|b| [b.left().into(), b.top().into(), b.right().into(), b.bottom().into()]).collect(), texts: vec![] };
        let names = if scene.names && !self.mini { &chart.labels[..] } else { &[] };
        let me = me.map(|m| (ink.at(plan(m.at)), m));
        let target = target.map(|t| (ink.at(plan(t.at())), t));
        let seen = |list: &'_ [Spot]| -> Vec<(usize, [f32; 2])> { list.iter().enumerate().map(|(i, s)| (i, ink.at([s.u, s.v]))).filter(|(_, at)| ink.near(*at, 40.)).collect() };
        let (points, exits, mut marks) = (seen(&scene.points), seen(&scene.exits), if self.crowded() { vec![] } else { seen(&scene.marks) });
        if self.mini {
            marks.retain(|(i, _)| *i >= scene.useful && scene.marks[*i].floor.is_none_or(|f| f == floor));
        }
        // Cel poza minimapą zastępuje strzałka na jej brzegu.
        let beyond = me.zip(target.as_ref()).and_then(|((from, _), (to, _))| ink.beyond(from, *to));
        ink.taken.extend(beyond.map(|[x, y]| [x - 12., y - 12., x + 12., y + 12.]));

        ink.write(&scene, &points, &exits, &marks, names, me.map(|(at, _)| at), target.as_ref().filter(|_| beyond.is_none()), window);
        store.update(cx, |art, _| ink.marks(&scene, &marks, art, window));
        ink.zones(&shapes, window);
        if let (Some((from, _)), Some((to, _))) = (me, &target) {
            ink.route(from, beyond.unwrap_or(*to), window);
        }
        store.update(cx, |art, _| {
            for (i, at) in &exits {
                ink.stamp(&scene.icons, &scene.exits[*i], *at, ink.side(), 100, art, window);
            }
        });
        for (i, at) in &points {
            if !target.as_ref().is_some_and(|(to, _)| (at[0] - to[0]).hypot(at[1] - to[1]) < 3.) {
                ink.point(&scene.points[*i], *at, window, cx);
            }
        }
        match (beyond, me, &target) {
            (Some(edge), Some((from, _)), _) => ink.arrow(edge, (edge[1] - from[1]).atan2(edge[0] - from[0]), &[[10., 0.], [-6., 9.], [-6., -9.]], look::GO, window),
            (_, _, Some((at, t))) => ink.target(*at, t, window),
            _ => {}
        }
        ink.letters(window, cx);
        if let Some((at, me)) = me {
            ink.me(at, me, window);
        }
    }
}

struct Text {
    text: SharedString,
    x: f32,
    y: f32,
    size: f32,
    weight: FontWeight,
    tint: u32,
}

/// Jak ustawić napis przy znaczniku.
struct Label {
    size: f32,
    weight: FontWeight,
    tint: u32,
    gap: f32,
    center: bool,
    /// Napis musi być, choćby na coś zaszedł.
    always: bool,
    /// Napis staje po przeciwnej stronie niż ten punkt.
    away: Option<[f32; 2]>,
}

fn at(p: [f32; 2]) -> Point<Pixels> {
    point(px(p[0]), px(p[1]))
}
fn circle([x, y]: [f32; 2], r: f32, fill: Hsla, edge: f32, line: Hsla) -> PaintQuad {
    quad(rect(x - r, y - r, 2. * r, 2. * r), px(r), fill, px(edge), line, BorderStyle::Solid)
}
fn stroke(width: f32) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions { line_width: width, line_cap: LineCap::Round, line_join: LineJoin::Round, miter_limit: 4. }))
}
fn draw(path: PathBuilder, paint: Hsla, window: &mut Window) {
    if let Ok(path) = path.build() {
        window.paint_path(path, paint);
    }
}

/// Wszystko, co leży na mapie, w jednej klatce.
struct Ink<'a> {
    map: &'a MapView,
    eye: Eye,
    chart: &'a Chart,
    floor: i32,
    dpr: f32,
    taken: Vec<[f32; 4]>,
    texts: Vec<Text>,
}

impl Ink<'_> {
    fn at(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        self.eye.screen(&self.map.field, u, v)
    }
    fn near(&self, [x, y]: [f32; 2], room: f32) -> bool {
        let f = &self.map.field;
        x > f.x - room && y > f.y - room && x < f.x + f.w + room && y < f.y + f.h + room
    }
    fn side(&self) -> f32 {
        if self.map.mini { SMALL_ICON } else { ICON }
    }

    // --- napisy ---

    /// Najpierw miejsce rezerwuje to, co ważniejsze. Co się nie mieści, pojawi się po przybliżeniu.
    #[allow(clippy::too_many_arguments)]
    fn write(&mut self, scene: &crate::app::sight::Scene, points: &[(usize, [f32; 2])], exits: &[(usize, [f32; 2])], marks: &[(usize, [f32; 2])], names: &[crate::data::pack::Label], me: Option<[f32; 2]>, target: Option<&([f32; 2], Target)>, window: &Window) {
        let small = self.map.mini;
        let mut block = |p: [f32; 2], r: f32| self.taken.push([p[0] - r, p[1] - r, p[0] + r, p[1] + r]);
        me.iter().for_each(|p| block(*p, 14.));
        target.iter().for_each(|(p, _)| block(*p, 14.));
        points.iter().for_each(|(_, p)| block(*p, 10.));
        exits.iter().for_each(|(_, p)| block(*p, 9.));

        let usual = Label { size: 13., weight: FontWeight::SEMIBOLD, tint: look::TEXT, gap: 14., center: false, always: false, away: None };
        if let Some((p, t)) = target && t.kind.as_deref() != Some("point") {
            let gap = if self.climb(self.floor_of(t)) == 0. { 18. } else { 28. };
            self.label(*p, &t.label.clone().into(), Label { size: if small { 13. } else { 15. }, tint: look::GO, gap, always: true, away: me, ..usual }, window);
        }
        let is_target = |p: [f32; 2]| target.is_some_and(|(t, _)| (p[0] - t[0]).hypot(p[1] - t[1]) < 3.);
        // Na minimapie nie ma dymków, za to pod myszą zawsze pokazuje się nazwa.
        let quiet = |s: &Spot| self.map.crowded() && !self.map.hovers(s);
        let plain = |s: &Spot| Label { always: small && self.map.hovers(s), ..usual };
        for (i, p) in exits.iter().filter(|(i, p)| !is_target(*p) && !quiet(&scene.exits[*i])) {
            let exit = &scene.exits[*i];
            self.label(*p, &exit.label.clone().into(), Label { size: if small { 12. } else { 14. }, weight: FontWeight::BOLD, tint: side_color(exit.side), gap: if small { 11. } else { 15. }, ..plain(exit) }, window);
        }
        // Dwa cele tego samego questa w jednym budynku podpisujemy raz.
        let mut signed: Vec<(&Arc<str>, [f32; 2])> = vec![];
        for (i, p) in points.iter().filter(|(i, _)| !quiet(&scene.points[*i])) {
            let spot = &scene.points[*i];
            if is_target(*p) || !spot.signed || signed.iter().any(|(l, s)| **l == spot.label && (s[0] - p[0]).hypot(s[1] - p[1]) < 40.) {
                continue;
            }
            signed.push((&spot.label, *p));
            // Strzałka na inne piętro stoi zaraz za numerem.
            let gap = if self.climb(spot.floor) == 0. { 14. } else { 22. };
            self.label(*p, &spot.label.clone().into(), Label { gap, ..plain(spot) }, window);
        }
        // Nazwy przystanków BTR stoją obok ich ikon, jak na tarkov.dev.
        for (i, p) in marks.iter().filter(|(i, _)| scene.marks[*i].signed && !small || small && self.map.hovers(&scene.marks[*i])) {
            let mark = &scene.marks[*i];
            self.label(*p, &mark.label.clone().into(), Label { size: 12., gap: 15., ..plain(mark) }, window);
        }
        for name in names {
            let p = self.at(to_plan(name.at[0], name.at[1], self.chart.rotation));
            if self.near(p, 40.) {
                self.label(p, &name.text.clone().into(), Label { size: (13. * name.size / 100.).clamp(12., 15.), weight: FontWeight::NORMAL, center: true, ..usual }, window);
            }
        }
    }

    fn label(&mut self, [sx, sy]: [f32; 2], text: &SharedString, l: Label, window: &Window) {
        // Na minimapie nazwa bez widocznego znacznika byłaby tylko uciętym napisem na brzegu.
        if self.map.mini && !self.near([sx, sy], 0.) {
            return;
        }
        let text: SharedString = if text.contains('\n') { text.replace('\n', " ").into() } else { text.clone() };
        let f = &self.map.field;
        let (left, right) = (f.x, f.x + f.w);
        let (w, t) = (f32::from(shape(&text, l.size, l.weight, l.tint, window).width()), l.size * 0.62);
        let mid = (-w / 2.).min(right - w - 4. - sx).max(left + 4. - sx);
        let mut spots = if l.center { vec![[-w / 2., 0., 0., 0.]] } else { vec![[l.gap, 0., 1., 0.], [-l.gap - w, 0., -1., 0.], [mid, -l.gap - t, 0., -1.], [mid, l.gap + t, 0., 1.]] };
        // Nazwa celu staje po przeciwnej stronie niż trasa, żeby linia jej nie przecinała.
        if let Some([ax, ay]) = l.away {
            let along = |s: &[f32; 4]| s[2] * (ax - sx) + s[3] * (ay - sy);
            spots.sort_by(|a, b| along(a).total_cmp(&along(b)));
        }
        // Znacznik, który widać, ma mieć w oknie cały napis.
        let fits = |b: &[f32; 4]| b[0] >= left && b[2] <= right && (b[1] >= f.y && b[3] <= f.y + f.h || !self.near([sx, sy], 0.));
        let free = |b: &[f32; 4]| !self.taken.iter().any(|t| b[0] < t[2] && b[2] > t[0] && b[1] < t[3] && b[3] > t[1]);
        let place = spots.iter().map(|[dx, dy, ..]| (sx + dx, sy + dy)).find_map(|(x, y)| {
            let b = [x - 2., y - t - 1., x + w + 2., y + t + 1.];
            (free(&b) && (l.center || fits(&b))).then_some((x, y, b))
        });
        let (x, y) = match place {
            Some((x, y, b)) => {
                self.taken.push(b);
                (x, y)
            }
            None if l.always => (sx + l.gap, sy),
            None => return,
        };
        self.texts.push(Text { text, x, y, size: l.size, weight: l.weight, tint: l.tint });
    }

    /// Napisy z ciemną obwódką, czytelne na każdym tle.
    fn letters(&self, window: &mut Window, cx: &mut App) {
        const HALO: [[f32; 2]; 8] = [[1.7, 0.], [-1.7, 0.], [0., 1.7], [0., -1.7], [1.2, 1.2], [1.2, -1.2], [-1.2, 1.2], [-1.2, -1.2]];
        for t in &self.texts {
            let height = t.size * 1.4;
            let mut put = |tint: u32, [dx, dy]: [f32; 2], window: &mut Window| {
                let _ = shape(&t.text, t.size, t.weight, tint, window).paint(at([t.x + dx, t.y - height / 2. + dy]), px(height), TextAlign::Left, None, window, cx);
            };
            HALO.iter().for_each(|d| put(look::GROUND, *d, window));
            put(t.tint, [0., 0.], window);
        }
    }

    // --- znaczniki ---

    /// Obrazek znacznika, równo z pikselami ekranu.
    #[allow(clippy::too_many_arguments)]
    fn stamp(&self, icons: &[Arc<str>], spot: &Spot, [x, y]: [f32; 2], side: f32, alpha: u8, art: &mut Art, window: &mut Window) {
        let Some(name) = spot.icon.map(|i| &icons[i as usize]) else { return };
        let pic = Pic::Icon { name: name.clone(), px: (side * self.dpr).round() as u16, outline: !name.starts_with("icon/"), alpha };
        if let Some(image) = art.get(&pic) {
            let (w, d) = (image.size(0).width.0 as f32 / self.dpr, self.dpr);
            let b = rect(((x - w / 2.) * d).round() / d, ((y - w / 2.) * d).round() / d, w, w);
            let _ = window.paint_image(b, b, Corners::default(), image, 0, false);
        }
    }

    /// Ikony z innych pięter są blade i leżą pod spodem.
    fn marks(&self, scene: &crate::app::sight::Scene, marks: &[(usize, [f32; 2])], art: &mut Art, window: &mut Window) {
        for faded in [true, false] {
            window.paint_layer(|window| {
                for (i, at) in marks {
                    let spot = &scene.marks[*i];
                    if spot.floor.is_some_and(|f| f != self.floor) == faded {
                        self.stamp(&scene.icons, spot, *at, self.side(), if faded { 25 } else { 100 }, art, window);
                    }
                }
            });
        }
    }

    /// Strefy questów mają jedno wspólne wypełnienie, więc nakładające się nie rozjaśniają mapy.
    /// Strefa, która zajmuje większość okna, dostaje sam obrys.
    fn zones(&self, shapes: &[Vec<[f32; 2]>], window: &mut Window) {
        let f = &self.map.field;
        let mut fill = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero }));
        let mut line = stroke(1.);
        let mut any = false;
        for shape in shapes {
            let mut s: Vec<[f32; 2]> = shape.iter().map(|p| self.at(*p)).collect();
            let span = |axis: usize| s.iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], p| [a.min(p[axis]), b.max(p[axis])]);
            let ([l, r], [t, b]) = (span(0), span(1));
            if r < f.x || l > f.x + f.w || b < f.y || t > f.y + f.h {
                continue;
            }
            any = true;
            line.add_polygon(&s.iter().map(|p| at(*p)).collect::<Vec<_>>(), true);
            if (r - l) * (b - t) < f.w * f.h / 2. {
                let turn: f32 = (0..s.len()).map(|i| { let (p, q) = (s[i], s[(i + 1) % s.len()]); p[0] * q[1] - q[0] * p[1] }).sum();
                if turn < 0. {
                    s.reverse();
                }
                fill.add_polygon(&s.iter().map(|p| at(*p)).collect::<Vec<_>>(), true);
            }
        }
        if any {
            draw(fill, color(look::TEXT).opacity(0.16), window);
            draw(line, color(look::TEXT).opacity(0.7), window);
        }
    }

    fn route(&self, a: [f32; 2], b: [f32; 2], window: &mut Window) {
        const DASH: f32 = 20.;
        let f = &self.map.field;
        let Some([t0, t1]) = clip(a, b, [f.x - 20., f.y - 20., f.x + f.w + 20., f.y + f.h + 20.]) else { return };
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1.);
        // Kreski liczą się od Ciebie, więc nie płyną, gdy przesuwasz mapę.
        let t0 = (t0 * len / DASH).floor() * DASH / len;
        let on = |t: f32| at([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        for (width, tint, alpha, dash) in [(6., look::GROUND, 0.6, false), (3., look::GO, 1., true)] {
            let mut path = stroke(width);
            if dash {
                path = path.dash_array(&[px(11.), px(9.)]);
            }
            path.move_to(on(t0));
            path.line_to(on(t1));
            draw(path, color(tint).opacity(alpha), window);
        }
    }

    /// Ile wyżej leży to piętro niż Twoje.
    fn climb(&self, floor: Option<i32>) -> f32 {
        floor.map_or(0., |f| floor_level(self.chart, f) - floor_level(self.chart, self.floor))
    }
    /// Cel z innego piętra ma obok strzałkę w górę albo w dół.
    fn off_floor(&self, floor: Option<i32>, [x, y]: [f32; 2], window: &mut Window) -> bool {
        let diff = self.climb(floor);
        if diff == 0. {
            return false;
        }
        let d = if diff > 0. { -1. } else { 1. };
        let points = [[x + 11., y + 5. * d - 6.], [x + 19., y + 5. * d - 6.], [x + 15., y + 11. * d - 6.]].map(at);
        let (mut line, mut fill) = (stroke(2.), PathBuilder::fill());
        line.add_polygon(&points, true);
        fill.add_polygon(&points, true);
        draw(line, color(look::GROUND), window);
        draw(fill, color(look::TEXT), window);
        true
    }

    /// Miejsce questa: kółko z jego numerem z panelu.
    fn point(&self, spot: &Spot, [x, y]: [f32; 2], window: &mut Window, cx: &mut App) {
        let alpha = if self.off_floor(spot.floor, [x, y], window) { 0.6 } else { 1. };
        look::paint_number(spot.number.map(usize::from), at([x, y]), if self.map.mini { 21. } else { 25. }, 2., alpha, window, cx);
    }

    fn floor_of(&self, t: &Target) -> Option<i32> {
        t.y.map(|_| crate::map::geo::floor_at(self.chart, t.at()))
    }
    fn target(&self, p: [f32; 2], t: &Target, window: &mut Window) {
        self.off_floor(self.floor_of(t), [p[0] + 5., p[1]], window);
        window.paint_quad(circle(p, 14.5, transparent_black(), 7., color(look::GROUND)));
        window.paint_quad(circle(p, 12.75, transparent_black(), 3.5, color(look::GO)));
        window.paint_quad(circle(p, 3.5, color(look::GO), 0., transparent_black()));
    }

    fn me(&self, at: [f32; 2], me: Me, window: &mut Window) {
        self.arrow(at, screen_angle(me.heading, self.chart.rotation).to_radians(), &[[0., -15.], [10., 11.], [0., 5.5], [-10., 11.]], if me.old { look::MUTED } else { look::GO }, window);
    }

    /// Kształt obrócony wokół punktu, z ciemną obwódką.
    fn arrow(&self, [x, y]: [f32; 2], turn: f32, shape: &[[f32; 2]], tint: u32, window: &mut Window) {
        let (s, c) = turn.sin_cos();
        let points: Vec<_> = shape.iter().map(|[a, b]| at([x + a * c - b * s, y + a * s + b * c])).collect();
        let (mut line, mut fill) = (stroke(5.), PathBuilder::fill());
        line.add_polygon(&points, true);
        fill.add_polygon(&points, true);
        draw(line, color(look::GROUND), window);
        draw(fill, color(tint), window);
    }

    /// Miejsce na brzegu minimapy, za którym leży cel.
    fn beyond(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
        const ROOM: f32 = 14.;
        let f = &self.map.field;
        let [_, out] = clip(from, to, [f.x + ROOM, f.y + ROOM, f.x + f.w - ROOM, f.y + f.h - ROOM])?;
        (self.map.mini && out < 1.).then(|| [from[0] + (to[0] - from[0]) * out, from[1] + (to[1] - from[1]) * out])
    }
}

/// Na co patrzy minimapa: na Ciebie, a gdy nie wiadomo, gdzie jesteś, na cel. Oddalona do końca pokazuje całą mapę.
fn around(all: Eye, on: Option<[f32; 2]>, near: f32) -> Eye {
    let Some([u, v]) = on else { return Eye { k: all.k * (near / NEAR).max(1.), ..all } };
    let k = near.max(all.k);
    let t = (k / all.k - 1.).min(1.);
    Eye { u: all.u + (u - all.u) * t, v: all.v + (v - all.v) * t, k }
}

/// Kawałek odcinka, który przechodzi przez prostokąt: od i do, w ułamkach jego długości.
fn clip(a: [f32; 2], b: [f32; 2], [l, t, r, d]: [f32; 4]) -> Option<[f32; 2]> {
    let (mut from, mut to) = (0f32, 1f32);
    for (start, step, min, max) in [(a[0], b[0] - a[0], l, r), (a[1], b[1] - a[1], t, d)] {
        if step == 0. {
            if start < min || start > max {
                return None;
            }
            continue;
        }
        let (p, q) = ((min - start) / step, (max - start) / step);
        (from, to) = (from.max(p.min(q)), to.min(p.max(q)));
    }
    (from < to).then_some([from, to])
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Windows nie mówi mapie, że mysz wyszła z okna. GPUI odświeża wtedy całe okno.
        if !native::hovered(window) {
            (self.mouse, self.hover, self.edge) = (None, None, None);
        }
        let view = cx.entity();
        let map = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| view.update(cx, |map, cx| map.paint(bounds, &hitbox, window, cx)));
                listen(&view, hitbox, window);
            },
        ).size_full();

        let dpr = window.scale_factor();
        let tip = self.hover.as_ref().and_then(|(spot, tip)| Some((spot, tip.as_ref()?))).filter(|_| self.drag.as_ref().is_none_or(|d| !d.moved)).map(|(spot, tip)| {
            let f = &self.field;
            let [x, y] = self.eye.screen(f, spot.u, spot.v);
            let (left, up) = (x + 18. + 300. + 8. > f.x + f.w, y > f.y + f.h / 2.);
            let anchor = match (left, up) { (false, false) => Anchor::TopLeft, (true, false) => Anchor::TopRight, (false, true) => Anchor::BottomLeft, (true, true) => Anchor::BottomRight };
            let to = [x + if left { -18. } else { 18. }, y + if up { -18. } else { 18. }];
            let desk = self.desk.clone();
            let content = self.art.update(cx, |art, cx| Pictures { art, dpr, missing: false }.tip(&desk.read(cx).sight, tip));
            deferred(anchored().anchor(anchor).position(at(to)).snap_to_window_with_margin(px(8.)).child(content))
        });
        let ring = self.focus.is_focused(window) && window.last_input_was_keyboard();
        div().id("map").size_full().relative().overflow_hidden().bg(color(look::GROUND)).track_focus(&self.focus).on_key_down(cx.listener(Self::key))
            .role(Role::Application).aria_label("Map. Arrow keys move it, plus and minus zoom, the menu key opens a menu.")
            .child(map).children(tip).when(ring, |d| d.child(div().absolute().inset_0().border_2().border_color(color(look::ACCENT))))
    }
}

fn listen(view: &Entity<MapView>, hitbox: Hitbox, window: &mut Window) {
    macro_rules! on {
        ($event:ty, |$map:ident, $e:ident, $over:ident, $window:ident, $cx:ident| $do:expr) => {{
            let (view, hitbox) = (view.clone(), hitbox.clone());
            window.on_mouse_event(move |$e: &$event, phase, $window, cx| {
                if phase == DispatchPhase::Bubble {
                    let $over = hitbox.is_hovered($window);
                    view.update(cx, |$map, $cx| $do);
                }
            });
        }};
    }
    on!(MouseDownEvent, |map, e, over, window, _cx| if over { map.press(e, window) });
    on!(MouseMoveEvent, |map, e, over, window, cx| map.moved(e, over, window, cx));
    on!(MouseUpEvent, |map, e, over, window, cx| map.release(e, over, cx));
    let view = view.clone();
    window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
            let by = match e.delta {
                ScrollDelta::Lines(p) => p.y * 0.0533,
                ScrollDelta::Pixels(p) => f32::from(p.y) * 0.0016,
            };
            view.update(cx, |map, cx| map.zoom(by.exp(), Some([e.position.x.into(), e.position.y.into()]), cx));
            cx.stop_propagation();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Eye, Field, Flight, GLIDE, NEAR, around, clip};
    use std::time::Instant;

    #[test]
    fn only_the_visible_part_of_a_route_is_drawn() {
        let window = [0., 0., 100., 100.];
        assert_eq!(clip([50., 50.], [50., 60.], window), Some([0., 1.]));
        assert_eq!(clip([-100., 50.], [300., 50.], window), Some([0.25, 0.5]));
        assert_eq!(clip([-10., -10.], [-10., 500.], window), None);
        assert_eq!(clip([-100., 150.], [150., -500.], window), None);
    }

    #[test]
    fn the_minimap_keeps_you_in_the_middle() {
        let all = Eye { u: 500., v: 400., k: 0.5 };
        let me = Some([100., 700.]);
        assert_eq!(around(all, me, NEAR), Eye { u: 100., v: 700., k: NEAR });
        assert_eq!(around(all, me, 0.75), Eye { u: 300., v: 550., k: 0.75 }, "im dalej, tym bliżej środka mapy");
        assert_eq!(around(all, me, 0.1), all);
        assert_eq!((around(all, None, NEAR), around(all, None, 2. * NEAR).k), (all, 1.));
    }

    #[test]
    fn zooming_keeps_the_place_under_the_cursor() {
        let f = Field { x: 340., y: 48., w: 900., h: 700., dpr: 1. };
        let from = Eye { u: 10., v: 20., k: 2. };
        let [u, v] = from.plan(&f, 700., 100.);
        let k = 3.;
        let to = Eye { u: u - (700. - 340. - 450.) / k, v: v - (100. - 48. - 350.) / k, k };
        let flight = Flight { from, to, start: Instant::now() - GLIDE / 3, time: GLIDE, hold: Some([700., 100.]) };
        let (mid, landed) = flight.now(&f);
        let [x, y] = mid.screen(&f, u, v);
        assert!(!landed && mid.k > 2. && mid.k < 3. && (x - 700.).abs() < 0.01 && (y - 100.).abs() < 0.01);
        assert!(Flight { start: Instant::now() - GLIDE, ..flight }.now(&f).1);
    }
}
