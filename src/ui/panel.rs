// Panel z lewej: Twoje questy, warstwy mapy, ceny i ustawienia.
use crate::{
    app::{desk::Desk, sight::{FEW, Sight, plural, quest_name}, tracker::{Settings, Status}},
    data::pack::{Group, Layer},
    game::quest_list::Guess,
    map::art::Art,
    ui::{look::{self, ACCENT, BAD, CARET_DOWN, CARET_RIGHT, DOTS, GO, HOVER, MUTED, PLUS, Pictures, RAISED, color, heading, icon, note, number, part, small, state, tick, title}, menu::{Item, Menu, opener, under}, native, prices_tab::Prices, setup::{Accounts, Folders, day, field, field_box}},
};
use gpui_kit::{base::{Button, Checkbox, CheckboxState, Tab, Tabs, input::{InputEvent, InputState}}, prelude::*, *};
use std::{cell::Cell, collections::{HashMap, HashSet}, rc::Rc};

const TABS: [&str; 4] = ["Quests", "Layers", "Prices", "Settings"];
const SETTINGS: u8 = 3;

pub struct Panel {
    desk: Entity<Desk>,
    art: Entity<Art>,
    menu: Entity<Menu>,
    find: Entity<InputState>,
    folders: Entity<Folders>,
    accounts: Entity<Accounts>,
    prices: Entity<Prices>,
    scroll: [ScrollHandle; 4],
    completed_open: bool,
    /// Wybór przy questach odczytanych ze zrzutu: odznaczone pewne i zaznaczone niepewne.
    skip: HashSet<usize>,
    take: HashMap<Vec<usize>, usize>,
    /// Ile zrzutów było odczytanych, gdy ostatnio przewinęliśmy do wyniku.
    shots: usize,
    reveal: bool,
    /// Gdzie ostatnio stało pole do dodawania questów i czy ma tam zostać, choć lista nad nim urosła.
    field_top: Rc<Cell<Pixels>>,
    hold: bool,
    /// Czekamy na jakieś obrazki.
    missing: bool,
    _watch: [Subscription; 3],
}

type Act = Box<dyn Fn(&mut Window, &mut App)>;

impl Panel {
    pub fn new(desk: Entity<Desk>, art: Entity<Art>, menu: Entity<Menu>, folders: Entity<Folders>, accounts: Entity<Accounts>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| field("Quest name…", "Quest name", window, cx).clean_on_escape());
        let watch = [
            cx.observe(&desk, |panel, desk, cx| {
                let shots = desk.read(cx).sight.view.scan.as_ref().map_or(0, |s| s.shots);
                panel.reveal |= shots > panel.shots;
                panel.shots = shots;
                cx.notify();
            }),
            cx.observe(&art, |panel, _, cx| if panel.missing { cx.notify() }),
            cx.subscribe_in(&find, window, |panel, _, e, window, cx| match e {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    let sight = &panel.desk.read(cx).sight;
                    let first = sight.view.pack.as_ref().and_then(|_| sight.search(&panel.find.read(cx).value()).into_iter().find(|q| !sight.is_active(*q)));
                    if let Some(q) = first {
                        panel.add(q, window, cx);
                    }
                }
                _ => {}
            }),
        ];
        let prices = cx.new(|cx| Prices::new(desk.clone(), art.clone(), menu.clone(), window, cx));
        Panel { desk, art, menu, find, folders, accounts, prices, scroll: Default::default(), completed_open: false, skip: HashSet::new(), take: HashMap::new(), shots: 0, reveal: false, field_top: Default::default(), hold: false, missing: false, _watch: watch }
    }

    /// Zmiana stanu questa, gotowa do podpięcia pod przycisk.
    fn quest_to(&self, q: usize, status: Status, cx: &App) -> Act {
        let (desk, id) = (self.desk.clone(), self.desk.read(cx).sight.pack().quests[q].id.clone());
        Box::new(move |_, cx| desk.update(cx, |desk, cx| desk.act(cx, |core| core.set_quest(&id, status))))
    }
    fn add(&mut self, q: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.quest_to(q, Status::Active, cx)(window, cx);
        self.find.update(cx, |find, cx| {
            find.set_value("", window, cx);
            find.focus(window, cx);
        });
        self.hold = true;
        cx.notify();
    }

    /// Element, który po ułożeniu strony przewija ją jeszcze o tyle, ile policzy funkcja ze swojego i widocznego miejsca.
    fn scroll_by(&self, by: impl FnOnce(Bounds<Pixels>, Bounds<Pixels>) -> Pixels + 'static, cx: &Context<Self>) -> AnyElement {
        let (scroll, me) = (self.scroll[0].clone(), cx.entity_id());
        canvas(move |b, _, cx| {
            let by = by(b, scroll.bounds());
            if by != px(0.) {
                scroll.set_offset(scroll.offset() - point(px(0.), by));
                cx.defer(move |cx| cx.notify(me));
            }
        }, |_, _, _, _| {}).absolute().inset_0().into_any_element()
    }

    // --- questy ---

    /// Przycisk „…” przy queście.
    fn more(&self, q: usize, cx: &App) -> Button {
        let sight = &self.desk.read(cx).sight;
        let quest = &sight.pack().quests[q];
        let (menu, desk, wiki) = (self.menu.clone(), self.desk.clone(), quest.wiki.clone().filter(|w| w.starts_with("https://")));
        let id = quest.id.clone();
        let button = look::quiet(SharedString::from(format!("more-{id}"))).w(px(28.)).h(px(24.)).flex_none().mr(px(-4.)).mt(px(-1.)).accessibility_label(format!("More: {}", quest_name(quest))).child(icon(DOTS, 20., MUTED));
        opener(button, move |place, window, cx| {
            let to = |status| {
                let (desk, id) = (desk.clone(), id.clone());
                move |_: &mut Window, cx: &mut App| desk.update(cx, |desk, cx| desk.act(cx, |core| core.set_quest(&id, status)))
            };
            let mut items = vec![Item::new("Mark as completed", to(Status::Done)), Item::new("Remove from the list", to(Status::None))];
            if let Some(wiki) = wiki.clone() {
                items.push(Item::new("Open the wiki page", move |_, cx| cx.open_url(&wiki)));
            }
            menu.update(cx, |menu, cx| menu.open(items, under(place), px(200.), window, cx));
        })
    }

    fn quest(&self, q: usize, n: Option<usize>, pictures: &mut Pictures, cx: &App) -> Div {
        let sight = &self.desk.read(cx).sight;
        let quest = &sight.pack().quests[q];
        let title = div().flex().items_start().gap(px(10.)).children(n.map(|n| number(n, 20.)))
            .child(div().flex_1().min_w_0().child(heading(quest_name(quest))).child(note(sight.trader(q).to_owned()))).child(self.more(q, cx));
        div().flex().flex_col().child(title).children((0..quest.goals.len()).map(|g| self.goal(q, g, pictures, cx)))
    }

    fn goal(&self, q: usize, g: usize, pictures: &mut Pictures, cx: &App) -> Div {
        let sight = &self.desk.read(cx).sight;
        let goal = &sight.pack().quests[q].goals[g];
        let done = sight.is_done(goal);
        let (desk, id, text) = (self.desk.clone(), goal.id.clone(), sight.short_text(goal));
        let label = div().flex_1().min_w_0().when(done, |d| d.text_color(color(MUTED)).line_through()).child(text.clone());
        let mark = tick(SharedString::from(format!("goal-{id}")), state(done)).accessibility_label(text).child(label)
            .on_change(move |to, _, _, cx| desk.update(cx, |desk, cx| desk.act(cx, |core| core.set_goal(&id, to == CheckboxState::Checked))));
        let mut about = div().pl(px(30.)).flex().flex_col();
        if !done {
            if !goal.need.is_empty() {
                about = about.child(div().mt(px(6.)).flex().gap(px(8.)).child(note("Requires:").line_height(px(32.))).child(pictures.needs(sight, &goal.need).flex_1().min_w_0()));
            }
            if let Some(find) = goal.find.as_ref().filter(|f| f.any.len() <= FEW) {
                about = about.child(div().mt(px(6.)).child(pictures.needs(sight, std::slice::from_ref(find))));
            }
            about = about.children(sight.where_text(q, g).map(note));
        } else if sight.view.seen.contains(&goal.id) {
            about = about.child(note("Marked from your screenshot of this place"));
        }
        let row = div().flex().items_start().gap(px(10.)).py(px(6.)).child(div().flex_1().min_w_0().flex().flex_col().child(mark).child(about));
        if done || sight.places(q, g).is_empty() {
            return row;
        }
        let going = sight.view.target.as_ref().is_some_and(|t| t.goal_id.as_ref() == Some(&goal.id));
        let desk = self.desk.clone();
        let go = look::quiet(SharedString::from(format!("go-{}", goal.id))).flex_col().flex_none().min_w(px(64.)).px(px(8.)).pt(px(3.)).pb(px(4.)).line_height(relative(1.3)).bg(color(RAISED)).hover(|s| s.bg(color(HOVER)))
            .when(going, |b| b.text_color(color(GO))).accessibility_label(format!("{}: {}", if going { "Stop guiding to" } else { "Go to" }, goal.text))
            .child(if going { "Stop" } else { "Go" }).children(sight.how_far(q, g).map(|far| small(far).text_color(color(MUTED))))
            .on_click(move |_, _, cx| desk.update(cx, |desk, cx| {
                let target = if going { None } else { desk.sight.way_to_goal(q, g) };
                desk.go(target, cx);
            }));
        row.child(go)
    }

    /// Wiersz, który dodaje quest do listy.
    fn pick(&self, q: usize, from: &'static str, run: Act, cx: &App) -> Button {
        let sight = &self.desk.read(cx).sight;
        look::quiet(SharedString::from(format!("{from}-{}", sight.pack().quests[q].id))).w_full().min_h(px(34.)).px(px(8.)).py(px(5.)).gap(px(8.)).justify_start()
            .child(icon(PLUS, 16., MUTED)).child(div().flex_1().min_w_0().text_left().child(sight.long_name(q))).child(note(sight.trader(q).to_owned()).flex_none()).on_click(move |_, window, cx| run(window, cx))
    }

    fn quests(&mut self, dpr: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let found = self.found(window, cx);
        let scan = self.scan(cx);
        let completed = self.completed(cx);
        let page = div().flex().flex_col().gap(px(28.));
        let art = self.art.clone();
        let mut missing = false;
        let (top, other) = art.update(cx, |art, cx| {
            let mut pictures = Pictures { art, dpr, missing: false };
            let out = (self.here(&mut pictures, cx), self.elsewhere(&mut pictures, cx));
            missing = pictures.missing;
            out
        });
        self.missing |= missing;
        let (top_was, hold) = (self.field_top.clone(), std::mem::take(&mut self.hold));
        let field_place = self.scroll_by(move |b, _| if hold { b.top() - top_was.get() } else { top_was.set(b.top()); px(0.) }, cx);
        let sight = &self.desk.read(cx).sight;
        let next: Vec<Button> = sight.view.next.iter().take(6).map(|q| self.pick(*q, "next", self.quest_to(*q, Status::Active, cx), cx)).collect();
        page.child(top).children(other)
            .child(part("Add a quest").child(field_box(&self.find, window, cx).relative().child(field_place)).children(found).children(scan)
                .child(note("Compass sees the quests you accept in the game, but the game doesn't log every one. Add the missing ones here.").mt(px(10.))))
            .when(!next.is_empty(), |d| d.child(div().flex().flex_col().child(title("May have unlocked")).child(div().mt(px(6.)).mx(px(-8.)).children(next))))
            .children(completed)
    }

    fn here(&self, pictures: &mut Pictures, cx: &App) -> Div {
        let sight = &self.desk.read(cx).sight;
        let (lists, desk) = (&sight.lists, self.desk.clone());
        let name = if lists.here.is_empty() { "No quests on this map".into() } else { format!("{} on this map", plural(lists.here.len(), "quest", "quests")) };
        let mut out = div().flex().flex_col();
        if sight.view.live && sight.view.found.logs.is_none() {
            let desk = self.desk.clone();
            out = out.child(note("Can't find the game logs, so quests and raids won't show up by themselves. Start the game once or choose the folder.").text_color(color(BAD)))
                .child(div().flex().mt(px(4.)).mb(px(16.)).child(look::link("to-folders", "Choose the folder").text_size(look::SMALL).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| s.tab = SETTINGS)))));
        }
        out = out.child(title(name).mb(px(8.)));
        if sight.has_nearest() {
            out = out.child(look::main_button("nearest", "Go to the nearest").w_full().mb(px(16.)).on_click(move |_, _, cx| desk.update(cx, |desk, cx| {
                let target = desk.sight.way_to_nearest();
                desk.go(target, cx);
            })));
        }
        if lists.here.is_empty() {
            let more = if lists.other.is_empty() { "" } else { " Quests for other maps are below." };
            let nothing = lists.other.is_empty() && lists.nowhere.is_empty();
            return out.child(note(if nothing { "Add the quests you have in the game below.".into() } else { format!("Nothing to do on {}.{more}", sight.map().name) }));
        }
        out.child(div().flex().flex_col().gap(px(20.)).children(lists.here.iter().enumerate().map(|(i, q)| self.quest(*q, Some(i + 1), pictures, cx))))
    }

    /// Questy na inne mapy i takie, które robi się gdziekolwiek.
    fn elsewhere(&self, pictures: &mut Pictures, cx: &App) -> Option<Div> {
        let sight = &self.desk.read(cx).sight;
        let (lists, pack) = (&sight.lists, sight.pack());
        let other = lists.other.iter().map(|(chart, quests)| {
            let (map, desk) = (&pack.maps[pack.main_map(*chart)], self.desk.clone());
            let id = map.id.clone();
            let rows = quests.iter().map(|q| div().flex().items_start().gap(px(10.)).py(px(3.)).child(div().flex_1().min_w_0().child(quest_name(&pack.quests[*q]))).child(self.more(*q, cx)));
            div().flex().flex_col().child(div().flex().mb(px(4.)).child(look::link(SharedString::from(format!("map-{chart}")), map.name.clone()).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.pick_map(Some(id.clone()), cx))))).children(rows)
        });
        let nowhere = (!lists.nowhere.is_empty()).then(|| div().flex().flex_col().gap(px(20.)).child(title("No specific map").mb(px(-12.))).children(lists.nowhere.iter().map(|q| self.quest(*q, None, pictures, cx))));
        (!lists.other.is_empty() || nowhere.is_some()).then(|| div().flex().flex_col().gap(px(20.)).children(other).children(nowhere))
    }

    fn found(&self, _: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let sight = &self.desk.read(cx).sight;
        let text = self.find.read(cx).value();
        if text.trim().is_empty() {
            return None;
        }
        let hits = sight.search(&text);
        if hits.is_empty() {
            return Some(note("tarkov.dev has no quest with this name. Check the spelling.").mt(px(8.)));
        }
        let me = cx.entity();
        Some(div().mt(px(6.)).mx(px(-8.)).children(hits.into_iter().map(|q| {
            if sight.is_active(q) {
                return div().flex().items_center().gap(px(8.)).min_h(px(34.)).px(px(8.)).py(px(5.)).text_color(color(MUTED)).child(div().flex_1().min_w_0().child(sight.long_name(q))).child(note("on your list")).into_any_element();
            }
            let me = me.clone();
            self.pick(q, "add", Box::new(move |window, cx| me.update(cx, |panel, cx| panel.add(q, window, cx))), cx).into_any_element()
        })))
    }

    fn completed(&self, cx: &mut Context<Self>) -> Option<Div> {
        let sight = &self.desk.read(cx).sight;
        let done = sight.completed();
        if done.is_empty() {
            return None;
        }
        let open = self.completed_open;
        let head = look::quiet("completed").aria_expanded(open).gap(px(6.)).justify_start().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).mx(px(-4.)).px(px(4.)).child(icon(if open { CARET_DOWN } else { CARET_RIGHT }, 16., MUTED)).child(format!("Completed ({})", done.len()))
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.completed_open ^= true;
                cx.notify();
            }));
        let rows = done.iter().filter(|_| open).map(|q| {
            let undo = self.quest_to(*q, Status::Active, cx);
            let name = quest_name(&sight.pack().quests[*q]);
            div().flex().gap(px(12.)).py(px(4.)).text_color(color(MUTED)).child(div().flex_1().min_w_0().child(name.clone()))
                .child(look::link(SharedString::from(format!("undo-{q}")), "Undo").accessibility_label(format!("Undo: {name}")).on_click(move |_, window, cx| undo(window, cx)))
        });
        Some(div().flex().flex_col().child(div().flex().child(head)).child(div().mt(px(6.)).children(rows)))
    }

    // --- lista questów ze zrzutu ekranu ---

    /// Ile zaznaczonych questów można dodać.
    fn wanted(&self, sight: &Sight) -> Vec<usize> {
        let found = sight.view.scan.iter().flat_map(|s| &s.found).filter(|f| !f.ids.iter().any(|q| sight.is_active(*q)));
        found.filter_map(|f| match &f.ids[..] {
            [one] if f.sure => (!self.skip.contains(one)).then_some(*one),
            ids => self.take.get(ids).copied(),
        }).collect()
    }

    fn scan(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let sight = &self.desk.read(cx).sight;
        let view = &sight.view;
        let key = view.found.key.as_deref().unwrap_or("the screenshot key");
        let steps = format!("In the game open CHARACTER, then TASKS, and press {key}.");
        let Some(scan) = &view.scan else {
            return view.shots_found.then(|| div().mt(px(8.)).child(look::button("scan", "Read the list from a screenshot").w_full().on_click(cx.listener(|panel, _, _, cx| {
                panel.skip.clear();
                panel.take.clear();
                panel.desk.update(cx, |desk, cx| desk.act(cx, |core| core.scan = Some(Default::default())));
            }))));
        };
        let (known, fresh): (Vec<&Guess>, Vec<&Guess>) = scan.found.iter().partition(|f| f.ids.iter().any(|q| sight.is_active(*q)));
        let (mut one, many): (Vec<&Guess>, Vec<&Guess>) = fresh.iter().partition(|f| f.ids.len() == 1);
        one.sort_by_cached_key(|f| quest_name(&sight.pack().quests[f.ids[0]]).to_lowercase());
        let text = if scan.busy {
            "Reading the screenshot…".into()
        } else if let Some(error) = scan.error {
            error.into()
        } else if scan.shots == 0 {
            format!("{steps} The quest names are read from that screenshot.")
        } else if scan.found.is_empty() {
            format!("No quest names on this screenshot. {steps}")
        } else if fresh.is_empty() {
            format!("{} read, all of them already on your list.", plural(known.len(), "quest", "quests"))
        } else {
            format!("If the list didn't fit, scroll it and press {key} again.")
        };
        let wanted = self.wanted(sight);
        let ticks = one.iter().map(|f| {
            let (q, sure, me) = (f.ids[0], f.sure, cx.entity());
            let name = quest_name(&sight.pack().quests[q]);
            let about = if sure { sight.trader(q).to_owned() } else { "This is also a map name. Tick it if you have this quest.".into() };
            tick(("read", q), state(wanted.contains(&q))).py(px(4.)).accessibility_label(name.clone()).child(div().flex_1().min_w_0().child(name).child(note(about))).on_change(move |to, _, _, cx| me.update(cx, |panel, cx| {
                match (sure, to == CheckboxState::Checked) {
                    (true, true) => { panel.skip.remove(&q); }
                    (true, false) => { panel.skip.insert(q); }
                    (false, true) => { panel.take.insert(vec![q], q); }
                    (false, false) => { panel.take.remove(&vec![q]); }
                }
                cx.notify();
            }))
        });
        let choices = many.iter().map(|f| {
            let (ids, me, menu) = (f.ids.clone(), cx.entity(), self.menu.clone());
            let names: Vec<(usize, String)> = ids.iter().map(|q| (*q, sight.long_name(*q))).collect();
            let chosen = self.take.get(&ids).copied();
            let shown = chosen.map_or("Skip".into(), |q| sight.long_name(q));
            let button = look::quiet(SharedString::from(format!("which-{}", ids[0]))).w_full().min_h(px(32.)).px(px(10.)).py(px(5.)).gap(px(8.)).bg(color(RAISED)).child(div().flex_1().min_w_0().text_left().child(shown)).child(icon(CARET_DOWN, 16., MUTED));
            div().py(px(4.)).child(note("Which one is it?").mb(px(4.))).child(opener(button, move |place, window, cx| {
                let pick = |to: Option<usize>| {
                    let (me, ids) = (me.clone(), ids.clone());
                    move |_: &mut Window, cx: &mut App| me.update(cx, |panel, cx| {
                        match to {
                            Some(q) => panel.take.insert(ids.clone(), q),
                            None => panel.take.remove(&ids),
                        };
                        cx.notify();
                    })
                };
                let mut items = vec![Item::choice("Skip", chosen.is_none(), pick(None))];
                items.extend(names.iter().map(|(q, name)| Item::choice(name.clone(), chosen == Some(*q), pick(Some(*q)))));
                menu.update(cx, |menu, cx| menu.open(items, point(place.left(), place.bottom() + px(4.)), place.size.width, window, cx));
            }))
        });
        let (count, ids): (usize, Vec<String>) = (wanted.len(), wanted.iter().map(|q| sight.pack().quests[*q].id.clone()).collect());
        let (add, stop) = (self.desk.clone(), self.desk.clone());
        let buttons = div().flex().gap(px(8.)).mt(px(12.))
            .when(!fresh.is_empty(), |d| d.child(look::main_button("scan-add", format!("Add ({count})")).disabled(count == 0).on_click(move |_, _, cx| add.update(cx, |desk, cx| desk.act(cx, |core| {
                ids.iter().for_each(|id| core.set_quest(id, Status::Active));
                core.scan = None;
            })))))
            .child(look::button("scan-off", if !scan.found.is_empty() && fresh.is_empty() { "Close" } else { "Cancel" }).on_click(move |_, _, cx| stop.update(cx, |desk, cx| desk.act(cx, |core| core.scan = None))));
        let list = div().flex().flex_col().children(ticks).children(choices);
        let out = div().relative().mt(px(12.)).flex().flex_col().when(!fresh.is_empty(), |d| d.child(list.mb(px(10.)))).child(note(text)).child(buttons);
        // Wynik odczytu bywa pod dolną krawędzią panelu.
        let reveal = std::mem::take(&mut self.reveal).then(|| self.scroll_by(|b, view| (b.bottom() + px(16.) - view.bottom()).min(b.top() - view.top()).max(px(0.)), cx));
        Some(out.children(reveal))
    }

    // --- warstwy ---

    fn layers(&mut self, dpr: f32, cx: &mut Context<Self>) -> Div {
        const NAMES: [(Group, &str); 8] = [
            (Group::Exits, "Extracts"), (Group::Quests, "Quests"), (Group::Usable, "Usable"), (Group::Hazards, "Hazards"),
            (Group::Containers, "Containers"), (Group::Loot, "Loose loot"), (Group::Spawns, "Spawns"), (Group::Places, "Landmarks"),
        ];
        let art = self.art.clone();
        let sight = &self.desk.read(cx).sight;
        let pack = sight.view.pack.clone().unwrap();
        let open = sight.view.settings.open_groups.clone().unwrap_or_else(|| vec![Group::Exits, Group::Quests]);
        let groups: Vec<(Group, Vec<(usize, bool)>)> = sight.layers_here().into_iter().map(|(g, own)| (g, own.into_iter().map(|l| (l, sight.is_on(l))).collect())).collect();
        let changed = !sight.view.settings.layers.is_empty() || !sight.view.settings.unwanted.is_empty();
        let wanted: Vec<bool> = (0..pack.layers.len()).map(|l| sight.is_wanted(l)).collect();
        let set = |changes: Vec<(String, bool)>, desk: &Entity<Desk>, cx: &mut App| desk.update(cx, |desk, cx| desk.set_layers(changes, cx));
        let mut missing = false;
        let out: Vec<Div> = groups.into_iter().map(|(group, own)| {
            let name = NAMES.iter().find(|(g, _)| *g == group).unwrap().1;
            let on = own.iter().filter(|(_, on)| *on).count();
            let all = if on == 0 { CheckboxState::Unchecked } else if on == own.len() { CheckboxState::Checked } else { CheckboxState::Indeterminate };
            let shown = open.contains(&group);
            let (keys, desk): (Vec<String>, _) = (own.iter().map(|(l, _)| pack.layers[*l].key.clone()).collect(), self.desk.clone());
            let head = div().flex().items_center().min_h(px(36.)).font_weight(FontWeight::SEMIBOLD)
                .child(tick(("group", group as usize), all).flex_1().items_center().min_h(px(30.)).accessibility_label(name).child(name).on_change(move |to, _, _, cx| set(keys.iter().map(|k| (k.clone(), to == CheckboxState::Checked)).collect(), &desk, cx)))
                .child({
                    let (desk, open) = (self.desk.clone(), open.clone());
                    look::quiet(("fold", group as usize)).aria_expanded(shown).h(px(30.)).px(px(6.)).mr(px(-6.)).gap(px(8.)).font_weight(FontWeight::NORMAL).accessibility_label(format!("Layers in {name}, {on} of {} on", own.len()))
                        .child(note(format!("{on} of {}", own.len()))).child(icon(if shown { CARET_DOWN } else { CARET_RIGHT }, 16., MUTED))
                        .on_click(move |_, _, cx| {
                            let mut open = open.clone();
                            if shown { open.retain(|g| *g != group) } else { open.push(group) }
                            desk.update(cx, |desk, cx| desk.set(cx, |s| s.open_groups = Some(open)));
                        })
                });
            let rows: Vec<_> = own.into_iter().filter(|_| shown).map(|(l, on)| {
                let Layer { key, name, icon: picture, .. } = &pack.layers[l];
                let sign = match picture {
                    Some(p) => art.update(cx, |art, _| {
                        let mut pictures = Pictures { art, dpr, missing: false };
                        let image = pictures.get(p, 20.);
                        missing |= pictures.missing;
                        div().size(px(20.)).flex_none().children(image)
                    }),
                    None if key == "quest_own" => div().p(px(1.)).flex_none().child(number(1, 18.)),
                    None => div().w(px(20.)).flex_none(),
                };
                let (desk, own_key) = (self.desk.clone(), key.clone());
                tick(("layer", l), state(on)).items_center().min_h(px(30.)).accessibility_label(name.clone()).child(sign).child(div().flex_1().min_w_0().child(name.clone())).children(wanted[l].then(|| note("for your quests").flex_none())).on_change(move |to, _, _, cx| set(vec![(own_key.clone(), to == CheckboxState::Checked)], &desk, cx))
            }).collect();
            div().flex().flex_col().child(head).when(shown, |d| d.child(div().pl(px(30.)).pb(px(8.)).flex().flex_col().children(rows)))
        }).collect();
        self.missing |= missing;
        let desk = self.desk.clone();
        let reset = changed.then(|| look::button("reset-layers", "Restore default layers").mt(px(16.)).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| {
            s.layers.clear();
            s.unwanted.clear();
        }))));
        div().flex().flex_col().children(out).child(div().flex().children(reset))
    }

    // --- ustawienia ---

    fn setting(&self, id: &'static str, on: bool, text: &'static str, about: Option<Div>, set: fn(&mut Settings, bool)) -> Checkbox {
        let desk = self.desk.clone();
        tick(id, state(on)).py(px(4.)).accessibility_label(text).child(div().flex_1().min_w_0().child(text).children(about))
            .on_change(move |to, _, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| set(s, to == CheckboxState::Checked))))
    }

    fn settings(&self, cx: &App) -> Div {
        let view = &self.desk.read(cx).sight.view;
        let (on, ground) = (!view.settings.prices_off, !view.settings.ground_off);
        let needs = if view.no_reader {
            note("Windows has no text recognition installed on this computer, so Compass can't read item names in the game.").text_color(color(BAD))
        } else {
            note("The game must be in English and in Borderless or Windowed mode.")
        };
        // Kwadraciki stoją równo z nagłówkami, a druga opcja pod napisem pierwszej, bo od niej zależy.
        let prices = part("Prices in the game")
            .child(self.setting("prices-on", on, "Show prices next to items", Some(needs), |s, on| s.prices_off = !on).ml(px(-6.)))
            .when(on, |d| d.child(self.setting("prices-ground", ground, "Also for items on the ground", None, |s, on| s.ground_off = !on).ml(px(22.))));
        let data = view.pack.as_ref().map_or("Downloading data…".into(), |p| format!("Data from tarkov.dev, updated on {}, and the Escape from Tarkov Wiki, CC\u{a0}BY\u{2011}NC\u{2011}SA.", day(p.at)));
        div().flex().flex_col().gap(px(28.)).child(prices)
            .child(part("Accounts").child(self.accounts.clone()))
            .child(part("Folders").child(self.folders.clone()))
            .child(part("About").child(div().flex().flex_col().gap(px(4.))
                .child(div().flex().items_center().gap(px(12.)).child(div().flex_1().child(format!("Tarkov Compass {}", native::version()))).child(look::link("licenses", "Licenses").text_size(look::SMALL).on_click(|_, _, cx| show_licenses(cx))))
                .child(note("Not affiliated with Battlestate Games.")).child(note(data))))
    }
}

/// Licencja programu i licencje bibliotek są w nim samym, więc wystarczy podać dalej jeden plik.
fn show_licenses(cx: &App) {
    let file = std::env::temp_dir().join("Tarkov Compass licenses.txt");
    let text = concat!(
        "Tarkov Compass\nCopyright (C) 2026 the Tarkov Compass authors\n\n",
        "Tarkov Compass is free software under the GNU General Public License, version 3. There is no warranty.\n",
        "The license is below, and after it come the licenses of the libraries and of other parts.\n",
        "As an additional permission under section 7 of the license, you may combine the program with these parts and share the result.\n\n",
        include_str!("../../LICENSE.txt"),
        "\n\n",
        include_str!("../../assets/library-licenses.txt")
    );
    if std::fs::write(&file, text).is_ok() && !cfg!(feature = "driver") {
        cx.open_with_system(&file);
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.missing = false;
        let desk = self.desk.read(cx);
        let (ready, tab) = (desk.ready(), desk.sight.view.settings.tab.min(SETTINGS));
        let tabs: Vec<Tab> = TABS.iter().enumerate().map(|(i, name)| {
            let (on, desk) = (i == tab as usize, self.desk.clone());
            Tab::new(*name).selected(on).set_position(i + 1, TABS.len()).flex_1().h(px(40.)).cursor_pointer().text_color(color(MUTED)).border_b_2().border_color(transparent_black())
                .styles(|s| s.selected(|s| s.text_color(color(look::TEXT)).font_weight(FontWeight::SEMIBOLD).border_color(color(ACCENT)))).hover(|s| s.text_color(color(look::TEXT))).focus_visible(|s| s.bg(color(RAISED)))
                .child(*name).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| s.tab = i as u8)))
        }).collect();
        let page = match tab {
            SETTINGS => self.settings(cx),
            2 => div().child(self.prices.clone()),
            _ if !ready => div(),
            1 => self.layers(window.scale_factor(), cx),
            _ => self.quests(window.scale_factor(), window, cx),
        };
        div().id("panel").size_full().flex().flex_col().bg(color(look::PANEL))
            .child(Tabs::new("tabs").flex().px(px(16.)).border_b_1().border_color(color(look::LINE)).children(tabs))
            .child(look::scrolled(TABS[tab as usize], &self.scroll[tab as usize], div().px(px(16.)).pt(px(16.)).pb(px(32.)).child(page)))
    }
}
