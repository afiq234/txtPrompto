//! A roadmap as plain data.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Down,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Box,
    /// A start, an end or a milestone.
    Round,
    /// A choice.
    Decision,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// The page it is about, counted from 1 as a reader would.
    pub page: Option<usize>,
    pub shape: Shape,
    /// Index into [`Roadmap::groups`].
    pub group: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    Node(usize),
    Group(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    #[default]
    Solid,
    Dotted,
    Thick,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: End,
    pub to: End,
    pub label: String,
    pub line: Line,
    pub arrow: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roadmap {
    pub direction: Direction,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    pub edges: Vec<Edge>,
}
