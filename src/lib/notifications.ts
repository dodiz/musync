export interface ToastItem {
    id: number;
    message: string;
    isError: boolean;
    duration: number;
}

type ToastListener = (toast: ToastItem) => void;

const listeners = new Set<ToastListener>();
let nextId = 1;

export function subscribeNotifications(listener: ToastListener): () => void {
    listeners.add(listener);
    return () => {
        listeners.delete(listener);
    };
}

export function showNotification(message: string, options: string | { type?: string; duration?: number } = {}) {
    const opts = typeof options === 'string' ? { type: options } : options;
    const text = String(message);
    const isError =
        opts.type === 'error' || /\b(error|failed|failure|could not|couldn't|cannot|unable|unavailable)\b/i.test(text);

    const toast: ToastItem = {
        id: nextId++,
        message: text,
        isError,
        duration: opts.duration ?? (isError ? 6000 : 2500),
    };

    for (const fn of listeners) {
        try {
            fn(toast);
        } catch {
            // ignore
        }
    }
}
