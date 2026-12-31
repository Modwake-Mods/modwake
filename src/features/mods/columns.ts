import type { ModEntry } from "@/bindings";
import { formatBytes } from "@/lib/format";
import { t } from "@/lib/i18n";

export type ColumnId = "version" | "author" | "size" | "folder" | "description";

export interface ColumnDef {
  id: ColumnId;
  label: string;
  /**
   * Tailwind width classes, shared by the header and every row. They also
   * hide the column when the list is too narrow for it (container queries
   * on the list), so the name always keeps room.
   */
  width: string;
  align?: "right";
  value: (mod: ModEntry) => string;
}

export const COLUMNS: readonly ColumnDef[] = [
  {
    id: "version",
    label: t("Version"),
    width: "w-24 @max-xl:hidden",
    value: (mod) => mod.version ?? "-",
  },
  {
    id: "author",
    label: t("Author"),
    width: "w-36 @max-3xl:hidden",
    value: (mod) => mod.author ?? "-",
  },
  {
    id: "size",
    label: t("Size"),
    width: "w-20 @max-lg:hidden",
    align: "right",
    value: (mod) => formatBytes(mod.sizeBytes),
  },
  { id: "folder", label: t("Folder"), width: "w-40 @max-4xl:hidden", value: (mod) => mod.folder },
  {
    id: "description",
    label: t("Description"),
    width: "w-56 @max-5xl:hidden @7xl:w-72",
    value: (mod) => mod.description ?? "-",
  },
];

export const DEFAULT_COLUMNS: ColumnId[] = ["version", "author", "size"];
