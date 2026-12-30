//! EPUB: a zip of XHTML chapters with a reading order and a contents list.

use std::{
    collections::HashMap,
    io::{Cursor, Read},
};

use roxmltree::{Document, Node, ParsingOptions};
use zip::ZipArchive;

pub struct Epub {
    pub title: String,
    /// Markdown per chapter, in reading order.
    pub chapters: Vec<String>,
    /// Title, depth and chapter.
    pub contents: Vec<(String, usize, usize)>,
}

/// The most text to unpack from one book. A small file can claim to hold
/// gigabytes; real books stay far below this.
const MAX_TEXT: u64 = 96 << 20;

/// Tags nested deeper than this are flattened. Nothing real comes close, and
/// converting deep nesting uses stack for every level.
const MAX_DEPTH: usize = 2_000;

struct Zip<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    left: u64,
}

const TOO_BIG: &str = "This EPUB unpacks to far more text than a book, so it was not opened";

fn raw(zip: &mut Zip, name: &str) -> Result<Vec<u8>, String> {
    let file = zip.archive.by_name(name).map_err(|_| format!("This EPUB is missing {name}"))?;
    let mut bytes = Vec::new();
    file.take(zip.left + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    zip.left = zip.left.checked_sub(bytes.len() as u64).ok_or(TOO_BIG)?;
    Ok(bytes)
}

fn entry(zip: &mut Zip, name: &str) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&raw(zip, name)?).trim_start_matches('\u{feff}').to_owned())
}

/// How deep the tags nest, counting only those that must be closed.
fn depth(html: &str) -> usize {
    const LOOSE: &[&str] = &[
        "p", "li", "br", "hr", "img", "td", "th", "tr", "dt", "dd", "meta", "link", "input", "col", "option",
        "wbr", "source", "area", "base", "embed", "thead", "tbody", "tfoot",
    ];
    let (mut now, mut most) = (0_usize, 0);
    for tag in html.split('<').skip(1) {
        if tag.starts_with('/') {
            now = now.saturating_sub(1);
        } else if tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_lowercase();
            let closed = tag.split('>').next().is_some_and(|t| t.ends_with('/'));
            if !closed && !LOOSE.contains(&name.as_str()) {
                now += 1;
                most = most.max(now);
            }
        }
    }
    most
}

/// Only the text between tags.
fn strip_tags(html: &str) -> String {
    html.split('<').map(|part| part.split_once('>').map_or(part, |(_, text)| text)).collect::<Vec<_>>().join(" ")
}

fn xml(text: &str) -> Result<Document<'_>, String> {
    Document::parse_with_options(text, ParsingOptions { allow_dtd: true, ..Default::default() })
        .map_err(|e| format!("This EPUB has a damaged index: {e}"))
}

fn named<'a, 'b: 'a>(doc: &'a Document<'b>, name: &'a str) -> impl Iterator<Item = Node<'a, 'b>> {
    doc.descendants().filter(move |n| n.tag_name().name() == name)
}

/// Resolve `href` against the folder of `base`, dropping any #fragment.
fn resolve(base: &str, href: &str) -> String {
    let href = decode(href.split('#').next().unwrap_or(""));
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "." | "" => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn text_of(node: Node) -> String {
    let all: String = node.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect();
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn to_markdown(html: &str) -> String {
    if depth(html) > MAX_DEPTH {
        return strip_tags(html);
    }
    htmd::HtmlToMarkdown::builder()
        .skip_tags(vec!["script", "style", "head", "svg"])
        .build()
        .convert(html)
        .unwrap_or_default()
}

/// Where the package file is, which lists everything else.
fn package(zip: &mut Zip) -> Result<String, String> {
    let container = entry(zip, "META-INF/container.xml")?;
    named(&xml(&container)?, "rootfile")
        .find_map(|n| n.attribute("full-path"))
        .map(str::to_owned)
        .ok_or("This EPUB does not say where its index is".into())
}

/// The picture on the front, as the image file it came in.
pub fn cover(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut zip = Zip { archive: ZipArchive::new(Cursor::new(bytes)).ok()?, left: MAX_TEXT };
    let opf_path = package(&mut zip).ok()?;
    let opf_text = entry(&mut zip, &opf_path).ok()?;
    let opf = xml(&opf_text).ok()?;
    let pictures: Vec<Node> = named(&opf, "item")
        .filter(|n| n.attribute("media-type").is_some_and(|t| t.starts_with("image/") && !t.contains("svg")))
        .collect();
    let marked = named(&opf, "meta").find(|n| n.attribute("name") == Some("cover")).and_then(|n| n.attribute("content"));
    let says_cover = |n: &Node, name: &str| n.attribute(name).is_some_and(|v| v.to_lowercase().contains("cover"));
    // EPUB 3 marks the picture, EPUB 2 points to it, and some books only name it so.
    let known = pictures
        .iter()
        .find(|n| n.attribute("properties").is_some_and(|p| p.split(' ').any(|p| p == "cover-image")))
        .or_else(|| pictures.iter().find(|n| marked.is_some() && n.attribute("id") == marked))
        .or_else(|| pictures.iter().find(|n| says_cover(n, "id") || says_cover(n, "href")))
        .and_then(|n| n.attribute("href"))
        .and_then(|href| raw(&mut zip, &resolve(&opf_path, href)).ok());
    if known.is_some() {
        return known;
    }

    // Others only have it on a page: the one called the cover, or the first.
    let guide = named(&opf, "reference")
        .find(|n| n.attribute("type").is_some_and(|t| t.eq_ignore_ascii_case("cover")))
        .and_then(|n| n.attribute("href"));
    let first = named(&opf, "itemref").next().and_then(|n| n.attribute("idref"));
    let first = named(&opf, "item").find(|n| first.is_some() && n.attribute("id") == first);
    let page = resolve(&opf_path, guide.or(first.and_then(|n| n.attribute("href")))?);
    let html = entry(&mut zip, &page).ok()?;
    let picture = raw(&mut zip, &resolve(&page, first_picture(&html)?)).ok()?;
    // A small or wide one is a logo or an ornament.
    let (w, h) = image::ImageReader::new(Cursor::new(&picture)).with_guessed_format().ok()?.into_dimensions().ok()?;
    (w >= 200 && h >= w).then_some(picture)
}

/// Where the first picture of a page is, from an `img` or an SVG `image`.
fn first_picture(html: &str) -> Option<&str> {
    html.split('<').skip(1).find_map(|tag| {
        let name = tag.split(|c: char| c.is_whitespace()).next()?;
        let attribute = match name.rsplit(':').next()?.to_ascii_lowercase().as_str() {
            "img" => "src=",
            "image" => "href=",
            _ => return None,
        };
        let value = tag.split('>').next()?.split_once(attribute)?.1;
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    })
}

pub fn read(bytes: &[u8]) -> Result<Epub, String> {
    let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not a readable EPUB: {e}"))?;
    let mut zip = Zip { archive, left: MAX_TEXT };
    if zip.archive.index_for_name("META-INF/encryption.xml").is_some()
        && zip.archive.index_for_name("META-INF/rights.xml").is_some()
    {
        return Err("This EPUB is copy-protected, so it can only be opened in its own store's reader".into());
    }

    let opf_path = package(&mut zip)?;
    let opf_text = entry(&mut zip, &opf_path)?;
    let opf = xml(&opf_text)?;

    let title = named(&opf, "title").map(text_of).find(|t| !t.is_empty()).unwrap_or_default();
    let mut paths = HashMap::new();
    let mut toc = None;
    for item in named(&opf, "item") {
        let (Some(id), Some(href)) = (item.attribute("id"), item.attribute("href")) else { continue };
        let path = resolve(&opf_path, href);
        let is_nav = item.attribute("properties").is_some_and(|p| p.split(' ').any(|p| p == "nav"));
        let is_ncx = item.attribute("media-type") == Some("application/x-dtbncx+xml");
        if is_nav || (is_ncx && toc.is_none()) {
            toc = Some(path.clone());
        }
        paths.insert(id, path);
    }

    let mut chapters = Vec::new();
    let mut index = HashMap::new();
    for item in named(&opf, "itemref") {
        let Some(path) = item.attribute("idref").and_then(|id| paths.get(id)) else { continue };
        let html = match entry(&mut zip, path) {
            Ok(html) => html,
            Err(e) if e == TOO_BIG => return Err(e),
            // One missing chapter should not hide the others.
            Err(_) => continue,
        };
        let md = to_markdown(&html);
        // A chapter with nothing to read still needs a number for links to it.
        index.insert(path.clone(), chapters.len().saturating_sub(usize::from(md.trim().is_empty())));
        if !md.trim().is_empty() {
            chapters.push(md);
        }
    }
    if chapters.is_empty() {
        return Err("This EPUB has no readable chapters".into());
    }

    let mut contents = Vec::new();
    if let Some(path) = toc
        && let Ok(text) = entry(&mut zip, &path)
        && let Ok(doc) = xml(&text)
    {
        let nested = |n: &Node, tag: &str| n.ancestors().skip(1).filter(|a| a.tag_name().name() == tag).count();
        for n in named(&doc, "navPoint") {
            let label = n.children().find(|c| c.tag_name().name() == "navLabel").map(text_of);
            let src = n.children().find(|c| c.tag_name().name() == "content").and_then(|c| c.attribute("src"));
            if let (Some(label), Some(src)) = (label, src)
                && let Some(ch) = index.get(&resolve(&path, src))
            {
                contents.push((label, nested(&n, "navPoint"), *ch));
            }
        }
        let first_nav = named(&doc, "nav").next();
        for a in first_nav.iter().flat_map(|n| n.descendants()).filter(|n| n.tag_name().name() == "a") {
            if let Some(ch) = a.attribute("href").and_then(|h| index.get(&resolve(&path, h))) {
                contents.push((text_of(a), nested(&a, "ol").saturating_sub(1), *ch));
            }
        }
    }
    Ok(Epub { title, chapters, contents })
}
