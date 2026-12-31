import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Download } from "lucide-react";
import { useState } from "react";

import type { GameSummary, ToolInfo } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { ipc } from "@/lib/ipc";
import { t, translateMessage } from "@/lib/i18n";
import { Button, Checkbox, Dialog, useToast } from "@/ui";

/** Offers what the game's mods are built on, the first time it is opened. */
export function OfferDialog({
  game,
  tools,
  onClose,
}: {
  game: GameSummary;
  tools: ToolInfo[];
  onClose: () => void;
}) {
  const toast = useToast();
  const client = useQueryClient();
  const [picked, setPicked] = useState<ReadonlySet<string>>(
    () => new Set(tools.map((tool) => tool.id)),
  );
  const toggle = (id: string) => {
    const next = new Set(picked);
    if (!next.delete(id)) next.add(id);
    setPicked(next);
  };
  const install = useMutation({
    mutationFn: async () => {
      for (const tool of tools.filter((entry) => picked.has(entry.id))) {
        if (tool.download === "page") await ipc.openToolPage(game.id, tool.id);
        else await ipc.downloadTool(game.id, tool.id);
      }
    },
    onSuccess: () => {
      toast.push("info", t("Downloading the tools {name} needs.", { name: game.name }));
      onClose();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
    onSettled: () => client.invalidateQueries({ queryKey: ["tools", game.id] }),
  });

  return (
    <Dialog
      open
      size="md"
      title={t("Get {name} ready for mods", { name: game.name })}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={install.isPending}>
            {t("Not now")}
          </Button>
          <Button
            disabled={picked.size === 0 || install.isPending}
            onClick={() => install.mutate()}
          >
            <Download className="size-4" />
            {t("Install")}
          </Button>
        </>
      }
    >
      <p className="text-sm text-muted">
        {t("Many mods need these. You can also install them later from Tools.")}
      </p>
      <ul className="mt-4 space-y-1">
        {tools.map((tool) => (
          <li key={tool.id}>
            <div
              role="presentation"
              onClick={() => toggle(tool.id)}
              className="flex cursor-pointer items-center gap-3 rounded-ui border border-line bg-white/[0.03] px-3 py-2.5 transition-colors hover:bg-white/[0.06]"
            >
              <Checkbox
                checked={picked.has(tool.id)}
                onChange={() => toggle(tool.id)}
                ariaLabel={tool.name}
              />
              <span className="min-w-0 grow">
                <span className="block truncate text-sm font-medium">{tool.name}</span>
                {tool.description && (
                  <span className="block text-xs text-muted">
                    {translateMessage(tool.description)}
                  </span>
                )}
              </span>
              {tool.version && <span className="shrink-0 text-xs text-muted">v{tool.version}</span>}
            </div>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
