//! Things other things sit on, or under.

use gpui_kit::{prelude::*, *};

use crate::{ActivePalette, controls::Click, icon_button};

/// A raised box with a hairline around it.
pub fn card(cx: &App) -> Div {
    let p = cx.palette();
    div().bg(p.raised).border_1().border_color(p.border).rounded_lg()
}

/// Someone else's words, with a bar beside them.
pub fn quote(text: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div().pl_2().border_l_2().border_color(p.accent).text_size(p.small()).text_color(p.muted).child(text.into())
}

/// A tint over everything that lets the pointer through.
pub fn veil(color: Hsla) -> impl IntoElement {
    // Late, so it also covers menus and dialogs.
    deferred(div().absolute().inset_0().bg(color)).with_priority(1000)
}

/// A box in the middle of the window, with the rest dimmed behind it. A click
/// outside calls `dismiss`.
pub fn modal(
    id: impl Into<ElementId>,
    size: Size<Pixels>,
    content: impl IntoElement,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let shade = black().opacity(if cx.palette().dark { 0.5 } else { 0.28 });
    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(shade)
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
        .child(
            card(cx)
                .id(id)
                .test_support()
                .role(Role::Dialog)
                .occlude()
                .shadow_xl()
                .overflow_hidden()
                .w(size.width)
                .max_w_full()
                .max_h_full()
                .when(size.height > px(0.0), |s| s.h(size.height))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content),
        )
}

/// A short message at the bottom of the window.
#[derive(IntoElement)]
pub struct Toast {
    text: SharedString,
    dismiss: Click,
}

impl Toast {
    pub fn new(
        text: impl Into<SharedString>,
        dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { text: text.into(), dismiss: Box::new(dismiss) }
    }
}

impl RenderOnce for Toast {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div().absolute().bottom(px(24.0)).left_0().right_0().px_4().flex().justify_center().child(
            card(cx)
                .id("toast")
                .test_support()
                .role(Role::Status)
                .occlude()
                .shadow_lg()
                .max_w(px(480.0))
                .p_3()
                .flex()
                .items_start()
                .gap_2()
                .child(div().flex_1().min_w_0().child(self.text))
                .child(icon_button("dismiss", "x", "Dismiss").on_click(self.dismiss)),
        )
    }
}

/// What to show where there is nothing yet: a line, a hint, and what to do.
#[derive(IntoElement)]
pub struct EmptyState {
    title: SharedString,
    hint: SharedString,
    children: Vec<AnyElement>,
}

impl EmptyState {
    pub fn new(title: impl Into<SharedString>, hint: impl Into<SharedString>) -> Self {
        Self { title: title.into(), hint: hint.into(), children: Vec::new() }
    }
}

impl ParentElement for EmptyState {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        div()
            .flex()
            .flex_col()
            .items_center()
            // Narrower than its words: wrap them, don't run over the edges.
            .min_w_0()
            .max_w_full()
            .gap_2()
            .text_center()
            .when(!self.title.is_empty(), |s| {
                s.child(div().text_size(p.font_size * 1.3).font_weight(FontWeight::SEMIBOLD).child(self.title))
            })
            .when(!self.hint.is_empty(), |s| s.child(div().max_w(px(340.0)).text_color(p.muted).child(self.hint)))
            .children(self.children)
    }
}
