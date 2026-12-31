import clsx, { type ClassValue } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

/**
 * Tailwind's merge knows the default scale; the theme's own tokens are
 * added so `rounded-ui` and the like replace other values too.
 */
const merge = extendTailwindMerge({
  extend: {
    theme: {
      radius: ["ui"],
    },
  },
});

/** Joins class names; a later utility replaces an earlier one of the same kind. */
export function cn(...inputs: ClassValue[]): string {
  return merge(clsx(inputs));
}
