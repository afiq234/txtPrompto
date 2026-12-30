//! The real interface, driven by pointer and keyboard without a window.
//! Set TXTPROMTO_SHOTS to a folder to keep a picture of each step.

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, HeadlessAppContext, InputEvent, Modifiers, ModifiersChangedEvent,
    MouseButton, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Window, WindowBounds, WindowOptions, assets::AllAssets, point, px, size,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use txtpromto::{
    action::{Action, Cmd, Preference},
    ai::{AiEvent, Model, Status},
    app,
    color::Rgb,
    data::Tables,
    state::{Dialog, Face, Loading, Mode, Phase, Settings, State},
    ui::{model::AppModel, shell::Shell, style},
};

/// Command on macOS.
const CTRL: Modifiers = Modifiers {
    control: !cfg!(target_os = "macos"),
    platform: cfg!(target_os = "macos"),
    alt: false,
    shift: false,
    function: false,
};

struct Ui {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    model: Entity<AppModel>,
    shell: Entity<Shell>,
}

fn start(theme: &str, change: impl FnOnce(&mut Settings, &mut Tables)) -> Ui {
    start_sized(theme, 1280.0, 800.0, change)
}

fn start_sized(theme: &str, w: f32, h: f32, change: impl FnOnce(&mut Settings, &mut Tables)) -> Ui {
    let mut tables = Tables::builtin();
    let dark = tables.theme(theme).dark;
    let mut settings = Settings { mode: if dark { Mode::Dark } else { Mode::Light }, ..Default::default() };
    *(if dark { &mut settings.dark_theme } else { &mut settings.light_theme }) = theme.into();
    change(&mut settings, &mut tables);

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(AllAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    // The book engine answers from a thread of its own.
    cx.allow_parking();
    cx.update(app::init);
    let model = cx.update(|cx| app::model(tables, settings, None, false, cx));
    let made = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (inside, slot) = (model.clone(), made.clone());
    let opening = cx.update(|cx| {
        let bounds = Bounds { origin: Point::default(), size: size(px(w), px(h)) };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus: false,
            show: false,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let shell = cx.new(|cx| Shell::new(inside, window, cx));
            *slot.borrow_mut() = Some(shell.clone());
            shell
        })
    });
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()[0]);
    drop(opening);
    let shell = made.borrow_mut().take().expect("the window opened");
    let mut ui = Ui { cx, window, model, shell };
    ui.settle();
    ui
}

impl Ui {
    fn with<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let out = self.cx.update_window(self.window, |_, window, cx| f(window, cx)).unwrap();
        self.cx.run_until_parked();
        out
    }

    fn act(&mut self, action: Action) {
        let model = self.model.clone();
        self.with(|_, cx| model.update(cx, |m, cx| m.dispatch(action, cx)));
        self.settle();
    }

    fn read<R>(&mut self, f: impl FnOnce(&State) -> R) -> R {
        let model = self.model.clone();
        self.cx.update(|cx| f(&model.read(cx).state))
    }

    fn frame(&mut self) {
        let model = self.model.clone();
        self.with(|window, cx| {
            model.update(cx, AppModel::pump);
            window.render_frame(cx);
        });
        self.cx.advance_clock(Duration::from_millis(20));
        self.cx.run_until_parked();
    }

    fn settle(&mut self) {
        for _ in 0..12 {
            self.frame();
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// Draw until something is true, as the threads behind it need time.
    #[track_caller]
    fn until(&mut self, what: &str, ok: impl Fn(&mut Self) -> bool) {
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            self.frame();
            if ok(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let notice = self.read(|s| s.notice.clone());
        panic!("waited too long for: {what}. The app says: {notice:?}");
    }

    fn open(&mut self, name: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        self.act(Action::OpenPath(path));
        self.until(name, |ui| {
            ui.read(|s| s.book.as_ref().is_some_and(|b| b.texts.iter().all(Option::is_some)))
        });
        if self.read(|s| s.book.as_ref().is_some_and(|b| !b.is_flowing())) {
            self.until("a page picture", |ui| {
                let shell = ui.shell.clone();
                ui.cx.update(|cx| shell.read(cx).reader.read(cx).picture_count() > 0)
            });
        }
        self.settle();
    }

    fn shot(&mut self, name: &str) -> image::RgbaImage {
        self.frame();
        let picture = self.cx.capture_screenshot(self.window).expect("renders");
        if let Ok(dir) = std::env::var("TXTPROMTO_SHOTS") {
            picture.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
        picture
    }

    fn press(&mut self, keys: &str) {
        self.with(|window, cx| window.press(keys, cx));
        self.settle();
    }

    fn type_in(&mut self, text: &str) {
        self.with(|window, cx| window.input(text, cx));
        self.settle();
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.with(|window, cx| {
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
        self.settle();
    }

    fn click(&mut self, label: &str) {
        let at = self.with(|window, _| {
            let all = window.find_all_by_label(label);
            all.last().unwrap_or_else(|| panic!("nothing is called {label:?}")).bounds().center()
        });
        self.click_at(at);
    }

    fn shows(&mut self, label: &str) -> bool {
        self.with(|window, _| !window.find_all_by_label(label).is_empty())
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.with(|window, cx| {
            window.pointer_move(from, None, cx);
            window.pointer_down(from, MouseButton::Left, cx);
            for i in 1..=6 {
                let at = from + (to - from) * (i as f32 / 6.0);
                window.pointer_move(at, Some(MouseButton::Left), cx);
            }
            window.pointer_up(to, MouseButton::Left, cx);
        });
        self.settle();
    }

    fn hold(&mut self, modifiers: Modifiers) {
        let event = ModifiersChangedEvent { modifiers, capslock: Default::default() };
        self.with(|window, cx| {
            window.dispatch_event(event.to_platform_input(), cx);
        });
    }

    fn lens(&mut self) -> bool {
        let shell = self.shell.clone();
        self.cx.update(|cx| shell.read(cx).reader.read(cx).lens_is_on())
    }

    fn selected(&mut self) -> String {
        self.read(|s| s.book.as_ref().and_then(|b| b.selected_text()).unwrap_or_default())
    }
}

fn pixel(img: &image::RgbaImage, x: f32, y: f32) -> Rgb {
    let p = img.get_pixel((x * img.width() as f32) as u32, (y * img.height() as f32) as u32);
    Rgb(p[0], p[1], p[2])
}

fn near(a: Rgb, b: Rgb) -> bool {
    a.channels().iter().zip(b.channels()).all(|(a, b)| a.abs_diff(b) <= 3)
}

#[test]
fn home_screen_and_loading() {
    for theme in ["midnight", "daylight"] {
        let mut ui = start(theme, |s, _| {
            s.recent = vec![txtpromto::state::Recent {
                path: "/books/tides.pdf".into(),
                title: "The Rust Programming Language".into(),
                page: 41,
                pages: 552,
            }];
        });
        assert!(ui.shows("Open a file") && ui.shows("The Rust Programming Language"));
        ui.shot(&format!("home-{theme}"));

        // Moving pictures rest while another window is in use.
        ui.with(|window, _| window.activate_window());
        // Nothing answers for this path, so it stays loading.
        let model = ui.model.clone();
        ui.cx.update(|cx| model.update(cx, |m, cx| {
            m.state.loading = Some("/books/A Very Long Book.pdf".into());
            cx.notify();
        }));
        ui.settle();
        assert!(ui.shows("Opening A Very Long Book.pdf"));
        let first = ui.shot(&format!("loading-{theme}"));
        std::thread::sleep(Duration::from_millis(400));
        ui.cx.advance_clock(Duration::from_millis(400));
        assert_ne!(first, ui.shot(&format!("loading-{theme}-later")), "the fox moves");

        ui.act(Action::Prefer(Preference::Loading(Loading::Still)));
        let first = ui.shot("loading-still");
        std::thread::sleep(Duration::from_millis(100));
        ui.cx.advance_clock(Duration::from_millis(400));
        assert_eq!(first, ui.shot("loading-still"), "still means still");
    }
}

#[test]
fn select_by_dragging_then_explain() {
    let mut ui = start("dusk", |_, t| {
        // Point the assistant at nothing, so the test never uses a real account.
        t.providers[0].command = "no-such-program".into();
    });
    ui.open("tides.pdf");
    ui.shot("pdf-dusk");
    let (scale, text) = ui.read(|s| {
        let b = s.book.as_ref().unwrap();
        (b.scale, b.texts[0].as_ref().unwrap().clone())
    });
    assert!(scale > 1.0, "the page fills the width: {scale}");

    // Find "tidal" from where the engine says it is, as a reader would by eye.
    let from = txtpromto::doc::find(&text.chars, "tidal clock does")[0].start;
    let to = txtpromto::doc::find(&text.chars, "swing")[0].end - 1;
    let shell = ui.shell.clone();
    let (a, z) = ui.cx.update(|cx| {
        let reader = shell.read(cx).reader.read(cx);
        let at = |i: usize| reader.place_of(0, text.boxes[i]).unwrap();
        let (a, z) = (at(from), at(to));
        (point(a.left() + px(1.0), a.center().y), point(z.right() - px(1.0), z.center().y))
    });
    ui.drag(a, z);
    assert_eq!(ui.selected(), "tidal clock does not count hours. It counts the slow swing");
    ui.shot("pdf-selected");

    ui.click("Explain");
    ui.until("an error", |ui| ui.read(|s| s.chat.messages.get(1).is_some_and(|m| !m.error.is_empty())));
    assert!(ui.read(|s| s.chat.messages[1].error.contains("not installed")));
    ui.shot("pdf-error");

    // A click elsewhere on the page lets go of it.
    ui.click_at(point(a.x, a.y + px(260.0)));
    assert_eq!(ui.selected(), "");
}

#[test]
fn a_conversation_reads_well() {
    let answer = "The **second bulge** is on the far side of the Earth.\n\nThe moon pulls hardest on the water nearest to it, less on the Earth itself, and least on the water behind. So the far ocean is *left behind*.\n\n1. Near water moves most\n2. The Earth moves a little\n3. Far water moves least\n\n| Tide | Cause |\n|---|---|\n| Spring | Sun and moon in line |\n| Neap | At right angles |\n\n`force ∝ 1/d³` ![spy](https://example.com/x.png)";
    for theme in ["midnight", "paper", "daylight"] {
        let mut ui = start(theme, |s, t| {
            s.sidebar_open = true;
            t.providers[0].command = "no-such-program".into();
        });
        ui.open("tides.pdf");
        ui.act(Action::GoTo(2));
        ui.act(Action::Draft("Why is there a second bulge?".into()));
        // Straight into the state, so no program is started.
        let model = ui.model.clone();
        ui.cx.update(|cx| {
            model.update(cx, |m, cx| {
                let _ = txtpromto::update::update(&mut m.state, Action::Ask);
                cx.notify();
            })
        });
        ui.settle();
        ui.shot(&format!("asking-{theme}"));
        let job = ui.read(|s| s.chat.job.unwrap());
        ui.act(Action::Ai(job, AiEvent::Text(answer.into())));
        ui.act(Action::Ai(job, AiEvent::Done));
        assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 2);
        assert!(ui.shows("Copy answer"));
        ui.shot(&format!("chat-{theme}"));
    }
}

#[test]
fn past_sessions_open_lock_and_delete() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    let far = "Why is there a second bulge on the far side of the Earth?";
    for q in [far, "What is a neap tide?", "Who first explained this?"] {
        ui.act(Action::Cmd(Cmd::NewChat));
        ui.act(Action::Draft(q.into()));
        // Straight into the state, so no program is started.
        let model = ui.model.clone();
        ui.cx.update(|cx| {
            model.update(cx, |m, cx| {
                let _ = txtpromto::update::update(&mut m.state, Action::Ask);
                cx.notify();
            })
        });
        let job = ui.read(|s| s.chat.job.unwrap());
        ui.act(Action::Ai(job, AiEvent::Text(format!("An answer to: {q}"))));
        ui.act(Action::Ai(job, AiEvent::Done));
    }
    ui.click("Past sessions");
    ui.shot("sessions-first");
    ui.click(far);
    assert_eq!(ui.read(|s| s.chat.messages[0].text.clone()), far);
    assert!(!ui.shows("Who first explained this?"), "choosing closes the list");
    ui.click("Lock this session so it stays as it is");
    assert!(ui.read(|s| s.chat.locked));
    ui.shot("session-locked");

    ui.act(Action::Cmd(Cmd::NewChat));
    ui.click("Past sessions");
    let buttons = ui.with(|window, _| window.find_all_by_label("Delete this session").len());
    assert_eq!(buttons, 2, "none for the locked one");
    ui.click("Delete this session");
    assert_eq!(ui.read(|s| s.chat.past.len()), 3, "it asks first");
    ui.shot("sessions-delete");
    ui.click("Delete");
    assert_eq!(ui.read(|s| s.chat.past.len()), 2);
    assert!(ui.read(|s| s.chat.past.iter().any(|p| p.locked)));
}

#[test]
fn panels_hide_widen_and_come_back() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    for (i, (cmd, open, wide)) in [
        (Cmd::WidenAssistant, true, true),
        (Cmd::ToggleAssistant, false, true),
        (Cmd::ToggleAssistant, true, true),
        (Cmd::WidenAssistant, true, false),
    ]
    .into_iter()
    .enumerate()
    {
        ui.act(Action::Cmd(cmd));
        assert_eq!(ui.read(|s| (s.settings.assistant_open, s.assistant_wide)), (open, wide), "step {i}");
    }
    ui.press("f11");
    assert!(ui.read(|s| s.focus));
    assert!(!ui.shows("Settings (Ctrl+,)"), "the bars are gone");
    ui.shot("focus");
    ui.press("escape");
    assert!(!ui.read(|s| s.focus));
}

#[test]
fn the_assistant_wraps_its_words_when_narrow() {
    let mut ui = start("daylight", |_, _| {});
    let wide = ui.shot("assistant-empty-wide");
    // Drag its edge in, to as narrow as it goes.
    ui.drag(point(px(893.0), px(400.0)), point(px(1100.0), px(400.0)));
    let narrow = ui.shot("assistant-empty-narrow");
    // Rows with ink on them, between two edges of the panel.
    let inked = |img: &image::RgbaImage, left: usize, right: usize| {
        let paper = pixel(img, left as f32 / 1280.0, 0.25);
        (100..600).filter(|y| (left..right).any(|x| !near(pixel(img, x as f32 / 1280.0, *y as f32 / 800.0), paper))).count()
    };
    assert!(inked(&narrow, 970, 984) > 0, "the edge moved to 980");
    assert_eq!(inked(&narrow, 984, 994), 0, "no words against the left edge");
    assert_eq!(inked(&narrow, 1266, 1278), 0, "no words against the right edge");
    let (one, two) = (inked(&wide, 900, 1270), inked(&narrow, 994, 1266));
    assert!(one > 0 && two > one * 3 / 2, "a second line: {one} rows, then {two}");
}

#[test]
fn menus_open_run_and_move_along() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    let title = |ui: &mut Ui, name: &str| {
        ui.with(|w, _| w.find_all_by_label(name).first().unwrap_or_else(|| panic!("no menu {name}")).bounds().center())
    };
    for name in ["File", "Edit", "Selection", "View", "Go", "Assistant", "Help"] {
        title(&mut ui, name);
    }
    let file = title(&mut ui, "File");
    ui.click_at(file);
    assert!(ui.shows("Open File…") && ui.shows("Close Book"));
    ui.shot("menu-file");

    // Moving along the bar opens the next one.
    let view = title(&mut ui, "View");
    ui.with(|w, cx| w.pointer_move(view, None, cx));
    ui.settle();
    assert!(ui.shows("Focus Mode") && !ui.shows("Close Book"));
    ui.shot("menu-view");
    ui.press("right");
    assert!(ui.shows("Last Page"), "the arrow keys move along it too");
    ui.click("Last Page");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 2);
    assert!(!ui.shows("First Page"), "the menu closed");

    // Shortcuts work again afterwards.
    ui.press("home");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 0);
    ui.press("f10");
    assert!(ui.shows("Close Book"), "the keyboard can open the menus");
    ui.press("escape");
    ui.press("ctrl-a");
    assert!(ui.selected().starts_with("The Tidal Clock"));
}

#[test]
fn the_command_palette_finds_and_runs() {
    let mut ui = start("daylight", |_, _| {});
    ui.open("tides.pdf");
    ui.press("ctrl-shift-p");
    assert_eq!(ui.read(|s| s.dialog), Some(Dialog::CommandPalette));
    ui.type_in("clean");
    ui.shot("palette");
    ui.press("enter");
    assert_eq!(ui.read(|s| (s.dialog, s.book.as_ref().unwrap().face)), (None, Face::Text));
    ui.press("ctrl-shift-p");
    ui.press("escape");
    assert_eq!(ui.read(|s| s.dialog), None);
}

#[test]
fn home_shows_books_by_their_covers() {
    for (theme, w) in [("dusk", 1280.0), ("daylight", 1840.0), ("midnight", 700.0)] {
        let mut ui = start_sized(theme, w, 900.0, |s, _| {
            let book = |file: &str, title: &str, page, pages| txtpromto::state::Recent {
                path: Path::new(env!("CARGO_MANIFEST_DIR")).join(file),
                title: title.into(),
                page,
                pages,
            };
            s.recent = vec![
                book("tests/fixtures/tides.pdf", "Tides", 1, 3),
                book("assets/icon/icon-256.png", "A square picture", 0, 1),
                book("README.md", "Notes on the sea, with a title long enough to need several lines", 7, 9),
                book("gone.epub", "_A_file_name_without_any_spaces_to_break_at_(v2)", 767, 768),
                book("tests/fixtures/tides.epub", "Tides, reflowed", 0, 2),
                book("tests/fixtures/scan.png", "scan", 0, 1),
                book("LICENSE", "The Rust Programming Language", 41, 552),
            ];
        });
        ui.until("the covers", |ui| {
            let shell = ui.shell.clone();
            ui.cx.update(|cx| shell.read(cx).home.read(cx).cover_count() == 2)
        });
        ui.shot(&format!("library-{theme}"));
        ui.click("Tides");
        ui.until("the book", |ui| ui.read(|s| s.book.is_some()));
    }
}

#[test]
fn settings_from_home_and_from_a_book() {
    let mut ui = start("daylight", |_, _| {});
    ui.click("Settings");
    assert_eq!(ui.read(|s| s.dialog), Some(Dialog::Settings));
    ui.shot("settings-general");
    ui.click("Appearance");
    ui.shot("settings-appearance");
    ui.click("Accent colour #d6455d");
    assert_eq!(ui.read(|s| s.settings.accent), Some(Rgb(0xd6, 0x45, 0x5d)));
    ui.click("Close settings");
    assert_eq!(ui.read(|s| s.dialog), None);

    ui.open("tides.epub");
    ui.press("ctrl-,");
    assert_eq!(ui.read(|s| s.dialog), Some(Dialog::Settings));
    ui.click("Reading");
    ui.click("Background colour #cfdcea");
    assert_eq!(ui.read(|s| s.settings.background), Some(Rgb(0xcf, 0xdc, 0xea)));
    ui.shot("settings-reading");
    for page in ["Light", "Assistant", "Shortcuts", "About"] {
        ui.click(page);
        ui.shot(&format!("settings-{}", page.to_lowercase()));
    }
    ui.press("escape");
    assert_eq!(ui.read(|s| s.dialog), None);
}

/// What was asked for: the background changes, and the book does not.
#[test]
fn a_background_leaves_the_book_alone() {
    let mut ui = start("daylight", |s, _| s.assistant_open = false);
    ui.open("tides.pdf");
    // Beside the page, and on it.
    let (beside, on) = ((0.006, 0.6), (0.5, 0.6));
    let before = ui.shot("background-before");
    let page = |img: &image::RgbaImage| {
        let (w, h) = img.dimensions();
        image::imageops::crop_imm(img, w * 15 / 100, h / 4, w * 70 / 100, h / 2).to_image()
    };
    let blue = Rgb(0x3a, 0x5d, 0x86);
    ui.act(Action::Prefer(Preference::Background(Some(blue))));
    let after = ui.shot("background-after");
    assert!(near(pixel(&after, beside.0, beside.1), blue), "{:?}", pixel(&after, beside.0, beside.1));
    assert_eq!(page(&before), page(&after), "not one pixel of the page changed");

    // In a dark, warm, dimmed app a book that keeps its colours is still white.
    ui.act(Action::Prefer(Preference::KeepBookColors(true)));
    ui.act(Action::SetTheme("midnight".into()));
    ui.act(Action::SetWarmth(1.0));
    ui.act(Action::SetDim(0.5));
    ui.until("the page in its own colours", |ui| near(pixel(&ui.shot("background-dark"), on.0, 0.95), Rgb::WHITE));
    ui.open("tides.epub");
    ui.shot("background-epub");
}

#[test]
fn two_pages_side_by_side() {
    for theme in ["daylight", "midnight"] {
        let mut ui = start(theme, |_, _| {});
        ui.open("tides.pdf");
        let place = |ui: &mut Ui, page: usize| {
            let shell = ui.shell.clone();
            let size = ui.read(|s| s.book.as_ref().unwrap().info.sizes[page]);
            ui.cx.update(|cx| shell.read(cx).reader.read(cx).place_of(page, [0.0, 0.0, size[0], size[1]]).unwrap())
        };
        let page = |ui: &mut Ui| ui.read(|s| s.book.as_ref().unwrap().page);
        assert!(place(&mut ui, 1).top() > place(&mut ui, 0).bottom(), "one under another at first");

        // The assistant is open, and there is still room for both.
        ui.press("secondary-2");
        let (left, right) = (place(&mut ui, 0), place(&mut ui, 1));
        assert_eq!(left.top(), right.top());
        assert!(left.right() < right.left() && left.left() > px(0.0) && right.right() < px(890.0), "{left:?} {right:?}");
        let pictures = |ui: &mut Ui| {
            let shell = ui.shell.clone();
            ui.cx.update(|cx| shell.read(cx).reader.read(cx).picture_count())
        };
        ui.until("both pictures", |ui| pictures(ui) == 3);
        ui.shot(&format!("two-pages-{theme}"));

        // The page touched is the one the assistant is asked about, and it stays so.
        ui.click_at(point(right.center().x, right.top() + px(20.0)));
        assert_eq!(page(&mut ui), 1);

        // From the end of the left page into the right one.
        let texts = ui.read(|s| s.book.as_ref().unwrap().texts.clone());
        let (a, b) = (texts[0].as_ref().unwrap(), texts[1].as_ref().unwrap());
        let shell = ui.shell.clone();
        let (from, to) = ui.cx.update(|cx| {
            let reader = shell.read(cx).reader.read(cx);
            (reader.place_of(0, a.boxes[2]).unwrap().center(), reader.place_of(1, b.boxes[4]).unwrap().center())
        });
        ui.drag(from, to);
        let sel = ui.read(|s| s.book.as_ref().unwrap().selection.unwrap());
        assert_eq!((sel.from.0, sel.to.0), (0, 1));
        ui.shot(&format!("two-pages-selected-{theme}"));
        ui.act(Action::Cmd(Cmd::ClearSelection));

        ui.press("pagedown");
        assert_eq!(page(&mut ui), 2);
        ui.press("pageup");
        assert_eq!(page(&mut ui), 0);
        ui.act(Action::GoTo(1));
        assert_eq!(page(&mut ui), 1, "a page on the right can be gone to");
        ui.act(Action::Cmd(Cmd::FitPage));
        let whole = place(&mut ui, 1);
        assert!(whole.size.height < px(800.0) && page(&mut ui) == 1, "{whole:?}");
        ui.shot(&format!("two-pages-whole-{theme}"));

        // Back to one, still on the same page.
        ui.press("secondary-2");
        assert_eq!(page(&mut ui), 1);
        assert!(place(&mut ui, 1).top() > place(&mut ui, 0).bottom());
    }
}

/// Stopped half way, a page shows both what it leaves and what it brings.
#[test]
fn pages_turn_like_paper() {
    for theme in ["daylight", "dusk"] {
        for (name, file, two) in [("one", "tides.pdf", false), ("two", "tides.pdf", true), ("text", "tides.epub", false)] {
            let mut ui = start(theme, |s, _| s.two_pages = two);
            ui.open(file);
            let turning = |ui: &mut Ui| {
                let shell = ui.shell.clone();
                ui.cx.update(|cx| shell.read(cx).reader.read(cx).is_turning())
            };
            let hold = |ui: &mut Ui, at: Option<f32>| {
                let shell = ui.shell.clone();
                ui.cx.update(|cx| shell.read(cx).reader.clone().update(cx, |r, _| r.hold_turn = at));
            };
            assert!(!turning(&mut ui), "opening a book turns nothing");
            if !name.contains("text") {
                ui.until("all pictures", |ui| {
                    let shell = ui.shell.clone();
                    ui.cx.update(|cx| shell.read(cx).reader.read(cx).picture_count()) == 3
                });
            }
            let before = ui.shot(&format!("turn-{name}-{theme}-before"));
            for (way, cmd) in [("next", Cmd::NextPage), ("back", Cmd::PrevPage)] {
                hold(&mut ui, Some(0.0));
                ui.act(Action::Cmd(cmd));
                assert!(turning(&mut ui));
                let mut last = ui.shot("turn-start");
                for at in [0.3, 0.5, 0.7] {
                    hold(&mut ui, Some(at));
                    ui.settle();
                    let now = ui.shot(&format!("turn-{name}-{theme}-{way}-{at}"));
                    assert_ne!(now, last, "it moves");
                    last = now;
                }
                hold(&mut ui, None);
                ui.until("the end of the turn", |ui| !turning(ui));
                ui.settle();
                assert_ne!(ui.shot(&format!("turn-{name}-{theme}-{way}-after")), last);
            }
            let after = ui.shot("turn-returned");
            let same = before.pixels().zip(after.pixels()).filter(|(a, b)| a == b).count();
            assert!(same * 1000 > before.pixels().len() * 995, "there and back leaves nothing behind");

            // Not for a place on the pages already shown, nor when it is switched off.
            ui.act(Action::GoTo(0));
            assert!(!turning(&mut ui));
            ui.act(Action::Prefer(Preference::PageFlip(false)));
            hold(&mut ui, Some(0.5));
            ui.act(Action::Cmd(Cmd::NextPage));
            assert!(!turning(&mut ui));
        }
    }
}

#[test]
fn two_pages_need_room() {
    let mut ui = start_sized("dusk", 900.0, 700.0, |s, _| s.two_pages = true);
    ui.open("tides.pdf");
    let paired = |ui: &mut Ui| {
        let shell = ui.shell.clone();
        ui.cx.update(|cx| {
            let reader = shell.read(cx).reader.read(cx);
            let top = |p| reader.place_of(p, [0.0; 4]).unwrap().top();
            (top(0) == top(1), top(1))
        })
    };
    let near_the_top = |y: Pixels| y > px(60.0) && y < px(130.0);
    assert!(!paired(&mut ui).0, "the assistant takes the room");
    assert!(!ui.read(|s| s.book.as_ref().unwrap().room_for_two));
    ui.act(Action::Cmd(Cmd::NextPage));
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1);
    assert!(near_the_top(paired(&mut ui).1));
    ui.press("secondary-j");
    let (both, top) = paired(&mut ui);
    assert!(both, "closing it makes room");
    assert!(near_the_top(top), "the page being read is still in view: {top:?}");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1, "and keeps the place");
    ui.until("the picture of each page", |ui| {
        let shell = ui.shell.clone();
        ui.cx.update(|cx| (0..2).all(|p| shell.read(cx).reader.read(cx).picture_rev(p).is_some()))
    });
    ui.shot("two-pages-room");
    ui.press("secondary-j");
    let (both, top) = paired(&mut ui);
    assert!(!both && near_the_top(top), "and back: {top:?}");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1);
}

#[test]
fn fonts_are_what_was_asked_for_or_alike() {
    let mut ui = start("daylight", |_, _| {});
    let (font, installed) = ui.cx.update(|cx| {
        (style::font_named("Arial", cx).to_string(), cx.global::<style::Fonts>().installed.clone())
    });
    assert!(installed.contains(&font), "{font} is installed");
    assert!(["Arial", "Liberation Sans", "Arimo", "Helvetica", "Nimbus Sans", "Inter"].contains(&font.as_str()), "{font}");
    let before = ui.shot("font-arial");
    ui.act(Action::Prefer(Preference::UiFont("Literata".into())));
    ui.act(Action::Prefer(Preference::UiFontSize(17.0)));
    assert_ne!(before, ui.shot("font-literata"));
}

#[test]
fn clean_text_search_and_menus() {
    let mut ui = start("paper", |_, _| {});
    ui.open("tides.pdf");
    ui.press("ctrl-t");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().face), Face::Text);
    ui.shot("text-face");
    ui.click("Transcribe");
    ui.shot("transcribe-menu");
    ui.press("escape");

    ui.press("ctrl-f");
    ui.type_in("tide");
    assert_eq!(ui.read(|s| s.hits.len()), 5);
    ui.shot("search");
    // Keys pressed in the box must not turn pages or trigger shortcuts.
    ui.press("end");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 0);
    ui.click("Light and look");
    ui.shot("look");
    ui.click("Midnight");
    assert_eq!(ui.read(|s| s.settings.theme.clone()), "midnight");
}

#[test]
fn go_to_a_page_by_number() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    ui.press("ctrl-g");
    ui.type_in("3");
    ui.press("enter");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 2);
    ui.press("left");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1, "the page has the keys again");
}

#[test]
fn model_picker() {
    let mut ui = start("midnight", |_, t| {
        for p in &mut t.providers {
            p.command = "no-such-program".into();
        }
    });
    ui.open("tides.pdf");
    ui.click("Model: Claude");
    std::thread::sleep(Duration::from_millis(300));
    ui.settle();
    let model = |id: &str, name: &str, standard, more| Model {
        id: id.into(),
        name: name.into(),
        efforts: ["low", "medium", "high", "xhigh", "max"].map(String::from).to_vec(),
        standard,
        more,
        ..Model::default()
    };
    let claude = vec![
        model("opus", "Claude Opus 5.5", true, false),
        model("sonnet", "Claude Sonnet 5.5", false, false),
        model("fable", "Claude Fable 5.2", false, false),
        Model { efforts: vec![], ..model("haiku", "Claude Haiku 5.5", false, false) },
        model("claude-opus-5", "Claude Opus 5", false, true),
    ];
    let detail = "codex is not installed. Install Codex (npm i -g @openai/codex), then run: codex login";
    let ready = |models| Status { ready: true, detail: String::new(), models };
    ui.act(Action::ProviderStatus("claude".into(), ready(claude)));
    ui.act(Action::ProviderStatus("ollama".into(), ready(vec![model("qwen3-vl", "qwen3-vl", false, false)])));
    ui.act(Action::ProviderStatus("codex".into(), Status { detail: detail.into(), ..Status::default() }));
    ui.shot("models");
    let now = |ui: &mut Ui| ui.read(|s| (s.settings.provider.clone(), s.model(), s.effort()));
    let is = |p: &str, m: &str, e: &str| (p.to_owned(), m.to_owned(), e.to_owned());
    assert!(ui.shows("Model: Opus 5.5 Medium"), "the usual model has its name");

    ui.click("Claude Sonnet 5.5");
    ui.click("Extra High");
    assert_eq!(now(&mut ui), is("claude", "sonnet", "xhigh"));
    assert!(ui.shows("Model: Sonnet 5.5 Extra High"));

    // The shortcut is for the list, not for the size of the page.
    ui.press("ctrl-4");
    assert_eq!(now(&mut ui), is("claude", "haiku", ""), "a model without levels is sent none");
    ui.shot("models-no-levels");
    ui.press("ctrl-3");
    assert_eq!(now(&mut ui), is("claude", "fable", "xhigh"), "the level is still known");

    assert!(!ui.shows("Claude Opus 5"));
    ui.click("Show more");
    assert!(ui.shows("Claude Opus 5"));

    // A star keeps a model without choosing it.
    ui.click("Add to favorites: Claude Opus 5.5");
    assert_eq!(now(&mut ui).1, "fable");
    ui.click("Favorites");
    assert!(ui.shows("Claude Opus 5.5") && !ui.shows("Claude Sonnet 5.5"));
    ui.shot("models-favorites");
    ui.click("Remove from favorites: Claude Opus 5.5");
    assert!(ui.read(|s| s.settings.favorites.is_empty()));

    // Looking at a provider does not choose it.
    ui.click("GPT (Codex)");
    ui.shot("models-setup");
    assert_eq!(now(&mut ui).0, "claude");

    ui.type_in("qwen");
    ui.shot("models-search");
    ui.press("enter");
    assert_eq!(now(&mut ui), is("ollama", "qwen3-vl", ""));
    assert!(!ui.shows("Search models"), "enter closes the list");
    ui.shot("models-closed");
}

#[test]
fn model_picker_fits_a_small_window() {
    let mut ui = start_sized("daylight", 640.0, 480.0, |_, t| {
        for p in &mut t.providers {
            p.command = "no-such-program".into();
        }
    });
    ui.click("Model: Claude");
    ui.shot("models-small");
    assert!(ui.shows("Reasoning") || ui.shows("Medium"));
    ui.press("escape");
    assert!(!ui.shows("Search models"));
}

#[test]
fn typing_and_sending_a_question() {
    let mut ui = start("dusk", |_, t| t.providers[0].command = "no-such-program".into());
    ui.open("tides.pdf");
    ui.press("ctrl-l");
    ui.type_in("What is a neap tide?");
    assert_eq!(ui.read(|s| s.chat.draft.clone()), "What is a neap tide?");
    ui.press("enter");
    assert_eq!(ui.read(|s| (s.chat.draft.clone(), s.chat.messages.len())), (String::new(), 2));
    ui.shot("sent");
}

#[test]
fn epub_and_scan() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.epub");
    ui.shot("epub");
    ui.drag(point(px(120.0), px(200.0)), point(px(420.0), px(206.0)));
    assert!(!ui.selected().is_empty(), "text in a flowing book can be selected");
    ui.press("right");
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1);
    ui.shot("epub-2");
    ui.open("scan.pdf");
    ui.press("ctrl-t");
    assert!(ui.shows("Transcribe this page"));
    ui.shot("scan-text");
}

#[test]
fn small_window() {
    let mut ui = start_sized("daylight", 640.0, 480.0, |s, _| s.sidebar_open = true);
    ui.open("tides.pdf");
    let panels = |ui: &mut Ui| ui.read(|s| (s.settings.sidebar_open, s.settings.assistant_open));
    assert_eq!(panels(&mut ui), (false, true), "one panel gives way");
    ui.shot("small");
    // Whichever one is asked for last is the one that stays.
    for (cmd, want) in [
        (Cmd::ToggleSidebar, (true, false)),
        (Cmd::ToggleAssistant, (false, true)),
        (Cmd::ToggleSidebar, (true, false)),
    ] {
        ui.act(Action::Cmd(cmd));
        assert_eq!(panels(&mut ui), want);
    }
    ui.act(Action::Cmd(Cmd::Settings));
    ui.shot("small-settings");
}

/// A model on this computer that answers every question with one map.
fn fake_model(answer: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let (tx, asked) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let _ = tx.send(String::from_utf8(body).unwrap());
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).unwrap();
            for line in answer.split_inclusive('\n') {
                let piece = serde_json::json!({"choices": [{"delta": {"content": line}}]});
                // The reader may have stopped listening.
                if write!(stream, "data: {piece}\n\n").and_then(|()| stream.flush()).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            let _ = stream.write_all(b"data: [DONE]\n\n");
        }
    });
    (url, asked)
}

#[test]
fn a_roadmap_from_the_button_to_the_page() {
    let (url, asked) = fake_model(include_str!("../crates/roadmap/tests/tides.mmd"));
    for theme in ["dusk", "daylight"] {
        let mut ui = start(theme, |s, t| {
            s.provider = "ollama".into();
            s.models.insert("ollama".into(), "test".into());
            t.providers.iter_mut().find(|p| p.id == "ollama").unwrap().base_url = url.clone();
        });
        assert!(!ui.shows("Roadmap (Ctrl+M)"), "it needs a book");
        ui.open("tides.pdf");
        assert!(!ui.shows("Roadmap tab"));
        ui.click("Roadmap (Ctrl+M)");
        assert!(ui.shows("Roadmap tab") && ui.shows("Generate"));
        ui.shot(&format!("roadmap-empty-{theme}"));

        ui.click("Generate");
        ui.until("the first topics", |ui| ui.shows("Two bulges"));
        ui.shot(&format!("roadmap-drawing-{theme}"));
        ui.until("the whole map", |ui| ui.shows("Copy as Mermaid"));
        assert!(ui.shows("Whole book · From 3 of 3 pages · Ollama"));
        assert!(asked.recv().unwrap().contains("Draw a roadmap of the whole book"));
        ui.shot(&format!("roadmap-{theme}"));
        ui.click("See all of it");
        ui.shot(&format!("roadmap-whole-{theme}"));

        // Moving the map is not choosing a topic; a click on one is.
        let at = |ui: &mut Ui| ui.with(|w, _| w.find_all_by_label("Neap tides")[0].bounds().center());
        let before = at(&mut ui);
        ui.drag(before, before + point(px(-60.0), px(20.0)));
        assert_eq!(at(&mut ui), before + point(px(-60.0), px(20.0)));
        assert!(ui.shows("Generate"), "the map is still in front");
        ui.click("Neap tides");
        assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), 1);
        assert!(ui.shows("Generate") && ui.shows("Page"), "the book went there, beside the map");
        ui.shot(&format!("roadmap-beside-{theme}"));

        // In the reader's own words.
        ui.click("Whole book");
        ui.shot(&format!("roadmap-picker-{theme}"));
        ui.click("Ask for something");
        ui.type_in("only the neap tides");
        ui.shot(&format!("roadmap-ask-{theme}"));
        ui.press("enter");
        ui.until("the second map", |ui| ui.shows("Earlier roadmaps"));
        assert!(asked.recv().unwrap().contains("only the neap tides"));

        // The wand puts it away and brings it back.
        ui.press("ctrl-m");
        assert!(!ui.shows("Generate") && ui.shows("Roadmap tab"));
        ui.press("ctrl-m");
        assert!(ui.shows("Generate") && ui.shows("Page"));
        ui.click("Close the roadmap");
        assert!(!ui.shows("Roadmap tab"));
    }
}

#[test]
fn a_roadmap_can_be_stopped_or_fail() {
    let (url, _asked) = fake_model("I would rather not.");
    let mut ui = start("dusk", |s, t| {
        s.provider = "ollama".into();
        s.models.insert("ollama".into(), "test".into());
        t.providers.iter_mut().find(|p| p.id == "ollama").unwrap().base_url = url;
    });
    ui.open("tides.epub");
    ui.press("ctrl-m");
    ui.click("Whole book");
    ui.shot("roadmap-picker");
    ui.click("The Tidal Clock");
    ui.shot("roadmap-chapter");
    ui.click("Generate");
    ui.until("what went wrong", |ui| {
        ui.shows("The model did not answer with a flowchart. It said: I would rather not.")
    });
    ui.shot("roadmap-trouble");
    ui.click("Generate");
    if ui.shows("Stop") {
        ui.click("Stop");
    }
    ui.until("rest", |ui| ui.shows("Generate"));

    // Another book has nothing to do with this map.
    ui.open("tides.pdf");
    assert!(!ui.shows("Roadmap tab"));
}

#[test]
fn tabs_can_be_dragged_apart_and_together() {
    let mut ui = start("daylight", |_, _| {});
    ui.open("tides.pdf");
    ui.click("Roadmap (Ctrl+M)");
    let at = |ui: &mut Ui, name: &str| ui.with(|w, _| w.find_all_by_label(name)[0].bounds().center());
    let both = |ui: &mut Ui| ui.shows("Page") && ui.shows("Generate");
    let (book, map) = (at(&mut ui, "Book tab"), at(&mut ui, "Roadmap tab"));
    assert!(both(&mut ui) && book.x < map.x, "the book is on the left");

    // Each to the other side.
    ui.drag(map, point(px(100.0), px(500.0)));
    assert!(both(&mut ui) && at(&mut ui, "Roadmap tab").x < at(&mut ui, "Book tab").x);
    let from = at(&mut ui, "Book tab");
    ui.drag(from, point(px(100.0), px(500.0)));
    assert!(both(&mut ui) && at(&mut ui, "Book tab").x < at(&mut ui, "Roadmap tab").x);

    // Onto its own bar does nothing. Onto the other makes two tabs of them.
    let from = at(&mut ui, "Roadmap tab");
    ui.drag(from, from + point(px(120.0), px(0.0)));
    assert!(both(&mut ui));
    ui.drag(from, point(px(300.0), from.y));
    assert!(!ui.shows("Page") && ui.shows("Generate"));
    ui.shot("panes-tabs");
    ui.click("Book tab");
    assert!(ui.shows("Page") && !ui.shows("Generate"));
    ui.click("Roadmap tab");
    // Going to a page shows it, as the map is in its way.
    ui.act(Action::Cmd(Cmd::LastPage));
    assert!(ui.shows("Page") && !ui.shows("Generate"));

    // Dragged out again, and with the button.
    let from = at(&mut ui, "Roadmap tab");
    let to = point(px(700.0), px(500.0));
    ui.with(|w, cx| {
        w.pointer_move(from, None, cx);
        w.pointer_down(from, MouseButton::Left, cx);
        w.pointer_move(from + (to - from) * 0.5, Some(MouseButton::Left), cx);
        w.pointer_move(to, Some(MouseButton::Left), cx);
    });
    ui.settle();
    ui.shot("panes-dragging");
    ui.with(|w, cx| w.pointer_up(to, MouseButton::Left, cx));
    ui.settle();
    assert!(both(&mut ui));
    ui.click("Show as tabs");
    assert!(!both(&mut ui));
    ui.click("Side by side");
    assert!(both(&mut ui));

    // The edge between them moves.
    let edge = at(&mut ui, "Roadmap tab");
    let left = ui.with(|w, _| w.find_all_by_label("Roadmap tab")[0].bounds().left());
    ui.drag(point(left - px(3.0), px(500.0)), point(left - px(103.0), px(500.0)));
    let moved = edge.x - at(&mut ui, "Roadmap tab").x;
    assert!((moved - px(100.0)).abs() < px(6.0), "{moved:?}");
    ui.click("Close the roadmap");
    assert!(ui.shows("Page") && !ui.shows("Roadmap tab"));
}

#[test]
fn a_narrow_window_shows_one_at_a_time() {
    let mut ui = start_sized("daylight", 640.0, 480.0, |_, _| {});
    ui.open("tides.pdf");
    ui.press("ctrl-m");
    assert!(ui.shows("Generate") && !ui.shows("Page"));
    assert!(!ui.shows("Side by side"), "there is no room for that");
    ui.shot("panes-narrow");
    // Room again.
    ui.act(Action::Cmd(Cmd::ToggleAssistant));
    assert!(ui.shows("Generate") && ui.shows("Page"));
}

// Editing a PDF

/// Open a private copy of a fixture, as the edited copy appears beside it.
fn open_own(ui: &mut Ui, test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("txtpromto-ui-{}-{test}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tides.pdf");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tides.pdf"), &path).unwrap();
    // An absolute path replaces the folder it is joined to.
    ui.open(path.to_str().unwrap());
    dir
}

impl Ui {
    fn words(&mut self, page: usize) -> String {
        self.read(|s| s.book.as_ref().unwrap().texts[page].as_ref().unwrap().chars.iter().collect())
    }

    /// Drag over some words on the page.
    fn mark_out(&mut self, page: usize, words: &str) {
        let text = self.read(|s| s.book.as_ref().unwrap().texts[page].as_ref().unwrap().clone());
        let range = txtpromto::doc::find(&text.chars, words)[0].clone();
        let shell = self.shell.clone();
        let (a, z) = self.cx.update(|cx| {
            let reader = shell.read(cx).reader.read(cx);
            let at = |i: usize| reader.place_of(page, text.boxes[i]).unwrap();
            (at(range.start), at(range.end - 1))
        });
        self.drag(point(a.left() + px(0.5), a.center().y), point(z.right() - px(0.5), z.center().y));
        assert_eq!(self.selected(), words);
    }

    #[track_caller]
    fn edit_done(&mut self) {
        self.until("the edit", |ui| ui.read(|s| {
            let e = &s.book.as_ref().unwrap().edit;
            e.waiting.is_none() && e.saved
        }));
        self.until("the new picture", |ui| {
            let shell = ui.shell.clone();
            let shown = ui.read(|s| s.book.as_ref().unwrap().edit.shown);
            ui.cx.update(|cx| shell.read(cx).reader.read(cx).picture_rev(0)) == Some(shown)
        });
        self.settle();
    }
}

#[test]
fn text_in_a_pdf_can_be_changed() {
    let mut ui = start("daylight", |_, _| {});
    let dir = open_own(&mut ui, "text");
    let original = std::fs::read(dir.join("tides.pdf")).unwrap();
    ui.mark_out(0, "tidal clock does");
    ui.shot("edit-tools");
    ui.click("Edit Text");
    ui.until("the look of the text", |ui| {
        ui.read(|s| s.book.as_ref().unwrap().edit.form.as_ref().is_some_and(|f| f.base.is_some()))
    });
    ui.shot("edit-form");
    // The box has the keyboard, with the words in it.
    ui.press("ctrl-a");
    ui.type_in("water clock does");
    ui.press("ctrl-enter");
    ui.edit_done();
    assert!(ui.words(0).contains("A water clock does not"), "{}", ui.words(0));
    assert!(ui.read(|s| s.notice.clone()).unwrap().contains("tides (edited).pdf"));
    ui.shot("edit-applied");
    assert_eq!(std::fs::read(dir.join("tides.pdf")).unwrap(), original);
    assert!(dir.join("tides (edited).pdf").exists());

    // The keys belong to the page again.
    ui.press("ctrl-z");
    ui.edit_done();
    assert!(ui.words(0).contains("A tidal clock"), "{}", ui.words(0));
    ui.press("ctrl-y");
    ui.edit_done();
    assert!(ui.words(0).contains("A water clock"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_font_and_size_of_chosen_words_can_be_changed() {
    let mut ui = start("dusk", |_, _| {});
    let dir = open_own(&mut ui, "font");
    ui.mark_out(0, "tidal clock does");
    ui.press("f2");
    ui.until("the look of the text", |ui| {
        ui.read(|s| s.book.as_ref().unwrap().edit.form.as_ref().is_some_and(|f| f.base.is_some()))
    });
    let size = |ui: &mut Ui| ui.read(|s| s.book.as_ref().unwrap().edit.form.as_ref().unwrap().look.size);
    let before = size(&mut ui);
    ui.click("Bold");
    ui.click("Red text");
    ui.click("Font");
    ui.shot("edit-fonts");
    ui.type_in("Mono");
    ui.shot("edit-fonts-found");
    ui.press("enter");
    ui.shot("edit-form-style");
    let look = ui.read(|s| s.book.as_ref().unwrap().edit.form.as_ref().unwrap().look);
    assert!(look.bold && look.color == [200, 30, 30] && look.family != txtpromto::doc::edit::Family::Own, "{look:?}");
    ui.click("Font size");
    ui.press("ctrl-a");
    ui.type_in("18");
    assert_eq!(size(&mut ui), 18.0, "it was {before}");
    ui.click("Apply");
    ui.edit_done();
    ui.shot("edit-font-applied");
    let boxes = ui.read(|s| s.book.as_ref().unwrap().texts[0].as_ref().unwrap().clone());
    let at = |w: &str| boxes.boxes[txtpromto::doc::find(&boxes.chars, w)[0].start];
    let (new, old) = (at("tidal"), at("Sailors"));
    assert!(new[3] - new[1] > (old[3] - old[1]) * 1.2, "{new:?} {old:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn marks_comments_and_new_text_from_the_bar() {
    let mut ui = start("paper", |_, _| {});
    let dir = open_own(&mut ui, "marks");
    ui.press("ctrl-shift-e");
    assert!(ui.shows("Close the editing tools"));
    ui.click("Mark in green");
    ui.mark_out(0, "tidal clock does");
    ui.press("ctrl-shift-h");
    ui.edit_done();
    ui.mark_out(0, "Sailors");
    ui.press("ctrl-shift-m");
    ui.shot("edit-comment-form");
    ui.type_in("Which sailors?");
    ui.click("Add");
    ui.edit_done();
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().texts[0].as_ref().unwrap().notes.len()), 1);
    assert!(ui.shows("Which sailors?"));

    ui.press("ctrl-shift-t");
    ui.shot("edit-placing");
    let shell = ui.shell.clone();
    let spot = ui.cx.update(|cx| shell.read(cx).reader.read(cx).place_of(0, [60.0, 260.0, 61.0, 261.0]).unwrap());
    ui.click_at(spot.origin);
    ui.type_in("A line of my own");
    ui.shot("edit-new-text");
    ui.press("ctrl-enter");
    ui.edit_done();
    ui.shot("edit-marks-and-text");
    assert!(ui.words(0).contains("A line of my own"), "{}", ui.words(0));

    ui.click("Turn Page Right");
    ui.edit_done();
    assert_eq!(ui.read(|s| s.book.as_ref().unwrap().info.sizes[0]), [595.0, 420.0]);
    ui.shot("edit-turned");

    // Escape puts the form away and nothing is written.
    ui.press("ctrl-shift-t");
    ui.press("escape");
    assert!(!ui.read(|s| s.book.as_ref().unwrap().edit.placing));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_ready_update_shows_in_the_title_bar_and_settings() {
    for width in [1280.0, 700.0] {
        let mut ui = start_sized("daylight", width, 800.0, |_, _| {});
        assert!(!ui.shows("Restart to Update"));
        ui.act(Action::Upgrade(Phase::Ready { version: "9.0.0".into(), file: "/x/setup".into() }));
        ui.shot(&format!("update-ready-{width}"));
        assert!(ui.shows("Restart to Update"));
        ui.act(Action::Cmd(Cmd::Settings));
        ui.shot(&format!("update-settings-{width}"));
        ui.act(Action::CloseDialog);
        ui.click("Restart to Update");
        assert!(ui.read(|s| matches!(s.upgrade.phase, Phase::Installing { .. })));
        assert!(!ui.shows("Restart to Update"));
    }
}

/// As in a book, a click on the right of the page goes on to the next one, and
/// on the left back to the one before. A double-click chooses a word instead.
#[test]
fn a_click_at_the_side_turns_the_page() {
    for file in ["tides.pdf", "tides.epub"] {
        let mut ui = start("daylight", |_, _| {});
        ui.open(file);
        let page = |ui: &mut Ui| ui.read(|s| s.book.as_ref().map(|b| b.page));
        let area = ui.with(|window, _| window.find_all_by_label("Page").last().expect("a page").bounds());
        let at = |x: f32| point(area.left() + area.size.width * x, area.center().y);
        let start = page(&mut ui);

        ui.with(|window, cx| {
            for _ in 0..2 {
                window.pointer_down(at(0.8), MouseButton::Left, cx);
                window.pointer_up(at(0.8), MouseButton::Left, cx);
            }
        });
        ui.settle();
        ui.settle();
        assert_eq!(page(&mut ui), start, "{file}: a double-click turns nothing");
        ui.act(Action::Select(None));

        ui.click_at(at(0.9));
        ui.until("the next page", |ui| page(ui) == start.map(|p| p + 1));
        ui.until("the end of the turn", |ui| {
            let shell = ui.shell.clone();
            !ui.cx.update(|cx| shell.read(cx).reader.read(cx).is_turning())
        });
        ui.settle();
        ui.settle();

        ui.click_at(at(0.1));
        ui.until("the page before", |ui| page(ui) == start);
        ui.until("the end of the turn", |ui| {
            let shell = ui.shell.clone();
            !ui.cx.update(|cx| shell.read(cx).reader.read(cx).is_turning())
        });

        // Turning sideways, scrolling never leaves the page; upward, it goes on.
        let wheel = |ui: &mut Ui| {
            ui.with(|window, cx| {
                let event = ScrollEvent {
                    position: area.center(),
                    delta: ScrollDelta::Pixels(point(px(0.0), px(-4000.0))),
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::Scroll(event), cx);
            });
            ui.settle();
            ui.settle();
        };
        if file.ends_with(".pdf") {
            wheel(&mut ui);
            assert_eq!(page(&mut ui), start, "sideways, the wheel stays on the page");
            ui.act(Action::Cmd(Cmd::TurnUpward));
            wheel(&mut ui);
            let now = page(&mut ui);
            assert_ne!(now, start, "upward, the wheel goes on to the next pages");
            ui.click_at(at(0.9));
            ui.settle();
            ui.settle();
            assert_eq!(page(&mut ui), now, "upward, a click turns nothing");
        }
    }
}

/// A bookmark shows on its page, at the size chosen, and a click takes it off
/// without turning the page.
#[test]
fn a_bookmark_is_shown_and_clicked_away() {
    for file in ["tides.pdf", "tides.epub"] {
        let mut ui = start("daylight", |_, _| {});
        ui.open(file);
        let spots = |ui: &mut Ui| {
            let shell = ui.shell.clone();
            ui.cx.update(|cx| shell.read(cx).reader.read(cx).bookmark_spots())
        };
        assert!(spots(&mut ui).is_empty(), "{file}: no bookmark yet");
        ui.act(Action::Cmd(Cmd::ToggleBookmark));
        ui.settle();
        let usual = spots(&mut ui);
        assert_eq!(usual.len(), 1, "{file}: the page shows its bookmark");

        ui.act(Action::Prefer(Preference::BookmarkSize(1.6)));
        ui.settle();
        let big = spots(&mut ui)[0];
        assert!(big.size.width > usual[0].size.width * 1.4, "{file}: bigger when chosen");

        let page = ui.read(|s| s.book.as_ref().unwrap().page);
        ui.click_at(big.center());
        ui.settle();
        ui.settle();
        assert!(ui.read(|s| s.book.as_ref().unwrap().bookmarks.is_empty()), "{file}: clicked away");
        assert_eq!(ui.read(|s| s.book.as_ref().unwrap().page), page, "{file}: and the page stays");
        assert!(spots(&mut ui).is_empty());
    }
}

/// How much neighbouring pixels differ, from left to right, around a point.
fn sharpness(img: &image::RgbaImage, x: u32, y: u32, half: u32) -> u64 {
    let light = |x, y| i64::from(img.get_pixel(x, y)[1]);
    let area = (y - half..y + half).flat_map(|y| (x - half..x + half).map(move |x| (x, y)));
    area.map(|(x, y)| light(x, y).abs_diff(light(x + 1, y))).sum()
}

#[test]
fn holding_ctrl_magnifies_here_and_blurs_the_rest() {
    // Text that wraps, in several styles, and enough of it to fill the window.
    let dir = std::env::temp_dir().join(format!("txtpromto-lens-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let words = "The moon pulls **hardest** on the water nearest to it, less on the *Earth itself*, and least on the water behind, so the far ocean is `left behind` and a second bulge appears there.";
    let long = dir.join("long.md");
    std::fs::write(&long, format!("# The Tidal Clock\n\n{}", format!("{words} {words}\n\n- {words}\n\n").repeat(4))).unwrap();
    for (book, name, theme) in [("tides.pdf", "pdf", "daylight"), (long.to_str().unwrap(), "text", "dusk")] {
        let mut ui = start(theme, |s, _| s.assistant_open = false);
        ui.open(book);
        let at = point(px(560.0), px(330.0));
        ui.with(|window, cx| window.pointer_move(at, None, cx));
        let before = ui.shot(&format!("lens-{name}-before"));

        ui.hold(CTRL);
        ui.frame();
        assert!(!ui.lens(), "a shortcut does not flash it");
        ui.settle();
        ui.settle();
        assert!(ui.lens());
        let during = ui.shot(&format!("lens-{name}"));
        let k = during.width() as f32 / 1280.0;
        let sharp = |img, x: f32, y: f32| sharpness(img, (x * k) as u32, (y * k) as u32, (50.0 * k) as u32);
        assert!(sharp(&during, 560.0, 330.0) > 2 * sharp(&during, 860.0, 487.0), "{book}: clear in the glass only");
        assert!(3 * sharp(&during, 860.0, 487.0) < sharp(&before, 860.0, 487.0), "{book}: blurred outside");

        // The glass goes where the pointer goes.
        ui.with(|window, cx| window.pointer_move(point(px(860.0), px(487.0)), None, cx));
        ui.settle();
        let moved = ui.shot(&format!("lens-{name}-moved"));
        assert!(sharp(&moved, 860.0, 487.0) > 2 * sharp(&moved, 560.0, 330.0), "{book}: it follows the pointer");

        ui.with(|window, cx| window.pointer_move(at, None, cx));
        ui.hold(Modifiers::none());
        ui.settle();
        assert!(!ui.lens());
        assert_eq!(before, ui.shot(&format!("lens-{name}-after")), "{book}: nothing is left of it");
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_lens_waits_while_a_page_turns() {
    for (book, name) in [("tides.pdf", "pdf"), ("tides.epub", "text")] {
        let mut ui = start("dusk", |s, _| s.assistant_open = false);
        ui.open(book);
        ui.with(|window, cx| window.pointer_move(point(px(560.0), px(330.0)), None, cx));
        let hold_turn = |ui: &mut Ui, at: Option<f32>| {
            let shell = ui.shell.clone();
            ui.cx.update(|cx| shell.read(cx).reader.clone().update(cx, |r, _| r.hold_turn = at));
        };
        let turning = |ui: &mut Ui| {
            let shell = ui.shell.clone();
            ui.cx.update(|cx| shell.read(cx).reader.read(cx).is_turning())
        };
        // One that arrives later would show in the second picture only.
        if name == "pdf" {
            ui.until("all pictures", |ui| {
                let shell = ui.shell.clone();
                ui.cx.update(|cx| shell.read(cx).reader.read(cx).picture_count()) == 3
            });
        }
        hold_turn(&mut ui, Some(0.5));
        ui.act(Action::Cmd(Cmd::NextPage));
        ui.settle();
        assert!(turning(&mut ui));
        // Not the right edge, where the scrollbar fades away meanwhile.
        let page = |img: image::RgbaImage| {
            let (w, h) = img.dimensions();
            image::imageops::crop_imm(&img, 0, 0, w * 19 / 20, h).to_image()
        };
        let plain = page(ui.shot(&format!("lens-turn-{name}-plain")));
        ui.hold(CTRL);
        ui.settle();
        ui.settle();
        assert!(ui.lens() && turning(&mut ui));
        assert!(plain == page(ui.shot(&format!("lens-turn-{name}-held"))), "{book}: the turn is shown as it is");

        hold_turn(&mut ui, Some(1.0));
        ui.settle();
        assert!(!turning(&mut ui) && ui.lens());
        let glass = page(ui.shot(&format!("lens-turn-{name}-after")));
        ui.hold(Modifiers::none());
        ui.settle();
        assert!(glass != page(ui.shot(&format!("lens-turn-{name}-gone"))), "{book}: the glass came back after it");
    }
}

#[test]
fn a_shortcut_puts_the_lens_away() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    ui.with(|window, cx| window.pointer_move(point(px(400.0), px(330.0)), None, cx));
    ui.hold(CTRL);
    ui.press("ctrl-j");
    ui.settle();
    assert!(!ui.lens(), "Ctrl is still down, but was meant for the shortcut");
    ui.hold(Modifiers::none());
    ui.hold(CTRL);
    ui.settle();
    ui.settle();
    assert!(ui.lens());
    ui.press("ctrl-j");
    assert!(!ui.lens());
}

#[test]
fn the_wheel_zooms_without_the_lens_and_moves_the_page_under_it() {
    let mut ui = start("dusk", |_, _| {});
    ui.open("tides.pdf");
    let at = point(px(400.0), px(330.0));
    ui.with(|window, cx| window.pointer_move(at, None, cx));
    let wheel = |ui: &mut Ui| {
        let delta = ScrollDelta::Pixels(point(px(0.0), px(-60.0)));
        let event = ScrollEvent { position: at, delta, modifiers: CTRL, ..Default::default() };
        ui.with(|window, cx| {
            window.dispatch_event(event.to_platform_input(), cx);
        });
        ui.settle();
        ui.settle();
    };
    let now = |ui: &mut Ui| {
        let shell = ui.shell.clone();
        let scale = ui.read(|s| s.book.as_ref().unwrap().scale);
        (scale, ui.cx.update(|cx| shell.read(cx).reader.read(cx).place_of(0, [0.0; 4]).unwrap().top()))
    };
    let (scale, _) = now(&mut ui);
    ui.hold(CTRL);
    wheel(&mut ui);
    let (smaller, top) = now(&mut ui);
    assert!(smaller < scale, "Ctrl and the wheel still zoom");
    assert!(!ui.lens(), "and do not bring up the lens");

    ui.hold(Modifiers::none());
    ui.hold(CTRL);
    ui.settle();
    ui.settle();
    assert!(ui.lens());
    wheel(&mut ui);
    let (same, higher) = now(&mut ui);
    assert!(ui.lens() && same == smaller && higher < top, "{same} {smaller} {higher:?} {top:?}");
}

#[test]
fn the_update_popup_closes_by_hand_or_after_a_minute() {
    let ready = || Action::Upgrade(Phase::Ready { version: "9.0.0".into(), file: "/x/setup".into() });
    let (new, forgotten) = ("Hey, there's a new update", "Hey, don't forget to update");
    for theme in ["midnight", "daylight"] {
        let mut ui = start(theme, |_, _| {});
        ui.act(ready());
        assert!(ui.shows(new));
        ui.shot(&format!("update-popup-new-{theme}"));
        let popup = ui.with(|window, _| window.find_all_by_label(new)[0].bounds());
        assert!(popup.right() < px(400.0) && popup.top() > px(600.0), "in the bottom left corner: {popup:?}");
        ui.click("Close");
        assert!(!ui.shows(new));

        // The arrow stays, just left of the button for the look.
        ui.shot(&format!("update-popup-closed-{theme}"));
        let (arrow, look) = ui.with(|window, _| {
            let at = |name| window.find_all_by_label(name)[0].bounds();
            (at("Restart to Update"), at("Light and look"))
        });
        let gap = look.left() - arrow.right();
        assert!(gap >= px(0.0) && gap < px(12.0), "beside it: {arrow:?} {look:?}");

        ui.act(Action::UpdateDue);
        assert!(ui.shows(forgotten));
        ui.shot(&format!("update-popup-forgotten-{theme}"));
        ui.cx.advance_clock(Duration::from_secs(55));
        ui.settle();
        assert!(ui.shows(forgotten));
        ui.cx.advance_clock(Duration::from_secs(6));
        ui.settle();
        assert!(!ui.shows(forgotten));
    }

    // In a narrow window a notice does not cover it.
    let mut ui = start_sized("daylight", 700.0, 600.0, |_, _| {});
    ui.act(ready());
    ui.act(Action::Notice("Something else happened.".into()));
    ui.shot("update-popup-narrow");
    ui.click("Close");
    assert!(!ui.shows(new));
}

#[test]
fn what_is_new_shows_after_an_update() {
    for (theme, h) in [("midnight", 800.0), ("daylight", 480.0)] {
        let mut ui = start_sized(theme, 1280.0, h, |s, _| {
            s.last_version = "0.1.0".into();
            s.notes_seen = txtpromto::news::news().len() - 2;
        });
        ui.act(Action::Started("0.2.0".into()));
        assert_eq!(ui.read(|s| s.dialog), Some(Dialog::WhatsNew(2)));
        ui.shot(&format!("whats-new-{theme}"));
        ui.click("Close");
        assert_eq!(ui.read(|s| s.dialog), None);

        // All of it, from the menu. It must fit a low window too.
        ui.act(Action::Cmd(Cmd::WhatsNew));
        let top = ui.shot(&format!("whats-new-all-{theme}"));
        let at = point(px(640.0), px(h / 2.0));
        ui.with(|window, cx| {
            window.pointer_move(at, None, cx);
            let delta = ScrollDelta::Pixels(point(px(0.0), px(-2000.0)));
            let event = ScrollEvent { position: at, delta, ..Default::default() };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        ui.settle();
        // Left of the scrollbar.
        let words = |img: &image::RgbaImage| {
            let k = img.width() / 1280;
            image::imageops::crop_imm(img, 400 * k, 0, 440 * k, img.height()).to_image()
        };
        assert!(words(&top) != words(&ui.shot(&format!("whats-new-end-{theme}"))), "it scrolls");
        ui.press("escape");
        assert_eq!(ui.read(|s| s.dialog), None);
    }
}
