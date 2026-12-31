import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlertCircle,
  AlertTriangle,
  ArrowLeft,
  Boxes,
  Check,
  CheckCircle2,
  Code2,
  Copy,
  Eye,
  FileArchive,
  Fingerprint,
  FolderOpen,
  Gamepad2,
  GitFork,
  Globe,
  Images,
  Info,
  ListOrdered,
  Loader2,
  MoreHorizontal,
  Package,
  Play,
  Radar,
  RotateCcw,
  Save,
  Settings2,
  ShieldCheck,
  Trash2,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";

import { UnofficialBadge } from "@/features/games/UnofficialBadge";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc, type DevCheck } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import { Button, EmptyState, Menu, MenuItem, MenuSeparator, Spinner, useToast } from "@/ui";

import { EditorContext, Group, Section, type EditorContextValue } from "./fields";
import { developerPath, devProjectsKey, useDeletePlugin, useExportPlugin } from "./hooks";
import {
  isObject,
  normalize,
  objList,
  serialize,
  setIn,
  str,
  strList,
  type Json,
  type JsonObject,
  type Path,
} from "./model";
import {
  IniSection,
  LoadOrderSection,
  neededHosts,
  PermissionsSection,
  ScriptSection,
  SourcesSection,
  ToolsSection,
} from "./sections/advanced";
import {
  ArtworkSection,
  DetectionSection,
  GeneralSection,
  LaunchSection,
  Preview,
} from "./sections/basics";
import { ChoicesSection, ModsSection, ModTypesSection } from "./sections/mods";

const AUTOSAVE_DELAY = 900;
const CHECK_DELAY = 250;

type SectionId =
  | "general"
  | "artwork"
  | "detection"
  | "launch"
  | "mods"
  | "modtypes"
  | "choices"
  | "loadorder"
  | "ini"
  | "sources"
  | "tools"
  | "script"
  | "permissions"
  | "preview";

/** The pages of the editor, grouped in the side panel. */
const NAV: { group: string; items: { id: SectionId; label: string; icon: LucideIcon }[] }[] = [
  {
    group: "Game",
    items: [
      { id: "general", label: "General", icon: Fingerprint },
      { id: "artwork", label: "Artwork", icon: Images },
      { id: "detection", label: "Finding the game", icon: Radar },
      { id: "launch", label: "Launching", icon: Play },
    ],
  },
  {
    group: "Mods",
    items: [
      { id: "mods", label: "Mods and deployment", icon: Package },
      { id: "modtypes", label: "Mod types", icon: Boxes },
      { id: "choices", label: "Choices", icon: GitFork },
    ],
  },
  {
    group: "Extras",
    items: [
      { id: "loadorder", label: "Plugin load order", icon: ListOrdered },
      { id: "ini", label: "INI tweaks", icon: Settings2 },
      { id: "sources", label: "Online catalogs", icon: Globe },
      { id: "tools", label: "Tools", icon: Wrench },
      { id: "script", label: "Script and events", icon: Code2 },
      { id: "permissions", label: "Permissions", icon: ShieldCheck },
    ],
  },
];
const SECTION_IDS = new Set<string>([...NAV.flatMap((g) => g.items.map((i) => i.id)), "preview"]);

const SECTIONS: Record<Exclude<SectionId, "preview">, () => ReactNode> = {
  general: GeneralSection,
  artwork: ArtworkSection,
  detection: DetectionSection,
  launch: LaunchSection,
  mods: ModsSection,
  modtypes: ModTypesSection,
  choices: ChoicesSection,
  loadorder: LoadOrderSection,
  ini: IniSection,
  sources: SourcesSection,
  tools: ToolsSection,
  script: ScriptSection,
  permissions: PermissionsSection,
};

export function EditorPage() {
  const { id = "" } = useParams();
  const {
    data: doc,
    error,
    isPending,
  } = useQuery({
    queryKey: ["devDoc", id],
    queryFn: () => ipc.devRead(id),
    staleTime: Infinity,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });

  if (isPending) return <Spinner />;
  if (error || !doc) {
    return (
      <EmptyState
        title="This plugin cannot be opened"
        hint={error ? errorMessage(error) : undefined}
        action={
          <Link to={developerPath()}>
            <Button variant="secondary">Back to Developer</Button>
          </Link>
        }
      />
    );
  }
  return (
    <Editor
      key={id}
      projectId={id}
      dir={doc.dir}
      initial={normalize(JSON.parse(doc.manifest) as JsonObject)}
    />
  );
}

type SaveState = "saved" | "dirty" | "invalid" | "saving";

function Editor({
  projectId,
  dir,
  initial,
}: {
  projectId: string;
  dir: string;
  initial: JsonObject;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const navigate = useNavigate();
  const { section: param } = useParams();
  const section: SectionId = param && SECTION_IDS.has(param) ? (param as SectionId) : "general";
  const go = (next: SectionId) =>
    navigate(`${developerPath(projectId)}/${next}`, { replace: true });

  const [draft, setDraft] = useState<JsonObject>(initial);
  const [saved, setSaved] = useState(() => ({ draft: initial, text: serialize(initial) }));
  const [check, setCheck] = useState<(DevCheck & { text: string }) | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [stamp, setStamp] = useState(0);

  const text = useMemo(() => serialize(draft), [draft]);
  const dirty = text !== saved.text;
  const checked = check?.text === text;
  const valid = checked && !check.error;

  const update = useCallback((path: Path, value: Json | undefined) => {
    setDraft((current) => setIn(current, path, value) as JsonObject);
  }, []);

  // What the loader thinks of the manifest, as the developer types.
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => {
      ipc.devCheck(text).then(
        (result) => live && setCheck({ ...result, text }),
        (err) => live && setCheck({ toml: "", error: errorMessage(err), text }),
      );
    }, CHECK_DELAY);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [text]);

  const save = useMutation({
    mutationFn: (value: { draft: JsonObject; text: string }) => ipc.devSave(projectId, value.text),
    onSuccess: (result, value) => {
      setSaved(value);
      setLoadError(result.error);
      void client.invalidateQueries({ queryKey: devProjectsKey });
    },
    onError: (err) => toast.push("error", errorMessage(err)),
  });
  const { mutate, mutateAsync, isPending: saving } = save;
  const saveNow = useCallback(() => {
    if (dirty && !saving) mutate({ draft, text });
  }, [dirty, saving, mutate, draft, text]);

  // Valid changes are saved a moment after the last edit. A manifest with a
  // problem stays here until it is fixed, so the game never drops out of the
  // library halfway through an edit. Save writes it anyway.
  useEffect(() => {
    if (!dirty || saving || !valid) return;
    const timer = window.setTimeout(() => mutate({ draft, text }), AUTOSAVE_DELAY);
    return () => window.clearTimeout(timer);
  }, [dirty, saving, valid, mutate, draft, text]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        saveNow();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [saveNow]);

  const context: EditorContextValue = {
    projectId,
    dir,
    draft,
    update,
    stamp,
    bump: () => setStamp((n) => n + 1),
  };

  const beforeExport = async () => {
    if (dirty) await mutateAsync({ draft, text });
  };
  const state: SaveState = saving
    ? "saving"
    : !dirty
      ? "saved"
      : checked && !valid
        ? "invalid"
        : "dirty";
  const problem = (checked ? check.error : null) ?? loadError;
  const warnings = useMemo(() => collectWarnings(draft), [draft]);
  const name = isObject(draft.game) ? str(draft.game.name) || projectId : projectId;
  const icon = isObject(draft.media) ? str(draft.media.icon) : "";
  const iconSrc = icon ? `${mediaUrl(`${dir}/${icon}`)}?v=${stamp}` : undefined;
  const Current = section === "preview" ? null : SECTIONS[section];

  return (
    <EditorContext.Provider value={context}>
      <div className="flex min-h-full animate-fade-in">
        <aside className="sticky top-0 flex h-[calc(100vh-var(--mw-header-height))] w-64 shrink-0 flex-col border-r border-line bg-black/20">
          <div className="border-b border-line p-4">
            <Link
              to={developerPath()}
              className="mb-4 inline-flex items-center gap-1.5 text-xs text-muted transition-colors hover:text-fg"
            >
              <ArrowLeft className="size-3.5" />
              All plugins
            </Link>
            <div className="flex items-center gap-3">
              <span className="flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-white/[0.05] ring-1 ring-white/10">
                {iconSrc ? (
                  <img
                    key={iconSrc}
                    src={iconSrc}
                    alt=""
                    className="size-8 object-contain"
                    onError={(event) => (event.currentTarget.style.visibility = "hidden")}
                  />
                ) : (
                  <Gamepad2 className="size-5 text-muted" />
                )}
              </span>
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold">{name}</p>
                <p className="truncate font-mono text-[11px] text-muted">{projectId}</p>
              </div>
            </div>
            <div className="mt-3 flex items-center justify-between gap-2">
              <UnofficialBadge size="sm" />
              <SaveIndicator state={state} />
            </div>
          </div>

          <nav className="min-h-0 grow space-y-4 overflow-y-auto px-2.5 py-3">
            {NAV.map((group) => (
              <div key={group.group}>
                <p className="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-[0.16em] text-muted/70">
                  {group.group}
                </p>
                {group.items.map((item) => (
                  <NavItem
                    key={item.id}
                    icon={item.icon}
                    label={item.label}
                    active={section === item.id}
                    warn={warnings.some((w) => w.section === item.id && w.tone === "warning")}
                    onClick={() => go(item.id)}
                  />
                ))}
              </div>
            ))}
            <div className="border-t border-line pt-3">
              <NavItem
                icon={Eye}
                label="Preview and export"
                active={section === "preview"}
                warn={!!problem}
                onClick={() => go("preview")}
              />
            </div>
          </nav>

          <div className="flex items-center gap-2 border-t border-line p-3">
            <Button className="grow" disabled={!dirty || saving} onClick={saveNow}>
              {saving ? <Loader2 className="size-4 animate-spin" /> : <Save className="size-4" />}
              Save
            </Button>
            <MoreMenu
              projectId={projectId}
              name={name}
              valid={!problem}
              dirty={dirty}
              beforeExport={beforeExport}
              onRevert={() => setDraft(saved.draft)}
            />
          </div>
        </aside>

        <div className="min-w-0 grow px-10 py-8">
          <div className="mx-auto max-w-4xl">
            {problem && section !== "preview" && (
              <button
                onClick={() => go("preview")}
                className="mb-6 flex w-full items-center gap-3 rounded-xl border border-danger/40 bg-danger/10 px-4 py-3 text-left text-sm transition-colors hover:bg-danger/15"
              >
                <AlertCircle className="size-4 shrink-0 text-danger" />
                <span className="min-w-0 grow truncate">
                  {dirty ? "Not saved yet: " : "Not in the library: "}
                  <span className="text-fg/75">{firstLine(problem)}</span>
                </span>
                <span className="shrink-0 text-xs text-muted">Details</span>
              </button>
            )}
            {Current ? (
              <Current />
            ) : (
              <PreviewSection
                projectId={projectId}
                problem={problem}
                warnings={warnings}
                toml={check?.toml ?? ""}
                onFix={go}
                beforeExport={beforeExport}
              />
            )}
          </div>
        </div>
      </div>
    </EditorContext.Provider>
  );
}

/** The line of a loader error that says what is wrong. */
function firstLine(text: string) {
  const lines = text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  return (
    lines.find(
      (line) => !line.startsWith("|") && !/^\d+ \|/.test(line) && !line.includes("parse error"),
    ) ??
    lines[0] ??
    text
  );
}

function NavItem({
  icon: Icon,
  label,
  active,
  warn,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  active: boolean;
  warn?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={onClick}
      className={cn(
        "relative flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[13px] transition-colors",
        active ? "bg-white/[0.08] text-fg" : "text-muted hover:bg-white/[0.04] hover:text-fg",
      )}
    >
      {active && (
        <span className="absolute inset-y-2 left-0 w-0.5 rounded-full bg-gradient-to-b from-[var(--mw-play-from)] to-[var(--mw-play-to)]" />
      )}
      <Icon className={cn("size-4 shrink-0", active ? "text-accent-soft" : "text-muted")} />
      <span className="min-w-0 grow truncate">{label}</span>
      {warn && <span className="size-1.5 shrink-0 rounded-full bg-warning" />}
    </button>
  );
}

function MoreMenu({
  projectId,
  name,
  valid,
  dirty,
  beforeExport,
  onRevert,
}: {
  projectId: string;
  name: string;
  valid: boolean;
  dirty: boolean;
  beforeExport: () => Promise<void>;
  onRevert: () => void;
}) {
  const navigate = useNavigate();
  const exportPlugin = useExportPlugin();
  const remove = useDeletePlugin();
  return (
    <Menu
      side="top"
      trigger={
        <button
          aria-label="More"
          className="flex size-9 shrink-0 items-center justify-center rounded-ui border border-line bg-white/[0.05] text-muted transition-colors hover:bg-white/10 hover:text-fg"
        >
          <MoreHorizontal className="size-4" />
        </button>
      }
    >
      <MenuItem
        icon={
          exportPlugin.isPending ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <FileArchive className="size-4" />
          )
        }
        disabled={exportPlugin.isPending}
        onSelect={() => void beforeExport().then(() => exportPlugin.mutate(projectId))}
      >
        Export as .zip
      </MenuItem>
      <MenuItem
        icon={<Gamepad2 className="size-4" />}
        disabled={!valid}
        onSelect={() => navigate(`/game/${projectId}`)}
      >
        Open in library
      </MenuItem>
      <MenuItem
        icon={<FolderOpen className="size-4" />}
        onSelect={() => void ipc.devOpenFolder(projectId)}
      >
        Open plugin folder
      </MenuItem>
      <MenuItem icon={<RotateCcw className="size-4" />} disabled={!dirty} onSelect={onRevert}>
        Discard unsaved changes
      </MenuItem>
      <MenuSeparator />
      <MenuItem
        icon={<Trash2 className="size-4" />}
        danger
        onSelect={() => remove.mutate({ id: projectId, name })}
      >
        Delete plugin
      </MenuItem>
    </Menu>
  );
}

function SaveIndicator({ state }: { state: SaveState }) {
  if (state === "saving") {
    return (
      <span className="flex items-center gap-1 text-[11px] text-muted">
        <Loader2 className="size-3 animate-spin" />
        Saving
      </span>
    );
  }
  if (state === "invalid")
    return <span className="text-[11px] text-danger">Not saved: has problems</span>;
  if (state === "dirty") return <span className="text-[11px] text-warning">Unsaved</span>;
  return (
    <span className="flex items-center gap-1 text-[11px] text-muted">
      <Check className="size-3" />
      Saved
    </span>
  );
}

interface Warning {
  text: string;
  section: SectionId;
  tone: "warning" | "info";
}

/** Things that load but will not work well, found without asking the backend. */
function collectWarnings(draft: JsonObject): Warning[] {
  const out: Warning[] = [];
  const game = isObject(draft.game) ? draft.game : {};
  const launch = isObject(draft.launch) ? draft.launch : {};
  const stores = isObject(draft.stores) ? draft.stores : {};
  const media = isObject(draft.media) ? draft.media : {};
  const permissions = isObject(draft.permissions) ? draft.permissions : {};

  if (!str(launch.executable)) {
    out.push({
      text: "There is no executable, so Play has nothing to start.",
      section: "launch",
      tone: "warning",
    });
  }
  const found =
    ["steam", "epic", "gog", "ubisoft"].some((key) => str(stores[key])) ||
    strList(stores.paths).length > 0 ||
    strList(launch.required_files).length > 0;
  if (!found) {
    out.push({
      text: "Modwake cannot find the game by itself. Add a store id or required files, or users pick the folder by hand.",
      section: "detection",
      tone: "warning",
    });
  }
  const missingHosts = neededHosts(draft).filter(
    (host) => !strList(permissions.net).includes(host),
  );
  if (missingHosts.length > 0) {
    out.push({
      text: `Network permission missing for ${missingHosts.join(", ")}.`,
      section: "permissions",
      tone: "warning",
    });
  }
  const ids = objList(draft.mod_types).map((t) => str(t.id));
  if (new Set(ids).size !== ids.length) {
    out.push({ text: "Two mod types have the same id.", section: "modtypes", tone: "warning" });
  }
  if (!str(media.library) || !str(media.banner)) {
    out.push({
      text: "Add a library capsule and a banner so the game looks right in the library.",
      section: "artwork",
      tone: "info",
    });
  }
  if (!str(game.version)) {
    out.push({
      text: "Give the plugin a version, so updates can be told apart.",
      section: "general",
      tone: "info",
    });
  }
  return out;
}

function PreviewSection({
  projectId,
  problem,
  warnings,
  toml,
  onFix,
  beforeExport,
}: {
  projectId: string;
  problem: string | null;
  warnings: Warning[];
  toml: string;
  onFix: (section: SectionId) => void;
  beforeExport: () => Promise<void>;
}) {
  const exportPlugin = useExportPlugin();
  return (
    <Section
      id="preview"
      title="Preview and export"
      icon={<Eye />}
      description="How the game looks in Modwake, what still needs attention, and the plugin.toml that is written."
      summary={problem ? "Has problems" : "Ready"}
      tone={problem ? "warning" : "default"}
    >
      <Group title="In the library" hint="The game page and its cover on the games grid.">
        <Preview />
      </Group>

      <Group
        title="Checks"
        action={
          <Button
            size="sm"
            disabled={!!problem || exportPlugin.isPending}
            onClick={() => void beforeExport().then(() => exportPlugin.mutate(projectId))}
          >
            {exportPlugin.isPending ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <FileArchive className="size-3.5" />
            )}
            Export as .zip
          </Button>
        }
      >
        {problem && (
          <div className="flex items-start gap-3 rounded-xl border border-danger/40 bg-danger/10 px-4 py-3">
            <AlertCircle className="mt-0.5 size-4 shrink-0 text-danger" />
            <div className="min-w-0">
              <p className="text-sm font-medium">The plugin does not load until this is fixed</p>
              <pre className="mt-1.5 select-text whitespace-pre-wrap break-words font-mono text-xs text-fg/75">
                {problem}
              </pre>
            </div>
          </div>
        )}
        {!problem && warnings.length === 0 && (
          <div className="flex items-center gap-3 rounded-xl border border-success/30 bg-success/10 px-4 py-3 text-sm">
            <CheckCircle2 className="size-4 text-success" />
            The plugin loads and nothing needs attention.
          </div>
        )}
        {warnings.length > 0 && (
          <ul className="divide-y divide-white/5 overflow-hidden rounded-xl border border-line">
            {warnings.map((warning) => (
              <li key={warning.text} className="flex items-center gap-3 px-4 py-2.5 text-xs">
                {warning.tone === "warning" ? (
                  <AlertTriangle className="size-3.5 shrink-0 text-warning" />
                ) : (
                  <Info className="size-3.5 shrink-0 text-accent-soft" />
                )}
                <span className="min-w-0 grow">{warning.text}</span>
                <Button variant="ghost" size="sm" onClick={() => onFix(warning.section)}>
                  Go there
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Group>

      <TomlCard toml={toml} />
    </Section>
  );
}

function TomlCard({ toml }: { toml: string }) {
  const toast = useToast();
  const lines = toml.replace(/\n$/, "").split("\n");
  return (
    <div className="mw-panel overflow-hidden rounded-2xl">
      <div className="flex items-center justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h3 className="text-sm font-semibold">plugin.toml</h3>
          <p className="text-xs text-muted">Written from the sections. Comments are not kept.</p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          onClick={() =>
            void navigator.clipboard.writeText(toml).then(
              () => toast.push("success", "plugin.toml copied."),
              () => toast.push("error", "The text could not be copied."),
            )
          }
        >
          <Copy className="size-3.5" />
          Copy
        </Button>
      </div>
      <pre className="max-h-[60vh] select-text overflow-auto bg-black/30 py-3 font-mono text-[12.5px] leading-relaxed">
        {lines.map((line, index) => (
          <div key={index} className="flex">
            <span className="w-12 shrink-0 select-none pr-4 text-right text-muted/50">
              {index + 1}
            </span>
            <span className={cn("whitespace-pre pr-4", line.startsWith("[") && "text-accent-soft")}>
              {line || " "}
            </span>
          </div>
        ))}
      </pre>
    </div>
  );
}
