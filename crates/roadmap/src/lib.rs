//! Roadmaps of a book, drawn on this computer.
//!
//! The parts, each usable and testable alone:
//!
//! 1. [`brief`] picks the text and asks a model for a Mermaid flowchart. The
//!    model is a function handed in, so this crate never talks to one itself.
//! 2. [`mermaid`] reads that flowchart into a [`Roadmap`].
//! 3. [`layout`] decides where everything goes.
//! 4. `view` draws it with GPUI. It is behind the feature `view`.
//!
//! To look for a fault without the app: `cargo test -p promto-roadmap
//! --no-default-features` for 1 to 3, and `cargo run -p promto-roadmap
//! --example demo -- file.mmd` for 4.

pub mod brief;
pub mod graph;
pub mod layout;
pub mod mermaid;
#[cfg(feature = "view")]
pub mod view;

pub use graph::Roadmap;
