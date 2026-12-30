//! The window: which parts show, how wide they are, and where keys go.

use std::{sync::Arc, time::Duration};

use gpui_kit::{component::{button::ButtonVariants, command::CommandState}, prelude::*, *};
use promto_kit::{ActivePalette, Popup, Toast, chip, modal, split, veil};

use super::{
    assistant::Assistant,
    dialogs,
    home::Home,
    keys::{self, Invoke, OpenMenuBar},
    model::{AppModel, ModelEvent, act, on_click},
    panes::Panes,
    reader::Reader,
    settings::SettingsView,
    sidebar::Sidebar,
    style,
    title_bar::TitleBar,
    toolbar::Toolbar,
};
use crate::{
    action::{Action, Cmd, HostRequest},
    color::Rgb,
    data::AMBER,
    state::Dialog,
};

/// Below this width two panels leave no room for the page.
const ROOM_FOR_BOTH: Pixels = px(860.0);
/// Below this width a notice in the middle reaches the popup in the corner.
const ROOM_FOR_POPUP: Pixels = px(1140.0);
const SIDEBAR: &str = "sidebar-edge";
const ASSISTANT: &str = "assistant-edge";
/// How long the icon plays when the app opens, before the first page shows.
const LAUNCH: Duration = Duration::from_secs(6);
/// The last part of it, when the icon fades away.
const LAUNCH_FADE: f32 = 0.08;

pub struct Shell {
    model: Entity<AppModel>,
    focus: FocusHandle,
    title_bar: Entity<TitleBar>,
    toolbar: Entity<Toolbar>,
    sidebar: Entity<Sidebar>,
    pub reader: Entity<Reader>,
    /// The reader, and the roadmap beside it.
    panes: Entity<Panes>,
    assistant: Entity<Assistant>,
    pub home: Entity<Home>,
    /// What the open dialog needs to keep, made when it opens.
    settings: Option<Entity<SettingsView>>,
    commands: Option<Entity<CommandState>>,
    sidebar_width: Pixels,
    assistant_width: Pixels,
    /// The sidebar was showing last time.
    had_sidebar: Option<bool>,
    /// The icon playing over everything while the app opens.
    launch: Option<Arc<Image>>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let reader = cx.new(|cx| Reader::new(model.clone(), focus.clone(), cx));
        let panes = cx.new(|cx| Panes::new(model.clone(), reader.clone(), window, cx));
        let subscriptions = vec![
            cx.observe_in(&model, window, Self::follow),
            cx.subscribe_in(&model, window, |this, _, event: &ModelEvent, window, cx| {
                if let ModelEvent::Host(request) = event {
                    this.host(request.clone(), window, cx);
                }
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.appearance(window, cx)),
            // Without a focus no shortcut would work.
            cx.on_focus_lost(window, |this, window, cx| this.focus.focus(window, cx)),
            // Ctrl held with another key is a shortcut, not a wish for the lens.
            cx.intercept_keystrokes({
                let reader = reader.clone();
                move |_, _, cx| reader.update(cx, |r, cx| r.drop_lens(cx))
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.reader.update(cx, |r, cx| r.window_left(cx));
                }
            }),
        ];
        let this = Self {
            title_bar: cx.new(|cx| TitleBar::new(model.clone(), window, cx)),
            toolbar: cx.new(|cx| Toolbar::new(model.clone(), window, cx)),
            sidebar: cx.new(|cx| Sidebar::new(model.clone(), window, cx)),
            assistant: cx.new(|cx| Assistant::new(model.clone(), window, cx)),
            home: cx.new(|cx| Home::new(model.clone(), cx)),
            reader,
            panes,
            model,
            focus,
            settings: None,
            commands: None,
            sidebar_width: px(260.0),
            assistant_width: px(390.0),
            had_sidebar: None,
            launch: None,
            _subscriptions: subscriptions,
        };
        this.appearance(window, cx);
        style::palette(&this.model.read(cx).state, cx).apply(cx);
        this
    }

    /// Play the icon over the window for a few seconds, then show what is behind it.
    pub fn show_launch(&mut self, cx: &mut Context<Self>) {
        let bytes = include_bytes!("../../assets/launch/launch.webp").to_vec();
        self.launch = Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes)));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LAUNCH).await;
            this.update(cx, |this, cx| {
                // Its frames are large: let them go once it has played.
                if let Some(image) = this.launch.take() {
                    image.remove_asset(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tell the state whether the desktop is dark.
    fn appearance(&self, window: &Window, cx: &mut Context<Self>) {
        let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        act(&self.model, Action::SystemDark(dark), cx);
    }

    fn follow(&mut self, model: Entity<AppModel>, window: &mut Window, cx: &mut Context<Self>) {
        style::palette(&model.read(cx).state, cx).apply(cx);
        let dialog = model.read(cx).state.dialog;
        let had = self.settings.is_some() || self.commands.is_some();
        if dialog != Some(Dialog::Settings) {
            self.settings = None;
        } else if self.settings.is_none() {
            self.settings = Some(cx.new(|cx| SettingsView::new(model.clone(), window, cx)));
            cx.defer_in(window, |this, _, cx| this.model.update(cx, |m, cx| m.probe(cx)));
        }
        if dialog != Some(Dialog::CommandPalette) {
            self.commands = None;
        } else if self.commands.is_none() {
            let commands = cx.new(|cx| CommandState::new(window, cx));
            commands.update(cx, |c, cx| c.focus(window, cx));
            self.commands = Some(commands);
        }
        if had && dialog.is_none() {
            self.focus.focus(window, cx);
        }
        let title = model.read(cx).state.book.as_ref().map(|b| format!("{} · txtPromto", b.info.title));
        window.set_window_title(title.as_deref().unwrap_or("txtPromto"));
        cx.notify();
    }

    fn host(&mut self, request: HostRequest, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            HostRequest::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            // At once, even if the panel is only drawn in the coming frame:
            // what is typed in between must not be lost.
            HostRequest::FocusComposer => self.assistant.update(cx, |a, cx| a.focus_draft(window, cx)),
            HostRequest::FocusSearch => self.sidebar.update(cx, |s, cx| s.focus_search(window, cx)),
            HostRequest::FocusPageBox => self.toolbar.update(cx, |t, cx| t.focus_page_box(window, cx)),
            HostRequest::Roadmap => self.panes.update(cx, |p, cx| p.toggle_roadmap(cx)),
            HostRequest::Fullscreen(on) => {
                if window.is_fullscreen() != on {
                    window.toggle_fullscreen();
                }
            }
            HostRequest::OpenFolder(path) => {
                // It may not exist until someone wants to put something there.
                if let Err(e) = std::fs::create_dir_all(&path) {
                    let text = format!("Could not make {}: {e}", path.display());
                    return act(&self.model, Action::Notice(text), cx);
                }
                cx.open_with_system(&path);
            }
            HostRequest::Quit => cx.quit(),
        }
    }

    fn invoke(&mut self, Invoke(run): &Invoke, _: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = run.clone().action() else { return };
        // Whatever was chosen from the palette, the palette is done.
        if self.model.read(cx).state.dialog == Some(Dialog::CommandPalette)
            && !matches!(action, Action::Cmd(Cmd::Escape))
        {
            act(&self.model, Action::CloseDialog, cx);
        }
        act(&self.model, action, cx);
    }

    fn resize(&mut self, edge: &str, from_left: Pixels, from_right: Pixels, cx: &mut Context<Self>) {
        match edge {
            SIDEBAR => self.sidebar_width = from_left.clamp(px(200.0), px(420.0)),
            ASSISTANT => self.assistant_width = from_right.max(px(300.0)),
            _ => return,
        }
        cx.notify();
    }

    /// In a narrow window, opening one side panel closes the other.
    fn make_room(&mut self, width: Pixels, cx: &mut Context<Self>) {
        let s = &self.model.read(cx).state;
        let sidebar = s.settings.sidebar_open;
        if sidebar && s.book.is_some() && s.settings.assistant_open && !s.focus && width < ROOM_FOR_BOTH {
            let newest_is_sidebar = self.had_sidebar == Some(false);
            let cmd = if newest_is_sidebar { Cmd::ToggleAssistant } else { Cmd::ToggleSidebar };
            let model = self.model.clone();
            // Not while drawing. The frame after this one is right.
            cx.defer(move |cx| act(&model, Action::Cmd(cmd), cx));
        }
        self.had_sidebar = Some(sidebar);
    }

    fn body(&self, width: Pixels, cx: &Context<Self>) -> impl IntoElement {
        let s = &self.model.read(cx).state;
        let p = cx.palette();
        let open = s.book.is_some();
        let assistant = if s.assistant_wide {
            (width * 0.55).max(px(320.0))
        } else {
            self.assistant_width.min((width * 0.6).max(px(320.0)))
        };
        let this = cx.entity();
        split::on_edge_drag(div(), move |edge, left, right, _, cx| {
            this.update(cx, |this, cx| this.resize(edge, left, right, cx));
        })
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(open && s.settings.sidebar_open && !s.focus, |el| {
            el.child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .w(self.sidebar_width)
                    .border_r_1()
                    .border_color(p.border)
                    .child(self.sidebar.clone())
                    .child(split::edge(SIDEBAR, split::Side::Right, cx)),
            )
        })
        .child(div().flex_1().min_w_0().h_full().map(|el| {
            if open { el.child(self.panes.clone()) } else { el.child(self.home.clone()) }
        }))
        .when(s.settings.assistant_open && !s.focus, |el| {
            el.child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .w(assistant)
                    .border_l_1()
                    .border_color(p.border)
                    .child(self.assistant.clone())
                    .when(!s.assistant_wide, |el| el.child(split::edge(ASSISTANT, split::Side::Left, cx))),
            )
        })
    }

    fn dialog(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let dialog = self.model.read(cx).state.dialog?;
        let model = self.model.clone();
        let close = move |_: &mut Window, cx: &mut App| act(&model, Action::CloseDialog, cx);
        let room = window.viewport_size().height - px(32.0);
        let shape = |w: f32, h: f32| size(px(w), px(h).min(room));
        Some(match dialog {
            Dialog::Settings => {
                modal("settings-dialog", shape(940.0, 660.0), self.settings.clone()?, close, cx).into_any_element()
            }
            Dialog::CommandPalette => {
                let list = dialogs::commands(&self.model, self.commands.as_ref()?, cx);
                modal("command-dialog", shape(560.0, 0.0), list, close, cx).into_any_element()
            }
            Dialog::Shortcuts => {
                modal("shortcuts-dialog", shape(520.0, 600.0), dialogs::shortcuts(&self.model, cx), close, cx)
                    .into_any_element()
            }
            Dialog::WhatsNew(count) => {
                let notes = dialogs::whats_new(&self.model, count, room, cx);
                modal("whats-new-dialog", shape(520.0, 0.0), notes, close, cx).into_any_element()
            }
            Dialog::About => {
                modal("about-dialog", shape(440.0, 0.0), dialogs::about(&self.model, cx), close, cx).into_any_element()
            }
        })
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        self.make_room(width, cx);
        let s = &self.model.read(cx).state;
        let p = cx.palette();
        let (warmth, dim) = s.veil();
        let amber = s.theme().amber() * warmth;
        let notice = s.notice.clone().map(|text| {
            let model = self.model.clone();
            Toast::new(text, move |_, _, cx| act(&model, Action::DismissNotice, cx))
        });
        let popup = s.upgrade.nudge.map(|nudge| {
            let above = if notice.is_some() && width < ROOM_FOR_POPUP { px(96.0) } else { px(24.0) };
            let install = Cmd::InstallUpdate;
            Popup::new(nudge.text(), s.upgrade.phase.to_string(), on_click(&self.model, || Action::DismissNudge))
                .bottom(above)
                .child(
                    chip("popup-update", install.label())
                        .primary()
                        .on_click(on_click(&self.model, move || Action::Cmd(install))),
                )
        });
        let dropped = self.model.clone();
        div()
            .id("shell")
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .group("shell")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .font_family(p.font.clone())
            .text_size(p.font_size)
            .on_action(cx.listener(Self::invoke))
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                this.reader.update(cx, |r, cx| r.modifiers_changed(e.modifiers, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenMenuBar, window, cx| {
                this.title_bar.update(cx, |t, cx| t.open_menus(window, cx));
            }))
            .on_drop(move |files: &ExternalPaths, _, cx| {
                if let Some(path) = files.paths().first() {
                    act(&dropped, Action::OpenPath(path.clone()), cx);
                }
            })
            .when(!s.focus, |el| el.child(self.title_bar.clone()))
            .when(!s.focus && s.book.is_some(), |el| el.child(self.toolbar.clone()))
            .child(self.body(width, cx))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .invisible()
                    .group_drag_over::<ExternalPaths>("shell", |s| s.visible())
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(p.bg.opacity(0.88))
                    .text_size(px(22.0))
                    .child("Drop to open"),
            )
            .children(popup)
            .children(self.dialog(window, cx))
            .children(notice)
            .when(amber > 0.0, |el| el.child(veil(style::hsla(AMBER).opacity(amber))))
            .when(dim > 0.0, |el| el.child(veil(style::hsla(Rgb(0, 0, 0)).opacity(dim))))
            .when_some(self.launch.clone(), |el, image| el.child(launch_screen(image, p.bg)))
    }
}

/// The icon playing in the middle of an empty window, fading away at the end.
fn launch_screen(image: Arc<Image>, bg: Hsla) -> impl IntoElement {
    div()
        .id("launch")
        .absolute()
        .inset_0()
        .occlude()
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        // Without an id the image keeps no state, and never leaves its first frame.
        .child(img(ImageSource::Image(image)).size(px(260.0)).id("launch-icon"))
        .with_animation("launch-fade", Animation::new(LAUNCH), |el, t| {
            el.opacity(((1.0 - t) / LAUNCH_FADE).min(1.0))
        })
}
