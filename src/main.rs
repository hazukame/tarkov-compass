// Tarkov Compass: mapy, questy i droga do celu obok gry.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod data;
mod game;
mod map;
mod prices;
mod ui;

use app::{desk::Desk, hub::Hub};
use game::files::Folders;
use gpui_kit::{prelude::*, *};
use map::art::Art;
use std::path::PathBuf;
use ui::{look, main_window::MainWindow, native};

/// Postępy leżą w profilu. Folder „data” obok programu zmienia go w wersję przenośną.
fn data_dir() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("data"))).filter(|d| d.is_dir());
    beside.or_else(|| Some(dirs::data_local_dir()?.join("Tarkov Compass"))).unwrap_or_else(|| "data".into())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut dir, mut fixed) = (data_dir(), Folders::default());
    while let (Some(name), Some(value)) = (args.next(), args.next()) {
        match name.as_str() {
            "--data" => dir = value.into(),
            "--game" => fixed.game = Some(value.into()),
            "--logs" => fixed.logs = Some(value.into()),
            "--shots" => fixed.shots = Some(value.into()),
            _ => {}
        }
    }
    if native::already_running(&dir) {
        return;
    }
    native::note_crashes(dir.clone());
    let (hub, changed) = Hub::start(dir, fixed);
    let own = hub.clone();
    application().run(move |cx: &mut App| {
        init(cx);
        look::pick_font(cx);
        let settings = hub.view().settings;
        let art = cx.new(|cx| Art::new(hub.clone(), cx));
        let desk = cx.new(|cx| Desk::new(hub, changed, cx));
        let known = native::place(settings.window, cx);
        let bounds = known.map_or_else(|| Bounds::centered(None, size(px(1280.), px(800.)), cx), |(b, _)| b);
        let options = WindowOptions {
            window_bounds: Some(if settings.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
            display_id: known.map(|(_, d)| d),
            titlebar: Some(TitlebarOptions { title: Some("Tarkov Compass".into()), appears_transparent: true, traffic_light_position: None }),
            window_min_size: Some(size(px(560.), px(440.))),
            focus: !cfg!(feature = "driver"),
            show: !cfg!(feature = "driver"),
            ..Default::default()
        };
        let opened = open_window(options, cx, move |window, cx| {
            #[cfg(feature = "driver")]
            native::aside(window, native::test_size([1280, 800]), cx);
            cx.new(|cx| MainWindow::new(desk, art, window, cx))
        });
        cx.spawn(async move |cx| {
            let (window, _) = opened.await.expect("Windows couldn't open the window");
            cx.update(|cx| cx.on_window_closed(move |cx, id| if id == window.window_id() { cx.quit() }).detach());
        }).detach();
    });
    own.flush();
}
