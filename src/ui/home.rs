//! What shows when no book is open.

use gpui_kit::{prelude::*, *};
use promto_kit::{Loader, Row, chip, icon, primary};

use super::{
    model::{AppModel, act, on_click},
    style::{hsla, motion},
};
use crate::action::{Action, Cmd};

pub struct Home {
    model: Entity<AppModel>,
    _changes: Subscription,
}

impl Home {
    pub fn new(model: Entity<AppModel>, cx: &mut Context<Self>) -> Self {
        let changes = cx.observe(&model, |_, _, cx| cx.notify());
        Self { model, _changes: changes }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.clone();
        let s = &self.model.read(cx).state;
        let t = s.backdrop();
        let page = div()
            .id("home")
            .size_full()
            .overflow_y_scroll()
            .bg(hsla(t.bg))
            .text_color(hsla(t.text))
            .flex()
            .flex_col()
            .items_center()
            .px_4()
            .pt(relative(0.12))
            .pb_4();
        if let Some(path) = &s.loading {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let label = format!("Opening {name}");
            return page.child(Loader::new("opening", label).size(px(230.0)).motion(motion(s.settings.loading)));
        }
        page.child(
            div()
                .text_size(px(s.settings.ui_font_size * 1.9))
                .font_weight(FontWeight::SEMIBOLD)
                .child("What are you reading?"),
        )
        .child(
            div()
                .mt_1()
                .text_center()
                .text_color(hsla(t.muted))
                .child("PDF, EPUB, Markdown, text, HTML, or a photo of a page"),
        )
        .child(
            div()
                .mt_5()
                .mb_6()
                .flex()
                .gap_2()
                .child(
                    primary("open-file", "Open a file")
                        .icon(icon("folder-open"))
                        .on_click(on_click(&model, || Action::Cmd(Cmd::Open))),
                )
                .child(
                    chip("home-settings", "Settings")
                        .icon(icon("settings"))
                        .with_size_medium()
                        .on_click(on_click(&model, || Action::Cmd(Cmd::Settings))),
                ),
        )
        .child(div().w_full().max_w(px(480.0)).flex().flex_col().children(
            s.settings.recent.iter().take(6).enumerate().map(|(i, r)| {
                let (model, path) = (model.clone(), r.path.clone());
                Row::new(("recent", i), r.title.clone())
                    .icon("book-open")
                    .note(format!("Page {} of {}", r.page + 1, r.pages))
                    .on_click(move |_, _, cx| act(&model, Action::OpenPath(path.clone()), cx))
            }),
        ))
    }
}

/// A chip as tall as the primary button beside it.
trait Medium {
    fn with_size_medium(self) -> Self;
}

impl Medium for gpui_kit::component::button::Button {
    fn with_size_medium(self) -> Self {
        use gpui_kit::component::{Sizable, Size};
        self.with_size(Size::Medium)
    }
}
