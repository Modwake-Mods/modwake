# Modwake

An open source mod manager. Every game is a plugin, and plugins run inside a permission sandbox.

Modwake ships without games. Plugins are installed by the user into `%APPDATA%/Modwake/plugins`.

Built with Tauri 2, Rust and React.

## Layout

| Path | Purpose |
| --- | --- |
| `crates/modwake-core` | Domain types shared across crates. No IO. |
| `crates/modwake-plugin` | Plugin manifest, permission sandbox, metadata extraction and the Rhai script host. |
| `crates/modwake-storage` | App directories, settings and the SQLite mod database. |
| `crates/modwake-install` | Safe archive extraction, FOMOD installers, conflict detection, INI edits and deployment of mods into the game folder. |
| `crates/modwake-loadorder` | Bethesda plugin headers, `plugins.txt` and a basic load order sort. |
| `crates/modwake-detect` | Finds installed games (Steam and GOG). |
| `src-tauri` | The desktop shell. Thin commands that wire the crates to the UI. |
| `src` | React frontend. `ui/` holds the components, `features/` the screens. |

TypeScript types in `src/bindings` are generated from the Rust types. Run `npm run bindings` after changing a type that crosses the IPC boundary.

## Development

Requirements: Node 20+, a stable Rust toolchain and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev
```

Checks:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
npm run typecheck
npm run lint
```

## Data directory

User data lives in `%APPDATA%/Modwake`: `plugins/`, `themes/`, `profiles/default/<game>/mods/`, `settings.json` and `modwake.db`.

## How mods work

Installed mods live in a library under `profiles/default/<game>/mods`. Enabling a mod links its files into the game folder (hardlinks by default, symlinks or copies if you prefer). When a file Modwake did not create is in the way, it asks before replacing it, and puts it back when the mod is turned off.

- **Conflicts**: when two mods provide the same file, the per-game rule decides who wins (load order, first mod, or disable the other). The Conflicts tab shows every overlap and the files involved.
- **Profiles**: each profile stores which mods are enabled, their order and the plugin list. Profiles share the library, so switching is instant.
- **Undo**: every change creates a restore point. Ctrl+Z or the history menu goes back; removed and updated mods are kept in a trash folder until their restore point expires.
- **Plugins**: games with a plugin load order (Bethesda games) get a Plugins tab, separate from mod priority.

## Plugins and themes

See [docs/plugins.md](docs/plugins.md). Themes are plain CSS in `themes/<name>/main.css`. They cannot load remote resources.

## License

GPL-3.0-or-later.
