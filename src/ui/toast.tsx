import { useEffect, useState } from 'react';
import { X } from 'lucide-react';
import { subscribeNotifications, type ToastItem } from '@/lib/notifications.ts';
import { cn } from '@/lib/utils.ts';

export function ToastViewport() {
    const [toasts, setToasts] = useState<ToastItem[]>([]);

    useEffect(() => {
        const timers = new Map<number, ReturnType<typeof setTimeout>>();
        const unsub = subscribeNotifications((toast) => {
            setToasts((prev) => [...prev, toast]);
            const timer = setTimeout(() => {
                setToasts((prev) => prev.filter((t) => t.id !== toast.id));
                timers.delete(toast.id);
            }, toast.duration);
            timers.set(toast.id, timer);
        });
        return () => {
            unsub();
            for (const t of timers.values()) clearTimeout(t);
            timers.clear();
        };
    }, []);

    const dismiss = (id: number) => setToasts((prev) => prev.filter((t) => t.id !== id));

    if (toasts.length === 0) return null;

    return (
        <div
            aria-live="polite"
            className="fixed bottom-[96px] right-5 z-[120] flex w-[320px] max-w-[calc(100vw-32px)] flex-col gap-2 pointer-events-none"
        >
            {toasts.map((toast) => (
                <div
                    key={toast.id}
                    className={cn(
                        'pointer-events-auto flex items-center justify-between gap-2.5 rounded-[var(--radius-sm)] border border-[var(--border)] bg-[var(--bg-elevated)] px-3.5 py-2.5 text-[13px] text-[var(--fg)] shadow-xl',
                        toast.isError && 'border-red-500/40 bg-red-950/90 text-red-100'
                    )}
                >
                    <span className="min-w-0 break-words">{toast.message}</span>
                    <button
                        type="button"
                        onClick={() => dismiss(toast.id)}
                        aria-label="Dismiss"
                        className="shrink-0 cursor-pointer rounded p-0.5 text-[var(--muted)] hover:bg-white/10 hover:text-[var(--fg)]"
                    >
                        <X size={14} />
                    </button>
                </div>
            ))}
        </div>
    );
}
