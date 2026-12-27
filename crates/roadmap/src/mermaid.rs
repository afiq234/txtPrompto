//! Reads the part of Mermaid that flowcharts use.
//!
//! Models write Mermaid well but not perfectly, so a line that makes no sense
//! is left out instead of spoiling the rest. Styling is ignored: the colours
//! are the reader's own. In a label, `<br/>` separates the title, a sentence
//! and a page: `a["Tides<br/>Why there are two<br/>p. 12"]`.

use std::collections::HashMap;

use crate::graph::{Direction, Edge, End, Group, Line, Node, Roadmap, Shape};

/// More than anyone could read, and a stop for a model that runs on.
const MAX_NODES: usize = 200;
const MAX_EDGES: usize = 400;
const MAX_LABEL: usize = 240;

/// The flowchart inside an answer, without fences or chatter around it.
pub fn extract(answer: &str) -> Option<String> {
    let mut lines = answer.lines().skip_while(|l| header(l).is_none()).peekable();
    lines.peek()?;
    let body: Vec<&str> = lines.take_while(|l| !l.trim_start().starts_with("```")).collect();
    Some(body.join("\n").trim_end().to_owned())
}

fn header(line: &str) -> Option<Direction> {
    let mut words = line.trim().split(|c: char| c.is_whitespace() || c == ';').filter(|w| !w.is_empty());
    if !matches!(words.next()?, "flowchart" | "graph" | "flowchart-elk") {
        return None;
    }
    match words.next() {
        None | Some("TD" | "TB" | "BT") => Some(Direction::Down),
        Some("LR" | "RL") => Some(Direction::Right),
        // A sentence that happens to start with "graph".
        Some(_) => None,
    }
}

pub fn parse(answer: &str) -> Result<Roadmap, String> {
    let text = extract(answer).ok_or("The model did not answer with a flowchart")?;
    let mut lines = text.lines();
    let direction = lines.next().and_then(header).unwrap_or_default();
    let mut reader = Reader::default();
    for line in lines {
        for statement in split(line) {
            reader.statement(statement.trim());
        }
    }
    let map = reader.finish(direction);
    if map.nodes.is_empty() { Err("The flowchart has nothing in it".into()) } else { Ok(map) }
}

/// At semicolons, but not those inside quotes.
fn split(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut quoted) = (Vec::new(), 0, false);
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&line[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&line[start..]);
    out
}

/// A node as mentioned: its name, and its label if this is where it has one.
type Mention = (String, Option<(Shape, String)>);

struct Link {
    label: String,
    line: Line,
    arrow: bool,
}

/// Where a statement starts, and each link with where it leads.
type Chain = (Vec<Mention>, Vec<(Link, Vec<Mention>)>);

#[derive(Default)]
struct Reader {
    nodes: Vec<Node>,
    /// Whether each node has had its label yet.
    labelled: Vec<bool>,
    index: HashMap<String, usize>,
    groups: Vec<Group>,
    /// The groups now open, innermost last.
    open: Vec<usize>,
    /// By name, as a name may turn out to be a group further down.
    edges: Vec<(String, String, Link)>,
}

impl Reader {
    fn statement(&mut self, s: &str) {
        let word = s.split(|c: char| c.is_whitespace() || c == ':').next().unwrap_or("");
        match word {
            "" | "classDef" | "class" | "style" | "linkStyle" | "click" | "direction" | "accTitle" | "accDescr" => {}
            _ if s.starts_with("%%") => {}
            "subgraph" => self.subgraph(s[word.len()..].trim()),
            "end" if s == "end" => {
                self.open.pop();
            }
            _ => {
                if let Some(chain) = chain(s) {
                    self.add(chain);
                }
            }
        }
    }

    fn subgraph(&mut self, s: &str) {
        let mut cursor = Cursor(s);
        // `subgraph one["Title"]`, or only a title, which is then also the name.
        let (id, title) = match cursor.mention() {
            Some((id, label)) if cursor.0.trim().is_empty() => {
                let title = label.map_or(id.clone(), |(_, l)| l);
                (id, title)
            }
            _ => (s.trim_matches('"').to_owned(), s.trim_matches('"').to_owned()),
        };
        self.open.push(self.groups.len());
        self.groups.push(Group { id, title: plain(&title).join(" ") });
    }

    fn add(&mut self, (first, rest): Chain) {
        // A lone word outside a group is more likely chatter than a node.
        if rest.is_empty() && self.open.is_empty() && first.iter().all(|(_, label)| label.is_none()) {
            return;
        }
        let mut from = self.mention_all(first);
        for (link, to) in rest {
            let to = self.mention_all(to);
            for a in &from {
                for b in &to {
                    if self.edges.len() < MAX_EDGES {
                        let link = Link { label: link.label.clone(), ..link };
                        self.edges.push((a.clone(), b.clone(), link));
                    }
                }
            }
            from = to;
        }
    }

    fn mention_all(&mut self, all: Vec<Mention>) -> Vec<String> {
        all.into_iter()
            .map(|(id, label)| {
                self.mention(&id, label);
                id
            })
            .collect()
    }

    fn mention(&mut self, id: &str, label: Option<(Shape, String)>) {
        let here = self.open.last().copied();
        let i = match self.index.get(id) {
            Some(i) => *i,
            None if self.nodes.len() >= MAX_NODES => return,
            None => {
                self.index.insert(id.to_owned(), self.nodes.len());
                self.nodes.push(Node { id: id.to_owned(), title: id.to_owned(), group: here, ..Default::default() });
                self.labelled.push(false);
                self.nodes.len() - 1
            }
        };
        let node = &mut self.nodes[i];
        if let Some((shape, text)) = label {
            // It belongs where it is described, not where it is pointed at.
            if !std::mem::replace(&mut self.labelled[i], true) {
                node.group = here.or(node.group);
            }
            node.shape = shape;
            describe(node, &text);
        } else if node.group.is_none() && !self.labelled[i] {
            node.group = here;
        }
    }

    fn finish(self, direction: Direction) -> Roadmap {
        let groups: HashMap<&str, usize> =
            self.groups.iter().enumerate().map(|(i, g)| (g.id.as_str(), i)).collect();
        // Mentioning a group by name made a node of it. Take those out again.
        let is_group = |n: &Node, labelled: bool| !labelled && groups.contains_key(n.id.as_str());
        let mut place = HashMap::new();
        let mut nodes = Vec::new();
        for (node, labelled) in self.nodes.iter().zip(&self.labelled) {
            if !is_group(node, *labelled) {
                place.insert(node.id.as_str(), nodes.len());
                nodes.push(node.clone());
            }
        }
        let end = |id: &str| {
            place.get(id).map(|i| End::Node(*i)).or_else(|| groups.get(id).map(|i| End::Group(*i)))
        };
        let edges = self
            .edges
            .iter()
            .filter_map(|(a, b, link)| {
                let (from, to) = (end(a)?, end(b)?);
                (from != to).then(|| Edge { from, to, label: link.label.clone(), line: link.line, arrow: link.arrow })
            })
            .collect();
        Roadmap { direction, nodes, groups: self.groups.clone(), edges }
    }
}

/// `a & b --> c -- why --> d`
fn chain(s: &str) -> Option<Chain> {
    let mut cursor = Cursor(s);
    let first = cursor.mentions()?;
    let mut rest = Vec::new();
    loop {
        cursor.space();
        if cursor.0.is_empty() {
            return Some((first, rest));
        }
        let link = cursor.link()?;
        rest.push((link, cursor.mentions()?));
    }
}

const SHAPES: [(&str, &[&str], Shape); 11] = [
    ("([", &["])"], Shape::Round),
    ("[[", &["]]"], Shape::Box),
    ("[(", &[")]"], Shape::Box),
    ("((", &["))"], Shape::Round),
    ("{{", &["}}"], Shape::Decision),
    ("[/", &["/]", "\\]"], Shape::Box),
    ("[\\", &["\\]", "/]"], Shape::Box),
    ("[", &["]"], Shape::Box),
    ("(", &[")"], Shape::Box),
    ("{", &["}"], Shape::Decision),
    (">", &["]"], Shape::Box),
];

struct Cursor<'a>(&'a str);

impl Cursor<'_> {
    fn space(&mut self) {
        self.0 = self.0.trim_start();
    }

    fn eat(&mut self, what: &str) -> bool {
        self.0.strip_prefix(what).map(|rest| self.0 = rest).is_some()
    }

    fn mentions(&mut self) -> Option<Vec<Mention>> {
        let mut out = vec![self.mention()?];
        loop {
            self.space();
            if !self.eat("&") {
                return Some(out);
            }
            out.push(self.mention()?);
        }
    }

    fn mention(&mut self) -> Option<Mention> {
        self.space();
        let mut end = 0;
        for (i, c) in self.0.char_indices() {
            let next = self.0[i + c.len_utf8()..].chars().next();
            // A dash may be part of a name, unless a link starts with it.
            let dash = c == '-' && i > 0 && next.is_some_and(char::is_alphanumeric);
            if !(c.is_alphanumeric() || c == '_' || c == '.' || dash) {
                break;
            }
            end = i + c.len_utf8();
        }
        let id = self.0[..end].to_owned();
        if id.is_empty() {
            return None;
        }
        self.0 = &self.0[end..];
        let mut label = None;
        for (open, close, shape) in SHAPES {
            if self.eat(open) {
                label = Some((shape, self.label(close)?));
                break;
            }
        }
        if self.eat(":::") {
            self.0 = self.0.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_' || c == '-');
        }
        Some((id, label))
    }

    fn label(&mut self, close: &[&str]) -> Option<String> {
        let inner = self.0.trim_start();
        // In quotes, brackets are ordinary letters.
        if let Some(quoted) = inner.strip_prefix('"')
            && let Some(at) = quoted.find('"')
        {
            let after = quoted[at + 1..].trim_start();
            if let Some(rest) = close.iter().find_map(|c| after.strip_prefix(c)) {
                self.0 = rest;
                return Some(quoted[..at].to_owned());
            }
        }
        let (at, end) = close.iter().filter_map(|c| Some((self.0.find(c)?, c.len()))).min()?;
        let text = self.0[..at].trim().trim_matches('"').to_owned();
        self.0 = &self.0[at + end..];
        Some(text)
    }

    fn link(&mut self) -> Option<Link> {
        self.eat("<");
        let run = self.run();
        if run.len() < 2 {
            return None;
        }
        let line = match run {
            r if r.contains('.') => Line::Dotted,
            r if r.contains('=') => Line::Thick,
            _ => Line::Solid,
        };
        let mut arrow = self.head();
        let mut label = String::new();
        // `-- why -->`: the first half has no head, and words follow it.
        if !arrow && matches!(run, "--" | "-." | "==") {
            let close = if run == "-." { ".-" } else { run };
            let at = self.0.find(close)?;
            label = self.0[..at].to_owned();
            self.0 = &self.0[at..];
            self.run();
            arrow = self.head();
        }
        self.space();
        if self.eat("|") {
            let at = self.0.find('|')?;
            label = self.0[..at].to_owned();
            self.0 = &self.0[at + 1..];
        }
        Some(Link { label: plain(label.trim().trim_matches('"')).join(" "), line, arrow })
    }

    fn run(&mut self) -> &'static str {
        let len = self.0.find(|c| !matches!(c, '-' | '.' | '=' | '~')).unwrap_or(self.0.len());
        let run = &self.0[..len];
        self.0 = &self.0[len..];
        // Only the kind matters from here on, not the length.
        match run {
            "" | "-" | "." | "=" | "~" => "",
            "--" => "--",
            "-." => "-.",
            "==" => "==",
            r if r.contains('.') => "-.-",
            r if r.contains('=') => "===",
            _ => "---",
        }
    }

    fn head(&mut self) -> bool {
        if self.eat(">") {
            return true;
        }
        // `--x` and `--o`, but not the first letter of a name.
        let mut chars = self.0.chars();
        if matches!(chars.next(), Some('x' | 'o')) && chars.next().is_some_and(char::is_whitespace) {
            self.0 = &self.0[1..];
            return true;
        }
        false
    }
}

/// The parts of a label, free of markup.
fn plain(text: &str) -> Vec<String> {
    let text: String = text.chars().take(MAX_LABEL).collect();
    let mut parts = vec![String::new()];
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(at) = rest.find('>')
            && rest[1..].starts_with(|c: char| c == '/' || c.is_ascii_alphabetic())
        {
            if rest[1..at].trim_matches(['/', ' ']).eq_ignore_ascii_case("br") {
                parts.push(String::new());
            }
            rest = &rest[at + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\n") {
            parts.push(String::new());
            rest = after;
            continue;
        }
        let entity = [("quot;", '"'), ("amp;", '&'), ("lt;", '<'), ("gt;", '>'), ("35;", '#'), ("39;", '\'')]
            .into_iter()
            .filter(|_| c == '#' || c == '&')
            .find_map(|(name, to)| Some((rest[1..].trim_start_matches('#').strip_prefix(name)?, to)));
        let last = parts.last_mut().expect("starts with one");
        if let Some((after, to)) = entity {
            last.push(to);
            rest = after;
        } else {
            if !matches!(c, '`' | '*') {
                last.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    parts.into_iter().map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

fn describe(node: &mut Node, text: &str) {
    let mut parts = plain(text);
    node.page = parts.last().and_then(|p| page(p));
    // A page alone would leave the node without a name.
    if node.page.is_some() && parts.len() > 1 {
        parts.pop();
    }
    let mut parts = parts.into_iter();
    if let Some(title) = parts.next() {
        node.title = title;
    }
    node.detail = parts.collect::<Vec<_>>().join(" ");
}

/// "p. 12", "pp. 12-15" and "Page 12" are all page 12.
fn page(text: &str) -> Option<usize> {
    let text = text.trim_matches(['(', ')', ' ']).to_lowercase();
    let digits = ["pages", "page", "pp", "p"].iter().find_map(|w| text.strip_prefix(w))?;
    let digits = digits.trim_start_matches(['.', ' ']);
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    // "p. 3 of the plan" is a sentence, not a page.
    let after = &digits[end..];
    let only = after.chars().all(|c| c.is_ascii_digit() || " -–,.p".contains(c));
    digits[..end].parse().ok().filter(|n| *n > 0 && only)
}
