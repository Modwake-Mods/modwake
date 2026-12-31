import { Check, ChevronLeft, ChevronRight, PackageOpen } from "lucide-react";
import { useMemo, useState } from "react";

import type {
  FomodChoice,
  FomodCondition,
  FomodGroup,
  FomodOption,
  FomodOptionKind,
  FomodWizard as Wizard,
} from "@/bindings";
import { cn } from "@/lib/cn";
import { mediaUrl } from "@/lib/media";
import { Button, Dialog } from "@/ui";
import { t } from "@/lib/i18n";

type Flags = ReadonlyMap<string, string>;
/** Selected option indexes per `step:group`. */
type Selection = ReadonlyMap<string, ReadonlySet<number>>;

const key = (step: number, group: number) => `${step}:${group}`;

/** Mirrors the evaluation in the Rust installer. */
function evaluate(condition: FomodCondition, flags: Flags): boolean {
  const results = [
    ...condition.fixed,
    ...condition.flags.map((flag) => (flags.get(flag.name) ?? "") === flag.value),
    ...condition.nested.map((nested) => evaluate(nested, flags)),
  ];
  return condition.op === "and" ? results.every(Boolean) : results.some(Boolean);
}

function optionKind(option: FomodOption, flags: Flags): FomodOptionKind {
  return option.patterns.find((pattern) => evaluate(pattern.condition, flags))?.kind ?? option.kind;
}

function isPicked(group: FomodGroup, kind: FomodOptionKind, selected: boolean): boolean {
  if (kind === "notUsable") return false;
  return kind === "required" || group.kind === "selectAll" || selected;
}

/** Default picks for a group: required and recommended options, or the first usable one. */
function defaults(group: FomodGroup, flags: Flags): Set<number> {
  const kinds = group.options.map((option) => optionKind(option, flags));
  const usable = kinds.flatMap((kind, index) => (kind === "notUsable" ? [] : [index]));
  const preferred = kinds.flatMap((kind, index) =>
    kind === "required" || kind === "recommended" ? [index] : [],
  );
  switch (group.kind) {
    case "selectAll":
      return new Set(usable);
    case "selectExactlyOne":
      return new Set([preferred[0] ?? usable[0]].filter((index) => index !== undefined));
    case "selectAtLeastOne":
      return new Set(preferred.length > 0 ? preferred : usable.slice(0, 1));
    case "selectAtMostOne":
      return new Set(preferred.slice(0, 1));
    default:
      return new Set(preferred);
  }
}

/** Visible steps and the flags in effect when each one is shown. */
function walk(wizard: Wizard, selection: Selection) {
  const flags = new Map<string, string>();
  const visible: { index: number; flags: Flags }[] = [];
  wizard.steps.forEach((step, s) => {
    if (step.visible && !evaluate(step.visible, flags)) return;
    visible.push({ index: s, flags: new Map(flags) });
    step.groups.forEach((group, g) => {
      const chosen = selection.get(key(s, g)) ?? defaults(group, flags);
      group.options.forEach((option, o) => {
        const kind = optionKind(option, flags);
        if (isPicked(group, kind, chosen.has(o))) {
          for (const flag of option.flags) flags.set(flag.name, flag.value);
        }
      });
    });
  });
  return visible;
}

function groupError(group: FomodGroup, chosen: ReadonlySet<number>): string | null {
  if (group.kind === "selectExactlyOne" && chosen.size !== 1) return t("Pick one option.");
  if (group.kind === "selectAtLeastOne" && chosen.size === 0) return t("Pick at least one option.");
  return null;
}

interface FomodWizardProps {
  wizard: Wizard;
  busy: boolean;
  onInstall: (choices: FomodChoice[]) => void;
  onCancel: () => void;
}

/** Selection from a previous install, so reinstalling starts from the same picks. */
function fromPreset(wizard: Wizard): Selection {
  const selection = new Map<string, Set<number>>();
  for (const choice of wizard.preset) {
    const id = key(choice.step, choice.group);
    const set = selection.get(id) ?? new Set<number>();
    set.add(choice.option);
    selection.set(id, set);
  }
  return selection;
}

export function FomodWizard({ wizard, busy, onInstall, onCancel }: FomodWizardProps) {
  const [selection, setSelection] = useState<Selection>(() => fromPreset(wizard));
  const [position, setPosition] = useState(0);
  const [preview, setPreview] = useState<FomodOption | null>(null);

  const visible = useMemo(() => walk(wizard, selection), [wizard, selection]);
  const current = visible[Math.min(position, visible.length - 1)];
  const step = current ? wizard.steps[current.index] : undefined;
  const isLast = position >= visible.length - 1;

  const chosenFor = (s: number, g: number, group: FomodGroup, flags: Flags) =>
    selection.get(key(s, g)) ?? defaults(group, flags);

  const errors =
    step && current
      ? step.groups.map((group, g) =>
          groupError(group, chosenFor(current.index, g, group, current.flags)),
        )
      : [];
  const blocked = errors.some(Boolean);

  const toggle = (g: number, o: number) => {
    if (!step || !current) return;
    const group = step.groups[g];
    if (!group) return;
    const chosen = new Set(chosenFor(current.index, g, group, current.flags));
    const single = group.kind === "selectExactlyOne" || group.kind === "selectAtMostOne";
    if (single) {
      const wasOn = chosen.has(o);
      chosen.clear();
      if (!wasOn || group.kind === "selectExactlyOne") chosen.add(o);
    } else if (!chosen.delete(o)) {
      chosen.add(o);
    }
    const next = new Map(selection);
    next.set(key(current.index, g), chosen);
    setSelection(next);
  };

  const finish = () => {
    const choices: FomodChoice[] = [];
    for (const { index: s, flags } of visible) {
      wizard.steps[s]?.groups.forEach((group, g) => {
        for (const o of chosenFor(s, g, group, flags))
          choices.push({ step: s, group: g, option: o });
      });
    }
    onInstall(choices);
  };

  const shown = preview ?? step?.groups[0]?.options[0] ?? null;
  const image = shown?.image ?? wizard.image;

  return (
    <Dialog
      open
      title={t("Install {name}", { name: wizard.name })}
      onClose={onCancel}
      size="xl"
      className="h-[min(720px,100%)] max-w-6xl"
      bodyClassName="min-h-0 grow overflow-hidden"
      footer={
        <>
          <span className="mr-auto text-xs text-muted">
            {visible.length > 0 &&
              t("Step {value} of {count}", { value: position + 1, count: visible.length })}
            {step && ` · ${step.name}`}
          </span>
          <Button variant="ghost" onClick={onCancel} disabled={busy}>
            {t("Cancel")}
          </Button>
          <Button
            variant="secondary"
            disabled={position === 0 || busy}
            onClick={() => setPosition(position - 1)}
          >
            <ChevronLeft className="size-4" />
            {t("Back")}
          </Button>
          {isLast ? (
            <Button disabled={blocked || busy} onClick={finish}>
              <Check className="size-4" />
              {busy ? t("Installing") : t("Install")}
            </Button>
          ) : (
            <Button disabled={blocked} onClick={() => setPosition(position + 1)}>
              {t("Next")}
              <ChevronRight className="size-4" />
            </Button>
          )}
        </>
      }
    >
      {!step || !current ? (
        <p className="px-5 py-10 text-center text-sm text-muted">
          {t("This installer has no options.")}
        </p>
      ) : (
        <div className="grid h-full grid-cols-[minmax(0,1fr)_minmax(0,1.1fr)]">
          <div className="min-h-0 space-y-5 overflow-y-auto px-5 py-4">
            {step.groups.map((group, g) => {
              const chosen = chosenFor(current.index, g, group, current.flags);
              const single = group.kind === "selectExactlyOne" || group.kind === "selectAtMostOne";
              return (
                <fieldset key={g}>
                  <legend className="mb-1.5 flex w-full items-center justify-between text-[11px] font-medium uppercase tracking-wider text-accent-soft">
                    {group.name || t("Options")}
                    <span className="normal-case tracking-normal text-muted">
                      {groupHint(group)}
                    </span>
                  </legend>
                  <ul className="space-y-1">
                    {group.options.map((option, o) => {
                      const kind = optionKind(option, current.flags);
                      const locked =
                        kind === "required" || kind === "notUsable" || group.kind === "selectAll";
                      const on = isPicked(group, kind, chosen.has(o));
                      return (
                        <li key={o}>
                          <button
                            disabled={locked}
                            onClick={() => toggle(g, o)}
                            onMouseEnter={() => setPreview(option)}
                            onFocus={() => setPreview(option)}
                            className={cn(
                              "flex w-full items-center gap-3 rounded-ui border px-3 py-2 text-left text-sm transition-colors",
                              on
                                ? "border-accent/60 bg-accent/15"
                                : "border-white/5 bg-black/20 enabled:hover:bg-black/30",
                              kind === "notUsable" && "opacity-40",
                            )}
                          >
                            <span
                              className={cn(
                                "flex size-4 shrink-0 items-center justify-center border",
                                single ? "rounded-full" : "rounded-[4px]",
                                on ? "border-accent bg-accent text-accent-fg" : "border-white/25",
                              )}
                            >
                              {on && <Check className="size-3" strokeWidth={3} />}
                            </span>
                            <span className="grow truncate">{option.name}</span>
                            <KindTag kind={kind} />
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                  {errors[g] && <p className="mt-1 text-xs text-warning">{errors[g]}</p>}
                </fieldset>
              );
            })}
          </div>

          <div className="flex min-h-0 min-w-0 flex-col gap-3 border-l border-line bg-black/20 p-5">
            {image ? (
              <img
                src={mediaUrl(image)}
                alt=""
                className="max-h-[55%] w-full shrink-0 rounded-ui object-contain"
              />
            ) : (
              <div className="flex h-40 items-center justify-center rounded-ui bg-black/20 text-muted">
                <PackageOpen className="size-10" />
              </div>
            )}
            <p className="shrink-0 text-sm font-medium">{shown?.name ?? wizard.name}</p>
            <p className="min-h-0 overflow-y-auto whitespace-pre-line text-xs leading-relaxed text-muted">
              {shown?.description ?? t("Hover an option to see its description.")}
            </p>
          </div>
        </div>
      )}
    </Dialog>
  );
}

function groupHint(group: FomodGroup): string {
  switch (group.kind) {
    case "selectExactlyOne":
      return t("Pick one");
    case "selectAtMostOne":
      return t("Pick one or none");
    case "selectAtLeastOne":
      return t("Pick one or more");
    case "selectAll":
      return t("All included");
    default:
      return t("Pick any");
  }
}

function KindTag({ kind }: { kind: FomodOptionKind }) {
  const labels: Partial<Record<FomodOptionKind, string>> = {
    required: t("Required"),
    recommended: t("Recommended"),
    notUsable: t("Not usable"),
    couldBeUsable: t("Might work"),
  };
  const label = labels[kind];
  if (!label) return null;
  return (
    <span
      className={cn(
        "shrink-0 rounded-md px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wider",
        kind === "recommended" && "bg-success/15 text-success",
        kind === "required" && "bg-accent/15 text-accent-soft",
        (kind === "notUsable" || kind === "couldBeUsable") && "bg-warning/15 text-warning",
      )}
    >
      {label}
    </span>
  );
}
