// Zakładka z cenami: szukanie ceny oraz poziom i lojalność, od których ona zależy.
use crate::{
    app::desk::Desk,
    game::files::to_clock,
    map::art::Art,
    prices::rules::{Access, BUYERS, Good, Goods, roubles},
    ui::{look::{self, BAD, CARET_DOWN, HOVER, MUTED, Pictures, RAISED, TEXT, color, icon, note, part, state, tick}, main_window::numbers, menu::{Item, Menu, opener}, setup::{field, field_box}},
};
use gpui_kit::{base::{CheckboxState, input::{InputEvent, InputState}}, prelude::*, *};

/// Pola po prawej stronie mają jedną szerokość, więc stoją w jednej kolumnie.
const FIELD: Pixels = px(112.);

pub struct Prices {
    desk: Entity<Desk>,
    art: Entity<Art>,
    menu: Entity<Menu>,
    find: Entity<InputState>,
    level: Entity<InputState>,
    /// Przedmiot, przy którym widać wszystkich kupujących.
    open: Option<String>,
    /// Czekamy na jakieś obrazki.
    missing: bool,
    _watch: [Subscription; 4],
}

impl Prices {
    pub fn new(desk: Entity<Desk>, art: Entity<Art>, menu: Entity<Menu>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| field("Item name…", "Item name", window, cx).clean_on_escape());
        let level = cx.new(|cx| field("", "Your level", window, cx));
        let watch = [
            cx.observe_in(&desk, window, |prices, _, window, cx| {
                // Gra mogła właśnie pokazać nowy poziom. W trakcie pisania pole należy do Ciebie.
                if !prices.level.read(cx).focus_handle(cx).is_focused(window) {
                    prices.show_level(window, cx);
                }
                cx.notify();
            }),
            cx.observe(&art, |prices, _, cx| if prices.missing { cx.notify() }),
            cx.subscribe(&find, |_, _, e, cx| if let InputEvent::Change = e { cx.notify() }),
            cx.subscribe_in(&level, window, |prices, _, e, window, cx| match e {
                InputEvent::Change => prices.take_level(cx),
                InputEvent::Blur | InputEvent::PressEnter { .. } => prices.show_level(window, cx),
                _ => {}
            }),
        ];
        let mut prices = Prices { desk, art, menu, find, level, open: None, missing: false, _watch: watch };
        prices.show_level(window, cx);
        prices
    }

    fn show_level(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let level = self.desk.read(cx).sight.view.access.level.to_string();
        if self.level.read(cx).value() != level {
            self.level.update(cx, |field, cx| field.set_value(level, window, cx));
        }
    }
    fn take_level(&mut self, cx: &mut Context<Self>) {
        let typed = self.level.read(cx).value().trim().parse().ok().filter(|n| (1..=99).contains(n) && *n != self.desk.read(cx).sight.view.access.level);
        if let Some(level) = typed {
            self.desk.update(cx, |desk, cx| desk.act(cx, |core| core.set_level(level)));
        }
    }

    // --- cena przedmiotu ---

    /// Przedmiot z najlepszą ceną. Kliknięty pokazuje pozostałych kupujących.
    fn item(&self, goods: &Goods, good: &Good, access: &Access, pictures: &mut Pictures, me: &Entity<Self>) -> Div {
        let (id, open, me) = (good.id.clone(), self.open.as_ref() == Some(&good.id), me.clone());
        let mut sales = goods.sales(good, access);
        let best = sales.iter().position(|s| s.open).map(|i| sales.remove(i));
        let place = match best {
            Some(sale) => sale.place(),
            None if sales.is_empty() => "Can't be sold",
            None => "None of your traders buys it",
        };
        let price = best.map(|s| roubles(s.price));
        let names = div().flex_1().min_w_0().flex().flex_col().text_left()
            .child(div().flex().gap(px(10.)).child(div().flex_1().min_w_0().child(good.name.clone())).children(price.clone().map(|p| div().flex_none().child(p))))
            .child(div().flex().gap(px(10.)).child(note(place).flex_1().min_w_0()).children(best.and_then(|s| good.each(s.price)).map(|each| note(each).flex_none())));
        let head = look::quiet(SharedString::from(format!("item-{id}"))).aria_expanded(open).w_full().px(px(8.)).py(px(6.)).gap(px(10.)).justify_start().items_start()
            .accessibility_label(format!("{}, {}{place}", good.name, price.map_or(String::new(), |p| format!("{p}, ")))).child(pictures.item(good.face.as_ref().unwrap_or(&good.id))).child(numbers(names))
            .on_click(move |_, _, cx| me.update(cx, |prices, cx| {
                prices.open = (!open).then(|| id.clone());
                cx.notify();
            }));
        let rest = sales.iter().map(|s| {
            let why = match s.to {
                _ if s.open => String::new(),
                Some(_) => " (locked)".into(),
                None => format!(" (from level {})", goods.flea_from(good).unwrap_or(0)),
            };
            numbers(div()).flex().gap(px(10.)).child(note(format!("{}{why}", s.place())).flex_1()).child(note(roubles(s.price)).flex_none())
        });
        div().flex().flex_col().child(head)
            .when(open, |d| d.child(div().pl(px(50.)).pr(px(8.)).pb(px(8.)).flex().flex_col().gap(px(2.)).children(rest).when(sales.is_empty(), |d| d.child(note("Nobody else buys it.")))))
    }

    /// Znalezione przedmioty, a przy pustym polu te, które ostatnio było widać w grze.
    fn items(&mut self, goods: &Goods, access: &Access, dpr: f32, cx: &mut Context<Self>) -> Option<Div> {
        let text = self.find.read(cx).value();
        let empty = text.trim().is_empty();
        let recent = &self.desk.read(cx).sight.view.recent;
        let hits: Vec<&Good> = if empty { recent.iter().filter_map(|id| goods.items.iter().find(|g| g.id == *id)).collect() } else { goods.search(&text) };
        if hits.is_empty() {
            return (!empty).then(|| note("tarkov.dev has no item with this name. Check the spelling.").mt(px(8.)));
        }
        let (art, me) = (self.art.clone(), cx.entity());
        let (rows, missing) = art.update(cx, |art, _| {
            let mut pictures = Pictures { art, dpr, missing: false };
            let rows: Vec<Div> = hits.into_iter().map(|good| self.item(goods, good, access, &mut pictures, &me)).collect();
            (rows, pictures.missing)
        });
        self.missing = missing;
        Some(div().mt(px(if empty { 14. } else { 6. })).when(empty, |d| d.child(note("Last seen in the game").mb(px(2.)))).child(div().mx(px(-8.)).children(rows)))
    }

    // --- od czego zależy cena ---

    fn trader(&self, t: usize, goods: Option<&Goods>, access: &Access) -> Div {
        let (name, now, levels) = (BUYERS[t].1, access.traders[t], goods.map_or(4, |g| g.levels(t)));
        let words = |level: u8| if level == 0 { "Locked".into() } else { format!("Level {level}") };
        // Kto handluje z każdym od początku, tego nie da się nie mieć.
        let first = Access::default().traders[t];
        let (desk, menu) = (self.desk.clone(), self.menu.clone());
        let button = look::quiet(SharedString::from(format!("trader-{name}"))).w(FIELD).flex_none().min_h(px(28.)).px(px(10.)).gap(px(8.)).bg(color(RAISED)).when(now == 0, |b| b.text_color(color(MUTED))).hover(|s| s.bg(color(HOVER)).text_color(color(TEXT)))
            .accessibility_label(format!("{name}: {}", words(now))).child(div().flex_1().text_left().child(words(now))).child(icon(CARET_DOWN, 16., MUTED));
        row(name).child(opener(button, move |place, window, cx| {
            let items = (first..=levels).map(|level| {
                let desk = desk.clone();
                Item::choice(words(level), level == now, move |_, cx| desk.update(cx, |desk, cx| desk.act(cx, |core| core.set_loyalty(t, level))))
            }).collect();
            menu.update(cx, |menu, cx| menu.open(items, point(place.left(), place.bottom() + px(4.)), place.size.width, window, cx));
        }))
    }
}

/// Nazwa z lewej, a po niej to, co ma stać po prawej.
fn row(name: &'static str) -> Div {
    div().flex().items_center().gap(px(10.)).min_h(px(32.)).child(div().flex_1().min_w_0().child(name))
}

impl Render for Prices {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = self.desk.read(cx);
        desk.hub.want_goods();
        let view = &desk.sight.view;
        let (goods, access, error) = (view.goods.clone(), view.access, view.goods_error.clone());
        let filled = match (view.settings.prices_off, view.no_reader, view.traders_known) {
            (true, ..) => "Prices in the game are off, so set these yourself.",
            (_, true, _) => "Compass can't read the game on this computer, so set these yourself.",
            (.., true) => "Compass updates these when you open the traders screen in the game.",
            _ => "Open the traders screen in the game once and Compass fills these in.",
        };
        self.missing = false;

        let found = match (&goods, error) {
            (Some(goods), _) => self.items(goods, &access, window.scale_factor(), cx),
            (None, Some(why)) => Some(note(format!("Can't download the prices ({why}). Trying again every 15 seconds.")).text_color(color(BAD)).mt(px(8.))),
            (None, None) => Some(note("Downloading prices…").mt(px(8.))),
        };
        let check = part("Check a price").child(field_box(&self.find, window, cx)).children(found);

        let flea = goods.as_ref().and_then(|g| g.flea);
        let market = match flea {
            Some(from) if access.level < from => format!("From level {from}"),
            Some(_) => "Open".into(),
            None => "Closed".into(),
        };
        let intel = self.desk.clone();
        let you = part("Your level and traders")
            .child(note(filled).mb(px(8.)))
            .child(row("Your level").child(field_box(&self.level, window, cx).w(FIELD).h(px(28.)).flex_none()))
            .children((0..BUYERS.len()).map(|t| self.trader(t, goods.as_deref(), &access)))
            .children(goods.is_some().then(|| row("Flea market").child(div().w(FIELD).flex_none().px(px(10.)).when(flea.is_none_or(|from| access.level < from), |d| d.text_color(color(MUTED))).child(market))))
            .when(flea.is_some_and(|from| access.level >= from), |d| d.child(tick("intel", state(access.intel)).ml(px(-6.)).mt(px(8.)).py(px(4.)).accessibility_label("Intelligence center on level 3")
                .child(div().flex_1().min_w_0().child("Intelligence center on level 3").child(note("Makes the flea market fee 30% lower.")))
                .on_change(move |to, _, _, cx| intel.update(cx, |desk, cx| desk.act(cx, |core| core.progress().intel = to == CheckboxState::Checked)))));

        let about = goods.as_ref().map(|goods| {
            let [some, good] = goods.marks(&access).map(|n| roubles(n).replace(' ', "\u{a0}"));
            let [.., h, m] = to_clock(goods.at);
            div().flex().flex_col().gap(px(6.))
                .child(note(format!("In a raid, “Take it” means at least {good} per slot and “If you have room” at least {some}.")))
                .child(note("Flea market prices are after the fee, and used items sell for less."))
                .child(note(format!("Prices for {} are from tarkov.dev, updated\u{a0}at\u{a0}{h:02}:{m:02}.", goods.mode.name())))
        });
        div().flex().flex_col().gap(px(28.)).child(check).child(you).children(about)
    }
}
