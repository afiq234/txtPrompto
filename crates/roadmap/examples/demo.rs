//! The roadmap screen with no application behind it, to find out whether a
//! fault is in here or in the app. "Generate" plays back a map as a model
//! would write it, so nothing is sent anywhere.
//!
//! `cargo run -p promto-roadmap --example demo -- [file.mmd]`

use std::time::Duration;

use gpui_kit::*;
use promto_kit::Palette;
use promto_roadmap::{
    brief::{Chapter, Drawn, Progress},
    view::{RoadmapEvent, RoadmapView, Saved},
};

fn palette() -> Palette {
    let grey = |light: f32| hsla(0.6, 0.1, light, 1.0);
    Palette {
        dark: true,
        bg: grey(0.09),
        panel: grey(0.12),
        raised: grey(0.16),
        border: grey(0.26),
        text: grey(0.93),
        muted: grey(0.64),
        accent: hsla(0.58, 0.7, 0.62, 1.0),
        on_accent: grey(0.05),
        danger: hsla(0.0, 0.7, 0.62, 1.0),
        font: "Liberation Sans".into(),
        font_size: px(14.0),
    }
}

fn main() {
    let file = std::env::args().nth(1);
    let text = file.map_or(include_str!("../tests/tides.mmd").to_owned(), |f| {
        std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{f}: {e}"))
    });
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        palette().apply(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1000.0), px(760.0)), cx)),
            ..Default::default()
        };
        let open = move |window: &mut Window, cx: &mut App| {
            let view = cx.new(|cx| RoadmapView::new(window, cx));
            let answer = text.clone();
            cx.subscribe(&view, move |view, event: &RoadmapEvent, cx| match event {
                RoadmapEvent::Generate(scope) => {
                    view.update(cx, |v, cx| v.begin(scope, cx));
                    let (view, answer) = (view.downgrade(), answer.clone());
                    cx.spawn(async move |cx| {
                        for (at, _) in answer.match_indices('\n') {
                            cx.background_executor().timer(Duration::from_millis(120)).await;
                            let so_far = Progress::Drawing(answer[..=at].to_owned());
                            view.update(cx, |v, cx| v.progress(so_far, cx)).ok();
                        }
                        let drawn = Drawn { mermaid: answer, note: "Played back".into() };
                        view.update(cx, |v, cx| v.finish(Ok(drawn), cx)).ok();
                    })
                    .detach();
                }
                RoadmapEvent::Stop => view.update(cx, |v, cx| v.fail("Stopped", cx)),
                RoadmapEvent::OpenPage(page) => println!("open page {page}"),
                RoadmapEvent::Changed => println!("a map to save"),
            })
            .detach();
            view.update(cx, |v, cx| {
                let chapters = vec![Chapter { title: "The Tidal Clock".into(), depth: 0, pages: 0..3 }];
                let saved = Saved { title: "From a file".into(), mermaid: text, note: "Not made by a model".into() };
                v.open(chapters, vec![saved], cx);
            });
            view
        };
        gpui_kit::open_window(options, cx, open).detach_and_log_err(cx);
        cx.activate(true);
    });
}
