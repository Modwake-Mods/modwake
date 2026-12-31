import { Package } from "lucide-react";

import { cn } from "@/lib/cn";
import { mediaUrl } from "@/lib/media";

export function ModIcon({ path, className }: { path: string | null; className?: string }) {
  const src = mediaUrl(path);
  return src ? (
    <img src={src} alt="" loading="lazy" className={cn("rounded-ui object-cover", className)} />
  ) : (
    <div
      className={cn("flex items-center justify-center rounded-ui bg-surface text-muted", className)}
    >
      <Package className="size-1/2" />
    </div>
  );
}
