import * as React from 'react';
import { cn } from '@/lib/utils.ts';

export const Input = React.forwardRef<HTMLInputElement, React.InputHTMLAttributes<HTMLInputElement>>(
    ({ className, ...props }, ref) => (
        <input
            ref={ref}
            className={cn(
                'w-full rounded-[var(--radius-sm)] border border-[var(--border)] bg-[var(--card)] px-3 py-2 text-[13px] text-[var(--fg)] placeholder:text-[var(--muted)] outline-none focus:border-[var(--primary)] disabled:opacity-50',
                className
            )}
            {...props}
        />
    )
);
Input.displayName = 'Input';
