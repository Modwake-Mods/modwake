import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeft,
  Check,
  Gamepad2,
  HardDrive,
  Loader2,
  Plus,
  RefreshCw,
  ScanSearch,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";

import type { RepoGame } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { useDownloads, downloadFinished } from "@/lib/events";
import { ipc } from "@/lib/ipc";
import { Button, EmptyState, SearchInput, Spinner, Tooltip, useToast } from "@/ui";

import { gamesKey } from "./hooks";
import { t } from "@/lib/i18n";

const PAGE = 24;

type Filter = "all" | "found" | "added";

/** Game plugins from the games repository: search, add, or find them on this computer. */
export function AddGamePage() {
  const navigate = useNavigate();
  const toast = useToast();
  const client = useQueryClient();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [scanned, setScanned] = useState(false);
  const [shown, setShown] = useState(PAGE);

  const {
    data: games,
    error,
    isFetching,
    refetch,
  } = useQuery({
    queryKey: ["repoGames", scanned],
    queryFn: () => ipc.repoGames(false, scanned),
    staleTime: 5 * 60 * 1000,
  });
  const { data: downloads = [] } = useDownloads();
  const adding = (game: RepoGame) =>
    downloads.some(
      (item) => item.kind === "game" && item.gameId === game.id && !downloadFinished(item.state),
    );

  const add = useMutation({
    mutationFn: (game: RepoGame) => ipc.repoInstall(game.id),
    onSuccess: (_, game) => toast.push("info", t("Adding {name}.", { name: game.name })),
    onError: (err) => toast.push("error", errorMessage(err)),
  });
  const scan = useMutation({
    mutationFn: ipc.repoScan,
    onSuccess: (added) => {
      setScanned(true);
      setFilter("found");
      toast.push(
        added.length > 0 ? "success" : "info",
        added.length > 0
          ? added.length === 1
            ? t("Found {count} new game.", { count: added.length })
            : t("Found {count} new games.", { count: added.length })
          : t("No new games found."),
      );
      void client.invalidateQueries({ queryKey: gamesKey });
    },
    onError: (err) => toast.push("error", errorMessage(err)),
  });
  const reload = useMutation({
    mutationFn: () => ipc.repoGames(true, scanned),
    onSuccess: (list) => client.setQueryData(["repoGames", scanned], list),
    onError: (err) => toast.push("error", errorMessage(err)),
  });

  const visible = useMemo(() => {
    const term = query.trim().toLowerCase();
    return (games ?? [])
      .filter(
        (game) => !term || `${game.name} ${game.publisher ?? ""}`.toLowerCase().includes(term),
      )
      .filter((game) =>
        filter === "found" ? game.found : filter === "added" ? game.installed !== null : true,
      );
  }, [games, query, filter]);

  // More cards load as the end of the list scrolls into view.
  const sentinel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const node = sentinel.current;
    if (!node) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setShown((count) => count + PAGE);
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, [visible.length]);

  const counts = {
    all: games?.length ?? 0,
    found: games?.filter((game) => game.found).length ?? 0,
    added: games?.filter((game) => game.installed !== null).length ?? 0,
  };

  return (
    <section className="animate-fade-in p-7">
      <button
        onClick={() => navigate("/")}
        className="mb-4 flex items-center gap-1.5 text-sm text-muted transition-colors hover:text-fg"
      >
        <ArrowLeft className="size-4" />
        {t("Games")}
      </button>
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="mw-section-title">{t("Add a game")}</h1>
          <p className="mt-1 max-w-xl text-sm text-muted">
            {t("Pick a game, or let Modwake find the ones you have installed.")}
          </p>
        </div>
        <Button onClick={() => scan.mutate()} disabled={scan.isPending}>
          {scan.isPending ? (
            <Loader2 className="size-4 animate-spin" />
          ) : (
            <ScanSearch className="size-4" />
          )}
          {scan.isPending ? t("Looking for games") : t("Find installed games")}
        </Button>
      </div>

      <div className="mb-6 mt-6 flex flex-wrap items-center gap-3">
        <div className="mw-segment flex gap-0.5 rounded-ui border border-line bg-white/[0.03] p-0.5">
          {(["all", "found", "added"] as const).map((id) => (
            <button
              key={id}
              aria-pressed={filter === id}
              onClick={() => {
                setFilter(id);
                setShown(PAGE);
                if (id === "found" && !scanned) setScanned(true);
              }}
              className={cn(
                "rounded-[calc(var(--mw-radius)-3px)] px-3 py-1.5 text-[13px] font-medium transition-colors",
                filter === id ? "bg-white/10 text-fg" : "text-muted hover:text-fg",
              )}
            >
              {id === "all" ? t("All") : id === "found" ? t("Installed") : t("Added")}
              {(id !== "found" || scanned) && (
                <span className="ml-1.5 text-xs text-muted">{counts[id]}</span>
              )}
            </button>
          ))}
        </div>
        <span className="grow" />
        <Tooltip label={t("Check the repository for new games")}>
          <button
            aria-label={t("Check the repository for new games")}
            onClick={() => reload.mutate()}
            disabled={reload.isPending}
            className="rounded-ui p-2 text-muted transition-colors hover:bg-white/5 hover:text-fg"
          >
            <RefreshCw className={cn("size-4", reload.isPending && "animate-spin")} />
          </button>
        </Tooltip>
        <SearchInput
          className="w-64"
          placeholder={t("Search games")}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setShown(PAGE);
          }}
        />
      </div>

      {error ? (
        <EmptyState
          title={t("Could not load the games repository")}
          hint={errorMessage(error)}
          action={
            <Button variant="secondary" onClick={() => void refetch()}>
              {t("Try again")}
            </Button>
          }
        />
      ) : !games ? (
        <Spinner />
      ) : visible.length === 0 ? (
        <EmptyState
          title={filter === "found" ? t("No installed games found") : t("No games match")}
          hint={
            filter === "found"
              ? t("Modwake looks in the stores chosen in Settings › Stores.")
              : t("Try another name.")
          }
        />
      ) : (
        <>
          <ul
            className={cn(
              "grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-5 transition-opacity",
              isFetching && "opacity-70",
            )}
          >
            {visible.slice(0, shown).map((game) => (
              <RepoCard
                key={game.id}
                game={game}
                busy={adding(game)}
                onAdd={() => add.mutate(game)}
                onOpen={() => navigate(`/game/${encodeURIComponent(game.id)}`)}
              />
            ))}
          </ul>
          {shown < visible.length && <div ref={sentinel} className="h-10" />}
        </>
      )}
    </section>
  );
}

function RepoCard({
  game,
  busy,
  onAdd,
  onOpen,
}: {
  game: RepoGame;
  busy: boolean;
  onAdd: () => void;
  onOpen: () => void;
}) {
  const update = game.installed !== null && game.installed !== game.version;
  return (
    <li className="group flex flex-col">
      <div className="thm-game-cover relative aspect-[2/3] overflow-hidden rounded-xl bg-white/[0.03] ring-1 ring-white/[0.08] transition group-hover:ring-accent/60">
        {game.cover ? (
          <img
            src={game.cover}
            alt=""
            loading="lazy"
            className="size-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
          />
        ) : (
          <div className="flex size-full items-center justify-center text-muted">
            <Gamepad2 className="size-10" />
          </div>
        )}
        <div className="absolute left-2 top-2 flex flex-col items-start gap-1">
          {game.found && (
            <span className="mw-badge flex items-center gap-1 rounded-md bg-black/75 px-1.5 py-0.5 text-[11px] font-medium text-success backdrop-blur">
              <HardDrive className="size-3" />
              {t("Installed")}
            </span>
          )}
          {game.installed !== null && (
            <span className="mw-badge flex items-center gap-1 rounded-md bg-black/75 px-1.5 py-0.5 text-[11px] font-medium text-accent-soft backdrop-blur">
              <Check className="size-3" />
              {t("Added")}
            </span>
          )}
        </div>
      </div>
      <div className="mt-2 flex items-start gap-2">
        <div className="min-w-0 grow">
          <p className="truncate text-sm font-medium">{game.name}</p>
          {game.publisher && <p className="truncate text-xs text-muted">{game.publisher}</p>}
        </div>
      </div>
      <div className="mt-2">
        {busy ? (
          <Button variant="secondary" disabled className="w-full" size="sm">
            <Loader2 className="size-3.5 animate-spin" />
            {t("Adding")}
          </Button>
        ) : game.installed === null ? (
          <Button className="w-full" size="sm" onClick={onAdd}>
            <Plus className="size-3.5" />
            {t("Add game")}
          </Button>
        ) : update ? (
          <Button className="w-full" size="sm" onClick={onAdd}>
            <RefreshCw className="size-3.5" />
            {t("Update to {version}", { version: game.version })}
          </Button>
        ) : (
          <Button variant="secondary" className="w-full" size="sm" onClick={onOpen}>
            {t("Open")}
          </Button>
        )}
      </div>
    </li>
  );
}
