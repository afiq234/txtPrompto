//! Right panel: the conversation, and the box you type in.

use std::sync::{Arc, LazyLock};

use gpui_kit::{
    component::{
        Disableable, Selectable, Sizable,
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
    state::{Loading, Message, Role as Who, State, session_title},
};

pub struct Assistant {
    model: Entity<AppModel>,
    draft: Entity<TextareaState>,
    scroll: ScrollHandle,
    models: ScrollHandle,
    models_open: bool,
    sessions: ScrollHandle,
    sessions_open: bool,
    /// The past session whose delete button was pressed once.
    deleting: Option<usize>,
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
            sessions: ScrollHandle::new(),
            sessions_open: false,
            deleting: None,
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
            _ if s.chat.locked => "This session is locked. Asking starts a new one",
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

    fn header(&self, s: &State, cx: &Context<Self>) -> impl IntoElement {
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
            .when(!s.chat.past.is_empty(), |el| el.child(self.history(cx)))
            .when(!s.chat.messages.is_empty(), |el| {
                let locked = s.chat.locked;
                let (symbol, lock) = if locked {
                    ("lock", "Unlock this session")
                } else {
                    ("lock-open", "Lock this session so it stays as it is")
                };
                el.child(
                    icon_button("lock-session", symbol, lock)
                        .selected(locked)
                        .on_click(on_click(model, move || Action::LockSession(!locked))),
                )
                .child(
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

    fn history(&self, cx: &Context<Self>) -> impl IntoElement {
        let (this, deleting) = (cx.entity(), self.deleting);
        Popover::new("sessions")
            .anchor(Anchor::TopRight)
            .open(self.sessions_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.sessions_open = *open;
                this.deleting = None;
                cx.notify();
            }))
            .trigger(icon_button("sessions-button", "rotate-ccw-clock", "Past sessions"))
            .content(move |_, _, cx| session_list(&this, deleting, cx))
    }

    fn open_session(&mut self, at: usize, cx: &mut Context<Self>) {
        self.sessions_open = false;
        // Show the end of it, wherever this one was scrolled to.
        self.said = 0;
        act(&self.model, Action::OpenSession(at), cx);
        cx.notify();
    }

    fn delete_session(&mut self, at: usize, cx: &mut Context<Self>) {
        // The first press only asks.
        if self.deleting.take() == Some(at) {
            act(&self.model, Action::DeleteSession(at), cx);
            self.sessions_open &= !self.model.read(cx).state.chat.past.is_empty();
        } else {
            self.deleting = Some(at);
        }
        cx.notify();
    }

    fn welcome(&self, s: &State, cx: &App) -> impl IntoElement {
        let place = div().size_full().flex().items_center().justify_center();
        if s.book.is_none() {
            return place.p_4().child(EmptyState::new("", "Open something to read, and ask about it here."));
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
                    div().py_4().flex().justify_center().child(asking(s.settings.loading, cx)),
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
                        .child(div().min_w_0().child(m.note.clone()))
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

/// The open session, then the others with the latest first.
fn session_list(view: &Entity<Assistant>, deleting: Option<usize>, cx: &App) -> impl IntoElement + use<> {
    let assistant = view.read(cx);
    let s = &assistant.model.read(cx).state;
    let p = cx.palette();
    let symbol = |locked| if locked { "lock" } else { "message-circle" };
    let open = (!s.chat.messages.is_empty()).then(|| {
        Row::new("session-open", session_title(&s.chat.messages))
            .icon(symbol(s.chat.locked))
            .note("Open now")
            .selected(true)
    });
    let mut order: Vec<usize> = (0..s.chat.past.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((s.chat.past[i].updated, i)));
    let rows = order.into_iter().map(|i| {
        let past = &s.chat.past[i];
        let (opened, deleted) = (view.clone(), view.clone());
        let delete = match deleting {
            _ if past.locked => None,
            Some(at) if at == i => Some(Button::new(("confirm-delete", i)).danger().small().label("Delete")),
            _ => Some(icon_button(("delete-session", i), "trash", "Delete this session")),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(
                div().flex_1().min_w_0().child(
                    Row::new(("session", i), session_title(&past.messages))
                        .icon(symbol(past.locked))
                        .note(ago(s.now, past.updated))
                        .on_click(move |_, _, cx| opened.update(cx, |a, cx| a.open_session(i, cx))),
                ),
            )
            .children(delete.map(|b| b.on_click(move |_, _, cx| deleted.update(cx, |a, cx| a.delete_session(i, cx)))))
    });
    div()
        .w(px(330.0))
        .flex()
        .flex_col()
        .child(div().px_2().pb_1().text_size(p.small()).text_color(p.muted).child("Sessions"))
        .child(
            div()
                .id("session-names")
                .max_h(px(360.0))
                .overflow_y_scroll()
                .track_scroll(&assistant.sessions)
                .flex()
                .flex_col()
                .children(open)
                .children(rows),
        )
}

fn ago(now: u64, then: u64) -> String {
    if then == 0 {
        return String::new();
    }
    let minutes = now.saturating_sub(then) / 60;
    match minutes {
        0 => "Just now".into(),
        1..60 => format!("{minutes} min ago"),
        60..1440 => format!("{} h ago", minutes / 60),
        1440..2880 => "1 day ago".into(),
        _ => format!("{} days ago", minutes / 1440),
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
            .child(self.header(s, cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(self.compose(s, cx))
    }
}

/// The golden fox running round, played while a model works on an answer.
static FOX: LazyLock<Arc<Image>> =
    LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!("../../assets/loading/fox.webp").to_vec())));

/// What shows while an answer is on its way. The plain spinner and "no
/// movement" settings are kept: only the moving picture is the fox.
fn asking(loading: Loading, cx: &App) -> AnyElement {
    let label: SharedString = "Connecting the dots".into();
    if loading != Loading::Butterflies {
        return Loader::new("asking", label).size(px(120.0)).motion(motion(loading)).into_any_element();
    }
    let p = cx.palette();
    div()
        .id("asking")
        .role(Role::Status)
        .aria_label(label.clone())
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        // Without an id the image keeps no state, and an animation never leaves its first frame.
        // Only the fox is drawn: the rest is clear.
        .child(img(ImageSource::Image(FOX.clone())).h(px(120.0)).id("asking-fox"))
        .child(div().text_size(p.small()).text_color(p.muted).child(label))
        .into_any_element()
}
