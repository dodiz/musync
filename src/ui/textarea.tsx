import * as React from 'react';
import { cn } from '@/lib/utils.ts';

export const Textarea = React.forwardRef<HTMLTextAreaElement, React.TextareaHTMLAttributes<HTMLTextAreaElement>>(
    ({ className, ...props }, ref) => (
        <textarea
            ref={ref}
            className={cn(
                'w-full min-h-[76px] resize-y rounded-[var(--radius-sm)] border border-[var(--border)] bg-[var(--card)] px-3 py-2 text-[13px] text-[var(--fg)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--primary)] disabled:opacity-50',
                className
            )}
            {...props}
        />
    )
);
Textarea.displayName = 'Textarea';
