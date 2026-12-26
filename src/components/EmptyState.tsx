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
                'flex flex-col items-center justify-center gap-3 rounded-[var(--radius)] border border-dashed border-[var(--border)] bg-[var(--card)]/40 px-6 py-14 text-center',
                className
            )}
        >
            {icon && <div className="text-[var(--muted)]">{icon}</div>}
            {title && <h3 className="m-0 text-base font-semibold text-[var(--fg)]">{title}</h3>}
            {description && <p className="m-0 max-w-md text-[13px] text-[var(--muted)]">{description}</p>}
            {actions && <div className="mt-1 flex flex-wrap items-center justify-center gap-2">{actions}</div>}
        </div>
    );
}
