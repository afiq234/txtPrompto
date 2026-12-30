//! Left panel: the contents list and search.

use gpui_kit::{
    component::{
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, Row, icon};

use super::model::{AppModel, act};
use crate::{
    action::Action,
    state::{State, Tab},
};

const HIT: Pixels = px(66.0);

pub struct Sidebar {
    model: Entity<AppModel>,
    query: Entity<InputState>,
    contents: UniformListScrollHandle,
    hits: UniformListScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl Sidebar {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this book"));
        let subscriptions = [
            cx.observe_in(&model, window, |this, model, window, cx| {
                // Closing a book clears the query, so the box follows.
                let wanted = model.read(cx).state.query.clone();
                this.query.update(cx, |q, cx| {
                    if q.value() != wanted {
                        q.set_value(wanted, window, cx);
                    }
                });
                cx.notify();
            }),
            cx.subscribe(&query, |this, query, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = query.read(cx).value().to_string();
                    act(&this.model, Action::Search(text), cx);
                }
            }),
        ];
        Self {
            model,
            query,
            contents: UniformListScrollHandle::new(),
            hits: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.query.update(cx, |q, cx| q.focus(window, cx));
    }

    fn tab(&self, tab: Tab, label: &'static str, cx: &App) -> impl IntoElement {
        let p = cx.palette();
        let on = self.model.read(cx).state.tab == tab;
        let model = self.model.clone();
        div()
            .id(label)
            .test_support()
            .role(Role::Tab)
            .aria_label(label)
            .aria_selected(on)
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_color(if on { p.text } else { p.muted })
            .when(on, |s| s.bg(p.hover()))
            .child(label)
            .on_click(move |_, _, cx| act(&model, Action::ShowTab(tab), cx))
    }

    fn contents(&self, cx: &App) -> AnyElement {
        let Some(b) = &self.model.read(cx).state.book else { return Empty.into_any_element() };
        if b.info.outline.is_empty() {
            let muted = cx.palette().muted;
            return div().p_2().text_color(muted).child("This file has no table of contents.").into_any_element();
        }
        let model = self.model.clone();
        let list = uniform_list("contents", b.info.outline.len(), move |rows, _, cx| {
            let Some(b) = &model.read(cx).state.book else { return Vec::new() };
            let here = b.info.outline.iter().rposition(|o| o.page <= b.page);
            rows.filter_map(|i| b.info.outline.get(i).map(|o| (i, o)))
                .map(|(i, o)| {
                    let (model, page) = (model.clone(), o.page);
                    Row::new(("chapter", i), o.title.clone())
                        .indent(px(o.depth.min(5) as f32 * 14.0))
                        .quiet(o.depth > 0)
                        .selected(Some(i) == here)
                        .on_click(move |_, _, cx| act(&model, Action::GoTo(page), cx))
                })
                .collect()
        });
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(list.track_scroll(&self.contents).size_full())
            .vertical_scrollbar(&self.contents)
            .into_any_element()
    }

    fn search(&self, cx: &App) -> AnyElement {
        let s = &self.model.read(cx).state;
        let p = cx.palette();
        let searched = s.query.trim().chars().count() > 1;
        let model = self.model.clone();
        let list = uniform_list("hits", s.hits.len(), move |rows, _, cx| {
            let s = &model.read(cx).state;
            let p = cx.palette();
            rows.filter_map(|i| s.hits.get(i).map(|h| (i, h)))
                .map(|(i, h)| {
                    let (model, page) = (model.clone(), h.page);
                    let hover = p.hover();
                    let words = format!("{}{}{}", h.before, h.hit, h.after);
                    let range = h.before.len()..h.before.len() + h.hit.len();
                    let found =
                        HighlightStyle { color: Some(p.accent), font_weight: Some(FontWeight::BOLD), ..Default::default() };
                    div()
                        .id(("hit", i))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(format!("Page {}", h.page + 1))
                        .h(HIT)
                        .w_full()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .overflow_hidden()
                        .cursor_pointer()
                        .text_size(p.small())
                        .text_color(p.muted)
                        .hover(|s| s.bg(hover))
                        .child(div().child(format!("Page {}", h.page + 1)))
                        .child(div().line_clamp(2).child(StyledText::new(words).with_highlights([(range, found)])))
                        .on_click(move |_, _, cx| act(&model, Action::GoTo(page), cx))
                })
                .collect()
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.query).prefix(icon("search").text_color(p.muted)))
            .when(searched, |el| {
                el.child(div().text_size(p.small()).text_color(p.muted).child(summary(s))).child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .child(list.track_scroll(&self.hits).size_full())
                        .vertical_scrollbar(&self.hits),
                )
            })
            .into_any_element()
    }
}

fn summary(s: &State) -> String {
    let unread = s.book.as_ref().map_or(0, |b| b.texts.iter().filter(|x| x.is_none()).count());
    let mut line = match s.hits.len() {
        0 => "Nothing found".to_owned(),
        1 => "1 match".to_owned(),
        500.. => "First 500 matches".to_owned(),
        n => format!("{n} matches"),
    };
    if unread > 0 {
        line += &format!(", still reading {unread} pages");
    }
    line
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.model.read(cx).state.tab {
            Tab::Contents => self.contents(cx),
            Tab::Search => self.search(cx),
        };
        div()
            .size_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .bg(cx.palette().panel)
            .child(
                div()
                    .flex()
                    .gap_1()
                    .id("sidebar-tabs")
                    .role(Role::TabList)
                    .child(self.tab(Tab::Contents, "Contents", cx))
                    .child(self.tab(Tab::Search, "Search", cx)),
            )
            .child(body)
    }
}
