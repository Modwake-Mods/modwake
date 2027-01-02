import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ChevronDown, Download, ExternalLink, Heart, Package, X } from "lucide-react";
import { useState } from "react";
import { useSearchParams } from "react-router-dom";

import type { CatalogDetail, CatalogVersion, GameSummary } from "@/bindings";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { formatBytes } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { Button, EmptyState, Markdown, Spinner, Tabs, Tooltip } from "@/ui";

import {
  compact,
  InstallButton,
  shortDate,
  titleCase,
  usesLoaders,
  type CatalogState,
  type FileFilters,
} from "./shared";
import { t } from "@/lib/i18n";

type TabId = "description" | "gallery" | "versions" | "details";

/** The page of one catalog project, inside the Explore tab. */
export function ProjectView({
  game,
  provider,
  projectId,
  filters,
  catalog,
  onBack,
}: {
  game: GameSummary;
  /** Id of the site the project is on. */
  provider: string;
  projectId: string;
  filters: FileFilters;
  catalog: CatalogState;
  onBack: () => void;
}) {
  // The project's tab lives in the address, so Back returns to it.
  const [params, setParams] = useSearchParams();
  const tab = (params.get("view") as TabId | null) ?? "description";
  const setTab = (next: TabId) =>
    setParams(
      (previous) => {
        const updated = new URLSearchParams(previous);
        if (next === "description") updated.delete("view");
        else updated.set("view", next);
        return updated;
      },
      { state: { explore: true } },
    );
  const { data, error } = useQuery({
    queryKey: ["catalogProject", game.id, provider, projectId],
    queryFn: () => ipc.catalogProject(game.id, provider, projectId),
    retry: false,
    staleTime: 10 * 60 * 1000,
  });

  const back = (
    <button
      onClick={onBack}
      className="mb-4 flex items-center gap-1.5 text-sm text-muted transition-colors hover:text-fg"
    >
      <ArrowLeft className="size-4" />
      {t("Back to results")}
    </button>
  );
  if (error) {
    return (
      <div>
        {back}
        <EmptyState title={t("Could not load this project")} hint={errorMessage(error)} />
      </div>
    );
  }
  if (!data) {
    return (
      <div>
        {back}
        <Spinner />
      </div>
    );
  }

  const { project } = data;
  const tabs = [
    { id: "description" as const, label: t("Description") },
    ...(data.gallery.length > 0
      ? [{ id: "gallery" as const, label: t("Gallery"), badge: data.gallery.length }]
      : []),
    { id: "versions" as const, label: t("Versions") },
    { id: "details" as const, label: t("Details") },
  ];

  return (
    <div className="animate-fade-in">
      {back}
      <div className="flex items-start gap-5">
        {project.icon ? (
          <img src={project.icon} alt="" className="size-24 shrink-0 rounded-xl object-cover" />
        ) : (
          <div className="flex size-24 shrink-0 items-center justify-center rounded-xl bg-black/30 text-muted">
            <Package className="size-10" />
          </div>
        )}
        <div className="min-w-0 grow">
          <h2 className="text-2xl font-semibold">{project.title}</h2>
          <p className="mt-1 text-sm text-fg/80">{project.description}</p>
          <p className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted">
            <span>
              {t("by")} {project.author || "unknown"}
            </span>
            <span className="flex items-center gap-1">
              <Download className="size-3.5" />
              {compact(project.downloads)}
            </span>
            <span className="flex items-center gap-1">
              <Heart className="size-3.5" />
              {compact(project.follows)}
            </span>
            {project.updated && (
              <span>{t("Updated {value}", { value: shortDate(project.updated) })}</span>
            )}
          </p>
          <div className="mt-2 flex flex-wrap gap-1">
            {project.categories.map((category) => (
              <span
                key={category}
                className="rounded-md bg-white/5 px-1.5 py-0.5 text-[11px] text-muted"
              >
                {titleCase(category)}
              </span>
            ))}
          </div>
        </div>
        <div className="flex shrink-0 flex-col items-end gap-2">
          <InstallButton
            catalog={catalog}
            projectId={project.id}
            title={project.title}
            size="md"
            projectType={project.projectType}
            instances={game.usesInstances}
            modpackTarget={game.modpackTarget}
          />
          <Button
            variant="ghost"
            className="px-2 py-1 text-xs"
            onClick={() => void ipc.openUrl(project.url)}
          >
            <ExternalLink className="size-3.5" />
            {t("Open on the website")}
          </Button>
        </div>
      </div>

      <Tabs tabs={tabs} value={tab} onChange={setTab} className="mt-5" />
      <div className="pt-5">
        {tab === "description" && <Markdown>{data.body || project.description}</Markdown>}
        {tab === "gallery" && <Gallery detail={data} />}
        {tab === "versions" && (
          <Versions
            game={game}
            provider={provider}
            detail={data}
            filters={filters}
            catalog={catalog}
          />
        )}
        {tab === "details" && <Details detail={data} />}
      </div>
    </div>
  );
}

function Gallery({ detail }: { detail: CatalogDetail }) {
  const [open, setOpen] = useState<number | null>(null);
  const current = open === null ? undefined : detail.gallery[open];
  return (
    <>
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(16rem,1fr))] gap-3">
        {detail.gallery.map((image, index) => (
          <li key={image.url}>
            <button
              onClick={() => setOpen(index)}
              className="block w-full overflow-hidden rounded-ui bg-black/30 text-left"
            >
              <img
                src={image.url}
                alt={image.title ?? ""}
                loading="lazy"
                className="aspect-video w-full object-cover transition-transform hover:scale-105"
              />
            </button>
            {image.title && <p className="mt-1 truncate text-xs text-muted">{image.title}</p>}
          </li>
        ))}
      </ul>
      {current && (
        <div
          role="dialog"
          aria-label={current.title ?? t("Image")}
          className="fixed inset-0 z-[150] flex animate-fade-in flex-col items-center justify-center gap-3 bg-black/85 p-10"
          onClick={() => setOpen(null)}
        >
          <button
            aria-label={t("Close")}
            className="absolute right-5 top-5 rounded-md p-1 text-muted hover:text-fg"
          >
            <X className="size-5" />
          </button>
          <img
            src={current.url}
            alt={current.title ?? ""}
            className="max-h-[85%] max-w-full rounded-ui object-contain"
          />
          {current.title && <p className="text-sm">{current.title}</p>}
          {current.description && (
            <p className="max-w-2xl text-center text-xs text-muted">{current.description}</p>
          )}
        </div>
      )}
    </>
  );
}

function Versions({
  game,
  provider,
  detail,
  filters,
  catalog,
}: {
  game: GameSummary;
  provider: string;
  detail: CatalogDetail;
  filters: FileFilters;
  catalog: CatalogState;
}) {
  const [all, setAll] = useState(false);
  const wantedLoader =
    detail.project.projectType && !usesLoaders(detail.project.projectType) ? null : filters.loader;
  const loader = all ? null : wantedLoader;
  const gameVersion = all ? null : filters.gameVersion;
  const { data: versions, error } = useQuery({
    queryKey: ["catalogVersions", game.id, provider, detail.project.id, loader, gameVersion],
    queryFn: () => ipc.catalogVersions(game.id, provider, detail.project.id, loader, gameVersion),
    retry: false,
    staleTime: 10 * 60 * 1000,
  });
  const installed = catalog.installed.get(detail.project.id);
  const filtered = !all && (wantedLoader !== null || filters.gameVersion !== null);

  return (
    <div>
      {filtered && (
        <p className="mb-3 flex items-center gap-3 text-xs text-muted">
          {t("Showing versions for {list}.", {
            list: [wantedLoader && titleCase(wantedLoader), filters.gameVersion]
              .filter(Boolean)
              .join(" "),
          })}
          <button className="text-accent-soft hover:underline" onClick={() => setAll(true)}>
            {t("Show all versions")}
          </button>
        </p>
      )}
      {error ? (
        <EmptyState title={t("Could not load the versions")} hint={errorMessage(error)} />
      ) : !versions ? (
        <Spinner />
      ) : versions.length === 0 ? (
        <EmptyState title={t("No versions match the filters")} />
      ) : (
        <ul className="space-y-1.5">
          {versions.map((version) => (
            <VersionRow
              key={version.id}
              version={version}
              current={installed?.origin?.versionId === version.id}
              onInstall={() =>
                catalog.download.mutate({
                  projectId: detail.project.id,
                  title: detail.project.title,
                  versionId: version.id,
                  replace: installed?.id ?? null,
                })
              }
              busy={catalog.busy(detail.project.title)}
            />
          ))}
        </ul>
      )}
    </div>
  );
}

const TYPE_TONE: Record<string, string> = {
  release: "bg-success/15 text-success",
  beta: "bg-warning/15 text-warning",
  alpha: "bg-danger/15 text-danger",
  // Kinds of file on Nexus Mods.
  main: "bg-success/15 text-success",
  update: "bg-accent/15 text-accent-soft",
};

function VersionRow({
  version,
  current,
  busy,
  onInstall,
}: {
  version: CatalogVersion;
  current: boolean;
  busy: boolean;
  onInstall: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <li
      className={cn(
        "rounded-ui border bg-black/20",
        current ? "border-success/40" : "border-white/5",
      )}
    >
      <div className="flex items-center gap-3 px-3 py-2">
        <button
          aria-label={open ? t("Hide changelog") : t("Show changelog")}
          onClick={() => setOpen(!open)}
          className="rounded-md p-0.5 text-muted hover:text-fg"
        >
          <ChevronDown className={cn("size-4 transition-transform", !open && "-rotate-90")} />
        </button>
        <span
          className={cn(
            "rounded-md px-1.5 py-0.5 text-[10px] font-medium uppercase",
            TYPE_TONE[version.versionType] ?? "bg-white/5 text-muted",
          )}
        >
          {version.versionType || "release"}
        </span>
        <div className="min-w-0 grow">
          <p className="truncate text-sm font-medium">{version.name || version.versionNumber}</p>
          <p className="truncate text-xs text-muted">
            {version.versionNumber}
            {version.loaders.length > 0 && ` · ${version.loaders.map(titleCase).join(", ")}`}
            {version.gameVersions.length > 0 && (
              <>
                {" · "}
                <Tooltip label={version.gameVersions.join(", ")}>
                  <span>
                    {version.gameVersions.length > 3
                      ? `${version.gameVersions[0]} … ${version.gameVersions[version.gameVersions.length - 1]}`
                      : version.gameVersions.join(", ")}
                  </span>
                </Tooltip>
              </>
            )}
          </p>
        </div>
        <span className="hidden shrink-0 text-xs text-muted sm:block">
          {shortDate(version.published)}
        </span>
        {version.size !== null && (
          <span className="w-16 shrink-0 text-right text-xs tabular-nums text-muted">
            {formatBytes(version.size)}
          </span>
        )}
        {current ? (
          <span className="w-24 shrink-0 text-right text-xs text-success">{t("Installed")}</span>
        ) : (
          <Button
            variant="secondary"
            disabled={busy}
            className="w-24 shrink-0 px-2 py-1 text-xs"
            onClick={onInstall}
          >
            <Download className="size-3.5" />
            {t("Install")}
          </Button>
        )}
      </div>
      {open && (
        <div className="border-t border-white/5 px-4 py-3">
          {version.changelog ? (
            <Markdown>{version.changelog}</Markdown>
          ) : (
            <p className="text-xs text-muted">{t("No changelog.")}</p>
          )}
        </div>
      )}
    </li>
  );
}

function Details({ detail }: { detail: CatalogDetail }) {
  const side = (value: string) => (value ? titleCase(value) : t("Unknown"));
  const versions = detail.project.gameVersions;
  return (
    <div className="grid gap-8 md:grid-cols-[minmax(0,1fr)_16rem]">
      <dl className="grid grid-cols-[9rem_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
        <dt className="text-muted">{t("License")}</dt>
        <dd>{detail.license ?? t("Not stated")}</dd>
        {detail.loaders.length > 0 && (
          <>
            <dt className="text-muted">{t("Loaders")}</dt>
            <dd>{detail.loaders.map(titleCase).join(", ")}</dd>
          </>
        )}
        {versions.length > 0 && (
          <>
            <dt className="text-muted">{t("Game versions")}</dt>
            <dd className="break-words">
              {t("{value} to {value2} ({count})", {
                value: versions[0],
                value2: versions[versions.length - 1],
                count: versions.length,
              })}
            </dd>
          </>
        )}
        {/* Only catalogs that say where a mod runs fill these. */}
        {(detail.clientSide || detail.serverSide) && (
          <>
            <dt className="text-muted">{t("Client")}</dt>
            <dd>{side(detail.clientSide)}</dd>
            <dt className="text-muted">{t("Server")}</dt>
            <dd>{side(detail.serverSide)}</dd>
          </>
        )}
        <dt className="text-muted">{t("Published")}</dt>
        <dd>{shortDate(detail.published)}</dd>
        <dt className="text-muted">{t("Updated")}</dt>
        <dd>{shortDate(detail.project.updated)}</dd>
      </dl>
      <div className="space-y-5">
        {detail.links.length > 0 && (
          <div>
            <h3 className="mb-2 text-[11px] font-medium uppercase tracking-wider text-accent-soft">
              {t("Links")}
            </h3>
            <ul className="space-y-1">
              {detail.links.map((link) => (
                <li key={link.url}>
                  <button
                    onClick={() => void ipc.openUrl(link.url)}
                    className="flex items-center gap-1.5 text-sm text-fg/85 hover:text-accent-soft"
                  >
                    <ExternalLink className="size-3.5" />
                    {link.label}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}
        {detail.members.length > 0 && (
          <div>
            <h3 className="mb-2 text-[11px] font-medium uppercase tracking-wider text-accent-soft">
              {t("Authors")}
            </h3>
            <ul className="space-y-2">
              {detail.members.map((member) => (
                <li key={member.name} className="flex items-center gap-2.5">
                  {member.avatar ? (
                    <img src={member.avatar} alt="" className="size-8 rounded-full" />
                  ) : (
                    <span className="size-8 rounded-full bg-white/10" />
                  )}
                  <span className="min-w-0">
                    <span className="block truncate text-sm">{member.name}</span>
                    <span className="block truncate text-xs text-muted">{member.role}</span>
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </div>
  );
}
