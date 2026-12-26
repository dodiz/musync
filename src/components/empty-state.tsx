import * as React from 'react';
import { cn } from '@/lib/utils.ts';

export interface EmptyStateProps {
  icon?: React.ReactNode;
  title?: string;
  description?: string;
  actions?: React.ReactNode;
  className?: string;
}

export function EmptyState({ icon, title, description, actions, className }: EmptyStateProps) {
  return (
    <div
      className={cn(
        'flex flex-col items-center justify-center gap-3 rounded-app border border-dashed border-border bg-card/40 px-6 py-14 text-center',
        className
      )}
    >
      {icon && <div className="text-muted">{icon}</div>}
      {title && <h3 className="m-0 text-base font-semibold text-fg">{title}</h3>}
      {description && <p className="m-0 max-w-md text-body text-muted">{description}</p>}
      {actions && <div className="mt-1 flex flex-wrap items-center justify-center gap-2">{actions}</div>}
    </div>
  );
}
