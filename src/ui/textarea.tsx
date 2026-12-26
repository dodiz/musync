import * as React from 'react';
import { cn } from '@/lib/utils.ts';

export const Textarea = React.forwardRef<HTMLTextAreaElement, React.TextareaHTMLAttributes<HTMLTextAreaElement>>(
  ({ className, ...props }, ref) => (
    <textarea
      ref={ref}
      className={cn(
        'w-full min-h-[76px] resize-y rounded-app-sm border border-border bg-card px-3 py-2 text-body text-fg placeholder:text-muted outline-none focus:border-primary disabled:opacity-50',
        className
      )}
      {...props}
    />
  )
);
Textarea.displayName = 'Textarea';
