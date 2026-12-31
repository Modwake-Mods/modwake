import { Loader2 } from "lucide-react";
import type { ReactNode } from "react";

export function Spinner() {
  return (
    <div className="flex h-full items-center justify-center py-20 text-muted">
      <Loader2 className="size-6 animate-spin" />
    </div>
  );
}

interface EmptyStateProps {
  title: string;
  hint?: string;
  action?: ReactNode;
}

export function EmptyState({ title, hint, action }: EmptyStateProps) {
  return (
    <div className="flex flex-col items-center gap-2 py-24 text-center">
      <p className="text-base font-medium text-fg">{title}</p>
      {hint && <p className="max-w-sm text-sm text-muted">{hint}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  );
}
