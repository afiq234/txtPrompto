//! Drawing. Views read the state and dispatch actions; they never change it,
//! apart from taking a pending scroll and filling the text-page cache.

pub mod assistant;
pub mod dialogs;
pub mod home;
pub mod keys;
pub mod look;
pub mod model;
pub mod panes;
pub mod reader;
mod reading_timer;
pub mod roadmap;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod style;
pub mod title_bar;
pub mod toolbar;
