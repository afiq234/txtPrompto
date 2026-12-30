//! What can lie over the window: every command, the shortcuts, what is new,
//! and about.

use gpui_kit::{
    component::{
        command::{Command, CommandItem, CommandState},
        scroll::ScrollableElement,
        text::TextView,
    },
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, chip, icon, icon_button};

use super::{
    keys::Invoke,
    model::{AppModel, on_click},
    style::icon_name,
};
use crate::{
    action::{Action, Cmd},
    command::{keys_of, pretty_keys},
    data::Place,
    menu::Run,
    news::news,
};

pub fn commands(model: &Entity<AppModel>, state: &Entity<CommandState>, cx: &App) -> impl IntoElement {
    let s = &model.read(cx).state;
    let usable = Cmd::ALL.iter().filter(|c| !matches!(c, Cmd::CommandPalette | Cmd::Escape) && c.enabled(s));
    let commands = usable.map(|c| {
        let item = CommandItem::new().label(c.label().trim_end_matches('…')).action(Box::new(Invoke(Run::Cmd(*c))));
        item.checked(c.checked(s))
    });
    let page = s.tables.assists.row.iter().filter(|a| s.book.is_some() && a.on.contains(&Place::Page));
    let assists = page.map(|a| {
        CommandItem::new()
            .label(a.label.clone())
            .icon(icon(icon_name(&a.icon)))
            .action(Box::new(Invoke(Run::Assist(a.id.clone()))))
    });
    let themes = s.tables.themes.iter().map(|t| {
        CommandItem::new()
            .label(format!("Theme: {}", t.name))
            .checked(t.id == s.settings.theme)
            .action(Box::new(Invoke(Run::Theme(t.id.clone()))))
    });
    let items: Vec<_> = commands.chain(assists).chain(themes).collect();
    let model = model.clone();
    Command::new(state)
        .placeholder("Type a command")
        .items(items)
        .bordered(false)
        .max_h(px(380.0))
        .on_cancel(move |_, cx| super::model::act(&model, Action::CloseDialog, cx))
}

fn titled(title: &'static str, model: &Entity<AppModel>, body: impl IntoElement) -> Div {
    div()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .size_full()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(icon_button("close-dialog", "x", "Close").on_click(on_click(model, || Action::CloseDialog))),
        )
        .child(body)
}

/// Every shortcut, as the tables have them now.
pub fn shortcut_list(model: &Entity<AppModel>, cx: &App) -> Div {
    let s = &model.read(cx).state;
    let p = cx.palette();
    let commands = Cmd::ALL.iter().map(|c| (c.label().trim_end_matches('…').to_owned(), keys_of(&s.tables, *c)));
    let assists = s.tables.assists.row.iter().filter(|a| !a.key.is_empty());
    let assists = assists.map(|a| (a.label.clone(), vec![pretty_keys(&a.key)]));
    // Held, not pressed, so it is not in the tables.
    let lens = ("Focus Magnifier".to_owned(), vec![format!("Hold {}", pretty_keys("ctrl"))]);
    let rows = commands.chain(assists).chain([lens]).filter(|(_, keys)| !keys.is_empty()).map(|(label, keys)| {
        let keys = keys.into_iter().map(|k| {
            div().px_1().rounded_sm().border_1().border_color(p.border).bg(p.panel).text_size(p.small()).child(k)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_3()
            .py_1()
            .child(label)
            .child(div().flex().gap_1().children(keys))
    });
    div().flex().flex_col().w_full().children(rows.collect::<Vec<_>>())
}

pub fn shortcuts(model: &Entity<AppModel>, cx: &App) -> impl IntoElement {
    let small = cx.palette().small();
    let list = div().id("shortcut-list").flex_1().min_h_0().overflow_y_scroll().pr_3().child(shortcut_list(model, cx));
    let how = "To change one, copy keys.toml into the configuration folder and edit it.";
    titled(
        "Keyboard shortcuts",
        model,
        div().flex().flex_col().flex_1().min_h_0().gap_3().child(list).child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_size(small).text_color(cx.palette().muted).child(how))
                .child(chip("open-config", "Open folder").on_click(on_click(model, || Action::Cmd(Cmd::OpenConfig)))),
        ),
    )
}

/// The newest `count` notes, in at most this much room.
pub fn whats_new(model: &Entity<AppModel>, count: usize, room: Pixels, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let changes = if count == 1 { "1 change".into() } else { format!("{count} changes") };
    let version = format!("Version {} · {changes}", crate::upgrade::this());
    let notes = div()
        .id("notes")
        .max_h((room - px(120.0)).min(px(444.0)))
        .pr_3()
        .child(TextView::markdown(("news", count), news().markdown(count)))
        .overflow_y_scrollbar();
    titled(
        "What's new",
        model,
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_color(p.muted).text_size(p.small()).child(version))
            .child(notes),
    )
}

pub fn about_text(cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(format!("txtPromto {}", crate::upgrade::this()))
        .child("A reader with an assistant beside the page.")
        .child(div().text_color(p.muted).text_size(p.small()).child(
            "Pages are drawn by PDFium. The interface is built with GPUI and GPUI Kit. Icons are from Lucide. \
             The fonts Inter and Literata come under the SIL Open Font License.",
        ))
}

pub fn about(model: &Entity<AppModel>, cx: &App) -> impl IntoElement {
    titled("About", model, about_text(cx))
}
