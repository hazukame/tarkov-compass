// Minimapa: mały kwadrat zawsze na wierzchu, także nad grą w oknie bez ramki.
// Przesuwa się ją, ciągnąc za dowolne miejsce, a kliknięcie w nią nie zabiera grze fokusu.
use crate::{
    app::desk::Desk,
    map::{art::Art, view::{Covers, MapView, OpenMenu}},
    ui::{look::{self, CROSS, GROUND, PANEL, TEXT, color, icon}, main_window::{Needle, guide, map_menu, next_tick}, menu::Menu, native},
};
use gpui_kit::{prelude::*, *};
use std::time::Duration;

/// Taka sama ramka jak wokół dymków w grze.
const EDGE: u32 = 0x52595a;

pub struct Minimap {
    desk: Entity<Desk>,
    art: Entity<Art>,
    map: Entity<MapView>,
    menu: Entity<Menu>,
    needle: Needle,
    tick: Option<Task<()>>,
    keep: Option<Task<()>>,
    _watch: [Subscription; 4],
}

/// Otwiera minimapę albo ją zamyka.
pub fn toggle(desk: &Entity<Desk>, art: &Entity<Art>, cx: &mut App) {
    let (desk, art) = (desk.clone(), art.clone());
    // Zamyka ją też jej własny przycisk, a okna nie da się zamknąć, dopóki samo obsługuje kliknięcie.
    cx.defer(move |cx| switch(desk, art, cx));
}

fn switch(desk: Entity<Desk>, art: Entity<Art>, cx: &mut App) {
    if let Some(open) = desk.update(cx, |desk, cx| { cx.notify(); desk.mini.take() }) && open.update(cx, |_, window, _| window.remove_window()).is_ok() {
        return;
    }
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some("Tarkov Compass: minimap".into()), appears_transparent: true, traffic_light_position: None }),
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        focus: false,
        show: false,
        ..Default::default()
    };
    let (own, saved) = (desk.clone(), desk.read(cx).sight.view.settings.minimap);
    let opened = open_window(options, cx, move |window, cx| {
        native::float(window, saved, cx);
        cx.new(|cx| Minimap::new(own, art, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok((window, _)) = opened.await {
            desk.update(cx, |desk, cx| {
                desk.mini = Some(window);
                cx.notify();
            });
        }
    }).detach();
}

impl Minimap {
    fn new(desk: Entity<Desk>, art: Entity<Art>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let map = cx.new(|cx| MapView::new(desk.clone(), art.clone(), true, Covers::default(), cx));
        let menu = cx.new(|cx| Menu::new(window, cx));
        let watch = [
            cx.observe(&desk, |mini, _, cx| {
                mini.keep_time(cx);
                cx.notify();
            }),
            cx.subscribe_in(&map, window, |mini, map, e: &OpenMenu, window, cx| {
                let items = map_menu(&mini.desk, map, &mini.art, e, true, cx);
                mini.menu.update(cx, |menu, cx| menu.open(items, e.at, px(180.), window, cx));
            }),
            cx.observe_in(&map, window, |mini, _, window, cx| mini.keep_later(window, cx)),
            cx.observe_window_bounds(window, Self::keep_later),
        ];
        let mut mini = Minimap { desk, art, map, menu, needle: Needle::default(), tick: None, keep: None, _watch: watch };
        mini.keep_time(cx);
        mini
    }

    fn keep_time(&mut self, cx: &mut Context<Self>) {
        // W minimapie nie ma zegara, więc tyka tylko pasek prowadzenia.
        let wait = self.desk.read(cx).sight.view.target.as_ref().and_then(|_| next_tick(self.desk.read(cx)));
        self.tick = wait.map(|wait| cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(wait.max(Duration::from_secs(1))).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }));
    }

    /// Miejsce, rozmiar i przybliżenie zostają na następny raz.
    fn keep_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update_in(cx, |mini, window, cx| {
                let (near, now) = (Some(mini.map.read(cx).near), &mini.desk.read(cx).sight.view.settings);
                let place = if cfg!(feature = "driver") { now.minimap } else { native::spot(window).map(|p| p.map(|n| n as f32)) };
                if (now.minimap, now.minimap_zoom) != (place, near) {
                    mini.desk.update(cx, |desk, cx| desk.set(cx, |s| (s.minimap, s.minimap_zoom) = (place, near)));
                }
            });
        }));
    }
}

impl Render for Minimap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hovered = native::hovered(window);
        if !hovered {
            self.menu.update(cx, |menu, cx| menu.close(window, cx));
        }
        let (desk, art) = (self.desk.clone(), self.art.clone());
        let close = hovered.then(|| look::quiet("close").absolute().top(px(8.)).right(px(8.)).size(px(24.)).bg(color(PANEL)).accessibility_label("Close the minimap").child(icon(CROSS, 16., TEXT)).on_click(move |_, _, cx| toggle(&desk, &art, cx)));
        let strip = guide(&self.desk, &mut self.needle, true, true, window, cx).or_else(|| {
            let desk = self.desk.read(cx);
            (desk.ready() && desk.sight.me().is_none()).then(|| div().px(px(10.)).py(px(6.)).bg(color(PANEL)).child(look::small(desk.sight.ask("see where you are"))))
        });
        let press = cx.listener(|mini, e, window, cx| mini.map.update(cx, |map, _| map.press(e, window)));
        div().size_full().relative().flex().flex_col().border_1().border_color(rgb(EDGE)).bg(color(GROUND)).text_color(color(TEXT)).font_family(look::family()).text_size(px(14.)).line_height(relative(1.45))
            .child(div().relative().flex_1().min_h_0().overflow_hidden().child(self.map.clone().cached(StyleRefinement::default().size_full())))
            .children(strip.map(|s| s.flex_none().on_mouse_down(MouseButton::Left, press))).children(close).child(self.menu.clone())
    }
}
