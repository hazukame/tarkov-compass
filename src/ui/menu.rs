// Menu pod prawym przyciskiem i listy wyboru. Każde okno ma jedno.
use crate::ui::look::{self, CHECK, RADIUS, color, icon, lift};
use gpui_kit::{base::Button, prelude::*, *};
use std::{cell::Cell, rc::Rc, time::{Duration, Instant}};

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    /// `on` to wybór jednego z kilku: czy ten jest wybrany.
    Do { text: SharedString, on: Option<bool>, run: Option<Run> },
    Title(&'static str),
    Line,
}
impl Item {
    pub fn new(text: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Do { text: text.into(), on: None, run: Some(Rc::new(run)) }
    }
    pub fn choice(text: impl Into<SharedString>, on: bool, run: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Do { text: text.into(), on: Some(on), run: Some(Rc::new(run)) }
    }
    /// Szara pozycja, której nie da się kliknąć.
    pub fn dead(text: impl Into<SharedString>) -> Item {
        Item::Do { text: text.into(), on: None, run: None }
    }
}

pub struct Menu {
    items: Vec<Item>,
    /// Po jednym na każdą pozycję, którą da się wybrać.
    rows: Vec<FocusHandle>,
    at: Point<Pixels>,
    width: Pixels,
    before: Option<FocusHandle>,
    /// Naciśnięcie obok menu właśnie je zamknęło. To samo kliknięcie w jego przycisk nie otwiera go znowu.
    shut: Option<(Point<Pixels>, Instant)>,
    _blur: Subscription,
}

impl Menu {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let blur = cx.observe_window_activation(window, |menu, window, cx| if !window.is_window_active() { menu.close(window, cx) });
        Menu { items: vec![], rows: vec![], at: Point::default(), width: px(200.), before: None, shut: None, _blur: blur }
    }

    pub fn open(&mut self, items: Vec<Item>, at: Point<Pixels>, width: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        if self.shut.take().is_some_and(|(old, t)| old == at && t.elapsed() < Duration::from_millis(400)) {
            return;
        }
        self.before = window.focused(cx);
        let count = items.iter().filter(|i| matches!(i, Item::Do { run: Some(_), .. })).count();
        (self.rows, self.items, self.at, self.width) = ((0..count).map(|_| cx.focus_handle()).collect(), items, at, width);
        let chosen = self.items.iter().filter(|i| matches!(i, Item::Do { run: Some(_), .. })).position(|i| matches!(i, Item::Do { on: Some(true), .. }));
        if let Some(row) = self.rows.get(chosen.unwrap_or(0)) {
            window.focus(row, cx);
        }
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        self.items.clear();
        self.rows.clear();
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (n, now) = (self.rows.len(), self.rows.iter().position(|r| r.is_focused(window)).unwrap_or(0));
        let to = match e.keystroke.key.as_str() {
            "down" | "up" | "home" | "end" if n == 0 => return,
            "down" => (now + 1) % n,
            "up" => (now + n - 1) % n,
            "home" => 0,
            "end" => n - 1,
            "escape" | "tab" => {
                self.close(window, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        window.focus(&self.rows[to], cx);
        cx.stop_propagation();
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.items.is_empty() {
            return div().into_any_element();
        }
        // W minimapie jest mało miejsca.
        let row_height = px(if window.viewport_size().height < px(400.) { 26. } else { 32. });
        let choice = self.items.iter().any(|i| matches!(i, Item::Do { on: Some(_), .. }));
        let mut rows = self.rows.iter();
        let list: Vec<AnyElement> = self.items.iter().enumerate().map(|(i, item)| match item {
            Item::Title(text) => look::note(*text).px(px(10.)).pt(px(4.)).pb(px(2.)).into_any_element(),
            Item::Line => div().h(px(1.)).my(px(4.)).bg(color(look::LINE)).into_any_element(),
            Item::Do { text, on, run } => {
                let role = if on.is_some() { Role::MenuItemRadio } else { Role::MenuItem };
                let mut row = Button::new(("row", i)).role(role).w_full().min_h(row_height).px(px(10.)).gap(px(8.)).justify_start().rounded(px(4.)).line_height(relative(1.45)).text_left()
                    .hover(|s| s.bg(color(look::RAISED))).focus_visible(|s| s.bg(color(look::RAISED))).styles(|s| s.disabled(|s| s.opacity(0.45)));
                if choice {
                    row = row.child(div().size(px(16.)).flex_none().children((*on == Some(true)).then(|| icon(CHECK, 16., look::TEXT))));
                }
                row = row.child(text.clone());
                match run {
                    Some(run) => {
                        let run = run.clone();
                        row.track_focus(rows.next().unwrap()).on_click(cx.listener(move |menu, _, window, cx| {
                            menu.close(window, cx);
                            let run = run.clone();
                            // Dopiero gdy menu skończy swoją zmianę, bo to, co robi pozycja, może otworzyć następne.
                            window.defer(cx, move |window, cx| run(window, cx));
                        })).into_any_element()
                    }
                    None => row.disabled(true).into_any_element(),
                }
            }
        }).collect();
        let shut = cx.listener(|menu, _, window, cx| {
            menu.shut = Some((menu.at, Instant::now()));
            menu.close(window, cx);
        });
        let list = div().id("menu").role(Role::Menu).occlude().flex().flex_col().min_w(self.width).max_h(window.viewport_size().height - px(8.)).overflow_y_scroll()
            .p(px(4.)).rounded(RADIUS).bg(color(look::PANEL)).shadow(lift()).text_size(px(14.)).on_key_down(cx.listener(Self::key)).on_mouse_down_out(shut).children(list);
        deferred(anchored().position(self.at).snap_to_window_with_margin(px(4.)).child(list)).with_priority(2).into_any_element()
    }
}

/// Przycisk, który otwiera coś pod sobą, więc musi wiedzieć, gdzie leży.
pub fn opener(button: Button, open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Button {
    let place = Rc::new(Cell::new(Bounds::default()));
    let own = place.clone();
    button.child(canvas(move |b, _, _| own.set(b), |_, _, _, _| {}).absolute().inset_0()).on_click(move |_, window, cx| open(place.get(), window, cx))
}

/// Menu „…” z prawej strony wiersza.
pub fn under(b: Bounds<Pixels>) -> Point<Pixels> {
    point(b.right() - px(200.), b.bottom() + px(4.))
}
