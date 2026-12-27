//! An edge that can be dragged to make a side panel wider or narrower.
//!
//! The owner keeps the width. It puts an [`edge`] on the panel and hears
//! about drags through [`on_edge_drag`] on the element around it all.

use gpui_kit::{prelude::*, *};

use crate::ActivePalette;

/// The edge being dragged, by name.
#[derive(Clone)]
struct Dragged(SharedString);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The strip to grab, lying over one side of the panel it is a child of.
pub fn edge(name: impl Into<SharedString>, side: Side, cx: &App) -> impl IntoElement {
    let name = name.into();
    let accent = cx.palette().accent;
    div()
        .id(name.clone())
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(5.0))
        .map(|s| if side == Side::Left { s.left_0() } else { s.right_0() })
        .cursor_col_resize()
        .hover(|s| s.bg(accent.opacity(0.55)))
        .occlude()
        .on_drag(Dragged(name), |dragged, _, _, cx| cx.new(|_| dragged.clone()))
}

/// Tell `moved` which edge is being dragged, and how far the pointer is from
/// the left and from the right of `around`.
pub fn on_edge_drag<E: InteractiveElement>(
    around: E,
    moved: impl Fn(&str, Pixels, Pixels, &mut Window, &mut App) + 'static,
) -> E {
    around.on_drag_move::<Dragged>(move |event, window, cx| {
        let name = event.drag(cx).0.clone();
        let x = event.event.position.x;
        moved(&name, x - event.bounds.left(), event.bounds.right() - x, window, cx);
    })
}
