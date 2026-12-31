use std::path::PathBuf;

/// The folder a registry value names. `spec` is a key and a value name, as in
/// `HKEY_LOCAL_MACHINE/SOFTWARE/Maxis/The Sims 4:Install Dir`. Both the 64 and
/// the 32-bit view of the registry are read.
#[cfg(windows)]
pub fn find_registry_folder(spec: &str) -> Option<PathBuf> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
        RegKey,
    };

    let (key, value) = spec.rsplit_once(':')?;
    let key = key.replace('/', "\\");
    let (root, path) = key.split_once('\\')?;
    let root = match root {
        "HKEY_LOCAL_MACHINE" | "HKLM" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" | "HKCU" => HKEY_CURRENT_USER,
        _ => return None,
    };
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY].iter().find_map(|view| {
        RegKey::predef(root)
            .open_subkey_with_flags(path, KEY_READ | view)
            .ok()?
            .get_value::<String, _>(value)
            .ok()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
    })
}

#[cfg(not(windows))]
pub fn find_registry_folder(_spec: &str) -> Option<PathBuf> {
    None
}
