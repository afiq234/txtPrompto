//! A menu bar like the ones editors have: click to open, then move along it
//! with the pointer or the arrow keys.

use std::rc::Rc;

use gpui_kit::{
    base::actions::{SelectLeft, SelectRight},
    component::{
        Selectable, Sizable,
        button::{Button, ButtonVariants},
        menu::{PopupMenu, PopupMenuItem},
    },
    prelude::*,
    *,
};

pub enum BarItem {
    Separator,
    Item { label: SharedString, action: Box<dyn Action>, enabled: bool, checked: bool },
    Submenu { label: SharedString, items: Vec<BarItem> },
}

impl Clone for BarItem {
    fn clone(&self) -> Self {
        match self {
            Self::Separator => Self::Separator,
            Self::Item { label, action, enabled, checked } => Self::Item {
                label: label.clone(),
                action: action.boxed_clone(),
                enabled: *enabled,
                checked: *checked,
            },
            Self::Submenu { label, items } => Self::Submenu { label: label.clone(), items: items.clone() },
        }
    }
}

#[derive(Clone)]
pub struct BarMenu {
    pub title: SharedString,
    pub items: Vec<BarItem>,
}

type Source = Rc<dyn Fn(&mut Window, &mut App) -> Vec<BarMenu>>;

struct Open {
    at: usize,
    /// As they were when the bar opened, while the last view had the focus.
    menus: Vec<BarMenu>,
    popup: Entity<PopupMenu>,
    _closed: Subscription,
}

pub struct MenuBar {
    titles: Vec<SharedString>,
    source: Source,
    open: Option<Open>,
    /// Who had the keyboard before the bar opened. Its actions go there.
    before: Option<FocusHandle>,
}

impl MenuBar {
    /// `source` is asked each time the bar opens, so what is enabled or
    /// ticked is never out of date.
    pub fn new(
        titles: impl IntoIterator<Item = SharedString>,
        source: impl Fn(&mut Window, &mut App) -> Vec<BarMenu> + 'static,
    ) -> Self {
        Self { titles: titles.into_iter().collect(), source: Rc::new(source), open: None, before: None }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn toggle(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|o| o.at == at) {
            self.close(window, cx);
        } else {
            self.show(at, window, cx);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            if let Some(before) = self.before.take() {
                window.focus(&before, cx);
            }
            cx.notify();
        }
    }

    fn show(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let menus = match self.open.take() {
            Some(open) => open.menus,
            None => {
                self.before = window.focused(cx);
                (self.source.clone())(window, cx)
            }
        };
        let Some(menu) = menus.get(at).cloned() else { return };
        let before = self.before.clone();
        let popup = PopupMenu::build(window, cx, move |popup, window, cx| {
            let popup = popup.min_w(px(230.0)).accessibility_label(menu.title.clone());
            fill(popup, &menu.items, before.as_ref(), window, cx)
        });
        let closed = cx.subscribe_in(&popup, window, |this, popup, _: &DismissEvent, window, cx| {
            // A menu replaced by its neighbour also says goodbye.
            if this.open.as_ref().is_some_and(|o| o.popup == *popup) {
                this.close(window, cx);
            }
        });
        popup.read(cx).focus_handle(cx).focus(window, cx);
        self.open = Some(Open { at, menus, popup, _closed: closed });
        cx.notify();
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.open {
            let next = (open.at as isize + by).rem_euclid(self.titles.len() as isize);
            self.show(next as usize, window, cx);
        }
    }
}

fn fill(
    mut popup: PopupMenu,
    items: &[BarItem],
    context: Option<&FocusHandle>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    if let Some(handle) = context {
        popup = popup.action_context(handle.clone());
    }
    for item in items {
        popup = match item {
            BarItem::Separator => popup.separator(),
            BarItem::Item { label, action, enabled, checked } => popup.item(
                PopupMenuItem::new(label.clone()).action(action.boxed_clone()).disabled(!enabled).checked(*checked),
            ),
            BarItem::Submenu { label, items } => {
                let (items, context) = (items.clone(), context.cloned());
                popup.submenu(label.clone(), window, cx, move |sub, window, cx| {
                    let sub = if items.len() > 14 { sub.max_h(px(420.0)).scrollable(true) } else { sub };
                    fill(sub, &items, context.as_ref(), window, cx)
                })
            }
        };
    }
    popup
}

impl Render for MenuBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let titles = self.titles.clone().into_iter().enumerate();
        div()
            .id("menu-bar")
            .role(Role::MenuBar)
            .flex()
            .items_center()
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| this.step(-1, window, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| this.step(1, window, cx)))
            .children(titles.map(|(i, title)| {
                let popup = self.open.as_ref().filter(|o| o.at == i).map(|o| o.popup.clone());
                div()
                    .id(("menu", i))
                    .relative()
                    .child(
                        Button::new(("menu-title", i))
                            .ghost()
                            .small()
                            .compact()
                            .label(title)
                            .tab_stop(false)
                            .selected(popup.is_some())
                            .aria_expanded(popup.is_some())
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                // Keep the focus where it was, and the window still.
                                window.prevent_default();
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, window, cx| this.toggle(i, window, cx))),
                    )
                    .on_hover(cx.listener(move |this, over: &bool, window, cx| {
                        if *over && this.open.as_ref().is_some_and(|o| o.at != i) {
                            this.show(i, window, cx);
                        }
                    }))
                    .when_some(popup, |s, popup| {
                        s.child(
                            deferred(
                                anchored()
                                    .anchor(Anchor::TopLeft)
                                    .snap_to_window_with_margin(px(8.0))
                                    .child(div().occlude().top_1().child(popup)),
                            )
                            .with_priority(500),
                        )
                    })
            }))
    }
}
