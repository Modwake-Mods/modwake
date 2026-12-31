// Store and site marks. Each one is a plain file in src/assets/brands, so it
// can be swapped for the official artwork. Epic, GOG and Ubisoft come from
// Simple Icons (https://simpleicons.org, CC0-1.0). The brands belong to their
// owners.

import curseforge from "@/assets/brands/curseforge.svg";
import epic from "@/assets/brands/epic.svg";
import gog from "@/assets/brands/gog.svg";
import modrinth from "@/assets/brands/modrinth.svg";
import nexus from "@/assets/brands/nexus.png";
import steam from "@/assets/brands/steam.svg";
import thunderstore from "@/assets/brands/thunderstore.svg";
import ubisoft from "@/assets/brands/ubisoft.svg";

export const BRAND_ICONS: Record<string, string> = {
  steam,
  epic,
  gog,
  ubisoft,
  nexus,
  curseforge,
  modrinth,
  thunderstore,
};

export function BrandIcon({ brand, className }: { brand: string; className?: string }) {
  const src = BRAND_ICONS[brand];
  if (!src) return null;
  return <img src={src} alt="" aria-hidden draggable={false} className={className} />;
}
