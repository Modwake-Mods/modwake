import { Layers, Loader2 } from "lucide-react";
import { Link } from "react-router-dom";

import { useShownDeployQueue } from "@/lib/events";
import { EmptyState } from "@/ui";
import { t } from "@/lib/i18n";

/** Deployments waiting or running. Shown in the sidebar only while there are some. */
export function QueuePage() {
  const jobs = useShownDeployQueue();
  return (
    <section className="animate-fade-in p-7">
      <h1 className="mw-section-title">{t("Deploy queue")}</h1>
      <p className="mt-1 max-w-xl text-xs text-muted">{t("Games are deployed one at a time.")}</p>
      {jobs.length === 0 ? (
        <EmptyState title={t("Nothing to deploy")} hint={t("Every game is up to date.")} />
      ) : (
        <ul className="mt-6 max-w-3xl space-y-2">
          {jobs.map((job) => {
            const percent = job.total > 0 ? Math.min(100, (job.done / job.total) * 100) : 0;
            return (
              <li key={job.gameId} className="rounded-ui border border-white/5 bg-black/20 p-4">
                <div className="flex items-center gap-3">
                  {job.state === "running" ? (
                    <Loader2 className="size-5 shrink-0 animate-spin text-accent-soft" />
                  ) : (
                    <Layers className="size-5 shrink-0 text-muted" />
                  )}
                  <Link
                    to={`/game/${encodeURIComponent(job.gameId)}`}
                    className="min-w-0 grow truncate text-sm font-medium hover:text-accent-soft"
                  >
                    {job.gameName}
                  </Link>
                  <span className="text-xs tabular-nums text-muted">
                    {job.state === "running"
                      ? job.total > 0
                        ? t("{done} of {total} files", { done: job.done, total: job.total })
                        : t("Starting")
                      : t("Waiting")}
                  </span>
                </div>
                {job.state === "running" && (
                  <div className="mt-3 h-1 overflow-hidden rounded-full bg-white/10">
                    <div
                      className="h-full rounded-full bg-accent transition-[width]"
                      style={{ width: `${percent}%` }}
                    />
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
