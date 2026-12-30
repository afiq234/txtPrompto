//! The strip above an open book: where you are, and how big it is.

use gpui_kit::{
    component::{
        Disableable, Selectable, Sizable, Size,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem},
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, icon_button};

use super::{
    keys::Invoke,
    model::{AppModel, act, on_click},
    reading_timer::ReadingTimer,
};
use crate::{
    action::{Action, Cmd},
    command::hint,
    doc::Kind,
    menu::Run,
    state::Face,
};

pub struct Toolbar {
    model: Entity<AppModel>,
    timer: Entity<ReadingTimer>,
    page: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl Toolbar {
    pub fn new(
        model: Entity<AppModel>,
        timer: Entity<ReadingTimer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let page = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.show_page(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&page, window, |this, page, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    if let Ok(n) = page.read(cx).value().trim().parse::<usize>() {
                        act(&this.model, Action::GoTo(n.saturating_sub(1)), cx);
                    }
                    // Give the keys back to the page.
                    window.blur(cx);
                }
                InputEvent::Blur => this.write_page(window, cx),
                _ => {}
            }),
        ];
        let this = Self { model, timer, page, _subscriptions: subscriptions };
        this.write_page(window, cx);
        this
    }

    pub fn focus_page_box(&self, window: &mut Window, cx: &mut App) {
        self.page.update(cx, |page, cx| page.focus(window, cx));
        window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
    }

    /// The box shows the page, except while someone is typing in it.
    fn show_page(&self, window: &mut Window, cx: &mut App) {
        if !self.page.read(cx).focus_handle(cx).is_focused(window) {
            self.write_page(window, cx);
        }
    }

    fn write_page(&self, window: &mut Window, cx: &mut App) {
        let now = self.model.read(cx).state.book.as_ref().map_or(String::new(), |b| (b.page + 1).to_string());
        self.page.update(cx, |page, cx| {
            if page.value() != now {
                page.set_value(now, window, cx);
            }
        });
    }
}

impl Render for Toolbar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = &self.model;
        let s = &model.read(cx).state;
        let p = cx.palette();
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(40.0))
            .px_2()
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border);
        let Some(b) = &s.book else { return bar };
        let button = |cmd: Cmd, icon: &str| {
            icon_button(SharedString::from(format!("{cmd:?}")), icon, hint(&s.tables, cmd))
                .selected(cmd.checked(s))
                .disabled(!cmd.enabled(s))
                .on_click(on_click(model, move || Action::Cmd(cmd)))
        };
        let gap = || div().w_2().flex_none();
        let size = if b.is_flowing() {
            format!("{:.0} pt", s.settings.font_size)
        } else {
            // 96 dots to the inch counts as actual size.
            format!("{:.0}%", b.scale * 75.0)
        };
        let size = Button::new("zoom").ghost().small().compact().label(size).tooltip("Size");
        let fit = [Cmd::FitWidth, Cmd::FitPage].map(|c| (c, c.checked(s)));
        let faces = [
            (Face::Pages, "file", "Read the original pages (Ctrl+T)"),
            (Face::Text, "text-align-start", "Read as clean text (Ctrl+T)"),
        ];
        bar.child(button(Cmd::ToggleSidebar, "panel-left"))
            .child(button(Cmd::Open, "folder-open"))
            .child(button(Cmd::CloseBook, "house"))
            .child(
                div()
                    .id("book-title")
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(b.info.title.clone()),
            )
            .when(b.info.kind == Kind::Paged, |bar| {
                bar.children(faces.map(|(face, icon, hint)| {
                    let (model, on) = (model.clone(), b.face == face);
                    icon_button(icon, icon, hint).selected(on).on_click(move |_, _, cx| {
                        if !on {
                            act(&model, Action::Cmd(Cmd::ToggleText), cx);
                        }
                    })
                }))
                .child(gap())
            })
            .when(b.info.pdf && !b.is_flowing(), |bar| bar.child(button(Cmd::ToggleEdit, "square-pen")).child(gap()))
            .child(button(Cmd::PrevPage, "chevron-left"))
            .child(
                div()
                    .w(px(46.0))
                    .flex_none()
                    .child(Input::new(&self.page).with_size(Size::Small).aria_label("Go to page")),
            )
            .child(div().flex_none().text_color(p.muted).text_size(p.small()).child(format!("/ {}", b.info.len())))
            .child(button(Cmd::NextPage, "chevron-right"))
            .child(gap())
            .child(button(Cmd::ZoomOut, "minus"))
            .child(size.dropdown_menu(move |menu, _, _| {
                fit.iter().fold(menu, |menu, (cmd, on)| {
                    menu.item(
                        PopupMenuItem::new(cmd.label())
                            .action(Box::new(Invoke(Run::Cmd(*cmd))))
                            .checked(*on),
                    )
                })
            }))
            .child(button(Cmd::ZoomIn, "plus"))
            .child(gap())
            .child(ReadingTimer::launcher(&self.timer, cx))
            .child(button(Cmd::FocusMode, "maximize"))
            .child(button(Cmd::Roadmap, "wand-sparkles").text_color(p.accent))
    }
}
