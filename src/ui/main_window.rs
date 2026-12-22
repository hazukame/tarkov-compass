// Główne okno: pasek na górze, panel, mapa i to, co na niej leży.
use crate::{
    app::{desk::Desk, sight::FRESH, tracker::{Phase, Status}},
    data::pack::At,
    game::files::now,
    map::{art::Art, ground::{Eye, Field, Ground}, view::{Covers, MapView, OpenMenu, Want}},
    ui::{look::{self, ACCENT, BAR, CARET_DOWN, CROSS, GO, GROUND, HOVER, LIST, MINIMAP, MUTED, PANEL, RADIUS, RAISED, TEXT, color, icon, lift}, menu::{Item, Menu, opener}, minimap, native, panel::Panel, setup::{Accounts, Folders, Setup}},
};
use gpui_kit::{base::Button, prelude::*, *};
use std::time::{Duration, Instant};

const PANEL_WIDTH: f32 = 340.;
/// Poniżej tej szerokości okna panel leży na mapie, a nie obok niej.
const NARROW: f32 = 760.;
/// Poniżej tej szerokości mapy pasek prowadzenia jest krótszy i stoi nad przyciskami w rogach.
const TIGHT: f32 = 700.;

pub fn numbers(d: Div) -> Div {
    d.font_features(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
}

// --- pasek prowadzenia, ten sam w dużym oknie i w minimapie ---

/// Igła obraca się krótszą stroną.
pub struct Needle {
    from: f32,
    to: f32,
    start: Instant,
}
impl Default for Needle {
    fn default() -> Self {
        Needle { from: 0., to: 0., start: Instant::now() }
    }
}
impl Needle {
    const TIME: f32 = 0.3;
    fn angle(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / Self::TIME).min(1.);
        self.from + (self.to - self.from) * (1. - (1. - t).powi(3))
    }
    fn point_at(&mut self, turn: f32, still: bool, window: &Window) -> f32 {
        let step = (turn - self.to + 540.).rem_euclid(360.) - 180.;
        if step.abs() > 0.01 {
            let now = self.angle();
            *self = Needle { from: if still { self.to + step } else { now }, to: self.to + step, start: Instant::now() };
        }
        if self.start.elapsed().as_secs_f32() < Self::TIME && self.from != self.to {
            window.request_animation_frame();
        }
        self.angle()
    }
}

pub fn guide(desk: &Entity<Desk>, needle: &mut Needle, small: bool, tight: bool, window: &Window, cx: &App) -> Option<Div> {
    let d = desk.read(cx);
    let g = d.ready().then(|| d.sight.guide())??;
    let side = if small { 20. } else { 38. };
    let arrow = g.turn.map(|turn| {
        let angle = needle.point_at(turn, cx.reduce_motion(), window);
        svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><path d="M24 4 39 42 24 33 9 42Z"/></svg>"#).size(px(side)).flex_none().text_color(color(if g.old { MUTED } else { GO })).with_transformation(Transformation::rotate(radians(angle.to_radians())))
    });
    // W minimapie odległość i kierunek stoją w jednym wierszu.
    let line = small && arrow.is_some();
    let words = numbers(div()).flex().when(small, |d| d.flex_1().min_w_0()).map(|d| if line { d.items_baseline().gap(px(8.)) } else { d.flex_col() })
        .child(div().when(line, |d| d.flex_none()).text_size(px(if small { 16. } else { 24. })).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.15)).text_color(color(if g.old { TEXT } else { GO })).child(g.big))
        .when(!g.small.is_empty(), |d| d.child(div().when(line, |d| d.flex_1().truncate()).when(small, |d| d.text_size(look::SMALL).line_height(relative(1.25))).when(!small && !tight, |d| d.whitespace_nowrap()).child(g.small)));
    let about = (!small && !tight).then(|| numbers(div()).flex().flex_col().min_w_0().ml(px(6.)).child(div().truncate().child(g.label)).when(!g.age.is_empty(), |d| d.child(look::note(g.age).whitespace_nowrap())));
    let act = |id: &'static str, text: &'static str| look::button(id, text).flex_none().min_h(px(if small { 26. } else { 34. })).px(px(if small { 9. } else { 12. }));
    let (a, b, c) = (desk.clone(), desk.clone(), desk.clone());
    let done = g.done.map(|goal| act("done", "Done").on_click(move |_, _, cx| a.update(cx, |desk, cx| desk.act(cx, |core| core.set_goal(&goal, true)))));
    let show = (!g.here).then(|| act("show-target", "Show the map").on_click(move |_, _, cx| b.update(cx, |desk, cx| desk.show_target(cx))));
    let stop = look::quiet("stop").size(px(if small { 24. } else { 34. })).flex_none().accessibility_label("Stop guiding").tooltip(look::hint("Stop guiding")).child(icon(CROSS, if small { 16. } else { 20. }, MUTED)).on_click(move |_, _, cx| c.update(cx, |desk, cx| desk.go(None, cx)))
        .when(small && !native::hovered(window), |b| b.invisible());
    Some(div().flex().items_center().gap(px(if small { 8. } else { 14. })).pl(px(if small { 10. } else { 16. })).py(px(if small { 4. } else { 10. })).pr(px(if small { 4. } else { 10. })).bg(color(PANEL))
        .children(arrow).child(words).children(about).children(done).children(show).child(stop))
}

/// Jak długo można czekać z następnym odświeżeniem zegara i paska prowadzenia.
pub fn next_tick(desk: &Desk) -> Option<Duration> {
    let view = &desk.sight.view;
    let clock = view.raid.started.filter(|_| view.raid.phase == Phase::Raid).map(|t| 1000 - (now() - t).rem_euclid(1000));
    let guide = view.target.as_ref().and(view.position.as_ref()).map(|p| if now() - p.shot.at < FRESH { 1000 } else { 30_000 });
    clock.into_iter().chain(guide).min().map(|ms| Duration::from_millis(ms as u64 + 5))
}

/// Pozycje menu pod prawym przyciskiem na mapie.
pub fn map_menu(desk: &Entity<Desk>, map: &Entity<MapView>, art: &Entity<Art>, e: &OpenMenu, small: bool, cx: &App) -> Vec<Item> {
    let sight = &desk.read(cx).sight;
    let act = |change: Box<dyn Fn(&mut Desk, &mut Context<Desk>)>| {
        let desk = desk.clone();
        move |_: &mut Window, cx: &mut App| desk.update(cx, |desk, cx| change(desk, cx))
    };
    let target = e.spot.as_ref().and_then(|s| Some((s.label.clone(), sight.target_of(s)?)));
    let mut items = vec![match &target {
        Some((label, to)) => {
            let to = to.clone();
            Item::new(format!("Go to: {label}"), act(Box::new(move |desk, cx| desk.go(Some(to.clone()), cx))))
        }
        None => {
            let to = sight.target_at(At { x: e.world[0], y: None, z: e.world[1] }, "Your point".into(), "point");
            Item::new("Go here", act(Box::new(move |desk, cx| desk.go(Some(to.clone()), cx))))
        }
    }];
    items.push(if sight.view.target.is_some() { Item::new("Stop guiding", act(Box::new(|desk, cx| desk.go(None, cx)))) } else { Item::dead("Stop guiding") });
    if let Some((quest, goal)) = target.and_then(|(_, t)| Some((t.quest_id?, t.goal_id?))) {
        items.push(if sight.pack().quest_no(&quest).is_some_and(|q| sight.is_active(q)) {
            Item::new("Mark this objective as done", act(Box::new(move |desk, cx| desk.act(cx, |core| core.set_goal(&goal, true)))))
        } else {
            Item::new("Add this quest to the list", act(Box::new(move |desk, cx| desk.act(cx, |core| core.set_quest(&quest, Status::Active)))))
        });
    }
    // W dużym oknie piętra są na wierzchu, w minimapie nie ma na nie miejsca.
    if small && !sight.chart().floors.is_empty() {
        items.extend([Item::Line, Item::Title("Floor"), Item::choice("Auto", sight.floor.is_none(), act(Box::new(|desk, cx| desk.pick_floor(None, cx))))]);
        items.extend(sight.floors().into_iter().map(|(f, name)| Item::choice(name.to_owned(), sight.floor == Some(f), act(Box::new(move |desk, cx| desk.pick_floor(Some(f), cx))))));
    }
    items.push(Item::Line);
    if !small {
        let map = map.clone();
        items.push(Item::new("Whole map", move |_, cx| map.update(cx, |map, cx| map.show(Want::Whole, cx))));
    }
    let (desk, art) = (desk.clone(), art.clone());
    let open = desk.read(cx).mini.is_some();
    items.push(Item::new(if open { "Close the minimap" } else { "Open the minimap" }, move |_, cx| minimap::toggle(&desk, &art, cx)));
    items
}

// --- miniatura w rogu ---

/// Pokazuje to, na co przełączy kliknięcie: zdjęcia albo rysunek.
struct Thumb {
    desk: Entity<Desk>,
    art: Entity<Art>,
    ground: Ground,
    chart: Option<u8>,
    _watch: [Subscription; 2],
}
impl Thumb {
    fn new(desk: Entity<Desk>, art: Entity<Art>, cx: &mut Context<Self>) -> Self {
        let watch = [cx.observe(&desk, |_, _, cx| cx.notify()), cx.observe(&art, |_, _, cx| cx.notify())];
        Thumb { desk, art, ground: Ground::default(), chart: None, _watch: watch }
    }
    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let desk = self.desk.read(cx);
        if !desk.ready() {
            return;
        }
        let (pack, no, satellite) = (desk.sight.view.pack.clone().unwrap(), desk.sight.chart_no(), !desk.sight.view.settings.satellite);
        let (chart, field) = (&pack.charts[no as usize], Field::new(bounds, window.scale_factor()));
        if self.chart.replace(no) != Some(no) {
            self.ground = Ground::default();
        }
        self.art.clone().update(cx, |art, _| {
            let [u0, v0, u1, v1] = self.ground.content(art, chart);
            let eye = Eye { u: (u0 + u1) / 2., v: (v0 + v1) / 2., k: (field.w / (u1 - u0)).max(field.h / (v1 - v0)) };
            window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| self.ground.paint(art, chart, satellite, -1, eye, &field, true, window));
        });
    }
}
impl Render for Thumb {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        canvas(|_, _, _| {}, move |bounds, _, window, cx| me.update(cx, |thumb, cx| thumb.paint(bounds, window, cx))).size_full()
    }
}

// --- okno ---

pub struct MainWindow {
    desk: Entity<Desk>,
    art: Entity<Art>,
    map: Entity<MapView>,
    panel: Entity<Panel>,
    setup: Entity<Setup>,
    thumb: Entity<Thumb>,
    menu: Entity<Menu>,
    covers: Covers,
    floors: ScrollHandle,
    needle: Needle,
    /// Dane nie wczytały się od razu, więc warto powiedzieć, na co czekamy.
    late: bool,
    tick: Option<Task<()>>,
    keep: Option<Task<()>>,
    _watch: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(desk: Entity<Desk>, art: Entity<Art>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let covers = Covers::default();
        let map = cx.new(|cx| MapView::new(desk.clone(), art.clone(), false, covers.clone(), cx));
        let menu = cx.new(|cx| Menu::new(window, cx));
        let folders = cx.new(|cx| Folders::new(desk.clone(), cx));
        let accounts = cx.new(|cx| Accounts::new(desk.clone(), window, cx));
        let setup = cx.new(|cx| Setup::new(desk.clone(), folders.clone(), accounts.clone(), cx));
        let panel = cx.new(|cx| Panel::new(desk.clone(), art.clone(), menu.clone(), folders, accounts, window, cx));
        let thumb = cx.new(|cx| Thumb::new(desk.clone(), art.clone(), cx));
        let watch = vec![
            cx.observe(&desk, |shell, _, cx| {
                shell.keep_time(cx);
                cx.notify();
            }),
            cx.subscribe_in(&map, window, |shell, map, e: &OpenMenu, window, cx| {
                let items = map_menu(&shell.desk, map, &shell.art, e, false, cx);
                shell.menu.update(cx, |menu, cx| menu.open(items, e.at, px(200.), window, cx));
            }),
            cx.observe_window_bounds(window, |shell, window, cx| {
                shell.keep = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    let _ = this.update_in(cx, |shell, window, cx| shell.keep_place(window, cx));
                }));
            }),
        ];
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |shell: &mut MainWindow, cx| {
                shell.late = true;
                cx.notify();
            });
        }).detach();
        let mut shell = MainWindow { desk, art, map, panel, setup, thumb, menu, covers, floors: ScrollHandle::new(), needle: Needle::default(), late: false, tick: None, keep: None, _watch: watch };
        shell.keep_time(cx);
        shell
    }

    /// Zegar rajdu i wiek pozycji zmieniają się same.
    fn keep_time(&mut self, cx: &mut Context<Self>) {
        self.tick = next_tick(self.desk.read(cx)).map(|first| cx.spawn(async move |this, cx| {
            let mut wait = Some(first);
            while let Some(time) = wait {
                cx.background_executor().timer(time).await;
                let Ok(next) = this.update(cx, |shell, cx| {
                    cx.notify();
                    next_tick(shell.desk.read(cx))
                }) else { return };
                wait = next;
            }
        }));
    }

    /// Zapamiętuje, gdzie stoi okno. Okna testowe stoją poza ekranem, więc ich to nie dotyczy.
    pub fn keep_place(&mut self, window: &Window, cx: &mut Context<Self>) {
        if cfg!(feature = "driver") {
            return;
        }
        let place = window.window_bounds();
        let maximized = matches!(place, WindowBounds::Maximized(_));
        let b = place.get_bounds();
        let b = [b.left(), b.top(), b.size.width, b.size.height].map(f32::from);
        self.desk.update(cx, |desk, cx| {
            let s = &desk.sight.view.settings;
            if s.window != Some(b) || s.maximized != maximized {
                desk.set(cx, |s| (s.window, s.maximized) = (Some(b), maximized));
            }
        });
    }

    // --- pasek na górze ---

    fn bar(&self, ready: bool, wide: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let sight = &self.desk.read(cx).sight;
        let quiet = |id: &'static str| look::quiet(id).occlude().h(px(36.)).min_w(px(36.)).px(px(8.)).gap(px(8.)).flex_none();
        let mut left = div().flex().flex_1().min_w_0().items_center().gap(px(12.));
        let mut right = div().flex().flex_none().items_center();
        if ready {
            let hidden = sight.view.settings.panel_hidden;
            let title = if hidden { "Show the panel" } else { "Hide the panel" };
            left = left.child(quiet("to-panel").accessibility_label(title).aria_expanded(!hidden).tooltip(look::hint(title)).child(icon(LIST, 20., TEXT)).on_click(cx.listener(|shell, _, _, cx| shell.desk.update(cx, |desk, cx| desk.set(cx, |s| s.panel_hidden ^= true)))));
            let pack = sight.pack();
            let main = |map: usize| pack.main_map(pack.maps[map].chart.unwrap_or(0));
            let here = main(sight.map_no());
            let maps: Vec<(String, String, bool)> = sight.maps().into_iter().map(|m| (pack.maps[m].id.clone(), pack.maps[m].name.clone(), m == here)).collect();
            let (menu, desk, name) = (self.menu.clone(), self.desk.clone(), pack.maps[here].name.clone());
            let button = quiet("map-name").flex_shrink_1().min_w_0().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).accessibility_label(format!("Map: {name}")).child(div().truncate().child(name)).child(icon(CARET_DOWN, 16., MUTED));
            left = left.child(opener(button, move |place, window, cx| {
                let items = maps.iter().map(|(id, name, on)| {
                    let (desk, id) = (desk.clone(), id.clone());
                    Item::choice(name.clone(), *on, move |_, cx| desk.update(cx, |desk, cx| desk.pick_map(Some(id.clone()), cx)))
                }).collect();
                menu.update(cx, |menu, cx| menu.open(items, point(place.left(), place.bottom() + px(4.)), px(220.), window, cx));
            }));
            let (raid, elsewhere) = sight.raid_text();
            left = left.child(div().flex().min_w_0().gap(px(8.)).text_color(color(MUTED)).child(div().truncate().child(raid))
                .when(elsewhere, |d| d.child(look::link("show-raid", "Show").occlude().on_click(cx.listener(|shell, _, _, cx| shell.desk.update(cx, |desk, cx| desk.pick_map(None, cx)))))));
            left = left.children(sight.clock().filter(|_| wide).map(|c| numbers(div()).flex_none().child(c)));
            let open = self.desk.read(cx).mini.is_some();
            right = right.child(quiet("to-mini").px(px(12.)).mr(px(4.)).aria_expanded(open).when(open, |b| b.bg(color(RAISED))).child(icon(MINIMAP, 20., TEXT)).child("Minimap").on_click(cx.listener(|shell, _, _, cx| minimap::toggle(&shell.desk, &shell.art, cx))));
        } else {
            left = left.child(div().pl(px(8.)).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("Tarkov Compass"));
        }
        let big = window.is_maximized();
        div().id("bar").window_control_area(WindowControlArea::Drag).flex_none().flex().items_center().h(px(48.)).pl(px(8.)).bg(color(BAR)).child(left).child(right)
            .child(caption("Minimize", '\u{e921}', WindowControlArea::Min, 48.)).child(caption(if big { "Restore" } else { "Maximize" }, if big { '\u{e923}' } else { '\u{e922}' }, WindowControlArea::Max, 48.)).child(caption("Close", '\u{e8bb}', WindowControlArea::Close, 48.))
    }

    // --- to, co leży na mapie ---

    /// Kawałek panelu na mapie. Mapa omija go ze swoimi napisami.
    fn over(&self) -> Div {
        let covers = self.covers.clone();
        div().absolute().occlude().child(canvas(move |b, _, _| covers.borrow_mut().push(b), |_, _, _, _| {}).absolute().inset_0())
    }
    fn group(&self) -> Div {
        self.over().flex().gap(px(2.)).p(px(3.)).rounded(RADIUS).bg(color(PANEL)).shadow(lift())
    }

    fn floor_list(&self, room: Pixels, cx: &App) -> Option<Div> {
        let sight = &self.desk.read(cx).sight;
        if sight.chart().floors.is_empty() {
            return None;
        }
        let now = sight.floor_now();
        let row = |to: Option<i32>, name: &str, current: bool| {
            let (on, desk) = (sight.floor == to, self.desk.clone());
            small_button(SharedString::from(format!("floor-{name}")), on).w_full().justify_start().accessibility_label(format!("Floor: {name}")).when(current, |b| b.text_color(color(ACCENT)))
                .child(name.to_owned()).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.pick_floor(to, cx)))
        };
        let rows = std::iter::once(row(None, "Auto", false)).chain(sight.floors().into_iter().map(|(f, name)| row(Some(f), name, f == now)));
        Some(self.group().top(px(12.)).right(px(12.)).child(div().id("floors").flex().flex_col().gap(px(2.)).max_h(room - px(82.)).overflow_y_scroll().track_scroll(&self.floors).children(rows)))
    }

    fn tools(&self, cx: &App) -> Div {
        let (me, map) = (self.desk.read(cx).sight.me().is_some(), self.map.read(cx));
        let show = |id: &'static str, text: &'static str, on: bool, want| {
            let map = self.map.clone();
            small_button(id, on).child(text).on_click(move |_, _, cx| map.update(cx, |map, cx| map.show(want, cx)))
        };
        let find = show("find-me", "Find me", me && map.follow && !map.whole, Want::Me).disabled(!me).when(!me, |b| b.tooltip(look::hint("Take a screenshot in the game first")));
        self.group().right(px(12.)).bottom(px(12.)).child(find).child(show("whole-map", "Whole map", false, Want::Whole))
    }

    /// Przycisk satelity w rogu, jak w Mapach Google. Część map ma tylko rysunek albo tylko zdjęcia.
    fn corner(&self, tight: bool, cx: &App) -> Div {
        let sight = &self.desk.read(cx).sight;
        let (chart, satellite, desk) = (sight.chart(), sight.view.settings.satellite, self.desk.clone());
        let author = chart.author.as_deref().unwrap_or("community");
        let author = if author.to_lowercase().contains("tarkov.dev") { String::new() } else { format!("{author}, ") };
        let name = if satellite { "Map" } else { "Satellite" };
        let button = (chart.svg.is_some() && chart.tiles.is_some()).then(|| self.over().relative().size(px(76.)).rounded(RADIUS).shadow(lift()).child(
            look::quiet("to-photo").size_full().bg(color(PANEL)).group("photo").accessibility_label(if satellite { "Switch to the drawn map" } else { "Switch to satellite photos" })
                .child(div().absolute().inset(px(2.)).bg(color(GROUND)).child(self.thumb.clone().cached(StyleRefinement::default().size_full())))
                .child(div().absolute().left(px(2.)).right(px(2.)).bottom(px(2.)).pt(px(1.)).pb(px(2.)).flex().justify_center().text_size(px(12.)).bg(color(GROUND).opacity(0.8)).group_hover("photo", |s| s.bg(color(RAISED))).child(name))
                .child(div().absolute().inset_0().rounded(RADIUS).border_2().border_color(color(PANEL)))
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| s.satellite ^= true))),
        ));
        let credit = (!tight).then(|| self.over().relative().px(px(7.)).py(px(1.)).rounded(px(4.)).bg(color(GROUND).opacity(0.8)).text_size(px(12.)).text_color(color(MUTED)).child(format!("Map: {author}tarkov.dev, CC BY-NC-SA 4.0")));
        div().absolute().left(px(12.)).bottom(px(12.)).flex().items_end().gap(px(8.)).children(button).children(credit)
    }

    fn notice(&self, ready: bool, cx: &App) -> Option<Div> {
        let view = &self.desk.read(cx).sight.view;
        let text = if ready {
            if !self.map.read(cx).failed() {
                return None;
            }
            "Couldn't download this map from tarkov.dev. Trying again soon.".to_owned()
        } else if !self.late {
            return None;
        } else if let Some(e) = &view.data_error {
            format!("Can't download data from tarkov.dev ({e}). Trying again every 15 seconds.")
        } else if view.pack.is_none() {
            "Downloading maps and quests from tarkov.dev. The first time takes a few seconds.".to_owned()
        } else {
            "Reading the game logs…".to_owned()
        };
        Some(div().absolute().top(px(12.)).left_0().right_0().flex().justify_center().child(self.over().relative().max_w(px(440.)).mx(px(12.)).px(px(16.)).py(px(10.)).rounded(RADIUS).bg(color(PANEL)).shadow(lift()).text_center().child(text)))
    }
}

/// Mały przycisk w grupie na mapie. Wybrany ma tło.
fn small_button(id: impl Into<ElementId>, on: bool) -> Button {
    look::quiet(id).selected(on).flex_none().min_h(px(30.)).px(px(12.)).rounded(px(4.)).text_color(color(if on { TEXT } else { MUTED })).when(on, |b| b.bg(color(RAISED)))
        .hover(|s| s.bg(color(RAISED)).text_color(color(TEXT))).styles(|s| s.disabled(|s| s.opacity(0.45)))
}

/// Przycisk systemowy okna. Klika go sam Windows, więc działa też układanie okien.
pub fn caption(name: &'static str, glyph: char, area: WindowControlArea, height: f32) -> Stateful<Div> {
    let close = area == WindowControlArea::Close;
    div().id(name).role(Role::Button).aria_label(name).occlude().window_control_area(area).flex_none().flex().items_center().justify_center().w(px(if height < 40. { 36. } else { 46. })).h(px(height)).font_family("Segoe MDL2 Assets").text_size(px(10.)).text_color(color(TEXT))
        .hover(move |s| if close { s.bg(rgb(0xc42b1c)).text_color(white()) } else { s.bg(color(HOVER)) }).child(glyph.to_string())
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Przyciski na mapie zgłoszą się tu znowu, zanim mapa zacznie rysować napisy.
        self.covers.borrow_mut().clear();
        let desk = self.desk.read(cx);
        let settings = &desk.sight.view.settings;
        let (set_up, ready) = (settings.set_up, desk.ready() && settings.set_up);
        let size = window.viewport_size();
        let wide = f32::from(size.width) >= NARROW;
        let panel = set_up && !settings.panel_hidden;
        let map_width = f32::from(size.width) - if panel && wide { PANEL_WIDTH } else { 0. };
        let tight = map_width < TIGHT;
        let root = div().size_full().flex().flex_col().bg(color(GROUND)).text_color(color(TEXT)).font_family(look::family()).text_size(px(14.)).line_height(relative(1.45)).child(self.bar(ready, wide, window, cx));
        if !set_up {
            return root.child(div().flex_1().min_h_0().child(self.setup.clone()));
        }

        let guide = guide(&self.desk, &mut self.needle, false, tight, window, cx).map(|g| {
            div().absolute().left(px(12.)).right(px(12.)).bottom(px(if tight { 100. } else { 60. })).flex().justify_center()
                .child(self.over().relative().max_w_full().rounded(RADIUS).overflow_hidden().shadow(lift()).child(g))
        });
        let mut map = div().relative().flex_1().min_w_0().h_full().overflow_hidden().child(self.map.clone().cached(StyleRefinement::default().size_full()));
        if ready {
            map = map.children(self.floor_list(size.height - px(48.), cx)).child(self.corner(tight, cx)).child(self.tools(cx)).children(guide);
        }
        map = map.children(self.notice(ready, cx));
        let panel = panel.then(|| {
            let style = StyleRefinement::default().w(px(PANEL_WIDTH).min(size.width)).h_full().flex_none();
            let panel = self.panel.clone().cached(style);
            if wide { panel.into_any_element() } else { div().absolute().occlude().top_0().bottom_0().left_0().shadow(lift()).child(panel).into_any_element() }
        });
        let body = div().relative().flex().flex_1().min_h_0();
        root.child(if wide { body.children(panel).child(map) } else { body.child(map).children(panel) }).child(self.menu.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::Needle;
    use std::time::Instant;

    #[test]
    fn needle_takes_the_shorter_way() {
        let step = |from: f32, turn: f32| (turn - from + 540.).rem_euclid(360.) - 180.;
        assert_eq!([step(170., -170.), step(-170., 170.), step(10., 40.), step(725., 0.)], [20., -20., 30., -5.]);
        let n = Needle { from: 0., to: 90., start: Instant::now() - std::time::Duration::from_secs(1) };
        assert_eq!(n.angle(), 90.);
    }
}
