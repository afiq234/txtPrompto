//! Controls around the page: where clean text came from, what to do when
//! there is none, and the tools beside a selection.

use gpui_kit::{
    component::{Sizable, button::ButtonVariants, button::Button, menu::{DropdownMenu, PopupMenuItem}, spinner::Spinner},
    prelude::*,
    *,
};
use promto_kit::{ActivePalette, EmptyState, Loader, card, chip, icon, primary};

use super::editing;
use crate::{
    action::{Action, Cmd, Scope},
    data::Place,
    menu::Run,
    state::Loading,
    ui::{
        keys::Invoke,
        model::{AppModel, on_click},
        style::{icon_name, motion},
    },
};

/// Where the clean text came from, and what can be done about it.
pub fn text_bar(model: &Entity<AppModel>, cx: &App) -> impl IntoElement {
    let s = &model.read(cx).state;
    let p = cx.palette();
    let bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .bg(p.panel)
        .border_b_1()
        .border_color(p.border)
        .text_size(p.small());
    let Some(b) = &s.book else { return bar };
    let from = match b.transcripts.get(&b.page) {
        Some(tr) => format!("Page {} · transcribed by {}", b.page + 1, tr.by),
        None if b.best_text(b.page).is_none() => format!("Page {} · no text yet", b.page + 1),
        None => format!("Page {} · text from the file", b.page + 1),
    };
    let bar = bar.child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(from));
    let bar = if s.queue.job.is_some() {
        bar.when(s.settings.loading != Loading::Still, |b| b.child(Spinner::new().small()))
            .child(div().text_color(p.muted).child(format!("{} of {}", s.queue.done + 1, s.queue.total)))
            .child(chip("stop-transcribing", "Stop").on_click(on_click(model, || Action::StopTranscribing)))
    } else {
        let left = b.info.len() - b.transcripts.len();
        let provider = s.provider();
        let place = if provider.local { "It runs on this computer." } else { "Each page is sent as a picture." };
        let about = format!("{} reads the page, including scans, tables and formulas. {place}", provider.name);
        bar.child(chip("transcribe", "Transcribe").icon(icon("scan-text")).dropdown_caret(true).dropdown_menu(
            move |menu, _, _| {
                let run = |cmd| Box::new(Invoke(Run::Cmd(cmd)));
                let about = about.clone();
                menu.item(PopupMenuItem::new("This page").action(run(Cmd::TranscribePage)))
                    .item(
                        PopupMenuItem::new(format!("All {left} remaining pages"))
                            .action(run(Cmd::TranscribeBook))
                            .disabled(left == 0),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let p = cx.palette();
                            div().w(px(250.0)).py_1().text_size(p.small()).text_color(p.muted).child(about.clone())
                        })
                        .disabled(true),
                    )
            },
        ))
    };
    bar.child(chip("export", "Export").icon(icon("share")).on_click(on_click(model, || Action::ExportText)))
}

pub fn no_text(model: &Entity<AppModel>, cx: &App) -> impl IntoElement {
    let s = &model.read(cx).state;
    let reading = s.book.as_ref().and_then(|b| b.texts.get(b.page)).is_some_and(Option::is_none);
    let how = motion(s.settings.loading);
    let content = if s.queue.job.is_some() {
        Loader::new("transcribing", "Reading the page").motion(how).into_any_element()
    } else if reading {
        Loader::new("reading-text", "Looking for text").motion(how).into_any_element()
    } else {
        EmptyState::new("This page is a picture", "It has no text to select or search until it is transcribed.")
            .child(
                primary("transcribe-this", "Transcribe this page")
                    .on_click(on_click(model, || Action::Transcribe(Scope::Page))),
            )
            .into_any_element()
    };
    let t = s.backdrop();
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(crate::ui::style::hsla(t.text))
        .child(content)
}

pub fn selection_tools(model: &Entity<AppModel>, cx: &App) -> impl IntoElement {
    let s = &model.read(cx).state;
    let tool = |id: String, icon_id: &str, label: String| {
        Button::new(SharedString::from(id)).ghost().small().icon(icon(icon_id)).label(label)
    };
    let assists = s.tables.assists.row.iter().filter(|a| a.on.contains(&Place::Selection)).map(|a| {
        let id = a.id.clone();
        tool(format!("tool-{id}"), icon_name(&a.icon), a.label.clone())
            .on_click(on_click(model, move || Action::Assist(id.clone())))
    });
    let copy = tool("tool-copy".into(), "copy", "Copy".into()).on_click(on_click(model, || Action::Cmd(Cmd::Copy)));
    let pdf = s.book.as_ref().is_some_and(|b| b.info.pdf && !b.is_flowing());
    card(cx)
        .id("selection-tools")
        .occlude()
        .shadow_lg()
        .p_1()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .when(pdf, |el| el.child(editing::selection_row(model, cx)))
        .child(div().flex().flex_wrap().gap(px(2.0)).children(assists).child(copy))
}
