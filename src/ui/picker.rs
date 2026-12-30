//! Choosing a model: who makes it on the left, their models in the middle,
//! and how hard the chosen one thinks on the right.

use std::sync::Arc;

use gpui_kit::{
    component::{
        Icon, Sizable, Size,
        button::Button,
        input::{Input, InputEvent, InputState},
        scroll::ScrollableElement,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, icon, icon_button};

use super::{
    model::{AppModel, act, on_click},
    style::rgb,
};
use crate::{action::Action, ai::Model, command::pretty_keys, data::Provider, state::State};

/// The key context of the open picker.
pub const CONTEXT: &str = "ModelPicker";
/// This many models have a shortcut, counted from the top.
pub const SHORTCUTS: usize = 9;

/// Chooses the model shown at this place, counted from zero.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = txtpromto, no_json)]
pub struct PickAt(pub usize);

pub struct Picker {
    model: Entity<AppModel>,
    search: Entity<InputState>,
    /// The provider whose models are listed, or the starred ones.
    tab: Option<String>,
    /// Older models are listed too.
    all: bool,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

/// The reader chose with the keyboard and is done.
pub struct Done;

impl EventEmitter<Done> for Picker {}

/// One model in the list, with where it comes from.
struct Line<'a> {
    provider: &'a Provider,
    model: Model,
}

impl Picker {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search models…"));
        let subscriptions = [
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |this, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => {
                    // Without a search there is nothing to take the first of.
                    if this.query(cx).is_empty() || this.pick(0, cx) {
                        cx.emit(Done);
                    }
                }
                InputEvent::Change => {
                    this.scroll.set_offset(Point::default());
                    cx.notify();
                }
                _ => {}
            }),
        ];
        Self { model, search, tab: None, all: false, scroll: ScrollHandle::new(), _subscriptions: subscriptions }
    }

    /// Start over at the provider in use, each time it opens.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = Some(self.model.read(cx).state.provider().id.clone());
        self.all = false;
        self.scroll.set_offset(Point::default());
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// What has the keyboard while the picker is open.
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    fn show(&mut self, tab: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.all = false;
        self.scroll.set_offset(Point::default());
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// The models to list, and whether more are held back.
    fn lines<'a>(&self, s: &'a State, query: &str) -> (Vec<Line<'a>>, bool) {
        let of = |p: &'a Provider| s.models_of(p).into_iter().map(move |model| Line { provider: p, model });
        let ready = |p: &Provider| s.status.get(&p.id).is_none_or(|st| st.ready);
        if !query.is_empty() {
            // A search looks everywhere, for every word of it.
            let all = s.tables.providers.iter().filter(|p| ready(p)).flat_map(of);
            let fits = |l: &Line| {
                let text = format!("{} {} {}", l.model.name, l.model.id, l.provider.name).to_lowercase();
                query.split_whitespace().all(|w| text.contains(w))
            };
            return (all.filter(fits).collect(), false);
        }
        let Some(tab) = &self.tab else {
            let starred = s.settings.favorites.iter().filter_map(|(provider, id)| {
                let provider = s.tables.providers.iter().find(|p| p.id == *provider)?;
                let listed = s.models_of(provider).into_iter().find(|m| m.id == *id);
                Some(Line { provider, model: listed.unwrap_or_else(|| Model::known(provider, id)) })
            });
            return (starred.collect(), false);
        };
        let provider = s.tables.provider(tab);
        if !ready(provider) {
            return (Vec::new(), false);
        }
        let chosen = if s.provider().id == provider.id { s.current_model() } else { None };
        let mut lines: Vec<Line> = of(provider).collect();
        // One the provider does not list can still be in use.
        if let Some(m) = &chosen
            && !lines.iter().any(|l| l.model.id == m.id)
        {
            lines.push(Line { provider, model: m.clone() });
        }
        if lines.is_empty() && s.status.contains_key(&provider.id) {
            // It answers, but does not say with what.
            lines.push(Line { provider, model: Model { name: "Its usual model".into(), ..Model::default() } });
        }
        let before = lines.len();
        if !self.all {
            lines.retain(|l| !l.model.more || chosen.as_ref().is_some_and(|m| m.id == l.model.id));
        }
        let held = lines.len() < before;
        (lines, held)
    }

    fn pick(&mut self, at: usize, cx: &mut Context<Self>) -> bool {
        let query = self.query(cx);
        let s = &self.model.read(cx).state;
        let (lines, _) = self.lines(s, &query);
        let Some(line) = lines.get(at) else { return false };
        let action = Action::PickModel(line.provider.id.clone(), line.model.id.clone());
        act(&self.model, action, cx);
        true
    }

    fn rail(&self, s: &State, searching: bool, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let (hover, accent, border) = (p.hover(), p.accent, p.border);
        let tab = |id: SharedString, label: SharedString, on: bool, dim: bool, mark: AnyElement| {
            div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .aria_label(label.clone())
                .aria_selected(on)
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx))
                .relative()
                .size(px(36.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .cursor_pointer()
                .hover(|el| el.bg(hover))
                .child(div().when(dim, |el| el.opacity(0.4)).child(mark))
                .when(on, |el| {
                    el.child(
                        div().absolute().right(px(-6.0)).top(px(7.0)).w(px(3.0)).h(px(22.0)).rounded_full().bg(accent),
                    )
                })
        };
        let star = tab(
            "models-starred".into(),
            "Favorites".into(),
            !searching && self.tab.is_none(),
            false,
            icon("star-fill").size(px(20.0)).text_color(p.text).into_any_element(),
        )
        .on_click(cx.listener(|this, _, window, cx| this.show(None, window, cx)));
        let providers = s.tables.providers.iter().map(|row| {
            let on = !searching && self.tab.as_ref() == Some(&row.id);
            let dim = s.status.get(&row.id).is_some_and(|st| !st.ready);
            let id = row.id.clone();
            tab(format!("provider-{id}").into(), row.name.clone().into(), on, dim, badge(row, cx).into_any_element())
                .on_click(cx.listener(move |this, _, window, cx| this.show(Some(id.clone()), window, cx)))
        });
        div()
            .id("model-providers")
            .w(px(49.0))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(border)
            .py_1()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(star)
            .child(div().w_full().h(px(1.0)).flex_none().bg(border))
            .children(providers)
    }

    fn row(&self, at: usize, line: &Line, s: &State, named: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = cx.palette();
        let (provider, id) = (line.provider.id.clone(), line.model.id.clone());
        let on = s.provider().id == provider && s.current_model().map_or(id.is_empty(), |m| m.id == id);
        let starred = s.is_favorite(&provider, &id);
        let group = SharedString::from(format!("model-row-{at}"));
        let hint = if starred { "Remove from favorites" } else { "Add to favorites" };
        let star = icon_button(("star", at), if starred { "star-fill" } else { "star" }, hint)
            .accessibility_label(format!("{hint}: {}", line.model.name))
            .xsmall();
        let (star_of, picked) = ((provider.clone(), id.clone()), (provider, id.clone()));
        let model = self.model.clone();
        let hover = p.hover();
        div()
            .id(("model", at))
            .test_support()
            .group(group.clone())
            .role(Role::Button)
            .aria_label(line.model.name.clone())
            .aria_selected(on)
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(36.0))
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|el| el.bg(hover))
            .when(on, |el| el.bg(hover))
            .on_click(on_click(&self.model, move || Action::PickModel(picked.0.clone(), picked.1.clone())))
            .child(mark(&line.provider.icon, 17.0, cx))
            .child(div().min_w_0().truncate().child(line.model.name.clone()))
            .when(on, |el| el.child(icon("check").with_size(Size::Small).flex_none()))
            .when(named, |el| {
                let from = line.provider.name.clone();
                el.child(div().flex_none().text_size(p.small()).text_color(p.muted).child(from))
            })
            .child(div().flex_1())
            // A model without a name of its own cannot be found again.
            .when(!id.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .when(!starred && !on, |el| el.invisible().group_hover(group, |el| el.visible()))
                        .child(star.on_click(move |_, _, cx| {
                            // The row underneath would choose the model.
                            cx.stop_propagation();
                            act(&model, Action::ToggleFavorite(star_of.0.clone(), star_of.1.clone()), cx);
                        })),
                )
            })
            .when(at < SHORTCUTS, |el| {
                el.child(
                    div()
                        .flex_none()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(p.text.opacity(0.08))
                        .text_size(p.small())
                        .text_color(p.muted)
                        .child(pretty_keys(&format!("ctrl+{}", at + 1))),
                )
            })
    }

    fn list(&self, s: &State, query: &str, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let (lines, held) = self.lines(s, query);
        let say = |text: String| div().p_2().text_color(p.muted).child(text);
        let tab = self.tab.as_ref().map(|id| s.tables.provider(id));
        let nothing = lines.is_empty().then(|| match tab {
            _ if !query.is_empty() => say("No model by that name".into()),
            None => say("Star a model to keep it here.".into()),
            Some(tab) => match s.status.get(&tab.id) {
                Some(st) => say(st.detail.clone()),
                None => say(format!("Asking {} for its models", tab.name)),
            },
        });
        // Where one list holds several makers, say whose each model is.
        let named = !query.is_empty() || tab.is_none();
        let title = tab.filter(|_| query.is_empty()).map_or("Favorites", |t| t.name.as_str());
        let title = if query.is_empty() { title } else { "Every provider" };
        let hover = p.hover();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div().flex_none().mx_3().h(px(45.0)).flex().items_center().border_b_1().border_color(p.accent).child(
                    Input::new(&self.search)
                        .appearance(false)
                        .aria_label("Search models")
                        .prefix(icon("search").text_color(p.muted)),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("model-names")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .p_3()
                            .flex()
                            .flex_col()
                            .child(
                                div().px_2().pb_1().flex_none().text_size(p.small()).text_color(p.muted).child(
                                    title.to_owned(),
                                ),
                            )
                            .children(lines.iter().enumerate().map(|(i, l)| self.row(i, l, s, named, cx)))
                            .children(nothing)
                            .when(held, |el| {
                                el.child(
                                    div()
                                        .id("more-models")
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Show more")
                                        .flex_none()
                                        .px_2()
                                        .py_1p5()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .text_color(p.muted)
                                        .hover(|el| el.bg(hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.all = true;
                                            cx.notify();
                                        }))
                                        .child("Show more"),
                                )
                            }),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }

    fn reasoning(&self, s: &State, width: Pixels, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let (small, muted, hover) = (p.small(), p.muted, p.hover());
        let model = s.current_model();
        let name = model.as_ref().map_or(s.provider().name.as_str(), Model::short).to_owned();
        let levels = model.map_or_else(|| s.provider().efforts.clone(), |m| m.efforts);
        let now = s.effort();
        let none = levels.is_empty();
        let rows = levels.into_iter().map(|level| {
            let on = level == now;
            let label = effort_name(&level);
            div()
                .id(SharedString::from(format!("effort-{level}")))
                .test_support()
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_selected(on)
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(px(36.0))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|el| el.bg(hover))
                .on_click(on_click(&self.model, move || Action::SetEffort(level.clone())))
                .child(label)
                .when(on, |el| el.child(icon("check").with_size(Size::Small)))
        });
        div()
            .w(width)
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .child(
                div()
                    .mx_3()
                    .h(px(45.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.border)
                    .child(div().flex_none().text_color(muted).child("Reasoning"))
                    .child(div().min_w_0().truncate().text_size(small).text_color(muted).child(name)),
            )
            .child(
                div().id("efforts").flex_1().min_h_0().overflow_y_scroll().p_2().flex().flex_col().children(rows).when(
                    none,
                    |el| {
                        let why = "This model has no levels to choose from.";
                        el.child(div().p_2().text_size(small).text_color(muted).child(why))
                    },
                ),
            )
    }

    /// Whether what is asked can be answered, and where it goes.
    fn footer(&self, s: &State, cx: &App) -> impl IntoElement {
        let p = cx.palette();
        let now = s.provider();
        let (symbol, text) = match s.status.get(&now.id) {
            None => ("loader-circle", format!("Checking {}", now.name)),
            Some(st) if !st.ready => ("circle-alert", format!("{} needs setting up", now.name)),
            Some(_) if now.local => ("monitor", format!("{} runs on this computer", now.name)),
            Some(_) => ("circle-check", format!("{} is ready", now.name)),
        };
        div()
            .flex_none()
            .h(px(40.0))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(p.border)
            .text_size(p.small())
            .text_color(p.muted)
            .child(icon(symbol).with_size(Size::Small).flex_none())
            .child(div().min_w_0().truncate().child(text))
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let width = (view.width - px(24.0)).min(px(600.0));
        let height = (view.height - px(110.0)).min(px(430.0));
        let side = if width < px(520.0) { px(150.0) } else { px(205.0) };
        let query = self.query(cx);
        let s = &self.model.read(cx).state;
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, PickAt(at): &PickAt, _, cx| {
                this.pick(*at, cx);
            }))
            .w(width)
            .h(height)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.rail(s, !query.is_empty(), cx))
                    .child(self.list(s, &query, cx))
                    .child(self.reasoning(s, side, cx)),
            )
            .child(self.footer(s, cx))
    }
}

/// The button that opens the picker: the model in use, and how hard it thinks.
pub fn button(s: &State, cx: &App) -> Button {
    let p = cx.palette();
    let model = s.current_model();
    let name = model.as_ref().map_or(s.provider().name.as_str(), Model::short).to_owned();
    // Without knowing the model there is no saying how hard it thinks.
    let effort = model.map(|_| s.effort()).filter(|e| !e.is_empty()).map(|e| effort_name(&e));
    let label = std::iter::once(name.as_str()).chain(effort.as_deref()).collect::<Vec<_>>().join(" ");
    Button::new("model-button")
        .ghost_small()
        .accessibility_label(format!("Model: {label}"))
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1p5()
                .child(mark(&s.provider().icon, 15.0, cx))
                .child(div().min_w_0().max_w(px(220.0)).truncate().child(label))
                .child(icon("chevron-down").size(px(13.0)).flex_none().text_color(p.muted)),
        )
}

trait Quiet {
    fn ghost_small(self) -> Self;
}

impl Quiet for Button {
    fn ghost_small(self) -> Self {
        use gpui_kit::component::button::ButtonVariants;
        self.ghost().small().compact()
    }
}

/// "xhigh" as people say it.
pub fn effort_name(level: &str) -> String {
    if level == "xhigh" {
        return "Extra High".into();
    }
    let mut letters = level.chars();
    letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

/// The mark of a provider, with a key on it if it takes one, as some makers
/// can be reached both ways.
fn badge(p: &Provider, cx: &App) -> Div {
    let look = cx.palette();
    div().relative().child(mark(&p.icon, 20.0, cx)).when(!p.key_env.is_empty(), |el| {
        el.child(
            div()
                .absolute()
                .right(px(-6.0))
                .bottom(px(-5.0))
                .p(px(1.0))
                .rounded_full()
                .bg(look.raised)
                .child(icon("key-round").size(px(10.0)).text_color(look.muted)),
        )
    })
}

/// The mark named in the table: one of ours, or else any Lucide icon.
fn mark(name: &str, size: f32, cx: &App) -> AnyElement {
    let ink = cx.palette().text;
    let (svg, color) = match name {
        "claude" => (include_str!("../../assets/providers/claude.svg"), "#d97757".to_owned()),
        "anthropic" => (include_str!("../../assets/providers/anthropic.svg"), hex(ink)),
        "openai" => (include_str!("../../assets/providers/openai.svg"), hex(ink)),
        "ollama" => (include_str!("../../assets/providers/ollama.svg"), hex(ink)),
        "" => return lucide("bot", size, ink),
        name => return lucide(name, size, ink),
    };
    let picture = Image::from_bytes(ImageFormat::Svg, svg.replace("currentColor", &color).into_bytes());
    img(ImageSource::Image(Arc::new(picture))).size(px(size)).flex_none().into_any_element()
}

fn lucide(name: &str, size: f32, ink: Hsla) -> AnyElement {
    let symbol: Icon = icon(name);
    symbol.size(px(size)).flex_none().text_color(ink).into_any_element()
}

fn hex(c: Hsla) -> String {
    let [r, g, b] = rgb(c).channels();
    format!("#{r:02x}{g:02x}{b:02x}")
}
