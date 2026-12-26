import * as React from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from '@/lib/utils.ts';

export const buttonVariants = cva(
    'inline-flex items-center justify-center gap-2 whitespace-nowrap cursor-pointer font-medium transition-[background-color,color,border-color,opacity,transform] duration-150 disabled:opacity-45 disabled:cursor-not-allowed focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--primary)]',
    {
        variants: {
            variant: {
                primary: 'bg-[var(--primary)] text-[var(--primary-fg)] border border-transparent hover:opacity-90',
                secondary:
                    'bg-[var(--card)] text-[var(--fg)] border border-[var(--border)] hover:bg-[var(--card-hover)]',
                danger: 'bg-red-500/12 text-[var(--danger)] border border-red-500/25 hover:bg-red-500/20',
                ghost: 'bg-transparent text-[var(--muted)] border border-transparent hover:bg-[var(--card-hover)] hover:text-[var(--fg)]',
                circle: 'bg-[var(--primary)] text-[var(--primary-fg)] rounded-full border-0 hover:scale-105',
            },
            size: {
                default: 'h-9 px-3.5 rounded-[var(--radius-sm)] text-[13px]',
                sm: 'h-7.5 px-2.5 rounded-[var(--radius-sm)] text-xs',
                icon: 'size-[34px] rounded-full p-0 shrink-0',
                'icon-sm': 'size-7 rounded-full p-0 shrink-0',
                circle: 'size-[38px] rounded-full p-0 shrink-0',
                'circle-lg': 'size-14 rounded-full p-0 shrink-0',
            },
        },
        defaultVariants: {
            variant: 'secondary',
            size: 'default',
        },
    }
);

export interface ButtonProps
    extends React.ButtonHTMLAttributes<HTMLButtonElement>, VariantProps<typeof buttonVariants> {
    active?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
    ({ className, variant, size, active, type = 'button', ...props }, ref) => (
        <button
            ref={ref}
            type={type}
            className={cn(buttonVariants({ variant, size }), active && 'text-[var(--primary)]', className)}
            {...props}
        />
    )
);
Button.displayName = 'Button';
