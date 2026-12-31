import { ArrowDownAZ, ArrowUpAZ, LayoutGrid, List, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";

import type { ViewMode } from "@/bindings";
import { useSettings, useUpdateSettings } from "@/features/settings/hooks";
import { cn } from "@/lib/cn";
import { Button, EmptyState, SearchInput, Spinner, Tooltip } from "@/ui";

import { GameCard } from "./GameCard";
import { useGames } from "./hooks";
import { t } from "@/lib/i18n";

type Sort = "asc" | "desc";

export function GamesPage() {
  const { data: games, isPending } = useGames();
  const { data: settings } = useSettings();
  const updateSettings = useUpdateSettings();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<Sort>("asc");
  const view: ViewMode = settings?.gamesView ?? "grid";
  const navigate = useNavigate();

  const visible = useMemo(() => {
    const term = query.trim().toLowerCase();
    const filtered = (games ?? []).filter((game) => game.name.toLowerCase().includes(term));
    filtered.sort((a, b) => a.name.localeCompare(b.name));
    return sort === "asc" ? filtered : filtered.reverse();
  }, [games, query, sort]);

  return (
    <section className="animate-fade-in px-8 py-7">
      <div className="flex items-center justify-between gap-4">
        <h1 className="mw-section-title">{t("Games")}</h1>
        <Button onClick={() => navigate("/add-game")}>
          <Plus className="size-4" />
          {t("Add game")}
        </Button>
      </div>

      <div className="mb-7 mt-6 flex items-center justify-between gap-3">
        <Tooltip label={sort === "asc" ? t("Sorted A to Z") : t("Sorted Z to A")}>
          <button
            onClick={() => setSort(sort === "asc" ? "desc" : "asc")}
            className="flex items-center gap-2 rounded-ui px-2 py-1.5 text-sm text-muted transition-colors hover:bg-white/5 hover:text-fg"
          >
            {sort === "asc" ? <ArrowDownAZ className="size-4" /> : <ArrowUpAZ className="size-4" />}
            {t("Name")}
          </button>
        </Tooltip>

        <div className="flex items-center gap-3">
          <ViewToggle value={view} onChange={(gamesView) => updateSettings.mutate({ gamesView })} />
          <SearchInput
            className="w-56"
            placeholder={t("Search games")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
      </div>

      {isPending ? (
        <Spinner />
      ) : visible.length === 0 ? (
        <EmptyState
          title={query ? t("No games match your search") : t("No games yet")}
          hint={query ? undefined : t("Add the games you play.")}
          action={
            !query && (
              <Button onClick={() => navigate("/add-game")}>
                <Plus className="size-4" />
                {t("Add game")}
              </Button>
            )
          }
        />
      ) : (
        <ul
          className={cn(
            view === "grid"
              ? "grid grid-cols-[repeat(auto-fill,minmax(168px,1fr))] gap-5"
              : "flex flex-col gap-1",
          )}
        >
          {visible.map((game, index) => (
            <li
              key={game.id}
              className="animate-rise"
              style={{
                animationDelay: `${Math.min(index, 12) * 25}ms`,
                animationFillMode: "backwards",
              }}
            >
              <GameCard game={game} layout={view} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ViewToggle({ value, onChange }: { value: ViewMode; onChange: (mode: ViewMode) => void }) {
  const options = [
    { mode: "grid", label: t("Grid view"), icon: LayoutGrid },
    { mode: "list", label: t("List view"), icon: List },
  ] as const;

  return (
    <div className="mw-segment flex gap-0.5 rounded-ui border border-line bg-white/[0.03] p-0.5">
      {options.map(({ mode, label, icon: Icon }) => (
        <Tooltip key={mode} label={label}>
          <button
            aria-label={label}
            aria-pressed={value === mode}
            onClick={() => onChange(mode)}
            className={cn(
              "rounded-[calc(var(--mw-radius)-3px)] p-1.5 transition-colors",
              value === mode ? "bg-white/10 text-fg" : "text-muted hover:text-fg",
            )}
          >
            <Icon className="size-4" />
          </button>
        </Tooltip>
      ))}
    </div>
  );
}
