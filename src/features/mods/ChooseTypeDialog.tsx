import { useState } from "react";

import type { ChoiceOption } from "@/bindings";
import { cn } from "@/lib/cn";
import { Button, Checkbox, Dialog } from "@/ui";
import { t } from "@/lib/i18n";

export interface TypeQuestion {
  session: string;
  name: string;
  question: string;
  options: ChoiceOption[];
}

/**
 * Asked when several of the game's mod types accept a mod, for example a
 * script that both CLEO and ModLoader can load.
 */
export function ChooseTypeDialog({
  question,
  busy,
  onChoose,
  onCancel,
}: {
  question: TypeQuestion;
  busy: boolean;
  onChoose: (typeId: string, remember: boolean) => void;
  onCancel: () => void;
}) {
  const [picked, setPicked] = useState(question.options[0]?.id ?? "");
  const [remember, setRemember] = useState(false);

  return (
    <Dialog
      open
      title={t("Install {name}", { name: question.name })}
      onClose={onCancel}
      footer={
        <>
          <Button variant="ghost" onClick={onCancel} disabled={busy}>
            {t("Cancel")}
          </Button>
          <Button disabled={!picked || busy} onClick={() => onChoose(picked, remember)}>
            {busy ? t("Installing") : t("Install")}
          </Button>
        </>
      }
    >
      <p className="text-sm">{question.question}</p>
      <p className="mt-1 text-xs text-muted">{t("Pick what should load this mod.")}</p>
      <div role="radiogroup" className="mt-4 space-y-1.5">
        {question.options.map((option) => (
          <button
            key={option.id}
            role="radio"
            aria-checked={picked === option.id}
            onClick={() => setPicked(option.id)}
            className={cn(
              "flex w-full items-center gap-3 rounded-ui border px-3 py-2.5 text-left text-sm transition-colors",
              picked === option.id
                ? "border-accent-soft/60 bg-accent/10"
                : "border-line bg-white/[0.03] hover:bg-white/[0.06]",
            )}
          >
            <span
              className={cn(
                "flex size-4 shrink-0 items-center justify-center rounded-full border",
                picked === option.id ? "border-accent-soft" : "border-white/30",
              )}
            >
              {picked === option.id && <span className="size-2 rounded-full bg-accent-soft" />}
            </span>
            {option.name}
          </button>
        ))}
      </div>
      <Checkbox
        className="mt-4 text-xs text-muted"
        checked={remember}
        onChange={setRemember}
        label={t("Always use this for this game")}
      />
    </Dialog>
  );
}
