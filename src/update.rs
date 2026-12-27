//! All behaviour: `update` takes the state and one action, changes the state
//! and lists the effects to run. It never touches files, the network or the
//! screen, which is what makes it testable.

use std::sync::Arc;

use crate::{
    action::{Action, Cmd, Effect, HostRequest, Preference, Scope},
    ai::{AiEvent, Request, Turn},
    data::{Assist, Context},
    doc::{self, Kind},
    light,
    state::{
        Chat, Dialog, Face, Hit, Message, Mode, OpenBook, Queue, Recent, Role, Selection, Settings, State, Tab, Transcript, Zoom,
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
                        flow: Default::default(),
                        page,
                        jump: Some(page),
                        zoom: Zoom::Width,
                        scale: 1.0,
                        face: Face::Pages,
                        selection: None,
                        transcripts,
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
        Action::Select(sel) => {
            if let Some(b) = &mut s.book {
                b.selection = sel;
            }
        }
        Action::Search(query) => {
            s.query = query;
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
        Action::ShowTab(tab) => {
            s.tab = tab;
            s.settings.sidebar_open = true;
        }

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
                ..Settings::default()
            };
            if let Some(before) = s.light.backlight_before.take() {
                fx.push(Effect::SetBacklight(before));
            }
            settle_theme(s, &mut fx);
            fx.push(Effect::SaveSettings);
        }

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
        Cmd::NextPage => go_to(s, page + 1),
        Cmd::PrevPage => go_to(s, page.saturating_sub(1)),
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
        Cmd::About => s.dialog = Some(Dialog::About),
        Cmd::Escape => {
            if s.dialog.take().is_some() {
            } else if s.book.as_ref().is_some_and(|b| b.selection.is_some()) {
                s.book.as_mut().unwrap().selection = None;
            } else {
                leave_focus(s, fx);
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
    let model = s.model();
    if model.is_empty() { s.provider().name.clone() } else { format!("{} · {model}", s.provider().name) }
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
        Request { model: s.model(), provider, system: s.tables.assists.system.clone(), turns, images: Vec::new() };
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
        Preference::Loading(how) => set.loading = how,
    }
    settle_theme(s, fx);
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
