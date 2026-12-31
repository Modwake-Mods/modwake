import { Globe } from "lucide-react";

import type { CatalogSite } from "@/bindings";
import { cn } from "@/lib/cn";
import { mediaUrl } from "@/lib/media";
import { BRAND_ICONS } from "@/ui";

/** The mark of a mod site: Modwake's own, or the picture its plugin brings. */
export function SiteIcon({ site, className }: { site: CatalogSite; className?: string }) {
  const src = BRAND_ICONS[site.id] ?? mediaUrl(site.icon);
  return src ? (
    <img
      src={src}
      alt=""
      aria-hidden
      draggable={false}
      className={cn("shrink-0 object-contain", className)}
    />
  ) : (
    <Globe className={cn("shrink-0 text-muted", className)} />
  );
}
