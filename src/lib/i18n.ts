import { invoke } from "@tauri-apps/api/core";

type Values = Record<string, string | number | boolean | null | undefined>;

/** English text to its translation. Empty while the interface is in English. */
let texts: Record<string, string> = {};

/** Texts with placeholders, to recognise messages that arrive already filled. */
let patterns: { pattern: RegExp; names: string[]; text: string }[] | null = null;

/**
 * The text in the user's language. The English text is the key, so a missing
 * translation shows in English. `{name}` is replaced by the value.
 */
export function t(text: string, values?: Values): string {
  return fill(texts[text] ?? text, values);
}

function fill(text: string, values?: Values): string {
  if (!values) return text;
  return text.replace(/\{(\w+)\}/g, (whole, name: string) =>
    name in values ? String(values[name] ?? "") : whole,
  );
}

/** Letters of a text outside its placeholders. */
const fixed = (text: string) => text.replace(/\{\w+\}/g, "").trim().length;

/** Translates a finished message, such as an error from the backend. */
export function translateMessage(message: string): string {
  const exact = texts[message];
  if (exact !== undefined) return exact;
  patterns ??= Object.entries(texts)
    .filter(([key]) => key.includes("{") && fixed(key) > 6)
    // The most specific one first.
    .sort(([a], [b]) => fixed(b) - fixed(a))
    .map(([key, text]) => {
      const names: string[] = [];
      const source = key
        .split(/(\{\w+\})/)
        .map((part) => {
          const name = /^\{(\w+)\}$/.exec(part)?.[1];
          if (name === undefined) return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          names.push(name);
          return "(.+?)";
        })
        .join("");
      return { pattern: new RegExp(`^${source}$`, "s"), names, text };
    });
  for (const { pattern, names, text } of patterns) {
    const match = pattern.exec(message);
    if (match) return fill(text, Object.fromEntries(names.map((name, i) => [name, match[i + 1]])));
  }
  return message;
}

export interface Locale {
  id: string;
  name: string;
}

/** Code of the language on screen, such as `es`. */
export const currentLanguage = () => document.documentElement.lang || "en";

export const listLocales = () => invoke<Locale[]>("list_locales");

/** The language to show: the one chosen, or the system's when there is one. */
function resolve(chosen: string, available: string[]): string {
  if (chosen === "en" || available.includes(chosen)) return chosen;
  const system = navigator.language.split("-")[0] ?? "en";
  return available.includes(system) ? system : "en";
}

/**
 * Loads the user's language. Call it before importing the interface: many
 * texts are read once, when their module loads.
 */
export async function loadLanguage(): Promise<void> {
  try {
    const settings = await invoke<{ language: string }>("get_settings");
    const available = (await listLocales()).map((locale) => locale.id);
    const language = resolve(settings.language, available);
    if (language !== "en") {
      texts = await invoke<Record<string, string>>("load_locale", { id: language });
      document.documentElement.lang = language;
    }
  } catch (error) {
    console.warn("language not loaded:", error);
  }
}
