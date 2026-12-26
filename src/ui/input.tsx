import * as React from 'react';
import { cn } from '@/lib/utils.ts';

export const Input = React.forwardRef<HTMLInputElement, React.InputHTMLAttributes<HTMLInputElement>>(
  ({ className, ...props }, ref) => (
    <input
      ref={ref}
      className={cn(
        'w-full rounded-app-sm border border-border bg-card px-3 py-2 text-body text-fg placeholder:text-muted outline-none focus:border-primary disabled:opacity-50',
        className
      )}
      {...props}
    />
  )
);
Input.displayName = 'Input';
