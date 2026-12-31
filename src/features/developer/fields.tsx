import { ArrowDown, ArrowUp, ChevronRight, Copy, Plus, Trash2, X } from "lucide-react";
import {
  createContext,
  useContext,
  useId,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { cn } from "@/lib/cn";
import {
  Checkbox,
  Combobox,
  MenuItem,
  MenuSeparator,
  Select,
  Slider,
  TextInput,
  Tooltip,
  fieldClass,
} from "@/ui";

import {
  getIn,
  isObject,
  objList,
  PLATFORMS,
  str,
  strList,
  type Json,
  type JsonObject,
  type Option,
  type Path,
} from "./model";

// ---------------------------------------------------------------------------
// Editor state shared by every field.

export interface EditorContextValue {
  projectId: string;
  dir: string;
  draft: JsonObject;
  update: (path: Path, value: Json | undefined) => void;
  /** Changes whenever a picture is replaced, so previews load it again. */
  stamp: number;
  bump: () => void;
}

export const EditorContext = createContext<EditorContextValue | null>(null);

export function useEditor() {
  const value = useContext(EditorContext);
  if (!value) throw new Error("useEditor outside the plugin editor");
  return value;
}

export function useValue(path: Path): [Json | undefined, (value: Json | undefined) => void] {
  const { draft, update } = useEditor();
  return [getIn(draft, path), (value) => update(path, value)];
}

// ---------------------------------------------------------------------------
// Layout.

/** One page of the editor, picked in the side panel. */
export function Section({
  title,
  icon,
  description,
  summary,
  tone,
  children,
}: {
  id: string;
  title: string;
  icon: ReactNode;
  description: string;
  /** Short state shown next to the title, such as "3 mod types". */
  summary?: ReactNode;
  tone?: "default" | "warning";
  children: ReactNode;
}) {
  return (
    <section className="animate-fade-in">
      <header className="mb-6 flex items-start gap-4">
        <span className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-[var(--mw-play-from)]/25 to-[var(--mw-play-to)]/25 text-accent-soft ring-1 ring-white/10 [&_svg]:size-5">
          {icon}
        </span>
        <div className="min-w-0 grow">
          <div className="flex flex-wrap items-center gap-3">
            <h2 className="text-xl font-semibold tracking-tight">{title}</h2>
            {summary && (
              <span
                className={cn(
                  "rounded-full px-2.5 py-0.5 text-xs",
                  tone === "warning" ? "bg-warning/15 text-warning" : "bg-white/[0.06] text-muted",
                )}
              >
                {summary}
              </span>
            )}
          </div>
          <p className="mt-0.5 text-sm text-muted">{description}</p>
        </div>
      </header>
      <div className="space-y-4">{children}</div>
    </section>
  );
}

/** A card inside a section. */
export function Group({
  title,
  hint,
  children,
  action,
}: {
  title: string;
  hint?: ReactNode;
  children: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="mw-panel rounded-2xl p-5">
      <div className="mb-4 flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h3 className="text-sm font-semibold">{title}</h3>
          {hint && <p className="mt-0.5 max-w-2xl text-xs leading-relaxed text-muted">{hint}</p>}
        </div>
        {action}
      </div>
      <div className="space-y-4">{children}</div>
    </div>
  );
}

export function Grid({ children, cols = 2 }: { children: ReactNode; cols?: 1 | 2 | 3 }) {
  return (
    <div
      className={cn(
        "grid gap-x-5 gap-y-4",
        cols === 2 && "md:grid-cols-2",
        cols === 3 && "md:grid-cols-3",
      )}
    >
      {children}
    </div>
  );
}

interface FieldProps {
  label: string;
  hint?: ReactNode;
  required?: boolean;
  wide?: boolean;
  htmlFor?: string;
  children: ReactNode;
}

export function Field({ label, hint, required, wide, htmlFor, children }: FieldProps) {
  return (
    <div className={cn("min-w-0", wide && "md:col-span-full")}>
      <label
        htmlFor={htmlFor}
        className="mb-1.5 flex items-center gap-1 text-xs font-medium text-fg/85"
      >
        {label}
        {required && <span className="text-accent-soft">*</span>}
      </label>
      {children}
      {hint && <p className="mt-1.5 text-[11px] leading-snug text-muted">{hint}</p>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Inputs bound to a path of the manifest.

interface TextProps extends Omit<FieldProps, "children" | "htmlFor"> {
  path: Path;
  placeholder?: string;
  mono?: boolean;
  /** Offered while typing, in Modwake's own list. */
  suggestions?: string[];
  disabled?: boolean;
}

export function Text({ path, placeholder, mono, suggestions, disabled, ...field }: TextProps) {
  const [value, setValue] = useValue(path);
  const id = useId();
  const set = (next: string) => setValue(next === "" ? undefined : next);
  return (
    <Field {...field} htmlFor={id}>
      {suggestions ? (
        <Combobox
          id={id}
          value={str(value)}
          onChange={set}
          suggestions={suggestions}
          placeholder={placeholder}
          disabled={disabled}
          inputClassName={cn(mono && "font-mono text-[13px]")}
        />
      ) : (
        <TextInput
          id={id}
          value={str(value)}
          placeholder={placeholder}
          disabled={disabled}
          className={cn(mono && "font-mono text-[13px]")}
          onChange={(event) => set(event.target.value)}
        />
      )}
    </Field>
  );
}

export function TextArea({
  path,
  placeholder,
  rows = 3,
  ...field
}: Omit<FieldProps, "children" | "htmlFor"> & { path: Path; placeholder?: string; rows?: number }) {
  const [value, setValue] = useValue(path);
  const id = useId();
  return (
    <Field {...field} htmlFor={id}>
      <textarea
        id={id}
        rows={rows}
        value={str(value)}
        placeholder={placeholder}
        spellCheck={false}
        onChange={(event) => setValue(event.target.value === "" ? undefined : event.target.value)}
        className={cn(fieldClass, "resize-y px-3 py-2 leading-relaxed")}
      />
    </Field>
  );
}

/** A number typed as text: no spin buttons. */
export function Num({
  path,
  placeholder,
  min,
  max,
  ...field
}: Omit<FieldProps, "children" | "htmlFor"> & {
  path: Path;
  placeholder?: string;
  min?: number;
  max?: number;
}) {
  const [value, setValue] = useValue(path);
  const id = useId();
  const [text, setText] = useState<string | null>(null);
  const shown = text ?? (typeof value === "number" ? String(value) : "");
  return (
    <Field {...field} htmlFor={id}>
      <TextInput
        id={id}
        inputMode="decimal"
        placeholder={placeholder}
        value={shown}
        onChange={(event) => {
          const raw = event.target.value.replace(",", ".");
          if (!/^-?\d*\.?\d*$/.test(raw)) return;
          setText(raw);
          const next = Number(raw);
          if (raw === "" || raw === "-") setValue(undefined);
          else if (Number.isFinite(next)) {
            const clamped = Math.min(max ?? Infinity, Math.max(min ?? -Infinity, next));
            setValue(clamped);
          }
        }}
        onBlur={() => setText(null)}
      />
    </Field>
  );
}

/** A checkbox. Values equal to the default are left out of the file. */
export function Check({
  path,
  label,
  hint,
  defaultValue = false,
}: {
  path: Path;
  label: string;
  hint?: ReactNode;
  defaultValue?: boolean;
}) {
  const [value, setValue] = useValue(path);
  const checked = typeof value === "boolean" ? value : defaultValue;
  return (
    <CheckRow
      checked={checked}
      label={label}
      hint={hint}
      onChange={(next) => setValue(next === defaultValue ? undefined : next)}
    />
  );
}

export function CheckRow({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: ReactNode;
  hint?: ReactNode;
}) {
  return (
    <Checkbox checked={checked} onChange={onChange} label={label} hint={hint} className="py-0.5" />
  );
}

/** A dropdown. `none` adds an entry that removes the key. */
export function Choice({
  path,
  options,
  none,
  placeholder = "Choose…",
  ...field
}: Omit<FieldProps, "children" | "htmlFor"> & {
  path: Path;
  options: Option[];
  none?: string;
  placeholder?: string;
}) {
  const [value, setValue] = useValue(path);
  const current = options.find((option) => option.value === value);
  const shown =
    current?.label ?? (typeof value === "string" && value ? value : (none ?? placeholder));
  return (
    <Field {...field} hint={current?.hint ?? field.hint}>
      <Select
        value={<span className={cn(!current && !value && "text-muted")}>{shown}</span>}
        className="w-full"
      >
        {none && (
          <>
            <MenuItem active={value === undefined} onSelect={() => setValue(undefined)}>
              <span className="text-muted">{none}</span>
            </MenuItem>
            <MenuSeparator />
          </>
        )}
        {options.map((option) => (
          <MenuItem
            key={option.value}
            active={option.value === value}
            onSelect={() => setValue(option.value)}
          >
            <span className="flex flex-col">
              <span>{option.label}</span>
              {option.hint && <span className="text-[11px] text-muted">{option.hint}</span>}
            </span>
          </MenuItem>
        ))}
      </Select>
    </Field>
  );
}

/** Segmented buttons for a short list of exclusive choices. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="inline-flex rounded-ui border border-line bg-white/[0.03] p-0.5">
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          onClick={() => onChange(option.value)}
          className={cn(
            "rounded-[calc(var(--mw-radius)-2px)] px-3 py-1.5 text-xs font-medium transition-colors",
            value === option.value ? "bg-white/10 text-fg shadow-sm" : "text-muted hover:text-fg",
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** A list of short texts, such as file patterns or hosts. */
export function Chips({
  path,
  placeholder = "Type and press Enter",
  suggestions,
  mono = true,
  transform,
  ...field
}: Omit<FieldProps, "children" | "htmlFor"> & {
  path: Path;
  placeholder?: string;
  suggestions?: string[];
  mono?: boolean;
  /** Normalizes an entry before it is added, such as dropping a leading dot. */
  transform?: (value: string) => string;
}) {
  const [value, setValue] = useValue(path);
  const items = strList(value);
  const [text, setText] = useState("");
  const id = useId();

  const add = (raw: string) => {
    const entries = raw
      .split(/[\n,]/)
      .map((entry) => (transform ? transform(entry.trim()) : entry.trim()))
      .filter((entry) => entry && !items.includes(entry));
    if (entries.length > 0) setValue([...items, ...entries]);
    setText("");
  };
  const remove = (index: number) => {
    const next = items.filter((_, i) => i !== index);
    setValue(next.length > 0 ? next : undefined);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter" || event.key === ",") {
      event.preventDefault();
      add(text);
    } else if (event.key === "Backspace" && text === "" && items.length > 0) {
      remove(items.length - 1);
    }
  };

  return (
    <Field {...field} htmlFor={id}>
      <div
        className={cn(
          fieldClass,
          "flex min-h-9 flex-wrap items-center gap-1.5 px-1.5 py-1 focus-within:border-accent/70 focus-within:bg-white/[0.06] focus-within:ring-2 focus-within:ring-accent/20",
        )}
      >
        {items.map((item, index) => (
          <span
            key={`${item}-${index}`}
            className={cn(
              "inline-flex max-w-full items-center gap-1 rounded-md border border-white/10 bg-white/[0.07] py-0.5 pl-2 pr-0.5 text-xs",
              mono && "font-mono",
            )}
          >
            <span className="truncate">{item}</span>
            <button
              type="button"
              aria-label={`Remove ${item}`}
              onClick={() => remove(index)}
              className="rounded p-0.5 text-muted hover:bg-white/10 hover:text-fg"
            >
              <X className="size-3" />
            </button>
          </span>
        ))}
        <Combobox
          id={id}
          bare
          className="min-w-32 grow"
          value={text}
          onChange={setText}
          suggestions={(suggestions ?? []).filter((s) => !items.includes(s))}
          onCommit={(picked) => add(picked)}
          placeholder={items.length === 0 ? placeholder : ""}
          onKeyDown={onKeyDown}
          onBlur={() => text.trim() && add(text)}
          onPaste={(event) => {
            const pasted = event.clipboardData.getData("text");
            if (/[\n,]/.test(pasted)) {
              event.preventDefault();
              add(pasted);
            }
          }}
          inputClassName={cn("px-1.5 py-0.5 text-sm", mono && "font-mono text-[13px]")}
        />
      </div>
    </Field>
  );
}

/** Operating systems an entry applies to. None checked means all of them. */
export function Platforms({
  path,
  label = "Platforms",
  hint,
}: {
  path: Path;
  label?: string;
  hint?: string;
}) {
  const [value, setValue] = useValue(path);
  const items = strList(value);
  return (
    <Field
      label={label}
      hint={hint ?? (items.length === 0 ? "None picked: every platform." : undefined)}
    >
      <div className="flex flex-wrap gap-2">
        {PLATFORMS.map((platform) => {
          const on = items.includes(platform.value);
          return (
            <button
              key={platform.value}
              type="button"
              aria-pressed={on}
              onClick={() => {
                const next = !on
                  ? PLATFORMS.map((p) => p.value).filter(
                      (p) => p === platform.value || items.includes(p),
                    )
                  : items.filter((p) => p !== platform.value);
                setValue(next.length > 0 ? next : undefined);
              }}
              className={cn(
                "rounded-full border px-3.5 py-1.5 text-xs font-medium transition-colors",
                on
                  ? "border-accent/60 bg-accent/15 text-fg"
                  : "border-line bg-white/[0.03] text-muted hover:border-white/15 hover:text-fg",
              )}
            >
              {platform.label}
            </button>
          );
        })}
      </div>
    </Field>
  );
}

/** A percentage picked with Modwake's slider. */
export function Percent({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <Field label={label}>
      <div className="flex items-center gap-3">
        <Slider
          label={label}
          value={value}
          min={1}
          max={100}
          step={0.5}
          onChange={onChange}
          className="grow"
        />
        <span className="w-12 text-right text-xs tabular-nums text-muted">{value}%</span>
      </div>
    </Field>
  );
}

/** A table of text keys to text values, such as INI values or metadata keys. */
export function KeyValue({
  path,
  keyLabel = "Key",
  valueLabel = "Value",
  keyPlaceholder,
  valuePlaceholder,
  keySuggestions,
  addLabel = "Add value",
  ...field
}: Omit<FieldProps, "children" | "htmlFor"> & {
  path: Path;
  keyLabel?: string;
  valueLabel?: string;
  keyPlaceholder?: string;
  valuePlaceholder?: string;
  keySuggestions?: string[];
  addLabel?: string;
}) {
  const [value, setValue] = useValue(path);
  const entries = isObject(value)
    ? Object.entries(value).map(([k, v]) => [k, str(v ?? "")] as const)
    : [];
  const write = (next: (readonly [string, string])[]) => {
    const object: JsonObject = {};
    for (const [k, v] of next) object[k] = v;
    setValue(next.length > 0 ? object : undefined);
  };
  const freeKey = () => {
    const unused = keySuggestions?.find((k) => !entries.some(([key]) => key === k));
    if (unused) return unused;
    let n = entries.length + 1;
    while (entries.some(([key]) => key === `key${n}`)) n += 1;
    return `key${n}`;
  };

  return (
    <Field {...field}>
      <div className="space-y-1.5">
        {entries.length > 0 && (
          <div className="grid grid-cols-[1fr_1fr_2rem] gap-1.5 px-0.5 text-[11px] text-muted">
            <span>{keyLabel}</span>
            <span>{valueLabel}</span>
          </div>
        )}
        {entries.map(([key, val], index) => (
          <div key={index} className="grid grid-cols-[1fr_1fr_2rem] items-center gap-1.5">
            <Combobox
              value={key}
              placeholder={keyPlaceholder}
              suggestions={keySuggestions ?? []}
              inputClassName="font-mono text-[13px]"
              onChange={(next) =>
                write(entries.map((entry, i) => (i === index ? [next, entry[1]] : entry)))
              }
            />
            <TextInput
              value={val}
              placeholder={valuePlaceholder}
              className="font-mono text-[13px]"
              onChange={(event) =>
                write(
                  entries.map((entry, i) => (i === index ? [entry[0], event.target.value] : entry)),
                )
              }
            />
            <IconButton
              label="Remove"
              danger
              onClick={() => write(entries.filter((_, i) => i !== index))}
            >
              <Trash2 />
            </IconButton>
          </div>
        ))}
        <AddButton onClick={() => write([...entries, [freeKey(), ""]])}>{addLabel}</AddButton>
      </div>
    </Field>
  );
}

// ---------------------------------------------------------------------------
// Lists of tables, such as [[mod_types]].

export function ListEditor({
  path,
  title,
  addLabel,
  empty,
  create,
  children,
  extraActions,
}: {
  path: Path;
  title: (item: JsonObject, index: number) => ReactNode;
  addLabel: string;
  empty: string;
  create: (items: JsonObject[]) => JsonObject;
  children: (itemPath: Path, item: JsonObject, index: number) => ReactNode;
  extraActions?: ReactNode;
}) {
  const [value, setValue] = useValue(path);
  const items = objList(value);
  const [openIndex, setOpenIndex] = useState<number | null>(items.length === 1 ? 0 : null);

  const write = (next: JsonObject[]) => setValue(next.length > 0 ? next : undefined);
  const move = (from: number, to: number) => {
    const next = [...items];
    const [item] = next.splice(from, 1);
    next.splice(to, 0, item!);
    write(next);
    setOpenIndex((current) => (current === from ? to : current === to ? from : current));
  };

  return (
    <div className="space-y-2">
      {items.length === 0 && (
        <p className="rounded-xl border border-dashed border-white/10 px-4 py-6 text-center text-xs text-muted">
          {empty}
        </p>
      )}
      {items.map((item, index) => {
        const expanded = openIndex === index;
        return (
          <div
            key={index}
            className={cn(
              "overflow-hidden rounded-xl border transition-colors",
              expanded
                ? "border-accent/35 bg-white/[0.03]"
                : "border-line bg-white/[0.015] hover:border-white/12",
            )}
          >
            <div className="flex items-center gap-1 pr-2">
              <button
                type="button"
                onClick={() => setOpenIndex(expanded ? null : index)}
                className="flex min-w-0 grow items-center gap-3 px-3.5 py-3 text-left text-sm"
              >
                <ChevronRight
                  className={cn(
                    "size-4 shrink-0 text-muted transition-transform",
                    expanded && "rotate-90",
                  )}
                />
                <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-white/[0.06] text-[11px] tabular-nums text-muted">
                  {index + 1}
                </span>
                <span className="min-w-0 truncate">{title(item, index)}</span>
              </button>
              <IconButton
                label="Move up"
                disabled={index === 0}
                onClick={() => move(index, index - 1)}
              >
                <ArrowUp />
              </IconButton>
              <IconButton
                label="Move down"
                disabled={index === items.length - 1}
                onClick={() => move(index, index + 1)}
              >
                <ArrowDown />
              </IconButton>
              <IconButton
                label="Duplicate"
                onClick={() => {
                  const copy = structuredClone(item);
                  if (typeof copy.id === "string") copy.id = `${copy.id}_copy`;
                  write([...items.slice(0, index + 1), copy, ...items.slice(index + 1)]);
                  setOpenIndex(index + 1);
                }}
              >
                <Copy />
              </IconButton>
              <IconButton
                label="Remove"
                danger
                onClick={() => {
                  write(items.filter((_, i) => i !== index));
                  setOpenIndex(null);
                }}
              >
                <Trash2 />
              </IconButton>
            </div>
            {expanded && (
              <div className="space-y-4 border-t border-line px-4 py-4">
                {children([...path, index], item, index)}
              </div>
            )}
          </div>
        );
      })}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        <AddButton
          onClick={() => {
            write([...items, create(items)]);
            setOpenIndex(items.length);
          }}
        >
          {addLabel}
        </AddButton>
        {extraActions}
      </div>
    </div>
  );
}

/** A table that exists only when turned on, such as [plugins]. */
export function Optional({
  path,
  label,
  hint,
  create,
  children,
}: {
  path: Path;
  label: string;
  hint?: ReactNode;
  create: () => JsonObject;
  children: ReactNode;
}) {
  const [value, setValue] = useValue(path);
  const on = isObject(value);
  return (
    <div
      className={cn(
        "rounded-xl border transition-colors",
        on ? "border-accent/35 bg-accent/[0.04]" : "border-line",
      )}
    >
      <div className="px-4 py-3.5">
        <CheckRow
          checked={on}
          label={label}
          hint={hint}
          onChange={(next) => setValue(next ? create() : undefined)}
        />
      </div>
      {on && <div className="space-y-4 border-t border-line px-4 py-4">{children}</div>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Buttons.

export function IconButton({
  label,
  danger,
  className,
  children,
  ...props
}: {
  label: string;
  danger?: boolean;
  className?: string;
  children: ReactNode;
  disabled?: boolean;
  onClick?: () => void;
}) {
  return (
    <Tooltip label={label}>
      <button
        type="button"
        aria-label={label}
        className={cn(
          "flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition-colors enabled:hover:bg-white/10 disabled:opacity-25 [&_svg]:size-4",
          danger ? "enabled:hover:text-danger" : "enabled:hover:text-fg",
          className,
        )}
        {...props}
      >
        {children}
      </button>
    </Tooltip>
  );
}

export function AddButton({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-dashed border-white/15 px-3 text-xs font-medium text-muted transition-colors hover:border-accent/60 hover:bg-accent/10 hover:text-fg"
    >
      <Plus className="size-3.5" />
      {children}
    </button>
  );
}

/** A unique id for a new list entry: `base`, `base2`... */
export function nextId(items: JsonObject[], base: string): string {
  const used = new Set(items.map((item) => str(item.id)));
  if (!used.has(base)) return base;
  let n = 2;
  while (used.has(`${base}${n}`)) n += 1;
  return `${base}${n}`;
}
