use std::path::PathBuf;

/// Install directory of a Ubisoft Connect game, from the keys the launcher writes.
#[cfg(windows)]
pub fn find_ubisoft_game(game_id: &str) -> Option<PathBuf> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

    if game_id.is_empty() || !game_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    [r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs", r"SOFTWARE\Ubisoft\Launcher\Installs"]
        .iter()
        .find_map(|base| {
            machine
                .open_subkey(format!(r"{base}\{game_id}"))
                .ok()?
                .get_value::<String, _>("InstallDir")
                .ok()
                .map(PathBuf::from)
                .filter(|path| path.is_dir())
        })
}

#[cfg(not(windows))]
pub fn find_ubisoft_game(_game_id: &str) -> Option<PathBuf> {
    None
}
