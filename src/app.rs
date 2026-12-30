//! Puts the pieces together: tables, settings, threads and the window.

use std::{path::PathBuf, sync::Arc};

use futures::{StreamExt, channel::mpsc::unbounded};
use gpui_kit::{component::TitleBar, *};

use crate::{
    action::Action,
    data::{ClockPoint, Tables},
    runtime::{self, Runtime},
    state::Settings,
    ui::{keys, model::AppModel, shell::Shell, style},
};

/// What a window needs before there is one. Call once per process.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    style::load_fonts(cx);
}

/// The model, and whatever other threads send it from now on.
pub fn model(
    tables: Tables,
    settings: Settings,
    light: Option<Vec<ClockPoint>>,
    persist: bool,
    cx: &mut App,
) -> Entity<AppModel> {
    keys::bind(&tables, cx);
    let (wake, mut woken) = unbounded();
    let runtime = Runtime::new(Arc::new(move || drop(wake.unbounded_send(()))), light);
    let model = cx.new(|_| AppModel::new(tables, settings, runtime, persist));
    let weak = model.downgrade();
    cx.spawn(async move |cx| {
        while woken.next().await.is_some() {
            if weak.update(cx, AppModel::pump).is_err() {
                return;
            }
        }
    })
    .detach();
    model
}

fn start(file: Option<PathBuf>, cx: &mut App) {
    init(cx);
    let (tables, problems) = Tables::load();
    let clock = tables.light.clock.clone();
    let model = model(tables, runtime::load_settings(), Some(clock), true, cx);

    let last = model.clone();
    cx.on_app_quit(move |cx| {
        last.update(cx, |m, _| m.on_exit());
        async {}
    })
    .detach();
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();

    model.update(cx, |m, cx| {
        if !problems.is_empty() {
            m.dispatch(Action::Notice(problems.join("\n")), cx);
        }
        m.probe(cx);
        m.watch_updates();
        let reopen = m.state.settings.reopen.take();
        let set = &m.state.settings;
        let last = set.recent.first().filter(|_| set.restore_last).map(|r| r.path.clone());
        if set.backlight {
            m.dispatch(Action::SetBacklight(true), cx);
        }
        // Relative to where the command was typed.
        let file = file.map(|p| std::path::absolute(&p).unwrap_or(p));
        if let Some(path) = file.or(reopen.or(last).filter(|p| p.exists())) {
            m.dispatch(Action::OpenPath(path), cx);
        }
        m.dispatch(Action::Started(crate::upgrade::this()), cx);
    });

    let icon = image::load_from_memory(include_bytes!("../assets/icon/icon-256.png"))
        .expect("the built-in icon is a valid PNG")
        .into_rgba8();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1360.0), px(860.0)), cx)),
        window_min_size: Some(size(px(640.0), px(480.0))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("txtpromto".into()),
        icon: Some(Arc::new(icon)),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_window_title("txtPromto");
        cx.new(|cx| {
            let mut shell = Shell::new(model, window, cx);
            shell.show_launch(cx);
            shell
        })
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

pub fn run(file: Option<PathBuf>) {
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| start(file, cx));
}
