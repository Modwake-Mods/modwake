import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Code2,
  Globe,
  ListOrdered,
  Loader2,
  Save,
  Settings2,
  ShieldCheck,
  Trash2,
  Wrench,
} from "lucide-react";
import { useState, type KeyboardEvent } from "react";

import { errorMessage } from "@/features/mods/notify";
import { ipc } from "@/lib/ipc";
import { Button, TextInput, useToast } from "@/ui";

import {
  AddButton,
  Check,
  Choice,
  Chips,
  Field,
  Grid,
  Group,
  IconButton,
  KeyValue,
  ListEditor,
  nextId,
  Num,
  Optional,
  Platforms,
  Section,
  Segmented,
  Text,
  TextArea,
  useEditor,
  useValue,
} from "../fields";
import {
  EVENT_ACTIONS,
  hostOf,
  isObject,
  LOOT_GAMES,
  objList,
  PLACEHOLDERS,
  SORT_MODES,
  SORT_PROVIDERS,
  SOURCE_PROVIDERS,
  str,
  strList,
  type JsonObject,
  type Path,
} from "../model";

// ---------------------------------------------------------------------------
// Plugin load order.

export function LoadOrderSection() {
  const { draft } = useEditor();
  const plugins = isObject(draft.plugins) ? draft.plugins : null;
  const sort = plugins && isObject(plugins.sort) ? plugins.sort : null;
  const loot = sort && str(sort.provider).toLowerCase() === "loot";
  return (
    <Section
      id="loadorder"
      title="Plugin load order"
      icon={<ListOrdered />}
      description="A Plugins tab for games that load .esp, .esm and similar files in order."
      summary={plugins ? (sort ? `On · sort with ${loot ? "LOOT" : "built-in"}` : "On") : "Off"}
    >
      <p className="text-xs text-muted">
        Mod priority decides which file wins; the plugin order decides which record wins inside the
        game. They are shown apart.
      </p>
      <Optional
        path={["plugins"]}
        label="This game has a plugin load order"
        create={() => ({
          provider: "bethesda",
          extensions: ["esm", "esp", "esl"],
          list_file: "{local_appdata}/Game/plugins.txt",
        })}
      >
        <Grid>
          <Choice
            path={["plugins", "provider"]}
            label="Format"
            options={[
              {
                value: "bethesda",
                label: "Bethesda",
                hint: "plugins.txt with an active prefix and TES4 headers.",
              },
            ]}
          />
          <Chips
            path={["plugins", "extensions"]}
            label="Plugin extensions"
            required
            placeholder="esp"
          />
          <Text
            path={["plugins", "list_file"]}
            label="List file"
            required
            mono
            suggestions={PLACEHOLDERS}
            hint="Written with the active prefix in front of active plugins."
          />
          <Text path={["plugins", "active_prefix"]} label="Active prefix" mono placeholder="*" />
          <Num path={["plugins", "max_full"]} label="Most full plugins" placeholder="255" min={0} />
          <Num
            path={["plugins", "max_light"]}
            label="Most light plugins"
            placeholder="4096"
            min={0}
          />
          <Text
            path={["plugins", "data_dir"]}
            label="Plugin folder"
            mono
            placeholder="Data"
            hint="Relative to the game. Defaults to the mods directory."
          />
          <Chips
            path={["plugins", "implicit"]}
            label="Always loaded first"
            placeholder="Fallout4.esm"
            hint="In order; not written to the list."
          />
        </Grid>
        <Check
          path={["plugins", "check_masters"]}
          label="Warn before launch about missing masters"
          hint="When an active plugin needs a master that is not active."
        />
        <Optional
          path={["plugins", "sort"]}
          label="Add a Sort button"
          create={() => ({ provider: "builtin" })}
        >
          <Grid>
            <Choice
              path={["plugins", "sort", "provider"]}
              label="Sorter"
              options={SORT_PROVIDERS}
            />
            <Choice
              path={["plugins", "sort", "mode"]}
              label="Mode"
              options={SORT_MODES}
              none="Suggest (default)"
            />
            {loot && (
              <>
                <Choice
                  path={["plugins", "sort", "game"]}
                  label="LOOT game"
                  options={LOOT_GAMES.map((game) => ({ value: game, label: game }))}
                />
                <span />
                <Text
                  path={["plugins", "sort", "masterlist"]}
                  label="Masterlist URL"
                  required
                  mono
                  placeholder="https://raw.githubusercontent.com/loot/fallout4/v0.29/masterlist.yaml"
                />
                <Text
                  path={["plugins", "sort", "prelude"]}
                  label="Prelude URL"
                  mono
                  placeholder="https://raw.githubusercontent.com/loot/prelude/v0.29/prelude.yaml"
                />
              </>
            )}
          </Grid>
        </Optional>
      </Optional>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// INI tweaks.

export function IniSection() {
  const { draft } = useEditor();
  const tweaks = objList(draft.ini);
  return (
    <Section
      id="ini"
      title="INI tweaks"
      icon={<Settings2 />}
      description="Optional changes to the game's INI files that the user turns on in Manage game."
      summary={tweaks.length > 0 ? `${tweaks.length}` : undefined}
    >
      <p className="text-xs text-muted">
        Modwake backs up the previous values and restores them when a tweak is turned off.
      </p>
      <ListEditor
        path={["ini"]}
        addLabel="Add tweak"
        empty="No INI tweaks."
        create={() => ({ file: "{documents}/My Games/Game/Game.ini", section: "General", set: {} })}
        title={(item) => (
          <span>
            {str(item.description) || `[${str(item.section)}]`}{" "}
            <span className="font-mono text-xs text-muted">{str(item.file).split("/").pop()}</span>
          </span>
        )}
      >
        {(path) => (
          <>
            <Grid>
              <Text
                path={[...path, "file"]}
                label="File"
                required
                mono
                suggestions={PLACEHOLDERS}
              />
              <Text
                path={[...path, "section"]}
                label="Section"
                required
                mono
                placeholder="Archive"
              />
            </Grid>
            <Text
              path={[...path, "description"]}
              label="Description"
              placeholder="Load loose files from mods"
            />
            <KeyValue
              path={[...path, "set"]}
              label="Values"
              required
              keyPlaceholder="bInvalidateOlderFiles"
              valuePlaceholder="1"
            />
            <Platforms path={[...path, "platforms"]} />
          </>
        )}
      </ListEditor>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Online catalogs.

const PROJECT_TYPES = ["mod", "resourcepack", "shader", "datapack", "modpack", "plugin"];
const LOADERS = ["fabric", "forge", "neoforge", "quilt", "liteloader", "bukkit", "paper"];

export function SourcesSection() {
  const { draft } = useEditor();
  const sources = objList(draft.sources);
  return (
    <Section
      id="sources"
      title="Online catalogs"
      icon={<Globe />}
      description="An Explore tab to search and install mods from a website."
      summary={sources.length > 0 ? sources.map((s) => str(s.provider)).join(", ") : undefined}
    >
      <ListEditor
        path={["sources"]}
        addLabel="Add catalog"
        empty="No Explore tab."
        create={() => ({ provider: "modrinth" })}
        title={(item) => (
          <span>
            {SOURCE_PROVIDERS.find((p) => p.value === item.provider)?.label ?? str(item.provider)}{" "}
            {item.provider === "api" && (
              <span className="font-mono text-xs text-muted">
                {str(item.file) || "catalog.toml"}
              </span>
            )}
          </span>
        )}
      >
        {(path, item) => (
          <>
            <Choice path={[...path, "provider"]} label="Provider" options={SOURCE_PROVIDERS} />
            {item.provider === "api" ? (
              <>
                <Text
                  path={[...path, "file"]}
                  label="Catalog file"
                  mono
                  placeholder="catalog.toml"
                  hint="Says which addresses to ask and where each field sits in the answers. See docs/plugins.md."
                />
                <TextFile
                  key={str(item.file) || "catalog.toml"}
                  rel={str(item.file) || "catalog.toml"}
                  template={CATALOG_TEMPLATE}
                />
              </>
            ) : item.provider === "nexus" ? null : (
              <Grid>
                <Chips
                  path={[...path, "project_types"]}
                  label="Project types"
                  suggestions={PROJECT_TYPES}
                  placeholder="mod"
                />
                <Chips
                  path={[...path, "loaders"]}
                  label="Loader filters"
                  suggestions={LOADERS}
                  placeholder="fabric"
                />
              </Grid>
            )}
          </>
        )}
      </ListEditor>
    </Section>
  );
}

const CATALOG_TEMPLATE = `id = "my-catalog"
name = "My catalog"

[search]
url = "https://example.com/api/mods"
text_param = "q"
page_param = "page"
items = "items"

[search.fields]
id = "id"
title = "name"
description = "summary"
`;

// ---------------------------------------------------------------------------
// Tools.

export function ToolsSection() {
  const { draft } = useEditor();
  const tools = objList(draft.tools);
  const types = objList(draft.mod_types);
  return (
    <Section
      id="tools"
      title="Tools"
      icon={<Wrench />}
      description="Programs the plugin ships, finds in the game folder or downloads."
      summary={tools.length > 0 ? `${tools.length}` : undefined}
    >
      <ListEditor
        path={["tools"]}
        addLabel="Add tool"
        empty="No tools."
        create={(items) => ({ id: nextId(items, "tool"), name: "", path: "" })}
        title={(item) => (
          <span>
            {str(item.name) || str(item.id)}{" "}
            <span className="font-mono text-xs text-muted">
              {str(item.shared) ? `shared: ${str(item.shared)}` : str(item.path)}
            </span>
            {item.required === true && (
              <span className="ml-2 text-[11px] text-warning">required</span>
            )}
          </span>
        )}
      >
        {(path, item) => (
          <>
            <Group title="About">
              <Grid>
                <Text path={[...path, "id"]} label="Id" required mono />
                <Text path={[...path, "name"]} label="Name" required />
                <Text path={[...path, "version"]} label="Version" placeholder="4.5.2" />
                <Text
                  path={[...path, "url"]}
                  label="Web page"
                  mono
                  placeholder="https://…"
                  hint="A Get button when the tool is missing."
                />
              </Grid>
              <div className="mt-4">
                <TextArea path={[...path, "description"]} label="Description" rows={2} />
              </div>
            </Group>
            <Group title="Program">
              <Grid>
                <Text
                  path={[...path, "path"]}
                  label="Path"
                  mono
                  placeholder="tools/mytool/tool.exe or {game}/Loader.exe"
                  hint="Inside the plugin, or starting with {game}/. Not used with a shared tool."
                />
                <Text
                  path={[...path, "shared"]}
                  label="Shared tool id"
                  mono
                  hint="Uses %APPDATA%/Modwake/tools/<id>/tool.toml, installed once for every game."
                />
                <Chips
                  path={[...path, "args"]}
                  label="Arguments"
                  hint="{game} is replaced by the game folder."
                />
                <Text
                  path={[...path, "sha256"]}
                  label="SHA-256"
                  mono
                  hint="The tool refuses to run if the file changed."
                />
              </Grid>
              <div className="mt-3 flex flex-wrap gap-x-8">
                <Check path={[...path, "launchable"]} label="Open button in the Tools tab" />
                <Check path={[...path, "required"]} label="Required by the game's mods" />
              </div>
              <div className="mt-3">
                <Platforms path={[...path, "platforms"]} />
              </div>
            </Group>
            <Optional
              path={[...path, "download"]}
              label="Download it when it is missing"
              hint="The plugin does not have to ship the tool."
              create={() => ({ url: "" })}
            >
              <Grid>
                <Text
                  path={[...path, "download", "url"]}
                  label="Direct link"
                  mono
                  placeholder="https://…/tool.zip"
                />
                <Text
                  path={[...path, "download", "page"]}
                  label="Download page"
                  mono
                  hint="Without a direct link, this page opens in Modwake and the file the user downloads is installed."
                />
                <Text path={[...path, "download", "sha256"]} label="SHA-256 of the file" mono />
                <Text
                  path={[...path, "download", "extract"]}
                  label="Archive inside the download"
                  mono
                  placeholder="internal/windows/install.dat"
                />
                <Text path={[...path, "download", "root"]} label="Folder inside the archive" mono />
                {str(item.path).startsWith("{game}") && (
                  <Choice
                    path={[...path, "download", "mod_type"]}
                    label="Install as mod type"
                    options={types.map((t) => ({
                      value: str(t.id),
                      label: str(t.name) || str(t.id),
                    }))}
                    hint="Tools in the game folder are installed as a mod, so removing them leaves no trace."
                  />
                )}
              </Grid>
              <CopyPairs path={[...path, "download", "copy"]} />
              <Check
                path={[...path, "download", "auto"]}
                label="Download as soon as the game is added"
                defaultValue={true}
              />
            </Optional>
          </>
        )}
      </ListEditor>
    </Section>
  );
}

/** `copy = [["{game}/file", "file"]]`: game files copied into the tool first. */
function CopyPairs({ path }: { path: Path }) {
  const [value, setValue] = useValue(path);
  const pairs = Array.isArray(value)
    ? value.map((pair) => (Array.isArray(pair) ? [str(pair[0]), str(pair[1])] : ["", ""]))
    : [];
  const write = (next: string[][]) => setValue(next.length > 0 ? next : undefined);
  return (
    <Field
      label="Copy game files into the tool"
      hint="As some installers do: from {game}/file to a name inside the tool."
    >
      <div className="space-y-1.5">
        {pairs.map(([from, to], index) => (
          <div key={index} className="grid grid-cols-[1fr_1fr_2rem] gap-1.5">
            <TextInput
              value={from}
              placeholder="{game}/Game.deps.json"
              className="font-mono text-[13px]"
              onChange={(event) =>
                write(pairs.map((p, i) => (i === index ? [event.target.value, p[1]!] : p)))
              }
            />
            <TextInput
              value={to}
              placeholder="Tool.deps.json"
              className="font-mono text-[13px]"
              onChange={(event) =>
                write(pairs.map((p, i) => (i === index ? [p[0]!, event.target.value] : p)))
              }
            />
            <IconButton label="Remove" onClick={() => write(pairs.filter((_, i) => i !== index))}>
              <Trash2 />
            </IconButton>
          </div>
        ))}
        <AddButton onClick={() => write([...pairs, ["{game}/", ""]])}>Add file</AddButton>
      </div>
    </Field>
  );
}

// ---------------------------------------------------------------------------
// Script and events.

const SCRIPT_TEMPLATE = `// Metadata hook. The returned map overrides the declarative metadata field by field.
fn on_mod_load(folder, dir) {
    #{ name: folder }
}

// A check named in [events]. Returns warnings; an empty array means fine.
fn check_game(game) {
    []
}
`;

export function ScriptSection() {
  const { draft } = useEditor();
  const script = isObject(draft.script) ? draft.script : null;
  const entry = script ? str(script.entry) : "";
  const steps = objList(isObject(draft.events) ? draft.events.on_before_launch : undefined);
  const { data: code = "" } = useScriptText(entry);
  const functions = [...code.matchAll(/\bfn\s+([A-Za-z_][A-Za-z0-9_]*)/g)].map((m) => m[1]!);

  return (
    <Section
      id="script"
      title="Script and events"
      icon={<Code2 />}
      description="A Rhai script for what the manifest cannot express, and checks before launch."
      summary={
        [script ? entry || "script" : null, steps.length ? `${steps.length} checks` : null]
          .filter(Boolean)
          .join(" · ") || undefined
      }
    >
      <Group
        title="Script"
        hint="Scripts have no IO of their own: read_text, file_exists, dir_exists and run_tool go through the sandbox."
      >
        <Optional path={["script"]} label="Use a script" create={() => ({ entry: "main.rhai" })}>
          <Text
            path={["script", "entry"]}
            label="Script file"
            required
            mono
            placeholder="main.rhai"
          />
          {entry && <TextFile key={entry} rel={entry} template={SCRIPT_TEMPLATE} />}
        </Optional>
      </Group>
      <Group title="Before launch" hint="Problems are shown to the user, who can launch anyway.">
        <ListEditor
          path={["events", "on_before_launch"]}
          addLabel="Add check"
          empty="No checks before launch."
          create={() => ({ action: "check_plugins" })}
          title={(item) =>
            "script" in item ? (
              <span>
                Script <span className="font-mono text-xs text-muted">{str(item.script)}()</span>
              </span>
            ) : (
              <span>
                {EVENT_ACTIONS.find((a) => a.value === item.action)?.label ?? str(item.action)}
              </span>
            )
          }
        >
          {(path, item) => <EventStep path={path} item={item} functions={functions} />}
        </ListEditor>
      </Group>
    </Section>
  );
}

function EventStep({
  path,
  item,
  functions,
}: {
  path: Path;
  item: JsonObject;
  functions: string[];
}) {
  const [, setItem] = useValue(path);
  const isScript = "script" in item;
  return (
    <>
      <Field label="Kind">
        <Segmented
          value={isScript ? "script" : "action"}
          options={[
            { value: "action", label: "Built-in check" },
            { value: "script", label: "Script function" },
          ]}
          onChange={(kind) =>
            setItem(
              kind === "script" ? { script: functions[0] ?? "" } : { action: "check_plugins" },
            )
          }
        />
      </Field>
      {isScript ? (
        <Text
          path={[...path, "script"]}
          label="Function"
          required
          mono
          suggestions={functions}
          hint="Receives the game folder and returns a warning, a list of them, or nothing."
        />
      ) : (
        <Choice path={[...path, "action"]} label="Check" options={EVENT_ACTIONS} />
      )}
    </>
  );
}

function useScriptText(rel: string) {
  const { projectId } = useEditor();
  return useQuery({
    queryKey: ["devText", projectId, rel],
    queryFn: () => ipc.devReadText(projectId, rel),
    enabled: !!rel && /\.(rhai|toml|json|md|txt)$/i.test(rel),
  });
}

/** A text file of the plugin, edited in place and saved on its own. Keyed by path. */
function TextFile({ rel, template }: { rel: string; template: string }) {
  const { projectId } = useEditor();
  const client = useQueryClient();
  const toast = useToast();
  const { data: saved, isPending, error } = useScriptText(rel);
  const [text, setText] = useState<string | null>(null);
  const content = text ?? saved ?? "";
  const dirty = text !== null && text !== saved;

  const save = useMutation({
    mutationFn: (value: string) => ipc.devWriteText(projectId, rel, value),
    onSuccess: (_, value) => {
      client.setQueryData(["devText", projectId, rel], value);
      setText(null);
      toast.push("success", `${rel} saved.`);
    },
    onError: (err) => toast.push("error", errorMessage(err)),
  });

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      event.stopPropagation();
      if (dirty) save.mutate(content);
    } else if (event.key === "Tab") {
      event.preventDefault();
      const target = event.currentTarget;
      const { selectionStart: start, selectionEnd: end } = target;
      const next = `${content.slice(0, start)}    ${content.slice(end)}`;
      setText(next);
      requestAnimationFrame(() => target.setSelectionRange(start + 4, start + 4));
    }
  };

  if (error) return <p className="text-xs text-danger">{errorMessage(error)}</p>;
  return (
    <div className="overflow-hidden rounded-lg border border-line">
      <div className="flex items-center justify-between gap-3 border-b border-line bg-black/30 px-3 py-1.5">
        <span className="font-mono text-xs text-muted">
          {rel}
          {dirty && <span className="ml-2 text-warning">● unsaved</span>}
        </span>
        <div className="flex items-center gap-2">
          {!isPending && content === "" && (
            <Button variant="ghost" className="text-xs" onClick={() => setText(template)}>
              Start from an example
            </Button>
          )}
          <Button
            variant="secondary"
            className="px-3 py-1 text-xs"
            disabled={!dirty || save.isPending}
            onClick={() => save.mutate(content)}
          >
            {save.isPending ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <Save className="size-3.5" />
            )}
            Save file
          </Button>
        </div>
      </div>
      <textarea
        value={content}
        spellCheck={false}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
        rows={14}
        placeholder={isPending ? "Loading…" : "Empty file"}
        className="block w-full resize-y bg-black/40 px-3 py-2 font-mono text-[13px] leading-relaxed outline-none placeholder:text-muted"
      />
    </div>
  );
}

// ---------------------------------------------------------------------------
// Permissions.

/** Hosts the manifest contacts, which `permissions.net` must list. */
export function neededHosts(draft: JsonObject): string[] {
  const urls: string[] = [];
  const sort = isObject(draft.plugins) && isObject(draft.plugins.sort) ? draft.plugins.sort : {};
  if (str(sort.provider).toLowerCase() === "loot")
    urls.push(str(sort.masterlist), str(sort.prelude));
  for (const tool of objList(draft.tools)) {
    const download = isObject(tool.download) ? tool.download : {};
    urls.push(str(download.url), str(download.page));
  }
  const hosts = urls.map(hostOf).filter((h): h is string => !!h);
  if (objList(draft.sources).some((s) => s.provider === "modrinth"))
    hosts.push("api.modrinth.com", "cdn.modrinth.com");
  return [...new Set(hosts)];
}

export function PermissionsSection() {
  const { draft, update } = useEditor();
  const permissions = isObject(draft.permissions) ? draft.permissions : {};
  const net = strList(permissions.net);
  const missing = neededHosts(draft).filter((host) => !net.includes(host));
  const toolIds = objList(draft.tools)
    .map((t) => str(t.id))
    .filter(Boolean);
  const pathIds = objList(draft.paths).map((p) => `{${str(p.id)}}`);
  const folders = [...PLACEHOLDERS, ...pathIds];
  const total = ["read", "write", "net", "exec"].reduce(
    (sum, kind) => sum + strList(permissions[kind]).length,
    0,
  );

  return (
    <Section
      id="permissions"
      title="Permissions"
      icon={<ShieldCheck />}
      description="Everything the plugin may touch. Nothing else is allowed, and the user can revoke each kind."
      summary={missing.length > 0 ? `${missing.length} hosts missing` : `${total} entries`}
      tone={missing.length > 0 ? "warning" : "default"}
    >
      {missing.length > 0 && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-warning/40 bg-warning/10 px-4 py-3 text-xs">
          <span>
            The plugin contacts hosts that are not allowed yet:{" "}
            <span className="font-mono">{missing.join(", ")}</span>
          </span>
          <Button
            variant="secondary"
            className="px-3 py-1 text-xs"
            onClick={() => update(["permissions", "net"], [...net, ...missing])}
          >
            Allow them
          </Button>
        </div>
      )}
      <Grid>
        <Chips
          path={["permissions", "read"]}
          label="Read folders"
          suggestions={folders}
          placeholder="{game}"
          hint="Folders the plugin may read."
        />
        <Chips
          path={["permissions", "write"]}
          label="Write folders"
          suggestions={folders}
          placeholder="{documents}/My Games/Game"
          hint="Folders the plugin may write."
        />
        <Chips
          path={["permissions", "net"]}
          label="Network hosts"
          placeholder="api.example.com"
          hint="Hosts the plugin may contact, over https."
        />
        <Chips
          path={["permissions", "exec"]}
          label="Run tools"
          suggestions={toolIds}
          placeholder="tool id"
          hint="Ids of the tools a script may run."
        />
      </Grid>
      <p className="text-[11px] text-muted">
        Granting a tool trusts the tool itself: the sandbox cannot restrict what a program does once
        it runs.
      </p>
    </Section>
  );
}
