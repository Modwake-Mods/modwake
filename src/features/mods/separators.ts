import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import type { GameId, ModEntry, Separator, SeparatorLayout } from "@/bindings";
import { ipc } from "@/lib/ipc";
import { useToast } from "@/ui";

import { errorMessage } from "./notify";

/**
 * Separators are named groups in the mods list. A group holds only the mods
 * put in it (`members`, by folder). It is drawn where its first mod is in
 * the load order, with all its mods together; editing the list keeps a
 * group's mods next to each other in the load order, so the load order view
 * never lies.
 *
 * `order` keeps separators (`s:<id>`) and mods (`m:<folder>`) as last saved,
 * which places groups that hold no mods yet.
 */

export const separatorsKey = (game: GameId) => ["separators", game] as const;

const EMPTY_LAYOUT: SeparatorLayout = { separators: [], order: [] };

/** One entry of the full list: a group header, or a mod and its group. */
export type Token =
  | { kind: "separator"; separator: Separator }
  | { kind: "mod"; mod: ModEntry; group: string | null };

export const tokenKey = (token: Token) =>
  token.kind === "mod" ? `m:${token.mod.id}` : `s:${token.separator.id}`;

/** Every token in load order: each group whole, where its first mod is. */
export function toTokens(mods: ModEntry[], layout: SeparatorLayout): Token[] {
  if (layout.separators.length === 0) return mods.map((mod) => ({ kind: "mod", mod, group: null }));
  const groupOf = new Map<string, Separator>();
  for (const separator of layout.separators) {
    for (const folder of separator.members)
      if (!groupOf.has(folder)) groupOf.set(folder, separator);
  }
  const membersOf = new Map<string, ModEntry[]>();
  for (const mod of mods) {
    const separator = groupOf.get(mod.folder);
    if (!separator) continue;
    const list = membersOf.get(separator.id) ?? [];
    list.push(mod);
    membersOf.set(separator.id, list);
  }
  // Empty groups go before the mod that followed them when last saved.
  const emptyBefore = new Map<string, Separator[]>();
  const trailing: Separator[] = [];
  const empty = layout.separators.filter((separator) => !membersOf.has(separator.id));
  if (empty.length > 0) {
    const byId = new Map(empty.map((separator) => [separator.id, separator]));
    const present = new Set(mods.map((mod) => mod.folder));
    let waiting: Separator[] = [];
    for (const entry of layout.order) {
      if (entry.startsWith("s:")) {
        const separator = byId.get(entry.slice(2));
        if (separator) waiting.push(separator);
      } else if (waiting.length > 0 && present.has(entry.slice(2))) {
        emptyBefore.set(entry.slice(2), [...(emptyBefore.get(entry.slice(2)) ?? []), ...waiting]);
        waiting = [];
      }
    }
    const placed = new Set([...emptyBefore.values()].flat().map((separator) => separator.id));
    for (const separator of empty) if (!placed.has(separator.id)) trailing.push(separator);
  }

  const tokens: Token[] = [];
  const emitted = new Set<string>();
  for (const mod of mods) {
    for (const separator of emptyBefore.get(mod.folder) ?? [])
      tokens.push({ kind: "separator", separator });
    const separator = groupOf.get(mod.folder);
    if (!separator) {
      tokens.push({ kind: "mod", mod, group: null });
      continue;
    }
    if (emitted.has(separator.id)) continue;
    emitted.add(separator.id);
    tokens.push({ kind: "separator", separator });
    for (const member of membersOf.get(separator.id) ?? []) {
      tokens.push({ kind: "mod", mod: member, group: separator.id });
    }
  }
  for (const separator of trailing) tokens.push({ kind: "separator", separator });
  return tokens;
}

/** The load order and layout a token list stands for. */
export function fromTokens(tokens: Token[], separators: Separator[]) {
  const byId = new Map(separators.map((separator) => [separator.id, separator]));
  const members = new Map<string, string[]>();
  const order: string[] = [];
  const ids: number[] = [];
  const kept: string[] = [];
  for (const token of tokens) {
    if (token.kind === "mod") {
      ids.push(token.mod.id);
      order.push(`m:${token.mod.folder}`);
      if (token.group)
        members.set(token.group, [...(members.get(token.group) ?? []), token.mod.folder]);
    } else {
      order.push(`s:${token.separator.id}`);
      kept.push(token.separator.id);
    }
  }
  const layout: SeparatorLayout = {
    separators: kept.flatMap((id) => {
      const separator = byId.get(id);
      return separator ? [{ ...separator, members: members.get(id) ?? [] }] : [];
    }),
    order,
  };
  return { ids, layout };
}

/** Index after the last mod of the group whose header is at `head`. */
function blockEnd(tokens: Token[], head: number): number {
  const header = tokens[head];
  if (header?.kind !== "separator") return head + 1;
  let end = head + 1;
  while (end < tokens.length) {
    const token = tokens[end];
    if (token?.kind !== "mod" || token.group !== header.separator.id) break;
    end++;
  }
  return end;
}

/** Header index of the group a token belongs to, or -1 for a loose mod. */
function headOf(tokens: Token[], index: number): number {
  const token = tokens[index];
  if (!token) return -1;
  if (token.kind === "separator") return index;
  if (!token.group) return -1;
  for (let at = index; at >= 0; at--) {
    const candidate = tokens[at];
    if (candidate?.kind === "separator" && candidate.separator.id === token.group) return at;
  }
  return -1;
}

/**
 * Moves a group with its mods next to `over`, where it was dropped; `down`
 * tells which way it went. It never lands inside another group.
 */
export function moveGroup(tokens: Token[], key: string, over: string, down: boolean): Token[] {
  const start = tokens.findIndex((token) => tokenKey(token) === key);
  if (start < 0 || key === over) return tokens;
  const end = blockEnd(tokens, start);
  const block = tokens.slice(start, end);
  const rest = [...tokens.slice(0, start), ...tokens.slice(end)];
  const target = rest.findIndex((token) => tokenKey(token) === over);
  if (target < 0) return tokens;
  const head = headOf(rest, target);
  const at = head < 0 ? (down ? target + 1 : target) : down ? blockEnd(rest, head) : head;
  return [...rest.slice(0, at), ...block, ...rest.slice(at)];
}

/**
 * Moves the mods `keys` next to `over`. Dropped on a group header going
 * down, or on a mod of a group, they join that group; dropped on a loose
 * mod, or above a header, they leave their group.
 */
export function moveMods(
  tokens: Token[],
  keys: ReadonlySet<string>,
  over: string,
  down: boolean,
): Token[] {
  if (keys.has(over)) return tokens;
  const rest = tokens.filter((token) => !keys.has(tokenKey(token)));
  const target = rest.findIndex((token) => tokenKey(token) === over);
  const dropped = rest[target];
  if (!dropped) return tokens;
  let group: string | null;
  let at: number;
  if (dropped.kind === "separator") {
    group = down ? dropped.separator.id : null;
    at = down ? target + 1 : target;
  } else {
    group = dropped.group;
    at = down ? target + 1 : target;
  }
  const moving: Token[] = tokens.flatMap((token) =>
    token.kind === "mod" && keys.has(tokenKey(token)) ? [{ ...token, group }] : [],
  );
  if (moving.length === 0) return tokens;
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)];
}

/**
 * Puts the mods `keys` in a group, after its last mod. With `null` they
 * leave their groups and go right after the group they were in.
 */
export function moveIntoGroup(
  tokens: Token[],
  keys: ReadonlySet<string>,
  separatorId: string | null,
): Token[] {
  if (separatorId === null) {
    const out: Token[] = [];
    let pending: Token[] = [];
    let current: string | null = null;
    for (const token of tokens) {
      const continues = token.kind === "mod" && token.group !== null && token.group === current;
      if (!continues) {
        out.push(...pending);
        pending = [];
        current = token.kind === "separator" ? token.separator.id : null;
      }
      if (token.kind === "mod" && token.group !== null && keys.has(tokenKey(token))) {
        pending.push({ ...token, group: null });
        continue;
      }
      out.push(token);
    }
    out.push(...pending);
    return out;
  }
  const rest = tokens.filter((token) => !keys.has(tokenKey(token)));
  const head = rest.findIndex(
    (token) => token.kind === "separator" && token.separator.id === separatorId,
  );
  if (head < 0) return tokens;
  const at = blockEnd(rest, head);
  const moving: Token[] = tokens.flatMap((token) =>
    token.kind === "mod" && keys.has(tokenKey(token)) ? [{ ...token, group: separatorId }] : [],
  );
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)];
}

export function newSeparatorId(): string {
  return `sep-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

export function useSeparators(game: GameId) {
  const { data } = useQuery({
    queryKey: separatorsKey(game),
    queryFn: () => ipc.getSeparators(game),
  });
  return data ?? EMPTY_LAYOUT;
}

export function useSaveSeparators(game: GameId) {
  const client = useQueryClient();
  const toast = useToast();
  return useMutation({
    mutationFn: (layout: SeparatorLayout) => ipc.saveSeparators(game, layout),
    onMutate: (layout) => {
      client.setQueryData(separatorsKey(game), layout);
    },
    onError: (error) => {
      toast.push("error", errorMessage(error));
      void client.invalidateQueries({ queryKey: separatorsKey(game) });
    },
  });
}

/** Tokens of the mods in load order, kept in step with the saved layout. */
export function useTokens(mods: ModEntry[], layout: SeparatorLayout): Token[] {
  return useMemo(() => toTokens(mods, layout), [mods, layout]);
}
