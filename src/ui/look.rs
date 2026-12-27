//! The small panel for changing how things look without leaving the page.

use gpui_kit::{
    component::{Selectable, checkbox::Checkbox},
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, SliderRow, SliderRowEvent, Swatch, chip, icon};

use super::{
    model::{AppModel, act},
    style::hsla,
};
use crate::{
    action::{Action, Cmd, Preference},
    light::Source,
    menu::MODES,
    state::State,
};

pub struct Look {
    model: Entity<AppModel>,
    warmth: Entity<SliderRow>,
    dim: Entity<SliderRow>,
    _subscriptions: [Subscription; 3],
}

pub fn percent(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

/// Where the light reading comes from, in words.
pub fn light_now(s: &State) -> Option<String> {
    let reading = s.light.reading?;
    let level = s.tables.light.row.iter().find(|l| Some(&l.id) == s.light.level.as_ref());
    let name = level.map_or("", |l| l.name.as_str());
    Some(match reading.source {
        Source::Sensor => format!("{name}, {:.0} lux from the light sensor", s.light.lux),
        Source::Clock => format!("{name}, judged from the time of day. This computer has no light sensor."),
    })
}

impl Look {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let set = &model.read(cx).state.settings;
        let (warmth, dim) = (set.warmth, set.dim);
        let warmth = cx.new(|cx| SliderRow::new("Warmth", 0.0..=1.0, 0.01, warmth, percent, cx));
        let dim = cx.new(|cx| SliderRow::new("Dimming", 0.0..=0.7, 0.01, dim, percent, cx));
        let subscriptions = [
            cx.subscribe(&warmth, |this, _, e: &SliderRowEvent, cx| act(&this.model, Action::SetWarmth(e.0), cx)),
            cx.subscribe(&dim, |this, _, e: &SliderRowEvent, cx| act(&this.model, Action::SetDim(e.0), cx)),
            cx.observe_in(&model, window, |this, model, window, cx| {
                let set = &model.read(cx).state.settings;
                let (warmth, dim) = (set.warmth, set.dim);
                this.warmth.update(cx, |s, cx| s.set(warmth, window, cx));
                this.dim.update(cx, |s, cx| s.set(dim, window, cx));
                cx.notify();
            }),
        ];
        Self { model, warmth, dim, _subscriptions: subscriptions }
    }
}

impl Render for Look {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = &self.model;
        let s = &model.read(cx).state;
        let p = cx.palette();
        let backlight = model.clone();
        let settings = model.clone();
        div()
            .w(px(290.0))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().flex_wrap().gap_1().children(MODES.iter().map(|(mode, label)| {
                let (model, mode) = (model.clone(), *mode);
                chip(*label, *label)
                    .selected(s.settings.mode == mode)
                    .on_click(move |_, _, cx| act(&model, Action::Prefer(Preference::Mode(mode)), cx))
            })))
            .children(
                light_now(s)
                    .filter(|_| s.settings.mode == crate::state::Mode::Room)
                    .map(|now| div().text_size(p.small()).text_color(p.muted).child(now)),
            )
            .child(div().flex().flex_wrap().gap_2().children(s.tables.themes.iter().map(|t| {
                let (model, id) = (model.clone(), t.id.clone());
                Swatch::page(SharedString::from(t.id.clone()), t.name.clone(), hsla(t.paper), hsla(t.ink))
                    .selected(t.id == s.settings.theme)
                    .on_click(move |_, _, cx| act(&model, Action::SetTheme(id.clone()), cx))
            })))
            .child(self.warmth.clone())
            .child(self.dim.clone())
            .child(
                Checkbox::new("backlight")
                    .label("Also change screen brightness")
                    .checked(s.settings.backlight)
                    .on_change(move |on: &bool, _, cx| act(&backlight, Action::SetBacklight(*on), cx)),
            )
            .child(
                chip("all-settings", "All settings")
                    .icon(icon("settings"))
                    .on_click(move |_, _, cx| act(&settings, Action::Cmd(Cmd::Settings), cx)),
            )
    }
}
