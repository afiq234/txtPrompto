//! The top of the window: menus on the left, the way to every command in the
//! middle, and how things look on the right.

use std::sync::{Arc, LazyLock};

use gpui_kit::{
    component::{Selectable, TitleBar as WindowBar, WindowExt, button::ButtonVariants, popover::Popover},
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, MenuBar, chip, icon, icon_button};

use super::{
    keys,
    look::Look,
    model::{AppModel, act, on_click},
};
use crate::{
    action::{Action, Cmd},
    command::hint,
    menu::menus,
};

/// Below this there is no room for the box in the middle.
const ROOM_FOR_TITLE: Pixels = px(860.0);

/// The fox from the app icon, without its tile, which is too fine to make out here.
static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/icon/fox-64.png").to_vec()))
});

pub struct TitleBar {
    model: Entity<AppModel>,
    menu_bar: Entity<MenuBar>,
    look: Entity<Look>,
    look_open: bool,
    _changes: Subscription,
}

impl TitleBar {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let titles: Vec<SharedString> =
            model.read(cx).state.tables.menus.iter().map(|m| m.label.clone().into()).collect();
        let source = model.clone();
        let menu_bar = cx.new(|_| {
            MenuBar::new(titles, move |window, cx| {
                let typing = window.has_focused_input(cx);
                keys::bar(menus(&source.read(cx).state, typing))
            })
        });
        let look = cx.new(|cx| Look::new(model.clone(), window, cx));
        let changes = cx.observe(&model, |this, model, cx| {
            // Opening a dialog from the look panel leaves the panel behind.
            this.look_open &= model.read(cx).state.dialog.is_none();
            cx.notify();
        });
        Self { model, menu_bar, look, look_open: false, _changes: changes }
    }

    pub fn open_menus(&self, window: &mut Window, cx: &mut App) {
        self.menu_bar.update(cx, |m, cx| m.toggle(0, window, cx));
    }

    fn command_box(&self, cx: &App) -> impl IntoElement {
        let s = &self.model.read(cx).state;
        let p = cx.palette();
        let title = s.book.as_ref().map_or("txtPromto".into(), |b| SharedString::from(b.info.title.clone()));
        let (model, hover) = (self.model.clone(), p.hover());
        div()
            .id("command-box")
            .test_support()
            .role(Role::Button)
            .aria_label("Command palette")
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(24.0))
            .w_full()
            .max_w(px(420.0))
            .px_3()
            .rounded_md()
            .border_1()
            .border_color(p.border)
            .text_size(p.small())
            .text_color(p.muted)
            .cursor_pointer()
            .hover(|s| s.bg(hover))
            .child(icon("search").size(px(13.0)).flex_none())
            .child(div().min_w_0().truncate().child(title))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, _, cx| act(&model, Action::Cmd(Cmd::CommandPalette), cx))
    }
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let roomy = window.viewport_size().width >= ROOM_FOR_TITLE;
        let model = &self.model;
        let s = &model.read(cx).state;
        let p = cx.palette();
        let tables = &s.tables;
        let look = self.look.clone();
        WindowBar::new().child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap_2()
                .text_size(p.font_size)
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .child(img(ImageSource::Image(LOGO.clone())).size(px(20.0)).flex_none())
                        .child(self.menu_bar.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .justify_center()
                        .when(roomy, |el| el.child(self.command_box(cx))),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .pr_2()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(Cmd::InstallUpdate.enabled(s).then(|| {
                            let words = Cmd::InstallUpdate.label();
                            let button = if roomy {
                                chip("install-update", words).primary().tooltip(s.upgrade.phase.to_string())
                            } else {
                                icon_button("install-update", "download", words)
                            };
                            button.on_click(on_click(model, || Action::Cmd(Cmd::InstallUpdate)))
                        }))
                        .child(
                            Popover::new("look")
                                .anchor(Anchor::TopRight)
                                .open(self.look_open)
                                .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                                    this.look_open = *open;
                                    cx.notify();
                                }))
                                .trigger(icon_button(
                                    "look-button",
                                    if p.dark { "moon" } else { "sun" },
                                    "Light and look",
                                ))
                                .content(move |_, _, _| look.clone()),
                        )
                        .child(
                            icon_button("assistant-toggle", "panel-right", hint(tables, Cmd::ToggleAssistant))
                                .selected(s.settings.assistant_open)
                                .on_click(on_click(model, || Action::Cmd(Cmd::ToggleAssistant))),
                        )
                        .child(
                            icon_button("settings-button", "settings", hint(tables, Cmd::Settings))
                                .on_click(on_click(model, || Action::Cmd(Cmd::Settings))),
                        ),
                ),
        )
    }
}
