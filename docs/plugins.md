# Writing a game plugin

A plugin is a folder with a `plugin.toml`. The folder name does not matter, the `game.id` does. Plugins live in `%APPDATA%/Modwake/plugins/<name>`; nothing is bundled with the app.

The manifest schema is 1.

```toml
schema = 1

[game]
id = "fallout4"
name = "Fallout 4"
version = "0.1.0"

[stores]
steam = "377160"
# gog = "..."

[launch]
executable = "Fallout4.exe"
required_files = ["Fallout4.exe", "Data/Fallout4.esm"]

[[launch.alternatives]]
id = "f4se"
executable = "f4se_loader.exe"
prefer_if_exists = true

[mods]
directory = "Data"
layout = "merge"
conflicts = "priority"
installers = ["fomod"]

[[mod_types]]
id = "f4se"
detect = ["**/f4se_loader.exe"]
root = "parent_of_match"
install_to = "{game}"

[[mod_types]]
id = "data"
detect = ["**/*.{esp,esm,esl,ba2}", "**/{Meshes,Textures,Scripts,Interface,F4SE}/**"]
root = "find_data_root"
install_to = "{game}/Data"

[plugins]
provider = "bethesda"
extensions = ["esm", "esp", "esl"]
list_file = "{local_appdata}/Fallout4/plugins.txt"
active_prefix = "*"
max_full = 255
max_light = 4096
check_masters = true
implicit = ["Fallout4.esm", "DLCRobot.esm"]

[plugins.sort]
provider = "loot"
mode = "suggest"
game = "Fallout4"
masterlist = "https://raw.githubusercontent.com/loot/fallout4/v0.29/masterlist.yaml"
prelude = "https://raw.githubusercontent.com/loot/prelude/v0.29/prelude.yaml"

[[ini]]
file = "{documents}/My Games/Fallout4/Fallout4Custom.ini"
section = "Archive"
set = { bInvalidateOlderFiles = "1", sResourceDataDirsFinal = "" }
description = "Load loose files from mods"

[script]
entry = "main.rhai"

[events]
on_before_launch = [
  { action = "check_plugins" },
  { script = "check_f4se" },
]

[permissions]
read = ["{game}"]
write = []
net = ["raw.githubusercontent.com"]
exec = []
```

Unknown keys are rejected so typos fail loudly.

## Finding the game

`[stores]` holds the store ids used to find the game: `steam` (app id), `epic` (the `AppName` in the Epic Games Launcher manifests), `gog` (product id, read from the GOG Galaxy registry keys) and `ubisoft` (the id under `Ubisoft\Launcher\Installs`). Then come `paths`, and the subfolders of the folders the user added in Settings › Stores that hold every `required_files` entry. Only the stores the user turned on are searched. `game.steam_app_id` is another way to write `steam`. The user can always pick the folder by hand in Settings › Games.

`stores.paths` lists folders checked in order when no store finds the game, with placeholders, for games outside any store: `paths = ["{appdata}/.minecraft"]`.

`stores.registry` lists Windows registry values that hold the game's folder, for launchers without a list of their games: `registry = ["HKEY_LOCAL_MACHINE/SOFTWARE/Maxis/The Sims 4:Install Dir"]`.

`launch.required_files` must exist for the folder to count as the game.

Modwake only looks in the stores the user has (Settings › Stores; none chosen means all of them).

`stores.nexus` is the game's Nexus Mods domain, such as `nexus = "fallout4"`. When the user lets Modwake open Nexus Mods links (Settings › Integrations), an `nxm://` link for that domain is downloaded with the user's API key and installed into this game. It also adds Nexus Mods to the Explore tab (see [Nexus Mods](#nexus-mods)) and "Browse mods on Nexus Mods" to the game's menu.

`stores.curseforge` is the game on CurseForge: its name in the website's addresses, such as `curseforge = "sims4"` for `curseforge.com/sims4`, or its numeric id, such as `"432"` for Minecraft. It adds CurseForge to the Explore tab and "Browse mods on CurseForge" to the game's menu. When the user lets Modwake open CurseForge links and saves a CurseForge API key (Settings › Integrations), a `curseforge://install?addonId=..&fileId=..` link for that game is downloaded and installed into this game. No host has to be in `permissions.net`. Files whose authors do not allow other apps to download them open on the CurseForge website instead. For games with `[instances]`, Explore also lists CurseForge modpacks.

### Instances

Some games are played from several folders that a launcher makes, one per modpack: Minecraft's CurseForge, Prism Launcher and Modrinth App instances, or the folder a third party launcher points at. A plugin opts in with `[instances]`; without it the game has a single folder, as before.

With `[instances]`, `{game}` is the instance in use. The user picks it next to Play, adds any folder ("Add instance folder"), or makes an empty one in Modwake's data folder. The mods library is shared; each instance keeps its own mods profile, and switching instances takes the mods out of one folder and puts them into the other. The instance folder only needs to exist: `launch.required_files` is not checked there.

```toml
[instances]
default_name = "Minecraft Launcher (.minecraft)"   # name of the folder found as usual
custom = true                                     # let the user add folders (default)
compatible = { quilt = ["fabric"] }               # loaders whose mods another loader runs

[[instances.sources]]
launcher = "CurseForge"
folders = ["{home}/curseforge/minecraft/Instances/*"]   # a last `*` makes every subfolder an instance
file = "minecraftinstance.json"                         # describes each instance; folders without it are skipped
format = "json"                                          # json (default), toml or ini
fields = { name = "name", version = "gameVersion", loader = "baseModLoader.name" }
launch = "curseforge"                                    # [[launch.alternatives]] id that starts it
managed = true                                           # the launcher manages the mods folder itself

[[instances.sources]]
launcher = "Prism Launcher"
folders = ["{appdata}/PrismLauncher/instances/*"]
file = "instance.cfg"
format = "ini"
fields = { name = "name" }
game_dir = ".minecraft"                                  # the game folder inside the instance

[[instances.sources]]
launcher = "Minecraft Launcher"
list = "{appdata}/.minecraft/launcher_profiles.json"     # one file listing several instances
entries = "profiles"
fields = { name = "name", version = "lastVersionId", path = "gameDir" }
```

`fields` are dotted keys (`baseModLoader.name`, `list.0`) for `name`, `version`, `loader`, `loader_version` and, in lists, `path`. A loader written with its version (`forge-47.4.32`) is split; a version id that names a known loader (`fabric-loader-0.16.0-1.20.1`) gives the loader too. Known loaders are those of the plugin's `[[sources]]`.

Each source needs `launcher` and either `folders` or `list` (with `entries`). Mods whose mod type is a known loader that the instance does not run get a "Wrong loader" tag, and Explore filters by the instance's loader and version until the user picks others. In launch arguments, `{instance}` is the instance's folder name, for launchers that start one directly (`args = ["--launch", "{instance}"]`). Before switching to a `managed` instance the user is warned that its launcher may remove the mods Modwake links.

### Mod loaders

Games whose mods need a loader that is not a plain file (a launcher version, say) can let Modwake install it, like a launcher does. Nothing is game specific: the plugin says where versions are listed, which files make an install and which program, if any, runs the loader's own installer.

```toml
[game_versions]                       # offered in the "Game version" list
url = "https://example.com/versions.json"
items = "versions"                    # path to the items (default "*": the root array)
version = "id"                        # path to the version inside each item
stable = "type"                       # bool field, or a string equal to stable_value
stable_value = "release"

[[runtimes]]                          # found, never downloaded
id = "java"
name = "Java"
candidates = ["{appdata}/.launcher/runtime/*/bin/java.exe"]
env = { JAVA_HOME = "bin/java.exe" }
command = "java"                      # also looked for on PATH
missing = "What to tell the user when it is not found."

[loader_profile]                      # entry added to a launcher's list after an install
file = "{root}/launcher_profiles.json"
key = "profiles/modwake-{instance_id}"
value = { name = "{instance_name} ({loader_name})", lastVersionId = "{version_id}", gameDir = "{instance}" }

[[loaders]]
id = "fabric"                         # the id mods and catalogs use
name = "Fabric"
description = "Shown under the name."
recommended = true                    # suggested to people who do not know which to pick
version_id = "fabric-loader-{loader_version}-{game_version}"
installed = "{root}/versions/{version_id}/{version_id}.json"   # exists: steps are skipped
remove = ["{root}/versions/{version_id}"]                       # deleted with the last instance using it
unsupported = ["1.20.1"]              # game versions it is not offered for

[loaders.versions]                    # same keys as [game_versions]
url = "https://example.com/loader/{game_version}"
version = "loader/version"
recommended = { url = "https://example.com/promos.json", path = "promos/{game_version}-recommended" }

[[loaders.install]]
create = "{root}/launcher_profiles.json"   # written when missing
content = '{ "profiles": {} }'

[[loaders.install]]
fetch = "https://example.com/{loader_version}/installer.jar"   # to = "..." or a scratch file, {file}

[[loaders.install]]
run = "java"                          # a [[runtimes]] id, listed in permissions.exec
args = ["-jar", "{file}", "--installClient", "{root}"]
```

Paths are `/`-separated keys. `*` takes every element of an array (or value of an object), `name[key=value]` the elements of array `name` whose `key` is `value`, and a number one element. Versions without a `stable` field count as stable unless they carry a pre-release tag (`alpha`, `beta`, `rc`, `pre`, `snapshot`). Loader versions are sorted newest first, part by part; game versions keep the publisher's order. The recommended version is the publisher's, else the newest stable one.

Templates may use `{root}` (the folder the plugin finds, where launchers keep shared files), `{instance}`, `{instance_id}`, `{instance_name}`, `{game_version}`, `{loader_version}`, `{version_id}`, `{loader_name}`, `{file}` and the system folders. Version names from the network must be letters, digits, `.`, `-`, `_` or `+` before they reach a path or an argument. Files inside `{root}` or `{instance}` may always be written; anywhere else needs `permissions.write`, every URL needs its host in `permissions.net`, and a `run` step needs its runtime in `permissions.exec`. Each step has exactly one of `create`, `fetch` or `run`.

An instance that already runs a loader (detected, or set by the user) gets none. Modwake records what it installed: replacing the version or choosing "Remove loader" takes the launcher entry out and deletes the `remove` paths when no other instance uses that version. When the enabled mods of an instance need a loader it lacks, the mods list says so and offers the one most of them are made for.

### Named folders

Some folders are only known at run time. The Sims 4 user folder, for example, is translated with the game language ("The Sims 4", "Les Sims 4", "Die Sims 4"...). `[[paths]]` declares such a folder once; the first candidate that exists wins, and the last segment of a candidate may contain `*`. The id then works as a placeholder everywhere else, permissions included.

```toml
[[paths]]
id = "user"
candidates = [
  "{documents}/Electronic Arts/The Sims 4",
  "{documents}/Electronic Arts/*Sims 4",
]

[mods]
directory = "{user}/Mods"
```

When each store uses its own folder, `stores` names it, so Modwake knows where the folder will be before the game creates it:

```toml
stores = { gog = "{local_appdata}/Skyrim Special Edition GOG" }
```

Path ids cannot reuse a built-in placeholder name. When no candidate exists the placeholder has no value, so it grants nothing and installs that need it fail with a clear message.

## Launching

`launch.executable` runs from the game folder, or from its own folder when it is a placeholder path outside the game (`{program_files_x86}/Minecraft Launcher/MinecraftLauncher.exe`), with `launch.args` plus the arguments the user adds in Settings › Games.

`[[launch.alternatives]]` lists other executables that start the game, such as script extenders. With `prefer_if_exists = true` the alternative becomes the default launcher whenever its executable is present. The store the game was found in (Steam, Epic Games Store or Ubisoft Connect) is offered as a launcher too; stores ignore the extra arguments. Unless the user picks one, Play uses a preferred alternative that exists, else the store the game came from, else `executable`. `launch.via_steam = true` offers Steam even when the game was found elsewhere.

The user picks the launcher used by Play, or starts any other one from the arrow next to it. Play waits while the game's mods are being deployed.

## Mods and deployment

`mods.directory` is where mods are deployed, relative to the game folder, or a placeholder path such as `{user}/Mods` that the plugin may write. `mods.layout` decides how:

| Layout | Result |
| --- | --- |
| `folder` | Each mod keeps its folder: `<directory>/<mod>/<file>`. |
| `merge` | Files are merged into the directory: `<directory>/<file>`. |

Archives are always accepted: `.zip`, `.7z` and `.rar`. The format is read from the file itself, not its extension, and an archive with a single top folder is unwrapped. `mods.extensions` lists loose file types that can be installed too, such as `.package`; each file becomes its own mod.

`[[mods.file_types]]` adds named filters to the Install mod dialog, after "All supported files" and "Archives". Their extensions are accepted like `mods.extensions`.

```toml
[[mods.file_types]]
name = "Sims 4 packages (CC)"
extensions = ["package"]
```

Modwake checks what an installed mod holds. When no mod type detects it, and it has none of the accepted file types nor a metadata file, the mod is unknown: it goes to the "Unknown" group and, unless the user allows unknown mods in Settings › General, it cannot be turned on. Mods installed before are never marked. Write `detect` patterns that cover every kind of mod the game takes. For games whose mods can be any file, turn the check off:

```toml
[mods]
accept_any = true
```

A plugin with no `detect` patterns, `extensions` or `[[mods.metadata]]` accepts everything too.

`mods.inspect` lists zip based file types, such as `jar`, whose contents mod type patterns can see as if the file were a folder: `**/*.jar/fabric.mod.json` matches a Fabric mod.

`mods.ignore` lists globs of names in the game's mods folder that Scan for existing mods never offers to import, such as `workshop-*`.

`mods.exclude` lists globs of files that never go to the game, relative to the mod, such as the `manifest.json` and `icon.png` of a Thunderstore package. Tools are deployed whole.

`mods.clear_cache` lists caches the game builds again by itself. Modwake deletes them after a deployment; the plugin must be allowed to write them.

`[[ensure_files]]` creates a file the game needs to find mods, only when it is missing. The plugin must be allowed to write it:

```toml
[[ensure_files]]
file = "{user}/Mods/Resource.cfg"
content = """
Priority 500
PackedFile *.package
"""
```

Deployment links files into the game folder. When a mod needs a path another file already has, Modwake asks (Settings › General): leave that file, or put the mod's in its place and bring the original back when the mod is turned off. Original game files are never lost, and removing a mod moves it to a trash folder so a restore point can bring it back. Deployments run one game at a time in a queue; while a game is in it, its mods, plugins and Play are locked.

The original archive of every installed mod is kept, so the mod can be installed again with other FOMOD options or another mod type (Reinstall).

### File associations

`[[file_associations]]` offers a file type to the system, so a double click opens it with Modwake. The plugin only declares it: the user turns each one on in Settings › Games › File associations, and Modwake registers it, for that Windows account only, and gives the files back to the previous program when it is turned off.

```toml
[[file_associations]]
extension = "mrpack"          # without the dot
name = "Modrinth modpack"     # what the system calls these files
opens = "modpack"             # "mod" (default): like Install mod; "modpack": like a modpack
# mod_type = "scripts"        # the mod type to use when several accept the file
```

An opened file goes to the game that registered it, exactly as if it had been picked with Install mod. `opens = "mod"` needs the extension in `mods.extensions` or `mods.file_types`; `opens = "modpack"` is for `.mrpack` and games with `[instances]`. Programs, scripts and formats that belong to other apps (`exe`, `jar`, `zip`, `txt`...) are refused.

### Modwake packages

Every game accepts `.modwk` files in Install mod, with nothing to declare. A package is a zip where each folder at the top is one mod, installed by the rules of the game like any archive. Packages exported by Modwake (More menu, or a selection of mods) also carry each mod's type, icon, name and origin in its `.modwake` folder.

### Existing mods

The first time a game is opened, Modwake scans its mods folder for mods it does not manage, such as ones installed by hand before Modwake, and offers to import them. The More menu of the game runs the scan again. Imported mods move to the library and are deployed back.

### Steam Workshop

`workshop = true` in `[stores]`, together with `steam`, adds "Browse mods on the Steam Workshop" to the game's menu. Folders named `workshop-<id>`, or inside the game's Workshop folder, are recognised by the scan, which asks Steam for their title, author and picture. No key is needed; a Steam Web API key (Settings › Integrations) adds authors and required mods.

### Conflicts

`mods.conflicts` sets the default rule when two mods provide the same file. The user can change it per game.

| Value | Rule |
| --- | --- |
| `priority` | The mod lower in the load order wins. |
| `first` | The mod higher in the load order wins. |
| `disable` | Enabling a mod disables the enabled mods it conflicts with. |

### Mod types

`[[mod_types]]` are checked top to bottom when a mod is installed; the first one whose `detect` globs match decides where the mod goes. `**` crosses folders and `{a,b}` lists alternatives. Matching ignores case.

`name` shows a label under the mod name, and `color` tints it: `accent`, `success`, `warning`, `danger` or any CSS color.

| `root` | Folder of the archive that becomes the mod |
| --- | --- |
| `as_is` | The archive as it is. |
| `parent_of_match` | The folder that contains the first match. |
| `find_data_root` | The shallowest folder that looks like the data folder, which drops wrapper folders. |

`install_to` must start with `{game}` or with a folder in `permissions.write`. `{mod}` is the mod's folder name, for types that keep one folder per mod: `install_to = "{user}/Mods/{mod}"`. Without mod types every mod goes to `mods.directory`.

`[[mod_types.place]]` sends some files of the mod to another folder, without their own folders. The Sims 4 uses it for mods that also bring gallery items:

```toml
[[mod_types.place]]
files = ["**/*.{trayitem,blueprint}"]
install_to = "{user}/Tray"
```

### Choices

Sometimes one mod works with several systems of the game, such as a GTA San Andreas script that both CLEO and ModLoader load, or a jar that both Fabric and Quilt load. Give those mod types the same `choice` and declare it:

```toml
[[choices]]
id = "loader"
name = "Mod loader"
description = "Loader that mods made for more than one loader are installed for."
default = "fabric"        # optional; without it Modwake asks

[[mod_types]]
id = "fabric"
name = "Fabric"
choice = "loader"
detect = ["**/*.jar/fabric.mod.json"]
install_to = "{game}/mods"

[[mod_types]]
id = "quilt"
name = "Quilt"
choice = "loader"
detect = ["**/*.jar/quilt.mod.json", "**/*.jar/fabric.mod.json"]
install_to = "{game}/mods"
```

When the first matching type has a choice, every other type of that choice that matches is a candidate. The user's answer in Settings › Games decides; "Always ask" shows a dialog at each install, where the answer can be remembered.

### FOMOD installers

With `installers = ["fomod"]`, archives that contain `fomod/ModuleConfig.xml` open a setup wizard. Modwake reads the XML natively: steps, groups, option types, conditions on flags and files, `requiredInstallFiles`, `conditionalFileInstalls`, `alwaysInstall` and `installIfUsable`. Installers that only ship a C# script (`fomod/script.cs`) are refused, because they run foreign code.

## Plugin load order

`[plugins]` turns on the Plugins tab. Two orders exist and are shown apart: mod priority decides which file wins, the plugin order decides which record wins inside the game.

- `provider = "bethesda"` reads the TES4 header of each plugin: master flag, light flag and the masters it needs.
- `provider = "larian"` reads the `.pak` mods of Baldur's Gate 3 and keeps `modsettings.lsx`, given in `list_file`. Entries of the file Modwake does not know are kept.
- `list_file` is written with `active_prefix` in front of active plugins. Masters load first.
- `max_full` and `max_light` are shown against the active counts. Light plugins (`.esl` or the light flag) count against `max_light`.
- `check_masters` warns before launch when an active plugin needs a master that is not active.
- `implicit` plugins always load first, in order, and are not written to the list.
- `implicit_file` is a file of the game that lists more of them, one per line, such as `{game}/Skyrim.ccc`.
- `data_dir` is the folder with the plugin files, relative to the game or with a placeholder. It defaults to `mods.directory`.
- `[plugins.sort]` adds a Sort button. `mode = "suggest"` shows the moves before applying them. The built-in sorter puts masters first and every plugin after its masters.
- With `provider = "loot"`, Modwake sorts with libloot, the library behind LOOT, built into Modwake: no LOOT install and no extra window. `game` is LOOT's name of the game (`Oblivion`, `OblivionRemastered`, `Skyrim`, `SkyrimSE`, `SkyrimVR`, `Fallout3`, `FalloutNV`, `Fallout4`, `Fallout4VR`, `Morrowind`, `OpenMW`, `Starfield`). `masterlist` and `prelude` are https URLs of LOOT's community rules; their host must be in `permissions.net`. They are downloaded at most once a day and cached in `%APPDATA%/Modwake/loot/<game>`, so sorting also works offline once they were fetched. Plugins libloot cannot read are left out of the sort. When sorting fails, the built-in sorter is used and the dialog says why.

The Plugins tab has two switches per game: activate the plugins of a mod when it is enabled, and sort after every deploy.

Modwake is GPL-3.0-or-later, the license of libloot.

## INI tweaks

Each `[[ini]]` is an optional change the user turns on in Settings › Games. Modwake backs up the previous values and restores them when the tweak is turned off. Keep tweaks optional: some, like loose-file loading in Fallout 4, are reported to cause crashes on certain game versions.

## Metadata

Most games only need the declarative `[mods.metadata]` table. `format` is `lua` (top level `key = "value"` assignments), `json` (comments, trailing commas and a BOM are tolerated, as in SMAPI manifests) or `toml`. `fields` maps a Modwake field (`name`, `version`, `author`, `description`, `icon`) to the key used by the game. A `*` in a folder of `file` matches any folder, as in `file = "*/manifest.json"` for RedLoader mods. A mod's own files can always be read: they are in Modwake's library, so no `read` permission is needed.

A part of `file` that names a zip based file is read inside it: `file = "*.jar/fabric.mod.json"`. A key with dots goes deeper (`quilt_loader.metadata.name`), a number picks a list item, and any other key on a list reads its first item, so `mods.displayName` reads the first `[[mods]]` of a Forge `mods.toml`. Lists of names (`["A", {"name": "B"}]`) and maps of names to roles become `A, B`; an icon given per size gives the largest. An icon inside an archive is copied out once to the mod's `.modwake` folder, which is never deployed. Values with `${...}` placeholders left by build tools are ignored.

Mods of several formats list several tables, tried in order; the first file a mod has wins:

```toml
[[mods.metadata]]
file = "*.jar/fabric.mod.json"
format = "json"
fields = { author = "authors" }

[[mods.metadata]]
file = "*.jar/META-INF/mods.toml"
format = "toml"
fields = { name = "mods.displayName", version = "mods.version" }
```

`update_keys` links a mod to its page on a mod site, so Modwake shows the page and looks for updates even for mods it did not download:

```toml
[mods.metadata]
file = "manifest.json"
format = "json"
update_keys = { field = "UpdateKeys", providers = { nexus = "Nexus:{id}" } }
```

The field may hold a string or a list. Each provider maps to a pattern where `{id}` is the mod id. Providers are `nexus` (needs `[stores] nexus`) and `modrinth`.

Two more fields let Modwake find missing dependencies from the mods' own files: `id` is the key of the mod's id, and `requires` the keys, separated by commas, of the ids it needs (a string, a list, or objects with the same id key). `requires_flag` names a key of those objects that is `false` when the other mod is optional.

```toml
fields = { name = "Name", id = "UniqueID", requires = "Dependencies, ContentPackFor", requires_flag = "IsRequired" }
```

### Dependencies

When a mod is downloaded, Modwake keeps what its site says it needs in `.modwake/source.json`; mods downloaded earlier are filled in by the update check. The files of the mod are used when the site says nothing. A dependency counts as installed when a mod from the same page, or with the same name, is enabled, or when it names a tool of the plugin that is in place.

## Scripts

For anything the manifest cannot express, point `[script]` at a [Rhai](https://rhai.rs) file.

```rhai
// Metadata hook. The returned map overrides the declarative metadata field by field.
fn on_mod_load(folder, dir) {
    #{ name: folder, version: "1" }
}

// Check named in [events]. Returns warnings; an empty array means fine.
fn check_f4se(game) {
    if dir_exists(game + "/Data/F4SE/Plugins") && !file_exists(game + "/f4se_loader.exe") {
        return ["F4SE plugins are installed but F4SE is not."];
    }
    []
}
```

Scripts have no IO of their own. The host functions are `read_text(path)`, `file_exists(path)`, `dir_exists(path)`, `run_tool(id, args)` and, in checks, `folder(id)` for the plugin's other folders (`folder("user")` is `{user}`), and all go through the sandbox. Execution is bounded in operations, call depth and string size.

## Events

`[events] on_before_launch` runs before the game starts. Each step is either a built-in action (`{ action = "check_plugins" }`) or a script function (`{ script = "check_f4se" }`). Problems are shown to the user, who can launch anyway.

## Permissions

Nothing is allowed unless the manifest lists it. The user turns permissions off per kind in Settings › Games: one switch for all of `read`, one for all of `write`, and so on, with the entries listed under it. A plugin rarely works with half of a kind, so there is no finer choice. Settings › Permissions blocks a kind for every game at once; that wins over the per game switches without changing them.

| Key | Meaning |
| --- | --- |
| `read` | Directories the plugin may read. |
| `write` | Directories the plugin may write. |
| `net` | Hosts the plugin may contact. |
| `exec` | Ids of the `[[tools]]` a script may run. |

`fs_read` and `fs_write` are accepted as other names of `read` and `write`.

Paths accept `{game}`, `{profile}`, `{mod}`, `{local_appdata}`, `{documents}`, `{appdata}`, `{program_files}`, `{program_files_x86}` and `{home}` placeholders, plus the ids of `[[paths]]`. A placeholder with no value grants nothing. Paths are canonicalized before the check, so `..` and symlinks cannot escape a grant.

The plugin list (`[plugins]`) and each `[[ini]]` tweak are listed as permissions of their own, so the user can stop Modwake from touching those files.

## Help

Games that need some setup can bring a guide: `docs/en.md` in the plugin folder, and a translation per language, such as `docs/es.md`. The game page then shows a Help button. Modwake opens the file for its own language, or the English one. The first `#` heading is the title of the window.

## Media

`[media]` points at artwork inside the plugin: `icon`, `library` (600×900 capsule), `banner` (1920×620 hero), `header` and `logo`. `logo_position` is a pin (`BottomLeft`, `BottomCenter`, `UpperCenter`, `CenterCenter`) or Steam's convention: a box of `width_pct` × `height_pct` percent of the banner, pinned at `pinned_position`, that the logo is fitted into.

```toml
logo_position = { pinned_position = "BottomLeft", width_pct = 24.96, height_pct = 41.02 }
```

Steam publishes these values per app as `library_assets.logo_position`.

## Online catalogs

`[[sources]]` adds an Explore tab to search and install mods from an online catalog. Modrinth is built in (`provider = "modrinth"`). Any other site with a JSON API is described by the plugin itself (`provider = "api"`, below).

```toml
[[sources]]
provider = "modrinth"
project_types = ["mod", "resourcepack", "shader"]
loaders = ["fabric", "neoforge", "forge", "quilt"]

[permissions]
net = ["api.modrinth.com", "cdn.modrinth.com"]
```

Every request needs its host in `permissions.net`, over https. A download is installed like any archive, with the loader picked in the filters preferred as mod type, and shows in Downloads.

### Modrinth links and modpacks

CurseForge modpacks work in the same way, from Explore or from a `.zip` (or its unpacked folder) with a `manifest.json` whose `manifestType` is `minecraftModpack`. Their files are looked up with the user's CurseForge API key. Files whose authors do not allow other apps to download them are named at the end, to get them from the website.

When the user lets Modwake open Modrinth links (Settings › Integrations), a `modrinth://mod/<slug>` link from the Modrinth App buttons of modrinth.com is installed into the first game whose `provider = "modrinth"` source lists that kind of project. Mods get the version that fits the instance in use; a mod already installed from the same project is replaced.

Modpacks (`project_types` includes `"modpack"`, or a `.mrpack` file dropped on the game) need `[instances]`. A pack is a zip with `modrinth.index.json`, which lists files to download with their hashes, and `overrides/` with files copied as they are. Modwake:

- makes a new instance for the pack, with the game version and loader of its `dependencies`, and starts using it;
- downloads every listed file (skipping files the client does not use), checks its sha512, and only from `cdn.modrinth.com`, `github.com`, `raw.githubusercontent.com` and `gitlab.com`, which must also be in `permissions.net`;
- installs each jar under `mods/` as its own mod, so it can be turned off or updated alone; other files and the overrides go in as mods of the mod type whose `install_to` is `{game}` (Minecraft's `instance_files`), keeping their paths;
- leaves `.disabled` files off, and groups all of it under a separator named after the pack.

The loader itself is not installed: the user points their launcher at the new instance folder with the version and loader the notice names.

### Nexus Mods

Nexus Mods is built in: `stores.nexus` alone adds it to the Explore tab, after the `[[sources]]` of the plugin. List it as a source only to choose its place:

```toml
[stores]
nexus = "sonsoftheforest"

[[sources]]
provider = "nexus"

[[sources]]
provider = "api"
file = "catalog.toml"
```

With more than one site, a list before the search bar picks which one to browse. Modwake talks to Nexus Mods with the user's own API key (Settings › Integrations); without one, the tab explains how to connect it and offers the website. No host has to be in `permissions.net`, but a user who turns off the plugin's network permission hides it. Answers are kept for some minutes to save requests.

Nexus Mods only gives direct downloads to Premium accounts. For the others, Modwake opens the file's page in the browser. When Modwake is the program that opens `nxm://` links, that page is the "Mod manager download" one, whose link comes back to Modwake; otherwise it is the plain files page.

Collections (`nxm://<domain>/collections/<slug>/revisions/<n>`) install into the game of their domain. Premium accounts download every file; for the others Modwake opens each file's page and goes on to the next when its link arrives. The authors' FOMOD choices and mod order are applied. Files bundled inside the collection, binary patches and plugin rules are not.

### CurseForge

CurseForge is built in too: `stores.curseforge` adds it to the Explore tab. It needs the user's own API key. Files whose authors do not allow other apps open on the website.

### Any site: `catalog.toml`

```toml
[[sources]]
provider = "api"
file = "catalog.toml"   # in the plugin folder; this is the default
```

The catalog file says which addresses to ask and where each field sits in the JSON answers. Modwake turns the answers into its own format, so the Explore tab, the project page, the versions, reinstalling and update checks work as with Modrinth. Fields take either a path or a template:

- A path is JSON keys joined by dots: `author.name`. A key that meets an array reads every item (`tags.name` gives every tag name); a number picks one (`files.0.url`).
- Text with `{braces}` is a template: `https://site.com{canonicalPath}`. In the `url` of `[project]` and `[versions]`, `{id}` is the project id, encoded so it cannot change the address.

```toml
id = "sotf-mods"            # stored with each mod; letters, digits and -
name = "SOTF Mods"          # shown in the list of sites
icon = "media/soft-mods.png" # optional; a picture inside the plugin folder
search_sort = "relevance"   # order used while the search box has text
types = [{ id = "mod", name = "Mods" }, { id = "library", name = "Libraries" }]
sorts = [{ id = "trending", name = "Trending" }, { id = "downloads", name = "Downloads" }]  # first = default

[search]
url = "https://sotf-mods.com/api/v2/mods"
params = { game = "sotf" }  # always sent
text_param = "q"
sort_param = "sort"
type_param = "type"
category_param = "category" # sent once per picked category
page_param = "page"         # pages counted from 1; or offset_param
limit_param = "pageSize"
max_limit = 100
items = "items"             # the list of projects
total = "total"             # without it, pages continue while they come back full

[search.fields]
id = "id"
title = "name"
description = "shortDescription"
author = "userDisplayName"
icon = "thumbnail.url"
image = "thumbnail.url"     # optional, as the next one: a wide picture for the cards view
avatar = "userAvatarUrl"    # the author's picture; also created (a date) and size (bytes)
downloads = "downloads"
follows = "followers"
updated = "lastReleasedAt"
type = "kind"
categories = ["category.name"]
url = "https://sotf-mods.com{canonicalPath}"

[categories]                # or list = [{ id = "...", name = "..." }]
url = "https://sotf-mods.com/api/v2/categories"
items = "items"
id = "slug"                 # sent to the search
name = "name"               # shown
type = "kind"               # only the categories of the selected type

[project]
url = "https://sotf-mods.com/api/v2/mods/{id}"
root = ""                   # path of the project when the answer wraps it
body = "descriptionHtml"    # Markdown or HTML, sanitized before it is shown
gallery = "gallery"
gallery_url = "url"
gallery_title = "alt"
license = "license"
published = "publishedAt"
member_name = "author.displayName"
member_avatar = "author.avatarUrl"
links = [{ label = "Source", url = "sourceUrl" }]
# body_url = "https://site.com/api/{id}/readme"   # when the text is in another answer
# [project.fields] replaces [search.fields] for the project page.

# [project.dependencies]    # the projects it needs
# items = "dependencies"
# id = "{namespace}/{name}"
# name = "name"
# url = "https://site.com/{namespace}/{name}"

[versions]
url = "https://sotf-mods.com/api/v2/mods/{id}/versions"
items = "items"             # newest first, or unsorted = true to sort by published
id = "id"
number = "version"
changelog = "changelogHtml"
published = "publishedAt"
downloads = "downloadsCount"
channel = "channel"         # release, beta or alpha; updates only offer releases
file_name = "fileName"
size = "fileSize"
sha256 = "sha256"           # checked after the download when present
download = "https://sotf-mods.com{downloadPath}"
```

Every address must use https, and the hosts of the API, the pictures and the downloads must be in `permissions.net`. The ids `modrinth`, `nexus`, `curseforge`, `web` and `id` are reserved.

## Platforms

Modwake loads each manifest for the operating system it runs on (`windows`, `linux` or `macos`). Entries for other systems are left out, so the user never sees a tool or launcher that cannot work there.

```toml
[game]
platforms = ["windows", "linux"]   # the plugin is not offered elsewhere; empty: all

[launch]
executable = "Game.exe"

[launch.platform.linux]            # replaces executable, required_files or args
executable = "Game.x86_64"
required_files = ["Game.x86_64"]

[[launch.alternatives]]
id = "loader"
executable = "Loader.exe"
platforms = ["windows"]

[[tools]]
id = "loader"
name = "Loader"
path = "{game}/Loader.exe"
platforms = ["windows"]

[tools.download]
url = "https://example.com/loader-windows.zip"
sha256 = "..."

[tools.download.platform.linux]    # another file on Linux: url or page, sha256, extract, root
url = "https://example.com/loader-linux.zip"
sha256 = "..."
```

`platforms` also works on `[[mod_types]]` and `[[ini]]`. A download override with a `url` or `page` replaces the default file and its `sha256`. Unknown platform names are refused when the plugin loads.

## Tools

A tool is a program the plugin uses or offers. It can be shipped inside the plugin, installed in the game folder, or shared by every plugin.

```toml
[[tools]]
id = "ktech"
name = "ktech"
description = "Converts Klei .tex textures to PNG."
path = "tools/ktools/ktech.exe"
sha256 = "..."
launchable = false
```

- `path` is relative to the plugin folder and must stay inside it, or starts with `{game}/` for a program installed in the game, such as SMAPI or a script extender.
- `shared = "<id>"` uses `%APPDATA%/Modwake/tools/<id>/tool.toml` instead of a path. That file has `path` (relative to its folder), and optionally `name`, `description`, `version`, `url` and `sha256`. Tools shared like this are installed once for every game.
- `version` and `url` are shown in the Tools tab. When the tool is missing, `url` becomes a Get button.
- `args` are passed when the user opens the tool, with `{game}` replaced by the game folder.
- When `sha256` is set the tool refuses to run if the file changed.
- Scripts call `run_tool("ktech", [arg1, arg2])` and get stdout back. It needs `exec = ["ktech"]`. Arguments are passed directly, never through a shell, and a run is cut off after 30 seconds.
- `launchable = true` adds an Open button to the Tools tab.
- `required = true` marks a tool the game's mods need. A tool installed into the game folder (below) is listed in the Tools tab, not with the mods: the user can turn it off after a warning, and remove it only when it is not required.
- `recommended = true` marks a tool many mods need. The first time the game is opened, Modwake offers to install the required and recommended tools that are missing.
- `projects = { nexus = "107", curseforge = "..." }` is the tool's id on each mod site. Explore then shows it as installed, or installs it as a tool instead of as a mod, and mods that depend on it do not report it as missing.

### Downloaded tools

`[tools.download]` tells Modwake where to get a missing tool, so the plugin does not ship it:

```toml
[[mod_types]]
id = "smapi"
detect = ["StardewModdingAPI.exe"]
install_to = "{game}"

[[tools]]
id = "smapi"
name = "SMAPI"
path = "{game}/StardewModdingAPI.exe"

[tools.download]
url = "https://github.com/Pathoschild/SMAPI/releases/download/4.5.2/SMAPI-4.5.2-installer.zip"
sha256 = "dd01ddca7b566bfe0d3b3d2d03833496abc56c53da976241f2ab443f5484acc4"
extract = "internal/windows/install.dat"
mod_type = "smapi"
copy = [["{game}/Stardew Valley.deps.json", "StardewModdingAPI.deps.json"]]
```

- `url` is a direct https link; its host must be in `permissions.net`. Without `url`, `page` is opened in a Modwake window and the file the user downloads there is installed.
- `sha256` pins the file: anything else is refused.
- `extract` names an archive inside the download that holds the tool. A single top folder of every archive is dropped first; `*` matches one folder name. `root` then picks a folder inside it.
- A tool in the game folder needs `mod_type`: it is installed as a mod of that type, so it is linked like any mod and removing it leaves the game untouched. `copy` copies game files into it first, as some installers do.
- Other tools are unpacked into `<plugin>/tools/<id>/`, so their `path` starts with `tools/<id>/`.
- `auto` (default true) downloads the tool as soon as the game is added and its folder is known. Mods of the game cannot be changed meanwhile. The user can turn this off (Settings › General); the Tools tab then has a Download button.

Granting `exec` trusts the tool itself: the sandbox cannot restrict what a program does once it runs.

## Developer mode

Settings › General › Developer mode adds a Developer page to the sidebar. There a plugin is made with forms instead of TOML: pictures, store ids, launchers, mod types, load order, INI tweaks, catalogs, tools, script, events and permissions, each in its own section. It can start blank or as a copy of an installed game's plugin.

A plugin made there is a normal folder in the plugins directory with a `.modwake-unofficial` marker file. Its game shows in the library at once, with an Unofficial label on its card and page. Changes are saved as they are made; while the manifest has a problem the game leaves the library and the editor shows the loader's message. The editor writes `plugin.toml` from its fields, so comments in the file are not kept.

The menu of a plugin exports it as a zip with one top folder named after the game id, ready to unpack into the plugins folder. The marker travels in the zip, and tools Modwake downloads by itself are left out. Installing a game with the same id from the games repository is refused until the unofficial plugin is deleted.

## Games repository

Add game lists the plugins of a games repository: an `index.json` with one folder per game next to it.

```
index.json
games/<id>/plugin.toml
games/<id>/main.rhai
games/<id>/media/...
scripts/build_index.py
```

`index.json` holds, for each game, its id, name, version, publisher, category, `platforms`, `icon` and `cover` (paths inside the game folder), the `stores` and `required_files` used to find it on a computer, and every file with its `sha256` and `size`. Modwake refuses a file that does not match, and a plugin that does not load, before it replaces anything. Modwake only installs game plugins from `Modwake-Mods/modwake-games`.
