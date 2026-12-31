//! Locates installed games on the machine.

mod epic;
mod gog;
mod registry;
mod steam;
mod ubisoft;

pub use epic::find_epic_game;
pub use gog::find_gog_game;
pub use registry::find_registry_folder;
pub use steam::{find_steam_game, steam_root};
pub use ubisoft::find_ubisoft_game;
