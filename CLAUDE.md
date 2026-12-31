# Modwake

Modwake es un gestor de mods de código abierto (licencia GPL-3.0-or-later). Cada juego es un plugin (`plugin.toml` + script Rhai opcional) que el usuario instala en `%APPDATA%/Modwake/plugins`, y los plugins corren dentro de un sandbox de permisos.

## Stack

- Tauri 2 + workspace de Rust en `crates/*`; la app de escritorio está en `src-tauri`.
- Frontend React 19 + TypeScript + Tailwind v4 en `src` (`ui/` componentes, `features/` pantallas).
- Los tipos de `src/bindings` se generan desde Rust con ts-rs (`npm run bindings`).

## Principios

- Nunca tocar los archivos originales del juego: los mods se enlazan desde una biblioteca y se pueden quitar sin dejar rastro.
- Cada cambio de mods crea un punto de restauración (deshacer).
- Los conflictos deben ser claros: qué mod gana, sobre qué archivos y por qué.
- Prioridad de mods (qué archivo gana) y orden de plugins (qué registro gana en el juego) son cosas distintas y se muestran por separado.
- Los plugins no pueden hacer nada que su manifiesto no declare, y el usuario puede revocar cada permiso.
- Modwake es GPL-3.0-or-later desde que integra libloot (orden de plugins de LOOT). Toda dependencia debe ser compatible con GPL-3.0; licencias propietarias o incompatibles (p. ej. solo-no-comercial) no se añaden.

## Interfaz

- La interfaz es limpia y moderna, sin ningún elemento nativo del sistema. Nunca usar `<select>`, `<datalist>`, `<input type="checkbox|radio|range|number|file|color|date">` ni diálogos `alert`/`confirm`/`prompt` del navegador.
- Usar siempre los componentes de `src/ui`: `Select` + `MenuItem` (desplegables), `Combobox` (texto con sugerencias), `Checkbox`, `Switch`, `Slider`, `TextInput`/`fieldClass`, `Dialog`, `useConfirm`, `useToast`, `Tooltip`. Si falta uno, se crea en `src/ui` con el mismo estilo antes de usarlo.
- Los colores, radios y superficies salen de los tokens (`src/styles/tokens.css`) y de `mw-panel`; no colores sueltos.
- Los popovers (menús, combobox, tooltips) van por encima de los diálogos: `z-[400]` o más, `Dialog` usa `z-[300]`.
- Los textos largos llevan `truncate`/`min-w-0` o se ajustan; nada se solapa ni se sale de su caja.

Formato de plugins: [docs/plugins.md](docs/plugins.md).
