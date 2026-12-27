//! Right panel: the conversation, and the box you type in.

use std::sync::Arc;

use gpui_kit::{
    component::{
        Disableable, Sizable,
        button::{Button, ButtonVariants},
        input::{InputEvent, Textarea, TextareaState},
        popover::Popover,
        scroll::ScrollableElement,
        text::TextView,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, EmptyState, Loader, Row, card, choice, icon, icon_button, quote};

use super::{
    model::{AppModel, act, on_click},
    style::{icon_name, motion},
};
use crate::{
    action::{Action, Cmd},
    command::hint,
    data::Place,
    state::{Message, Role as Who, State},
};

pub struct Assistant {
    model: Entity<AppModel>,
    draft: Entity<TextareaState>,
    scroll: ScrollHandle,
    models: ScrollHandle,
    models_open: bool,
    /// How much was said when last drawn, to follow new words.
    said: usize,
    /// Stands in for every picture an answer asks for.
    blank: Arc<RenderImage>,
    _subscriptions: [Subscription; 2],
}

impl Assistant {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Enter sends; Shift+Enter starts a new line.
        let draft = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).submit_on_enter(true));
        let subscriptions = [
            cx.observe_in(&model, window, Self::follow),
            cx.subscribe(&draft, |this, draft, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = draft.read(cx).value().to_string();
                    act(&this.model, Action::Draft(text), cx);
                }
                InputEvent::PressEnter { shift: false, .. } => act(&this.model, Action::Ask, cx),
                _ => {}
            }),
        ];
        let blank = Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]));
        Self {
            model,
            draft,
            scroll: ScrollHandle::new(),
            models: ScrollHandle::new(),
            models_open: false,
            said: 0,
            blank,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_draft(&self, window: &mut Window, cx: &mut App) {
        self.draft.update(cx, |d, cx| d.focus(window, cx));
    }

    fn follow(&mut self, model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) {
        let s = &model.read(cx).state;
        let hint = match (&s.book, s.chat.messages.is_empty()) {
            (None, _) => "Ask anything",
            (Some(_), true) => "Ask about this page",
            (Some(_), false) => "Ask a follow-up",
        };
        let draft = s.chat.draft.clone();
        let count = s.chat.messages.len();
        let said = s.chat.messages.iter().map(|m| 1 + m.text.len() + m.error.len()).sum();
        if said != self.said {
            // Stay at the end unless the reader has scrolled up to reread.
            let left = self.scroll.max_offset().y + self.scroll.offset().y;
            let asked = count > 0 && s.chat.messages[count - 1].text.is_empty();
            if left < px(40.0) || asked || self.said == 0 {
                self.scroll.scroll_to_bottom();
            }
            self.said = said;
        }
        self.draft.update(cx, |d, cx| {
            d.set_placeholder(hint, window, cx);
            if d.value() != draft {
                d.set_value(draft, window, cx);
            }
        });
        cx.notify();
    }

    fn header(&self, s: &State) -> impl IntoElement {
        let model = &self.model;
        let (symbol, wide) = if s.assistant_wide {
            ("minimize-2", "Narrower (Ctrl+Shift+J)")
        } else {
            ("maximize-2", "Wider (Ctrl+Shift+J)")
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Assistant"))
            .when(!s.chat.messages.is_empty(), |el| {
                el.child(
                    icon_button("new-chat", "square-pen", hint(&s.tables, Cmd::NewChat))
                        .on_click(on_click(model, || Action::Cmd(Cmd::NewChat))),
                )
            })
            .child(icon_button("widen", symbol, wide).on_click(on_click(model, || Action::Cmd(Cmd::WidenAssistant))))
            .child(
                icon_button("hide-assistant", "panel-right-close", "Hide the assistant (Ctrl+J)")
                    .on_click(on_click(model, || Action::Cmd(Cmd::ToggleAssistant))),
            )
    }

    fn welcome(&self, s: &State, cx: &App) -> impl IntoElement {
        let place = div().size_full().flex().items_center().justify_center();
        if s.book.is_none() {
            return place.child(EmptyState::new("", "Open something to read, and ask about it here."));
        }
        let assists = s.tables.assists.row.iter().filter(|a| a.on.contains(&Place::Page));
        // One centred column: the words and the buttons share both edges.
        place.p_4().child(
            div()
                .w_full()
                .max_w(px(300.0))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .pb_2()
                        .text_color(cx.palette().muted)
                        .child("Select anything you don't understand, or ask about the page."),
                )
                .children(assists.map(|a| {
                    let id = a.id.clone();
                    choice(SharedString::from(format!("page-{id}")), icon(icon_name(&a.icon)), a.label.clone())
                        .on_click(on_click(&self.model, move || Action::Assist(id.clone())))
                })),
        )
    }

    fn messages(&self, s: &State, cx: &App) -> impl IntoElement {
        let last = s.chat.messages.len() - 1;
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("messages")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pr_2()
                    .pb_2()
                    .children(s.chat.messages.iter().enumerate().map(|(i, m)| match m.role {
                        Who::Reader => reader_says(m, cx).into_any_element(),
                        Who::Assistant => {
                            self.answer(i, m, i == last && s.chat.job.is_some(), s, cx).into_any_element()
                        }
                    })),
            )
            .vertical_scrollbar(&self.scroll)
    }

    fn answer(&self, i: usize, m: &Message, live: bool, s: &State, cx: &App) -> impl IntoElement {
        let p = cx.palette();
        let (text, blank) = (m.text.clone(), self.blank.clone());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .when(!m.text.is_empty(), |el| {
                // An answer is not to be trusted with fetching pictures: the
                // address alone could carry off what was asked.
                let view = TextView::markdown(("answer", i), m.text.clone())
                    .selectable(true)
                    .image_source(move |_| ImageSource::Render(blank.clone()));
                el.child(view)
            })
            .when(live && m.text.is_empty(), |el| {
                el.child(
                    div().py_4().flex().justify_center().child(
                        Loader::new("asking", format!("Asking {}", m.note))
                            .size(px(120.0))
                            .motion(motion(s.settings.loading)),
                    ),
                )
            })
            .when(!m.error.is_empty(), |el| {
                el.child(div().text_color(if m.error == "Stopped" { p.muted } else { p.danger }).child(m.error.clone()))
            })
            .when(!live && !m.text.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(p.small())
                        .text_color(p.muted)
                        .child(m.note.clone())
                        .child(icon_button(("copy-answer", i), "copy", "Copy answer").on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                        })),
                )
            })
    }

    fn compose(&self, s: &State, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let busy = s.chat.job.is_some();
        let ready = busy || !s.chat.draft.trim().is_empty();
        let (symbol, hint) = if busy { ("square", "Stop") } else { ("arrow-up", "Send (Enter)") };
        let selected = s.book.as_ref().and_then(|b| b.selected_text());
        let (small, muted) = (p.small(), p.muted);
        card(cx)
            .flex()
            .flex_col()
            .flex_none()
            .gap_1()
            .p_2()
            .when_some(selected, |el, text| {
                let line: String = text.chars().take(200).map(|c| if c == '\n' { ' ' } else { c }).collect();
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(small)
                        .text_color(muted)
                        .child(icon("quote").size(px(13.0)).flex_none())
                        .child(div().flex_1().min_w_0().truncate().child(line))
                        .child(
                            icon_button("drop-quote", "x", "Don't include this passage")
                                .on_click(on_click(&self.model, || Action::Select(None))),
                        ),
                )
            })
            .child(Textarea::new(&self.draft).appearance(false))
            .child(
                div().flex().items_center().justify_between().child(self.model_menu(s, cx)).child(
                    Button::new("send")
                        .primary()
                        .small()
                        .rounded(px(15.0))
                        .icon(icon(symbol))
                        .tooltip(hint)
                        .accessibility_label(hint)
                        .disabled(!ready)
                        .on_click(on_click(&self.model, move || if busy { Action::StopAi } else { Action::Ask })),
                ),
            )
    }

    fn model_menu(&self, s: &State, cx: &Context<Self>) -> impl IntoElement {
        let (provider, model) = (&s.provider().name, s.model());
        let name = if model.is_empty() { provider.clone() } else { format!("{provider} · {model}") };
        let name: String = name.chars().take(34).collect();
        let (this, scroll) = (self.model.clone(), self.models.clone());
        Popover::new("models")
            .anchor(Anchor::BottomLeft)
            .open(self.models_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.models_open = *open;
                if *open {
                    this.model.update(cx, |m, cx| m.probe(cx));
                }
                cx.notify();
            }))
            .trigger(Button::new("model-button").ghost().small().compact().label(name).dropdown_caret(true))
            .content(move |_, _, cx| model_list(&this, &scroll, cx))
    }
}

/// Every provider with its state, then the models of the chosen one.
fn model_list(model: &Entity<AppModel>, scroll: &ScrollHandle, cx: &App) -> impl IntoElement + use<> {
    let s = &model.read(cx).state;
    let p = cx.palette();
    let now = s.provider();
    let providers = s.tables.providers.iter().map(|row| {
        let note = match s.status.get(&row.id) {
            None => "Checking",
            Some(st) if !st.ready => "Set up",
            Some(_) if row.local => "On this computer",
            Some(_) => "Ready",
        };
        let on = row.id == now.id;
        let id = row.id.clone();
        Row::new(SharedString::from(format!("provider-{id}")), row.name.clone())
            .icon(if on { "check" } else { "circle" })
            .note(note)
            .selected(on)
            .on_click(on_click(model, move || Action::SetProvider(id.clone())))
    });
    let list = div().w(px(330.0)).flex().flex_col().children(providers).child(
        div().my_2().h(px(1.0)).flex_none().bg(p.border),
    );
    let small = || div().px_2().text_size(p.small()).text_color(p.muted);
    if let Some(st) = s.status.get(&now.id).filter(|st| !st.ready) {
        return list.child(small().child(st.detail.clone()));
    }
    let chosen = s.settings.models.get(&now.id).map_or("", String::as_str);
    let names = std::iter::once(String::new()).chain(s.models());
    let rows = names.enumerate().map(|(i, name)| {
        let label = if name.is_empty() { "Default".to_owned() } else { name.clone() };
        Row::new(("model", i), label)
            .selected(chosen == name)
            .on_click(on_click(model, move || Action::SetModel(name.clone())))
    });
    list.child(small().child(format!("{} model", now.name))).child(
        div()
            .id("model-names")
            .max_h(px(210.0))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .flex()
            .flex_col()
            .children(rows),
    )
}

fn reader_says(m: &Message, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let short: String = m.quote.chars().take(280).collect();
    let dots = if short.len() < m.quote.len() { "…" } else { "" };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .pt_2()
        .child(
            card(cx)
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .when(!short.is_empty(), |el| el.child(quote(format!("{short}{dots}"), cx)))
                .child(m.text.clone()),
        )
        .when(!m.note.is_empty(), |el| {
            el.child(div().text_size(p.small()).text_color(p.muted).child(m.note.clone()))
        })
}

impl Render for Assistant {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let s = &self.model.read(cx).state;
        let body = if s.chat.messages.is_empty() {
            self.welcome(s, cx).into_any_element()
        } else {
            self.messages(s, cx).into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(cx.palette().panel)
            .child(self.header(s))
            .child(div().flex_1().min_h_0().child(body))
            .child(self.compose(s, cx))
    }
}
