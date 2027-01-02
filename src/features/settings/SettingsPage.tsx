import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FlaskConical, FolderOpen, Loader2, RefreshCw } from "lucide-react";
import { useEffect } from "react";
import { useNavigate, useParams } from "react-router-dom";

import type { ConflictsTab, ExistingFiles, LinkMode } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { appUpdateKey, useAppUpdate, useInstallAppUpdate } from "@/features/update/UpdateBanner";
import { ipc } from "@/lib/ipc";
import { applyThemeCss } from "@/lib/theme";
import { Button, MenuItem, Select, Spinner, Switch, Tabs, useToast, type TabDef } from "@/ui";

import { GamesSettings } from "./GamesSettings";
import { IntegrationsSettings, PermissionsSettings, StoresSettings } from "./GlobalSettings";
import { useSettings, useUpdateSettings } from "./hooks";
import { Group, Row } from "./layout";
import { listLocales, t, translateMessage } from "@/lib/i18n";

type SettingsTab = "general" | "games" | "stores" | "integrations" | "permissions";
const TABS: TabDef<SettingsTab>[] = [
  { id: "general", label: t("General") },
  { id: "games", label: t("Games") },
  { id: "stores", label: t("Stores") },
  { id: "integrations", label: t("Integrations") },
  { id: "permissions", label: t("Permissions") },
];

const BUILT_IN_THEME = "default";

const CONFLICT_TABS: { value: ConflictsTab; label: string; hint: string }[] = [
  {
    value: "auto",
    label: t("When there are conflicts"),
    hint: t("Shown only while there are conflicts."),
  },
  { value: "always", label: t("Always"), hint: t("Always shown.") },
  {
    value: "never",
    label: t("Never"),
    hint: t("Conflicts are still resolved by priority."),
  },
];

const EXISTING_FILES: { value: ExistingFiles; label: string; hint: string }[] = [
  {
    value: "ask",
    label: t("Ask"),
    hint: t("Asks whether to keep it or replace it."),
  },
  {
    value: "ignore",
    label: t("Keep it"),
    hint: t("Skips that file of the mod."),
  },
  {
    value: "overwrite",
    label: t("Replace it"),
    hint: t("It comes back when the mod is turned off."),
  },
];

const LINK_MODES: { mode: LinkMode; label: string; hint: string }[] = [
  {
    mode: "hardlink",
    label: t("Hardlinks"),
    hint: t("No extra disk space."),
  },
  {
    mode: "symlink",
    label: t("Symlinks"),
    hint: t("Needs Developer Mode or administrator rights on Windows."),
  },
  { mode: "copy", label: t("Copies"), hint: t("Uses more disk space.") },
];

export function ThemeLoader() {
  const { data: settings } = useSettings();
  const theme = settings?.theme;

  useEffect(() => {
    if (!theme) return;
    if (theme === BUILT_IN_THEME) {
      applyThemeCss(null);
      return;
    }
    ipc.loadTheme(theme).then(applyThemeCss, (err) => {
      console.warn("theme not applied:", err);
      applyThemeCss(null);
    });
  }, [theme]);

  return null;
}

/** Settings, split into tabs. The route is /settings/:tab?/:gameId?. */
export function SettingsPage() {
  const navigate = useNavigate();
  const { tab: param, gameId } = useParams();
  const tab: SettingsTab = TABS.some((entry) => entry.id === param)
    ? (param as SettingsTab)
    : "general";

  return (
    <section className="animate-fade-in">
      <h1 className="mw-section-title px-7 pt-7">{t("Settings")}</h1>
      <Tabs
        className="mt-5"
        tabs={TABS}
        value={tab}
        onChange={(next) => navigate(next === "general" ? "/settings" : `/settings/${next}`)}
      />
      {tab === "general" && <GeneralSettings />}
      {tab === "games" && <GamesSettings gameId={gameId} />}
      {tab === "stores" && <StoresSettings />}
      {tab === "integrations" && <IntegrationsSettings />}
      {tab === "permissions" && <PermissionsSettings />}
    </section>
  );
}

function GeneralSettings() {
  const navigate = useNavigate();
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  const { data: themes = [] } = useQuery({ queryKey: ["themes"], queryFn: ipc.listThemes });

  const { data: locales = [] } = useQuery({ queryKey: ["locales"], queryFn: listLocales });
  const languages = [{ id: "en", name: "English" }, ...locales];
  const language = languages.find((option) => option.id === settings?.language);
  // Many texts are read once, so the interface starts over.
  const setLanguage = (id: string) =>
    update.mutate({ language: id }, { onSuccess: () => window.location.reload() });

  if (!settings) return <Spinner />;
  const builtIn = { id: BUILT_IN_THEME, name: "Modwake", description: "" };
  const allThemes = [builtIn, ...themes];
  const theme = allThemes.find((option) => option.id === settings.theme) ?? builtIn;
  const linkMode = LINK_MODES.find((entry) => entry.mode === settings.linkMode) ?? LINK_MODES[0];
  const existing =
    EXISTING_FILES.find((entry) => entry.value === settings.existingFiles) ?? EXISTING_FILES[0];
  const conflictsTab =
    CONFLICT_TABS.find((entry) => entry.value === settings.conflictsTab) ?? CONFLICT_TABS[0];

  return (
    <div className="p-7">
      <div className="max-w-3xl space-y-8">
        <Group title={t("Appearance")}>
          <Row title={t("Language")}>
            <Select value={language?.name ?? t("System")}>
              <MenuItem active={language === undefined} onSelect={() => setLanguage("auto")}>
                {t("System")}
              </MenuItem>
              {languages.map((option) => (
                <MenuItem
                  key={option.id}
                  active={option === language}
                  onSelect={() => setLanguage(option.id)}
                >
                  {option.name}
                </MenuItem>
              ))}
            </Select>
          </Row>
          <Row title={t("Theme")} hint={t("Add your own to the themes folder.")}>
            <Select value={theme.name}>
              {allThemes.map((option) => (
                <MenuItem
                  key={option.id}
                  active={option === theme}
                  onSelect={() => update.mutate({ theme: option.id })}
                >
                  {option.description ? (
                    <span className="min-w-0">
                      <span className="block">{option.name}</span>
                      <span className="block max-w-72 truncate text-xs text-muted">
                        {translateMessage(option.description)}
                      </span>
                    </span>
                  ) : (
                    option.name
                  )}
                </MenuItem>
              ))}
            </Select>
          </Row>
        </Group>

        <Group title={t("Mod deployment")}>
          <Row title={t("Link type")} hint={linkMode?.hint ?? ""}>
            <Select value={linkMode?.label ?? ""}>
              {LINK_MODES.map(({ mode, label }) => (
                <MenuItem
                  key={mode}
                  active={mode === settings.linkMode}
                  onSelect={() => update.mutate({ linkMode: mode })}
                >
                  {label}
                </MenuItem>
              ))}
            </Select>
          </Row>
          <Row
            title={t("Deploy automatically")}
            hint={t("Updates the game folder when your mods change.")}
          >
            <Switch
              label={t("Deploy automatically")}
              checked={settings.autoDeploy}
              onChange={(autoDeploy) => update.mutate({ autoDeploy })}
            />
          </Row>
          <Row title={t("When a file is already in the game folder")} hint={existing?.hint ?? ""}>
            <Select value={existing?.label ?? ""} className="w-56">
              {EXISTING_FILES.map(({ value, label }) => (
                <MenuItem
                  key={value}
                  active={value === settings.existingFiles}
                  onSelect={() => update.mutate({ existingFiles: value })}
                >
                  {label}
                </MenuItem>
              ))}
            </Select>
          </Row>
        </Group>

        <Group title={t("Games")}>
          <Row
            title={t("Find games automatically")}
            hint={t("Looks for installed games when Modwake starts.")}
          >
            <Switch
              label={t("Find games automatically")}
              checked={settings.autoScanGames}
              onChange={(autoScanGames) => update.mutate({ autoScanGames })}
            />
          </Row>
          <Row title={t("Download required tools")} hint={t("Gets them when you add a game.")}>
            <Switch
              label={t("Download required tools")}
              checked={settings.autoDownloadTools}
              onChange={(autoDownloadTools) => update.mutate({ autoDownloadTools })}
            />
          </Row>
          <Row title={t("Mod groups")} hint={t("Separators to organize the mods list.")}>
            <Switch
              label={t("Show mod groups")}
              checked={settings.showSeparators}
              onChange={(showSeparators) => update.mutate({ showSeparators })}
            />
          </Row>
          <Row
            title={t("Block unknown mods")}
            hint={t("Files the game's plugin does not recognize stay off, in their own group.")}
          >
            <Switch
              label={t("Block unknown mods")}
              checked={settings.blockUnknownMods}
              onChange={(blockUnknownMods) => update.mutate({ blockUnknownMods })}
            />
          </Row>
          <Row title={t("Delete mods permanently")} hint={t("Undo cannot bring back their files.")}>
            <Switch
              label={t("Delete mods permanently")}
              checked={settings.deletePermanently}
              onChange={(deletePermanently) => update.mutate({ deletePermanently })}
            />
          </Row>
          <Row title={t("Show the Conflicts tab")} hint={conflictsTab?.hint ?? ""}>
            <Select value={conflictsTab?.label ?? ""} className="w-56">
              {CONFLICT_TABS.map(({ value, label }) => (
                <MenuItem
                  key={value}
                  active={value === settings.conflictsTab}
                  onSelect={() => update.mutate({ conflictsTab: value })}
                >
                  {label}
                </MenuItem>
              ))}
            </Select>
          </Row>
        </Group>

        <Group title={t("Developer")} hint={t("Tools for making game plugins.")}>
          <Row title={t("Developer mode")} hint={t("Create, test and export game plugins.")}>
            {settings.developerMode && (
              <Button variant="secondary" onClick={() => navigate("/developer")}>
                <FlaskConical className="size-4" />
                {t("Open")}
              </Button>
            )}
            <Switch
              label={t("Developer mode")}
              checked={settings.developerMode}
              onChange={(developerMode) => update.mutate({ developerMode })}
            />
          </Row>
        </Group>

        <Group title={t("Folders")}>
          <Row title={t("Plugins")} hint={t("One for each game.")}>
            <Button variant="secondary" onClick={() => void ipc.openAppFolder("plugins")}>
              <FolderOpen className="size-4" />
              {t("Open")}
            </Button>
          </Row>
          <Row title={t("Themes")}>
            <Button variant="secondary" onClick={() => void ipc.openAppFolder("themes")}>
              <FolderOpen className="size-4" />
              {t("Open")}
            </Button>
          </Row>
        </Group>

        <UpdatesGroup
          automatic={settings.autoUpdateApp}
          onAutomatic={(autoUpdateApp) => update.mutate({ autoUpdateApp })}
        />
      </div>
    </div>
  );
}

/** Updates of Modwake itself, from its GitHub releases. */
function UpdatesGroup({
  automatic,
  onAutomatic,
}: {
  automatic: boolean;
  onAutomatic: (on: boolean) => void;
}) {
  const toast = useToast();
  const client = useQueryClient();
  const { data: version } = useQuery({
    queryKey: ["appVersion"],
    queryFn: ipc.appVersion,
    staleTime: Infinity,
  });
  const { data: update } = useAppUpdate();
  const install = useInstallAppUpdate();
  const check = useMutation({
    mutationFn: ipc.checkAppUpdate,
    onSuccess: (found) => {
      client.setQueryData(appUpdateKey, found);
      if (!found) toast.push("success", t("Modwake is up to date."));
      else if (found.state === "downloading")
        toast.push("info", t("Downloading Modwake {version}.", { version: found.version }));
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const status = !update
    ? t("Version {version}", { version: version ?? "…" })
    : update.state === "ready"
      ? t("Modwake {version} is ready to install.", { version: update.version })
      : update.state === "downloading"
        ? t("Downloading Modwake {version}…", { version: update.version })
        : t("Modwake {version} could not be downloaded.", { version: update.version });

  return (
    <Group title={t("Updates")}>
      <Row title={t("Modwake updates")} hint={status}>
        {update?.state === "ready" ? (
          <Button disabled={install.isPending} onClick={() => install.mutate()}>
            {t("Install and restart")}
          </Button>
        ) : (
          <Button
            variant="secondary"
            disabled={check.isPending || update?.state === "downloading"}
            onClick={() => check.mutate()}
          >
            {check.isPending ? (
              <Loader2 className="size-4 animate-spin" />
            ) : (
              <RefreshCw className="size-4" />
            )}
            {t("Check for updates")}
          </Button>
        )}
      </Row>
      <Row title={t("Update automatically")} hint={t("Downloads new versions in the background.")}>
        <Switch label={t("Update automatically")} checked={automatic} onChange={onAutomatic} />
      </Row>
    </Group>
  );
}
