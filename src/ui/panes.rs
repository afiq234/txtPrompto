//! The middle of the window: the book, and the roadmap once it is open.
//!
//! They stand side by side, or as two tabs over one place. A tab dragged to
//! the left or right half goes there; dropped on the other one's bar, the two
//! become tabs again. This file only places them. What a roadmap is, and
//! where it comes from, is in `roadmap`.

use gpui_kit::{prelude::*, *};
use promto_kit::{
    ActivePalette, card, icon, icon_button,
    split::{self, Side},
};

use super::{
    model::AppModel,
    reader::Reader,
    roadmap::{Roadmap, RoadmapNews},
};
use crate::state::Face;

/// Narrower than this, neither can be read.
const LEAST: Pixels = px(300.0);
const MIDDLE: &str = "middle-edge";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Book,
    Map,
}

/// A tab on its way somewhere, as drawn under the pointer.
#[derive(Clone)]
struct Carried {
    tab: Tab,
    label: SharedString,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        card(cx)
            .px_3()
            .py_1()
            .max_w(px(220.0))
            .truncate()
            .font_family(p.font.clone())
            .text_size(p.small())
            .text_color(p.text)
            .child(self.label.clone())
    }
}

pub struct Panes {
    model: Entity<AppModel>,
    reader: Entity<Reader>,
    roadmap: Entity<Roadmap>,
    /// There is a roadmap tab, and the roadmap is to be seen.
    open: bool,
    shown: bool,
    /// The side the roadmap is on, or `None` for tabs.
    side: Option<Side>,
    /// The part of the width on the left.
    share: f32,
    /// When last drawn, there was room for both, and both were on screen.
    room: bool,
    both: bool,
    /// Where the reader was, to notice when something leads elsewhere.
    place: Option<(usize, Face)>,
    _subscriptions: [Subscription; 3],
}

impl Panes {
    pub fn new(
        model: Entity<AppModel>,
        reader: Entity<Reader>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let roadmap = cx.new(|cx| Roadmap::new(model.clone(), window, cx));
        let subscriptions = [
            cx.observe(&model, Self::follow),
            cx.observe(&roadmap, |_, _, cx| cx.notify()),
            cx.subscribe(&roadmap, |this, _, news: &RoadmapNews, cx| {
                match news {
                    RoadmapNews::Gone => this.open = false,
                    RoadmapNews::WentToPage if !this.both => this.shown = false,
                    RoadmapNews::WentToPage => {}
                }
                cx.notify();
            }),
        ];
        Self {
            model,
            reader,
            roadmap,
            open: false,
            shown: false,
            side: Some(Side::Right),
            share: 0.5,
            room: true,
            both: false,
            place: None,
            _subscriptions: subscriptions,
        }
    }

    /// Show the roadmap, or put it out of sight. A job goes on meanwhile.
    pub fn toggle_roadmap(&mut self, cx: &mut Context<Self>) {
        if !self.roadmap.update(cx, |r, cx| r.prepare(cx)) {
            return;
        }
        self.shown = !(self.open && self.shown);
        self.open = true;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.roadmap.update(cx, |r, cx| r.stop(cx));
        self.open = false;
        cx.notify();
    }

    fn follow(&mut self, model: Entity<AppModel>, cx: &mut Context<Self>) {
        let place = model.read(cx).state.book.as_ref().map(|b| (b.page, b.face));
        if self.open && self.shown && !self.both && place != self.place {
            // Something led to another page, so that is what to look at.
            self.shown = false;
        }
        self.place = place;
        cx.notify();
    }

    fn put(&mut self, side: Option<Side>, cx: &mut Context<Self>) {
        (self.side, self.shown) = (side, true);
        cx.notify();
    }

    /// A tab was let go over this half.
    fn dropped(&mut self, tab: Tab, half: Side, cx: &mut Context<Self>) {
        let other = if half == Side::Left { Side::Right } else { Side::Left };
        self.put(Some(if tab == Tab::Map { half } else { other }), cx);
    }

    fn tab(&self, tab: Tab, on: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = cx.palette();
        let (id, name, symbol, label) = match tab {
            Tab::Book => {
                let title = self.model.read(cx).state.book.as_ref().map_or(String::new(), |b| b.info.title.clone());
                ("tab-book", "Book tab", "book-open", title)
            }
            Tab::Map if self.roadmap.read(cx).is_working(cx) => {
                ("tab-roadmap", "Roadmap tab", "route", "Roadmap…".into())
            }
            Tab::Map => ("tab-roadmap", "Roadmap tab", "route", "Roadmap".into()),
        };
        let (label, hover) = (SharedString::from(label), p.hover());
        div()
            .id(id)
            .test_support()
            .role(Role::Tab)
            .aria_label(name)
            .aria_selected(on)
            .flex()
            .items_center()
            .gap_2()
            .h_full()
            .min_w_0()
            .max_w(px(260.0))
            .px_3()
            .border_r_1()
            .border_color(p.border)
            .text_size(p.small())
            .cursor_pointer()
            .map(|s| if on { s.bg(p.bg) } else { s.text_color(p.muted).hover(move |s| s.bg(hover)) })
            .child(icon(symbol).size(px(13.0)).flex_none().when(on, |i| i.text_color(p.accent)))
            .child(div().min_w_0().truncate().child(label.clone()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.shown = this.both || tab == Tab::Map;
                cx.notify();
            }))
            .on_drag(Carried { tab, label }, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .when(tab == Tab::Map, |s| {
                s.child(icon_button("close-roadmap", "x", "Close the roadmap").on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close(cx);
                    },
                )))
            })
    }

    /// A bar of tabs. `alone` is the tab whose own bar this is, if they are apart.
    fn bar(&self, id: &'static str, alone: Option<Tab>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = cx.palette();
        let lit = p.accent.opacity(0.16);
        let tabs = match alone {
            Some(tab) => vec![self.tab(tab, true, cx)],
            None => vec![self.tab(Tab::Book, !self.shown, cx), self.tab(Tab::Map, self.shown, cx)],
        };
        div()
            .id(id)
            .flex()
            .flex_none()
            .w_full()
            .h(px(32.0))
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border)
            .children(tabs)
            .child(div().flex_1())
            .when(self.room && alone != Some(Tab::Book), |s| {
                let apart = alone.is_some();
                let (symbol, hint) = if apart { ("panel-top", "Show as tabs") } else { ("columns-2", "Side by side") };
                s.child(div().flex().flex_none().items_center().px_2().child(
                    icon_button("arrange-panes", symbol, hint)
                        .on_click(cx.listener(move |this, _, _, cx| this.put((!apart).then_some(Side::Right), cx))),
                ))
            })
            // Its own tab coming back changes nothing.
            .when_some(alone, |s, own| {
                s.drag_over::<Carried>(move |s, c, _, _| if c.tab == own { s } else { s.bg(lit) }).on_drop(cx.listener(
                    move |this, c: &Carried, _, cx| {
                        if c.tab != own {
                            this.put(None, cx);
                        }
                    },
                ))
            })
    }

    /// The two halves a tab can be dropped on, there only while one is dragged.
    fn halves(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let accent = cx.palette().accent;
        let half = |id: &'static str, side: Side| {
            div()
                .id(id)
                .flex_1()
                .h_full()
                .drag_over::<Carried>(move |s, _, _, _| s.bg(accent.opacity(0.16)))
                .on_drop(cx.listener(move |this, c: &Carried, _, cx| this.dropped(c.tab, side, cx)))
        };
        div()
            .absolute()
            .top(px(32.0))
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .child(half("left-half", Side::Left))
            .child(half("right-half", Side::Right))
    }

    fn scene(&mut self, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        self.room = width >= LEAST * 2.0;
        self.both = self.room && self.open && self.shown && self.side.is_some();
        let cx = &*cx;
        if !self.open {
            return self.reader.clone().into_any_element();
        }
        let content = |tab: Tab| match tab {
            Tab::Book => self.reader.clone().into_any_element(),
            Tab::Map => self.roadmap.read(cx).view().into_any_element(),
        };
        let pane = |id: &'static str, alone: Option<Tab>, tab: Tab| {
            let inner = div().flex_1().min_h_0().w_full().child(content(tab));
            div().relative().flex().flex_col().h_full().min_w_0().child(self.bar(id, alone, cx)).child(inner)
        };
        let body = if self.both {
            let (left, right) =
                if self.side == Some(Side::Left) { (Tab::Map, Tab::Book) } else { (Tab::Book, Tab::Map) };
            let least = LEAST / width;
            let wide = width * self.share.clamp(least, 1.0 - least);
            let border = cx.palette().border;
            div()
                .flex()
                .size_full()
                .child(
                    pane("left-bar", Some(left), left)
                        .flex_none()
                        .w(wide)
                        .border_r_1()
                        .border_color(border)
                        .child(split::edge(MIDDLE, Side::Right, cx)),
                )
                .child(pane("right-bar", Some(right), right).flex_1())
        } else {
            pane("bar", None, if self.shown { Tab::Map } else { Tab::Book }).w_full()
        };
        let this = cx.entity();
        let around = split::on_edge_drag(div(), move |edge, left, right, _, cx| {
            if edge == MIDDLE {
                this.update(cx, |this, cx| {
                    this.share = left / (left + right);
                    cx.notify();
                });
            }
        });
        around
            .relative()
            .size_full()
            .child(body)
            .when(self.room && cx.has_active_drag(), |s| s.child(self.halves(cx)))
            .into_any_element()
    }
}

impl Render for Panes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        // Built once its size is known, as there may not be room for both.
        div().size_full().child(container_query(move |view, _, cx| this.update(cx, |this, cx| this.scene(view.width, cx))))
    }
}
