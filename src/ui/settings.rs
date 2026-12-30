//! The settings screen. Every row reads its value from the state and answers
//! with an action, so a setting changed anywhere else shows here at once.

use gpui_kit::{
    component::{
        Sizable,
        button::ButtonVariants,
        color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
        searchable_list::SearchableVec,
        select::{Select, SelectEvent, SelectState},
        setting::{NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings as Screen},
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, SliderRow, SliderRowEvent, Swatch, chip, icon, icon_button};

use super::{
    dialogs,
    look::{light_now, percent},
    model::{AppModel, act, on_click},
    picker::effort_name,
    style::{Fonts, font_named, hsla, rgb},
};
use crate::{
    action::{Action, Cmd, Preference},
    color::Rgb,
    menu::MODES,
    state::{Loading, Phase, Settings, State},
};

type FontList = SelectState<SearchableVec<SharedString>>;

/// One colour the reader may choose, or leave to the theme.
#[derive(Clone, Copy)]
struct Tint {
    name: &'static str,
    get: fn(&Settings) -> Option<Rgb>,
    set: fn(Option<Rgb>) -> Preference,
    /// What the theme uses.
    theme: fn(&State) -> Rgb,
    choices: &'static [Rgb],
}

const ACCENTS: &[Rgb] = &[
    Rgb(0x2f, 0x6f, 0xeb),
    Rgb(0x0f, 0x8b, 0x8d),
    Rgb(0x2e, 0x9e, 0x5b),
    Rgb(0xd9, 0x7a, 0x1e),
    Rgb(0xd6, 0x45, 0x5d),
    Rgb(0x8b, 0x5c, 0xf6),
];
const WORDS: &[Rgb] = &[
    Rgb(0x11, 0x11, 0x13),
    Rgb(0x33, 0x29, 0x1c),
    Rgb(0x1f, 0x3a, 0x5f),
    Rgb(0x6b, 0x6b, 0x74),
    Rgb(0xdc, 0xdc, 0xe0),
    Rgb(0xff, 0xff, 0xff),
];
const GROUNDS: &[Rgb] = &[
    Rgb(0xff, 0xff, 0xff),
    Rgb(0xe9, 0xe2, 0xd3),
    Rgb(0xd7, 0xe3, 0xd4),
    Rgb(0xcf, 0xdc, 0xea),
    Rgb(0x3a, 0x3d, 0x46),
    Rgb(0x00, 0x00, 0x00),
];

const TINTS: [Tint; 4] = [
    Tint {
        name: "Accent colour",
        get: |s| s.accent,
        set: Preference::Accent,
        theme: |s| s.tables.theme(&s.settings.theme).accent,
        choices: ACCENTS,
    },
    Tint {
        name: "Interface text colour",
        get: |s| s.text_color,
        set: Preference::TextColor,
        theme: |s| s.tables.theme(&s.settings.theme).text,
        choices: WORDS,
    },
    Tint {
        name: "Book text colour",
        get: |s| s.book_color,
        set: Preference::BookColor,
        theme: |s| s.tables.theme(&s.settings.theme).ink,
        choices: WORDS,
    },
    Tint {
        name: "Background colour",
        get: |s| s.background,
        set: Preference::Background,
        theme: |s| s.tables.theme(&s.settings.theme).bg,
        choices: GROUNDS,
    },
];

pub struct SettingsView {
    model: Entity<AppModel>,
    ui_font: Entity<FontList>,
    book_font: Entity<FontList>,
    pickers: [Entity<ColorPickerState>; 4],
    warmth: Entity<SliderRow>,
    dim: Entity<SliderRow>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let set = model.read(cx).state.settings.clone();
        let mut fonts: Vec<SharedString> =
            cx.global::<Fonts>().installed.iter().map(|f| SharedString::from(f.clone())).collect();
        // The default is offered even where a look-alike stands in for it.
        for name in [&set.ui_font, &set.book_font, &Settings::default().ui_font] {
            if !fonts.iter().any(|f| f == name) {
                fonts.push(name.clone().into());
            }
        }
        fonts.sort_by_key(|f| f.to_lowercase());

        let mut subscriptions = Vec::new();
        let mut font_list = |name: &str, make: fn(String) -> Preference, cx: &mut Context<Self>| {
            let at = fonts.iter().position(|f| f == name).map(gpui_kit::component::IndexPath::new);
            let items = SearchableVec::new(fonts.clone());
            let list = cx.new(|cx| SelectState::new(items, at, window, cx).searchable(true));
            subscriptions.push(cx.subscribe(&list, move |this, _, event, cx| {
                if let SelectEvent::Confirm(Some(name)) = event {
                    act(&this.model, Action::Prefer(make(name.to_string())), cx);
                }
            }));
            list
        };
        let ui_font = font_list(&set.ui_font, Preference::UiFont, cx);
        let book_font = font_list(&set.book_font, Preference::BookFont, cx);

        let pickers = TINTS.map(|tint| {
            let now = (tint.get)(&set).unwrap_or((tint.theme)(&model.read(cx).state));
            let picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla(now)));
            subscriptions.push(cx.subscribe(&picker, move |this, _, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(color) = event;
                act(&this.model, Action::Prefer((tint.set)(color.map(rgb))), cx);
            }));
            picker
        });

        let warmth = cx.new(|cx| SliderRow::new("", 0.0..=1.0, 0.01, set.warmth, percent, cx));
        let dim = cx.new(|cx| SliderRow::new("", 0.0..=0.7, 0.01, set.dim, percent, cx));
        subscriptions.push(
            cx.subscribe(&warmth, |this, _, e: &SliderRowEvent, cx| act(&this.model, Action::SetWarmth(e.0), cx)),
        );
        subscriptions
            .push(cx.subscribe(&dim, |this, _, e: &SliderRowEvent, cx| act(&this.model, Action::SetDim(e.0), cx)));
        subscriptions.push(cx.observe_in(&model, window, Self::follow));
        Self { model, ui_font, book_font, pickers, warmth, dim, _subscriptions: subscriptions }
    }

    /// Settings can change from elsewhere, a reset above all.
    fn follow(&mut self, model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) {
        let set = model.read(cx).state.settings.clone();
        self.warmth.update(cx, |s, cx| s.set(set.warmth, window, cx));
        self.dim.update(cx, |s, cx| s.set(set.dim, window, cx));
        for (list, name) in [(&self.ui_font, &set.ui_font), (&self.book_font, &set.book_font)] {
            let name = SharedString::from(name.clone());
            list.update(cx, |list, cx| {
                if list.selected_value() != Some(&name) {
                    list.set_selected_value(&name, window, cx);
                }
            });
        }
        cx.notify();
    }

    fn font_field(&self, list: &Entity<FontList>, get: fn(&Settings) -> &String) -> SettingField<SharedString> {
        let (list, model) = (list.clone(), self.model.clone());
        SettingField::render(move |_, _, cx| {
            let wanted = get(&model.read(cx).state.settings);
            let used = font_named(wanted, cx);
            let p = cx.palette();
            let note = (!used.eq_ignore_ascii_case(wanted)).then(|| {
                let text = format!("{wanted} is not installed. {used} is used instead.");
                div().text_size(p.small()).text_color(p.muted).child(text)
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .w(px(250.0))
                .child(Select::new(&list).search_placeholder("Find a font").menu_max_h(px(300.0)))
                .children(note)
        })
    }

    fn color_item(&self, i: usize, description: &'static str) -> SettingItem {
        let (tint, model, picker) = (TINTS[i], self.model.clone(), self.pickers[i].clone());
        let field = SettingField::render(move |_, _, cx| {
            let s = &model.read(cx).state;
            let now = (tint.get)(&s.settings);
            let choose = |color: Option<Rgb>| {
                let model = model.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    act(&model, Action::Prefer((tint.set)(color)), cx);
                }
            };
            let own = now.filter(|c| !tint.choices.contains(c));
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    chip(SharedString::from(format!("{}-theme", tint.name)), "Theme")
                        .map(|b| if now.is_none() { b.primary() } else { b })
                        .on_click(choose(None)),
                )
                .children(tint.choices.iter().map(|c| {
                    let id = SharedString::from(format!("{} {}", tint.name, c.hex()));
                    Swatch::dot(id.clone(), id, hsla(*c)).selected(now == Some(*c)).on_click(choose(Some(*c)))
                }))
                .children(own.map(|c| Swatch::dot("own", c.hex(), hsla(c)).selected(true)))
                .child(
                    ColorPicker::new(&picker)
                        .small()
                        .icon(icon("pipette"))
                        .accessibility_label(format!("Another {}", tint.name.to_lowercase())),
                )
        });
        SettingItem::new(tint.name, field).description(description)
    }

    fn switch(
        &self,
        get: fn(&Settings) -> bool,
        make: fn(bool) -> Action,
        default: bool,
    ) -> SettingField<bool> {
        let (read, write) = (self.model.clone(), self.model.clone());
        SettingField::switch(move |cx| get(&read.read(cx).state.settings), move |on, cx| act(&write, make(on), cx))
            .default_value(default)
    }

    fn number(
        &self,
        range: (f64, f64, f64),
        get: fn(&Settings) -> f32,
        make: fn(f32) -> Action,
    ) -> SettingField<f64> {
        let (read, write) = (self.model.clone(), self.model.clone());
        // Without the noise of going from 32 to 64 bits.
        let tidy = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
        SettingField::number_input(
            NumberFieldOptions { min: range.0, max: range.1, step: range.2 },
            move |cx| tidy(get(&read.read(cx).state.settings)),
            move |v, cx| act(&write, make(v as f32), cx),
        )
        .default_value(tidy(get(&Settings::default())))
    }

    fn choice(
        &self,
        options: Vec<(String, String)>,
        get: fn(&State) -> String,
        make: impl Fn(String) -> Option<Action> + 'static,
    ) -> SettingField<SharedString> {
        let (read, write) = (self.model.clone(), self.model.clone());
        SettingField::scrollable_dropdown(
            options.into_iter().map(|(id, name)| (id.into(), name.into())).collect(),
            move |cx| get(&read.read(cx).state).into(),
            move |id, cx| {
                if let Some(action) = make(id.to_string()) {
                    act(&write, action, cx);
                }
            },
        )
    }

    fn bookmark_size(&self) -> SettingField<SharedString> {
        const SIZES: [(&str, &str, f32); 4] =
            [("small", "Small", 0.8), ("medium", "Medium", 1.0), ("large", "Large", 1.3), ("larger", "Extra large", 1.6)];
        self.choice(
            SIZES.map(|(id, name, _)| (id.to_owned(), name.to_owned())).into(),
            |s| {
                let k = s.settings.bookmark_size;
                let near = SIZES.iter().min_by(|a, b| (a.2 - k).abs().total_cmp(&(b.2 - k).abs()));
                near.map_or("medium", |z| z.0).into()
            },
            |id| SIZES.iter().find(|z| z.0 == id).map(|z| Action::Prefer(Preference::BookmarkSize(z.2))),
        )
        .default_value("medium")
    }

    fn general(&self) -> SettingPage {
        let read = self.model.clone();
        let write = self.model.clone();
        let language = SettingField::input(
            move |cx| read.read(cx).state.settings.language.clone().into(),
            move |text: SharedString, cx| act(&write, Action::SetLanguage(text.to_string()), cx),
        )
        .default_value(Settings::default().language);
        let loading = self
            .choice(
                [("fox", "Running fox"), ("reading", "Fox reading"), ("sleeping", "Fox sleeping"), ("spinner", "Simple spinner"), ("still", "No movement")]
                    .map(|(a, b)| (a.to_owned(), b.to_owned()))
                    .into(),
                |s| {
                    match s.settings.loading {
                        Loading::Fox => "fox",
                        Loading::Spinner => "spinner",
                        Loading::Still => "still",
                        Loading::Reading => "reading",
                        Loading::Sleeping => "sleeping",
                    }
                    .into()
                },
                |id| {
                    Some(Action::Prefer(Preference::Loading(match id.as_str() {
                        "spinner" => Loading::Spinner,
                        "still" => Loading::Still,
                        "reading" => Loading::Reading,
                        "sleeping" => Loading::Sleeping,
                        _ => Loading::Fox,
                    })))
                },
            )
            .default_value("fox");
        let preview = self.model.clone();
        let upgrade = self.model.clone();
        let (folder, reset) = (self.model.clone(), self.model.clone());
        SettingPage::new("General").icon(icon("settings")).group(
            SettingGroup::new()
                .item(
                    SettingItem::new(
                        "Open the last book",
                        self.switch(|s| s.restore_last, |on| Action::Prefer(Preference::RestoreLast(on)), false),
                    )
                    .description("Go on where you stopped when txtPromto starts."),
                )
                .item(
                    SettingItem::new(
                        "Turn pages like paper",
                        self.switch(|s| s.page_flip, |on| Action::Prefer(Preference::PageFlip(on)), true),
                    )
                    .description("Pages fold over when you go to another one. Choose sideways or upward in the View menu. Sideways, click the right or left of a page to turn it, and scrolling stays on the page. Upward, clicking does nothing, and scrolling goes on through the book."),
                )
                .item(
                    SettingItem::new(
                        "Update automatically",
                        self.switch(|s| s.auto_update, |on| Action::Prefer(Preference::AutoUpdate(on)), true),
                    )
                    .description("Download new versions in the background and install them when txtPromto closes."),
                )
                .item(
                    SettingItem::new(
                        "Development builds",
                        self.switch(
                            |s| s.development_builds,
                            |on| Action::Prefer(Preference::DevelopmentBuilds(on)),
                            crate::upgrade::DEVELOPMENT,
                        ),
                    )
                    .description(
                        "Get every change as soon as it is built, before it is released. Some of it may not work yet. \
                         After you switch this off, this copy stays until a newer version is released.",
                    )
                    .keywords(["update", "beta", "preview", "test"]),
                )
                .item(
                    SettingItem::new(
                        format!("Version {}", crate::upgrade::this()),
                        SettingField::<SharedString>::render(move |_, _, cx| {
                            let s = &upgrade.read(cx).state;
                            let p = cx.palette();
                            let cmd = if Cmd::InstallUpdate.enabled(s) { Cmd::InstallUpdate } else { Cmd::CheckUpdates };
                            let usable = cmd.enabled(s) && s.upgrade.phase != Phase::Unmanaged;
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .max_w(px(280.0))
                                        .text_size(p.small())
                                        .text_color(p.muted)
                                        .child(s.upgrade.phase.to_string()),
                                )
                                .children(usable.then(|| {
                                    chip("update-now", cmd.label().trim_end_matches('…'))
                                        .on_click(on_click(&upgrade, move || Action::Cmd(cmd)))
                                }))
                        }),
                    )
                    .keywords(["update", "upgrade"]),
                )
                .item(
                    SettingItem::new("Loading animation", loading)
                        .description("Shown while a book opens, a page is drawn, or an answer is on its way.")
                        .keywords(["fox", "reading", "sleeping", "book", "motion", "spinner"]),
                )
                .item(SettingItem::render(move |_, _, cx| {
                    let how = super::style::motion(preview.read(cx).state.settings.loading);
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(promto_kit::Loader::new("loading-preview", "Preview").size(px(150.0)).motion(how))
                }))
                .item(SettingItem::new("Translate into", language).description("The language Translate answers in."))
                .item(
                    SettingItem::new(
                        "Configuration folder",
                        SettingField::<SharedString>::render(move |_, _, _| {
                            chip("config-folder", "Open folder")
                                .on_click(on_click(&folder, || Action::Cmd(Cmd::OpenConfig)))
                        }),
                    )
                    .description("Tables here change shortcuts, menus, themes, models and assistant buttons."),
                )
                .item(
                    SettingItem::new(
                        "Reset all settings",
                        SettingField::<SharedString>::render(move |_, _, _| {
                            chip("reset-all", "Reset").on_click(on_click(&reset, || Action::ResetSettings))
                        }),
                    )
                    .description("Your recent files, notes and conversations stay."),
                ),
        )
    }

    fn appearance(&self, s: &State) -> SettingPage {
        let theme_names = |dark: bool| -> Vec<(String, String)> {
            s.tables.themes.iter().filter(|t| t.dark == dark).map(|t| (t.id.clone(), t.name.clone())).collect()
        };
        let modes = MODES.iter().map(|(_, label)| ((*label).to_owned(), (*label).to_owned())).collect();
        let mode = self.choice(
            modes,
            |s| MODES.iter().find(|(m, _)| *m == s.settings.mode).map_or("", |(_, l)| l).into(),
            |label| {
                let mode = MODES.iter().find(|(_, l)| *l == label)?.0;
                Some(Action::Prefer(Preference::Mode(mode)))
            },
        );
        let defaults = Settings::default();
        SettingPage::new("Appearance").icon(icon("palette")).group(
            SettingGroup::new()
                .item(SettingItem::new("Mode", mode.default_value(MODES[0].1)).keywords([
                    "dark mode",
                    "light mode",
                    "system",
                ]))
                .item(SettingItem::new(
                    "Light theme",
                    self.choice(theme_names(false), |s| s.settings.light_theme.clone(), |id| {
                        Some(Action::Prefer(Preference::LightTheme(id)))
                    })
                    .default_value(defaults.light_theme),
                ))
                .item(SettingItem::new(
                    "Dark theme",
                    self.choice(theme_names(true), |s| s.settings.dark_theme.clone(), |id| {
                        Some(Action::Prefer(Preference::DarkTheme(id)))
                    })
                    .default_value(defaults.dark_theme),
                ))
                .item(self.color_item(0, "Buttons, links and what is selected."))
                .item(
                    SettingItem::new("Interface font", self.font_field(&self.ui_font, |s| &s.ui_font))
                        .keywords(["font family"]),
                )
                .item(SettingItem::new(
                    "Interface font size",
                    self.number((11.0, 20.0, 1.0), |s| s.ui_font_size, |v| Action::Prefer(Preference::UiFontSize(v))),
                ))
                .item(self.color_item(1, "Words in menus and panels, not in the book.")),
        )
    }

    fn reading(&self) -> SettingPage {
        SettingPage::new("Reading").icon(icon("book-open")).group(
            SettingGroup::new()
                .item(
                    SettingItem::new("Book font", self.font_field(&self.book_font, |s| &s.book_font))
                        .description("For clean text and EPUB books. PDF pages keep the fonts they were printed with.")
                        .keywords(["font family"]),
                )
                .item(SettingItem::new(
                    "Book font size",
                    self.number((12.0, 34.0, 1.0), |s| s.font_size, Action::SetFontSize),
                ))
                .item(
                    SettingItem::new("Bookmark size", self.bookmark_size())
                        .description("How big the bookmark on a page is. Click a bookmark to take it off."),
                )
                .item(SettingItem::new(
                    "Line spacing",
                    self.number((1.2, 2.2, 0.1), |s| s.line_height, |v| Action::Prefer(Preference::LineHeight(v))),
                ))
                .item(self.color_item(2, "Black print on a PDF page takes this colour too."))
                .item(self.color_item(3, "Only what lies behind the book. The book keeps its colours."))
                .item(
                    SettingItem::new(
                        "Keep the book's own colours",
                        self.switch(
                            |s| s.keep_book_colors,
                            |on| Action::Prefer(Preference::KeepBookColors(on)),
                            false,
                        ),
                    )
                    .description(
                        "Show pages as they were made, on white. Themes, warmth and dimming then change \
                         everything around the book, never the book.",
                    )
                    .keywords(["original", "background"]),
                ),
        )
    }

    fn light(&self) -> SettingPage {
        let (warmth, dim, model) = (self.warmth.clone(), self.dim.clone(), self.model.clone());
        let slider = |s: Entity<SliderRow>| {
            SettingField::<SharedString>::render(move |_, _, _| div().w(px(250.0)).child(s.clone()))
        };
        SettingPage::new("Light").icon(icon("sun")).group(
            SettingGroup::new()
                .item(SettingItem::new("Warmth", slider(warmth)).description("Takes blue out of the screen."))
                .item(SettingItem::new("Dimming", slider(dim)).description("Darker than the screen itself can go."))
                .item(
                    SettingItem::new(
                        "Change screen brightness",
                        self.switch(|s| s.backlight, Action::SetBacklight, false),
                    )
                    .description("With the mode Match Room Light. It is put back when txtPromto closes."),
                )
                .item(SettingItem::new(
                    "Light in the room",
                    SettingField::<SharedString>::render(move |_, _, cx| {
                        let now = light_now(&model.read(cx).state).unwrap_or_else(|| "Not measured yet.".into());
                        div().text_color(cx.palette().muted).child(now)
                    }),
                )),
        )
    }

    fn assistant(&self, s: &State) -> SettingPage {
        let providers = s.tables.providers.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        let provider = self
            .choice(providers, |s| s.provider().id.clone(), |id| Some(Action::SetProvider(id)))
            .default_value(Settings::default().provider);
        let models = std::iter::once((String::new(), "Default".to_owned()));
        let models = models.chain(s.models().into_iter().map(|m| (m.id, m.name))).collect();
        let model = self.choice(
            models,
            |s| s.settings.models.get(&s.provider().id).cloned().unwrap_or_default(),
            |id| Some(Action::SetModel(id)),
        );
        let levels = s.current_model().map_or_else(|| s.provider().efforts.clone(), |m| m.efforts);
        let levels: Vec<_> = levels.into_iter().map(|l| (l.clone(), effort_name(&l))).collect();
        let effort = (!levels.is_empty()).then(|| self.choice(levels, State::effort, |id| Some(Action::SetEffort(id))));
        let state = match s.status.get(&s.provider().id) {
            None => "Checking whether it is ready.".to_owned(),
            Some(st) if !st.ready => st.detail.clone(),
            Some(_) if s.provider().local => "Ready. It runs on this computer.".to_owned(),
            Some(_) => "Ready. What you ask about goes to this provider.".to_owned(),
        };
        SettingPage::new("Assistant").icon(icon("sparkles")).group(
            SettingGroup::new()
                .item(SettingItem::new("Provider", provider))
                .item(SettingItem::new("Model", model))
                .items(effort.map(|e| SettingItem::new("Reasoning", e)))
                .item(SettingItem::render(move |_, _, cx| {
                    div().text_color(cx.palette().muted).child(state.clone())
                })),
        )
    }

    fn other(&self) -> [SettingPage; 2] {
        let model = self.model.clone();
        [
            SettingPage::new("Shortcuts").icon(icon("keyboard")).resettable(false).group(
                SettingGroup::new()
                    .item(SettingItem::render(move |_, _, cx| dialogs::shortcut_list(&model, cx))),
            ),
            SettingPage::new("About").icon(icon("info")).resettable(false).group(
                SettingGroup::new().item(SettingItem::render(|_, _, cx| dialogs::about_text(cx))),
            ),
        ]
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let s = &self.model.read(cx).state;
        let pages = [self.general(), self.appearance(s), self.reading(), self.light(), self.assistant(s)];
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(p.border)
                    .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Settings"))
                    .child(
                        icon_button("close-settings", "x", "Close settings")
                            .on_click(on_click(&self.model, || Action::CloseDialog)),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Screen::new("settings").sidebar_width(px(200.0)).pages(pages).pages(self.other()),
                ),
            )
    }
}
