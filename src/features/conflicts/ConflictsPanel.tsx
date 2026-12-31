import { ArrowDown, ArrowUp, ChevronRight, PowerOff, Settings2, Trophy, Zap } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";

import type { ConflictPair, ConflictPolicy, GameSummary, ModEntry } from "@/bindings";
import { relationClass } from "@/features/mods/ConflictMark";
import {
  useConflicts,
  useMods,
  useRelations,
  useReorderMods,
  useSetModsEnabled,
} from "@/features/mods/hooks";
import { ModIcon } from "@/features/mods/ModIcon";
import { cn } from "@/lib/cn";
import { Button, EmptyState, Spinner, Switch, Tooltip } from "@/ui";
import { t } from "@/lib/i18n";

export const POLICY_TEXT: Record<ConflictPolicy, { title: string; hint: string }> = {
  priority: {
    title: t("Higher priority overwrites"),
    hint: t("The mod lower in the load order wins."),
  },
  first: {
    title: t("First mod keeps its files"),
    hint: t("The mod higher in the load order wins."),
  },
  disable: {
    title: t("Turn the other mod off"),
    hint: t("Enabling a mod disables the ones it conflicts with."),
  },
};

interface ConflictsPanelProps {
  game: GameSummary;
  focus: number | null;
  onFocus: (id: number | null) => void;
}

/**
 * Who overwrites whom. Selecting a mod marks every mod it conflicts with:
 * green rows lose to it, amber rows win over it.
 */
export function ConflictsPanel({ game, focus, onFocus }: ConflictsPanelProps) {
  const navigate = useNavigate();
  const { data: mods = [] } = useMods(game.id);
  const { data: report, isPending } = useConflicts(game.id);
  const [showInactive, setShowInactive] = useState(false);
  const related = useRelations(report, focus, showInactive);

  const pairs = useMemo(
    () => (report?.pairs ?? []).filter((pair) => showInactive || pair.active),
    [report, showInactive],
  );
  const byId = useMemo(() => new Map(mods.map((mod) => [mod.id, mod])), [mods]);
  const involved = useMemo(() => {
    const counts = new Map<number, { wins: number; loses: number }>();
    for (const pair of pairs) {
      const w = counts.get(pair.winner) ?? { wins: 0, loses: 0 };
      w.wins += 1;
      counts.set(pair.winner, w);
      const l = counts.get(pair.loser) ?? { wins: 0, loses: 0 };
      l.loses += 1;
      counts.set(pair.loser, l);
    }
    return [...counts.entries()]
      .flatMap(([id, count]) => {
        const mod = byId.get(id);
        return mod ? [{ mod, ...count }] : [];
      })
      .sort((a, b) => a.mod.priority - b.mod.priority);
  }, [pairs, byId]);

  if (isPending) return <Spinner />;
  const policy = report?.policy ?? "priority";
  const fileTotal = pairs.reduce((sum, pair) => sum + pair.fileCount, 0);
  const focused = focus === null ? undefined : byId.get(focus);

  return (
    <div className="animate-fade-in space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4 rounded-lg border border-white/5 bg-black/20 px-4 py-3">
        <div className="flex items-start gap-3">
          <Zap className="mt-0.5 size-5 shrink-0 fill-warning text-warning" />
          <div>
            <p className="text-sm">
              {pairs.length === 0
                ? t("No conflicts")
                : pairs.length === 1
                  ? fileTotal === 1
                    ? t("{count} conflict across {fileTotal} file", {
                        count: pairs.length,
                        fileTotal,
                      })
                    : t("{count} conflict across {fileTotal} files", {
                        count: pairs.length,
                        fileTotal,
                      })
                  : fileTotal === 1
                    ? t("{count} conflicts across {fileTotal} file", {
                        count: pairs.length,
                        fileTotal,
                      })
                    : t("{count} conflicts across {fileTotal} files", {
                        count: pairs.length,
                        fileTotal,
                      })}
              <span className="text-muted"> · {POLICY_TEXT[policy].title}</span>
            </p>
            <p className="mt-0.5 text-xs text-muted">{POLICY_TEXT[policy].hint}</p>
          </div>
        </div>
        <div className="flex items-center gap-4">
          <label className="flex items-center gap-2 text-xs text-muted">
            <Switch
              label={t("Include disabled mods")}
              checked={showInactive}
              onChange={setShowInactive}
            />
            {t("Include disabled mods")}
          </label>
          <Button
            variant="secondary"
            className="px-3 py-1.5 text-xs"
            onClick={() => navigate(`/settings/games/${game.id}`)}
          >
            <Settings2 className="size-4" />
            {t("Resolution rule")}
          </Button>
        </div>
      </div>

      {involved.length === 0 ? (
        <EmptyState
          title={t("Nothing overlaps")}
          hint={
            showInactive
              ? t("No two mods provide the same file.")
              : t("No enabled mods share files.")
          }
        />
      ) : (
        <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)] gap-5">
          <div>
            <Legend />
            <ul className="space-y-1">
              {involved.map(({ mod, wins, loses }) => {
                const relation = related.get(mod.id);
                const dimmed = focus !== null && focus !== mod.id && !relation;
                return (
                  <li key={mod.id}>
                    <button
                      onClick={() => onFocus(focus === mod.id ? null : mod.id)}
                      className={cn(
                        "flex w-full items-center gap-3 rounded-ui border px-3 py-2 text-left text-sm transition",
                        focus === mod.id
                          ? "border-accent bg-accent/15"
                          : cn(
                              "border-transparent",
                              relationClass(relation) || "bg-black/20 hover:bg-black/30",
                            ),
                        dimmed && "opacity-40",
                      )}
                    >
                      <span className="w-6 shrink-0 text-right text-xs tabular-nums text-muted">
                        {mod.priority}
                      </span>
                      <ModIcon path={mod.icon} className="size-8 shrink-0" />
                      <span className="min-w-0 grow">
                        <span
                          className={cn("block truncate font-medium", !mod.enabled && "text-fg/60")}
                        >
                          {mod.name}
                        </span>
                        {!mod.enabled && (
                          <span className="text-[11px] text-muted">{t("Disabled")}</span>
                        )}
                      </span>
                      {relation && (
                        <span
                          className={cn(
                            "flex items-center gap-1 text-[11px] font-medium",
                            relation === "beats" ? "text-warning" : "text-success",
                          )}
                        >
                          {relation === "beats" ? (
                            <ArrowUp className="size-3" />
                          ) : (
                            <ArrowDown className="size-3" />
                          )}
                          {relation === "beats" ? t("Overwrites it") : t("Overwritten")}
                        </span>
                      )}
                      <Count tone="win" value={wins} />
                      <Count tone="lose" value={loses} />
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>

          <div className="min-w-0">
            {focused ? (
              <ModDetail
                key={focused.id}
                game={game}
                mod={focused}
                pairs={pairs.filter((p) => p.winner === focused.id || p.loser === focused.id)}
                byId={byId}
                policy={policy}
                allMods={mods}
                onFocus={onFocus}
              />
            ) : (
              <div className="sticky top-4 flex flex-col items-center gap-2 rounded-lg border border-dashed border-white/10 px-6 py-16 text-center">
                <Zap className="size-6 text-muted" />
                <p className="text-sm">{t("Select a mod to see its conflicts")}</p>
                <p className="max-w-xs text-xs text-muted">
                  {t("Green: mods it overwrites. Amber: mods that overwrite it.")}
                </p>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function Legend() {
  return (
    <div className="mb-2 flex flex-wrap gap-4 px-1 text-[11px] text-muted">
      <span className="flex items-center gap-1.5">
        <span className="size-2.5 rounded-md bg-success/60" /> {t("Loses to the selected mod")}
      </span>
      <span className="flex items-center gap-1.5">
        <span className="size-2.5 rounded-md bg-warning/60" /> {t("Overwrites the selected mod")}
      </span>
    </div>
  );
}

function Count({ tone, value }: { tone: "win" | "lose"; value: number }) {
  if (value === 0) return <span className="w-10 shrink-0" />;
  return (
    <Tooltip
      label={
        tone === "win" ? t("Overwrites {value}", { value }) : t("Overwritten by {value}", { value })
      }
    >
      <span
        className={cn(
          "flex w-10 shrink-0 items-center justify-center gap-0.5 rounded-md py-0.5 text-[11px] tabular-nums",
          tone === "win" ? "bg-success/15 text-success" : "bg-warning/15 text-warning",
        )}
      >
        {tone === "win" ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />}
        {value}
      </span>
    </Tooltip>
  );
}

interface ModDetailProps {
  game: GameSummary;
  mod: ModEntry;
  pairs: ConflictPair[];
  byId: ReadonlyMap<number, ModEntry>;
  policy: ConflictPolicy;
  allMods: ModEntry[];
  onFocus: (id: number) => void;
}

function ModDetail({ game, mod, pairs, byId, policy, allMods, onFocus }: ModDetailProps) {
  const reorder = useReorderMods(game.id);
  const setEnabled = useSetModsEnabled(game.id);
  const wins = pairs.filter((pair) => pair.winner === mod.id);
  const loses = pairs.filter((pair) => pair.loser === mod.id);

  /** Moves `mod` just past `other` so it wins under the current policy. */
  const makeWin = (other: ModEntry) => {
    const ids = [...allMods].sort((a, b) => a.priority - b.priority).map((entry) => entry.id);
    const without = ids.filter((id) => id !== mod.id);
    const at = without.indexOf(other.id);
    if (at < 0) return;
    without.splice(policy === "first" ? at : at + 1, 0, mod.id);
    reorder.mutate(without);
  };

  return (
    <div className="sticky top-4 space-y-5 rounded-lg border border-white/5 bg-black/20 p-4">
      <div className="flex items-center gap-3">
        <ModIcon path={mod.icon} className="size-11 shrink-0" />
        <div className="min-w-0">
          <p className="truncate font-medium">{mod.name}</p>
          <p className="text-xs text-muted">
            {mod.enabled
              ? t("Position {priority} · Enabled", { priority: mod.priority })
              : t("Position {priority} · Disabled", { priority: mod.priority })}
          </p>
        </div>
      </div>

      <Section
        title={
          wins.length === 1
            ? t("Overwrites {count} mod", { count: wins.length })
            : t("Overwrites {count} mods", { count: wins.length })
        }
        hint={t("The game uses this mod's files.")}
        tone="win"
        pairs={wins}
        otherOf={(pair) => byId.get(pair.loser)}
        onFocus={onFocus}
      />
      <Section
        title={
          loses.length === 1
            ? t("Overwritten by {count} mod", { count: loses.length })
            : t("Overwritten by {count} mods", { count: loses.length })
        }
        hint={t("The game uses the other mod's files.")}
        tone="lose"
        pairs={loses}
        otherOf={(pair) => byId.get(pair.winner)}
        onFocus={onFocus}
        actions={(other) => (
          <>
            {policy !== "disable" && (
              <Button
                variant="secondary"
                className="px-2.5 py-1 text-xs"
                disabled={reorder.isPending}
                onClick={() => makeWin(other)}
              >
                <Trophy className="size-3.5" />
                {t("Make this mod win")}
              </Button>
            )}
            {other.enabled && (
              <Button
                variant="ghost"
                className="px-2.5 py-1 text-xs"
                onClick={() => setEnabled.mutate({ ids: [other.id], enabled: false })}
              >
                <PowerOff className="size-3.5" />
                {t("Disable {name}", { name: other.name })}
              </Button>
            )}
          </>
        )}
      />
    </div>
  );
}

interface SectionProps {
  title: string;
  hint: string;
  tone: "win" | "lose";
  pairs: ConflictPair[];
  otherOf: (pair: ConflictPair) => ModEntry | undefined;
  onFocus: (id: number) => void;
  actions?: (other: ModEntry) => ReactNode;
}

function Section({ title, hint, tone, pairs, otherOf, onFocus, actions }: SectionProps) {
  if (pairs.length === 0) return null;
  return (
    <section>
      <h3
        className={cn(
          "flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wider",
          tone === "win" ? "text-success" : "text-warning",
        )}
      >
        {tone === "win" ? <ArrowUp className="size-3.5" /> : <ArrowDown className="size-3.5" />}
        {title}
      </h3>
      <p className="mb-2 mt-0.5 text-xs text-muted">{hint}</p>
      <ul className="space-y-1.5">
        {pairs.map((pair) => {
          const other = otherOf(pair);
          if (!other) return null;
          return (
            <PairRow key={other.id} pair={pair} other={other} onFocus={onFocus} actions={actions} />
          );
        })}
      </ul>
    </section>
  );
}

function PairRow({
  pair,
  other,
  onFocus,
  actions,
}: {
  pair: ConflictPair;
  other: ModEntry;
  onFocus: (id: number) => void;
  actions?: (other: ModEntry) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <li className="rounded-ui border border-white/5 bg-black/20">
      <div className="flex items-center gap-2 px-2.5 py-2">
        <button
          aria-expanded={open}
          aria-label={open ? t("Hide files") : t("Show files")}
          onClick={() => setOpen(!open)}
          className="rounded-md p-0.5 text-muted hover:text-fg"
        >
          <ChevronRight className={cn("size-4 transition-transform", open && "rotate-90")} />
        </button>
        <button
          onClick={() => onFocus(other.id)}
          className="min-w-0 grow truncate text-left text-sm hover:underline"
        >
          {other.name}
        </button>
        {!pair.active && <span className="text-[11px] text-muted">{t("inactive")}</span>}
        <span className="shrink-0 text-xs tabular-nums text-muted">
          {pair.fileCount} {pair.fileCount === 1 ? t("file") : t("files")}
        </span>
      </div>
      {actions && <div className="flex flex-wrap gap-2 px-2.5 pb-2">{actions(other)}</div>}
      {open && (
        <ul className="max-h-56 overflow-y-auto border-t border-white/5 px-3 py-2 font-mono text-[11px] text-muted">
          {pair.files.map((file) => (
            <li key={file} className="break-all">
              {file}
            </li>
          ))}
          {pair.fileCount > pair.files.length && (
            <li className="pt-1 font-sans italic">
              {t("and")} {pair.fileCount - pair.files.length} {t("more")}
            </li>
          )}
        </ul>
      )}
    </li>
  );
}
