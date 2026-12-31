//! Everything the app does that isn't drawing: talking to a BlueBubbles server, keeping a
//! local copy in SQLite, and turning it into rows for the UI. No Qt here.

pub mod api;
pub mod attachments;
pub mod codes;
pub mod config;
pub mod diff;
pub mod engine;
pub mod login;
pub mod rows;
pub mod socket;
pub mod store;
