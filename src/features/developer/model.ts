/**
 * The plugin being edited, held as plain JSON in the shape of plugin.toml.
 * Keys the editor does not know are kept as they are, so nothing written by
 * hand is lost. See docs/plugins.md for what every key means.
 */

export type Json = string | number | boolean | null | Json[] | JsonObject;
export interface JsonObject {
  [key: string]: Json | undefined;
}
export type Path = readonly (string | number)[];

export function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function getIn(root: Json | undefined, path: Path): Json | undefined {
  let current: Json | undefined = root;
  for (const key of path) {
    if (Array.isArray(current) && typeof key === "number") current = current[key];
    else if (isObject(current) && typeof key === "string") current = current[key];
    else return undefined;
  }
  return current;
}

/** A copy of `root` with `value` at `path`. `undefined` removes the key. */
export function setIn(root: Json | undefined, path: Path, value: Json | undefined): Json {
  if (path.length === 0) return value ?? null;
  const [key, ...rest] = path;
  if (typeof key === "number") {
    const list = Array.isArray(root) ? [...root] : [];
    if (value === undefined && rest.length === 0) list.splice(key, 1);
    else list[key] = setIn(list[key], rest, value);
    return list;
  }
  const object: JsonObject = isObject(root) ? { ...root } : {};
  if (value === undefined && rest.length === 0) delete object[key!];
  else object[key!] = setIn(object[key!], rest, value);
  return object;
}

export const str = (value: Json | undefined): string => (typeof value === "string" ? value : "");
export const strList = (value: Json | undefined): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];
export const objList = (value: Json | undefined): JsonObject[] =>
  Array.isArray(value) ? value.filter(isObject) : [];

/** Keys that must stay even when empty, because the manifest requires them. */
const KEEP_EMPTY = new Set(["launch.executable", "mods.directory"]);

/**
 * What gets written: empty texts and lists are left out, so the file only
 * has what the developer filled in. Tables stay, even empty, so a section
 * that was turned on keeps reporting what it is missing.
 */
export function clean(value: Json | undefined, path = ""): Json | undefined {
  if (value === null || value === undefined) return undefined;
  if (typeof value === "string") {
    const trimmed = value.trim();
    return trimmed === "" && !KEEP_EMPTY.has(path) ? undefined : trimmed;
  }
  if (typeof value === "number") return Number.isFinite(value) ? value : undefined;
  if (Array.isArray(value)) {
    const items = value
      .map((item) => clean(item, `${path}[]`))
      .filter((item) => item !== undefined);
    return items.length > 0 ? items : undefined;
  }
  if (isObject(value)) {
    const out: JsonObject = {};
    for (const [key, item] of Object.entries(value)) {
      const cleaned = clean(item, path ? `${path}.${key}` : key);
      if (cleaned !== undefined) out[key] = cleaned;
    }
    return out;
  }
  return value;
}

/** Order of the keys in the written file, per table. Unknown keys go last. */
const ORDER: Record<string, string[]> = {
  "": [
    "schema",
    "game",
    "stores",
    "paths",
    "launch",
    "mods",
    "mod_types",
    "choices",
    "plugins",
    "ini",
    "file_associations",
    "sources",
    "tools",
    "media",
    "script",
    "events",
    "permissions",
  ],
  game: ["id", "name", "short_name", "version", "author", "publisher", "category", "platforms"],
  stores: ["steam", "epic", "gog", "ubisoft", "nexus", "curseforge", "paths"],
  "paths[]": ["id", "candidates"],
  launch: ["executable", "required_files", "args", "via_steam", "alternatives", "platform"],
  "launch.alternatives[]": ["id", "name", "executable", "args", "prefer_if_exists", "platforms"],
  mods: [
    "directory",
    "layout",
    "conflicts",
    "installers",
    "extensions",
    "accept_any",
    "file_types",
    "inspect",
    "ignore",
    "metadata",
  ],
  "mods.metadata[]": ["file", "format", "fields", "update_keys"],
  "mod_types[]": ["id", "name", "color", "choice", "detect", "root", "install_to", "platforms"],
  "choices[]": ["id", "name", "description", "default"],
  plugins: [
    "provider",
    "extensions",
    "list_file",
    "active_prefix",
    "max_full",
    "max_light",
    "check_masters",
    "implicit",
    "data_dir",
    "sort",
  ],
  "plugins.sort": ["provider", "mode", "game", "masterlist", "prelude"],
  "ini[]": ["file", "section", "description", "set", "platforms"],
  "file_associations[]": ["extension", "name", "opens", "mod_type"],
  "sources[]": ["provider", "file", "project_types", "loaders"],
  "tools[]": [
    "id",
    "name",
    "description",
    "version",
    "url",
    "path",
    "shared",
    "args",
    "sha256",
    "launchable",
    "required",
    "platforms",
    "download",
  ],
  "tools[].download": [
    "url",
    "page",
    "sha256",
    "extract",
    "root",
    "mod_type",
    "copy",
    "auto",
    "platform",
  ],
  media: ["icon", "library", "banner", "header", "logo", "logo_position"],
  permissions: ["read", "write", "net", "exec"],
};

export function ordered(value: Json | undefined, path = ""): Json | undefined {
  if (Array.isArray(value)) return value.map((item) => ordered(item, `${path}[]`) as Json);
  if (!isObject(value)) return value;
  const order = ORDER[path] ?? [];
  const keys = Object.keys(value).sort((a, b) => {
    const ia = order.indexOf(a);
    const ib = order.indexOf(b);
    return (ia === -1 ? order.length : ia) - (ib === -1 ? order.length : ib);
  });
  const out: JsonObject = {};
  for (const key of keys) out[key] = ordered(value[key], path ? `${path}.${key}` : key);
  return out;
}

/** Older files have one `[mods.metadata]` table; the editor works with a list. */
export function normalize(draft: JsonObject): JsonObject {
  const mods = draft.mods;
  if (isObject(mods) && isObject(mods.metadata)) {
    return { ...draft, mods: { ...mods, metadata: [mods.metadata] } };
  }
  return draft;
}

/** The JSON text sent to the backend, which writes it as TOML. */
export function serialize(draft: JsonObject): string {
  return JSON.stringify(ordered(clean(draft)) ?? {});
}

// ---------------------------------------------------------------------------
// Choices offered by the editor, from the manifest reference.

export interface Option<T extends string = string> {
  value: T;
  label: string;
  hint?: string;
}

export const PLATFORMS: Option[] = [
  { value: "windows", label: "Windows" },
  { value: "linux", label: "Linux" },
  { value: "macos", label: "macOS" },
];

export const LAYOUTS: Option[] = [
  { value: "folder", label: "One folder per mod", hint: "<directory>/<mod>/<file>" },
  { value: "merge", label: "Merge into the directory", hint: "<directory>/<file>" },
];

export const CONFLICTS: Option[] = [
  {
    value: "priority",
    label: "Lower in the order wins",
    hint: "The mod lower in the load order wins.",
  },
  {
    value: "first",
    label: "Higher in the order wins",
    hint: "The mod higher in the load order wins.",
  },
  {
    value: "disable",
    label: "Disable the other mod",
    hint: "Enabling a mod disables the ones it conflicts with.",
  },
];

export const ROOTS: Option[] = [
  { value: "as_is", label: "As is", hint: "The archive as it is." },
  {
    value: "parent_of_match",
    label: "Folder of the match",
    hint: "The folder that contains the first match.",
  },
  {
    value: "find_data_root",
    label: "Find data root",
    hint: "The shallowest folder that looks like the data folder.",
  },
];

export const COLORS: Option[] = [
  { value: "accent", label: "Accent" },
  { value: "success", label: "Green" },
  { value: "warning", label: "Amber" },
  { value: "danger", label: "Red" },
];

export const METADATA_FORMATS: Option[] = [
  { value: "json", label: "JSON", hint: "Comments, trailing commas and a BOM are tolerated." },
  { value: "toml", label: "TOML", hint: "Such as the META-INF/mods.toml of a Forge mod." },
  { value: "lua", label: "Lua", hint: 'Top level key = "value" assignments.' },
];

export const METADATA_FIELDS = ["name", "version", "author", "description", "icon"] as const;

export const UPDATE_PROVIDERS: Option[] = [
  { value: "nexus", label: "Nexus Mods" },
  { value: "modrinth", label: "Modrinth" },
];

export const LOGO_PINS: Option[] = [
  { value: "BottomLeft", label: "Bottom left" },
  { value: "BottomCenter", label: "Bottom center" },
  { value: "UpperCenter", label: "Top center" },
  { value: "CenterCenter", label: "Center" },
];

export const SORT_PROVIDERS: Option[] = [
  { value: "builtin", label: "Built-in", hint: "Masters first, every plugin after its masters." },
  { value: "loot", label: "LOOT", hint: "libloot with LOOT's community rules." },
];

export const SORT_MODES: Option[] = [
  { value: "suggest", label: "Suggest", hint: "Show the moves before applying them." },
  { value: "auto", label: "Automatic", hint: "Apply the order directly." },
];

export const LOOT_GAMES = [
  "Oblivion",
  "OblivionRemastered",
  "Skyrim",
  "SkyrimSE",
  "SkyrimVR",
  "Fallout3",
  "FalloutNV",
  "Fallout4",
  "Fallout4VR",
  "Morrowind",
  "OpenMW",
  "Starfield",
];

export const OPENS_AS: Option[] = [
  { value: "mod", label: "A mod", hint: "Like Install mod. The game must accept the extension." },
  {
    value: "modpack",
    label: "A Modrinth modpack",
    hint: "For .mrpack files of games with instances.",
  },
];

export const SOURCE_PROVIDERS: Option[] = [
  { value: "modrinth", label: "Modrinth", hint: "Built in." },
  {
    value: "nexus",
    label: "Nexus Mods",
    hint: "Built in. Needs the Nexus Mods domain in Stores; list it here only to choose its place.",
  },
  { value: "api", label: "Any JSON API", hint: "Described by a catalog file in the plugin." },
];

export const EVENT_ACTIONS: Option[] = [
  {
    value: "check_plugins",
    label: "Check plugin masters",
    hint: "Warns when an active plugin misses a master.",
  },
];

/** Placeholders every path accepts, besides the ids of `[[paths]]`. */
export const PLACEHOLDERS = [
  "{game}",
  "{documents}",
  "{appdata}",
  "{local_appdata}",
  "{program_files}",
  "{program_files_x86}",
  "{home}",
  "{profile}",
  "{mod}",
];

export const RESERVED_PATH_IDS = PLACEHOLDERS.map((p) => p.slice(1, -1));

export const IMAGE_SLOTS = [
  {
    slot: "library",
    label: "Library capsule",
    size: "600 × 900",
    hint: "The cover on the games grid.",
    aspect: "aspect-[2/3]",
  },
  {
    slot: "banner",
    label: "Hero banner",
    size: "1920 × 620",
    hint: "The wide picture at the top of the game page.",
    aspect: "aspect-[1920/620]",
  },
  {
    slot: "logo",
    label: "Logo",
    size: "Transparent PNG",
    hint: "Drawn over the banner.",
    aspect: "aspect-[16/9]",
  },
  {
    slot: "icon",
    label: "Icon",
    size: "Square, 64 × 64 or more",
    hint: "Lists, favorites and the sidebar.",
    aspect: "aspect-square",
  },
  {
    slot: "header",
    label: "Header",
    size: "460 × 215",
    hint: "Optional wide capsule.",
    aspect: "aspect-[460/215]",
  },
] as const;

export type ImageSlot = (typeof IMAGE_SLOTS)[number]["slot"];

/** Lowercase letters, digits, - and _, as game ids allow. */
export function slugify(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "")
    .slice(0, 48);
}

/** Game ids: lowercase letters, digits, - and _. */
export const GAME_ID_PATTERN = /^[a-z0-9_-]+$/;
/** Ids inside a manifest (mod types, tools...): letters, digits, - and _. */
export const ID_PATTERN = /^[A-Za-z0-9_-]+$/;

/** The host of an https URL, or null. */
export function hostOf(url: string): string | null {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" ? parsed.host : null;
  } catch {
    return null;
  }
}
