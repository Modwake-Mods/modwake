import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronRight, ExternalLink, File, Folder, FolderOpen, Package } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";

import type { ModEntry, ModFile, ModProperties, ModUserMeta } from "@/bindings";
import { cn } from "@/lib/cn";
import { formatBytes } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import { Button, Dialog, Spinner, Tabs, TextInput, useToast } from "@/ui";

import { modsKey } from "./hooks";
import { errorMessage } from "./notify";
import { t } from "@/lib/i18n";

type TabId = "details" | "files" | "notes";

const TABS = [
  { id: "details" as const, label: t("Details") },
  { id: "files" as const, label: t("Files") },
  { id: "notes" as const, label: t("Notes") },
];

/** Metadata, files and the user's own notes of one mod. */
export function PropertiesDialog({ mod, onClose }: { mod: ModEntry; onClose: () => void }) {
  const [tab, setTab] = useState<TabId>("details");
  const { data, error } = useQuery({
    queryKey: ["modProperties", mod.id],
    queryFn: () => ipc.modProperties(mod.id),
  });

  return (
    <Dialog
      open
      size="lg"
      title={t("{name} properties", { name: mod.name })}
      onClose={onClose}
      className="h-[min(640px,100%)]"
      bodyClassName="flex min-h-0 grow flex-col"
    >
      <Tabs tabs={TABS} value={tab} onChange={setTab} className="shrink-0 px-2" />
      <div className="min-h-0 grow overflow-y-auto px-5 py-4">
        {error ? (
          <p className="py-10 text-center text-sm text-danger">{errorMessage(error)}</p>
        ) : !data ? (
          <Spinner />
        ) : tab === "details" ? (
          <Details data={data} />
        ) : tab === "files" ? (
          <FileTree files={data.files} truncated={data.truncated} />
        ) : (
          <Notes key={data.entry.id} data={data} onSaved={onClose} />
        )}
      </div>
    </Dialog>
  );
}

function Details({ data }: { data: ModProperties }) {
  const { entry, metadata } = data;
  const url = data.user.url;
  return (
    <div className="space-y-5">
      <div className="flex items-start gap-4">
        {entry.icon ? (
          <img src={mediaUrl(entry.icon)} alt="" className="size-16 rounded-lg object-cover" />
        ) : (
          <div className="flex size-16 items-center justify-center rounded-lg bg-black/30 text-muted">
            <Package className="size-7" />
          </div>
        )}
        <div className="min-w-0">
          <p className="truncate text-base font-semibold">{entry.name}</p>
          <p className="text-xs text-muted">
            {[
              entry.version && t("Version {version}", { version: entry.version }),
              entry.author && t("by {author}", { author: entry.author }),
            ]
              .filter(Boolean)
              .join(" · ") || t("No version information")}
          </p>
          {url && (
            <button
              onClick={() => void ipc.openUrl(url)}
              className="mt-1 flex items-center gap-1 text-xs text-accent-soft hover:underline"
            >
              {url}
              <ExternalLink className="size-3" />
            </button>
          )}
        </div>
      </div>

      {(entry.description ?? metadata.description) && (
        <p className="whitespace-pre-line text-sm leading-relaxed text-fg/85">
          {entry.description ?? metadata.description}
        </p>
      )}

      <dl className="grid grid-cols-[9rem_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
        <Row label={t("Status")}>{entry.enabled ? t("Enabled") : t("Disabled")}</Row>
        {entry.label && <Row label={t("Installed for")}>{entry.label.name}</Row>}
        <Row label={t("Size")}>{formatBytes(entry.sizeBytes)}</Row>
        <Row label={t("Deploys to")}>
          <code className="break-all text-xs">{data.deploysTo}</code>
        </Row>
        <Row label={t("Library folder")}>
          <button
            onClick={() => void ipc.openModFolder(entry.id)}
            className="flex items-center gap-1.5 text-left text-accent-soft hover:underline"
          >
            <FolderOpen className="size-3.5 shrink-0" />
            <span className="break-all">{entry.folder}</span>
          </button>
        </Row>
        {data.installedAt !== null && (
          <Row label={t("Installed")}>{new Date(data.installedAt * 1000).toLocaleString()}</Row>
        )}
        <Row label={t("Original archive")}>
          {data.archive ? (
            <span className="break-all">{data.archive}</span>
          ) : (
            <span className="text-muted">{t("Not kept")}</span>
          )}
        </Row>
        {metadata.name && metadata.name !== entry.name && (
          <Row label={t("Name in the mod")}>{metadata.name}</Row>
        )}
      </dl>
    </div>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="min-w-0">{children}</dd>
    </>
  );
}

interface TreeNode {
  name: string;
  path: string;
  dir: boolean;
  size: number;
  children: TreeNode[];
}

function buildTree(files: ModFile[]): TreeNode[] {
  const root: TreeNode = { name: "", path: "", dir: true, size: 0, children: [] };
  const index = new Map<string, TreeNode>([["", root]]);
  const sorted = [...files].sort((a, b) => a.path.localeCompare(b.path));
  for (const file of sorted) {
    const parts = file.path.split("/");
    let parent = root;
    parts.forEach((part, i) => {
      const path = parts.slice(0, i + 1).join("/");
      let node = index.get(path);
      if (!node) {
        const last = i === parts.length - 1;
        node = {
          name: part,
          path,
          dir: last ? file.dir : true,
          size: last ? file.size : 0,
          children: [],
        };
        index.set(path, node);
        parent.children.push(node);
      }
      parent = node;
    });
  }
  const total = (node: TreeNode): number => {
    if (!node.dir) return node.size;
    node.children.sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name));
    node.size = node.children.reduce((sum, child) => sum + total(child), 0);
    return node.size;
  };
  total(root);
  return root.children;
}

function FileTree({ files, truncated }: { files: ModFile[]; truncated: boolean }) {
  const tree = useMemo(() => buildTree(files), [files]);
  const count = files.filter((file) => !file.dir).length;
  return (
    <div>
      <p className="mb-3 text-xs text-muted">
        {count === 1 ? t("1 file") : t("{count} files", { count })}
        {truncated && t(" (list shortened)")}
      </p>
      {tree.length === 0 ? (
        <p className="py-10 text-center text-sm text-muted">{t("This mod has no files.")}</p>
      ) : (
        <ul className="font-mono text-xs">
          {tree.map((node) => (
            <TreeRow key={node.path} node={node} depth={0} />
          ))}
        </ul>
      )}
    </div>
  );
}

function TreeRow({ node, depth }: { node: TreeNode; depth: number }) {
  const [open, setOpen] = useState(depth === 0);
  return (
    <li>
      <button
        onClick={() => node.dir && setOpen(!open)}
        className={cn(
          "flex w-full items-center gap-1.5 rounded-md py-0.5 pr-2 text-left hover:bg-white/5",
          !node.dir && "cursor-default",
        )}
        style={{ paddingLeft: `${depth * 16 + 4}px` }}
      >
        {node.dir ? (
          <ChevronRight
            className={cn("size-3 shrink-0 text-muted transition-transform", open && "rotate-90")}
          />
        ) : (
          <span className="w-3 shrink-0" />
        )}
        {node.dir ? (
          <Folder className="size-3.5 shrink-0 text-accent-soft" />
        ) : (
          <File className="size-3.5 shrink-0 text-muted" />
        )}
        <span className="grow truncate">{node.name}</span>
        <span className="shrink-0 tabular-nums text-muted">{formatBytes(node.size)}</span>
      </button>
      {node.dir && open && node.children.length > 0 && (
        <ul>
          {node.children.map((child) => (
            <TreeRow key={child.path} node={child} depth={depth + 1} />
          ))}
        </ul>
      )}
    </li>
  );
}

function Notes({ data, onSaved }: { data: ModProperties; onSaved: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const [meta, setMeta] = useState<ModUserMeta>(data.user);
  const save = useMutation({
    mutationFn: () =>
      ipc.setModMeta(data.entry.id, {
        name: meta.name?.trim() || null,
        version: meta.version?.trim() || null,
        author: meta.author?.trim() || null,
        url: meta.url?.trim() || null,
        notes: meta.notes,
      }),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: modsKey(data.entry.gameId) });
      void client.invalidateQueries({ queryKey: ["modProperties", data.entry.id] });
      toast.push("success", t("Saved."));
      onSaved();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const field = (
    key: "name" | "version" | "author" | "url",
    label: string,
    placeholder: string | null,
  ) => (
    <label className="block text-xs text-muted">
      {label}
      <TextInput
        className="mt-1"
        value={meta[key] ?? ""}
        placeholder={placeholder ?? undefined}
        onChange={(event) => setMeta({ ...meta, [key]: event.target.value })}
      />
    </label>
  );

  return (
    <div className="space-y-4">
      <p className="text-xs text-muted">{t("Leave a field empty to use the mod's own value.")}</p>
      <div className="grid grid-cols-2 gap-3">
        {field("name", t("Name"), data.metadata.name ?? data.entry.folder)}
        {field("version", t("Version"), data.metadata.version)}
        {field("author", t("Author"), data.metadata.author)}
        {field("url", t("Web page"), "https://")}
      </div>
      <label className="block text-xs text-muted">
        {t("Notes")}
        <textarea
          value={meta.notes}
          rows={7}
          onChange={(event) => setMeta({ ...meta, notes: event.target.value })}
          placeholder={t("Load order hints, settings you changed, why you installed it…")}
          className="mt-1 w-full resize-y rounded-ui border border-line bg-black/20 px-3 py-2 text-sm text-fg outline-none placeholder:text-muted focus:border-accent-soft"
        />
      </label>
      <div className="flex justify-end">
        <Button disabled={save.isPending} onClick={() => save.mutate()}>
          {save.isPending ? t("Saving") : t("Save")}
        </Button>
      </div>
    </div>
  );
}
