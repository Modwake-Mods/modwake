import { keepPreviousData, useQuery } from "@tanstack/react-query";
import {
  ArrowDownWideNarrow,
  ChevronLeft,
  ChevronRight,
  Download,
  ExternalLink,
  GalleryVerticalEnd,
  HardDrive,
  Heart,
  History,
  ChevronDown,
  LayoutGrid,
  List,
  Package,
  Plug,
  RefreshCw,
  SlidersHorizontal,
  SquareStack,
  ThumbsUp,
  Upload,
} from "lucide-react";
import { useEffect, useState } from "react";
import { useLocation, useNavigate, useSearchParams } from "react-router-dom";

import type { CatalogProject, GameSummary } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { TileSizeButton } from "@/features/mods/TileSizeButton";
import { cn } from "@/lib/cn";
import { ipc } from "@/lib/ipc";
import { formatBytes, timeAgo } from "@/lib/format";
import { useLocalStorage } from "@/lib/useLocalStorage";
import {
  Button,
  EmptyState,
  Menu,
  MenuCheckboxItem,
  MenuItem,
  MenuLabel,
  SearchInput,
  Select,
  Spinner,
  toolButtonClass,
} from "@/ui";

import { SiteIcon } from "./SiteIcon";
import { ProjectView } from "./ProjectView";
import {
  compact,
  InstallButton,
  shortDate,
  titleCase,
  useCatalogState,
  usesLoaders,
  type CatalogState,
} from "./shared";
import { t, translateMessage } from "@/lib/i18n";

const PAGE_SIZE = 20;

function useDebounced<T>(value: T, delay: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(value), delay);
    return () => clearTimeout(timer);
  }, [value, delay]);
  return debounced;
}

type ExploreView = "list" | "grid" | "tiles" | "cards";

const VIEWS = [
  { mode: "list", label: t("List"), icon: List },
  { mode: "grid", label: t("Grid"), icon: LayoutGrid },
  { mode: "tiles", label: t("Tiles"), icon: SquareStack },
  { mode: "cards", label: t("Cards"), icon: GalleryVerticalEnd },
] as const satisfies readonly { mode: ExploreView; label: string; icon: unknown }[];

/** Filters kept per game between visits. */
interface Prefs {
  projectType: string | null;
  loader: string | null;
  gameVersion: string | null;
  /** `null`: the catalog's default order. */
  sort: string | null;
  /** Loader and version follow the instance in use until the user picks others. */
  followInstance?: boolean;
}

/** Saved as the type when the user wants them all. */
const ALL_TYPES = "all";

const DEFAULT_PREFS: Prefs = {
  projectType: null,
  loader: null,
  gameVersion: null,
  sort: null,
};

/** Browse and install mods from the online catalogs the game's plugin declares. */
export function ExplorePanel({ game }: { game: GameSummary }) {
  const [prefs, setPrefs] = useLocalStorage<Prefs>(`mw.explore.${game.id}`, DEFAULT_PREFS);
  // The view and the site are the same for every game. A game without the
  // chosen site shows its first one.
  const [savedView, setView] = useLocalStorage<ExploreView>("mw.explore.view", "grid");
  const [savedSite, setSite] = useLocalStorage<string | null>("mw.explore.provider", null);
  // An open project names its site in the address, so Back always finds it.
  const [params, setParams] = useSearchParams();
  const open = params.get("project");
  const wanted = (open && params.get("from")) || savedSite;
  // Asked again on every visit: the user may have just saved an API key.
  const {
    data: info,
    error: infoError,
    refetch,
    isFetching,
  } = useQuery({
    queryKey: ["catalogInfo", game.id, wanted],
    queryFn: () => ipc.catalogInfo(game.id, wanted),
    staleTime: 0,
  });
  const { data: emptySites = [] } = useQuery({
    queryKey: ["catalogEmptySites", game.id],
    queryFn: () => ipc.catalogEmptySites(game.id),
    enabled: (info?.providers.length ?? 0) > 1,
  });
  const provider = info?.id ?? null;
  const usable = info !== undefined && !info.needsKey && info.error === null;
  const { data: gameVersions = [] } = useQuery({
    queryKey: ["catalogGameVersions", game.id, provider],
    queryFn: () => ipc.catalogGameVersions(game.id, provider),
    staleTime: 60 * 60 * 1000,
    enabled: info?.gameVersions === true,
  });

  const [tileSize, setTileSize] = useLocalStorage<number>("mw.explore.tileSize", 128);
  const currentView = VIEWS.find((entry) => entry.mode === savedView) ?? VIEWS[1];
  const view = currentView.mode;
  const [query, setQuery] = useState("");
  const [categories, setCategories] = useState<string[]>([]);
  const [page, setPage] = useState(0);
  // The open project lives in the address: each one is a step of history,
  // so Back goes from a project to the results, and between projects.
  const location = useLocation();
  const navigate = useNavigate();
  const setOpen = (id: string) =>
    setParams(
      (previous) => {
        const updated = new URLSearchParams(previous);
        updated.set("project", id);
        if (provider) updated.set("from", provider);
        updated.delete("view");
        return updated;
      },
      { state: { explore: true } },
    );
  const closeProject = () => {
    if ((location.state as { explore?: boolean } | null)?.explore) {
      navigate(-1);
      return;
    }
    setParams(
      (previous) => {
        const updated = new URLSearchParams(previous);
        updated.delete("project");
        updated.delete("from");
        updated.delete("view");
        return updated;
      },
      { replace: true },
    );
  };
  const search = useDebounced(query.trim(), 350);

  const types = info?.projectTypes ?? [];
  // Every type at once, for sites with several.
  const everyType = types.length > 1 && prefs.projectType === ALL_TYPES;
  const type = everyType
    ? null
    : types.some((option) => option.id === prefs.projectType)
      ? prefs.projectType
      : (types[0]?.id ?? null);
  // Loaders only filter mods: packs and shaders work with any of them.
  const usesLoader = (info?.loaders.length ?? 0) > 0 && usesLoaders(type);
  const sorts = info?.sorts ?? [];
  // A saved order the catalog does not offer falls back to its default.
  const sort = sorts.some((option) => option.id === prefs.sort) ? prefs.sort : null;
  // Mods for the instance in use: its loader and game version, unless the
  // user picked others.
  const instance = game.instance;
  const follow = prefs.followInstance !== false && instance !== null;
  const instanceLoader =
    instance?.loader && info?.loaders.includes(instance.loader) ? instance.loader : null;
  const chosenLoader = follow && instanceLoader ? instanceLoader : prefs.loader;
  const gameVersion = follow && instance?.version ? instance.version : prefs.gameVersion;
  const loader = usesLoader ? chosenLoader : null;
  // With every type listed nothing is filtered by loader, but installing a mod
  // still picks the file for the right one.
  const filters = { loader: everyType ? chosenLoader : loader, gameVersion };
  const catalog = useCatalogState(game.id, provider, filters);

  const { data: categoryList = [] } = useQuery({
    queryKey: ["catalogCategories", game.id, provider, type],
    queryFn: () => ipc.catalogCategories(game.id, provider, type ?? ""),
    enabled: type !== null && usable,
    staleTime: Infinity,
  });

  const results = useQuery({
    queryKey: [
      "catalog",
      game.id,
      provider,
      search,
      type,
      loader,
      gameVersion,
      categories,
      sort,
      page,
    ],
    queryFn: () =>
      ipc.catalogSearch(
        game.id,
        provider,
        search,
        { projectType: type, loader, gameVersion, categories, sort },
        page * PAGE_SIZE,
        PAGE_SIZE,
      ),
    enabled: usable && !open,
    // The results of another site are not a preview of this one's.
    placeholderData: (previous, query) =>
      query?.queryKey[2] === provider ? keepPreviousData(previous) : undefined,
    // Asking again at once is the wrong answer to "too many requests".
    retry: provider !== "nexus",
  });

  const change = (patch: Partial<Prefs>) => {
    // Picking a loader or version by hand stops following the instance.
    const manual = "loader" in patch || "gameVersion" in patch;
    setPrefs({
      ...prefs,
      ...(manual && follow ? { loader: chosenLoader, gameVersion } : {}),
      ...patch,
      ...(manual ? { followInstance: false } : {}),
    });
    setPage(0);
  };

  if (infoError)
    return <EmptyState title={t("Explore is not available")} hint={errorMessage(infoError)} />;
  if (!info) return <Spinner />;

  const sites = info.providers.filter(
    (site) => site.id === info.id || !emptySites.includes(site.id),
  );
  const switcher = sites.length > 1 && (
    <div className="w-fit shrink-0" title={info.provider}>
      <Select
        className="min-w-0 gap-1.5"
        value={
          <>
            <SiteIcon
              site={info.providers.find((option) => option.id === info.id) ?? NO_SITE}
              className="h-5 min-w-5 max-w-12"
            />
            <span className="sr-only">{info.provider}</span>
          </>
        }
      >
        {sites.map((option) => (
          <MenuItem
            key={option.id}
            icon={<SiteIcon site={option} className="h-4 w-5" />}
            active={option.id === info.id}
            onSelect={() => {
              setSite(option.id);
              setPrefs({ ...prefs, projectType: null, sort: null });
              setCategories([]);
              setPage(0);
            }}
          >
            {option.name}
          </MenuItem>
        ))}
      </Select>
    </div>
  );
  if (info.needsKey) {
    return (
      <div>
        {switcher}
        <ConnectSite name={info.provider} website={info.website} />
      </div>
    );
  }
  if (info.error) {
    return (
      <div>
        {switcher}
        <EmptyState
          title={t("{name} is not available", { name: info.provider })}
          hint={errorMessage(info.error)}
          action={
            <div className="flex gap-2">
              <Button variant="secondary" onClick={() => void refetch()} disabled={isFetching}>
                <RefreshCw className={cn("size-4", isFetching && "animate-spin")} />
                {t("Try again")}
              </Button>
              {info.website && <OpenSite name={info.provider} website={info.website} />}
            </div>
          }
        />
      </div>
    );
  }
  if (open) {
    return (
      <ProjectView
        game={game}
        provider={info.id}
        projectId={open}
        filters={filters}
        catalog={catalog}
        onBack={closeProject}
      />
    );
  }

  const total = results.data?.total ?? 0;
  const pages = Math.max(1, Math.ceil(total / PAGE_SIZE));
  // Without a chosen order the catalog uses its search order while there is
  // text, else its first order.
  const shownSort = sort ?? (search && info.searchSort ? info.searchSort : (sorts[0]?.id ?? null));
  const sortLabel = translateMessage(
    sorts.find((option) => option.id === shownSort)?.name ?? "Default",
  );
  const headers = [...new Set(categoryList.map((category) => category.header))];
  const labelOf = (name: string) =>
    categoryList.find((category) => category.name === name)?.label ?? titleCase(name);

  return (
    <div>
      <div className="flex items-center gap-2">
        {switcher}
        <SearchInput
          className="min-w-0 grow basis-72"
          placeholder={t("Search {provider}", { provider: info.provider })}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setPage(0);
          }}
        />
        {types.length > 1 && (
          <div className="w-40 shrink-0">
            <Select
              value={translateMessage(types.find((option) => option.id === type)?.name ?? "All")}
              className="min-w-0"
            >
              <MenuItem
                active={everyType}
                onSelect={() => {
                  change({ projectType: ALL_TYPES });
                  setCategories([]);
                }}
              >
                {t("All")}
              </MenuItem>
              {types.map((option) => (
                <MenuItem
                  key={option.id}
                  active={option.id === type}
                  onSelect={() => {
                    change({ projectType: option.id });
                    setCategories([]);
                  }}
                >
                  {translateMessage(option.name)}
                </MenuItem>
              ))}
            </Select>
          </div>
        )}
        {usesLoader && info.loaders.length > 0 && (
          <div className="w-36 shrink-0">
            <Select value={loader ? titleCase(loader) : t("Any loader")} className="min-w-0">
              {instance && instanceLoader && (
                <MenuItem
                  active={follow}
                  onSelect={() => setPrefs({ ...prefs, followInstance: true })}
                >
                  {t("Match {name}", { name: instance.name })}
                </MenuItem>
              )}
              <MenuItem
                active={!follow && loader === null}
                onSelect={() => change({ loader: null })}
              >
                {t("Any loader")}
              </MenuItem>
              {info.loaders.map((option) => (
                <MenuItem
                  key={option}
                  active={!follow && option === loader}
                  onSelect={() => change({ loader: option })}
                >
                  {titleCase(option)}
                </MenuItem>
              ))}
            </Select>
          </div>
        )}
        {info.gameVersions && gameVersions.length > 0 && (
          <div className="w-36 shrink-0">
            <Select value={gameVersion ?? t("Any version")} className="min-w-0">
              {instance?.version && (
                <MenuItem
                  active={follow}
                  onSelect={() => setPrefs({ ...prefs, followInstance: true })}
                >
                  {t("Match {name}", { name: instance.name })}
                </MenuItem>
              )}
              <MenuItem
                active={!follow && gameVersion === null}
                onSelect={() => change({ gameVersion: null })}
              >
                {t("Any version")}
              </MenuItem>
              {gameVersions.slice(0, 60).map((option) => (
                <MenuItem
                  key={option}
                  active={!follow && option === gameVersion}
                  onSelect={() => change({ gameVersion: option })}
                >
                  {option}
                </MenuItem>
              ))}
            </Select>
          </div>
        )}
        {categoryList.length > 0 && (
          <Menu
            align="start"
            trigger={
              <button className="mw-tool-btn flex h-9 shrink-0 items-center gap-1.5 rounded-ui border border-line bg-white/[0.04] px-3 text-sm text-muted transition-colors hover:bg-white/[0.07] hover:text-fg">
                <SlidersHorizontal className="size-4" />
                {t("Categories")}
                {categories.length > 0 && ` (${categories.length})`}
              </button>
            }
          >
            {headers.map((header) => (
              <div key={header}>
                <MenuLabel>{titleCase(header)}</MenuLabel>
                {categoryList
                  .filter((category) => category.header === header)
                  .map((category) => (
                    <MenuCheckboxItem
                      key={category.name}
                      checked={categories.includes(category.name)}
                      onChange={(checked) => {
                        setCategories(
                          checked
                            ? [...categories, category.name]
                            : categories.filter((name) => name !== category.name),
                        );
                        setPage(0);
                      }}
                    >
                      {category.label}
                    </MenuCheckboxItem>
                  ))}
              </div>
            ))}
          </Menu>
        )}
      </div>

      <div className="mt-3 flex min-h-8 flex-wrap items-center gap-2">
        {categories.map((name) => (
          <button
            key={name}
            onClick={() => setCategories(categories.filter((entry) => entry !== name))}
            className="rounded-md bg-accent/15 px-2 py-0.5 text-xs text-accent-soft hover:bg-accent/25"
          >
            {labelOf(name)} ×
          </button>
        ))}
        <span className="grow" />
        <span className="text-xs text-muted">
          {results.data && t("{value} results", { value: compact(total) })}
        </span>
        {sorts.length > 0 && (
          <Menu
            align="end"
            trigger={
              <button
                aria-label={t("Sort: {sortLabel}", { sortLabel })}
                className={toolButtonClass}
              >
                <ArrowDownWideNarrow className="size-4" />
              </button>
            }
          >
            <MenuLabel>{t("Sort by")}</MenuLabel>
            {sorts.map((option) => (
              <MenuItem
                key={option.id}
                active={option.id === shownSort}
                onSelect={() => change({ sort: option.id })}
              >
                {translateMessage(option.name)}
              </MenuItem>
            ))}
          </Menu>
        )}
        {view === "tiles" && (
          <TileSizeButton value={tileSize} onChange={setTileSize} className={toolButtonClass} />
        )}
        <Menu
          align="end"
          trigger={
            <button
              aria-label={t("View: {label}", { label: currentView.label })}
              className={cn(toolButtonClass, "text-fg")}
            >
              <currentView.icon className="size-4" />
              <ChevronDown className="size-3.5 text-muted" />
            </button>
          }
        >
          <MenuLabel>{t("View")}</MenuLabel>
          {VIEWS.map(({ mode, label, icon: ViewIcon }) => (
            <MenuItem
              key={mode}
              icon={<ViewIcon className="size-4" />}
              active={view === mode}
              onSelect={() => setView(mode)}
            >
              {label}
            </MenuItem>
          ))}
        </Menu>
      </div>

      {results.error ? (
        <EmptyState title={t("Could not load the catalog")} hint={errorMessage(results.error)} />
      ) : !results.data ? (
        <Spinner />
      ) : results.data.projects.length === 0 ? (
        <EmptyState title={t("Nothing found")} hint={t("Try other words or remove a filter.")} />
      ) : (
        <>
          <ul
            className={cn(
              "mt-4 transition-opacity",
              view === "grid"
                ? "grid grid-cols-[repeat(auto-fill,minmax(22rem,1fr))] gap-2"
                : view === "tiles"
                  ? "grid gap-3"
                  : view === "cards"
                    ? "grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-4"
                    : "space-y-1.5",
              results.isPlaceholderData && "opacity-60",
            )}
            style={
              view === "tiles"
                ? { gridTemplateColumns: `repeat(auto-fill, minmax(${tileSize + 16}px, 1fr))` }
                : undefined
            }
          >
            {results.data.projects.map((project) =>
              view === "tiles" ? (
                <ProjectTile
                  key={project.id}
                  project={project}
                  catalog={catalog}
                  onOpen={() => setOpen(project.id)}
                  instances={game.usesInstances}
                  modpackTarget={game.modpackTarget}
                />
              ) : view === "cards" ? (
                <ProjectBigCard
                  key={project.id}
                  project={project}
                  catalog={catalog}
                  onOpen={() => setOpen(project.id)}
                  instances={game.usesInstances}
                  modpackTarget={game.modpackTarget}
                />
              ) : view === "grid" ? (
                <ProjectCard
                  key={project.id}
                  project={project}
                  catalog={catalog}
                  onOpen={() => setOpen(project.id)}
                  instances={game.usesInstances}
                  modpackTarget={game.modpackTarget}
                />
              ) : (
                <ProjectRow
                  key={project.id}
                  project={project}
                  catalog={catalog}
                  onOpen={() => setOpen(project.id)}
                  instances={game.usesInstances}
                  modpackTarget={game.modpackTarget}
                />
              ),
            )}
          </ul>
          <div className="mt-4 flex items-center justify-center gap-3 text-sm">
            <button
              disabled={page === 0}
              onClick={() => setPage(page - 1)}
              className="flex items-center gap-1 rounded-ui px-3 py-1.5 text-muted hover:bg-white/5 hover:text-fg disabled:opacity-40"
            >
              <ChevronLeft className="size-4" />
              {t("Previous")}
            </button>
            <span className="tabular-nums text-muted">
              {t("Page")} {page + 1} {t("of {pages}", { pages })}
            </span>
            <button
              disabled={page + 1 >= pages}
              onClick={() => setPage(page + 1)}
              className="flex items-center gap-1 rounded-ui px-3 py-1.5 text-muted hover:bg-white/5 hover:text-fg disabled:opacity-40"
            >
              {t("Next")}
              <ChevronRight className="size-4" />
            </button>
          </div>
        </>
      )}
    </div>
  );
}

const NO_SITE = { id: "", name: "", icon: null };

function OpenSite({ name, website }: { name: string; website: string }) {
  return (
    <Button variant="secondary" onClick={() => void ipc.openUrl(website)}>
      <ExternalLink className="size-4" />
      {t("Explore mods on {name}", { name })}
    </Button>
  );
}

/** Shown when a site needs an API key before Modwake can browse it. */
function ConnectSite({ name, website }: { name: string; website: string | null }) {
  const navigate = useNavigate();
  return (
    <EmptyState
      title={t("Connect {name}", { name })}
      hint={t("Add your {name} API key to browse its mods here.", { name })}
      action={
        <div className="flex flex-col items-center gap-3">
          <Button onClick={() => navigate("/settings/integrations")}>
            <Plug className="size-4" />
            {t("Open Integrations")}
          </Button>
          {website && (
            <>
              <span className="text-xs text-muted">{t("Or also")}</span>
              <OpenSite name={name} website={website} />
            </>
          )}
        </div>
      }
    />
  );
}

function Icon({ project, className }: { project: CatalogProject; className: string }) {
  return project.icon ? (
    <img
      src={project.icon}
      alt=""
      loading="lazy"
      className={cn("shrink-0 rounded-lg object-cover", className)}
    />
  ) : (
    <div
      className={cn(
        "flex shrink-0 items-center justify-center rounded-lg bg-black/30 text-muted",
        className,
      )}
    >
      <Package className="size-6" />
    </div>
  );
}

interface ItemProps {
  project: CatalogProject;
  catalog: CatalogState;
  onOpen: () => void;
  instances: boolean;
  modpackTarget: "ask" | "new" | "current";
}

/** Clicks on the item open the project; clicks on its buttons do not. */
function openUnlessButton(onOpen: () => void) {
  return (event: React.MouseEvent) => {
    if ((event.target as HTMLElement).closest("button, [role=menu]")) return;
    onOpen();
  };
}

function ProjectCard({ project, catalog, onOpen, instances, modpackTarget }: ItemProps) {
  return (
    <li
      onClick={openUnlessButton(onOpen)}
      className="flex cursor-pointer gap-3 rounded-ui border border-white/5 bg-black/20 p-3 transition-colors hover:bg-black/30"
    >
      <Icon project={project} className="size-14" />
      <div className="flex min-w-0 grow flex-col">
        <p className="truncate text-sm font-medium">{project.title}</p>
        <p className="truncate text-xs text-muted">
          {t("by {author} · {value} downloads", {
            author: project.author,
            value: compact(project.downloads),
          })}
        </p>
        <p className="mt-1 line-clamp-2 text-xs text-fg/75">{project.description}</p>
        <div className="mt-auto flex items-end justify-between gap-2 pt-2">
          <div className="flex min-w-0 flex-wrap gap-1">
            {project.categories.slice(0, 3).map((category) => (
              <span
                key={category}
                className="rounded-md bg-white/5 px-1.5 py-0.5 text-[10px] text-muted"
              >
                {titleCase(category)}
              </span>
            ))}
          </div>
          <InstallButton
            catalog={catalog}
            projectId={project.id}
            title={project.title}
            projectType={project.projectType}
            instances={instances}
            modpackTarget={modpackTarget}
          />
        </div>
      </div>
    </li>
  );
}

/** A tall card: the project's wide picture, who made it, when and what it does. */
function ProjectBigCard({ project, catalog, onOpen, instances, modpackTarget }: ItemProps) {
  const picture = project.image ?? project.icon;
  const updated = timeAgo(project.updated);
  const created = shortDate(project.created);
  return (
    <li
      onClick={openUnlessButton(onOpen)}
      className="flex min-w-0 cursor-pointer flex-col overflow-hidden rounded-xl border border-white/5 bg-black/20 transition-colors hover:border-white/10 hover:bg-black/30"
    >
      <div className="relative aspect-video overflow-hidden bg-black/40">
        {picture ? (
          <>
            {/* Square pictures sit on a blurred copy instead of being cropped. */}
            {!project.image && (
              <img
                src={picture}
                alt=""
                aria-hidden
                className="absolute inset-0 size-full scale-125 object-cover opacity-50 blur-xl"
              />
            )}
            <img
              src={picture}
              alt=""
              loading="lazy"
              className={cn(
                "relative size-full",
                project.image ? "object-cover" : "object-contain p-4",
              )}
            />
          </>
        ) : (
          <div className="flex size-full items-center justify-center text-muted">
            <Package className="size-10" />
          </div>
        )}
      </div>
      <div className="flex min-w-0 grow flex-col px-4 pt-3.5">
        <p className="truncate text-[15px] font-semibold" title={project.title}>
          {project.title}
        </p>
        <p className="mt-1 flex min-w-0 items-center gap-2 text-xs text-fg/80">
          {project.avatar && (
            <img src={project.avatar} alt="" className="size-4 shrink-0 rounded-full" />
          )}
          <span className="truncate">{project.author}</span>
        </p>
        {project.categories.length > 0 && (
          <p className="mt-2.5 truncate border-t border-line pt-2.5 text-xs text-fg/80">
            {project.categories.slice(0, 3).map(titleCase).join(" · ")}
          </p>
        )}
        {(updated || created) && (
          <p className="mt-2.5 flex items-center gap-4 border-t border-line pt-2.5 text-xs text-muted">
            {updated && (
              <span className="flex min-w-0 items-center gap-1.5" title={t("Updated")}>
                <History className="size-3.5 shrink-0" />
                <span className="truncate">{updated}</span>
              </span>
            )}
            {created && (
              <span className="flex shrink-0 items-center gap-1.5" title={t("Published")}>
                <Upload className="size-3.5" />
                {created}
              </span>
            )}
          </p>
        )}
        <p className="my-2.5 line-clamp-4 border-t border-line pt-2.5 text-xs leading-relaxed text-muted">
          {project.description}
        </p>
      </div>
      <div className="@container space-y-2.5 bg-white/[0.04] px-4 py-3">
        <div className="flex items-center justify-between gap-3 text-xs text-fg/80">
          <span className="flex items-center gap-1">
            <ThumbsUp className="size-3.5" />
            {compact(project.follows)}
          </span>
          <span className="flex items-center gap-1">
            <Download className="size-3.5" />
            {compact(project.downloads)}
          </span>
          {project.size !== null && (
            <span className="flex min-w-0 items-center gap-1">
              <HardDrive className="size-3.5 shrink-0" />
              <span className="truncate">{formatBytes(project.size)}</span>
            </span>
          )}
        </div>
        <InstallButton
          fill
          catalog={catalog}
          projectId={project.id}
          title={project.title}
          projectType={project.projectType}
          instances={instances}
          modpackTarget={modpackTarget}
        />
      </div>
    </li>
  );
}

/** A square tile where the project's picture is the main thing. */
function ProjectTile({ project, catalog, onOpen, instances, modpackTarget }: ItemProps) {
  return (
    <li
      onClick={openUnlessButton(onOpen)}
      title={project.title}
      className="group/tile flex min-w-0 cursor-pointer flex-col gap-2 rounded-lg border border-white/5 bg-black/20 p-2 transition-colors hover:bg-black/30"
    >
      <div className="relative">
        <Icon project={project} className="aspect-square w-full" />
        <span className="absolute bottom-1.5 left-1.5 flex items-center gap-1 rounded-md bg-black/70 px-1.5 py-0.5 text-[10px] text-fg/90 backdrop-blur">
          <Download className="size-3" />
          {compact(project.downloads)}
        </span>
      </div>
      <div className="min-w-0 px-0.5">
        <p className="truncate text-[13px] font-medium">{project.title}</p>
        <p className="truncate text-[11px] text-muted">
          {t("by {author}", { author: project.author })}
        </p>
      </div>
      <div className="@container mt-auto w-full min-w-0">
        <InstallButton
          fill
          catalog={catalog}
          projectId={project.id}
          title={project.title}
          projectType={project.projectType}
          instances={instances}
          modpackTarget={modpackTarget}
        />
      </div>
    </li>
  );
}

function ProjectRow({ project, catalog, onOpen, instances, modpackTarget }: ItemProps) {
  return (
    <li
      onClick={openUnlessButton(onOpen)}
      className="flex cursor-pointer items-center gap-3 rounded-ui border border-white/5 bg-black/20 px-3 py-2 transition-colors hover:bg-black/30"
    >
      <Icon project={project} className="size-10" />
      <div className="min-w-0 grow">
        <p className="truncate text-sm">
          <span className="font-medium">{project.title}</span>
          <span className="text-muted"> {t("by {author}", { author: project.author })}</span>
        </p>
        <p className="truncate text-xs text-muted">{project.description}</p>
      </div>
      <span className="hidden w-20 shrink-0 items-center gap-1 text-xs text-muted md:flex">
        <Download className="size-3.5" />
        {compact(project.downloads)}
      </span>
      <span className="hidden w-16 shrink-0 items-center gap-1 text-xs text-muted md:flex">
        <Heart className="size-3.5" />
        {compact(project.follows)}
      </span>
      <span className="hidden w-24 shrink-0 text-xs text-muted lg:block">
        {shortDate(project.updated)}
      </span>
      {/* One width for Install, Installed and Update, so the columns line up. */}
      <div className="flex w-40 shrink-0 justify-end">
        <InstallButton
          catalog={catalog}
          projectId={project.id}
          title={project.title}
          projectType={project.projectType}
          instances={instances}
          modpackTarget={modpackTarget}
        />
      </div>
    </li>
  );
}
