// js/utils.ts - local-only utility helpers
export { createModal } from './modal.ts';

export const REPEAT_MODE = {
    OFF: 'off',
    ALL: 'all',
    ONE: 'one',
} as const;

export type RepeatMode = (typeof REPEAT_MODE)[keyof typeof REPEAT_MODE];

export const trackDataStore = new WeakMap<object, any>();

export function escapeHtml(str: unknown): string {
    return String(str ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

export function formatTime(seconds: unknown): string {
    const s = Math.max(0, Math.floor(Number(seconds) || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const rem = s % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
    return `${m}:${String(rem).padStart(2, '0')}`;
}

export function formatBytes(bytes: unknown): string {
    const n = Number(bytes) || 0;
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function debounce<T extends (...args: any[]) => any>(fn: T, delay = 150) {
    let timer: ReturnType<typeof setTimeout> | null = null;
    return (...args: Parameters<T>) => {
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => fn(...args), delay);
    };
}

export function getTrackTitle(track: any): string {
    return track?.title || 'Unknown Track';
}

export function getTrackArtists(track: any): string {
    if (Array.isArray(track?.artists) && track.artists.length > 0) {
        return track.artists
            .map((a: any) => (typeof a === 'string' ? a : a?.name))
            .filter(Boolean)
            .join(', ');
    }
    return track?.artist?.name || 'Unknown Artist';
}

export function getAlbumCover(item: any): string {
    return item?.album?.cover || item?.cover || '/images/cover-placeholder.svg';
}

export function positionMenu(menu: HTMLElement | null, x: number, y: number): void {
    if (!menu) return;
    menu.style.display = 'block';
    const rect = menu.getBoundingClientRect();
    const maxX = window.innerWidth - rect.width - 8;
    const maxY = window.innerHeight - rect.height - 8;
    menu.style.left = `${Math.max(8, Math.min(x, maxX))}px`;
    menu.style.top = `${Math.max(8, Math.min(y, maxY))}px`;
}

export function downloadJsonFile(filename: string, data: unknown): void {
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}
