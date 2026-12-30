//! Reusable GPUI components.
//!
//! Nothing here knows what the application is about. A component takes plain
//! values and callbacks, reads its colours from the [`Palette`], and leaves
//! every decision to whoever uses it. The gallery in `examples/gallery.rs`
//! shows all of them without an application behind them.

pub mod controls;
pub mod font;
pub mod loader;
pub mod menu_bar;
pub mod palette;
pub mod split;
pub mod surface;
pub mod text_block;

pub use controls::{Row, SliderRow, SliderRowEvent, Swatch, chip, chip_on, choice, icon, icon_button, primary};
pub use loader::{Loader, Motion};
pub use menu_bar::{BarItem, BarMenu, MenuBar};
pub use palette::{ActivePalette, Palette};
pub use surface::{EmptyState, Popup, Toast, card, modal, quote, veil};
pub use text_block::TextBlock;
