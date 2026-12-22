// Ekran pierwszego uruchomienia oraz jego części, które są też w ustawieniach: foldery gry i konta.
use crate::{
    app::{desk::Desk, tracker::Mode},
    data::download::player_in,
    game::files::{Kind, Ms, refuse, to_clock},
    ui::look::{self, BAD, CHECK, CROSS, MUTED, color, icon, note},
};
use gpui_kit::{base::{Button, input::{Input, InputAccessibility, InputEditorStyle, InputEvent, InputState}}, prelude::*, *};
use std::path::{Component, Path};

pub fn day(at: Ms) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let [_, month, day, ..] = to_clock(at);
    format!("{day}\u{a0}{}", MONTHS[(month as usize).clamp(1, 12) - 1])
}

// --- pola tekstowe ---

pub fn field(hint: &'static str, name: &'static str, window: &mut Window, cx: &mut Context<InputState>) -> InputState {
    let mut state = InputState::new(window, cx).placeholder(hint);
    let c = color;
    state.set_editor_style(InputEditorStyle { foreground: c(look::TEXT), muted_foreground: c(MUTED), background: c(look::GROUND), selection: c(look::ACCENT).opacity(0.45), caret: c(look::TEXT), ..Default::default() });
    state.set_accessibility(InputAccessibility::new(Some(Role::TextInput)).with_label(Some(name.into())));
    state
}
pub fn field_box(state: &Entity<InputState>, window: &Window, cx: &App) -> Div {
    let (on, own) = (state.read(cx).focus_handle(cx).is_focused(window), state.clone());
    // Klika się całe pole, także jego brzeg.
    div().cursor_text().on_mouse_down(MouseButton::Left, move |_, window, cx| {
        own.update(cx, |state, cx| state.focus(window, cx));
        window.prevent_default();
    }).flex().items_center().h(px(34.)).px(px(10.)).rounded(look::RADIUS).border_1().border_color(color(if on { look::ACCENT } else { look::LINE })).bg(color(look::GROUND)).child(div().flex_1().min_w_0().child(Input::new(state)))
}

// --- foldery ---

/// Ścieżka, która się mieści: najpierw cała, potem dysk i coraz mniej folderów od końca. Nazw nie ucina w środku.
fn shorten(dir: &Path, fits: impl Fn(&SharedString) -> bool) -> SharedString {
    let (names, root): (Vec<_>, Vec<_>) = dir.components().partition(|c| matches!(c, Component::Normal(_)));
    let text = |c: Vec<Component>| c.iter().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
    let (names, root) = (text(names), text(root).concat());
    let shorter = (1..names.len()).map(|skip| format!("{root}…\\{}", names[skip..].join("\\")).into());
    let mut last = dir.display().to_string().into();
    for next in shorter {
        if fits(&last) {
            break;
        }
        last = next;
    }
    last
}
fn path(dir: &Path) -> impl IntoElement {
    let (dir, whole) = (dir.to_owned(), dir.display().to_string());
    let line = canvas(|_, _, _| (), move |b, _, window, cx| {
        let line = |text: &SharedString| look::shape(text, f32::from(look::SMALL), FontWeight::NORMAL, MUTED, window);
        let line = line(&shorten(&dir, |text| line(text).width <= b.size.width));
        let _ = line.paint(b.origin, b.size.height, TextAlign::Left, None, window, cx);
    });
    div().id(SharedString::from(whole.clone())).role(Role::Label).aria_label(whole.clone()).tooltip(look::hint(whole)).h(look::SMALL * 1.45).overflow_hidden().child(line.size_full())
}

pub struct Folders {
    desk: Entity<Desk>,
    /// Dlaczego ostatnio wskazany folder się nie nadaje.
    refused: Option<(Kind, &'static str)>,
    _watch: Subscription,
}

impl Folders {
    pub fn new(desk: Entity<Desk>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&desk, |_, _, cx| cx.notify());
        Folders { desk, refused: None, _watch: watch }
    }

    fn choose(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let prompt = match kind {
            Kind::Game => "Choose the game folder",
            Kind::Logs => "Choose the folder with the game logs",
            Kind::Shots => "Choose the folder with your screenshots",
        };
        let answer = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(prompt.into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(dir))) = answer.await.map(|r| r.map(|d| d.and_then(|d| d.into_iter().next()))) else { return };
            let _ = this.update(cx, |folders, cx| {
                folders.refused = refuse(kind, &dir).map(|why| (kind, why));
                if folders.refused.is_none() {
                    folders.set(kind, Some(dir), cx);
                }
                cx.notify();
            });
        }).detach();
    }
    fn set(&mut self, kind: Kind, dir: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        self.refused = None;
        self.desk.update(cx, |desk, cx| desk.set(cx, |s| *s.folders.of(kind) = dir));
    }

    fn row(&self, kind: Kind, cx: &mut Context<Self>) -> Div {
        let view = &self.desk.read(cx).sight.view;
        let found = &view.found;
        let (name, dir, chosen) = match kind {
            Kind::Game => ("Game", &found.game, &view.settings.folders.game),
            Kind::Logs => ("Game logs", &found.logs, &view.settings.folders.logs),
            Kind::Shots => ("Screenshots", &found.shots, &view.settings.folders.shots),
        };
        let there = dir.as_ref().filter(|_| kind != Kind::Shots || view.shots_found);
        let about = match (kind, there) {
            (Kind::Game, None) => "Not found. Choose the folder with EscapeFromTarkov.exe.".into(),
            (Kind::Logs, None) => "Not found. They appear after the first start of the game.".into(),
            (Kind::Shots, None) => "Not found yet. The game makes this folder with your first screenshot.".into(),
            (Kind::Shots, _) => format!("{} updates your position on the map", found.key.as_deref().unwrap_or("Each one")),
            _ => String::new(),
        };
        let refused = self.refused.filter(|(k, _)| *k == kind).map(|(_, why)| why);
        let id = |what: &str| SharedString::from(format!("{what}-{name}"));
        let change = look::link(id("change"), if there.is_some() { "Change" } else { "Choose" }).accessibility_label(format!("{} the folder: {name}", if there.is_some() { "Change" } else { "Choose" }));
        div().flex().gap(px(12.))
            .child(div().flex_none().h(px(20.)).flex().items_center().child(if there.is_some() { icon(CHECK, 16., look::ACCENT) } else { icon(CROSS, 16., BAD) }))
            .child(div().flex_1().min_w_0().flex().flex_col()
                .child(div().flex().gap(px(12.)).child(div().flex_1().child(name))
                    .children(chosen.is_some().then(|| look::link(id("auto"), "Find automatically").text_size(look::SMALL).on_click(cx.listener(move |f, _, _, cx| f.set(kind, None, cx)))))
                    .child(change.text_size(look::SMALL).on_click(cx.listener(move |f, _, _, cx| f.choose(kind, cx)))))
                .children(there.or(dir.as_ref()).map(|d| path(d)))
                .when(!about.is_empty(), |d| d.child(note(about).when(there.is_none(), |d| d.text_color(color(look::TEXT)))))
                .children(refused.map(|why| note(why).text_color(color(BAD)).mt(px(4.)))))
    }
}
impl Render for Folders {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap(px(14.)).child(self.row(Kind::Game, cx)).child(self.row(Kind::Logs, cx)).child(self.row(Kind::Shots, cx))
    }
}

// --- konta ---

/// Skąd program może wziąć Twoje dane: profil na tarkov.dev i konto na TarkovTrackerze.
pub struct Accounts([Entity<Account>; 2]);

impl Accounts {
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Accounts([Site::Dev, Site::Tracker].map(|site| cx.new(|cx| Account::new(site, desk.clone(), window, cx))))
    }
}
impl Render for Accounts {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().gap(px(14.)).children(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Site {
    Dev,
    Tracker,
}

struct Account {
    site: Site,
    desk: Entity<Desk>,
    /// Link do profilu albo kod z TarkovTrackera.
    field: Entity<InputState>,
    open: bool,
    /// Czekamy na wynik łączenia.
    asked: bool,
    result: Option<(bool, String)>,
    _watch: [Subscription; 2],
}

impl Account {
    fn new(site: Site, desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| match site {
            Site::Dev => field("https://tarkov.dev/players/…", "Link to your profile on tarkov.dev", window, cx),
            Site::Tracker => field("PVP_…", "API token from TarkovTracker.org", window, cx).masked(true),
        });
        let watch = [
            cx.observe_in(&desk, window, |account, _, window, cx| account.look_at_result(window, cx)),
            cx.subscribe_in(&field, window, |account, _, e, window, cx| match e {
                InputEvent::PressEnter { .. } => account.connect(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        Account { site, desk, field, open: false, asked: false, result: None, _watch: watch }
    }

    fn look_at_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = &self.desk.read(cx).sight.view;
        let (busy, notice) = match self.site {
            Site::Dev => (view.reading.busy, view.reading.problem.as_ref().map(|e| (false, format!("Can't read your profile from tarkov.dev ({e}). Try again in a moment.")))),
            Site::Tracker => (view.account.busy, view.account.notice.clone()),
        };
        if self.asked && !busy {
            self.asked = false;
            self.finish(notice, window, cx);
        }
        cx.notify();
    }
    fn finish(&mut self, result: Option<(bool, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let refused = matches!(result, Some((false, _)));
        self.open &= refused;
        self.result = result;
        self.field.update(cx, |f, cx| if refused {
            // Poprawny link albo kod można od razu wkleić w miejsce złego.
            f.focus(window, cx);
            f.select_all(window, cx);
        } else {
            f.set_value("", window, cx);
        });
        cx.notify();
    }
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).value().trim().to_owned();
        if text.is_empty() || self.asked {
            self.field.update(cx, |f, cx| f.focus(window, cx));
            return;
        }
        let player = player_in(&text);
        if self.site == Site::Dev && player.is_none() {
            return self.finish(Some((false, "There is no player number in this link. It should look like tarkov.dev/players/regular/1234567.".into())), window, cx);
        }
        (self.asked, self.result) = (true, None);
        self.desk.update(cx, |desk, cx| match player.filter(|_| self.site == Site::Dev) {
            Some(player) => desk.read_profile(player, false, cx),
            None => desk.connect(text, cx),
        });
    }
    fn show_form(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        (self.open, self.result) = (open, None);
        let view = &self.desk.read(cx).sight.view;
        let text = view.own.filter(|_| open && self.site == Site::Dev).map(|own| profile_link(view.mode, own)).unwrap_or_default();
        self.field.update(cx, |f, cx| {
            f.set_value(text, window, cx);
            if open {
                f.focus(window, cx);
                f.select_all(window, cx);
            }
        });
        cx.notify();
    }

    /// Nazwa z linkami po prawej, tak jak przy folderach.
    fn head(&self, links: Vec<Button>) -> Div {
        div().flex().gap(px(12.)).child(div().flex_1().child(self.name())).children(links)
    }
    fn name(&self) -> &'static str {
        if self.site == Site::Dev { "tarkov.dev profile" } else { "TarkovTracker" }
    }
    fn link(&self, text: &'static str) -> Button {
        let name = format!("{text}: {}", self.name());
        look::link(SharedString::from(name.clone()), text).accessibility_label(name).text_size(look::SMALL)
    }

    fn form(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let own = self.desk.read(cx).sight.view.own;
        let (label, help) = match self.site {
            Site::Dev if own.is_some() && player_in(&self.field.read(cx).value()) == own => ("Link to your profile", "This is your account from the game logs."),
            Site::Dev => ("Link to your profile", "Open your profile on tarkov.dev and copy the address from the browser."),
            Site::Tracker => ("API token from TarkovTracker.org", "Create it on their site in Settings, under API Tokens. Tick “Read personal progress” and “Update personal progress”. The token stays on this computer."),
        };
        let (text, bad) = match &self.result {
            _ if self.asked => ("Connecting…".to_owned(), false),
            Some((false, why)) => (why.clone(), true),
            _ => (help.to_owned(), false),
        };
        div().flex().flex_col().pb(px(8.)).key_context("Token").on_key_down(cx.listener(|account, e: &KeyDownEvent, window, cx| if e.keystroke.key == "escape" && !account.asked { account.show_form(false, window, cx) }))
            .child(note(label).mt(px(6.)).mb(px(6.))).child(field_box(&self.field, window, cx))
            .child(note(text).mt(px(8.)).when(bad, |d| d.text_color(color(BAD))))
            .child(buttons().child(look::main_button("connect", "Connect").disabled(self.asked).on_click(cx.listener(|account, _, window, cx| account.connect(window, cx))))
                .child(look::button("cancel", "Cancel").disabled(self.asked).on_click(cx.listener(|account, _, window, cx| account.show_form(false, window, cx)))))
    }

    /// Połączony profil: co z niego wiemy i kiedy tarkov.dev go zapisało.
    fn profile(&self, player: u64, cx: &mut Context<Self>) -> Div {
        let view = &self.desk.read(cx).sight.view;
        let (link, missing) = (profile_link(view.mode, player), view.profile.is_none() && !view.reading.busy && view.reading.problem.is_none());
        let text = match (&view.profile, &view.reading.problem) {
            _ if view.reading.opened => "Waiting for tarkov.dev to update it…".into(),
            (Some(p), _) => {
                let level = view.profile_level.map(|l| format!("level {l}, ")).unwrap_or_default();
                format!("{}, {level}{}, as of {}", p.name, p.side.to_uppercase(), day(p.at))
            }
            _ if view.reading.busy => "Reading your profile…".into(),
            (_, Some(e)) => format!("Can't read your profile ({e})."),
            _ => format!("tarkov.dev doesn't have your {} profile yet. Open it there once and Compass will read it.", view.mode.name()),
        };
        let open = self.link(if missing { "Open" } else { "Update" }).tooltip(look::hint("Opens the profile on tarkov.dev, because that updates it")).on_click(cx.listener(move |account, _, _, cx| {
            if !cfg!(feature = "driver") {
                cx.open_url(&link);
            }
            account.desk.update(cx, |desk, cx| desk.read_profile(player, true, cx));
        }));
        let cut = self.link("Disconnect").on_click(cx.listener(|account, _, _, cx| account.desk.update(cx, |desk, cx| desk.act(cx, |core| core.disconnect_player()))));
        div().flex().flex_col().child(self.head(vec![open, cut])).child(note(text))
    }

    /// Połączone konto TarkovTrackera.
    fn tracker(&self, cx: &mut Context<Self>) -> Div {
        let a = self.desk.read(cx).sight.view.account.clone();
        let waiting = if a.bad { 0 } else { a.waiting };
        let text = a.error.clone().unwrap_or_else(|| match a.at.map(to_clock) {
            Some([.., h, m]) => format!("Last synced at {h:02}:{m:02}. TarkovTracker doesn't know which quests you have accepted."),
            None => "Connecting…".into(),
        });
        let gap = |text: String| note(text).mt(px(8.));
        let cut = self.link("Disconnect").on_click(cx.listener(|account, _, _, cx| account.desk.update(cx, |desk, cx| desk.act(cx, |core| core.disconnect()))));
        div().flex().flex_col().child(self.head(vec![cut])).child(note(text).when(a.error.is_some(), |d| d.text_color(color(BAD)))).children(self.said())
            .when(!a.write && a.error.is_none(), |d| d.child(gap("This token is read-only, so new progress can't be sent.".into())))
            .when(waiting > 0, |d| d.child(gap(format!("Not sent yet, from before you connected: {waiting}.")))
                .child(buttons().child(look::main_button("send", "Send").on_click(cx.listener(|account, _, _, cx| account.desk.read(cx).hub.send_older())))))
            .when(a.bad, |d| d.child(buttons().child(look::button("new-token", "Change the token").on_click(cx.listener(|account, _, window, cx| account.show_form(true, window, cx))))))
    }
    fn said(&self) -> Option<Div> {
        self.result.as_ref().map(|(_, text)| note(text.clone()).mt(px(8.)))
    }
}

fn profile_link(mode: Mode, player: u64) -> String {
    format!("https://tarkov.dev/players/{}/{player}", mode.slug())
}
fn buttons() -> Div {
    div().flex().flex_wrap().gap(px(8.)).mt(px(12.))
}

impl Render for Account {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.open {
            return div().flex().flex_col().child(self.name()).child(self.form(window, cx));
        }
        let view = &self.desk.read(cx).sight.view;
        let about = match self.site {
            Site::Dev => match view.settings.player {
                Some(player) => return self.profile(player, cx),
                None => "Fills in your level and faction.",
            },
            Site::Tracker if view.account.linked => return self.tracker(cx),
            Site::Tracker => "Syncs completed quests and objectives.",
        };
        let open = self.link("Connect").on_click(cx.listener(|account, _, window, cx| account.show_form(true, window, cx)));
        div().flex().flex_col().child(self.head(vec![open])).child(note(about)).children(self.said())
    }
}

// --- pierwsze uruchomienie ---

pub struct Setup {
    desk: Entity<Desk>,
    folders: Entity<Folders>,
    accounts: Entity<Accounts>,
    scroll: ScrollHandle,
    _watch: Subscription,
}

impl Setup {
    pub fn new(desk: Entity<Desk>, folders: Entity<Folders>, accounts: Entity<Accounts>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&desk, |_, _, cx| cx.notify());
        Setup { desk, folders, accounts, scroll: ScrollHandle::new(), _watch: watch }
    }
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = self.desk.read(cx);
        let loading = if desk.sight.view.pack.is_some() {
            None
        } else if let Some(e) = &desk.sight.view.data_error {
            Some(format!("Can't download the maps ({e}). Trying again every 15 seconds."))
        } else {
            Some("Downloading the maps…".into())
        };
        let desk = self.desk.clone();
        let content = div().w_full().flex().justify_center().px(px(24.)).py(px(48.)).child(div().w_full().max_w(px(520.)).flex().flex_col()
            .child(look::heading("Set up Tarkov Compass").text_size(px(24.)).line_height(relative(1.2)))
            .child(div().mt(px(8.)).text_color(color(MUTED)).child("Compass reads your quests and position from files the game saves, and item names from the picture on your screen. It never touches the game itself."))
            .child(look::part("Folders").mt(px(32.)).child(self.folders.clone()))
            .child(look::part("Accounts (optional)").mt(px(32.)).child(self.accounts.clone()))
            .child(div().mt(px(36.)).flex().items_center().gap(px(16.))
                .child(look::main_button("start", "Open the map").min_h(px(40.)).px(px(22.)).on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.set(cx, |s| s.set_up = true))))
                .child(note(loading.unwrap_or("You can change all of this later in Settings.".into())).flex_1().min_w_0())));
        div().size_full().flex().flex_col().child(look::scrolled("setup", &self.scroll, content))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_dates() {
        assert_eq!(super::day(1_797_249_600_000), "14\u{a0}Dec");
    }
    #[test]
    fn short_paths() {
        let to = |dir: &str, max: usize| super::shorten(dir.as_ref(), |t| t.chars().count() <= max).to_string();
        let logs = r"D:\Games\steamapps\common\Escape from Tarkov\build\Logs";
        assert_eq!(to(logs, 60), logs);
        assert_eq!(to(logs, 51), r"D:\…\steamapps\common\Escape from Tarkov\build\Logs");
        assert_eq!(to(logs, 40), r"D:\…\Escape from Tarkov\build\Logs");
        assert_eq!(to(logs, 3), r"D:\…\Logs", "nazwa ostatniego folderu zostaje zawsze");
        assert_eq!(to(r"\\nas\gry\Tarkov\Logs", 18), r"\\nas\gry\…\Logs");
        assert_eq!(to(r"D:\Tarkov", 3), r"D:\Tarkov");
    }
}
