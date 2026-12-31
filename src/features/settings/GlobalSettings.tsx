import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  FolderPlus,
  FolderSearch,
  FolderTree,
  Globe,
  Loader2,
  ShieldCheck,
  SquarePen,
  SquareTerminal,
  X,
  XCircle,
} from "lucide-react";
import { useState, type ReactNode } from "react";

import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { BrandIcon, Button, Spinner, Switch, TextInput } from "@/ui";

import { useSettings, useUpdateSettings } from "./hooks";
import { Group, Row } from "./layout";
import { t } from "@/lib/i18n";

/** Stores Modwake can look in. Ids match the `[stores]` keys of plugins. */
const STORES: { id: string; name: string; brand: string | null; color: string; hint: string }[] = [
  {
    id: "steam",
    name: "Steam",
    brand: "steam",
    color: "#1b2838",
    hint: t("Games in your Steam libraries."),
  },
  {
    id: "epic",
    name: "Epic Games Store",
    brand: "epic",
    color: "#2a2a2a",
    hint: t("Games installed with the Epic Games Launcher."),
  },
  {
    id: "gog",
    name: "GOG",
    brand: "gog",
    color: "#6c2bd9",
    hint: t("Games installed with GOG Galaxy."),
  },
  {
    id: "ubisoft",
    name: "Ubisoft Connect",
    brand: "ubisoft",
    color: "#0070ff",
    hint: t("Games installed with Ubisoft Connect."),
  },
  {
    id: "paths",
    name: t("Other folders"),
    brand: null,
    color: "#3a4048",
    hint: t("Known folders and the ones you add below."),
  },
];

export function StoreIcon({
  brand,
  color,
  className,
}: {
  brand: string | null;
  color: string;
  className?: string;
}) {
  return (
    <span
      aria-hidden
      className={cn(
        "flex size-10 shrink-0 items-center justify-center rounded-lg text-white",
        className,
      )}
      style={{ backgroundColor: color }}
    >
      {brand ? <BrandIcon brand={brand} className="size-5" /> : <FolderTree className="size-5" />}
    </span>
  );
}

/** Which stores the user has. Games are only looked for there. */
export function StoresSettings() {
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  if (!settings) return <Spinner />;
  // An empty list means every store.
  const active = settings.stores.length === 0 ? STORES.map((store) => store.id) : settings.stores;
  const toggle = (id: string, on: boolean) => {
    const next = STORES.map((store) => store.id).filter((storeId) =>
      storeId === id ? on : active.includes(storeId),
    );
    update.mutate({ stores: next.length === STORES.length ? [] : next });
  };
  const folders = settings.gameFolders;
  const addFolder = async () => {
    const path = await open({ directory: true, title: t("Folder where you keep games") });
    if (typeof path === "string" && !folders.includes(path))
      update.mutate({ gameFolders: [...folders, path] });
  };

  return (
    <div className="p-7">
      <div className="max-w-3xl space-y-8">
        <Group title={t("Your stores")} hint={t("Where Modwake looks for games.")}>
          <ul className="grid gap-2 py-3 sm:grid-cols-2">
            {STORES.map((store) => {
              const on = active.includes(store.id);
              return (
                <li
                  key={store.id}
                  className={cn(
                    "flex items-start gap-3 rounded-ui border p-3 transition-colors",
                    on
                      ? "border-white/10 bg-white/[0.04]"
                      : "border-white/5 bg-transparent opacity-70",
                  )}
                >
                  <StoreIcon brand={store.brand} color={store.color} />
                  <div className="min-w-0 grow">
                    <div className="flex items-center justify-between gap-2">
                      <p className="text-sm font-medium">{store.name}</p>
                      <Switch
                        label={t("Use {name}", { name: store.name })}
                        checked={on}
                        disabled={active.length === 1 && on}
                        onChange={(value) => toggle(store.id, value)}
                      />
                    </div>
                    <p className="mt-0.5 text-xs text-muted">{store.hint}</p>
                  </div>
                </li>
              );
            })}
          </ul>
        </Group>

        <Group title={t("Game folders")} hint={t("Where you keep games outside a store.")}>
          <div className="space-y-2 py-3">
            {folders.length === 0 && <p className="text-sm text-muted">{t("No folders yet.")}</p>}
            {folders.map((folder) => (
              <div
                key={folder}
                className="flex items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2"
              >
                <FolderOpen className="size-4 shrink-0 text-muted" />
                <span className="min-w-0 grow truncate text-sm">{folder}</span>
                <Button
                  variant="ghost"
                  className="px-2 py-1 text-xs"
                  disabled={!active.includes("paths")}
                  onClick={() =>
                    update.mutate({ gameFolders: folders.filter((entry) => entry !== folder) })
                  }
                >
                  <X className="size-3.5" />
                  {t("Remove")}
                </Button>
              </div>
            ))}
            <Button
              variant="secondary"
              disabled={!active.includes("paths")}
              onClick={() => void addFolder()}
            >
              <FolderPlus className="size-4" />
              {t("Add folder")}
            </Button>
            {!active.includes("paths") && (
              <p className="text-xs text-muted">{t("Turn on Other folders to use them.")}</p>
            )}
          </div>
        </Group>
      </div>
    </div>
  );
}

const KINDS: { id: string; label: string; hint: string; icon: ReactNode }[] = [
  {
    id: "read",
    label: t("Read files"),
    hint: t("Game files, mods and settings."),
    icon: <FolderSearch className="size-4" />,
  },
  {
    id: "write",
    label: t("Create and change files"),
    hint: t("Mods outside the game folder."),
    icon: <SquarePen className="size-4" />,
  },
  {
    id: "net",
    label: t("Connect to the internet"),
    hint: t("Catalogs, sorting rules and tools."),
    icon: <Globe className="size-4" />,
  },
  {
    id: "exec",
    label: t("Run tools"),
    hint: t("Programs that plugins include."),
    icon: <SquareTerminal className="size-4" />,
  },
  {
    id: "feature",
    label: t("Change game settings files"),
    hint: t("Load order and INI files."),
    icon: <ShieldCheck className="size-4" />,
  },
];

/**
 * Blocks a kind of permission for every game. It does not change what each
 * game allows: unblocking restores every game's own choice.
 */
export function PermissionsSettings() {
  const client = useQueryClient();
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  if (!settings) return <Spinner />;
  const blocked = settings.blockedPermissions;
  const set = (id: string, allowed: boolean) => {
    const next = allowed ? blocked.filter((kind) => kind !== id) : [...blocked, id];
    update.mutate(
      { blockedPermissions: next },
      { onSettled: () => void client.invalidateQueries() },
    );
  };

  return (
    <div className="p-7">
      <div className="max-w-2xl">
        <Group
          title={t("Allowed for all games")}
          hint={t("Applies over each game's own permissions.")}
        >
          {KINDS.map((kind) => {
            const allowed = !blocked.includes(kind.id);
            return (
              <Row
                key={kind.id}
                title={
                  <span className={cn("flex items-center gap-2", !allowed && "text-muted")}>
                    <span className="text-muted">{kind.icon}</span>
                    {kind.label}
                  </span>
                }
                hint={allowed ? kind.hint : t("Blocked. {hint}", { hint: kind.hint })}
              >
                <Switch label={kind.label} checked={allowed} onChange={(on) => set(kind.id, on)} />
              </Row>
            );
          })}
        </Group>
      </div>
    </div>
  );
}

interface NexusAccount {
  name: string;
  premium: boolean;
}

/** Other sites and managers Modwake works with. */
export function IntegrationsSettings() {
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  const saved = settings?.nexusApiKey ?? "";
  const account = useQuery({
    queryKey: ["nexusAccount", saved],
    queryFn: () => invoke<NexusAccount | null>("nexus_account"),
    enabled: saved !== "",
    retry: false,
  });
  if (!settings) return <Spinner />;

  return (
    <div className="p-7">
      <div className="max-w-3xl space-y-8">
        <Group title={t("Mod updates")}>
          <Row title={t("Look for updates")} hint={t("Checks for new versions every few hours.")}>
            <Switch
              label={t("Look for mod updates")}
              checked={settings.checkUpdates}
              onChange={(checkUpdates) => update.mutate({ checkUpdates })}
            />
          </Row>
        </Group>

        <Integration
          brand="nexus"
          name="Nexus Mods"
          hint={t("Explore, downloads and updates.")}
          status={
            <NexusStatus
              saved={saved}
              account={account.data}
              loading={account.isFetching}
              failed={account.isError}
            />
          }
        >
          <Row
            title={t('Open "Mod manager download" links')}
            hint={t("Installs mods from the website.")}
          >
            <Switch
              label={t("Open Nexus Mods links in Modwake")}
              checked={settings.handleNxm}
              onChange={(handleNxm) => update.mutate({ handleNxm })}
            />
          </Row>
          <KeyRow
            title={t("Personal API key")}
            label={t("Nexus Mods API key")}
            saved={saved}
            page="https://www.nexusmods.com/users/myaccount?tab=api"
            onSave={(nexusApiKey) => update.mutate({ nexusApiKey })}
          />
        </Integration>

        <CurseForgeSettings />

        <Integration
          brand="modrinth"
          name="Modrinth"
          hint={t("Mods and modpacks. No account needed.")}
        >
          <Row
            title={t("Open Modrinth links")}
            hint={t("Installs mods and modpacks from the website.")}
          >
            <Switch
              label={t("Open Modrinth links in Modwake")}
              checked={settings.handleModrinth}
              onChange={(handleModrinth) => update.mutate({ handleModrinth })}
            />
          </Row>
        </Integration>

        <SteamSettings />
      </div>
    </div>
  );
}

/** One site: its mark, what it is for and its options. */
function Integration({
  brand,
  name,
  hint,
  status,
  children,
}: {
  brand: string;
  name: string;
  hint: string;
  status?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-ui border border-white/5 bg-black/20">
      <header className="flex items-center gap-3 border-b border-white/5 p-4">
        <BrandIcon brand={brand} className="size-9 shrink-0 object-contain" />
        <div className="min-w-0 grow">
          <p className="text-sm font-semibold">{name}</p>
          <p className="text-xs text-muted">{hint}</p>
        </div>
        {status}
      </header>
      <div className="px-4">{children}</div>
    </section>
  );
}

/** The field for an API key, with the page that gives one. */
function KeyRow({
  title,
  label,
  saved,
  page,
  onSave,
}: {
  title: string;
  label: string;
  saved: string;
  page: string;
  onSave: (key: string | null) => void;
}) {
  const [key, setKey] = useState<string | null>(null);
  const draft = key ?? saved;
  return (
    <Row stacked title={title} hint={t("Stored only on this computer.")}>
      <div className="flex w-full items-center gap-2">
        <TextInput
          className="grow"
          type="password"
          autoComplete="off"
          aria-label={label}
          placeholder={t("Paste your API key")}
          value={draft}
          onChange={(event) => setKey(event.target.value)}
        />
        <Button
          variant="secondary"
          disabled={draft.trim() === saved}
          onClick={() => {
            onSave(draft.trim() || null);
            setKey(null);
          }}
        >
          {t("Save")}
        </Button>
        <Button
          variant="ghost"
          className="ml-2 shrink-0 px-4"
          onClick={() => void ipc.openUrl(page)}
        >
          <ExternalLink className="size-4" />
          {t("Get key")}
        </Button>
      </div>
    </Row>
  );
}

/** Whether a saved key works, for the sites that do not name the account. */
function KeyStatus({
  id,
  saved,
  check,
}: {
  id: string;
  saved: string;
  check: () => Promise<boolean | null>;
}) {
  const { data, isFetching, isError } = useQuery({
    queryKey: ["apiKey", id, saved],
    queryFn: check,
    enabled: saved !== "",
    retry: false,
  });
  if (!saved) return <span className="shrink-0 text-xs text-muted">{t("Not connected")}</span>;
  if (isFetching) return <Loader2 className="size-4 shrink-0 animate-spin text-muted" />;
  return data === true ? (
    <span className="flex shrink-0 items-center gap-1.5 text-xs text-success">
      <CheckCircle2 className="size-3.5" />
      {t("Key works")}
    </span>
  ) : (
    <span className="flex shrink-0 items-center gap-1.5 text-xs text-danger">
      <XCircle className="size-3.5" />
      {isError ? t("Could not check") : t("Key refused")}
    </span>
  );
}

/** CurseForge only lets apps download with a key of their own. */
function CurseForgeSettings() {
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  const saved = settings?.curseforgeApiKey ?? "";
  if (!settings) return null;
  return (
    <Integration
      brand="curseforge"
      name="CurseForge"
      hint={t("Explore, downloads and updates.")}
      status={<KeyStatus id="curseforge" saved={saved} check={ipc.curseforgeCheck} />}
    >
      <Row title={t("Open CurseForge links")} hint={t("Installs mods from the website.")}>
        <Switch
          label={t("Open CurseForge links in Modwake")}
          checked={settings.handleCurseforge}
          onChange={(handleCurseforge) => update.mutate({ handleCurseforge })}
        />
      </Row>
      <KeyRow
        title={t("CurseForge API key")}
        label={t("CurseForge API key")}
        saved={saved}
        page="https://console.curseforge.com/"
        onSave={(curseforgeApiKey) => update.mutate({ curseforgeApiKey })}
      />
    </Integration>
  );
}

/** Steam works without a key; with one it also gives authors and requirements. */
function SteamSettings() {
  const { data: settings } = useSettings();
  const update = useUpdateSettings();
  const saved = settings?.steamApiKey ?? "";
  if (!settings) return null;
  return (
    <Integration
      brand="steam"
      name="Steam"
      hint={t("Details of the Workshop mods in your games.")}
      status={saved ? <KeyStatus id="steam" saved={saved} check={ipc.steamCheck} /> : undefined}
    >
      <KeyRow
        title={t("Steam Web API key (optional)")}
        label={t("Steam Web API key")}
        saved={saved}
        page="https://steamcommunity.com/dev/apikey"
        onSave={(steamApiKey) => update.mutate({ steamApiKey })}
      />
      <p className="pb-4 text-xs text-muted">{t("Adds authors and required mods.")}</p>
    </Integration>
  );
}

function NexusStatus({
  saved,
  account,
  loading,
  failed,
}: {
  saved: string;
  account: NexusAccount | null | undefined;
  loading: boolean;
  failed: boolean;
}) {
  if (!saved) return <span className="shrink-0 text-xs text-muted">{t("Not connected")}</span>;
  if (loading) return <Loader2 className="size-4 shrink-0 animate-spin text-muted" />;
  if (failed || !account) {
    return (
      <span className="flex shrink-0 items-center gap-1.5 text-xs text-danger">
        <XCircle className="size-3.5" />
        {t("Key refused")}
      </span>
    );
  }
  return (
    <span className="flex shrink-0 items-center gap-1.5 text-xs text-success">
      <CheckCircle2 className="size-3.5" />
      {account.name}
      {account.premium ? ` ${t("· Premium")}` : ``}
    </span>
  );
}
