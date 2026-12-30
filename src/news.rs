//! What changed in each version, for readers. The notes are `CHANGELOG.md`,
//! built into the program, so they need no network and always fit this copy.
//!
//! Development builds share one version number for weeks. So what is new to
//! someone is told by how many notes they were shown before, not by versions.

use std::sync::LazyLock;

static NEWS: LazyLock<News> = LazyLock::new(|| News::parse(include_str!("../CHANGELOG.md")));

/// The notes of this copy.
pub fn news() -> &'static News {
    &NEWS
}

#[derive(Debug, PartialEq)]
pub struct Note {
    pub version: String,
    /// Markdown.
    pub text: String,
}

/// Newest first.
#[derive(Debug, PartialEq)]
pub struct News(pub Vec<Note>);

impl News {
    pub fn parse(text: &str) -> Self {
        let mut version = "";
        let mut notes = Vec::new();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("## ") {
                version = v.trim();
            } else if let Some(note) = line.strip_prefix("- ") {
                notes.push(Note { version: version.into(), text: note.trim().into() });
            }
        }
        Self(notes)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many notes are new to someone who was shown `seen` of them. A copy
    /// from before there were notes has shown none: the newest version will do.
    pub fn unseen(&self, seen: usize) -> usize {
        if seen > 0 {
            return self.len().saturating_sub(seen);
        }
        self.0.iter().take_while(|n| n.version == self.0[0].version).count()
    }

    /// The newest `count` notes as Markdown, under their versions if those differ.
    pub fn markdown(&self, count: usize) -> String {
        let notes = &self.0[..count.min(self.len())];
        let many = notes.iter().any(|n| n.version != notes[0].version);
        let (mut out, mut version) = (String::new(), "");
        for note in notes {
            if many && note.version != version {
                version = &note.version;
                out += &format!("\n### Version {version}\n\n");
            }
            out += &format!("- {}\n", note.text);
        }
        out
    }
}
