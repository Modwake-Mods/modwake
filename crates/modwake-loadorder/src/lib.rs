//! Bethesda style plugin load orders: `plugins.txt`, TES4 headers and a
//! basic sort that keeps masters first and dependencies before dependents.
//!
//! `larian` handles the other kind: Baldur's Gate 3's `modsettings.lsx`.

mod header;
pub mod larian;
mod list;
mod sort;

pub use header::{read_header, PluginHeader};
pub use list::{read_plugins_txt, write_plugins_txt, ListEntry};
pub use sort::{suggest_order, SortInput};
