import { useCallback } from "react";

import type { DeployReport } from "@/bindings";
import { useToast } from "@/ui";
import { t, translateMessage } from "@/lib/i18n";

/** Turns a deploy report into toasts. Silent when everything went smoothly. */
export function useDeployNotifier() {
  const toast = useToast();
  return useCallback(
    (report: DeployReport) => {
      if (report.disabled.length > 0) {
        const names = report.disabled.slice(0, 3).join(", ");
        const more =
          report.disabled.length > 3
            ? ` ${t("and {value} more", { value: report.disabled.length - 3 })}`
            : "";
        toast.push(
          "warning",
          t("Disabled {names}{more}: they conflict with the mod you enabled.", { names, more }),
        );
      }
      if (report.skipped.length > 0) {
        const count = report.skipped.length;
        toast.push(
          "warning",
          count === 1
            ? t("{count} file was skipped: another one is already there.", { count })
            : t("{count} files were skipped: others are already there.", { count }),
        );
      }
      if (report.copied > 0) {
        toast.push(
          "info",
          t("{copied} files were copied instead of linked.", { copied: report.copied }),
        );
      }
    },
    [toast],
  );
}

/**
 * The text to show for a failed command. The backend already sends a plain
 * sentence; anything else (a JavaScript exception) gets a generic one so raw
 * system messages never reach the interface.
 */
export function errorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim()) return translateMessage(error);
  if (error instanceof Error) console.error(error);
  return t("Something went wrong. Try again.");
}
