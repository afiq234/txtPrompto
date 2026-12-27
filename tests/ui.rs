//! The real interface, driven by pointer and keyboard without a window.
//! Set TXTPROMTO_SHOTS to a folder to keep a picture of each step.

use std::{path::Path, time::Duration};

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use txtpromto::{
    action::{Action, Cmd},
    ai::{AiEvent, Status},
    app::App,
    data::Tables,
    state::{Face, Settings},
};

type H = Harness<'static, App>;

fn start(theme: &str, change: impl FnOnce(&mut Settings, &mut Tables)) -> H {
    let mut settings = Settings { theme: theme.into(), auto_light: false, ..Default::default() };
    let mut tables = Tables::builtin();
    change(&mut settings, &mut tables);
    Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(200)
        .allow_missing_glyphs()
        .build_eframe(move |cc| App::with(&cc.egui_ctx, tables, settings, None))
}

/// Run frames until something is true, as the threads behind it need time.
fn until(h: &mut H, what: &str, ok: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        h.step();
        if ok(h.state()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("waited too long for: {what}");
}

fn open(h: &mut H, name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    h.state_mut().dispatch(Action::OpenPath(path));
    until(h, name, |a| a.state.book.as_ref().is_some_and(|b| b.texts.iter().all(Option::is_some)));
    settle(h);
}

fn settle(h: &mut H) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn shot(h: &mut H, name: &str) {
    if let Ok(dir) = std::env::var("TXTPROMTO_SHOTS") {
        h.render().expect("renders").save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
    }
}

fn button(h: &H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    button(h, from, true);
    h.step();
    for i in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 6.0)));
        h.step();
    }
    button(h, to, false);
    h.step();
    settle(h);
}

fn click(h: &mut H, label: &str) {
    h.get_by_label_contains(label).click();
    settle(h);
}

fn selected(h: &H) -> String {
    h.state().state.book.as_ref().unwrap().selected_text().unwrap_or_default()
}

#[test]
fn home_screen() {
    for theme in ["midnight", "daylight"] {
        let mut h = start(theme, |s, _| {
            s.recent = vec![txtpromto::state::Recent {
                path: "/books/tides.pdf".into(),
                title: "The Rust Programming Language".into(),
                page: 41,
                pages: 552,
            }];
        });
        settle(&mut h);
        h.get_by_label_contains("Open a file");
        shot(&mut h, &format!("home-{theme}"));
    }
}

#[test]
fn select_by_dragging_then_explain() {
    let mut h = start("dusk", |_, _| {});
    open(&mut h, "tides.pdf");
    shot(&mut h, "pdf-dusk");
    let b = h.state().state.book.as_ref().unwrap();
    let scale = b.scale;
    assert!(scale > 1.0, "the page fills the width: {scale}");

    // Find "tidal" from where the engine says it is, as a reader would by eye.
    let text = b.texts[0].as_ref().unwrap().clone();
    let from = txtpromto::doc::find(&text.chars, "tidal clock does")[0].start;
    let to = txtpromto::doc::find(&text.chars, "swing")[0].end - 1;
    let page_left = (h.ctx.content_rect().width() - panel_width(&h) - b.info.sizes[0][0] * scale) / 2.0;
    let at = |i: usize, right: bool| {
        let z = text.boxes[i];
        pos2(page_left + if right { z[2] } else { z[0] } * scale, 46.0 + 14.0 + (z[1] + z[3]) / 2.0 * scale)
    };
    let (a, z) = (at(from, false) + vec2(1.0, 0.0), at(to, true) - vec2(1.0, 0.0));
    drag(&mut h, a, z);
    assert_eq!(selected(&h), "tidal clock does not count hours. It counts the slow swing");
    shot(&mut h, "pdf-selected");

    // Point the assistant at nothing, so the test never uses a real account.
    h.state_mut().state.tables.providers[0].command = "no-such-program".into();
    h.get_all_by_label_contains("  Explain").last().unwrap().click();
    settle(&mut h);
    until(&mut h, "an error", |a| a.state.chat.messages.get(1).is_some_and(|m| !m.error.is_empty()));
    assert!(h.state().state.chat.messages[1].error.contains("not installed"));
    shot(&mut h, "pdf-error");
}

fn panel_width(h: &H) -> f32 {
    let r = h.get_by_label("Hide the assistant (Ctrl+J)").rect();
    let left = h.get_by_label("Assistant").rect().left();
    r.right() - left + 24.0
}

#[test]
fn a_conversation_reads_well() {
    let answer = "The **second bulge** is on the far side of the Earth.\n\nThe moon pulls hardest on the water nearest to it, less on the Earth itself, and least on the water behind. So the far ocean is *left behind*.\n\n1. Near water moves most\n2. The Earth moves a little\n3. Far water moves least\n\n| Tide | Cause |\n|---|---|\n| Spring | Sun and moon in line |\n| Neap | At right angles |\n\n`force ∝ 1/d³`";
    for theme in ["midnight", "paper", "daylight"] {
        let mut h = start(theme, |s, t| {
            s.sidebar_open = true;
            t.providers[0].command = "no-such-program".into();
        });
        open(&mut h, "tides.pdf");
        h.state_mut().dispatch(Action::GoTo(2));
        settle(&mut h);
        h.state_mut().dispatch(Action::Draft("Why is there a second bulge?".into()));
        h.state_mut().dispatch(Action::Ask);
        let job = h.state().state.chat.job.unwrap();
        h.state_mut().dispatch(Action::Ai(job, AiEvent::Text(answer.into())));
        h.state_mut().dispatch(Action::Ai(job, AiEvent::Done));
        settle(&mut h);
        assert_eq!(h.state().state.book.as_ref().unwrap().page, 2);
        shot(&mut h, &format!("chat-{theme}"));
    }
}

#[test]
fn past_sessions_open_lock_and_delete() {
    let mut h = start("dusk", |_, t| t.providers[0].command = "no-such-program".into());
    open(&mut h, "tides.pdf");
    for q in ["Why is there a second bulge on the far side of the Earth?", "What is a neap tide?", "Who first explained this?"] {
        h.state_mut().dispatch(Action::Cmd(Cmd::NewChat));
        h.state_mut().dispatch(Action::Draft(q.into()));
        h.state_mut().dispatch(Action::Ask);
        let job = h.state().state.chat.job.unwrap();
        h.state_mut().dispatch(Action::Ai(job, AiEvent::Text(format!("An answer to: {q}"))));
        h.state_mut().dispatch(Action::Ai(job, AiEvent::Done));
    }
    settle(&mut h);
    click(&mut h, "Past sessions");
    shot(&mut h, "sessions-first");
    click(&mut h, "second bulge on the far side of the Earth?");
    assert!(h.state().state.chat.messages[0].text.contains("second bulge"));
    click(&mut h, "Lock this session");
    assert!(h.state().state.chat.locked);
    shot(&mut h, "session-locked");

    h.state_mut().dispatch(Action::Cmd(Cmd::NewChat));
    settle(&mut h);
    click(&mut h, "Past sessions");
    assert_eq!(h.get_all_by_label("Delete this session").count(), 2, "none for the locked one");
    shot(&mut h, "sessions");
    h.get_all_by_label("Delete this session").next().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().state.chat.past.len(), 3, "it asks first");
    shot(&mut h, "sessions-delete");
    h.get_by_label("Delete").click();
    settle(&mut h);
    assert_eq!(h.state().state.chat.past.len(), 2);
}

#[test]
fn panels_hide_widen_and_come_back() {
    let mut h = start("dusk", |_, _| {});
    open(&mut h, "tides.pdf");
    for (i, (cmd, open, wide)) in
        [(Cmd::WidenAssistant, true, true), (Cmd::ToggleAssistant, false, true), (Cmd::ToggleAssistant, true, true), (Cmd::WidenAssistant, true, false)]
            .into_iter()
            .enumerate()
    {
        h.state_mut().dispatch(Action::Cmd(cmd));
        settle(&mut h);
        let s = &h.state().state;
        assert_eq!((s.settings.assistant_open, s.assistant_wide), (open, wide), "step {i}");
        shot(&mut h, &format!("panel-{i}"));
    }
    h.key_press(Key::F11);
    settle(&mut h);
    assert!(h.state().state.focus);
    shot(&mut h, "focus");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!h.state().state.focus);
}

#[test]
fn clean_text_search_and_menus() {
    let mut h = start("paper", |_, _| {});
    open(&mut h, "tides.pdf");
    h.key_press_modifiers(Modifiers::COMMAND, Key::T);
    settle(&mut h);
    assert_eq!(h.state().state.book.as_ref().unwrap().face, Face::Text);
    shot(&mut h, "text-face");
    click(&mut h, "Transcribe");
    shot(&mut h, "transcribe-menu");
    h.key_press(Key::Escape);
    settle(&mut h);

    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    settle(&mut h);
    h.event(Event::Text("tide".into()));
    settle(&mut h);
    assert!(h.state().state.hits.len() == 5, "{}", h.state().state.hits.len());
    shot(&mut h, "search");
    // Letters typed in the box must not turn pages or trigger shortcuts.
    h.key_press(Key::End);
    settle(&mut h);
    assert_eq!(h.state().state.book.as_ref().unwrap().page, 0);
    click(&mut h, "Light and look");
    shot(&mut h, "light-menu");
}

#[test]
fn model_picker() {
    let mut h = start("midnight", |_, _| {});
    open(&mut h, "tides.pdf");
    for p in ["claude", "codex", "ollama"] {
        let ready = p != "codex";
        let detail = "codex is not installed. Install Codex (npm i -g @openai/codex), then run: codex login".into();
        let models = if ready { vec!["one".to_owned(), "two".to_owned()] } else { vec![] };
        h.state_mut().dispatch(Action::ProviderStatus(p.into(), Status { ready, detail, models }));
    }
    settle(&mut h);
    click(&mut h, "Claude  ");
    shot(&mut h, "models");
    click(&mut h, "GPT (Codex)");
    assert_eq!(h.state().state.settings.provider, "codex");
    shot(&mut h, "models-setup");
}

#[test]
fn epub_and_scan() {
    let mut h = start("dusk", |_, _| {});
    open(&mut h, "tides.epub");
    settle(&mut h);
    let left = h.ctx.content_rect().left() + 60.0;
    drag(&mut h, pos2(left + 60.0, 150.0), pos2(left + 420.0, 158.0));
    shot(&mut h, "epub");
    assert!(!selected(&h).is_empty(), "text in a flowing book can be selected");
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    assert_eq!(h.state().state.book.as_ref().unwrap().page, 1);
    shot(&mut h, "epub-2");
    open(&mut h, "scan.pdf");
    h.key_press_modifiers(Modifiers::COMMAND, Key::T);
    settle(&mut h);
    h.get_by_label_contains("Transcribe this page");
    shot(&mut h, "scan-text");
}

#[test]
fn small_window() {
    let mut h = start("daylight", |s, _| s.sidebar_open = true);
    h.set_size(vec2(640.0, 480.0));
    open(&mut h, "tides.pdf");
    shot(&mut h, "small");
}
