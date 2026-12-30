//! What the app does, tested without a window, files or a network.

use std::sync::Arc;

use txtpromto::{
    action::{Action, Cmd, Effect, HostRequest, Preference, Scope},
    ai::{AiEvent, Model, Status},
    color::Rgb,
    command,
    data::{Tables, Transport},
    doc::{
        Book, Kind, PageText,
        edit::{Edit as PdfEdit, Family, Look, Restyle},
        engine::Edited,
        flow,
    },
    menu::{Edit, Entry, Run, menus},
    news::{News, news},
    light::{Reading, Source, clock_lux},
    state::{BookMemory, Dialog, Face, Loading, Mode, Nudge, Phase, Selection, Settings, State},
    ui::keys::keystroke,
    update::{update, whole_text},
};

fn page(text: &str) -> PageText {
    let chars: Vec<char> = text.chars().collect();
    let boxes = (0..chars.len()).map(|i| [i as f32 * 5.0, 10.0, i as f32 * 5.0 + 5.0, 20.0]).collect();
    PageText { chars, boxes, notes: vec![] }
}

fn state() -> State {
    State::new(Tables::builtin(), Settings::default())
}

fn with_book(pages: &[&str]) -> State {
    let mut s = state();
    let book = Book {
        path: "/x/tides.pdf".into(),
        key: "k".into(),
        title: "Tides".into(),
        kind: Kind::Paged,
        pdf: true,
        sizes: vec![[400.0, 600.0]; pages.len()],
        flow: vec![],
        outline: vec![],
    };
    update(&mut s, Action::OpenPath("/x/tides.pdf".into()));
    update(&mut s, Action::Opened("/x/tides.pdf".into(), Ok((Box::new(book), BookMemory::default()))));
    for (i, t) in pages.iter().enumerate() {
        update(&mut s, Action::PageText("k".into(), i, page(t)));
    }
    s
}

const A: &str = "The moon pulls the water toward it all day long.";
const B: &str = "Neap tides are smaller than spring tides, every time.";
const C: &str = "The far side of the Earth bulges as well as the near.";

fn choose(s: &mut State, page: usize, from: usize, to: usize) {
    let sel = Selection { from: (page, from), to: (page, to), done: true };
    update(s, Action::Select(Some(sel)));
}

fn the_ask(fx: Vec<Effect>) -> (u64, txtpromto::ai::Request, Option<usize>) {
    fx.into_iter()
        .find_map(|e| match e {
            Effect::Ask { job, request, page_image } => Some((job, request, page_image)),
            _ => None,
        })
        .expect("a question was sent")
}

#[test]
fn built_in_tables_are_sound() {
    let t = Tables::builtin();
    for k in t.keys.keys().chain(t.assists.row.iter().map(|a| &a.key).filter(|k| !k.is_empty())) {
        assert!(keystroke(k).is_some(), "shortcut {k}");
    }
    for l in &t.light.row {
        assert!(t.themes.iter().any(|x| x.id == l.theme), "{} names a missing theme", l.id);
    }
    assert!(t.light.row.windows(2).all(|w| w[0].max_lux < w[1].max_lux));
    assert!(t.assist("ask").is_some());
}

#[test]
fn user_tables_change_and_add_rows_and_typos_are_reported() {
    let dir = std::env::temp_dir().join(format!("txtpromto-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("providers.toml"),
        "[[row]]\nid='ollama'\nbase_url='http://box:1/v1'\n[[row]]\nid='mine'\nname='Mine'\ntransport='openai-http'\nbase_url='http://x/v1'\n",
    )
    .unwrap();
    std::fs::write(dir.join("themes.toml"), "[[row]\nbroken").unwrap();
    let (t, problems) = Tables::load_from(Some(dir.clone()));
    std::fs::remove_dir_all(dir).ok();
    assert_eq!(t.provider("ollama").base_url, "http://box:1/v1");
    assert_eq!(t.provider("ollama").name, "Ollama", "other fields stay");
    assert_eq!(t.provider("mine").transport, Transport::OpenaiHttp);
    assert_eq!(t.themes.len(), 4, "the built-in themes survive a broken file");
    assert!(problems.len() == 1 && problems[0].contains("themes.toml"), "{problems:?}");
}

#[test]
fn explaining_a_selection_sends_it_with_the_pages_around() {
    let mut s = with_book(&[A, B, C]);
    update(&mut s, Action::GoTo(1));
    choose(&mut s, 1, 0, 10);
    let (_, req, image) = the_ask(update(&mut s, Action::Assist("explain".into())));
    let sent = &req.turns.last().unwrap().text;
    for part in ["Neap tides\n", A, B, C, "current=\"true\"", "title=\"Tides\""] {
        assert!(format!("{sent}\n").contains(part), "missing {part:?} in {sent}");
    }
    assert_eq!(image, None);
    assert_eq!(s.chat.messages[0].quote, "Neap tides");
    assert_eq!(s.chat.messages[0].text, "Explain");
}

#[test]
fn a_scanned_page_is_sent_as_a_picture() {
    let mut s = with_book(&[""]);
    update(&mut s, Action::Draft("What is this?".into()));
    let (_, _, image) = the_ask(update(&mut s, Action::Ask));
    assert_eq!(image, Some(0));
    assert!(s.chat.messages[0].note.contains("picture"));
}

#[test]
fn small_models_get_less_and_the_reader_is_told() {
    let long = "tide ".repeat(4000);
    let mut s = with_book(&[&long]);
    update(&mut s, Action::SetProvider("ollama".into()));
    update(&mut s, Action::Draft("Why?".into()));
    let (_, req, _) = the_ask(update(&mut s, Action::Ask));
    assert!(req.turns[0].text.chars().count() < 9_500);
    assert!(s.chat.messages[0].note.contains("shortened"));
}

#[test]
fn braces_in_a_passage_are_left_alone() {
    let mut s = with_book(&["Write {page} and {title} here, in twenty letters."]);
    choose(&mut s, 0, 0, 24);
    let (_, req, _) = the_ask(update(&mut s, Action::Assist("define".into())));
    assert!(req.turns[0].text.ends_with("Write {page} and {title}"), "{}", req.turns[0].text);
}

#[test]
fn answers_stream_in_and_late_ones_are_ignored() {
    let mut s = with_book(&[A]);
    update(&mut s, Action::Draft("One?".into()));
    let (first, ..) = the_ask(update(&mut s, Action::Ask));
    update(&mut s, Action::Ai(first, AiEvent::Text("Half".into())));
    let fx = update(&mut s, Action::StopAi);
    assert!(fx.iter().any(|e| matches!(e, Effect::Cancel(j) if *j == first)));
    assert_eq!(s.chat.messages[1].error, "Stopped");

    update(&mut s, Action::Draft("Two?".into()));
    let (second, req, _) = the_ask(update(&mut s, Action::Ask));
    assert_eq!(req.turns.len(), 3, "the earlier exchange is part of the question");
    update(&mut s, Action::Ai(first, AiEvent::Text("LATE".into())));
    update(&mut s, Action::Ai(second, AiEvent::Text("Yes".into())));
    update(&mut s, Action::Ai(second, AiEvent::Done));
    assert_eq!(s.chat.messages[3].text, "Yes");
    assert_eq!(s.chat.job, None);
}

#[test]
fn an_answer_for_a_closed_book_goes_nowhere() {
    let mut s = with_book(&[A]);
    update(&mut s, Action::Draft("One?".into()));
    let (job, ..) = the_ask(update(&mut s, Action::Ask));
    let fx = update(&mut s, Action::Cmd(Cmd::CloseBook));
    assert!(fx.iter().any(|e| matches!(e, Effect::Cancel(j) if *j == job)));
    let order: Vec<_> = fx.iter().map(|e| format!("{e:?}")).collect();
    let at = |n: &str| order.iter().position(|o| o == n).unwrap();
    assert!(at("SaveMemory") < at("CloseBook"), "notes are saved before the book goes");
}

fn exchange(s: &mut State, question: &str) -> txtpromto::ai::Request {
    update(s, Action::Draft(question.into()));
    let (job, req, _) = the_ask(update(s, Action::Ask));
    update(s, Action::Ai(job, AiEvent::Text(format!("About {question}"))));
    update(s, Action::Ai(job, AiEvent::Done));
    req
}

/// Close the book and open it again, through the file format.
fn reopen(s: &State) -> State {
    let b = s.book.as_ref().unwrap();
    let saved = serde_json::to_string(&b.memory(&s.chat)).unwrap();
    let mut new = state();
    update(&mut new, Action::OpenPath("/x/tides.pdf".into()));
    let memory = serde_json::from_str(&saved).unwrap();
    update(&mut new, Action::Opened("/x/tides.pdf".into(), Ok((Box::new(b.info.clone()), memory))));
    new
}

#[test]
fn past_sessions_are_kept_and_can_be_continued() {
    let mut s = with_book(&[A]);
    exchange(&mut s, "One?");
    let fx = update(&mut s, Action::Cmd(Cmd::NewChat));
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveMemory)));
    assert!(s.chat.messages.is_empty());
    update(&mut s, Action::Cmd(Cmd::NewChat));
    assert_eq!(s.chat.past.len(), 1, "an empty session is not worth keeping");
    exchange(&mut s, "Two?");

    let mut s = reopen(&s);
    assert_eq!(s.chat.messages[0].text, "Two?", "the open session is still open");
    update(&mut s, Action::OpenSession(0));
    assert_eq!(s.chat.messages[0].text, "One?");
    assert_eq!(s.chat.past[0].messages[0].text, "Two?");
    let req = exchange(&mut s, "More?");
    assert_eq!(req.turns.len(), 3, "the model sees the session it continues");
    update(&mut s, Action::OpenSession(9));
    assert_eq!(s.chat.messages.len(), 4);
}

#[test]
fn a_locked_session_is_not_changed_or_deleted() {
    let mut s = with_book(&[A]);
    exchange(&mut s, "One?");
    update(&mut s, Action::LockSession(true));
    let mut s = reopen(&s);
    assert!(s.chat.locked);
    let req = exchange(&mut s, "Two?");
    assert_eq!(req.turns.len(), 1, "the question began a new session");
    assert!(!s.chat.locked && s.chat.past[0].locked);
    assert_eq!(s.chat.past[0].messages.len(), 2);
    update(&mut s, Action::DeleteSession(0));
    assert_eq!(s.chat.past.len(), 1);

    update(&mut s, Action::OpenSession(0));
    update(&mut s, Action::LockSession(false));
    update(&mut s, Action::DeleteSession(0));
    assert!(s.chat.past.is_empty());
    assert_eq!(s.chat.messages[0].text, "One?");
}

#[test]
fn leaving_a_session_stops_its_answer_and_keeps_what_came() {
    let mut s = with_book(&[A]);
    exchange(&mut s, "One?");
    update(&mut s, Action::Cmd(Cmd::NewChat));
    update(&mut s, Action::Draft("Two?".into()));
    let fx = update(&mut s, Action::Ask);
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveMemory)), "a question is saved before its answer");
    let (job, ..) = the_ask(fx);
    assert_eq!(reopen(&s).chat.messages[1].error, "Stopped");
    update(&mut s, Action::Ai(job, AiEvent::Text("Half".into())));
    let fx = update(&mut s, Action::OpenSession(0));
    assert!(fx.iter().any(|e| matches!(e, Effect::Cancel(j) if *j == job)));
    update(&mut s, Action::Ai(job, AiEvent::Text("LATE".into())));
    assert_eq!(s.chat.messages[1].text, "About One?");
    assert_eq!(s.chat.past[0].messages[1].text, "Half");
}

#[test]
fn books_saved_before_sessions_still_open() {
    let old = r#"{"page":0,"transcripts":{},"messages":[{"role":"Reader","text":"Hi"},{"role":"Assistant","text":"Yes"}]}"#;
    let m: BookMemory = serde_json::from_str(old).unwrap();
    assert!(m.messages.len() == 2 && m.past.is_empty() && !m.locked);
}

#[test]
fn transcribing_a_book_skips_done_pages_and_stops_on_error() {
    let mut s = with_book(&["", "", ""]);
    let next = |fx: Vec<Effect>| {
        fx.into_iter().find_map(|e| if let Effect::Transcribe { job, page, .. } = e { Some((job, page)) } else { None })
    };
    let (job, page) = next(update(&mut s, Action::Transcribe(Scope::Page))).unwrap();
    assert_eq!(page, 0);
    assert!(next(update(&mut s, Action::Transcribe(Scope::Book))).is_none(), "one run at a time");
    update(&mut s, Action::Transcript(job, 0, Ok("# One".into())));

    let (job, page) = next(update(&mut s, Action::Transcribe(Scope::Book))).unwrap();
    assert_eq!(page, 1);
    let (job, page) = next(update(&mut s, Action::Transcript(job, 1, Ok("Two".into())))).unwrap();
    assert_eq!(page, 2);
    assert!(next(update(&mut s, Action::Transcript(job, 2, Err("no".into())))).is_none());
    assert!(s.notice.as_ref().unwrap().contains("page 3"));
    assert_eq!(s.queue.job, None);

    let (text, missing) = whole_text(s.book.as_ref().unwrap());
    assert!(text.contains("# One") && text.contains("Two") && missing == 1);
}

#[test]
fn search_finds_transcribed_scans_and_pages_read_later() {
    let mut s = with_book(&["", B]);
    let fx = update(&mut s, Action::Transcribe(Scope::Page));
    let Some(Effect::Transcribe { job, .. }) = fx.into_iter().next() else { panic!() };
    update(&mut s, Action::Transcript(job, 0, Ok("Spring tides here".into())));
    update(&mut s, Action::Search("spring tides".into()));
    assert_eq!(s.hits.iter().map(|h| h.page).collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn text_face_selection_uses_the_text_on_screen() {
    let mut s = with_book(&["Two words\nand two more words, long enough."]);
    update(&mut s, Action::Cmd(Cmd::ToggleText));
    let b = s.book.as_mut().unwrap();
    assert_eq!(b.face, Face::Text);
    b.flow_page(0).unwrap();
    choose(&mut s, 0, 0, 13);
    assert_eq!(s.book.as_ref().unwrap().selected_text().unwrap(), "Two words and");
}

#[test]
fn light_follows_the_room_without_flicker() {
    let mut s = state();
    prefer(&mut s, Preference::Mode(Mode::Room));
    let sensor = |lux| Action::Light(Reading { lux, source: Source::Sensor });
    update(&mut s, sensor(1.0));
    assert_eq!(s.settings.theme, "midnight");
    for _ in 0..20 {
        update(&mut s, sensor(5000.0));
    }
    assert_eq!(s.settings.theme, "daylight");
    // Just below the 600 lux boundary is not enough to switch back.
    for _ in 0..20 {
        update(&mut s, sensor(560.0));
    }
    assert_eq!(s.settings.theme, "daylight");
    for _ in 0..20 {
        update(&mut s, sensor(400.0));
    }
    assert_eq!(s.settings.theme, "paper");

    update(&mut s, Action::SetTheme("midnight".into()));
    for _ in 0..20 {
        update(&mut s, sensor(5000.0));
    }
    assert_eq!(s.settings.theme, "midnight", "a choice by hand wins");
}

#[test]
fn the_clock_blends_between_rows() {
    let t = Tables::builtin();
    assert_eq!(clock_lux(&t.light.clock, 0.0), 5.0);
    assert_eq!(clock_lux(&t.light.clock, 7.0), 155.0);
    assert_eq!(clock_lux(&t.light.clock, 23.99).round(), 5.0);
}

#[test]
fn screen_brightness_is_left_alone_unless_asked_and_is_put_back() {
    let mut s = state();
    prefer(&mut s, Preference::Mode(Mode::Room));
    let touches = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::SetBacklight(_)));
    assert!(!touches(&update(&mut s, Action::Light(Reading { lux: 1.0, source: Source::Clock }))));
    update(&mut s, Action::SetBacklight(true));
    assert!(touches(&update(&mut s, Action::BacklightWas(Ok(0.8)))));
    let fx = update(&mut s, Action::SetBacklight(false));
    assert!(fx.iter().any(|e| matches!(e, Effect::SetBacklight(v) if *v == 0.8)));
}

#[test]
fn going_past_either_end_stays_in_the_book() {
    let mut s = with_book(&[A, B]);
    for cmd in [Cmd::PrevPage, Cmd::LastPage, Cmd::NextPage, Cmd::NextPage] {
        update(&mut s, Action::Cmd(cmd));
        assert!(s.book.as_ref().unwrap().page < 2);
    }
    assert_eq!(s.book.as_ref().unwrap().page, 1);
}

#[test]
fn two_pages_turn_together_while_there_is_room() {
    let mut s = with_book(&[A, B, A, B, A]);
    let go = |s: &mut State, cmd| {
        update(s, Action::Cmd(cmd));
        s.book.as_ref().unwrap().page
    };
    let fx = update(&mut s, Action::Cmd(Cmd::TwoPages));
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveSettings)) && Cmd::TwoPages.checked(&s));
    assert_eq!(s.notice, None);
    let there: Vec<_> = [Cmd::NextPage; 3].map(|c| go(&mut s, c)).into();
    assert_eq!(there, [2, 4, 4]);
    assert!(!Cmd::NextPage.enabled(&s));
    update(&mut s, Action::PageSeen(3));
    assert_eq!(go(&mut s, Cmd::PrevPage), 0, "from the right page to the pair before");
    update(&mut s, Action::PageSeen(1));
    assert!(!Cmd::PrevPage.enabled(&s), "the first pair has none before it");

    // One page is all that fits, so it turns one at a time, and says why.
    update(&mut s, Action::RoomForTwo(false));
    assert_eq!(go(&mut s, Cmd::NextPage), 2);
    update(&mut s, Action::Cmd(Cmd::TwoPages));
    assert_eq!(s.notice, None);
    update(&mut s, Action::Cmd(Cmd::TwoPages));
    assert!(s.notice.as_ref().unwrap().contains("more room"));

    // Clean text is one page at a time too.
    update(&mut s, Action::RoomForTwo(true));
    update(&mut s, Action::Cmd(Cmd::ToggleText));
    assert_eq!(go(&mut s, Cmd::NextPage), 3);
    assert!(!Cmd::TwoPages.enabled(&s));
}

#[test]
fn unfence_only_removes_a_fence_around_everything() {
    use txtpromto::runtime::unfence;
    assert_eq!(unfence("```markdown\n# Hi\n```"), "# Hi");
    assert_eq!(unfence("```\na\n```\ntext\n```\nb\n```"), "```\na\n```\ntext\n```\nb\n```");
}

#[test]
fn empty_flow_pages_are_harmless() {
    let mut s = state();
    let book = Book {
        path: "/x/e.md".into(),
        key: "e".into(),
        title: "e".into(),
        kind: Kind::Flow,
        pdf: false,
        sizes: vec![],
        flow: vec![Arc::new(flow::from_markdown(""))],
        outline: vec![],
    };
    update(&mut s, Action::OpenPath("/x/e.md".into()));
    update(&mut s, Action::Opened("/x/e.md".into(), Ok((Box::new(book), BookMemory { page: 99, ..Default::default() }))));
    update(&mut s, Action::Assist("summary".into()));
    update(&mut s, Action::ExportText);
    assert_eq!(s.book.as_ref().unwrap().page, 0);
}

fn prefer(s: &mut State, p: Preference) -> Vec<Effect> {
    update(s, Action::Prefer(p))
}

#[test]
fn the_app_starts_in_arial_and_follows_the_desktop() {
    let mut s = state();
    assert_eq!((s.settings.ui_font.as_str(), s.settings.book_font.as_str()), ("Arial", "Arial"));
    assert_eq!(s.settings.mode, Mode::System);
    update(&mut s, Action::SystemDark(true));
    assert!(s.theme().dark);
    update(&mut s, Action::SystemDark(false));
    assert!(!s.theme().dark);

    // A theme for the half in use changes that half, and following goes on.
    update(&mut s, Action::SetTheme("paper".into()));
    assert_eq!((s.settings.mode, s.settings.theme.as_str()), (Mode::System, "paper"));
    update(&mut s, Action::SystemDark(true));
    assert_eq!(s.settings.theme, "dusk");

    prefer(&mut s, Preference::Mode(Mode::Light));
    update(&mut s, Action::SystemDark(true));
    assert_eq!(s.settings.theme, "paper", "light stays light");
    // A dark theme cannot be part of light mode.
    update(&mut s, Action::SetTheme("midnight".into()));
    assert_eq!((s.settings.mode, s.settings.theme.as_str()), (Mode::Dark, "midnight"));
}

#[test]
fn the_background_never_changes_the_book() {
    let mut s = with_book(&[A]);
    let book = |s: &State| (s.theme().paper, s.theme().ink);
    let before = book(&s);
    let chosen = Rgb(0x20, 0x40, 0x60);
    prefer(&mut s, Preference::Background(Some(chosen)));
    assert_eq!(s.backdrop().bg, chosen);
    assert_eq!(book(&s), before);
    assert!(s.backdrop().text.contrast(chosen) >= 4.5, "words on it can be read");

    // With its own colours kept, nothing else reaches the book either.
    prefer(&mut s, Preference::KeepBookColors(true));
    let own = book(&s);
    assert_eq!(own.0, Rgb::WHITE);
    update(&mut s, Action::SetTheme("midnight".into()));
    update(&mut s, Action::SetWarmth(1.0));
    update(&mut s, Action::SetDim(0.7));
    assert_eq!(book(&s), own);
    assert_eq!(s.veil(), (0.0, 0.0), "nothing is laid over the page");
    assert_ne!(s.theme().panel, s.tables.theme("midnight").panel, "the app still warms and dims");
}

#[test]
fn settings_survive_a_round_trip_and_an_older_file() {
    let mut s = state();
    prefer(&mut s, Preference::Accent(Some(Rgb(1, 2, 3))));
    prefer(&mut s, Preference::UiFontSize(99.0));
    let json = serde_json::to_string(&s.settings).unwrap();
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!((back.accent, back.ui_font_size), (Some(Rgb(1, 2, 3)), 20.0));
    let before_the_fox: Settings = serde_json::from_str(r#"{"loading":"butterflies","font_size":21.0}"#).unwrap();
    assert_eq!((before_the_fox.loading, before_the_fox.font_size), (Loading::Fox, 21.0));
    let old: Settings = serde_json::from_str(r#"{"theme":"dusk","auto_light":true,"font_size":21.0}"#).unwrap();
    assert_eq!((old.font_size, old.ui_font.as_str()), (21.0, "Arial"));
}

#[test]
fn a_reset_keeps_what_was_read() {
    let mut s = with_book(&[A]);
    prefer(&mut s, Preference::BookFont("Inter".into()));
    prefer(&mut s, Preference::Mode(Mode::Dark));
    update(&mut s, Action::ResetSettings);
    assert_eq!((s.settings.book_font.as_str(), s.settings.mode), ("Arial", Mode::System));
    assert_eq!(s.settings.recent.len(), 1);
}

fn item<'a>(s: &'a [txtpromto::menu::Menu], menu: &str, label: &str) -> (&'a Run, bool, bool) {
    let menu = s.iter().find(|m| m.label == menu).unwrap_or_else(|| panic!("no menu {menu}"));
    let found = menu.items.iter().find_map(|e| match e {
        Entry::Item { label: l, run, enabled, checked } if l == label => Some((run, *enabled, *checked)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no {label} in {}: {:?}", menu.label, menu.items))
}

#[test]
fn menus_say_what_can_be_done_now() {
    let s = state();
    let bar = menus(&s, false);
    let titles: Vec<_> = bar.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(titles, ["File", "Edit", "Selection", "PDF", "View", "Go", "Assistant", "Help"]);
    assert!(item(&bar, "File", "Open File…").1);
    assert!(!item(&bar, "File", "Close Book").1, "there is no book to close");
    assert!(!item(&bar, "Edit", "Paste").1, "there is no text box");

    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 8);
    let bar = menus(&s, false);
    assert!(item(&bar, "File", "Close Book").1);
    assert_eq!(item(&bar, "Edit", "Copy"), (&Run::Cmd(Cmd::Copy), true, false));
    assert!(item(&bar, "Selection", "Explain").1);
    assert!(item(&bar, "Go", "Next Page").1 && !item(&bar, "Go", "Previous Page").1);
    assert!(item(&bar, "View", "Assistant Panel").2, "ticked while it shows");
    // In a text box the same entry edits that box.
    assert_eq!(item(&menus(&s, true), "Edit", "Copy").0, &Run::Edit(Edit::Copy));
}

#[test]
fn every_menu_item_in_the_table_leads_somewhere() {
    let mut s = with_book(&[A]);
    let known = ["-", "undo", "redo", "cut", "paste", "select-all"];
    for row in s.tables.menus.clone() {
        for name in row.items {
            let ok = known.contains(&name.as_str()) || name.starts_with('@') || txtpromto::menu::named(&name).is_some();
            assert!(ok, "{name} in {} is not a command", row.id);
            s.tables.menus = vec![txtpromto::data::MenuRow { id: "x".into(), label: "X".into(), items: vec![name.clone()] }];
            assert!(name == "-" || !menus(&s, false)[0].items.is_empty(), "{name} shows nothing");
        }
    }
}

#[test]
fn dialogs_open_and_escape_closes_the_nearest_thing_first() {
    let mut s = with_book(&[A]);
    choose(&mut s, 0, 0, 5);
    for (cmd, dialog) in
        [(Cmd::Settings, Dialog::Settings), (Cmd::CommandPalette, Dialog::CommandPalette), (Cmd::About, Dialog::About)]
    {
        update(&mut s, Action::Cmd(cmd));
        assert_eq!(s.dialog, Some(dialog));
    }
    update(&mut s, Action::Cmd(Cmd::Escape));
    assert!(s.dialog.is_none() && s.book.as_ref().unwrap().selection.is_some());
    update(&mut s, Action::Cmd(Cmd::Escape));
    assert!(s.book.as_ref().unwrap().selection.is_none());
}

#[test]
fn select_all_takes_the_page() {
    let mut s = with_book(&[A, B]);
    update(&mut s, Action::Cmd(Cmd::SelectPage));
    let fx = update(&mut s, Action::Cmd(Cmd::Copy));
    assert!(matches!(&fx[..], [Effect::Host(HostRequest::Copy(t))] if t == A), "{fx:?}");
}

#[test]
fn hints_name_the_shortcut_as_people_write_it() {
    let t = Tables::builtin();
    assert_eq!(command::hint(&t, Cmd::Open), "Open File (Ctrl+O)");
    assert_eq!(command::pretty_keys("ctrl++"), "Ctrl++");
    assert_eq!(keystroke("ctrl+arrowright").as_deref(), Some("secondary-right"));
    assert_eq!(keystroke("hyper+x"), None);
}

/// The app has to stay usable without its interface: tested, scripted, or
/// drawn by something else. Only `ui`, `app` and `main` may name a toolkit.
#[test]
fn nothing_below_the_interface_knows_a_toolkit() {
    fn look(dir: &std::path::Path, bad: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            if path.is_dir() && name != "ui" {
                look(&path, bad);
            } else if name.ends_with(".rs") && !["app.rs", "main.rs"].contains(&name.as_str()) {
                let code = std::fs::read_to_string(&path).unwrap();
                if ["gpui", "promto_kit", "crate::ui", "crate::app"].iter().any(|w| code.contains(w)) {
                    bad.push(path.display().to_string());
                }
            }
        }
    }
    let mut bad = Vec::new();
    look(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
    assert!(bad.is_empty(), "{bad:?}");
}

// Editing a PDF

fn edits_sent(fx: &[Effect]) -> Option<(u64, usize)> {
    fx.iter().find_map(|e| match e {
        Effect::Edit { rev, edits } => Some((*rev, edits.len())),
        _ => None,
    })
}

fn edited(s: &mut State, rev: u64, text: &str) {
    let done = Edited { sizes: vec![[400.0, 600.0]; 2], texts: vec![(0, page(text))], remark: None };
    update(s, Action::Edited("k".into(), rev, Ok(Box::new(done))));
}

#[test]
fn an_edit_can_be_undone_and_redone() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 8);
    let fx = update(&mut s, Action::Cmd(Cmd::Highlight));
    assert_eq!(edits_sent(&fx), Some((1, 1)));
    // Until the page has been read again, positions in it are not certain.
    choose(&mut s, 0, 0, 8);
    assert_eq!(edits_sent(&update(&mut s, Action::Cmd(Cmd::Underline))), None);
    assert!(s.notice.take().unwrap().contains("last change"));
    edited(&mut s, 1, A);
    assert_eq!(s.book.as_ref().unwrap().selection, None);

    assert!(Cmd::Undo.enabled(&s) && !Cmd::Redo.enabled(&s));
    assert_eq!(edits_sent(&update(&mut s, Action::Cmd(Cmd::Undo))), Some((2, 0)));
    edited(&mut s, 2, A);
    assert!(!Cmd::Undo.enabled(&s) && Cmd::Redo.enabled(&s));
    assert_eq!(edits_sent(&update(&mut s, Action::Cmd(Cmd::Redo))), Some((3, 1)));
    // An answer to an older request changes nothing.
    edited(&mut s, 2, "stale");
    assert_eq!(s.book.as_ref().unwrap().best_text(0).unwrap(), A);
    edited(&mut s, 3, A);

    let bar = menus(&s, false);
    assert_eq!(item(&bar, "Edit", "Undo Change").0, &Run::Cmd(Cmd::Undo));
    assert_eq!(item(&menus(&s, true), "Edit", "Undo").0, &Run::Edit(Edit::Undo));
}

#[test]
fn a_refused_edit_leaves_the_others() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 8);
    update(&mut s, Action::Cmd(Cmd::Highlight));
    edited(&mut s, 1, A);
    choose(&mut s, 0, 0, 8);
    update(&mut s, Action::Cmd(Cmd::DeleteText));
    update(&mut s, Action::Edited("k".into(), 2, Err("No".into())));
    assert_eq!(s.book.as_ref().unwrap().edit.edits.len(), 1);
    assert_eq!(s.notice.as_deref(), Some("No"));
}

#[test]
fn the_form_changes_only_what_was_changed() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 3, 9);
    let fx = update(&mut s, Action::Cmd(Cmd::EditText));
    // Blank ends are left out.
    assert!(matches!(fx[..], [Effect::Look(0, 4)]), "{fx:?}");
    let look = Look { size: 11.0, family: Family::Own, bold: true, ..Look::default() };
    update(&mut s, Action::Look("k".into(), look));
    let form = |s: &State| s.book.as_ref().unwrap().edit.form.clone();
    assert_eq!(form(&s).unwrap().text, "moon");
    // Nothing changed, so nothing happens.
    assert_eq!(edits_sent(&update(&mut s, Action::ApplyForm)), None);
    assert!(form(&s).is_none());

    choose(&mut s, 0, 4, 8);
    update(&mut s, Action::Cmd(Cmd::EditText));
    update(&mut s, Action::Look("k".into(), look));
    let mut next = form(&s).unwrap();
    next.look.family = Family::Mono;
    next.look.size = 20.0;
    update(&mut s, Action::Form(next));
    let fx = update(&mut s, Action::ApplyForm);
    let Some(Effect::Edit { edits, .. }) = fx.first() else { panic!("{fx:?}") };
    let style = Restyle { family: Some(Family::Mono), size: Some(20.0), ..Restyle::default() };
    assert_eq!(edits[..], [PdfEdit::Retype { page: 0, range: 4..8, text: "moon".into(), style }]);
}

#[test]
fn escape_leaves_the_form_before_the_selection() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 3);
    update(&mut s, Action::Cmd(Cmd::Comment));
    update(&mut s, Action::Cmd(Cmd::Escape));
    let b = s.book.as_ref().unwrap();
    assert!(b.edit.form.is_none() && b.selection.is_some());
    update(&mut s, Action::Cmd(Cmd::AddText));
    assert!(s.book.as_ref().unwrap().edit.placing);
    update(&mut s, Action::PlaceText(1, [10.0, 20.0]));
    let b = s.book.as_ref().unwrap();
    assert!(!b.edit.placing && b.edit.form.is_some());
}

#[test]
fn the_copy_is_named_once() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 3);
    update(&mut s, Action::Cmd(Cmd::Highlight));
    edited(&mut s, 1, A);
    for first in [true, false] {
        update(&mut s, Action::Saved("k".into(), Ok("/x/tides (edited).pdf".into())));
        assert_eq!(s.notice.take().is_some_and(|n| n.contains("tides (edited).pdf")), first);
    }
    assert!(s.book.as_ref().unwrap().edit.saved);
    assert_eq!(s.settings.recent.iter().filter(|r| r.path.ends_with("tides (edited).pdf")).count(), 1);
}

#[test]
fn only_the_pages_of_a_pdf_can_be_edited() {
    let mut s = with_book(&[A, B]);
    choose(&mut s, 0, 0, 3);
    assert!(Cmd::EditText.enabled(&s) && Cmd::Highlight.enabled(&s));
    update(&mut s, Action::Cmd(Cmd::ToggleText));
    choose(&mut s, 0, 0, 3);
    assert!(!Cmd::EditText.enabled(&s) && !Cmd::Highlight.enabled(&s) && !Cmd::ToggleEdit.enabled(&s));
    assert_eq!(edits_sent(&update(&mut s, Action::Cmd(Cmd::Highlight))), None);
    assert!(s.notice.take().is_some());
    // Pressing Delete out of habit is no reason for a message.
    update(&mut s, Action::Cmd(Cmd::DeleteText));
    assert_eq!(s.notice, None);
}

fn checks(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::CheckUpdate))
}

fn ready() -> Phase {
    Phase::Ready { version: "9.0.0".into(), file: "/x/setup".into() }
}

#[test]
fn updates_are_looked_for_only_when_wanted() {
    let mut s = state();
    assert!(!checks(&update(&mut s, Action::UpdateDue)), "a copy built from source is left alone");
    s.upgrade.phase = Phase::Idle;
    prefer(&mut s, Preference::AutoUpdate(false));
    assert!(!checks(&update(&mut s, Action::UpdateDue)));
    assert!(checks(&update(&mut s, Action::Cmd(Cmd::CheckUpdates))), "asking works all the same");
    assert!(!checks(&update(&mut s, Action::Cmd(Cmd::CheckUpdates))), "one look at a time");
    update(&mut s, Action::Upgrade(Phase::Current));
    assert_eq!(s.notice.take().as_deref(), Some("This is the newest version."));

    prefer(&mut s, Preference::AutoUpdate(true));
    assert!(checks(&update(&mut s, Action::UpdateDue)));
    update(&mut s, Action::Upgrade(Phase::Failed("No network".into())));
    assert_eq!(s.notice, None, "nobody asked, so nobody is told");
    assert!(checks(&update(&mut s, Action::UpdateDue)), "it tries again");
    update(&mut s, Action::Upgrade(ready()));
    assert!(!checks(&update(&mut s, Action::UpdateDue)), "there is one to install first");
}

#[test]
fn a_ready_update_is_announced_once_and_then_reminded_of() {
    let timed = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::NudgeTimeout));
    let mut s = state();
    s.upgrade.phase = Phase::Idle;
    assert!(!timed(&update(&mut s, Action::UpdateDue)));
    let fx = update(&mut s, Action::Upgrade(ready()));
    assert!(timed(&fx) && fx.iter().any(|e| matches!(e, Effect::SaveSettings)));
    assert_eq!(s.upgrade.nudge, Some(Nudge::New));
    update(&mut s, Action::DismissNudge);
    assert_eq!((s.upgrade.nudge, &s.upgrade.phase), (None, &ready()));

    // Hours later it is still not installed.
    assert!(timed(&update(&mut s, Action::UpdateDue)));
    assert_eq!(s.upgrade.nudge, Some(Nudge::Forgotten));

    // Opened again, still as the old version.
    let mut again = state();
    again.settings = s.settings.clone();
    again.upgrade.phase = Phase::Checking;
    update(&mut again, Action::Upgrade(ready()));
    assert_eq!(again.upgrade.nudge, Some(Nudge::Forgotten));
    let newer = Phase::Ready { version: "9.1.0".into(), file: "/x/setup".into() };
    update(&mut again, Action::Upgrade(newer));
    assert_eq!(again.upgrade.nudge, Some(Nudge::New));
    update(&mut again, Action::Cmd(Cmd::InstallUpdate));
    assert_eq!(again.upgrade.nudge, None);
}

#[test]
fn development_builds_are_announced() {
    let mut s = state();
    prefer(&mut s, Preference::DevelopmentBuilds(true));
    assert_eq!(s.upgrade.phase, Phase::Unmanaged, "a copy built from source is left alone");
    prefer(&mut s, Preference::DevelopmentBuilds(false));

    s.upgrade.phase = Phase::Idle;
    update(&mut s, Action::UpdateDue);
    update(&mut s, Action::Upgrade(ready()));
    assert_eq!((s.notice.take(), s.upgrade.nudge), (None, Some(Nudge::New)));

    // The release that was ready is not what is wanted now.
    assert!(checks(&prefer(&mut s, Preference::DevelopmentBuilds(true))));
    assert_eq!((&s.upgrade.phase, s.upgrade.nudge), (&Phase::Checking, None));
    let build = Phase::Ready { version: "9.0.0 build 7".into(), file: "/x/setup".into() };
    update(&mut s, Action::Upgrade(build));
    assert_eq!((s.notice.take(), s.upgrade.nudge), (None, Some(Nudge::New)));

    // Changed while a download runs: what comes of that is dropped.
    update(&mut s, Action::Upgrade(Phase::Downloading { version: "9.0.0".into(), percent: 5 }));
    assert!(!checks(&prefer(&mut s, Preference::DevelopmentBuilds(false))), "one look at a time");
    assert!(checks(&update(&mut s, Action::Upgrade(ready()))));
    assert_eq!((s.notice.take(), &s.upgrade.phase), (None, &Phase::Checking));
    update(&mut s, Action::Upgrade(Phase::Current));
    assert_eq!(s.upgrade.phase, Phase::Current);
}

#[test]
fn the_first_start_after_an_update_says_so() {
    let mut s = state();
    let start = |s: &mut State, v: &str| {
        let saves = update(s, Action::Started(v.into())).iter().any(|e| matches!(e, Effect::SaveSettings));
        (s.notice.take(), s.dialog.take(), saves)
    };
    let all = news().len();
    assert_eq!(start(&mut s, "0.2.0 build 56"), (None, None, true), "nothing to compare with yet");
    assert_eq!(s.settings.notes_seen, all);
    let said = Some("Updated to version 0.2.0 build 57.".into());
    assert_eq!(start(&mut s, "0.2.0 build 57"), (said, None, true), "it has no notes of its own");
    assert_eq!(start(&mut s, "0.2.0 build 57"), (None, None, false));

    // This one brought two notes.
    s.settings.notes_seen = all - 2;
    assert_eq!(start(&mut s, "0.2.0 build 58"), (None, Some(Dialog::WhatsNew(2)), true));
    assert_eq!(start(&mut s, "0.2.0 build 58"), (None, None, false), "once is enough");
    update(&mut s, Action::ResetSettings);
    assert_eq!(start(&mut s, "0.2.0 build 58"), (None, None, false), "also after a reset");

    // From a copy that kept no count.
    s.settings.notes_seen = 0;
    let newest = news().unseen(0);
    assert_eq!(start(&mut s, "0.2.0 build 59"), (None, Some(Dialog::WhatsNew(newest)), true));

    update(&mut s, Action::Cmd(Cmd::WhatsNew));
    assert_eq!(s.dialog, Some(Dialog::WhatsNew(all)));
}

#[test]
fn notes_are_told_by_how_many_were_shown() {
    let news = News::parse("# New\n<!-- Not\n     this -->\n## 2.0\n\n- **C.** c\n- B\n\n## 1.0\n\n- A\n");
    assert_eq!((news.len(), news.0[2].version.as_str()), (3, "1.0"));
    assert_eq!([0, 1, 2, 3, 9].map(|seen| news.unseen(seen)), [2, 2, 1, 0, 0]);
    assert_eq!(news.markdown(2), "- **C.** c\n- B\n");
    assert_eq!(news.markdown(9), "\n### Version 2.0\n\n- **C.** c\n- B\n\n### Version 1.0\n\n- A\n");
}

#[test]
fn this_version_has_notes() {
    assert_eq!(news().0[0].version, env!("CARGO_PKG_VERSION"), "add its section to CHANGELOG.md");
}

#[test]
fn an_update_closes_the_app_and_comes_back_to_the_book() {
    let mut s = with_book(&[A]);
    assert!(!Cmd::InstallUpdate.enabled(&s));
    update(&mut s, Action::Upgrade(ready()));
    assert!(Cmd::InstallUpdate.enabled(&s));

    // The password was not given: everything is as before.
    let fx = update(&mut s, Action::Cmd(Cmd::InstallUpdate));
    assert!(matches!(&fx[..], [Effect::PrepareUpdate(f)] if f.ends_with("setup")));
    let fx = update(&mut s, Action::UpdatePrepared(Err("No".into())));
    assert!(fx.is_empty() && !s.upgrade.restart);
    assert_eq!((s.notice.as_deref(), &s.upgrade.phase), (Some("No"), &ready()));

    update(&mut s, Action::Cmd(Cmd::InstallUpdate));
    let fx = update(&mut s, Action::UpdatePrepared(Ok(())));
    assert!(matches!(fx.last(), Some(Effect::Host(HostRequest::Quit))));
    assert!(s.upgrade.restart);
    assert_eq!(s.settings.reopen, Some("/x/tides.pdf".into()));
}

#[test]
fn a_model_and_its_reasoning_go_with_the_question() {
    let mut s = state();
    let ask = |s: &mut State| {
        s.chat = Default::default();
        update(s, Action::Draft("Why?".into()));
        let request = the_ask(update(s, Action::Ask)).1;
        (request.provider.id, request.model, request.effort)
    };
    let is = |p: &str, m: &str, e: &str| (p.to_owned(), m.to_owned(), e.to_owned());
    assert_eq!(ask(&mut s), is("claude", "", "medium"), "before anything is known or chosen");

    update(&mut s, Action::PickModel("claude".into(), "opus".into()));
    update(&mut s, Action::SetEffort("max".into()));
    assert_eq!(ask(&mut s), is("claude", "opus", "max"));
    assert_eq!(s.chat.messages[1].note, "Claude · Opus");

    // What the provider says it can do goes before what was chosen.
    let models = vec![Model { id: "opus".into(), name: "Claude Opus 5.5".into(), ..Model::default() }];
    update(&mut s, Action::ProviderStatus("claude".into(), Status { ready: true, models, ..Status::default() }));
    assert_eq!(ask(&mut s), is("claude", "opus", ""));
    assert_eq!(s.chat.messages[1].note, "Claude · Opus 5.5");

    update(&mut s, Action::PickModel("ollama".into(), "qwen3-vl".into()));
    assert_eq!(ask(&mut s), is("ollama", "qwen3-vl", ""), "each provider has its own level");
}

#[test]
fn old_settings_still_open() {
    let old = r#"{"provider": "claude", "models": {"claude": "opus"}}"#;
    let set: Settings = serde_json::from_str(old).unwrap();
    assert!(set.models["claude"] == "opus" && set.efforts.is_empty() && set.favorites.is_empty());
}

#[test]
fn pages_turn_the_way_chosen_in_the_view_menu() {
    let mut s = with_book(&[A, B]);
    assert!(Cmd::TurnSideways.checked(&s) && !Cmd::TurnUpward.checked(&s), "sideways, as in a book");
    let fx = update(&mut s, Action::Cmd(Cmd::TurnUpward));
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveSettings)));
    assert!(Cmd::TurnUpward.checked(&s) && !Cmd::TurnSideways.checked(&s));
    // Ticked, choosing it again stops pages turning, and either way starts them again.
    update(&mut s, Action::Cmd(Cmd::TurnUpward));
    assert!(!s.settings.page_flip && !Cmd::TurnUpward.checked(&s));
    update(&mut s, Action::Cmd(Cmd::TurnSideways));
    assert!(s.settings.page_flip && Cmd::TurnSideways.checked(&s));
    let bar = menus(&s, false);
    assert!(item(&bar, "View", "Turn Pages Sideways").2 && !item(&bar, "View", "Turn Pages Upward").2);
}

#[test]
fn a_bookmark_marks_the_page_and_is_kept_with_the_book() {
    let mut s = with_book(&[A, B, A, B]);
    assert!(!Cmd::NextBookmark.enabled(&s) && !Cmd::ToggleBookmark.checked(&s));
    update(&mut s, Action::GoTo(1));
    let fx = update(&mut s, Action::Cmd(Cmd::ToggleBookmark));
    assert!(fx.iter().any(|e| matches!(e, Effect::SaveMemory)) && Cmd::ToggleBookmark.checked(&s));
    update(&mut s, Action::GoTo(3));
    update(&mut s, Action::Cmd(Cmd::ToggleBookmark));
    // Next goes on to the one after, and round to the first again.
    update(&mut s, Action::GoTo(0));
    let next = |s: &mut State| {
        update(s, Action::Cmd(Cmd::NextBookmark));
        s.book.as_ref().unwrap().page
    };
    assert_eq!([next(&mut s), next(&mut s), next(&mut s)], [1, 3, 1]);
    let kept = s.book.as_ref().unwrap().memory(&s.chat);
    assert_eq!(kept.bookmarks, [1, 3]);
    // Pressed again, it comes off.
    update(&mut s, Action::Cmd(Cmd::ToggleBookmark));
    assert!(!Cmd::ToggleBookmark.checked(&s));
    assert_eq!(s.book.as_ref().unwrap().memory(&s.chat).bookmarks, [3]);
    let bar = menus(&s, false);
    assert!(item(&bar, "Go", "Bookmark This Page").1 && item(&bar, "Go", "Next Bookmark").1);
}
