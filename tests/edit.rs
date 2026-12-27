//! Editing PDFs: what lands on the page, and that the original is left alone.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use txtpromto::color::{Picture, Rgb};
use txtpromto::doc::{
    self, PageText,
    edit::{Edit, Family, Look, Mark, Restyle},
    fonts,
    engine::{Edited, Engine, FromEngine, Shot, Tint, ToEngine},
};

struct Desk {
    engine: Engine,
    rx: Receiver<FromEngine>,
    dir: PathBuf,
    file: PathBuf,
    pages: Vec<PageText>,
    edits: Vec<Edit>,
    rev: u64,
}

impl Drop for Desk {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

impl Desk {
    /// Open a private copy of a file, as the edited copy appears beside it.
    fn open(test: &str, file: &Path) -> Self {
        let dir = std::env::temp_dir().join(format!("txtpromto-edit-{}-{test}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Book.pdf");
        std::fs::copy(file, &path).unwrap();
        let (tx, rx) = channel();
        let engine = Engine::start(move |m| drop(tx.send(m)));
        let mut d = Self { engine, rx, dir, file: path.clone(), pages: vec![], edits: vec![], rev: 0 };
        d.load(&path);
        d
    }

    fn tides(test: &str) -> Self {
        Self::open(test, &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tides.pdf"))
    }

    fn next(&self) -> FromEngine {
        self.rx.recv_timeout(Duration::from_secs(30)).expect("the engine answers")
    }

    fn load(&mut self, path: &Path) {
        self.engine.send(ToEngine::Open(path.to_owned()));
        loop {
            match self.next() {
                FromEngine::Opened(_, r) => self.pages = vec![PageText::default(); r.unwrap().len()],
                FromEngine::Text(_, i, t) => {
                    self.pages[i] = t;
                    if i + 1 == self.pages.len() {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    fn send(&mut self) -> Result<Edited, String> {
        self.rev += 1;
        self.engine.send(ToEngine::Edit { rev: self.rev, edits: self.edits.clone() });
        loop {
            if let FromEngine::Edited(_, rev, r) = self.next() {
                assert_eq!(rev, self.rev);
                let e = *r?;
                for (i, t) in &e.texts {
                    self.pages[*i] = t.clone();
                }
                return Ok(e);
            }
        }
    }

    fn apply(&mut self, e: Edit) -> Edited {
        self.edits.push(e);
        self.send().unwrap()
    }

    fn retype(&mut self, page: usize, old: &str, new: &str, style: Restyle) -> Edited {
        let range = self.find(page, old);
        self.apply(Edit::Retype { page, range, text: new.into(), style })
    }

    fn find(&self, page: usize, what: &str) -> std::ops::Range<usize> {
        doc::find(&self.pages[page].chars, what).first().unwrap_or_else(|| panic!("{what:?} in {}", self.text(page))).clone()
    }

    fn text(&self, page: usize) -> String {
        self.pages[page].chars.iter().collect()
    }

    fn at(&self, page: usize, what: &str) -> [f32; 4] {
        self.pages[page].boxes[self.find(page, what).start]
    }

    fn flush(&self) {
        let (tx, rx) = channel();
        self.engine.send(ToEngine::Flush(tx));
        rx.recv_timeout(Duration::from_secs(30)).unwrap();
    }

    fn shot(&self, page: usize) -> Picture {
        let tint = Tint { paper: Rgb::WHITE, ink: Rgb(0, 0, 0) };
        self.engine.send(ToEngine::Want(vec![Shot { page, width: 840, tint, rev: self.rev }]));
        loop {
            if let FromEngine::Shot(_, _, img) = self.next() {
                return img;
            }
        }
    }

    /// Keep a picture when TXTPROMTO_SHOTS names a folder.
    fn keep(&self, page: usize, name: &str) {
        if let Ok(dir) = std::env::var("TXTPROMTO_SHOTS") {
            let img = self.shot(page);
            let path = Path::new(&dir).join(format!("{name}.png"));
            image::save_buffer(path, &img.rgba, img.width, img.height, image::ColorType::Rgba8).unwrap();
        }
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.3
}

const PLAIN: Restyle = Restyle { family: None, bold: None, italic: None, size: None, color: None };

#[test]
fn a_word_is_replaced_and_the_rest_stays_put() {
    let mut d = Desk::tides("word");
    let before = d.pages[0].clone();
    let e = d.retype(0, "hours", "days", PLAIN);
    assert_eq!(e.remark, None);
    assert!(d.text(0).contains("A tidal clock does not count days. It counts the slow\nswing of"), "{}", d.text(0));
    // Words before the change and on other lines have not moved.
    let old = |w: &str| before.boxes[doc::find(&before.chars, w)[0].start];
    for word in ["tidal clock does", "count", "swing", "appointments"] {
        let (a, b) = (old(word), d.at(0, word));
        assert!(close(a[0], b[0]) && close(a[1], b[1]), "{word}: {a:?} {b:?}");
    }
    // "days." is drawn with letters the page has, so the line closes up.
    assert!(d.at(0, "It counts")[0] < old("It counts")[0]);
    d.keep(0, "edit-word");
}

#[test]
fn the_original_is_untouched_and_each_edit_reaches_the_copy() {
    let mut d = Desk::tides("copy");
    let original = std::fs::read(&d.file).unwrap();
    d.retype(0, "Sailors", "Pirates", PLAIN);
    d.flush();
    let copy = d.dir.join("Book (edited).pdf");
    assert!(copy.exists());
    d.retype(1, "largest", "highest", PLAIN);
    d.flush();
    assert_eq!(std::fs::read(&d.file).unwrap(), original, "the original must never change");
    assert_eq!(std::fs::read_dir(&d.dir).unwrap().count(), 2, "one copy, however many edits");

    d.load(&copy);
    assert!(d.text(0).contains("Pirates once called") && !d.text(0).contains("Sailors"), "{}", d.text(0));
    assert!(d.text(1).contains("tides are highest"), "{}", d.text(1));

    // Editing the copy makes another copy and spares this one.
    let first = std::fs::read(&copy).unwrap();
    d.edits.clear();
    d.retype(0, "Pirates", "Sailors", PLAIN);
    d.flush();
    assert_eq!(std::fs::read(&copy).unwrap(), first);
    assert!(d.dir.join("Book (edited 2).pdf").exists());
}

#[test]
fn long_text_wraps_inside_its_paragraph() {
    let mut d = Desk::tides("wrap");
    let right = d.pages[0].boxes.iter().map(|b| b[2]).fold(0.0, f32::max);
    d.retype(0, "slow", "slow and steady and never ending", PLAIN);
    d.keep(0, "edit-wrap");
    let text = d.text(0).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("counts the slow and steady and never ending swing of the sea, which returns"), "{text}");
    assert!(text.contains("moved on in its orbit. Sailors once"), "{text}");
    let now = d.pages[0].boxes.iter().map(|b| b[2]).fold(0.0, f32::max);
    assert!(now < right + 1.0, "stays inside the column: {now} against {right}");
    // The next paragraph has not moved.
    assert!(close(d.at(0, "Sailors")[0], 40.0));
}

#[test]
fn a_word_split_by_a_hyphen_is_joined_when_it_moves() {
    let mut d = Desk::tides("hyphen");
    d.retype(0, "lunar", "famous old lunar", PLAIN);
    let text = d.text(0).split_whitespace().collect::<Vec<_>>().join(" ");
    d.keep(0, "edit-hyphen");
    assert!(text.contains("a phenomenon every harbour"), "{text}");
}

#[test]
fn letters_the_font_lacks_come_from_another_one() {
    let mut d = Desk::tides("letters");
    // No capital Q or Z anywhere in the book, and its fonts hold only what it uses.
    d.retype(0, "Sailors", "Quiz Zażółć Жук", PLAIN);
    d.keep(0, "edit-letters");
    assert!(d.text(0).contains("Quiz Zażółć Жук once called"), "{}", d.text(0));
    let before = d.text(0);
    let range = d.find(0, "Quiz");
    d.edits.push(Edit::Retype { page: 0, range, text: "漢字".into(), style: PLAIN });
    assert!(d.send().unwrap_err().contains("no font"));
    d.edits.pop();
    // A failed edit leaves the good ones in place.
    d.send().unwrap();
    assert_eq!(d.text(0), before);
}

#[test]
fn delete_undo_and_lines() {
    let mut d = Desk::tides("undo");
    let whole = d.text(0);
    d.retype(0, "It counts the slow\nswing of the sea, which", "", PLAIN);
    let text = d.text(0).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("count hours. returns about fifty"), "{text}");
    d.keep(0, "edit-delete");
    let last = d.edits.pop().unwrap();
    let e = d.send().unwrap();
    assert_eq!(e.texts.len(), 1, "undoing refreshes the page it changed");
    assert_eq!(d.text(0), whole);
    d.apply(last);
    assert_ne!(d.text(0), whole);
}

#[test]
fn style_changes_apply_to_the_chosen_words_only() {
    let mut d = Desk::tides("style");
    let big = d.at(0, "tidal clock does");
    let style = Restyle { size: Some(16.0), color: Some([200, 0, 0]), bold: Some(true), ..PLAIN };
    d.retype(0, "tidal clock does", "tidal clock does", style);
    d.keep(0, "edit-style");
    let now = d.at(0, "tidal clock does");
    assert!(now[3] - now[1] > (big[3] - big[1]) * 1.2, "{big:?} {now:?}");
    d.engine.send(ToEngine::Look(0, d.find(0, "tidal clock does").start));
    let look = loop {
        if let FromEngine::Look(_, l) = d.next() {
            break l;
        }
    };
    assert_eq!(look, Look { family: Family::Own, bold: true, italic: false, size: 16.0, color: [200, 0, 0] });
    assert!(d.shot(0).rgba.as_chunks::<4>().0.iter().any(|p| p[0] > 150 && p[1] < 60));
    assert!(close(d.at(0, "Sailors")[0], 40.0));
}

#[test]
fn a_font_on_this_computer_can_be_chosen_for_some_words() {
    let Some(name) = fonts::families().iter().copied().find(|n| {
        n.contains("Mono") && fonts::read(n, false, false).is_some_and(|b| b.len() < 2_000_000)
    }) else {
        return;
    };
    let mut d = Desk::tides("font");
    let style = Restyle { family: Some(Family::Named(name)), size: Some(13.0), ..PLAIN };
    assert_eq!(d.retype(0, "tidal clock", "tidal clock", style).remark, None);
    d.keep(0, "edit-font");
    assert!(d.text(0).starts_with("The tidal clock\n") && d.text(0).contains("A tidal clock does not"), "{}", d.text(0));
    // The letters of a fixed-width font sit at even steps.
    let z = &d.pages[0].boxes[d.find(0, "tidal")];
    let steps: Vec<f32> = z.windows(2).map(|w| (w[1][0] + w[1][2] - w[0][0] - w[0][2]) / 2.0).collect();
    assert!(steps.iter().all(|s| (s - steps[0]).abs() < 2.5), "{steps:?}");
    d.flush();
    let size = |d: &Desk| std::fs::metadata(d.dir.join("Book (edited).pdf")).unwrap().len();
    let one = size(&d);
    // The font is stored once, however often it is used.
    d.retype(0, "Sailors", "Sailors", style);
    d.flush();
    assert!(size(&d) < one + 20_000, "{one} {}", size(&d));
}

#[test]
fn new_text_can_be_added_and_then_edited() {
    let mut d = Desk::tides("write");
    let look = Look { size: 14.0, ..Look::default() };
    d.apply(Edit::Write { page: 2, at: [60.0, 300.0], text: "First line\nSecond line".into(), look });
    let z = d.at(2, "First line");
    assert!(close(z[0], 60.0) && z[1] > 295.0 && z[3] < 322.0, "{z:?}");
    d.retype(2, "Second line", "Another line", PLAIN);
    assert!(d.text(2).contains("Another line"), "{}", d.text(2));
    d.keep(2, "edit-write");
}

#[test]
fn marks_are_drawn_saved_and_removed() {
    let mut d = Desk::tides("marks");
    let on = |d: &Desk, w: &str| vec![(0, doc::bands(&d.pages[0].boxes[d.find(0, w)]))];
    let yellow = |d: &Desk| {
        d.shot(0).rgba.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] > 150 && p[2] < 120).count()
    };
    assert_eq!(yellow(&d), 0);
    let patch = on(&d, "tidal clock does");
    d.apply(Edit::Mark { kind: Mark::Highlight, color: [255, 214, 0], on: patch.clone(), note: "Check this".into() });
    d.apply(Edit::Mark { kind: Mark::Underline, color: [0, 0, 255], on: on(&d, "Sailors"), note: String::new() });
    d.apply(Edit::Mark { kind: Mark::Strikeout, color: [255, 0, 0], on: on(&d, "harbour"), note: String::new() });
    d.keep(0, "edit-marks");
    assert!(yellow(&d) > 500);
    assert_eq!(d.pages[0].notes.len(), 1);
    assert_eq!(d.pages[0].notes[0].1, "Check this");

    d.flush();
    d.load(&d.dir.join("Book (edited).pdf"));
    assert!(yellow(&d) > 500 && d.pages[0].notes[0].1 == "Check this");
    d.edits = vec![Edit::Unmark { on: patch.clone() }];
    d.send().unwrap();
    assert_eq!((yellow(&d), d.pages[0].notes.len()), (0, 0));
    d.edits.push(Edit::Unmark { on: patch });
    assert!(d.send().unwrap_err().contains("no marks"));
}

#[test]
fn a_turned_page_can_still_be_edited() {
    let mut d = Desk::tides("turn");
    let e = d.apply(Edit::Rotate { page: 0, clockwise: true });
    assert_eq!((e.sizes[0], e.sizes[1]), ([595.0, 420.0], [420.0, 595.0]));
    d.retype(0, "slow", "slow and steady and never ending", PLAIN);
    d.apply(Edit::Write { page: 0, at: [300.0, 40.0], text: "Upright".into(), look: Look::default() });
    d.keep(0, "edit-turned");
    let text = d.text(0).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("never ending swing of the sea"), "{text}");
    let z = d.at(0, "Upright");
    assert!(close(z[0], 300.0) && z[1] > 35.0 && z[3] < 60.0, "{z:?}");
}

#[test]
fn saving_over_the_original_is_refused() {
    let mut d = Desk::tides("saveas");
    d.retype(0, "Sailors", "Pirates", PLAIN);
    d.flush();
    d.engine.send(ToEngine::SaveAs(d.file.clone()));
    let mut saved = Vec::new();
    d.engine.send(ToEngine::SaveAs(d.dir.join("Mine.pdf")));
    while saved.len() < 3 {
        if let FromEngine::Saved(_, r) = d.next() {
            saved.push(r);
        }
    }
    assert!(saved[1].as_ref().unwrap_err().contains("original"));
    assert_eq!(saved[2].as_ref().unwrap(), &d.dir.join("Mine.pdf"));
}

/// Try the first long words of every page of a real PDF:
/// TXTPROMTO_PDF=/some.pdf cargo test --test edit -- --ignored --nocapture
#[test]
#[ignore = "needs a PDF of your own"]
fn a_real_pdf() {
    let mut d = Desk::open("real", Path::new(&std::env::var("TXTPROMTO_PDF").unwrap()));
    d.keep(0, "real-write-before");
    d.apply(Edit::Write { page: 0, at: [60.0, 60.0], text: "Written here".into(), look: Look::default() });
    d.keep(0, "real-write-after");
    d.edits.clear();
    d.send().unwrap();
    let (mut good, mut bad) = (0, 0);
    for page in 0..d.pages.len().min(12) {
        let chars = d.pages[page].chars.clone();
        let word: Option<String> = chars
            .split(|c| !c.is_alphabetic())
            .filter(|w| w.len() > 5)
            .nth(8)
            .map(|w| w.iter().collect());
        let Some(word) = word else { continue };
        d.keep(page, &format!("real-{page}-before"));
        let range = d.find(page, &word);
        let started = std::time::Instant::now();
        d.edits.push(Edit::Retype { page, range, text: format!("{word} changed here"), style: PLAIN });
        match d.send() {
            Ok(e) => {
                good += 1;
                let ok = d.text(page).split_whitespace().collect::<Vec<_>>().join(" ").contains(&format!("{word} changed here"));
                println!("page {page}: {word:?} read back {ok}, {:?}, {:?}", started.elapsed(), e.remark);
                if !ok {
                    println!("{}", d.text(page));
                }
            }
            Err(e) => {
                bad += 1;
                d.edits.pop();
                println!("page {page}: {word:?} refused: {e}");
            }
        }
        d.keep(page, &format!("real-{page}-after"));
    }
    println!("{good} changed, {bad} refused");
}
