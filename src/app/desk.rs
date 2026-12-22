// Łączy pracę w tle z oknami: przynosi nowy stan i zanosi to, co klikniesz.
use crate::app::{hub::Hub, sight::{Sight, Spot}, tracker::{Core, Phase, Settings, Target}};
use gpui_kit::{AnyWindowHandle, Context, EventEmitter};
use std::sync::Arc;

pub struct Desk {
    pub hub: Arc<Hub>,
    pub sight: Sight,
    /// Otwarta minimapa.
    pub mini: Option<AnyWindowHandle>,
}

/// Na co mapy powinny się przesunąć.
pub enum Change {
    /// Nowa pozycja z gry.
    Moved,
    /// Nowy cel.
    Route,
    /// Zaczyna się rajd.
    Reset,
}
impl EventEmitter<Change> for Desk {}

impl Desk {
    pub fn new(hub: Arc<Hub>, changed: async_channel::Receiver<()>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            while changed.recv().await.is_ok() && this.update(cx, |desk: &mut Desk, cx| desk.refresh(cx)).is_ok() {}
        }).detach();
        let mut sight = Sight::default();
        sight.take(hub.view());
        Desk { hub, sight, mini: None }
    }

    /// Dane i historia gry są już wczytane.
    pub fn ready(&self) -> bool {
        self.sight.view.pack.is_some() && self.sight.view.live
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let was_ready = self.ready();
        let news = self.sight.take(self.hub.view());
        if self.ready() {
            let old = self.sight.not_needed();
            if !old.is_empty() {
                self.hub.act(|core| core.saved.touch().settings.unwanted.retain(|key| !old.contains(key)));
            }
        }
        if news.new_raid {
            cx.emit(Change::Reset);
        }
        // Poza rajdem okno otwiera się na całej mapie, bo ostatnia pozycja jest już stara.
        let into_raid = !was_ready && self.ready() && self.sight.view.raid.phase == Phase::Raid;
        if into_raid || (was_ready && news.moved) {
            cx.emit(Change::Moved);
        }
        if into_raid && self.sight.view.target.is_some() {
            cx.emit(Change::Route);
        }
        cx.notify();
    }

    pub fn act(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Core)) {
        self.hub.act(change);
        self.refresh(cx);
    }
    pub fn set(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.act(cx, |core| change(&mut core.saved.touch().settings));
    }

    pub fn connect(&mut self, token: String, cx: &mut Context<Self>) {
        self.hub.connect(token);
        self.refresh(cx);
    }

    pub fn read_profile(&mut self, player: u64, opened: bool, cx: &mut Context<Self>) {
        self.hub.read_profile(player, opened);
        self.refresh(cx);
    }

    pub fn go(&mut self, target: Option<Target>, cx: &mut Context<Self>) {
        let some = target.is_some();
        self.act(cx, |core| core.set_target(target));
        if some {
            cx.emit(Change::Route);
        }
    }
    /// Kliknięcie znacznika. Drugie kliknięcie tego samego kończy prowadzenie.
    pub fn pick(&mut self, spot: &Spot, cx: &mut Context<Self>) {
        let Some(target) = self.sight.target_of(spot) else { return };
        let same = self.sight.view.target.as_ref().is_some_and(|t| t.x == target.x && t.z == target.z && t.map_id == target.map_id);
        self.go((!same).then_some(target), cx);
    }

    /// Mapa z listy, a bez wyboru ta, na której grasz.
    pub fn pick_map(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        (self.sight.picked, self.sight.floor) = (id, None);
        self.sight.arrange();
        cx.notify();
    }
    pub fn show_target(&mut self, cx: &mut Context<Self>) {
        if let Some(map) = self.sight.view.target.as_ref().map(|t| t.map_id.clone()) {
            self.pick_map(Some(map), cx);
        }
    }
    pub fn pick_floor(&mut self, floor: Option<i32>, cx: &mut Context<Self>) {
        self.sight.floor = floor;
        cx.notify();
    }
    pub fn set_layers(&mut self, changes: Vec<(String, bool)>, cx: &mut Context<Self>) {
        let mut chosen = self.sight.view.settings.clone();
        for (key, on) in changes {
            self.sight.choose_layer(&key);
            self.sight.choose(&mut chosen, &key, on);
        }
        self.set(cx, |s| (s.layers, s.unwanted) = (chosen.layers, chosen.unwanted));
    }
}
