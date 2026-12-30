//! Opening files: the ordinary ones, and the ones made to cause trouble.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use txtpromto::doc::{
    self, Book, Kind, PageText,
    engine::{Engine, FromEngine, Shot, Tint, ToEngine},
    flow,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn engine() -> (Engine, Receiver<FromEngine>) {
    let (tx, rx) = channel();
    (Engine::start(move |m| drop(tx.send(m))), rx)
}

fn open(path: &Path) -> Result<Book, String> {
    let (engine, rx) = engine();
    engine.send(ToEngine::Open(path.to_owned()));
    match rx.recv_timeout(Duration::from_secs(60)).expect("the engine survives and answers") {
        FromEngine::Opened(_, r) => r.map(|b| *b),
        _ => panic!("expected the book first"),
    }
}

fn open_bytes(name: &str, bytes: &[u8]) -> Result<Book, String> {
    let dir = std::env::temp_dir().join(format!("txtpromto-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let r = open(&path);
    std::fs::remove_file(path).ok();
    r
}

fn texts(name: &str) -> (Book, Vec<PageText>) {
    let (engine, rx) = engine();
    engine.send(ToEngine::Open(fixture(name)));
    let FromEngine::Opened(_, Ok(book)) = rx.recv_timeout(Duration::from_secs(20)).unwrap() else {
        panic!("could not open {name}")
    };
    let mut pages = vec![PageText::default(); book.len()];
    for _ in 0..book.len() {
        if let FromEngine::Text(_, i, t) = rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            pages[i] = t;
        }
    }
    (*book, pages)
}

#[test]
fn pdf_has_title_contents_and_positioned_text() {
    let (book, pages) = texts("tides.pdf");
    assert_eq!((book.title.as_str(), book.kind, book.len()), ("Tides", Kind::Paged, 3));
    let titles: Vec<_> = book.outline.iter().map(|o| (o.title.as_str(), o.page)).collect();
    assert_eq!(titles, [("The Tidal Clock", 0), ("Spring and Neap", 1), ("Why Two Tides", 2)]);

    let text = &pages[0];
    let hit = doc::find(&text.chars, "tidal clock does").remove(0);
    let b = text.boxes[hit.start];
    // Drawn at x = 40 plus "A ", with its baseline at y = 105.
    assert!((45.0..60.0).contains(&b[0]) && b[1] < 105.0 && b[3] > 105.0 && b[3] < 115.0, "{b:?}");
}

#[test]
fn pdf_text_becomes_headings_and_paragraphs() {
    let md = texts("tides.pdf").1[0].to_markdown();
    assert!(md.starts_with("## The Tidal Clock\n\nA tidal clock does not"), "{md}");
    assert!(md.contains("its orbit.\n\nSailors once"), "{md}");
    assert!(md.contains("a phenomenon every"), "rejoins a split word: {md}");
}

#[test]
fn scans_are_recognised() {
    let (_, pages) = texts("scan.pdf");
    assert!(pages[0].is_scan());
}

#[test]
fn pages_are_drawn_in_the_theme() {
    let (engine, rx) = engine();
    engine.send(ToEngine::Open(fixture("tides.pdf")));
    let paper = txtpromto::color::Rgb(10, 20, 30);
    let ink = txtpromto::color::Rgb(200, 210, 220);
    engine.send(ToEngine::Want(vec![Shot { page: 0, width: 420, tint: Tint { paper, ink }, rev: 0 }]));
    let img = loop {
        if let FromEngine::Shot(_, _, img) = rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            break img;
        }
    };
    assert_eq!((img.width, img.height), (420, 595));
    assert_eq!(img.pixel(0, 0), paper);
    assert!(img.rgba.chunks(4).any(|p| p[0] > 180), "the ink is light");
}

#[test]
fn a_model_gets_a_jpeg_of_the_page() {
    let (engine, rx) = engine();
    for name in ["tides.pdf", "scan.png"] {
        engine.send(ToEngine::Open(fixture(name)));
        let (tx, reply) = channel();
        engine.send(ToEngine::Picture(0, tx));
        let jpeg = reply.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
        assert_eq!(&jpeg[..2], [0xff, 0xd8], "{name}");
    }
    drop(rx);
}

#[test]
fn epub_keeps_order_contents_and_emphasis() {
    let book = open(&fixture("tides.epub")).unwrap();
    assert_eq!((book.title.as_str(), book.len()), ("Tides, reflowed", 2));
    let toc: Vec<_> = book.outline.iter().map(|o| (o.title.as_str(), o.depth, o.page)).collect();
    assert_eq!(toc, [("The Tidal Clock", 0, 0), ("Neap", 1, 1)]);
    let text: String = book.flow[0].chars.iter().collect();
    assert!(text.contains("the slow swing of the sea"), "{text}");
    assert!(!text.contains("alert") && !text.contains("color"), "{text}");
    assert!(book.flow[0].blocks.iter().any(|b| b.spans.iter().any(|s| s.1.bold)));
    assert!(book.flow[1].blocks.iter().any(|b| b.style == flow::Style::Quote));
}

#[test]
fn markdown_blocks_cover_their_own_text() {
    let md = "# One\n\nSome *slanted* text\n\n1. first\n2. second\n   - nested\n\n```\ncode <b>\n```\n\n| a | b |\n|---|---|\n| c | d |\n";
    let page = flow::from_markdown(md);
    for b in &page.blocks {
        assert!(b.range.end <= page.chars.len());
        let spans: usize = b.spans.iter().map(|s| s.0.len()).sum();
        assert_eq!(spans, b.range.len(), "{b:?}");
    }
    let markers: Vec<_> = page
        .blocks
        .iter()
        .filter_map(|b| match &b.style {
            flow::Style::Item { depth, marker } => Some((*depth, marker.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(markers, [(0, "1."), (0, "2."), (1, "•")]);
}

#[test]
fn broken_files_give_a_reason_and_do_not_crash() {
    let pdf = std::fs::read(fixture("tides.pdf")).unwrap();
    let epub = std::fs::read(fixture("tides.epub")).unwrap();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty.pdf", vec![]),
        ("fake.pdf", b"hello".to_vec()),
        ("header-only.pdf", b"%PDF-1.7\n".to_vec()),
        ("empty.epub", vec![]),
        ("cut.epub", epub[..epub.len() / 2].to_vec()),
        ("bad.png", b"\x89PNG\r\n\x1a\nxxxx".to_vec()),
        ("binary.txt", vec![0, 1, 2, 3]),
        ("thing.xyz", b"hi".to_vec()),
    ];
    for (name, bytes) in cases {
        let r = open_bytes(name, &bytes);
        assert!(r.as_ref().is_err_and(|e| !e.is_empty()), "{name}: {:?}", r.map(|b| b.len()));
    }
    // Half a PDF may be repaired or refused, but must not take the app down.
    let _ = open_bytes("cut.pdf", &pdf[..pdf.len() / 2]);
}

#[test]
fn odd_but_valid_files_open() {
    for (name, bytes) in [
        ("empty.txt", &b""[..]),
        ("empty.md", b""),
        ("latin1.txt", b"caf\xe9"),
        ("utf16.txt", b"\xff\xfeh\0i\0"),
        ("one-line.txt", &[b'a'; 300_000]),
    ] {
        let book = open_bytes(name, bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(book.len() == 1, "{name}");
    }
}

fn epub_with(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        z.start_file(*name, o).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

const CONTAINER: &[u8] = br#"<container><rootfile full-path="b.opf"/></container>"#;

#[test]
fn a_zip_bomb_is_not_unpacked_whole() {
    // 300 MB of zeros squeezes into a few hundred kilobytes.
    let opf = br#"<package><metadata/><manifest><item id="a" href="a.html"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let zeros = vec![b' '; 300 << 20];
    let bytes = epub_with(&[("META-INF/container.xml", CONTAINER), ("b.opf", opf), ("a.html", &zeros)]);
    assert!(bytes.len() < 2 << 20);
    let _ = open_bytes("bomb.epub", &bytes);
}

#[test]
fn many_large_chapters_are_refused() {
    let items: String = (0..40).map(|i| format!(r#"<item id="c{i}" href="{i}.html"/>"#)).collect();
    let refs: String = (0..40).map(|i| format!(r#"<itemref idref="c{i}"/>"#)).collect();
    let opf = format!("<package><metadata/><manifest>{items}</manifest><spine>{refs}</spine></package>");
    let big = "<p>word word word word</p>".repeat(600_000);
    let names: Vec<String> = (0..40).map(|i| format!("{i}.html")).collect();
    let mut files: Vec<(&str, &[u8])> = vec![("META-INF/container.xml", CONTAINER), ("b.opf", opf.as_bytes())];
    files.extend(names.iter().map(|n| (n.as_str(), big.as_bytes())));
    let r = open_bytes("bombs.epub", &epub_with(&files));
    assert!(r.is_err(), "opened {} chapters", r.unwrap().len());
}

#[test]
fn entity_expansion_is_contained() {
    let mut dtd = String::from("<!DOCTYPE x [<!ENTITY a0 \"aaaaaaaaaaaaaaaa\">");
    for i in 1..12 {
        dtd += &format!("<!ENTITY a{i} \"{}\">", format!("&a{};", i - 1).repeat(10));
    }
    let opf = format!("{dtd}]><package><metadata><title>&a11;</title></metadata></package>");
    let bytes = epub_with(&[("META-INF/container.xml", CONTAINER), ("b.opf", opf.as_bytes())]);
    assert!(open_bytes("laughs.epub", &bytes).is_err());
}

#[test]
fn deeply_nested_html_does_not_overflow() {
    let html = format!("{}x{}", "<div>".repeat(20_000), "</div>".repeat(20_000));
    let _ = open_bytes("deep.html", html.as_bytes());
    let real = open_bytes("fine.html", b"<div><div><h1>Hi</h1><p>one<p>two<br><b>x</b></div></div>").unwrap();
    assert!(real.flow[0].chars.iter().collect::<String>().starts_with("Hi"));
    let nested = format!("<package>{}{}</package>", "<a>".repeat(200_000), "</a>".repeat(200_000));
    let epub = epub_with(&[("META-INF/container.xml", CONTAINER), ("b.opf", nested.as_bytes())]);
    assert!(open_bytes("deep.epub", &epub).is_err());
    let md = format!("{}x", "> ".repeat(20_000));
    let _ = open_bytes("deep.md", md.as_bytes());
}

#[test]
fn find_ignores_case_and_line_breaks() {
    let chars: Vec<char> = "The Sea\nkeeps THE sea".chars().collect();
    assert_eq!(doc::find(&chars, "the sea"), [0..7, 14..21]);
    assert_eq!(doc::find(&chars, "sea keeps"), std::slice::from_ref(&(4..13)));
    assert!(doc::find(&chars, "  ").is_empty());
}

#[test]
fn a_bad_file_does_not_stop_the_next_one() {
    let pdf = std::fs::read(fixture("tides.pdf")).unwrap();
    let dir = std::env::temp_dir().join(format!("txtpromto-seq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (engine, rx) = engine();
    let cases: [(&str, &[u8]); 4] =
        [("a.pdf", b""), ("b.pdf", b"hello"), ("c.pdf", b"%PDF-1.7\n"), ("d.pdf", &pdf[..pdf.len() / 2])];
    for (name, bytes) in cases {
        std::fs::write(dir.join(name), bytes).unwrap();
        for path in [dir.join(name), fixture("tides.pdf")] {
            engine.send(ToEngine::Open(path.clone()));
            loop {
                match rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(FromEngine::Opened(p, _)) if p == path => break,
                    Ok(_) => {}
                    Err(e) => panic!("stuck after {name} on {}: {e}", path.display()),
                }
            }
        }
    }
    std::fs::remove_dir_all(dir).ok();
}

/// The covers that arrive for these files, by name.
fn covers(files: &[(&str, &[u8])]) -> std::collections::HashMap<String, txtpromto::color::Picture> {
    let dir = std::env::temp_dir().join(format!("txtpromto-covers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<PathBuf> = files.iter().map(|(name, _)| dir.join(name)).collect();
    for (path, (_, bytes)) in paths.iter().zip(files) {
        std::fs::write(path, bytes).unwrap();
    }
    let (engine, rx) = engine();
    engine.send(ToEngine::Covers(paths));
    // They come in order, so this one marks the end.
    engine.send(ToEngine::Covers(vec![fixture("scan.png")]));
    let mut found = std::collections::HashMap::new();
    while let Ok(FromEngine::Cover(path, picture)) = rx.recv_timeout(Duration::from_secs(60)) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "scan.png" {
            break;
        }
        found.insert(name, picture);
    }
    std::fs::remove_dir_all(dir).ok();
    found
}

#[test]
fn books_show_their_covers() {
    let red = image::RgbaImage::from_pixel(600, 900, image::Rgba([200, 30, 30, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    red.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    let epub = |opf: &str| {
        epub_with(&[("META-INF/container.xml", CONTAINER), ("b.opf", opf.as_bytes()), ("img/front.png", &png)])
    };
    let item = |more: &str| format!(r#"<item id="i1" href="img/front.png" media-type="image/png" {more}/>"#);
    let three = epub(&format!("<package>{}</package>", item(r#"properties="cover-image""#)));
    let two = epub(&format!(r#"<package><meta name="cover" content="i1"/>{}</package>"#, item("")));
    let none = epub(&format!("<package>{}</package>", item("")));
    // Not named a cover anywhere, but it fills the first page.
    let page = epub(&format!(
        r#"<package>{}<item id="p" href="text/p.html" media-type="application/xhtml+xml"/><itemref idref="p"/></package>"#,
        item("")
    ));
    let svg = br#"<html><body><svg><image width="6" xlink:href="../img/front.png"/></svg></body></html>"#;
    let page = {
        let mut z = zip::ZipWriter::new_append(std::io::Cursor::new(page)).unwrap();
        z.start_file("text/p.html", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(svg).unwrap();
        z.finish().unwrap().into_inner()
    };
    let text = std::fs::read(fixture("tides.pdf")).unwrap();
    let pdf = |draw: &str| {
        format!(
            "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n\
             3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 600]/Contents 4 0 R>>endobj\n\
             4 0 obj<</Length {}>>stream\n{draw}\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF",
            draw.len()
        )
    };

    let found = covers(&[
        ("three.epub", &three),
        ("two.epub", &two),
        ("none.epub", &none),
        ("broken.epub", b"not a zip"),
        ("broken.pdf", b"%PDF-1.4 nothing"),
        ("notes.txt", b"Only words"),
        ("page.epub", &page),
        ("text.pdf", &text),
        ("blank.pdf", pdf("").as_bytes()),
        ("front.pdf", pdf("0.8 0.1 0.1 rg 0 400 400 200 re f").as_bytes()),
    ]);
    let mut names: Vec<&str> = found.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["front.pdf", "page.epub", "three.epub", "two.epub"]);
    assert_eq!(found["two.epub"].pixel(100, 100), txtpromto::color::Rgb(200, 30, 30));
    for c in found.values() {
        assert!(c.width <= 320 && c.height <= 480 && c.height > 400, "{}x{}", c.width, c.height);
    }
}
