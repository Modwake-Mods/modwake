import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { Check, ExternalLink, Layers, Play, Square, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";

import type { Collection, GameId, GameSummary } from "@/bindings";
import { formatBytes } from "@/lib/format";
import { t } from "@/lib/i18n";
import { ipc } from "@/lib/ipc";
import { Button, Checkbox, Dialog, Tooltip, useToast } from "@/ui";

import { invalidateGame, useMods } from "./hooks";
import { errorMessage } from "./notify";

const PARAM = "collection";
// Under the mods of the game, so every change of them refreshes it.
const collectionKey = (game: GameId) => ["mods", game, "collection"] as const;

/** Takes a collection link to its game. Mount once. */
export function CollectionLinks() {
  const navigate = useNavigate();
  const client = useQueryClient();
  useEffect(() => {
    const stop = listen<GameId>("collection-opened", ({ payload }) => {
      void client.invalidateQueries({ queryKey: collectionKey(payload) });
      navigate(`/game/${encodeURIComponent(payload)}?${PARAM}=1`);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client, navigate]);
  return null;
}

/** The collection being installed, with its progress. */
export function CollectionBanner({ game }: { game: GameSummary }) {
  const [params, setParams] = useSearchParams();
  const { data: mods = [] } = useMods(game.id);
  const { data } = useQuery({
    queryKey: [...collectionKey(game.id), mods.length],
    queryFn: () => ipc.collectionStatus(game.id),
    placeholderData: (previous) => previous,
  });
  const client = useQueryClient();
  const toast = useToast();
  const refresh = () => invalidateGame(client, game.id, true);
  const onError = (error: unknown) => toast.push("error", errorMessage(error));
  const start = useMutation({
    mutationFn: (choice: { files: number[]; newProfile: boolean }) =>
      ipc.startCollection(game.id, choice.files, choice.newProfile),
    onSuccess: () => show(false),
    onSettled: refresh,
    onError,
  });
  const stop = useMutation({ mutationFn: () => ipc.stopCollection(game.id), onSettled: refresh });
  const dismiss = useMutation({
    mutationFn: () => ipc.dismissCollection(game.id),
    onSettled: refresh,
    onError,
  });
  const show = (open: boolean) =>
    setParams(
      (current) => {
        const next = new URLSearchParams(current);
        if (open) next.set(PARAM, "1");
        else next.delete(PARAM);
        return next;
      },
      { replace: true },
    );

  if (!data) return null;
  const selected = data.mods.filter((mod) => mod.selected);
  const done = selected.filter((mod) => mod.installed).length;
  const complete = data.started && done === selected.length;

  return (
    <>
      <div className="mw-panel mb-4 flex items-center gap-3 rounded-ui px-3 py-2">
        <Layers className="size-4 shrink-0 text-accent-soft" />
        <div className="min-w-0 grow">
          <p className="truncate text-sm font-medium">{data.name}</p>
          <p className="truncate text-xs text-muted">
            {complete
              ? t("Collection installed.")
              : t("{done} of {total} mods", { done, total: selected.length })}
            {data.running && !data.direct && (
              <> · {t("Press “Slow download” on each page that opens.")}</>
            )}
          </p>
        </div>
        <Button variant="ghost" className="h-8 shrink-0 px-3 text-xs" onClick={() => show(true)}>
          {t("Details")}
        </Button>
        {data.running ? (
          <Button
            variant="secondary"
            className="h-8 shrink-0 px-3 text-xs"
            onClick={() => stop.mutate()}
          >
            <Square className="size-3.5" />
            {t("Stop")}
          </Button>
        ) : (
          data.started &&
          !complete && (
            <Button
              className="h-8 shrink-0 px-3 text-xs"
              disabled={start.isPending}
              onClick={() =>
                start.mutate({ files: selected.map((mod) => mod.fileId), newProfile: false })
              }
            >
              <Play className="size-3.5" />
              {t("Continue")}
            </Button>
          )
        )}
        {!data.running && (
          <Tooltip label={t("Close")}>
            <Button
              variant="ghost"
              className="h-8 shrink-0 px-2"
              aria-label={t("Close")}
              onClick={() => dismiss.mutate()}
            >
              <X className="size-4" />
            </Button>
          </Tooltip>
        )}
      </div>
      {params.has(PARAM) && (
        <CollectionDialog
          key={`${data.url}:${data.revision}`}
          collection={data}
          busy={start.isPending}
          onStart={(files, newProfile) => start.mutate({ files, newProfile })}
          onClose={() => show(false)}
        />
      )}
    </>
  );
}

function CollectionDialog({
  collection,
  busy,
  onStart,
  onClose,
}: {
  collection: Collection;
  busy: boolean;
  onStart: (files: number[], newProfile: boolean) => void;
  onClose: () => void;
}) {
  const [picked, setPicked] = useState(
    () => new Set(collection.mods.filter((mod) => mod.selected).map((mod) => mod.fileId)),
  );
  const [newProfile, setNewProfile] = useState(!collection.started);
  const size = collection.mods
    .filter((mod) => picked.has(mod.fileId) && !mod.installed)
    .reduce((total, mod) => total + mod.size, 0);
  const toggle = (file: number, on: boolean) =>
    setPicked((current) => {
      const next = new Set(current);
      if (on) next.add(file);
      else next.delete(file);
      return next;
    });

  return (
    <Dialog
      open
      title={collection.name}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("Close")}
          </Button>
          {!collection.running && (
            <Button
              disabled={busy || picked.size === 0}
              onClick={() => onStart([...picked], newProfile)}
            >
              {t("Install {count} mods", { count: picked.size })}
            </Button>
          )}
        </>
      }
    >
      <div className="flex items-start gap-4">
        {collection.image && (
          <img src={collection.image} alt="" className="size-20 shrink-0 rounded-lg object-cover" />
        )}
        <div className="min-w-0 grow">
          <p className="text-xs text-muted">
            {t("by {author}", { author: collection.author })} ·{" "}
            {t("Revision {revision}", { revision: collection.revision })}
            {size > 0 && <> · {formatBytes(size)}</>}
          </p>
          <p className="mt-1 line-clamp-3 text-sm text-fg/80">{collection.summary}</p>
        </div>
      </div>

      {!collection.direct && (
        <p className="mt-4 rounded-ui border border-white/5 bg-black/20 px-3 py-2 text-xs text-muted">
          {t(
            "Without Nexus Premium, each mod opens in your browser. Press “Slow download” and Modwake opens the next one.",
          )}
        </p>
      )}

      {!collection.running && (
        <div className="mt-4">
          <Checkbox
            label={t("Install in a new profile")}
            checked={newProfile}
            onChange={setNewProfile}
          />
        </div>
      )}

      <ul className="mt-4 max-h-72 space-y-1 overflow-y-auto pr-1">
        {collection.mods.map((mod) => (
          <li
            key={mod.fileId}
            className="flex items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2"
          >
            <div className="min-w-0 grow">
              <p className="truncate text-sm">{mod.name}</p>
              <p className="truncate text-xs text-muted">
                {mod.fileName !== mod.name && <>{mod.fileName} · </>}
                {mod.version && <>{mod.version} · </>}
                {formatBytes(mod.size)}
              </p>
            </div>
            {mod.installed ? (
              <Check className="size-4 shrink-0 text-success" aria-label={t("Installed")} />
            ) : (
              mod.optional && (
                <Checkbox
                  label={t("Optional")}
                  checked={picked.has(mod.fileId)}
                  onChange={(on) => toggle(mod.fileId, on)}
                />
              )
            )}
          </li>
        ))}
      </ul>

      {collection.manual.length > 0 && (
        <>
          <p className="mb-2 mt-4 text-sm font-medium">{t("Not installed by Modwake")}</p>
          <ul className="space-y-1">
            {collection.manual.map((item, index) => (
              <li
                key={`${item.name}:${index}`}
                className="flex items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2"
              >
                <div className="min-w-0 grow">
                  <p className="truncate text-sm">{item.name}</p>
                  {item.note && <p className="line-clamp-2 text-xs text-muted">{item.note}</p>}
                </div>
                {item.url && (
                  <Button
                    variant="ghost"
                    className="h-8 shrink-0 px-3 text-xs"
                    onClick={() => item.url && void ipc.openUrl(item.url)}
                  >
                    <ExternalLink className="size-3.5" />
                    {t("Open page")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </Dialog>
  );
}
