import { convertFileSrc } from "@tauri-apps/api/core";

export function mediaUrl(path: string | null | undefined): string | undefined {
  return path ? convertFileSrc(path) : undefined;
}
