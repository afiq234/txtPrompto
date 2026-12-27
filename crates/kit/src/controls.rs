//! Buttons, rows, swatches and sliders.

use gpui_kit::{
    component::{
        Icon, Sizable, Size,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        slider::{Slider, SliderEvent, SliderState},
    },
    prelude::*,
    *,
};

use crate::ActivePalette;

/// Any Lucide icon, by its name.
pub fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

/// A quiet square button holding one icon. `hint` is also its name for
/// people who cannot see it.
pub fn icon_button(id: impl Into<ElementId>, name: &str, hint: impl Into<SharedString>) -> Button {
    let hint = hint.into();
    Button::new(id).ghost().small().icon(icon(name)).tooltip(hint.clone()).accessibility_label(hint)
}

/// A small outlined button with words.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).outline().small().label(label)
}

/// A roomy outlined button as wide as its container, with its words at the
/// start, so that a stack of them lines up on both sides.
pub fn choice(id: impl Into<ElementId>, symbol: Icon, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    // The button centres its own label, so the content is laid out here.
    Button::new(id).outline().w_full().h(px(40.0)).px(px(14.0)).accessibility_label(label.clone()).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .child(symbol.with_size(Size::Small).flex_none())
            .child(div().flex_1().min_w_0().truncate().child(label)),
    )
}

/// A chip on a surface with its own colours, such as a sheet of paper in a
/// dark window. `ink` is the colour of words on that surface.
pub fn chip_on(ink: Hsla, id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let look = ButtonCustomVariant::new(cx)
        .color(ink.opacity(0.3))
        .foreground(ink)
        .hover(ink.opacity(0.08))
        .active(ink.opacity(0.14));
    chip(id, label).custom(look)
}

/// The one thing to do here.
pub fn primary(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).primary().label(label)
}

pub(crate) type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A full-width line with an icon, a title and small print on the right.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    icon: Option<SharedString>,
    title: SharedString,
    note: SharedString,
    indent: Pixels,
    quiet: bool,
    on: bool,
    click: Option<Click>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon: None,
            title: title.into(),
            note: SharedString::default(),
            indent: px(0.0),
            quiet: false,
            on: false,
            click: None,
        }
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = note.into();
        self
    }

    pub fn indent(mut self, indent: Pixels) -> Self {
        self.indent = indent;
        self
    }

    /// Muted until it is chosen.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let color = if self.quiet && !self.on { p.muted } else { p.text };
        let hover = p.hover();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_selected(self.on)
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(32.0))
            .flex_none()
            .px_2()
            .pl(px(8.0) + self.indent)
            .rounded_md()
            .text_color(color)
            .cursor_pointer()
            .hover(|s| s.bg(hover))
            .when(self.on, |s| s.bg(hover))
            .when_some(self.icon, |s, name| {
                s.child(icon(&name).with_size(Size::Small).text_color(p.muted))
            })
            .child(div().flex_1().min_w_0().truncate().child(self.title))
            .when(!self.note.is_empty(), |s| {
                s.child(div().flex_none().text_size(p.small()).text_color(p.muted).child(self.note))
            })
            .when_some(self.click, |s, f| s.on_click(f))
    }
}

/// A sample of a colour or a pair of them, to choose by looking.
#[derive(IntoElement)]
pub struct Swatch {
    id: ElementId,
    label: SharedString,
    fill: Hsla,
    ink: Option<Hsla>,
    caption: bool,
    on: bool,
    click: Option<Click>,
}

impl Swatch {
    /// A plain dot.
    pub fn dot(id: impl Into<ElementId>, label: impl Into<SharedString>, fill: Hsla) -> Self {
        Self { id: id.into(), label: label.into(), fill, ink: None, caption: false, on: false, click: None }
    }

    /// A small page with letters on it and its name below.
    pub fn page(id: impl Into<ElementId>, label: impl Into<SharedString>, paper: Hsla, ink: Hsla) -> Self {
        Self { ink: Some(ink), caption: true, ..Self::dot(id, label, paper) }
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Swatch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let ring = if self.on { p.accent } else { p.border };
        let sample = div()
            .flex()
            .items_center()
            .justify_center()
            .bg(self.fill)
            .border_color(ring)
            .map(|s| if self.on { s.border_2() } else { s.border_1() });
        let sample = match self.ink {
            Some(ink) => sample.w(px(62.0)).h(px(38.0)).rounded_md().text_color(ink).child("Aa"),
            None => sample.size(px(24.0)).rounded_full(),
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::RadioButton)
            .aria_label(self.label.clone())
            .aria_selected(self.on)
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .child(sample)
            .when(self.caption, |s| {
                let color = if self.on { p.text } else { p.muted };
                s.child(div().text_size(p.small()).text_color(color).child(self.label))
            })
            .when_some(self.click, |s, f| s.on_click(f))
    }
}

/// The slider moved to this value by hand.
pub struct SliderRowEvent(pub f32);

/// A label, a slider and the value in words. It follows [`SliderRow::set`],
/// so the owner stays the one place the value lives.
pub struct SliderRow {
    label: SharedString,
    slider: Entity<SliderState>,
    value: f32,
    show: fn(f32) -> String,
    _changes: Subscription,
}

impl EventEmitter<SliderRowEvent> for SliderRow {}

impl SliderRow {
    pub fn new(
        label: impl Into<SharedString>,
        range: std::ops::RangeInclusive<f32>,
        step: f32,
        value: f32,
        show: fn(f32) -> String,
        cx: &mut Context<Self>,
    ) -> Self {
        let slider =
            cx.new(|_| SliderState::new().min(*range.start()).max(*range.end()).step(step).default_value(value));
        let changes = cx.subscribe(&slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(v) = event {
                this.value = v.start();
                cx.emit(SliderRowEvent(this.value));
                cx.notify();
            }
        });
        Self { label: label.into(), slider, value, show, _changes: changes }
    }

    pub fn set(&mut self, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        if (value - self.value).abs() > 0.0005 {
            self.value = value;
            self.slider.update(cx, |s, cx| s.set_value(value, window, cx));
            cx.notify();
        }
    }
}

impl Render for SliderRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        div()
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .when(!self.label.is_empty(), |s| s.child(div().w(px(72.0)).flex_none().child(self.label.clone())))
            .child(
                div().flex_1().min_w(px(120.0)).child(Slider::new(&self.slider).accessibility_label(self.label.clone())),
            )
            .child(
                div()
                    .w(px(44.0))
                    .flex_none()
                    .text_right()
                    .text_size(p.small())
                    .text_color(p.muted)
                    .child((self.show)(self.value)),
            )
    }
}
