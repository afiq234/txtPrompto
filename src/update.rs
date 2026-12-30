//! All behaviour: `update` takes the state and one action, changes the state
//! and lists the effects to run. It never touches files, the network or the
//! screen, which is what makes it testable.

use std::sync::Arc;

use crate::{
    action::{Action, Cmd, Effect, HostRequest, Preference, Scope},
    ai::{AiEvent, Request, Turn},
    data::{Assist, Context},
    doc::{
        self, Kind,
        edit::{Edit, Look, Mark, Restyle},
    },
    light,
    news::news,
    state::{
        Chat, Dialog, Editing, Face, Form, FormFor, Hit, MARK_COLORS, Message, Mode, Nudge, OpenBook, PageTurn, Phase, Queue, Recent, Role,
        Selection, Settings, State, Tab, Transcript, Zoom,
    },
};

const ZOOM_STEP: f32 = 1.15;
const MAX_HITS: usize = 500;

pub fn update(s: &mut State, action: Action) -> Vec<Effect> {
    let mut fx = Vec::new();
    match action {
        Action::Cmd(cmd) => command(s, cmd, &mut fx),

        Action::OpenPath(path) => {
            close(s, &mut fx);
            s.loading = Some(path.clone());
            fx.push(Effect::Load(path));
        }
        Action::Opened(path, result) => {
            // A newer choice wins over a slow file opened before it.
            if s.loading.as_ref() != Some(&path) {
                return fx;
            }
            s.loading = None;
            match result {
                Ok((book, memory)) => {
                    let pages = book.len();
                    let page = memory.page.min(pages.saturating_sub(1));
                    s.settings.recent.retain(|r| r.path != path);
                    s.settings.recent.insert(0, Recent { path, title: book.title.clone(), page, pages });
                    s.settings.recent.truncate(12);
                    let mut messages = memory.messages;
                    // The app went away before this answer came.
                    if let Some(m) = messages.last_mut()
                        && m.role == Role::Assistant
                        && m.text.is_empty()
                        && m.error.is_empty()
                    {
                        m.error = "Stopped".into();
                    }
                    s.chat = Chat {
                        messages,
                        locked: memory.locked,
                        updated: memory.updated,
                        past: memory.past,
                        ..Default::default()
                    };
                    let transcripts = memory
                        .transcripts
                        .into_iter()
                        .filter_map(|(k, v)| Some((k.parse().ok()?, v)))
                        .collect();
                    s.book = Some(OpenBook {
                        texts: match book.kind {
                            Kind::Paged => vec![None; pages],
                            Kind::Flow => Vec::new(),
                        },
                        info: *book,
                        edit: Editing::default(),
                        flow: Default::default(),
                        page,
                        jump: Some(page),
                        zoom: Zoom::Width,
                        scale: 1.0,
                        room_for_two: true,
                        face: Face::Pages,
                        selection: None,
                        transcripts,
                        bookmarks: memory.bookmarks.into_iter().filter(|p| *p < pages).collect(),
                    });
                    fx.push(Effect::SaveSettings);
                }
                Err(e) => {
                    s.settings.recent.retain(|r| r.path != path || path.exists());
                    s.notice = Some(e);
                }
            }
        }
        Action::PageText(key, page, text) => {
            if let Some(b) = s.book.as_mut().filter(|b| b.info.key == key)
                && let Some(slot) = b.texts.get_mut(page)
            {
                *slot = Some(Arc::new(text));
                if !s.query.is_empty() && s.hits.len() < MAX_HITS {
                    let at = s.hits.partition_point(|h| h.page < page);
                    let new = hits_on(b, page, &s.query);
                    s.hits.splice(at..at, new);
                }
            }
        }
        Action::GoTo(page) => go_to(s, page),
        Action::RemoveBookmark(page) => {
            if let Some(b) = &mut s.book
                && b.bookmarks.remove(&page)
            {
                fx.push(Effect::SaveMemory);
            }
        }
        Action::PageSeen(page) => {
            if let Some(b) = &mut s.book {
                b.page = page;
                if let Some(r) = s.settings.recent.first_mut() {
                    r.page = page;
                }
            }
        }
        Action::SetZoom(z) => {
            if let Some(b) = &mut s.book {
                b.zoom = match z {
                    Zoom::Fixed(f) => Zoom::Fixed(f.clamp(0.2, 6.0)),
                    z => z,
                };
            }
        }
        Action::ScaleSeen(scale) => {
            if let Some(b) = &mut s.book {
                b.scale = scale;
            }
        }
        Action::RoomForTwo(room) => {
            if let Some(b) = &mut s.book {
                b.room_for_two = room;
            }
        }
        Action::Select(sel) => {
            if let Some(b) = &mut s.book {
                b.selection = sel;
            }
        }
        Action::Search(query) => {
            s.query = query;
            search(s);
        }
        Action::ShowTab(tab) => {
            s.tab = tab;
            s.settings.sidebar_open = true;
        }

        Action::PlaceText(page, at) => {
            if let Some(b) = s.book.as_mut().filter(|b| b.edit.placing) {
                b.edit.placing = false;
                b.selection = None;
                b.edit.form = Some(Form {
                    what: FormFor::Spot { page, at },
                    text: String::new(),
                    was: String::new(),
                    look: Look::default(),
                    base: None,
                });
            }
        }
        Action::Form(form) => {
            if let Some(b) = s.book.as_mut().filter(|b| b.edit.form.is_some()) {
                b.edit.form = Some(form);
            }
        }
        Action::CancelForm => {
            if let Some(b) = &mut s.book {
                b.edit.form = None;
            }
        }
        Action::ApplyForm => apply_form(s, &mut fx),
        Action::MarkColor(color) => {
            if let Some(b) = &mut s.book {
                b.edit.color = MARK_COLORS.iter().position(|c| *c == color).unwrap_or(0);
            }
        }
        Action::Look(key, look) => {
            if let Some(form) = s.book.as_mut().filter(|b| b.info.key == key).and_then(|b| b.edit.form.as_mut())
                && matches!(form.what, FormFor::Passage { .. })
                && form.base.is_none()
            {
                form.base = Some(look);
                form.look = look;
            }
        }
        Action::Edited(key, rev, result) => {
            let Some(b) = s.book.as_mut().filter(|b| b.info.key == key && b.edit.rev == rev) else { return fx };
            let before = b.edit.waiting.take();
            match result {
                Ok(e) => {
                    b.edit.shown = rev;
                    b.edit.saved = false;
                    b.info.sizes = e.sizes;
                    b.selection = None;
                    for (page, text) in e.texts {
                        b.flow.remove(&page);
                        if let Some(slot) = b.texts.get_mut(page) {
                            *slot = Some(Arc::new(text));
                        }
                    }
                    if e.remark.is_some() {
                        s.notice = e.remark;
                    }
                    search(s);
                }
                Err(e) => {
                    if let Some((edits, undone)) = before {
                        b.edit.edits = edits;
                        b.edit.undone = undone;
                    }
                    s.notice = Some(e);
                }
            }
        }
        Action::SaveCopyTo(path) => fx.push(Effect::SaveCopy(path)),
        Action::Saved(key, result) => match result {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if let Some(b) = s.book.as_mut().filter(|b| b.info.key == key) {
                    b.edit.saved = true;
                    if b.edit.copy.replace(path.clone()).as_ref() != Some(&path) && s.notice.is_none() {
                        s.notice = Some(format!("Your changes are kept in \u{201c}{name}\u{201d}. The original file stays as it was."));
                    }
                }
                if !s.settings.recent.iter().any(|r| r.path == path) {
                    let page = s.settings.recent.first().map_or(0, |r| r.page);
                    let pages = s.settings.recent.first().map_or(1, |r| r.pages);
                    let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let at = s.settings.recent.len().min(1);
                    s.settings.recent.insert(at, Recent { path, title, page, pages });
                    s.settings.recent.truncate(12);
                    fx.push(Effect::SaveSettings);
                }
            }
            Err(e) => s.notice = Some(e),
        },

        Action::Assist(id) => {
            if let Some(assist) = s.tables.assist(&id).cloned() {
                ask(s, &assist, &mut fx);
            }
        }
        Action::Ask => {
            if s.chat.job.is_none()
                && !s.chat.draft.trim().is_empty()
                && let Some(assist) = s.tables.assist("ask").cloned()
            {
                ask(s, &assist, &mut fx);
            }
        }
        Action::Draft(text) => s.chat.draft = text,
        Action::StopAi => {
            stop_chat(s, &mut fx);
            fx.push(Effect::SaveMemory);
        }
        Action::OpenSession(i) => {
            if i < s.chat.past.len() {
                stop_chat(s, &mut fx);
                let session = s.chat.past.remove(i);
                s.chat.put_away();
                s.chat.messages = session.messages;
                s.chat.locked = session.locked;
                s.chat.updated = session.updated;
                fx.extend([Effect::SaveMemory, Effect::Host(HostRequest::FocusComposer)]);
            }
        }
        Action::DeleteSession(i) => {
            if s.chat.past.get(i).is_some_and(|p| !p.locked) {
                s.chat.past.remove(i);
                fx.push(Effect::SaveMemory);
            }
        }
        Action::LockSession(on) => {
            s.chat.locked = on && !s.chat.messages.is_empty();
            fx.push(Effect::SaveMemory);
        }
        Action::Ai(job, event) => {
            if s.chat.job != Some(job) {
                return fx;
            }
            let Some(last) = s.chat.messages.last_mut() else { return fx };
            match event {
                AiEvent::Text(t) => last.text.push_str(&t),
                AiEvent::Done => {
                    if last.text.trim().is_empty() {
                        last.error = "The model sent an empty answer".into();
                    }
                    s.chat.job = None;
                }
                AiEvent::Failed(e) => {
                    last.error = e;
                    s.chat.job = None;
                }
            }
            if s.chat.job.is_none() {
                s.chat.updated = s.now;
                fx.push(Effect::SaveMemory);
            }
        }
        Action::SetProvider(id) => {
            s.settings.provider = id;
            fx.push(Effect::SaveSettings);
        }
        Action::SetModel(model) => {
            let id = s.provider().id.clone();
            if model.is_empty() {
                s.settings.models.remove(&id);
            } else {
                s.settings.models.insert(id, model);
            }
            fx.push(Effect::SaveSettings);
        }
        Action::PickModel(provider, model) => {
            s.settings.provider = provider;
            fx.extend(update(s, Action::SetModel(model)));
        }
        Action::SetEffort(effort) => {
            let id = s.provider().id.clone();
            if effort.is_empty() {
                s.settings.efforts.remove(&id);
            } else {
                s.settings.efforts.insert(id, effort);
            }
            fx.push(Effect::SaveSettings);
        }
        Action::ToggleFavorite(provider, model) => {
            let row = (provider, model);
            let list = &mut s.settings.favorites;
            match list.iter().position(|f| *f == row) {
                Some(at) => drop(list.remove(at)),
                None => list.push(row),
            }
            fx.push(Effect::SaveSettings);
        }
        Action::ProbeProviders => fx.push(Effect::ProbeProviders),
        Action::ProviderStatus(id, status) => {
            s.status.insert(id, status);
        }

        Action::Transcribe(scope) => transcribe(s, scope, &mut fx),
        Action::StopTranscribing => stop_transcribing(s, &mut fx),
        Action::Transcript(job, page, result) => {
            if s.queue.job != Some(job) {
                return fx;
            }
            s.queue.job = None;
            match result {
                Ok(text) => {
                    let by = by_line(s);
                    if let Some(b) = &mut s.book {
                        b.transcripts.insert(page, Transcript { text: text.trim().to_owned(), by });
                        b.flow.remove(&page);
                        if b.face == Face::Text && b.page == page {
                            b.selection = None;
                        }
                    }
                    s.queue.done += 1;
                    fx.push(Effect::SaveMemory);
                    next_transcript(s, &mut fx);
                }
                Err(e) => {
                    s.notice = Some(format!("Stopped at page {}. {e}", page + 1));
                    s.queue = Queue::default();
                }
            }
        }
        Action::ExportText => export(s, &mut fx),

        Action::Light(reading) => {
            let level = light::step(&s.tables.light, &mut s.light, reading).cloned();
            if let Some(level) = level.filter(|_| s.settings.mode == Mode::Room) {
                apply_level(s, &level, &mut fx);
            }
        }
        Action::SystemDark(dark) => {
            s.system_dark = dark;
            settle_theme(s, &mut fx);
        }
        Action::SetBacklight(on) => {
            s.settings.backlight = on;
            if on {
                fx.push(Effect::ReadBacklight);
            } else if let Some(before) = s.light.backlight_before.take() {
                fx.push(Effect::SetBacklight(before));
            }
            fx.push(Effect::SaveSettings);
        }
        Action::BacklightWas(result) => match result {
            Ok(level) => {
                s.light.backlight_before.get_or_insert(level);
                settle_theme(s, &mut fx);
            }
            Err(e) => {
                s.settings.backlight = false;
                s.notice = Some(e);
            }
        },
        // Choosing a look by hand is a decision, so stop overriding it.
        Action::SetTheme(id) => {
            let dark = s.tables.theme(&id).dark;
            let set = &mut s.settings;
            // Following the desktop goes on if this is the half it is in now.
            if set.mode != Mode::System || dark != s.system_dark {
                set.mode = if dark { Mode::Dark } else { Mode::Light };
            }
            *(if dark { &mut set.dark_theme } else { &mut set.light_theme }) = id;
            settle_theme(s, &mut fx);
            fx.push(Effect::SaveSettings);
        }
        Action::SetDim(v) => {
            s.settings.dim = v.clamp(0.0, 0.7);
            leave_room(s);
            fx.push(Effect::SaveSettings);
        }
        Action::SetWarmth(v) => {
            s.settings.warmth = v.clamp(0.0, 1.0);
            leave_room(s);
            fx.push(Effect::SaveSettings);
        }
        Action::SetFontSize(v) => {
            s.settings.font_size = v.clamp(12.0, 34.0);
            fx.push(Effect::SaveSettings);
        }
        Action::SetLanguage(v) => {
            s.settings.language = v;
            fx.push(Effect::SaveSettings);
        }
        Action::Prefer(choice) => {
            prefer(s, choice, &mut fx);
            fx.push(Effect::SaveSettings);
        }
        Action::ResetSettings => {
            let old = std::mem::take(&mut s.settings);
            s.settings = Settings {
                recent: old.recent,
                sidebar_open: old.sidebar_open,
                assistant_open: old.assistant_open,
                last_version: old.last_version,
                notes_seen: old.notes_seen,
                announced: old.announced,
                ..Settings::default()
            };
            if let Some(before) = s.light.backlight_before.take() {
                fx.push(Effect::SetBacklight(before));
            }
            settle_theme(s, &mut fx);
            fx.push(Effect::SaveSettings);
        }

        Action::Started(version) => {
            let before = std::mem::replace(&mut s.settings.last_version, version.clone());
            if before != version {
                let seen = std::mem::replace(&mut s.settings.notes_seen, news().len());
                fx.push(Effect::SaveSettings);
                match news().unseen(seen) {
                    // The first start of all: everything is new, so nothing is.
                    _ if before.is_empty() => {}
                    0 => s.notice = Some(format!("Updated to version {version}.")),
                    count => s.dialog = Some(Dialog::WhatsNew(count)),
                }
            }
        }
        Action::UpdateDue => {
            let idle = matches!(s.upgrade.phase, Phase::Idle | Phase::Current | Phase::Failed(_));
            if s.settings.auto_update && idle {
                s.upgrade.phase = Phase::Checking;
                fx.push(Effect::CheckUpdate);
            } else if matches!(s.upgrade.phase, Phase::Ready { .. }) {
                nudge(s, Nudge::Forgotten, &mut fx);
            }
        }
        Action::Upgrade(phase) if !phase.busy() && std::mem::take(&mut s.upgrade.stale) => {
            s.upgrade.phase = Phase::Checking;
            fx.push(Effect::CheckUpdate);
        }
        Action::Upgrade(phase) => {
            if let Phase::Ready { version, .. } = &phase {
                let known = s.settings.announced == *version;
                if !known {
                    s.settings.announced = version.clone();
                    fx.push(Effect::SaveSettings);
                }
                nudge(s, if known { Nudge::Forgotten } else { Nudge::New }, &mut fx);
                // The popup is the answer.
                s.upgrade.asked = false;
            }
            if !phase.busy() && std::mem::take(&mut s.upgrade.asked) {
                s.notice = Some(phase.to_string());
            }
            s.upgrade.phase = phase;
        }
        Action::UpdatePrepared(result) => {
            if let Phase::Installing { version, file } = s.upgrade.phase.clone() {
                match result {
                    Ok(()) => {
                        s.upgrade.restart = true;
                        s.settings.reopen = s.book.as_ref().map(|b| b.info.path.clone());
                        fx.extend([Effect::SaveMemory, Effect::SaveSettings, Effect::Host(HostRequest::Quit)]);
                    }
                    Err(why) => {
                        s.upgrade.phase = Phase::Ready { version, file };
                        s.notice = Some(why);
                    }
                }
            }
        }

        Action::DismissNudge => s.upgrade.nudge = None,

        Action::Notice(text) => s.notice = Some(text),
        Action::DismissNotice => s.notice = None,
        Action::CloseDialog => s.dialog = None,
    }
    fx
}

fn command(s: &mut State, cmd: Cmd, fx: &mut Vec<Effect>) {
    let page = s.book.as_ref().map_or(0, |b| b.page);
    match cmd {
        Cmd::Open => fx.push(Effect::PickFile),
        Cmd::CloseBook => close(s, fx),
        Cmd::ExportText => export(s, fx),
        Cmd::OpenConfig => fx.extend(crate::data::config_dir().map(|d| Effect::Host(HostRequest::OpenFolder(d)))),
        Cmd::Quit => fx.extend([Effect::SaveMemory, Effect::SaveSettings, Effect::Host(HostRequest::Quit)]),
        Cmd::GoToPage => {
            if s.book.is_some() {
                leave_focus(s, fx);
                fx.push(Effect::Host(HostRequest::FocusPageBox));
            }
        }
        Cmd::NextPage => go_to(s, s.next_page().unwrap_or(page)),
        Cmd::PrevPage => go_to(s, s.prev_page().unwrap_or(page)),
        Cmd::FirstPage => go_to(s, 0),
        Cmd::LastPage => go_to(s, usize::MAX),
        Cmd::ZoomIn | Cmd::ZoomOut => {
            let k = if cmd == Cmd::ZoomIn { ZOOM_STEP } else { 1.0 / ZOOM_STEP };
            let Some(b) = &mut s.book else { return };
            if b.is_flowing() {
                let step = if cmd == Cmd::ZoomIn { 1.0 } else { -1.0 };
                s.settings.font_size = (s.settings.font_size + step).clamp(12.0, 34.0);
                fx.push(Effect::SaveSettings);
            } else {
                b.zoom = Zoom::Fixed((b.scale * k).clamp(0.2, 6.0));
            }
        }
        Cmd::FitWidth | Cmd::FitPage => {
            if let Some(b) = &mut s.book {
                b.zoom = if cmd == Cmd::FitWidth { Zoom::Width } else { Zoom::Page };
            }
        }
        Cmd::TwoPages => {
            let Some(b) = s.book.as_mut().filter(|b| !b.is_flowing()) else { return };
            s.settings.two_pages = !s.settings.two_pages;
            if matches!(b.zoom, Zoom::Fixed(_)) {
                // A size chosen for one page seldom suits two.
                b.zoom = Zoom::Width;
            }
            if s.settings.two_pages && !b.room_for_two {
                s.notice = Some("Two pages need more room. Widen the window or close a side panel.".into());
            }
            fx.push(Effect::SaveSettings);
        }
        Cmd::ToggleBookmark => {
            let Some(b) = &mut s.book else { return };
            if !b.bookmarks.remove(&b.page) {
                b.bookmarks.insert(b.page);
            }
            fx.push(Effect::SaveMemory);
        }
        Cmd::NextBookmark => {
            let Some(b) = &s.book else { return };
            // After the last, round to the first again.
            let next = b.bookmarks.range(b.page + 1..).next().or_else(|| b.bookmarks.first());
            if let Some(&page) = next {
                go_to(s, page);
            }
        }
        Cmd::TurnSideways | Cmd::TurnUpward => {
            let way = if cmd == Cmd::TurnSideways { PageTurn::Sideways } else { PageTurn::Upward };
            // Choosing it again switches turning off, as a ticked entry would.
            let again = s.settings.page_flip && s.settings.page_turn == way;
            s.settings.page_flip = !again;
            s.settings.page_turn = way;
            fx.push(Effect::SaveSettings);
        }
        Cmd::ToggleAssistant => {
            // In focus mode the panels are hidden, so asking for one leaves it.
            s.settings.assistant_open = s.focus || !s.settings.assistant_open;
            leave_focus(s, fx);
        }
        Cmd::WidenAssistant => {
            s.assistant_wide = !s.assistant_wide || !s.settings.assistant_open;
            s.settings.assistant_open = true;
            leave_focus(s, fx);
        }
        Cmd::ToggleSidebar => {
            s.settings.sidebar_open = s.focus || !s.settings.sidebar_open;
            leave_focus(s, fx);
        }
        Cmd::ToggleText => {
            if let Some(b) = s.book.as_mut().filter(|b| b.info.kind == Kind::Paged) {
                b.face = if b.face == Face::Pages { Face::Text } else { Face::Pages };
                b.selection = None;
                b.edit.form = None;
                b.edit.placing = false;
                b.jump = Some(b.page);
            }
        }
        Cmd::Find => {
            s.tab = Tab::Search;
            s.settings.sidebar_open = true;
            leave_focus(s, fx);
            fx.push(Effect::Host(HostRequest::FocusSearch));
        }
        Cmd::FocusMode => {
            s.focus = !s.focus;
            fx.push(Effect::Host(HostRequest::Fullscreen(s.focus)));
        }
        Cmd::FocusComposer => {
            s.settings.assistant_open = true;
            leave_focus(s, fx);
            fx.push(Effect::Host(HostRequest::FocusComposer));
        }
        Cmd::NewChat => {
            stop_chat(s, fx);
            s.chat.put_away();
            s.chat.draft.clear();
            fx.extend([Effect::SaveMemory, Effect::Host(HostRequest::FocusComposer)]);
        }
        Cmd::Copy => {
            if let Some(text) = s.book.as_ref().and_then(OpenBook::selected_text) {
                fx.push(Effect::Host(HostRequest::Copy(text)));
            }
        }
        Cmd::StopAnswer => {
            stop_chat(s, fx);
            fx.push(Effect::SaveMemory);
        }
        Cmd::TranscribePage => transcribe(s, Scope::Page, fx),
        Cmd::TranscribeBook => transcribe(s, Scope::Book, fx),
        Cmd::StopTranscribing => stop_transcribing(s, fx),
        Cmd::Roadmap => {
            if s.book.is_some() {
                fx.push(Effect::Host(HostRequest::Roadmap));
            }
        }
        Cmd::SelectPage => {
            if let Some(b) = &mut s.book {
                let len = b.shown_chars(page).map_or(0, <[char]>::len);
                b.selection = (len > 0).then_some(Selection { from: (page, 0), to: (page, len), done: true });
            }
        }
        Cmd::ClearSelection => {
            if let Some(b) = &mut s.book {
                b.selection = None;
            }
        }
        Cmd::Settings => s.dialog = Some(Dialog::Settings),
        Cmd::CommandPalette => s.dialog = Some(Dialog::CommandPalette),
        Cmd::Shortcuts => s.dialog = Some(Dialog::Shortcuts),
        Cmd::CheckUpdates => match &s.upgrade.phase {
            phase if phase.busy() => {}
            Phase::Unmanaged => {
                s.notice = Some(format!("{} Newer versions are at {}", Phase::Unmanaged, crate::upgrade::RELEASES));
            }
            Phase::Ready { .. } => nudge(s, Nudge::Forgotten, fx),
            _ => {
                s.upgrade.asked = true;
                s.upgrade.phase = Phase::Checking;
                fx.push(Effect::CheckUpdate);
            }
        },
        Cmd::InstallUpdate => {
            if let Phase::Ready { version, file } = s.upgrade.phase.clone() {
                fx.push(Effect::PrepareUpdate(file.clone()));
                s.upgrade.phase = Phase::Installing { version, file };
                s.upgrade.nudge = None;
            }
        }
        Cmd::WhatsNew => s.dialog = Some(Dialog::WhatsNew(news().len())),
        Cmd::About => s.dialog = Some(Dialog::About),
        Cmd::Escape => {
            if s.dialog.take().is_some() {
            } else if let Some(b) = s.book.as_mut().filter(|b| b.edit.form.is_some() || b.edit.placing) {
                b.edit.form = None;
                b.edit.placing = false;
            } else if let Some(b) = s.book.as_mut().filter(|b| b.selection.is_some()) {
                b.selection = None;
            } else {
                leave_focus(s, fx);
            }
        }
        _ => edit_command(s, cmd, fx),
    }
}

fn edit_command(s: &mut State, cmd: Cmd, fx: &mut Vec<Effect>) {
    let Some(b) = &mut s.book else { return };
    // Keys that do nothing here should stay silent.
    let quiet = matches!(cmd, Cmd::DeleteText | Cmd::Undo | Cmd::Redo | Cmd::EditText);
    if !b.info.pdf || b.face == Face::Text {
        if !quiet {
            let why = if b.info.pdf { "Go back to the original pages to edit them." } else { "Only PDF files can be edited." };
            s.notice = Some(why.into());
        }
        return;
    }
    let color = MARK_COLORS[b.edit.color.min(MARK_COLORS.len() - 1)];
    let mark = |kind, on| Edit::Mark { kind, color, on, note: String::new() };
    match cmd {
        Cmd::ToggleEdit => {
            b.edit.bar = !b.edit.bar;
            b.edit.placing = false;
            return;
        }
        Cmd::AddText => {
            b.edit.bar = true;
            b.edit.placing = !b.edit.placing;
            b.edit.form = None;
            b.selection = None;
            return;
        }
        Cmd::RotateLeft | Cmd::RotateRight => {
            let edit = Edit::Rotate { page: b.page, clockwise: cmd == Cmd::RotateRight };
            return commit(s, edit, fx);
        }
        Cmd::Undo | Cmd::Redo => {
            if b.edit.waiting.is_some() || b.edit.form.is_some() {
                return;
            }
            let before = (b.edit.edits.clone(), b.edit.undone.clone());
            let e = &mut b.edit;
            let (from, to) = if cmd == Cmd::Undo { (&mut e.edits, &mut e.undone) } else { (&mut e.undone, &mut e.edits) };
            if let Some(last) = from.pop() {
                to.push(last);
                send_edits(b, before, fx);
            }
            return;
        }
        Cmd::SaveCopyAs => {
            let near = b.edit.copy.clone().unwrap_or_else(|| {
                let stem = b.info.path.file_stem().unwrap_or_default().to_string_lossy();
                b.info.path.with_file_name(format!("{stem} (edited).pdf"))
            });
            fx.push(Effect::PickCopy(near));
            return;
        }
        _ => {}
    }

    // The rest works on the selection.
    let on = b.selected_patches();
    if on.is_empty() {
        if !quiet {
            s.notice = Some("Select some text on the page first.".into());
        }
        return;
    }
    let one_page = b.selected_range();
    match cmd {
        Cmd::Highlight => commit(s, mark(Mark::Highlight, on), fx),
        Cmd::Underline => commit(s, mark(Mark::Underline, on), fx),
        Cmd::Strikeout => commit(s, mark(Mark::Strikeout, on), fx),
        Cmd::ClearMarks => commit(s, Edit::Unmark { on }, fx),
        Cmd::Comment => {
            b.edit.form = Some(Form {
                what: FormFor::Comment(on),
                text: String::new(),
                was: String::new(),
                look: Look::default(),
                base: None,
            });
        }
        Cmd::EditText | Cmd::DeleteText => {
            let Some((page, range)) = one_page else {
                s.notice = Some("Text can be changed on one page at a time. Select less.".into());
                return;
            };
            if cmd == Cmd::DeleteText {
                return commit(s, Edit::Retype { page, range, text: String::new(), style: Restyle::default() }, fx);
            }
            let was: String = b.texts[page].as_ref().map_or(String::new(), |t| t.chars[range.clone()].iter().collect());
            fx.push(Effect::Look(page, range.start));
            b.edit.form = Some(Form {
                what: FormFor::Passage { page, range },
                text: was.clone(),
                was,
                look: Look::default(),
                base: None,
            });
        }
        _ => {}
    }
}

fn apply_form(s: &mut State, fx: &mut Vec<Effect>) {
    let Some(b) = &mut s.book else { return };
    if b.edit.waiting.is_some() {
        return;
    }
    let Some(form) = b.edit.form.take() else { return };
    let empty = form.text.trim().is_empty();
    let color = MARK_COLORS[b.edit.color.min(MARK_COLORS.len() - 1)];
    let edit = match form.what {
        FormFor::Passage { page, range } => {
            let style = form.base.map_or(Restyle::default(), |base| Restyle::between(&base, &form.look));
            if form.text == form.was && style.is_empty() {
                return;
            }
            Edit::Retype { page, range, text: if empty { String::new() } else { form.text }, style }
        }
        FormFor::Spot { .. } | FormFor::Comment(_) if empty => return,
        FormFor::Spot { page, at } => Edit::Write { page, at, text: form.text, look: form.look },
        FormFor::Comment(on) => Edit::Mark { kind: Mark::Highlight, color, on, note: form.text.trim().to_owned() },
    };
    commit(s, edit, fx);
}

fn commit(s: &mut State, edit: Edit, fx: &mut Vec<Effect>) {
    let Some(b) = &mut s.book else { return };
    // Positions in the text count from the last change, so wait for it.
    if b.edit.waiting.is_some() {
        s.notice = Some("Still making the last change. Try again in a moment.".into());
        return;
    }
    let before = (b.edit.edits.clone(), std::mem::take(&mut b.edit.undone));
    b.edit.edits.push(edit);
    b.edit.bar = true;
    b.edit.form = None;
    send_edits(b, before, fx);
}

fn send_edits(b: &mut OpenBook, before: (Vec<Edit>, Vec<Edit>), fx: &mut Vec<Effect>) {
    b.edit.waiting = Some(before);
    b.edit.rev += 1;
    fx.push(Effect::Edit { rev: b.edit.rev, edits: b.edit.edits.clone() });
}

fn search(s: &mut State) {
    s.hits.clear();
    if let Some(b) = s.book.as_mut().filter(|_| s.query.trim().chars().count() > 1) {
        for page in 0..b.info.len() {
            s.hits.extend(hits_on(b, page, &s.query));
            if s.hits.len() >= MAX_HITS {
                s.hits.truncate(MAX_HITS);
                break;
            }
        }
    }
}

fn leave_focus(s: &mut State, fx: &mut Vec<Effect>) {
    if std::mem::take(&mut s.focus) {
        fx.push(Effect::Host(HostRequest::Fullscreen(false)));
    }
}

fn close(s: &mut State, fx: &mut Vec<Effect>) {
    stop_chat(s, fx);
    if let Some(job) = s.queue.job {
        fx.push(Effect::Cancel(job));
    }
    s.loading = None;
    if s.book.is_some() {
        // SaveMemory reads the book, so it runs before the book is dropped.
        fx.extend([Effect::SaveMemory, Effect::SaveSettings, Effect::CloseBook]);
    }
    s.queue = Queue::default();
    s.query.clear();
    s.hits.clear();
}

fn go_to(s: &mut State, page: usize) {
    if let Some(b) = &mut s.book {
        let page = page.min(b.info.len().saturating_sub(1));
        b.page = page;
        b.jump = Some(page);
    }
}

fn hits_on(b: &OpenBook, page: usize, query: &str) -> Vec<Hit> {
    let chars = match b.info.kind {
        Kind::Flow => b.info.flow.get(page).map(|f| &f.chars),
        Kind::Paged => b.texts.get(page).and_then(|t| t.as_ref()).map(|t| &t.chars),
    };
    let transcript = b.transcripts.get(&page).map(|t| t.text.chars().collect::<Vec<_>>());
    let is_scan = b.texts.get(page).and_then(|t| t.as_ref()).is_none_or(|t| t.is_scan());
    let chars = match (&transcript, chars) {
        (Some(t), _) if is_scan => t,
        (_, Some(c)) => c,
        _ => return Vec::new(),
    };
    let tidy = |r: &[char]| r.iter().map(|c| if c.is_whitespace() { ' ' } else { *c }).collect::<String>();
    doc::find(chars, query)
        .into_iter()
        .map(|r| Hit {
            page,
            before: tidy(&chars[r.start.saturating_sub(28)..r.start]),
            hit: tidy(&chars[r.clone()]),
            after: tidy(&chars[r.end..(r.end + 60).min(chars.len())]),
        })
        .collect()
}

fn by_line(s: &State) -> String {
    let name = &s.provider().name;
    s.current_model().map_or_else(|| name.clone(), |m| format!("{name} · {}", m.short()))
}

fn stop_transcribing(s: &mut State, fx: &mut Vec<Effect>) {
    if let Some(job) = s.queue.job {
        fx.push(Effect::Cancel(job));
    }
    s.queue = Queue::default();
}

fn new_job(s: &mut State) -> u64 {
    s.next_job += 1;
    s.next_job
}

fn stop_chat(s: &mut State, fx: &mut Vec<Effect>) {
    if let Some(job) = s.chat.job.take() {
        fx.push(Effect::Cancel(job));
        if let Some(m) = s.chat.messages.last_mut() {
            m.error = "Stopped".into();
        }
    }
}

/// Page text for the model, cut to what this provider can hold. The second
/// value says so when something was left out.
fn context(b: &OpenBook, which: Context, budget: usize) -> (String, bool) {
    let pages = match which {
        Context::None => return (String::new(), false),
        Context::Page => b.page..b.page + 1,
        Context::Nearby => b.page.saturating_sub(1)..(b.page + 2).min(b.info.len()),
    };
    // The page being read matters most, so it is first in line for the space.
    let mut order: Vec<usize> = pages.clone().collect();
    order.sort_by_key(|p| p.abs_diff(b.page));
    let mut left = budget;
    let mut cut = false;
    let mut parts = Vec::new();
    for page in order {
        let text = match b.info.kind {
            Kind::Flow => b.info.flow.get(page).map(|f| f.chars.iter().collect::<String>()),
            Kind::Paged => b.best_text(page),
        };
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else { continue };
        let count = text.chars().count();
        cut |= count > left;
        if left > 0 {
            parts.push((page, text.chars().take(left).collect::<String>()));
        }
        left = left.saturating_sub(count);
    }
    parts.sort_by_key(|(p, _)| *p);
    let body: Vec<String> = parts
        .into_iter()
        .map(|(p, t)| {
            let here = if p == b.page { " current=\"true\"" } else { "" };
            format!("<page number=\"{}\"{here}>\n{t}\n</page>", p + 1)
        })
        .collect();
    (body.join("\n"), cut)
}

fn ask(s: &mut State, assist: &Assist, fx: &mut Vec<Effect>) {
    stop_chat(s, fx);
    let provider = s.provider().clone();
    let selection = s.book.as_ref().and_then(OpenBook::selected_text).unwrap_or_default();
    if assist.prompt.contains("{selection}") && selection.is_empty() {
        s.notice = Some(format!("Select some text first, then choose {}.", assist.label));
        return;
    }
    let free = assist.prompt.is_empty();
    let shown = if free { std::mem::take(&mut s.chat.draft).trim().to_owned() } else { assist.label.clone() };

    let mut sent = String::new();
    let mut note = String::new();
    let mut picture = None;
    let mut question = if free { shown.clone() } else { assist.prompt.clone() };
    if let Some(b) = &s.book {
        let (text, cut) = context(b, assist.context, provider.context_chars);
        if !text.is_empty() {
            sent = format!("<document title=\"{}\">\n{text}\n</document>\n\n", b.info.title.replace('"', "'"));
        }
        let unread = b.info.kind == Kind::Paged && b.best_text(b.page).is_none();
        if assist.context != Context::None && unread && provider.vision {
            picture = Some(b.page);
            sent += &format!("The attached picture is page {}.\n\n", b.page + 1);
        }
        note = format!("Page {}", b.page + 1);
        if picture.is_some() {
            note += " · sent as a picture";
        }
        if cut {
            note += " · page text shortened to fit this model";
        }
        // Fill {selection} last: a passage may itself contain braces.
        question = question
            .replace("{title}", &b.info.title)
            .replace("{page}", &(b.page + 1).to_string())
            .replace("{language}", &s.settings.language)
            .replace("{selection}", &selection);
    }
    if free && !selection.is_empty() {
        sent += &format!("The reader has highlighted this passage:\n\n{selection}\n\n");
    }
    sent += &question;

    // A locked session stays as it is, so the question begins another one.
    if s.chat.locked {
        s.chat.put_away();
    }
    let mut turns: Vec<Turn> = Vec::new();
    for m in &s.chat.messages {
        let text = if m.role == Role::Reader { &m.sent } else { &m.text };
        if !text.trim().is_empty() {
            turns.push(Turn { from_reader: m.role == Role::Reader, text: text.clone() });
        }
    }
    turns.push(Turn { from_reader: true, text: sent.clone() });

    let job = new_job(s);
    s.chat.messages.push(Message {
        role: Role::Reader,
        text: shown,
        quote: selection,
        sent,
        note,
        error: String::new(),
    });
    s.chat.messages.push(Message {
        role: Role::Assistant,
        text: String::new(),
        quote: String::new(),
        sent: String::new(),
        note: by_line(s),
        error: String::new(),
    });
    s.chat.job = Some(job);
    s.chat.updated = s.now;
    s.settings.assistant_open = true;
    leave_focus(s, fx);
    if let Some(sel) = s.book.as_mut().and_then(|b| b.selection.as_mut()) {
        sel.done = false;
    }
    let request =
        Request {
            model: s.model(),
            effort: s.effort(),
            provider,
            system: s.tables.assists.system.clone(),
            turns,
            images: Vec::new(),
        };
    fx.extend([Effect::SaveMemory, Effect::Ask { job, request, page_image: picture }]);
}

fn transcribe(s: &mut State, scope: Scope, fx: &mut Vec<Effect>) {
    if s.queue.job.is_some() {
        return;
    }
    if !s.provider().vision {
        s.notice = Some(format!("{} cannot read pictures of pages. Choose another model.", s.provider().name));
        return;
    }
    let Some(b) = s.book.as_ref().filter(|b| b.info.kind == Kind::Paged) else { return };
    let pages: Vec<usize> = match scope {
        Scope::Page => vec![b.page],
        Scope::Book => (0..b.info.len()).filter(|p| !b.transcripts.contains_key(p)).collect(),
    };
    s.queue = Queue { job: None, done: 0, total: pages.len(), pages };
    next_transcript(s, fx);
}

fn next_transcript(s: &mut State, fx: &mut Vec<Effect>) {
    if s.queue.pages.is_empty() {
        if s.queue.total > 1 {
            s.notice = Some(format!("Transcribed {} pages.", s.queue.done));
        }
        s.queue = Queue::default();
        return;
    }
    let page = s.queue.pages.remove(0);
    let job = new_job(s);
    s.queue.job = Some(job);
    let request = Request {
        provider: s.provider().clone(),
        model: s.model(),
        effort: s.effort(),
        system: s.tables.assists.transcribe_system.clone(),
        turns: vec![Turn { from_reader: true, text: s.tables.assists.transcribe_prompt.clone() }],
        images: Vec::new(),
    };
    fx.push(Effect::Transcribe { job, page, request });
}

/// The whole book as Markdown, and how many pages had nothing to give.
pub fn whole_text(b: &OpenBook) -> (String, usize) {
    if b.info.kind == Kind::Flow {
        let all: Vec<String> = b.info.flow.iter().map(|f| f.chars.iter().collect()).collect();
        return (all.join("\n\n"), 0);
    }
    let mut out = format!("# {}\n", b.info.title);
    let mut missing = 0;
    for page in 0..b.info.len() {
        match b.best_text(page) {
            Some(t) => out += &format!("\n<!-- page {} -->\n\n{t}\n", page + 1),
            None => {
                missing += 1;
                out += &format!("\n<!-- page {}: no text yet -->\n", page + 1);
            }
        }
    }
    if missing == b.info.len() { (String::new(), missing) } else { (out, missing) }
}

fn export(s: &mut State, fx: &mut Vec<Effect>) {
    if let Some(b) = &s.book {
        let (text, missing) = whole_text(b);
        if text.is_empty() {
            s.notice = Some("There is no text to export yet. Transcribe some pages first.".into());
        } else {
            if missing > 0 {
                s.notice = Some(format!("{missing} pages have no text yet and are marked in the file."));
            }
            let name: String =
                b.info.title.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(80).collect();
            fx.push(Effect::Export { name: format!("{name}.md"), text });
        }
    }
}

fn prefer(s: &mut State, choice: Preference, fx: &mut Vec<Effect>) {
    let set = &mut s.settings;
    match choice {
        Preference::Mode(mode) => {
            if set.mode == Mode::Room && mode != Mode::Room {
                // Those belonged to the room, not to the reader.
                (set.warmth, set.dim) = (0.0, 0.0);
            }
            set.mode = mode;
        }
        Preference::LightTheme(id) => set.light_theme = id,
        Preference::DarkTheme(id) => set.dark_theme = id,
        Preference::Accent(c) => set.accent = c,
        Preference::TextColor(c) => set.text_color = c,
        Preference::BookColor(c) => set.book_color = c,
        Preference::Background(c) => set.background = c,
        Preference::KeepBookColors(on) => set.keep_book_colors = on,
        Preference::UiFont(name) => set.ui_font = name,
        Preference::UiFontSize(v) => set.ui_font_size = v.clamp(11.0, 20.0),
        Preference::BookFont(name) => set.book_font = name,
        Preference::LineHeight(v) => set.line_height = v.clamp(1.2, 2.2),
        Preference::RestoreLast(on) => set.restore_last = on,
        Preference::PageFlip(on) => set.page_flip = on,
        Preference::BookmarkSize(k) => set.bookmark_size = k.clamp(0.6, 2.0),
        Preference::AutoUpdate(on) => set.auto_update = on,
        Preference::DevelopmentBuilds(on) => {
            set.development_builds = on;
            match s.upgrade.phase {
                Phase::Unmanaged | Phase::Installing { .. } => {}
                Phase::Checking | Phase::Downloading { .. } => s.upgrade.stale = true,
                // Also forgets a version of the other kind that was ready.
                _ => {
                    s.upgrade.nudge = None;
                    s.upgrade.phase = Phase::Checking;
                    fx.push(Effect::CheckUpdate);
                }
            }
        }
        Preference::Loading(how) => set.loading = how,
    }
    settle_theme(s, fx);
}

/// Say in the corner, for a minute, that a version is ready.
fn nudge(s: &mut State, nudge: Nudge, fx: &mut Vec<Effect>) {
    s.upgrade.nudge = Some(nudge);
    fx.push(Effect::NudgeTimeout);
}

/// Work out which theme is in use from what should decide it.
fn settle_theme(s: &mut State, fx: &mut Vec<Effect>) {
    let set = &mut s.settings;
    let dark = match set.mode {
        Mode::System => s.system_dark,
        Mode::Light => false,
        Mode::Dark => true,
        Mode::Room => {
            let level = s.tables.light.row.iter().find(|l| Some(&l.id) == s.light.level.as_ref()).cloned();
            if let Some(level) = level {
                apply_level(s, &level, fx);
            }
            return;
        }
    };
    set.theme = if dark { set.dark_theme.clone() } else { set.light_theme.clone() };
}

/// A slider was moved by hand, so the room no longer decides. Keep the look.
fn leave_room(s: &mut State) {
    if s.settings.mode == Mode::Room {
        let (id, dark) = (s.settings.theme.clone(), s.theme().dark);
        let set = &mut s.settings;
        set.mode = if dark { Mode::Dark } else { Mode::Light };
        *(if dark { &mut set.dark_theme } else { &mut set.light_theme }) = id;
    }
}

fn apply_level(s: &mut State, level: &crate::data::LightLevel, fx: &mut Vec<Effect>) {
    s.settings.theme = level.theme.clone();
    s.settings.dim = level.dim;
    s.settings.warmth = level.warmth;
    if s.settings.backlight && s.light.backlight_before.is_some() {
        fx.push(Effect::SetBacklight(level.backlight));
    }
}
