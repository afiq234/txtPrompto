//! Every component with no application behind it:
//! `cargo run -p promto-kit --example gallery`

use gpui_kit::{component::Selectable, prelude::*, *};
use promto_kit::{
    ActivePalette, BarItem, BarMenu, EmptyState, Loader, MenuBar, Motion, Palette, Row, SliderRow, SliderRowEvent,
    Swatch, Toast, card, chip, choice, icon, icon_button, modal, primary, quote,
};

actions!(gallery, [Butterflies, Spinner, Still, OpenDialog]);

fn palette(dark: bool, accent: Hsla) -> Palette {
    let grey = |light: f32| hsla(0.0, 0.0, light, 1.0);
    let (bg, panel, raised, border, text, muted) =
        if dark { (0.07, 0.1, 0.14, 0.24, 0.93, 0.62) } else { (0.95, 0.98, 1.0, 0.87, 0.1, 0.42) };
    Palette {
        dark,
        bg: grey(bg),
        panel: grey(panel),
        raised: grey(raised),
        border: grey(border),
        text: grey(text),
        muted: grey(muted),
        accent,
        on_accent: grey(1.0),
        danger: hsla(0.0, 0.7, 0.5, 1.0),
        font: "Liberation Sans".into(),
        font_size: px(14.0),
    }
}

const ACCENTS: [(&str, f32); 3] = [("Blue", 0.61), ("Green", 0.4), ("Plum", 0.85)];

struct Gallery {
    focus: FocusHandle,
    menus: Entity<MenuBar>,
    slider: Entity<SliderRow>,
    motion: Motion,
    dark: bool,
    accent: usize,
    row: usize,
    dialog: bool,
    toast: Option<SharedString>,
    _slid: Subscription,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let this = cx.weak_entity();
        let menus = cx.new(|_| {
            MenuBar::new(["Loader".into(), "Show".into()], move |_, cx| {
                let now = this.upgrade().map(|this| this.read(cx).motion);
                let item = |label: &'static str, action: Box<dyn Action>, checked| BarItem::Item {
                    label: label.into(),
                    action,
                    enabled: true,
                    checked,
                };
                vec![
                    BarMenu {
                        title: "Loader".into(),
                        items: vec![
                            item("Butterflies", Box::new(Butterflies), now == Some(Motion::Butterflies)),
                            item("Spinner", Box::new(Spinner), now == Some(Motion::Spinner)),
                            BarItem::Separator,
                            item("Still", Box::new(Still), now == Some(Motion::Still)),
                        ],
                    },
                    BarMenu { title: "Show".into(), items: vec![item("Dialog", Box::new(OpenDialog), false)] },
                ]
            })
        });
        let slider = cx.new(|cx| SliderRow::new("Amount", 0.0..=1.0, 0.01, 0.4, |v| format!("{:.0}%", v * 100.0), cx));
        let slid = cx.subscribe(&slider, |this, _, e: &SliderRowEvent, cx| {
            this.toast = Some(format!("The slider is at {:.0}%", e.0 * 100.0).into());
            cx.notify();
        });
        let this = Self {
            focus,
            menus,
            slider,
            motion: Motion::Butterflies,
            dark: false,
            accent: 0,
            row: 0,
            dialog: false,
            toast: None,
            _slid: slid,
        };
        this.paint(cx);
        this
    }

    fn paint(&self, cx: &mut App) {
        palette(self.dark, hsla(ACCENTS[self.accent].1, 0.7, 0.5, 1.0)).apply(cx);
    }

    fn set(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        change(self);
        self.paint(cx);
        cx.notify();
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let (row, accent, dark) = (self.row, self.accent, self.dark);
        let buttons = div()
            .flex()
            .gap_2()
            .child(primary("primary", "Primary").on_click(cx.listener(|this, _, _, cx| {
                this.set(cx, |this| this.toast = Some("Pressed".into()))
            })))
            .child(chip("chip", "Open a dialog").icon(icon("panel-top")).on_click(cx.listener(|this, _, _, cx| {
                this.set(cx, |this| this.dialog = true)
            })))
            .child(icon_button("dark", "moon", "Dark").selected(dark).on_click(cx.listener(|this, _, _, cx| {
                this.set(cx, |this| this.dark = !this.dark)
            })));
        let swatches = div().flex().gap_2().children(ACCENTS.iter().enumerate().map(|(i, (name, hue))| {
            Swatch::dot(*name, *name, hsla(*hue, 0.7, 0.5, 1.0))
                .selected(i == accent)
                .on_click(cx.listener(move |this, _, _, cx| this.set(cx, |this| this.accent = i)))
        }));
        let rows = card(cx).p_2().children(["First", "Second", "Third"].iter().enumerate().map(|(i, name)| {
            Row::new(("row", i), *name)
                .icon("book-open")
                .note(format!("Note {}", i + 1))
                .selected(i == row)
                .on_click(cx.listener(move |this, _, _, cx| this.set(cx, |this| this.row = i)))
        }));
        let left = div()
            .flex()
            .flex_col()
            .gap_4()
            .w(px(360.0))
            .child(buttons)
            .child(swatches)
            .child(rows)
            .child(self.slider.clone())
            .child(choice("choice", icon("lightbulb"), "One of a few choices"))
            .child(quote("Someone else's words.", cx));
        let right = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap_6()
            .child(Loader::new("loader", "Loading").motion(self.motion))
            .child(EmptyState::new("Nothing here", "And what to do about it.").child(chip("do", "Do it")));
        let this = cx.entity();
        let close = move |_: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.set(cx, |t| t.dialog = false));
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Butterflies, _, cx| this.set(cx, |t| t.motion = Motion::Butterflies)))
            .on_action(cx.listener(|this, _: &Spinner, _, cx| this.set(cx, |t| t.motion = Motion::Spinner)))
            .on_action(cx.listener(|this, _: &Still, _, cx| this.set(cx, |t| t.motion = Motion::Still)))
            .on_action(cx.listener(|this, _: &OpenDialog, _, cx| this.set(cx, |t| t.dialog = true)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .font_family(p.font.clone())
            .text_size(p.font_size)
            .child(div().p_1().bg(p.panel).border_b_1().border_color(p.border).child(self.menus.clone()))
            .child(div().flex().flex_1().gap_6().p_6().child(left).child(right))
            .when(self.dialog, |s| {
                let words = div().p_6().child("Click outside to close.");
                s.child(modal("dialog", size(px(360.0), px(0.0)), words, close, cx))
            })
            .children(self.toast.clone().map(|text| {
                Toast::new(text, cx.listener(|this, _, _, cx| this.set(cx, |this| this.toast = None)))
            }))
    }
}

fn main() {
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(|cx| {
        gpui_kit::init(cx);
        palette(false, hsla(0.61, 0.7, 0.5, 1.0)).apply(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(900.0), px(600.0)), cx)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Gallery::new(window, cx))).detach_and_log_err(cx);
        cx.activate(true);
    });
}
