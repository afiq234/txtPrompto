//! The document thread. It alone owns the open file, renders what the view
//! says it wants, and reads page text in the background when idle.

use std::{
    cell::OnceCell,
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
};

use pdfium_render::prelude::*;

use super::{Book, Kind, OutlineItem, PageText, epub, fingerprint, flow};
use crate::color::{Picture, Rgb};

/// Page colours. White becomes paper and black becomes ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tint {
    pub paper: Rgb,
    pub ink: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shot {
    pub page: usize,
    pub width: u32,
    pub tint: Tint,
}

pub enum ToEngine {
    Open(PathBuf),
    Close,
    /// Everything the view would like drawn, most urgent first. Replaces the
    /// previous list, so pages scrolled past are never rendered.
    Want(Vec<Shot>),
    /// A page as a JPEG for a model to look at.
    Picture(usize, Sender<Result<Vec<u8>, String>>),
}

pub enum FromEngine {
    Opened(PathBuf, Result<Box<Book>, String>),
    Text(String, usize, PageText),
    Shot(String, Shot, Picture),
}

pub struct Engine {
    tx: Sender<ToEngine>,
}

impl Engine {
    pub fn start(send: impl Fn(FromEngine) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("documents".into())
            // Parsers recurse with the nesting of a file. Give them room.
            .stack_size(64 << 20)
            .spawn(move || serve(&rx, &send))
            .expect("can start a thread");
        Self { tx }
    }

    pub fn send(&self, msg: ToEngine) {
        let _ = self.tx.send(msg);
    }

    pub fn sender(&self) -> Sender<ToEngine> {
        self.tx.clone()
    }
}

enum Pages<'a> {
    Pdf(PdfDocument<'a>),
    Picture(image::RgbaImage),
}

fn serve(rx: &Receiver<ToEngine>, send: &dyn Fn(FromEngine)) {
    let pdfium = OnceCell::new();
    let mut open: Option<(String, Pages)> = None;
    let mut wanted: VecDeque<Shot> = VecDeque::new();
    let mut pictures = VecDeque::new();
    let mut unread: VecDeque<usize> = VecDeque::new();

    loop {
        let idle = open.is_none() || (wanted.is_empty() && pictures.is_empty() && unread.is_empty());
        let msg = if idle {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        match msg {
            Some(ToEngine::Open(path)) => {
                let result = open_file(&path, &pdfium);
                wanted.clear();
                unread.clear();
                match result {
                    Ok((book, pages)) => {
                        if matches!(pages, Some(Pages::Pdf(_))) {
                            unread = (0..book.len()).collect();
                        }
                        open = pages.map(|p| (book.key.clone(), p));
                        send(FromEngine::Opened(path, Ok(Box::new(book))));
                    }
                    Err(e) => send(FromEngine::Opened(path, Err(e))),
                }
                continue;
            }
            Some(ToEngine::Close) => {
                open = None;
                wanted.clear();
                unread.clear();
                continue;
            }
            Some(ToEngine::Want(list)) => {
                // Read the pages on screen first too, so selecting works at once.
                for shot in list.iter().rev() {
                    if let Some(at) = unread.iter().position(|p| *p == shot.page) {
                        unread.remove(at);
                        unread.push_front(shot.page);
                    }
                }
                wanted = list.into();
                continue;
            }
            Some(ToEngine::Picture(page, reply)) => {
                pictures.push_back((page, reply));
                continue;
            }
            None => {}
        }

        let Some((key, pages)) = &open else {
            for (_, reply) in pictures.drain(..) {
                let _ = reply.send(Err("The book was closed".into()));
            }
            continue;
        };
        if let Some(shot) = wanted.pop_front() {
            if let Ok(img) = draw(pages, shot.page, shot.width) {
                send(FromEngine::Shot(key.clone(), shot, tinted(&img, shot.tint)));
            }
        } else if let Some((page, reply)) = pictures.pop_front() {
            let _ = reply.send(jpeg(pages, page));
        } else if let Some(page) = unread.pop_front()
            && let Pages::Pdf(doc) = pages
        {
            send(FromEngine::Text(key.clone(), page, read_text(doc, page).unwrap_or_default()));
        }
    }
}

fn load_pdfium() -> Result<Pdfium, String> {
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    // Only while developing. In a released copy this folder may not exist, and
    // someone else on the machine could create it to have their library loaded.
    #[cfg(debug_assertions)]
    let source = {
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium").join(platform))
    };
    #[cfg(not(debug_assertions))]
    let source: Option<std::path::PathBuf> = None;
    let mut missing = true;
    for dir in beside.into_iter().chain(source) {
        match Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir)) {
            Ok(found) => return Ok(Pdfium::new(found)),
            Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => missing = false,
            Err(_) => {}
        }
    }
    if !missing {
        // Another engine in this process loaded it. This joins that one.
        return Ok(Pdfium::default());
    }
    Pdfium::bind_to_system_library().map(Pdfium::new).map_err(|_| {
        format!(
            "The PDF engine is missing. Put {} next to the txtPromto program.",
            Pdfium::pdfium_platform_library_name().to_string_lossy()
        )
    })
}

fn open_file<'a>(
    path: &Path,
    pdfium: &'a OnceCell<Result<Pdfium, String>>,
) -> Result<(Book, Option<Pages<'a>>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut book = Book {
        path: path.to_owned(),
        key: fingerprint(&bytes),
        title: stem,
        kind: Kind::Flow,
        sizes: Vec::new(),
        flow: Vec::new(),
        outline: Vec::new(),
    };

    // Trust the content over the name for PDFs, which are often misnamed.
    if bytes.starts_with(b"%PDF") || ext == "pdf" {
        let pdfium = pdfium.get_or_init(load_pdfium).as_ref().map_err(Clone::clone)?;
        let doc = pdfium.load_pdf_from_byte_vec(bytes, None).map_err(|e| match e {
            PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
                "This PDF needs a password, which txtPromto cannot enter yet".to_owned()
            }
            _ => "This PDF is damaged or not a PDF".to_owned(),
        })?;
        let title = doc.metadata().get(PdfDocumentMetadataTagType::Title);
        if let Some(t) = title.map(|t| t.value().trim().to_owned()).filter(|t| t.len() > 2) {
            book.title = t;
        }
        book.kind = Kind::Paged;
        book.sizes = doc
            .pages()
            .page_sizes()
            .map_err(|_| "Could not read the pages of this PDF")?
            .iter()
            .map(|r| [r.width().value.max(1.0), r.height().value.max(1.0)])
            .collect();
        if let Some(root) = doc.bookmarks().root() {
            outline(Some(root), 0, book.sizes.len(), &mut book.outline);
        }
        return Ok((book, Some(Pages::Pdf(doc))));
    }

    let mut chapters: Vec<(String, String)> = Vec::new();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" => {
            let img = image::load_from_memory(&bytes)
                .map_err(|e| format!("Could not read this picture: {e}"))?
                .to_rgba8();
            // Treat it as a page of ordinary width.
            let height = 612.0 * img.height() as f32 / img.width().max(1) as f32;
            book.kind = Kind::Paged;
            book.sizes = vec![[612.0, height]];
            return Ok((book, Some(Pages::Picture(img))));
        }
        "epub" => {
            let epub = epub::read(&bytes)?;
            if !epub.title.is_empty() {
                book.title = epub.title;
            }
            chapters = epub.chapters.into_iter().map(|c| (String::new(), c)).collect();
            book.outline = epub
                .contents
                .into_iter()
                .map(|(title, depth, page)| OutlineItem { title, depth, page })
                .collect();
        }
        "txt" | "text" => {
            let text = decode_text(&bytes)?;
            for page in split_plain(&text) {
                book.flow.push(Arc::new(flow::from_plain(&page)));
            }
        }
        "html" | "htm" | "xhtml" => {
            chapters = flow::split_markdown(&epub::to_markdown(&decode_text(&bytes)?));
        }
        "md" | "markdown" => chapters = flow::split_markdown(&decode_text(&bytes)?),
        _ => return Err(format!("txtPromto cannot read .{ext} files yet")),
    }
    for (i, (title, md)) in chapters.iter().enumerate() {
        if !title.is_empty() {
            book.outline.push(OutlineItem { title: title.clone(), depth: 0, page: i });
        }
        book.flow.push(Arc::new(flow::from_markdown(md)));
    }
    Ok((book, None))
}

fn decode_text(bytes: &[u8]) -> Result<String, String> {
    let wide = |f: fn([u8; 2]) -> u16| -> String {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| f([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    Ok(match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ if bytes.iter().take(4096).any(|b| *b == 0) => return Err("This is not a text file".into()),
        _ => String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned(),
    })
}

fn split_plain(text: &str) -> Vec<String> {
    let mut pages = vec![String::new()];
    for p in text.replace("\r\n", "\n").split("\n\n") {
        if pages.last().is_some_and(|l| l.len() > 10_000) {
            pages.push(String::new());
        }
        if let Some(last) = pages.last_mut() {
            last.push_str(p);
            last.push_str("\n\n");
        }
    }
    pages
}

fn outline(mut node: Option<PdfBookmark>, depth: usize, pages: usize, out: &mut Vec<OutlineItem>) {
    while let Some(n) = node {
        // A damaged file can link its contents in a circle.
        if out.len() > 5000 || depth > 12 {
            return;
        }
        let page = n.destination().and_then(|d| d.page_index().ok()).map(|p| p as usize);
        if let (Some(title), Some(page)) = (n.title(), page)
            && page < pages
        {
            out.push(OutlineItem { title: title.trim().to_owned(), depth, page });
        }
        outline(n.first_child(), depth + 1, pages, out);
        node = n.next_sibling();
    }
}

fn draw(pages: &Pages, page: usize, width: u32) -> Result<image::RgbaImage, String> {
    match pages {
        Pages::Pdf(doc) => {
            let config = PdfRenderConfig::new().set_target_width(width as Pixels).render_form_data(true);
            doc.pages()
                .get(page as PdfPageIndex)
                .and_then(|p| p.render_with_config(&config)?.as_image())
                .map(|i| i.to_rgba8())
                .map_err(|e| format!("Could not draw page {}: {e}", page + 1))
        }
        Pages::Picture(img) => {
            let height = (width as f32 * img.height() as f32 / img.width() as f32).round().max(1.0);
            Ok(image::imageops::resize(img, width, height as u32, image::imageops::FilterType::Triangle))
        }
    }
}

fn jpeg(pages: &Pages, page: usize) -> Result<Vec<u8>, String> {
    // Long edge near 1568 px: enough for small print without wasting tokens.
    let aspect = match pages {
        Pages::Pdf(doc) => {
            let size = doc.pages().page_size(page as PdfPageIndex).map_err(|e| e.to_string())?;
            size.height().value / size.width().value.max(1.0)
        }
        Pages::Picture(img) => img.height() as f32 / img.width() as f32,
    };
    let width = (1568.0 / aspect.max(1.0)).round().max(1.0) as u32;
    let rgb = image::DynamicImage::from(draw(pages, page, width)?).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Recolour neutral pixels between ink and paper; let real colour through.
fn tinted(img: &image::RgbaImage, tint: Tint) -> Picture {
    let (width, height) = img.dimensions();
    if tint.paper == Rgb::WHITE {
        return Picture { width, height, rgba: img.as_raw().clone() };
    }
    let (ink, paper) = (tint.ink.channels(), tint.paper.channels());
    let ramp: Vec<[f32; 3]> = (0..256)
        .map(|i| {
            let t = i as f32 / 255.0;
            std::array::from_fn(|c| {
                let (a, b) = (f32::from(ink[c]), f32::from(paper[c]));
                a + (b - a) * t
            })
        })
        .collect();
    let rgba = img
        .pixels()
        .flat_map(|p| {
            let [r, g, b, _] = p.0;
            let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
            let luma = (u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) >> 8;
            let base = ramp[luma.min(255) as usize];
            let keep = ((f32::from(hi - lo) - 24.0) / 80.0).clamp(0.0, 1.0);
            let mix = |c: usize, v: u8| (base[c] * (1.0 - keep) + f32::from(v) * keep) as u8;
            [mix(0, r), mix(1, g), mix(2, b), 255]
        })
        .collect();
    Picture { width, height, rgba }
}

fn read_text(doc: &PdfDocument, page: usize) -> Result<PageText, PdfiumError> {
    const PX: f32 = 50.0;
    let page = doc.pages().get(page as PdfPageIndex)?;
    // Page space can be rotated or cropped. Measure how it maps to the drawn
    // page once, then apply that to every character.
    let config = PdfRenderConfig::new().scale_page_by_factor(PX);
    let at = |x: f32, y: f32| -> Result<[f32; 2], PdfiumError> {
        let (px, py) = page.points_to_pixels(PdfPoints::new(x), PdfPoints::new(y), &config)?;
        Ok([px as f32 / PX, py as f32 / PX])
    };
    let (o, x, y) = (at(0.0, 0.0)?, at(100.0, 0.0)?, at(0.0, 100.0)?);
    let map = |px: f32, py: f32| {
        [
            o[0] + (x[0] - o[0]) * px / 100.0 + (y[0] - o[0]) * py / 100.0,
            o[1] + (x[1] - o[1]) * px / 100.0 + (y[1] - o[1]) * py / 100.0,
        ]
    };

    let text = page.text()?;
    let mut out = PageText::default();
    let mut split = false;
    for ch in text.chars().iter() {
        let c = match ch.unicode_char() {
            Some('\r') | None => continue,
            // pdfium marks a hyphen that splits a word over two lines, and
            // leaves out the line break that follows it.
            Some('\u{2}' | '\u{fffe}') => {
                split = true;
                '-'
            }
            Some(c) => c,
        };
        let rect = ch.loose_bounds().map_or([0.0; 4], |b| {
            let p = map(b.left().value, b.top().value);
            let q = map(b.right().value, b.bottom().value);
            [p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1])]
        });
        out.chars.push(c);
        out.boxes.push(if c == '\n' { [0.0; 4] } else { rect });
        if std::mem::take(&mut split) {
            out.chars.push('\n');
            out.boxes.push([0.0; 4]);
        }
    }
    Ok(out)
}
