import * as Dropdown from "@radix-ui/react-dropdown-menu";
import { Check, ChevronRight } from "lucide-react";
import { isValidElement, type ReactNode } from "react";

import { cn } from "@/lib/cn";

interface MenuProps {
  trigger: ReactNode;
  align?: "start" | "end";
  side?: "top" | "bottom";
  children: ReactNode;
}

export function Menu({ trigger, align = "end", side = "bottom", children }: MenuProps) {
  // Radix opens on pointer down even when the child button is disabled.
  const disabled =
    isValidElement<{ disabled?: boolean }>(trigger) && trigger.props.disabled === true;
  return (
    <Dropdown.Root>
      <Dropdown.Trigger asChild disabled={disabled}>
        {trigger}
      </Dropdown.Trigger>
      <Dropdown.Portal>
        <Dropdown.Content
          align={align}
          side={side}
          sideOffset={6}
          collisionPadding={8}
          className="mw-menu z-[400] min-w-52 overflow-y-auto animate-fade-in rounded-xl border border-white/10 bg-[var(--mw-popover)]/95 p-1.5 shadow-[0_18px_48px_rgb(0_0_0/0.6)] backdrop-blur-xl max-h-[var(--radix-dropdown-menu-content-available-height)]"
        >
          {children}
        </Dropdown.Content>
      </Dropdown.Portal>
    </Dropdown.Root>
  );
}

const CONTENT =
  "mw-menu z-[400] min-w-52 overflow-y-auto animate-fade-in rounded-xl border border-white/10 bg-[var(--mw-popover)]/95 p-1.5 shadow-[0_18px_48px_rgb(0_0_0/0.6)] backdrop-blur-xl";

/** A row that opens a nested menu. */
export function MenuSub({
  icon,
  label,
  disabled,
  children,
}: {
  icon?: ReactNode;
  label: ReactNode;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Dropdown.Sub>
      <Dropdown.SubTrigger
        disabled={disabled}
        className="mw-menu-item flex items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-[13px] text-fg outline-none data-[highlighted]:bg-white/10 data-[state=open]:bg-white/10 data-[disabled]:opacity-40"
      >
        {icon}
        <span className="grow">{label}</span>
        <ChevronRight className="size-3.5 text-muted" />
      </Dropdown.SubTrigger>
      <Dropdown.Portal>
        <Dropdown.SubContent
          sideOffset={6}
          collisionPadding={8}
          className={cn(
            CONTENT,
            "max-h-[var(--radix-dropdown-menu-content-available-height)] max-w-96",
          )}
        >
          {children}
        </Dropdown.SubContent>
      </Dropdown.Portal>
    </Dropdown.Sub>
  );
}

interface MenuItemProps {
  icon?: ReactNode;
  active?: boolean;
  danger?: boolean;
  disabled?: boolean;
  onSelect: () => void;
  children: ReactNode;
}

export function MenuItem({ icon, active, danger, disabled, onSelect, children }: MenuItemProps) {
  return (
    <Dropdown.Item
      disabled={disabled}
      onSelect={onSelect}
      className={cn(
        "mw-menu-item flex items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-[13px] outline-none",
        "data-[highlighted]:bg-white/10 data-[disabled]:opacity-40",
        danger ? "text-danger" : active ? "text-accent-soft" : "text-fg",
      )}
    >
      {icon}
      {children}
    </Dropdown.Item>
  );
}

export function MenuLabel({ children }: { children: ReactNode }) {
  return (
    <Dropdown.Label className="px-2.5 pb-1 pt-1.5 text-[11px] font-medium uppercase tracking-wider text-muted">
      {children}
    </Dropdown.Label>
  );
}

export function MenuSeparator() {
  return <Dropdown.Separator className="-mx-1.5 my-1.5 h-px bg-white/[0.07]" />;
}

interface MenuCheckboxItemProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  children: ReactNode;
}

/** A toggle row that keeps the menu open so several can be flipped at once. */
export function MenuCheckboxItem({ checked, onChange, children }: MenuCheckboxItemProps) {
  return (
    <Dropdown.CheckboxItem
      checked={checked}
      onCheckedChange={onChange}
      onSelect={(event) => event.preventDefault()}
      className="mw-menu-item flex items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-[13px] text-fg outline-none data-[highlighted]:bg-white/10"
    >
      <span
        className={cn(
          "mw-checkbox flex size-4 items-center justify-center rounded-[5px] border",
          checked
            ? "mw-checked border-transparent bg-gradient-to-br from-[var(--mw-play-from)] to-[var(--mw-play-to)] text-white"
            : "border-white/20",
        )}
      >
        {checked && <Check className="size-3" strokeWidth={3} />}
      </span>
      {children}
    </Dropdown.CheckboxItem>
  );
}
