//! txtPromto: a reader with an assistant beside the page.
//!
//! The app is data plus one function. `state` holds everything, `action` lists
//! everything that can happen, `update` is the only code that changes state,
//! and `runtime` does the outside work `update` asks for. The files in
//! `assets/tables` decide which models, assistant actions, themes, light
//! levels and shortcuts exist.

pub mod action;
pub mod ai;
pub mod app;
pub mod color;
pub mod command;
pub mod data;
pub mod doc;
pub mod light;
pub mod menu;
pub mod news;
pub mod runtime;
pub mod state;
pub mod ui;
pub mod update;
pub mod upgrade;
