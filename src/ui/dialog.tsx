import * as React from 'react';
import { Dialog as BaseDialog } from '@base-ui/react/dialog';
import { cn } from '@/lib/utils.ts';

export const Dialog = BaseDialog.Root;
export const DialogTrigger = BaseDialog.Trigger;
export const DialogClose = BaseDialog.Close;

export function DialogContent({
    className,
    children,
    ...props
}: BaseDialog.Popup.Props & { children: React.ReactNode }) {
    return (
        <BaseDialog.Portal>
            <BaseDialog.Backdrop className="fixed inset-0 z-[90] bg-black/65 backdrop-blur-sm" />
            <BaseDialog.Popup
                className={cn(
                    'fixed left-1/2 top-1/2 z-[95] w-[calc(100%-32px)] max-w-[440px] -translate-x-1/2 -translate-y-1/2 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--bg-elevated)] p-5 shadow-2xl outline-none flex flex-col gap-3.5',
                    className
                )}
                {...props}
            >
                {children}
            </BaseDialog.Popup>
        </BaseDialog.Portal>
    );
}

export function DialogHeader({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
    return <div className={cn('flex flex-col gap-1', className)} {...props} />;
}

export function DialogTitle({ className, ...props }: BaseDialog.Title.Props) {
    return <BaseDialog.Title className={cn('m-0 text-lg font-semibold text-[var(--fg)]', className)} {...props} />;
}

export function DialogDescription({ className, ...props }: BaseDialog.Description.Props) {
    return <BaseDialog.Description className={cn('m-0 text-xs text-[var(--muted)]', className)} {...props} />;
}

export function DialogFooter({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
    return <div className={cn('flex items-center justify-end gap-2 pt-1', className)} {...props} />;
}
