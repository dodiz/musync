// js/notifications.js - lightweight local toast notifications
import { SVG_CLOSE } from './icons.ts';

function getContainer() {
    let container = document.getElementById('toast-notifications');
    if (!container) {
        container = document.createElement('div');
        container.id = 'toast-notifications';
        document.body.appendChild(container);
    }
    return container;
}

export function showNotification(message: string, options: string | { type?: string; duration?: number } = {}) {
    const opts = typeof options === 'string' ? { type: options } : options;
    const container = getContainer();

    const el = document.createElement('div');
    el.className = 'download-task dismissible';

    const msg = document.createElement('div');
    msg.className = 'notification-message';
    msg.textContent = String(message);
    el.appendChild(msg);

    const isError =
        opts.type === 'error' ||
        /\b(error|failed|failure|could not|couldn't|cannot|unable|unavailable)\b/i.test(String(message));

    if (isError) el.classList.add('toast-error');

    let dismissed = false;
    const dismiss = () => {
        if (dismissed) return;
        dismissed = true;
        el.style.animation = 'slide-out 0.2s cubic-bezier(0.23, 1, 0.32, 1) forwards';
        setTimeout(() => el.remove(), 220);
    };

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'notification-close';
    closeBtn.setAttribute('aria-label', 'Dismiss');
    closeBtn.innerHTML = SVG_CLOSE(16);
    closeBtn.addEventListener('click', dismiss);
    el.appendChild(closeBtn);

    container.appendChild(el);
    setTimeout(dismiss, opts.duration ?? (isError ? 6000 : 2500));
}
