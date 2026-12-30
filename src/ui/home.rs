//! What shows when no book is open.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use gpui_kit::{prelude::*, *};
use promto_kit::{ActivePalette, Loader, chip, icon, primary};

use super::{
    model::{AppModel, ModelEvent, act, on_click},
    reader::render_image,
    style::{hsla, motion},
};
use crate::{
    action::{Action, Cmd},
    doc::fingerprint,
    state::Recent,
};

/// The most room a cover takes.
const COVER: Size<f32> = Size { width: 148.0, height: 222.0 };
const GAP: f32 = 28.0;
/// Books side by side in a wide window.
const ACROSS: f32 = 6.0;

pub struct Home {
    model: Entity<AppModel>,
    covers: HashMap<PathBuf, Arc<RenderImage>>,
    /// Books whose cover was asked for. Not all have one.
    asked: HashSet<PathBuf>,
    /// Replaced covers, to be freed when there is a window to do it.
    dropped: Vec<Arc<RenderImage>>,
    _subscriptions: [Subscription; 2],
}

impl Home {
    pub fn new(model: Entity<AppModel>, cx: &mut Context<Self>) -> Self {
        let subscriptions = [
            cx.observe(&model, |this, model, cx| {
                // An open book may be edited, so look at its front again after.
                if let Some(b) = &model.read(cx).state.book {
                    this.asked.remove(&b.info.path);
                    if let Some(copy) = &b.edit.copy {
                        this.asked.remove(copy);
                    }
                }
                cx.notify();
            }),
            cx.subscribe(&model, |this, _, event: &ModelEvent, cx| {
                if let ModelEvent::Cover(path, picture) = event
                    && let Some(image) = render_image(picture)
                {
                    this.dropped.extend(this.covers.insert(path.clone(), image));
                    cx.notify();
                }
            }),
        ];
        Self {
            model,
            covers: HashMap::new(),
            asked: HashSet::new(),
            dropped: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// How many books show their own cover.
    pub fn cover_count(&self) -> usize {
        self.covers.len()
    }

    fn book(&self, i: usize, r: &Recent, cx: &App) -> impl IntoElement + use<> {
        let p = cx.palette();
        let front = match self.covers.get(&r.path) {
            Some(image) => {
                let size = image.size(0);
                let (w, h) = (size.width.0 as f32, size.height.0 as f32);
                let scale = (COVER.width / w).min(COVER.height / h);
                img(image.clone()).w(px(w * scale)).h(px(h * scale)).rounded(px(4.0)).into_any_element()
            }
            None => plain_cover(&r.title).into_any_element(),
        };
        let read = (r.page + 1) as f32 / r.pages.max(1) as f32;
        let (model, path) = (self.model.clone(), r.path.clone());
        div()
            .id(("recent", i))
            .test_support()
            .role(Role::Button)
            .aria_label(r.title.clone())
            .group("book")
            .w(px(COVER.width))
            .flex_none()
            .flex()
            .flex_col()
            .cursor_pointer()
            .on_click(move |_, _, cx| act(&model, Action::OpenPath(path.clone()), cx))
            .child(
                // Books of any shape stand on the same shelf.
                div().h(px(COVER.height)).flex().items_end().child(
                    div()
                        .rounded(px(4.0))
                        .shadow_md()
                        .group_hover("book", |s| s.shadow_xl())
                        .child(front),
                ),
            )
            .child(
                div()
                    .mt_3()
                    .h(px(3.0))
                    .w_full()
                    .rounded_full()
                    .bg(p.border)
                    .child(div().h_full().w(relative(read.min(1.0))).rounded_full().bg(p.accent)),
            )
            .child(
                div()
                    .mt_2()
                    .w_full()
                    .line_clamp(2)
                    .text_ellipsis()
                    .font_weight(FontWeight::SEMIBOLD)
                    .group_hover("book", |s| s.text_color(p.accent))
                    .child(r.title.clone()),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(p.small())
                    .text_color(p.muted)
                    .child(format!("Page {} of {}", r.page + 1, r.pages)),
            )
    }
}

/// A cloth binding with the title on it, for books without a cover. The same
/// title always gets the same colour.
fn plain_cover(title: &str) -> impl IntoElement + use<> {
    let hue = fingerprint(title.as_bytes()).bytes().take(16).map(u32::from).sum::<u32>() * 47 % 360;
    let cloth = |light: f32| gpui_kit::hsla(hue as f32 / 360.0, 0.32, light, 1.0);
    div()
        .w(px(COVER.width))
        .h(px(COVER.height))
        .rounded(px(4.0))
        .overflow_hidden()
        .flex()
        .bg(cloth(0.36))
        .text_color(cloth(0.95))
        .child(div().w(px(9.0)).h_full().flex_none().rounded_l(px(4.0)).bg(cloth(0.28)))
        .child(
            div().flex_1().min_w_0().p_3().pt_6().child(
                div()
                    .w_full()
                    .font_family("Literata")
                    .text_size(px(16.0))
                    .line_height(px(21.0))
                    .line_clamp(6)
                    .text_ellipsis()
                    .child(title.to_owned()),
            ),
        )
}

fn buttons(model: &Entity<AppModel>) -> Div {
    div()
        .flex()
        .flex_none()
        .gap_2()
        .child(
            primary("open-file", "Open a file")
                .icon(icon("folder-open"))
                .on_click(on_click(model, || Action::Cmd(Cmd::Open))),
        )
        .child(
            chip("home-settings", "Settings")
                .icon(icon("settings"))
                .with_size_medium()
                .on_click(on_click(model, || Action::Cmd(Cmd::Settings))),
        )
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.dropped.drain(..) {
            window.drop_image(old).ok();
        }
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
            .pb_4();
        if let Some(path) = &s.loading {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let label = format!("Opening {name}");
            return page.pt(relative(0.12)).child(Loader::new("opening", label).size(px(230.0)).motion(motion(s.settings.loading)));
        }
        let title = div()
            .max_w_full()
            .text_size(px(s.settings.ui_font_size * 1.9))
            .font_weight(FontWeight::SEMIBOLD)
            .child("What are you reading?");
        if s.settings.recent.is_empty() {
            return page
                .pt(relative(0.12))
                .child(title)
                .child(
                    div()
                        .mt_1()
                        .text_center()
                        .text_color(hsla(t.muted))
                        .child("PDF, EPUB, Markdown, text, HTML, or a photo of a page"),
                )
                .child(buttons(&model).mt_5());
        }

        let recent = &s.settings.recent;
        let new: Vec<PathBuf> =
            recent.iter().map(|r| &r.path).filter(|p| self.asked.insert((*p).clone())).cloned().collect();
        if !new.is_empty() {
            self.model.read(cx).want_covers(new);
        }
        page.px_8().pt_8().pb_8().child(
            div()
                .w_full()
                .max_w(px(COVER.width * ACROSS + GAP * (ACROSS - 1.0)))
                .child(
                    div()
                        .mb_8()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(title)
                        .child(buttons(&model)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(GAP))
                        .gap_y(px(36.0))
                        .children(recent.iter().enumerate().map(|(i, r)| self.book(i, r, cx))),
                ),
        )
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
