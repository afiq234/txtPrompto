//! The document thread. It alone owns the open file, renders what the view
//! says it wants, and reads page text in the background when idle.

use std::{
    cell::OnceCell,
    collections::VecDeque,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
};

use pdfium_render::prelude::*;

use super::{
    Book, Kind, OutlineItem, PageMap, PageText,
    edit::{self, Edit, Look},
    epub, fingerprint, flow,
    order::page_chars,
};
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
    /// Which state of an edited book this shows.
    pub rev: u64,
}

pub enum ToEngine {
    Open(PathBuf),
    Close,
    /// Books to show the front of, when there is nothing more pressing.
    Covers(Vec<PathBuf>),
    /// Everything the view would like drawn, most urgent first. Replaces the
    /// previous list, so pages scrolled past are never rendered.
    Want(Vec<Shot>),
    /// A page as a JPEG for a model to look at.
    Picture(usize, Sender<Result<Vec<u8>, String>>),
    /// All edits the book should now have, oldest first. The first one that
    /// is kept starts a copy of the file, and the copy follows from then on.
    Edit { rev: u64, edits: Vec<Edit> },
    /// How the text at a character of a page is set.
    Look(usize, usize),
    /// Keep the copy somewhere else.
    SaveAs(PathBuf),
    /// Answer once the copy is safely on disk.
    Flush(Sender<()>),
}

/// What changed when a book was edited.
#[derive(Debug, Default)]
pub struct Edited {
    pub sizes: Vec<[f32; 2]>,
    pub texts: Vec<(usize, PageText)>,
    /// Something the reader should check.
    pub remark: Option<String>,
}

pub enum FromEngine {
    Opened(PathBuf, Result<Box<Book>, String>),
    Text(String, usize, PageText),
    Shot(String, Shot, Picture),
    /// Only sent for books that have a cover to show.
    Cover(PathBuf, Picture),
    Edited(String, u64, Result<Box<Edited>, String>),
    Look(String, Look),
    Saved(String, Result<PathBuf, String>),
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

/// The open book, with what editing it needs.
struct Open<'a> {
    key: String,
    path: PathBuf,
    pages: Pages<'a>,
    /// The file as it was, read again when editing starts. Undoing goes back
    /// to it and applies the edits that are left.
    original: Vec<u8>,
    applied: Vec<Edit>,
    stored: edit::Stored,
    copy: Option<PathBuf>,
    unsaved: bool,
}

impl<'a> Open<'a> {
    fn edit(&mut self, pdfium: &'a Pdfium, edits: &[Edit]) -> Result<Edited, String> {
        if !matches!(self.pages, Pages::Pdf(_)) {
            return Err("Only PDF files can be edited".into());
        }
        if self.original.is_empty() {
            let bytes = std::fs::read(&self.path).unwrap_or_default();
            if fingerprint(&bytes) != self.key {
                return Err("The file has moved or changed since it was opened. Open it again to edit it".into());
            }
            self.original = bytes;
        }
        let before = std::mem::take(&mut self.applied);
        let result = self.reach(pdfium, &before, edits);
        match result {
            Ok(remark) => {
                self.applied = edits.to_vec();
                self.unsaved = !edits.is_empty() || self.copy.is_some();
                let Pages::Pdf(doc) = &self.pages else { return Err("Only PDF files can be edited".into()) };
                let same = before.iter().zip(edits).take_while(|(a, b)| a == b).count();
                let mut changed: Vec<usize> = before[same..].iter().chain(&edits[same..]).flat_map(Edit::pages).collect();
                changed.sort_unstable();
                changed.dedup();
                Ok(Edited {
                    sizes: page_sizes(doc)?,
                    texts: changed.into_iter().map(|p| (p, read_text(doc, p).unwrap_or_default())).collect(),
                    remark,
                })
            }
            Err(e) => {
                // An edit may have failed half way, so go back to firm ground.
                self.reach(pdfium, &[], &before).map_err(|e| format!("Could not restore the last edits: {e}"))?;
                self.applied = before;
                Err(e)
            }
        }
    }

    /// Bring the document from having `have` edits to having `want`.
    fn reach(&mut self, pdfium: &'a Pdfium, have: &[Edit], want: &[Edit]) -> Result<Option<String>, String> {
        let kept = if want.starts_with(have) && !have.is_empty() {
            have.len()
        } else {
            let doc = pdfium.load_pdf_from_byte_vec(self.original.clone(), None);
            self.stored.clear();
            self.pages = Pages::Pdf(doc.map_err(|_| "This PDF is damaged or not a PDF")?);
            0
        };
        let Pages::Pdf(doc) = &mut self.pages else { return Ok(None) };
        let mut remark = None;
        for e in &want[kept..] {
            remark = edit::apply(doc, &mut self.stored, e)?;
        }
        // Undoing should not repeat a remark about an older edit.
        Ok(remark.filter(|_| want.len() > have.len()))
    }

    fn save(&mut self) -> Result<PathBuf, String> {
        self.unsaved = false;
        let Pages::Pdf(doc) = &self.pages else { return Err("Only PDF files can be edited".into()) };
        let bytes = doc.save_to_bytes().map_err(|e| format!("Could not write the edited copy: {e}"))?;
        let path = match &self.copy {
            Some(p) => p.clone(),
            None => new_copy(&self.path)?,
        };
        // Write beside it and rename, so a crash cannot leave half a file.
        let part = path.with_extension("pdf.part");
        std::fs::write(&part, bytes)
            .and_then(|()| std::fs::rename(&part, &path))
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        self.copy = Some(path.clone());
        Ok(path)
    }

    fn save_as(&mut self, path: PathBuf) -> Result<PathBuf, String> {
        let real = |p: &Path| p.canonicalize().ok();
        if path == self.path || real(&path).is_some_and(|p| Some(p) == real(&self.path)) {
            return Err("That is the original file, which txtPromto never changes. Choose another name".into());
        }
        let before = self.copy.replace(path);
        self.save().inspect_err(|_| self.copy = before)
    }
}

/// A new file next to the original, or in Documents if that folder is locked.
/// Never one that exists.
fn new_copy(original: &Path) -> Result<PathBuf, String> {
    let stem = original.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    // Editing a copy again gives "Name (edited 2)", not "Name (edited) (edited)".
    let base = match stem.rsplit_once(" (edited") {
        Some((base, n)) if !base.is_empty() && n.ends_with(')') => {
            let n = n.trim_end_matches(')').trim();
            if n.chars().all(|c| c.is_ascii_digit()) { base } else { &stem }
        }
        _ => &stem,
    };
    let folders = [original.parent().map(Path::to_path_buf), dirs::document_dir(), dirs::home_dir()];
    let mut problem = String::new();
    for folder in folders.into_iter().flatten() {
        for n in 1..1000 {
            let name = if n == 1 { format!("{base} (edited).pdf") } else { format!("{base} (edited {n}).pdf") };
            let path = folder.join(name);
            match std::fs::File::create_new(&path) {
                Ok(_) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    problem = e.to_string();
                    break;
                }
            }
        }
    }
    Err(format!("Could not make a copy of this PDF: {problem}"))
}

fn page_sizes(doc: &PdfDocument) -> Result<Vec<[f32; 2]>, String> {
    let sizes = doc.pages().page_sizes().map_err(|_| "Could not read the pages of this PDF")?;
    Ok(sizes.iter().map(|r| [r.width().value.max(1.0), r.height().value.max(1.0)]).collect())
}

fn serve(rx: &Receiver<ToEngine>, send: &dyn Fn(FromEngine)) {
    let pdfium = OnceCell::new();
    let mut open: Option<Open> = None;
    let mut wanted: VecDeque<Shot> = VecDeque::new();
    let mut pictures = VecDeque::new();
    let mut unread: VecDeque<usize> = VecDeque::new();
    let mut covers: VecDeque<PathBuf> = VecDeque::new();
    let save = |open: &mut Option<Open>| {
        if let Some(o) = open.as_mut().filter(|o| o.unsaved) {
            let result = o.save();
            send(FromEngine::Saved(o.key.clone(), result));
        }
    };

    loop {
        let busy = !(wanted.is_empty() && pictures.is_empty() && unread.is_empty());
        let idle = covers.is_empty() && open.as_ref().is_none_or(|o| !busy && !o.unsaved);
        let msg = if idle {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return save(&mut open),
            }
        };
        match msg {
            Some(ToEngine::Open(path)) => {
                save(&mut open);
                let result = open_file(&path, &pdfium);
                wanted.clear();
                unread.clear();
                match result {
                    Ok((book, pages)) => {
                        if matches!(pages, Some(Pages::Pdf(_))) {
                            unread = (0..book.len()).collect();
                        }
                        open = pages.map(|pages| Open {
                            key: book.key.clone(),
                            path: path.clone(),
                            pages,
                            original: Vec::new(),
                            applied: Vec::new(), stored: Default::default(),
                            copy: None,
                            unsaved: false,
                        });
                        send(FromEngine::Opened(path, Ok(Box::new(book))));
                    }
                    Err(e) => send(FromEngine::Opened(path, Err(e))),
                }
                continue;
            }
            Some(ToEngine::Close) => {
                save(&mut open);
                open = None;
                wanted.clear();
                unread.clear();
                continue;
            }
            Some(ToEngine::Covers(paths)) => {
                covers.extend(paths);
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
            Some(ToEngine::Edit { rev, edits }) => {
                if let Some(o) = &mut open
                    && let Some(Ok(pdfium)) = pdfium.get()
                {
                    let result = o.edit(pdfium, &edits);
                    if let Ok(e) = &result {
                        unread.retain(|p| !e.texts.iter().any(|t| t.0 == *p));
                    }
                    send(FromEngine::Edited(o.key.clone(), rev, result.map(Box::new)));
                }
                continue;
            }
            Some(ToEngine::Look(page, index)) => {
                if let Some(Open { key, pages: Pages::Pdf(doc), .. }) = &open
                    && let Some(look) = edit::look_at(doc, page, index)
                {
                    send(FromEngine::Look(key.clone(), look));
                }
                continue;
            }
            Some(ToEngine::SaveAs(path)) => {
                if let Some(o) = &mut open {
                    let result = o.save_as(path);
                    send(FromEngine::Saved(o.key.clone(), result));
                }
                continue;
            }
            Some(ToEngine::Flush(done)) => {
                save(&mut open);
                let _ = done.send(());
                continue;
            }
            None => {}
        }

        // The book being read comes before the ones on the shelf.
        if (open.is_none() || (!busy && !open.as_ref().is_some_and(|o| o.unsaved)))
            && let Some(path) = covers.pop_front()
        {
            if let Some(picture) = cover(&path, &pdfium) {
                send(FromEngine::Cover(path, picture));
            }
            continue;
        }

        let Some(Open { key, pages, unsaved, .. }) = &open else {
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
        } else if *unsaved {
            save(&mut open);
        } else if let Some(page) = unread.pop_front()
            && let Pages::Pdf(doc) = pages
        {
            send(FromEngine::Text(key.clone(), page, read_text(doc, page).unwrap_or_default()));
        }
    }
}

/// Whether the first page of a PDF is a cover, not a page of text or a blank
/// one: it has some colour, or is mostly not white.
fn is_cover(page: &image::RgbaImage) -> bool {
    let (mut colour, mut dark) = (0, 0);
    for p in page.pixels() {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        colour += usize::from(hi - lo > 40);
        dark += usize::from(hi < 225);
    }
    let all = page.pixels().len();
    colour * 50 > all || dark * 3 > all
}

/// The front of a book, small: a PDF's first page if that is a cover, an
/// EPUB's cover picture, or the picture itself. Text files have none.
fn cover(path: &Path, pdfium: &OnceCell<Result<Pdfium, String>>) -> Option<Picture> {
    // Twice the size it is shown at, for sharp screens.
    const BOX: [u32; 2] = [320, 480];
    let mut start = [0; 4];
    std::fs::File::open(path).ok()?.read_exact(&mut start).ok()?;
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut img = if start == *b"%PDF" || ext == "pdf" {
        let pdfium = pdfium.get_or_init(load_pdfium).as_ref().ok()?;
        let doc = pdfium.load_pdf_from_file(path, None).ok()?;
        let size = doc.pages().page_size(0).ok()?;
        let fit = BOX[1] as f32 * size.width().value / size.height().value.max(1.0);
        draw(&Pages::Pdf(doc), 0, BOX[0].min(fit as u32).max(1)).ok().filter(is_cover)?
    } else {
        let bytes = match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" => std::fs::read(path).ok()?,
            "epub" => epub::cover(&std::fs::read(path).ok()?)?,
            _ => return None,
        };
        image::load_from_memory(&bytes).ok()?.thumbnail(BOX[0], BOX[1]).to_rgba8()
    };
    // Pictures are opaque, so what shows through is white.
    for p in img.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    Some(Picture { width: img.width(), height: img.height(), rgba: img.into_raw() })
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
        pdf: false,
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
        book.pdf = true;
        book.sizes = page_sizes(&doc)?;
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
    let page = doc.pages().get(page as PdfPageIndex)?;
    // Page space can be rotated or cropped. Measure how it maps to the drawn
    // page once, then apply that to every character.
    let map = PageMap::of(&page)?;
    let text = page.text()?;
    let all = text.chars();
    let mut out = PageText::default();
    for (c, from) in page_chars(&text) {
        let bounds = from.filter(|_| c != '\n').and_then(|i| all.get(i).ok()?.loose_bounds().ok());
        out.chars.push(c);
        out.boxes.push(bounds.map_or([0.0; 4], |b| map.view_rect(&b)));
    }
    for i in 0..page.annotations().len() {
        let Ok(a) = page.annotations().get(i) else { continue };
        let kind = a.annotation_type();
        if (edit::is_mark(kind) || kind == PdfPageAnnotationType::Text)
            && let Some(note) = a.contents().filter(|n| !n.trim().is_empty())
            && let Ok(b) = a.bounds()
        {
            out.notes.push((map.view_rect(&b), note));
        }
    }
    Ok(out)
}
