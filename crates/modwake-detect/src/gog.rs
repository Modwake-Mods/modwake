use std::path::PathBuf;

/// Install directory of a GOG game, from the keys GOG Galaxy writes.
#[cfg(windows)]
pub fn find_gog_game(game_id: &str) -> Option<PathBuf> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

    if game_id.is_empty() || !game_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    [r"SOFTWARE\WOW6432Node\GOG.com\Games", r"SOFTWARE\GOG.com\Games"]
        .iter()
        .find_map(|base| {
            machine
                .open_subkey(format!(r"{base}\{game_id}"))
                .ok()?
                .get_value::<String, _>("path")
                .ok()
                .map(PathBuf::from)
                .filter(|path| path.is_dir())
        })
}

#[cfg(not(windows))]
pub fn find_gog_game(_game_id: &str) -> Option<PathBuf> {
    None
}
