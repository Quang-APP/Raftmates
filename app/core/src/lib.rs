//! Everything of Raftmates that is not on screen. The window only reads from here and calls into here, so all of it can be
//! tested without one.

pub mod act;
pub mod board;
pub mod chat;
pub mod date;
pub mod disk;
pub mod engine;
pub mod import;
pub mod io;
pub mod brands;
pub mod lang;
pub mod link;
pub mod md; pub mod merge;
pub mod model;
pub mod pen;
pub mod query;
pub mod shrink;
pub mod rank;
pub mod store;
pub mod text;
mod tls;
pub mod ws;

pub use lang::{Lang, plural, t};
pub use model::*;

pub mod update;
