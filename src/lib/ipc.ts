import { invoke } from "@tauri-apps/api/core";

import type {
  CatalogCategory,
  CatalogDetail,
  CatalogInfo,
  CatalogPage,
  CatalogUpdate,
  CatalogVersion,
  Collection,
  ConflictPolicy,
  ConflictReport,
  DeployJob,
  DeployReport,
  DeployStatus,
  Dependency,
  DependencyReport,
  DownloadInfo,
  ExternalMod,
  FomodChoice,
  GameDetails,
  GameId,
  GameSummary,
  InstallOutcome,
  InstanceDetails,
  InstanceInfo,
  LoaderInfo,
  VersionChoice,
  LaunchIssue,
  LoadOrder,
  ModEntry,
  ModProperties,
  ModUserMeta,
  PackageResult,
  ProfileInfo,
  RepoGame,
  RestorePoint,
  SeparatorLayout,
  Settings,
  SortSuggestion,
  ToolInfo,
} from "@/bindings";

export type Folder = "game" | "mods" | "plugin";
/** A newer Modwake (see appupdate.rs). */
export interface AppUpdate {
  version: string;
  /** Release notes, in Markdown. */
  notes: string;
  /** The release page. */
  page: string;
  state: "downloading" | "ready" | "failed";
}

/** Whether a game's programs are running. `starting` follows a launch for a while. */
export type RunState = "stopped" | "starting" | "running";
/** A theme; `id` is the name of its folder. */
export interface Theme {
  id: string;
  name: string;
  description: string;
}

export type AppFolder = "plugins" | "themes" | "tools";

/** A file the system asked Modwake to open (see assoc.rs). */
export interface OpenedFile {
  gameId: GameId;
  path: string;
  modpack: boolean;
  modType: string | null;
}

/** A game plugin made in Developer mode (see developer.rs). */
export interface DevProject {
  id: string;
  name: string;
  version: string | null;
  icon: string | null;
  dir: string;
  /** The plugin loads, so its game is in the library. */
  loaded: boolean;
  /** Why the plugin does not load. */
  error: string | null;
}

export interface DevDocument {
  /** The manifest as JSON text, in the shape of plugin.toml. */
  manifest: string;
  dir: string;
  files: string[];
}

export interface DevCheck {
  toml: string;
  error: string | null;
}

export interface DevImage {
  path: string;
  absolute: string;
}

/** A Steam store game found by name or id (see steam.rs). */
export interface SteamApp {
  appId: number;
  name: string;
  image: string | null;
}

/** Details and saved artwork of a Steam game, for the plugin editor. */
export interface SteamImport {
  appId: number;
  name: string;
  developers: string[];
  publishers: string[];
  genres: string[];
  website: string | null;
  description: string | null;
  images: Record<string, DevImage>;
}

export const ipc = {
  listGames: () => invoke<GameSummary[]>("list_games"),
  setGamePath: (gameId: GameId, path: string) =>
    invoke<GameSummary>("set_game_path", { gameId, path }),
  resetGamePath: (gameId: GameId) => invoke<GameSummary>("reset_game_path", { gameId }),
  openFolder: (gameId: GameId, folder: Folder) => invoke<void>("open_folder", { gameId, folder }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  openAppFolder: (folder: AppFolder) => invoke<void>("open_app_folder", { folder }),
  checkLaunch: (gameId: GameId) => invoke<LaunchIssue[]>("check_launch", { gameId }),
  launchGame: (gameId: GameId, launcher: string | null) =>
    invoke<void>("launch_game", { gameId, launcher }),
  gameRunState: (gameId: GameId) => invoke<RunState>("game_run_state", { gameId }),
  stopGame: (gameId: GameId) => invoke<number>("stop_game", { gameId }),
  checkUpdates: (gameId: GameId) => invoke<number>("check_updates", { gameId }),
  collectionStatus: (gameId: GameId) => invoke<Collection | null>("collection_status", { gameId }),
  startCollection: (gameId: GameId, files: number[], newProfile: boolean) =>
    invoke<void>("start_collection", { gameId, files, newProfile }),
  stopCollection: (gameId: GameId) => invoke<void>("stop_collection", { gameId }),
  dismissCollection: (gameId: GameId) => invoke<void>("dismiss_collection", { gameId }),
  dependencyReport: (gameId: GameId) => invoke<DependencyReport>("dependency_report", { gameId }),
  ignoreDependency: (gameId: GameId, modIds: number[], dependency: Dependency) =>
    invoke<void>("ignore_dependency", { gameId, modIds, dependency }),
  redownloadMod: (gameId: GameId, modId: number, newest: boolean) =>
    invoke<string | null>("redownload_mod", { gameId, modId, newest }),

  gameDetails: (gameId: GameId) => invoke<GameDetails>("game_details", { gameId }),
  setGameLauncher: (gameId: GameId, launcher: string | null) =>
    invoke<void>("set_game_launcher", { gameId, launcher }),
  setGameArgs: (gameId: GameId, args: string) => invoke<void>("set_game_args", { gameId, args }),
  setCustomLauncher: (gameId: GameId, executable: string | null, args: string) =>
    invoke<void>("set_custom_launcher", { gameId, executable, args }),
  setConflictPolicy: (gameId: GameId, policy: ConflictPolicy | null) =>
    invoke<DeployReport>("set_conflict_policy", { gameId, policy }),
  setPermission: (gameId: GameId, permission: string, granted: boolean) =>
    invoke<void>("set_permission", { gameId, permission, granted }),
  setIniTweak: (gameId: GameId, index: number, applied: boolean) =>
    invoke<void>("set_ini_tweak", { gameId, index, applied }),
  setGameChoice: (gameId: GameId, choice: string, value: string | null) =>
    invoke<void>("set_game_choice", { gameId, choice, value }),
  setFileAssociation: (gameId: GameId, extension: string, enabled: boolean) =>
    invoke<void>("set_file_association", { gameId, extension, enabled }),
  setPluginOptions: (gameId: GameId, autoEnable: boolean, autoSort: boolean) =>
    invoke<void>("set_plugin_options", { gameId, autoEnable, autoSort }),

  listMods: (gameId: GameId) => invoke<ModEntry[]>("list_mods", { gameId }),
  setModEnabled: (modId: number, enabled: boolean) =>
    invoke<DeployReport>("set_mod_enabled", { modId, enabled }),
  setModsEnabled: (gameId: GameId, ids: number[], enabled: boolean) =>
    invoke<DeployReport>("set_mods_enabled", { gameId, ids, enabled }),
  reorderMods: (gameId: GameId, ids: number[]) =>
    invoke<DeployReport>("reorder_mods", { gameId, ids }),
  listConflicts: (gameId: GameId) => invoke<ConflictReport>("list_conflicts", { gameId }),
  /** `modType` is used when several mod types accept the file. */
  installMod: (gameId: GameId, path: string, modType: string | null = null) =>
    invoke<InstallOutcome>("install_mod", { gameId, path, modType }),
  installPackage: (gameId: GameId, path: string) =>
    invoke<PackageResult>("install_package", { gameId, path }),
  exportPackage: (gameId: GameId, ids: number[], path: string) =>
    invoke<number>("export_package", { gameId, ids, path }),
  takeOpenedFiles: () => invoke<OpenedFile[]>("take_opened_files"),
  resolveExisting: (
    gameId: GameId,
    answers: { ignore: string[]; overwrite: string[]; adopt: string[] },
  ) => invoke<void>("resolve_existing", { gameId, ...answers }),
  completeChoice: (session: string, typeId: string, remember: boolean) =>
    invoke<ModEntry>("complete_choice", { session, typeId, remember }),
  cancelChoice: (session: string) => invoke<void>("cancel_choice", { session }),
  reinstallMod: (modId: number) => invoke<InstallOutcome>("reinstall_mod", { modId }),
  completeFomod: (session: string, choices: FomodChoice[]) =>
    invoke<ModEntry>("complete_fomod", { session, choices }),
  cancelFomod: (session: string) => invoke<void>("cancel_fomod", { session }),
  removeMods: (gameId: GameId, ids: number[]) =>
    invoke<DeployReport>("remove_mods", { gameId, ids }),
  openModFolder: (modId: number) => invoke<void>("open_mod_folder", { modId }),
  modProperties: (modId: number) => invoke<ModProperties>("mod_properties", { modId }),
  setModMeta: (modId: number, meta: ModUserMeta) =>
    invoke<ModEntry>("set_mod_meta", { modId, meta }),
  gameHelp: (gameId: GameId, language: string) =>
    invoke<string | null>("game_help", { gameId, language }),
  scanMods: (gameId: GameId, first: boolean) =>
    invoke<ExternalMod[]>("scan_mods", { gameId, first }),
  importMods: (gameId: GameId, names: string[]) => invoke<number>("import_mods", { gameId, names }),
  deployNow: (gameId: GameId) => invoke<void>("deploy_now", { gameId }),
  deployStatus: (gameId: GameId) => invoke<DeployStatus>("deploy_status", { gameId }),
  deployQueue: () => invoke<DeployJob[]>("deploy_queue"),

  // `provider` is the id of one of the game's sites; `null` is the first one.
  /** Ids of the sites that have nothing for the game. */
  catalogEmptySites: (gameId: GameId) => invoke<string[]>("catalog_empty_sites", { gameId }),
  catalogInfo: (gameId: GameId, provider: string | null) =>
    invoke<CatalogInfo>("catalog_info", { gameId, provider }),
  catalogSearch: (
    gameId: GameId,
    provider: string | null,
    query: string,
    filters: {
      projectType: string | null;
      loader: string | null;
      gameVersion: string | null;
      categories: string[];
      sort: string | null;
    },
    offset: number,
    limit: number,
  ) =>
    invoke<CatalogPage>("catalog_search", { gameId, provider, query, ...filters, offset, limit }),
  catalogCategories: (gameId: GameId, provider: string | null, projectType: string) =>
    invoke<CatalogCategory[]>("catalog_categories", { gameId, provider, projectType }),
  catalogProject: (gameId: GameId, provider: string | null, projectId: string) =>
    invoke<CatalogDetail>("catalog_project", { gameId, provider, projectId }),
  catalogVersions: (
    gameId: GameId,
    provider: string | null,
    projectId: string,
    loader: string | null,
    gameVersion: string | null,
  ) =>
    invoke<CatalogVersion[]>("catalog_versions", {
      gameId,
      provider,
      projectId,
      loader,
      gameVersion,
    }),
  catalogUpdates: (gameId: GameId, provider: string | null, gameVersion: string | null) =>
    invoke<CatalogUpdate[]>("catalog_updates", { gameId, provider, gameVersion }),
  catalogGameVersions: (gameId: GameId, provider: string | null) =>
    invoke<string[]>("catalog_game_versions", { gameId, provider }),
  /** `null` when the site only allows downloads from its own page, now open. */
  catalogDownload: (
    gameId: GameId,
    provider: string | null,
    projectId: string,
    title: string,
    options: {
      loader: string | null;
      gameVersion: string | null;
      versionId?: string | null;
      replace?: number | null;
      /** A modpack goes into the instance in use instead of a new one. */
      here?: boolean;
    },
  ) =>
    invoke<string | null>("catalog_download", {
      gameId,
      provider,
      projectId,
      title,
      loader: options.loader,
      gameVersion: options.gameVersion,
      versionId: options.versionId ?? null,
      replace: options.replace ?? null,
      here: options.here ?? null,
    }),
  installModpack: (gameId: GameId, path: string, here: boolean) =>
    invoke<string>("install_modpack", { gameId, path, here }),
  listDownloads: () => invoke<DownloadInfo[]>("list_downloads"),
  clearDownloads: () => invoke<DownloadInfo[]>("clear_downloads"),
  pauseDownload: (id: string) => invoke<void>("pause_download", { id }),
  resumeDownload: (id: string) => invoke<void>("resume_download", { id }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),

  loadOrder: (gameId: GameId) => invoke<LoadOrder>("load_order", { gameId }),
  saveLoadOrder: (gameId: GameId, plugins: { name: string; active: boolean }[]) =>
    invoke<LoadOrder>("save_load_order", { gameId, plugins }),
  suggestLoadOrder: (gameId: GameId) => invoke<SortSuggestion>("suggest_load_order", { gameId }),

  listProfiles: (gameId: GameId) => invoke<ProfileInfo[]>("list_profiles", { gameId }),
  createProfile: (gameId: GameId, name: string, clone: boolean) =>
    invoke<void>("create_profile", { gameId, name, clone }),
  switchProfile: (gameId: GameId, name: string) =>
    invoke<DeployReport>("switch_profile", { gameId, name }),
  renameProfile: (gameId: GameId, from: string, to: string) =>
    invoke<void>("rename_profile", { gameId, from, to }),
  duplicateProfile: (gameId: GameId, from: string, to: string) =>
    invoke<void>("duplicate_profile", { gameId, from, to }),
  setProfileOrder: (gameId: GameId, order: string[]) =>
    invoke<void>("set_profile_order", { gameId, order }),
  deleteProfile: (gameId: GameId, name: string) => invoke<void>("delete_profile", { gameId, name }),
  listRestorePoints: (gameId: GameId) => invoke<RestorePoint[]>("list_restore_points", { gameId }),
  restorePoint: (id: number) => invoke<DeployReport>("restore_point", { id }),

  /** Whether a file or folder is a Modrinth or CurseForge modpack, by its contents. */
  isModpack: (path: string) => invoke<boolean>("is_modpack", { path }),
  /** Shows the main window, which starts hidden. */
  showWindow: () => invoke<void>("show_window"),
  listInstances: (gameId: GameId) => invoke<InstanceInfo[]>("list_instances", { gameId }),
  switchInstance: (gameId: GameId, id: string) => invoke<void>("switch_instance", { gameId, id }),
  addInstance: (gameId: GameId, path: string, name: string | null) =>
    invoke<InstanceInfo>("add_instance", { gameId, path, name }),
  createInstance: (gameId: GameId, name: string, version: string | null, loader: string | null) =>
    invoke<string>("create_instance", { gameId, name, version, loader }),
  /** Copies an instance with its mods and profiles. */
  duplicateInstance: (gameId: GameId, id: string, name: string) =>
    invoke<void>("duplicate_instance", { gameId, id, name }),
  removeInstance: (gameId: GameId, id: string) => invoke<void>("remove_instance", { gameId, id }),
  renameInstance: (gameId: GameId, id: string, name: string) =>
    invoke<void>("rename_instance", { gameId, id, name }),
  openInstanceFolder: (gameId: GameId, id: string) =>
    invoke<void>("open_instance_folder", { gameId, id }),
  setInstanceOptions: (
    gameId: GameId,
    options: {
      modpackTarget: "ask" | "new" | "current";
      hideIncompatible: boolean;
      skipIncompatible: boolean;
    },
  ) => invoke<void>("set_instance_options", { gameId, ...options }),
  listLoaders: (gameId: GameId) => invoke<LoaderInfo[]>("list_loaders", { gameId }),
  listGameVersions: (gameId: GameId, all: boolean) =>
    invoke<VersionChoice[]>("list_game_versions", { gameId, all }),
  listLoaderVersions: (gameId: GameId, loader: string, gameVersion: string) =>
    invoke<VersionChoice[]>("list_loader_versions", { gameId, loader, gameVersion }),
  installLoader: (
    gameId: GameId,
    instance: string,
    loader: string,
    gameVersion: string,
    loaderVersion: string,
  ) => invoke<void>("install_loader", { gameId, instance, loader, gameVersion, loaderVersion }),
  removeLoader: (gameId: GameId, instance: string) =>
    invoke<void>("remove_loader", { gameId, instance }),
  editInstance: (gameId: GameId, id: string, details: InstanceDetails) =>
    invoke<void>("edit_instance", { gameId, id, details }),
  getSeparators: (gameId: GameId) => invoke<SeparatorLayout>("get_separators", { gameId }),
  saveSeparators: (gameId: GameId, layout: SeparatorLayout) =>
    invoke<void>("save_separators", { gameId, layout }),

  listTools: (gameId: GameId) => invoke<ToolInfo[]>("list_tools", { gameId }),
  /** Missing tools the game's mods need. Empty after the first time. */
  offerTools: (gameId: GameId) => invoke<ToolInfo[]>("offer_tools", { gameId }),
  launchTool: (gameId: GameId, toolId: string) => invoke<void>("launch_tool", { gameId, toolId }),
  downloadTool: (gameId: GameId, toolId: string) =>
    invoke<void>("download_tool", { gameId, toolId }),
  openToolPage: (gameId: GameId, toolId: string) =>
    invoke<void>("open_tool_page", { gameId, toolId }),
  setToolEnabled: (gameId: GameId, toolId: string, enabled: boolean) =>
    invoke<void>("set_tool_enabled", { gameId, toolId, enabled }),
  removeTool: (gameId: GameId, toolId: string) => invoke<void>("remove_tool", { gameId, toolId }),

  repoGames: (refresh: boolean, scan: boolean) =>
    invoke<RepoGame[]>("repo_games", { refresh, scan }),
  repoInstall: (gameId: GameId) => invoke<void>("repo_install", { gameId }),
  repoScan: () => invoke<GameId[]>("repo_scan"),
  removeGame: (gameId: GameId) => invoke<void>("remove_game", { gameId }),

  appVersion: () => invoke<string>("app_version"),
  appUpdateStatus: () => invoke<AppUpdate | null>("app_update_status"),
  checkAppUpdate: () => invoke<AppUpdate | null>("check_app_update"),
  installAppUpdate: () => invoke<void>("install_app_update"),

  devList: () => invoke<DevProject[]>("dev_list"),
  devCreate: (id: string, name: string, template: GameId | null) =>
    invoke<void>("dev_create", { id, name, template }),
  devRead: (id: string) => invoke<DevDocument>("dev_read", { id }),
  devCheck: (manifest: string) => invoke<DevCheck>("dev_check", { manifest }),
  devSave: (id: string, manifest: string) => invoke<DevCheck>("dev_save", { id, manifest }),
  devSetImage: (id: string, slot: string, source: string) =>
    invoke<DevImage>("dev_set_image", { id, slot, source }),
  devRemoveFile: (id: string, path: string) => invoke<void>("dev_remove_file", { id, path }),
  devReadText: (id: string, path: string) => invoke<string>("dev_read_text", { id, path }),
  devWriteText: (id: string, path: string, content: string) =>
    invoke<void>("dev_write_text", { id, path, content }),
  devExport: (id: string, dest: string) => invoke<number>("dev_export", { id, dest }),
  devDelete: (id: string) => invoke<void>("dev_delete", { id }),
  devOpenFolder: (id: string) => invoke<void>("dev_open_folder", { id }),
  steamSearch: (query: string) => invoke<SteamApp[]>("steam_search", { query }),
  steamImport: (id: string, appId: number, slots: string[]) =>
    invoke<SteamImport>("steam_import", { id, appId, slots }),

  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  curseforgeCheck: () => invoke<boolean | null>("curseforge_check"),
  steamCheck: () => invoke<boolean | null>("steam_check"),
  listThemes: () => invoke<Theme[]>("list_themes"),
  loadTheme: (name: string) => invoke<string>("load_theme", { name }),
};
