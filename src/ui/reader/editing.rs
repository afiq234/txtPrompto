//! Changing a PDF: the bar with the tools, the tools for a selection, and the
//! form where text is typed.

use gpui_kit::{
    component::{
        Disableable, Selectable, Sizable,
        button::{Button, ButtonVariants},
        color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
        input::{InputEvent, InputState, NumberInput, Textarea, TextareaState},
        searchable_list::SearchableVec,
        select::{Select, SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, Swatch, card, chip, icon, icon_button, primary};

use crate::{
    action::{Action, Cmd},
    color::Rgb,
    command::hint,
    doc::{edit::Family, fonts},
    state::{Form, FormFor, MARK_COLORS, State},
    ui::{
        model::{AppModel, act, on_click},
        style::{hsla, rgb},
    },
};

const MARK_NAMES: [&str; 5] = ["Yellow", "Green", "Blue", "Pink", "Red"];
const INKS: [(Rgb, &str); 4] = [
    (Rgb(0, 0, 0), "Black text"),
    (Rgb(200, 30, 30), "Red text"),
    (Rgb(20, 90, 200), "Blue text"),
    (Rgb(20, 130, 60), "Green text"),
];
const OWN: &str = "Original font";
const PLAIN: [(&str, Family); 3] = [("Sans", Family::Sans), ("Serif", Family::Serif), ("Mono", Family::Mono)];

fn tool(model: &Entity<AppModel>, s: &State, cmd: Cmd, symbol: &str, place: &str) -> Button {
    icon_button(SharedString::from(format!("{place}-{cmd:?}")), symbol, hint(&s.tables, cmd))
        .selected(cmd.checked(s))
        .disabled(!cmd.enabled(s))
        .on_click(on_click(model, move || Action::Cmd(cmd)))
}

const MARKS: [(Cmd, &str); 5] = [
    (Cmd::Highlight, "highlighter"),
    (Cmd::Underline, "underline"),
    (Cmd::Strikeout, "strikethrough"),
    (Cmd::Comment, "message-square-plus"),
    (Cmd::ClearMarks, "eraser"),
];

/// Undo, marks and page tools, and where the changes are being kept.
pub fn bar(model: &Entity<AppModel>, cx: &App) -> Div {
    let s = &model.read(cx).state;
    let p = cx.palette();
    let bar = div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .bg(p.panel)
        .border_b_1()
        .border_color(p.border);
    let Some(b) = &s.book else { return bar };
    let e = &b.edit;
    let button = |cmd, symbol| tool(model, s, cmd, symbol, "bar");
    let line = || div().w(px(1.0)).h(px(18.0)).mx_1().flex_none().bg(p.border);
    let colors = MARK_COLORS.iter().zip(MARK_NAMES).enumerate().map(|(i, (color, name))| {
        let [r, g, b] = *color;
        let name = format!("Mark in {}", name.to_lowercase());
        Swatch::dot(SharedString::from(name.clone()), name, hsla(Rgb(r, g, b)))
            .selected(i == e.color)
            .on_click(on_click(model, move || Action::MarkColor([r, g, b])))
    });
    let name = e.copy.as_ref().map(|p| p.file_name().unwrap_or_default().to_string_lossy());
    let place = match &name {
        _ if e.placing => "Click on the page where the text should go".to_owned(),
        Some(n) if e.saved => format!("Saved in {n}"),
        None if e.edits.is_empty() => "Changes go into a copy. The original stays as it is.".to_owned(),
        _ => "Saving…".to_owned(),
    };
    bar.child(button(Cmd::Undo, "undo-2"))
        .child(button(Cmd::Redo, "redo-2"))
        .child(line())
        .child(button(Cmd::EditText, "text-cursor-input"))
        .child(button(Cmd::DeleteText, "trash"))
        .child(button(Cmd::AddText, "type"))
        .child(line())
        .children(MARKS.map(|(cmd, symbol)| button(cmd, symbol)))
        .children(colors)
        .child(line())
        .child(button(Cmd::RotateLeft, "rotate-ccw"))
        .child(button(Cmd::RotateRight, "rotate-cw"))
        .child(
            div()
                .flex_1()
                .min_w(px(60.0))
                .px_2()
                .truncate()
                .text_right()
                .text_size(p.small())
                .text_color(p.muted)
                .child(place),
        )
        .child(button(Cmd::SaveCopyAs, "save"))
        .child(
            icon_button("close-edit-bar", "x", "Close the editing tools")
                .on_click(on_click(model, || Action::Cmd(Cmd::ToggleEdit))),
        )
}

/// What can be done to a selection in a PDF.
pub fn selection_row(model: &Entity<AppModel>, cx: &App) -> Div {
    let s = &model.read(cx).state;
    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(
            Button::new("tool-edit-text")
                .ghost()
                .small()
                .icon(icon("text-cursor-input"))
                .label("Edit Text")
                .on_click(on_click(model, || Action::Cmd(Cmd::EditText))),
        )
        .children(MARKS.map(|(cmd, symbol)| tool(model, s, cmd, symbol, "tool")))
        .child(tool(model, s, Cmd::DeleteText, "trash", "tool"))
}

type FontList = SelectState<SearchableVec<SharedString>>;

/// Where text is typed: new words for a passage, new text, or a comment.
pub struct EditForm {
    model: Entity<AppModel>,
    pub what: FormFor,
    text: Entity<TextareaState>,
    font: Entity<FontList>,
    size: Entity<InputState>,
    color: Entity<ColorPickerState>,
    /// The engine has said how the passage is set.
    known: bool,
    _subscriptions: Vec<Subscription>,
}

impl EditForm {
    pub fn new(model: Entity<AppModel>, form: &Form, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = matches!(form.what, FormFor::Passage { .. });
        let hint = if matches!(form.what, FormFor::Comment(_)) { "Write a comment" } else { "Text" };
        let text = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(2, 8).placeholder(hint).default_value(form.text.clone())
        });
        let mut names: Vec<SharedString> = Vec::new();
        names.extend(own.then_some(OWN.into()));
        names.extend(PLAIN.map(|p| p.0.into()));
        names.extend(fonts::families().iter().map(|f| SharedString::from(*f)));
        let first = Some(gpui_kit::component::IndexPath::new(0));
        let font = cx.new(|cx| SelectState::new(SearchableVec::new(names), first, window, cx).searchable(true));
        let size = cx.new(|cx| {
            InputState::new(window, cx).default_value(tidy(form.look.size)).step(1.0).min(4.0).max(144.0)
        });
        let color = cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla(Rgb(0, 0, 0))));
        let subscriptions = vec![
            cx.subscribe(&text, |this, text, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = text.read(cx).value().to_string();
                    this.change(cx, |f| f.text = text);
                }
                InputEvent::PressEnter { secondary: true, .. } => act(&this.model, Action::ApplyForm, cx),
                _ => {}
            }),
            cx.subscribe(&font, |this, _, event, cx| {
                if let SelectEvent::Confirm(Some(name)) = event {
                    let plain = PLAIN.iter().find(|p| p.0 == &**name).map(|p| p.1);
                    let named = || fonts::families().iter().copied().find(|f| *f == &**name).map(Family::Named);
                    let family = plain.or_else(named).unwrap_or(Family::Own);
                    this.change(cx, |f| f.look.family = family);
                }
            }),
            cx.subscribe(&size, |this, size, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    if let Ok(size) = size.read(cx).value().trim().parse::<f32>()
                        && (4.0..=144.0).contains(&size)
                    {
                        this.change(cx, |f| f.look.size = size);
                    }
                }
                InputEvent::PressEnter { .. } => act(&this.model, Action::ApplyForm, cx),
                _ => {}
            }),
            cx.subscribe(&color, |this, _, event: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    let color = rgb(*color).channels();
                    this.change(cx, |f| f.look.color = color);
                }
            }),
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.learn(window, cx);
                cx.notify();
            }),
        ];
        let known = !own || form.base.is_some();
        let this = Self { model, what: form.what.clone(), text, font, size, color, known, _subscriptions: subscriptions };
        this.text.update(cx, |t, cx| t.focus(window, cx));
        this
    }

    fn form<'a>(&self, cx: &'a App) -> Option<&'a Form> {
        self.model.read(cx).state.book.as_ref()?.edit.form.as_ref().filter(|f| f.what == self.what)
    }

    fn change(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Form)) {
        if let Some(mut form) = self.form(cx).cloned() {
            f(&mut form);
            if self.form(cx) != Some(&form) {
                act(&self.model, Action::Form(form), cx);
            }
        }
    }

    /// Show the size the passage has, once that is known.
    fn learn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.known
            && let Some(look) = self.form(cx).and_then(|f| f.base)
        {
            self.known = true;
            self.size.update(cx, |s, cx| s.set_value(tidy(look.size), window, cx));
        }
    }

    fn style_tools(&self, form: &Form, cx: &Context<Self>) -> Div {
        let look = form.look;
        let flip = |id: &'static str, symbol: &str, on: bool, f: fn(&mut Form)| {
            icon_button(id, symbol, id)
                .selected(on)
                .disabled(!self.known)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, f)))
        };
        let inks = INKS.map(|(ink, name)| {
            Swatch::dot(name, name, hsla(ink))
                .selected(self.known && look.color == ink.channels())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.known {
                        this.change(cx, |f| f.look.color = ink.channels());
                    }
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&self.font)
                                .small()
                                .accessibility_label("Font")
                                .search_placeholder("Find a font")
                                .menu_max_h(px(260.0))
                                .disabled(!self.known),
                        ),
                    )
                    .child(
                        div().w(px(104.0)).flex_none().child(
                            NumberInput::new(&self.size).small().accessibility_label("Font size").disabled(!self.known),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(flip("Bold", "bold", look.bold, |f| f.look.bold = !f.look.bold))
                    .child(flip("Italic", "italic", look.italic, |f| f.look.italic = !f.look.italic))
                    .children(inks)
                    .child(
                        ColorPicker::new(&self.color)
                            .small()
                            .icon(icon("pipette"))
                            .accessibility_label("Another text colour"),
                    ),
            )
    }
}

/// "12", or "10.5".
fn tidy(size: f32) -> String {
    format!("{size:.1}").trim_end_matches(".0").to_owned()
}

impl Render for EditForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let Some(form) = self.form(cx).cloned() else { return div().into_any_element() };
        let (title, label, action) = match form.what {
            FormFor::Passage { .. } => ("Edit text", "New text", "Apply"),
            FormFor::Spot { .. } => ("Add text", "New text", "Add"),
            FormFor::Comment(_) => ("Comment", "Comment text", "Add"),
        };
        let styled = !matches!(form.what, FormFor::Comment(_));
        card(cx)
            .id("edit-form")
            .test_support()
            .role(Role::Dialog)
            .aria_label(title)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .shadow_lg()
            .w_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .text_color(p.text)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(Textarea::new(&self.text).aria_label(label))
            .when(styled, |s| s.child(self.style_tools(&form, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(primary("apply-form", action).small().on_click(on_click(&self.model, || Action::ApplyForm)))
                    .child(chip("cancel-form", "Cancel").on_click(on_click(&self.model, || Action::CancelForm)))
                    .child(
                        div()
                            .flex_1()
                            .text_right()
                            .text_size(p.small())
                            .text_color(p.muted)
                            .child(format!("{} to finish", if cfg!(target_os = "macos") { "⌘Enter" } else { "Ctrl+Enter" })),
                    ),
            )
            .into_any_element()
    }
}
