//! The fonts on this computer that can be stored in a PDF.

use std::{collections::BTreeMap, path::PathBuf, sync::OnceLock};

struct Face {
    path: PathBuf,
    weight: u16,
    italic: bool,
}

fn all() -> &'static BTreeMap<String, Vec<Face>> {
    static ALL: OnceLock<BTreeMap<String, Vec<Face>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut out: BTreeMap<String, Vec<Face>> = BTreeMap::new();
        for f in db.faces() {
            let fontdb::Source::File(path) = &f.source else { continue };
            let Some((name, _)) = f.families.first().filter(|_| f.stretch == fontdb::Stretch::Normal) else { continue };
            if db.with_face_data(f.id, |bytes, _| usable(bytes)) == Some(true) {
                out.entry(name.clone()).or_default().push(Face {
                    path: path.clone(),
                    weight: f.weight.0,
                    italic: f.style != fontdb::Style::Normal,
                });
            }
        }
        out
    })
}

/// A plain TrueType file with letters, whose maker allows storing it in
/// documents.
fn usable(bytes: &[u8]) -> bool {
    let short = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    if !matches!(bytes.get(..4), Some([0, 1, 0, 0] | b"true")) {
        return false;
    }
    let table = |tag: &[u8]| {
        (0..short(4)? as usize).map(|i| 12 + 16 * i).find(|at| bytes.get(*at..at + 4) == Some(tag)).and_then(|at| long(at + 8))
    };
    // The two lowest rights bits that matter: 2 forbids it, 0x200 allows
    // pictures of the letters only.
    let rights = table(b"OS/2").and_then(|at| short(at + 8)).unwrap_or(0);
    // Symbol fonts have no letters to type.
    let symbols = table(b"cmap").is_none_or(|cmap| {
        let n = short(cmap + 2).unwrap_or(0) as usize;
        !(0..n).any(|i| {
            let id = (short(cmap + 4 + 8 * i), short(cmap + 6 + 8 * i));
            matches!(id, (Some(0), Some(_)) | (Some(3), Some(1 | 10)))
        })
    });
    table(b"glyf").is_some() && rights & 0xf != 2 && rights & 0x200 == 0 && !symbols
}

/// The families to choose from, by name. Slow the first time.
pub fn families() -> &'static [&'static str] {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<&str> = all().keys().map(String::as_str).filter(|n| !n.starts_with('.')).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    })
}

/// The family that a font inside a PDF comes from, if it is installed.
/// "ABCDEF+TimesNewRomanPS-BoldMT" is "Times New Roman".
pub fn like(name: &str) -> Option<&'static str> {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let name = name.split_once('+').map_or(name, |(_, n)| n);
    // A hyphen starts the style, but some families have one of their own.
    let whole = [Some(name), name.rsplit_once(['-', ',']).map(|(n, _)| n), name.split(['-', ',']).next()];
    whole.into_iter().flatten().map(plain).find_map(|name| {
        let short = name.strip_suffix("psmt").or(name.strip_suffix("ps")).or(name.strip_suffix("mt")).unwrap_or(&name);
        families().iter().copied().find(|f| [name.as_str(), short].contains(&plain(f).as_str()))
    })
}

/// The file of the member of a family nearest to what is wanted.
pub fn read(family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
    let weight = if bold { 700 } else { 400 };
    let face = all().get(family)?.iter().min_by_key(|f| (f.italic != italic, f.weight.abs_diff(weight)))?;
    std::fs::read(&face.path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fonts_that_may_be_stored_are_offered() {
        let font = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
        assert!(usable(font));
        assert!(!usable(b"OTTO") && !usable(b"") && !usable(&font[..200]));
        // Forbid it, as the makers of some fonts do.
        let mut closed = font.to_vec();
        let at = (0..64).map(|i| 12 + 16 * i).find(|at| &font[*at..at + 4] == b"OS/2").unwrap();
        let table = u32::from_be_bytes(font[at + 8..at + 12].try_into().unwrap()) as usize;
        closed[table + 9] = 2;
        assert!(!usable(&closed));
    }

    #[test]
    fn every_family_offered_can_be_read() {
        for f in families() {
            assert!(read(f, true, false).is_some_and(|b| usable(&b)), "{f}");
            assert_eq!(like(&format!("ABCDEF+{}-Bold", f.replace(' ', ""))).map(str::to_lowercase).is_some(), true, "{f}");
        }
    }
}
