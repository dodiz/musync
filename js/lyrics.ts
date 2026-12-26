// js/lyrics.ts - offline-only embedded & sibling .lrc lyrics parser and viewer
import { escapeHtml } from './utils.ts';

const LRC_TIME_RE = /\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g;

export interface LyricLine {
    time: number | null;
    text: string;
}

export interface ParsedLyrics {
    lines: LyricLine[];
    synced: boolean;
}

interface LyricsContainerEntry {
    container: HTMLElement;
    onSeek?: (time: number) => void;
}

export function parseLRC(text: string): ParsedLyrics {
    if (!text || typeof text !== 'string') return { lines: [], synced: false };

    const lines: LyricLine[] = [];
    let synced = false;

    for (const rawLine of text.split(/\r?\n/)) {
        const trimmed = rawLine.trim();
        if (!trimmed) continue;

        if (/^\[[a-z]+:/i.test(trimmed)) continue;

        const matches = [...trimmed.matchAll(LRC_TIME_RE)];
        if (matches.length > 0) {
            synced = true;
            const content = trimmed.replace(LRC_TIME_RE, '').trim();
            for (const m of matches) {
                const min = parseInt(m[1], 10) || 0;
                const sec = parseInt(m[2], 10) || 0;
                const fracRaw = m[3] || '0';
                const ms =
                    fracRaw.length === 3
                        ? parseInt(fracRaw, 10)
                        : parseInt(fracRaw, 10) * Math.pow(10, 3 - fracRaw.length);
                lines.push({ time: min * 60 + sec + ms / 1000, text: content || '♪' });
            }
        } else {
            lines.push({ time: null, text: trimmed });
        }
    }

    if (synced) {
        lines.sort((a, b) => (a.time ?? Infinity) - (b.time ?? Infinity));
    }

    return { lines, synced };
}

export class LyricsManager {
    _cache: Map<string, ParsedLyrics | null>;
    _currentTrackId: string | null;
    _currentLyrics: ParsedLyrics | null;
    _activeIndex: number;
    _containers: Set<LyricsContainerEntry>;

    constructor() {
        this._cache = new Map();
        this._currentTrackId = null;
        this._currentLyrics = null;
        this._activeIndex = -1;
        this._containers = new Set();
    }

    async loadForTrack(track: any): Promise<ParsedLyrics | null> {
        if (!track) {
            this._currentTrackId = null;
            this._currentLyrics = null;
            this._activeIndex = -1;
            this.renderAll();
            return null;
        }

        if (this._currentTrackId === track.id && this._currentLyrics !== null) {
            this.renderAll();
            return this._currentLyrics;
        }

        this._currentTrackId = track.id;
        this._activeIndex = -1;

        if (this._cache.has(track.id)) {
            this._currentLyrics = this._cache.get(track.id) ?? null;
            this.renderAll();
            return this._currentLyrics;
        }

        let raw: string | null = null;
        if (track.lrcPath) {
            try {
                raw = await window.electronAPI.readText(track.lrcPath);
            } catch (err) {
                console.warn('[lyrics] Failed to read sibling .lrc:', err);
            }
        }
        if (!raw && track.lyrics) {
            raw = track.lyrics;
        }

        const parsed = raw ? parseLRC(raw) : null;
        this._cache.set(track.id, parsed);
        if (this._currentTrackId === track.id) {
            this._currentLyrics = parsed;
            this.renderAll();
        }
        return parsed;
    }

    attachContainer(container: HTMLElement | null, onSeek?: (time: number) => void): () => void {
        if (!container) return () => {};
        const entry: LyricsContainerEntry = { container, onSeek };
        this._containers.add(entry);
        this._renderInto(entry);
        return () => {
            this._containers.delete(entry);
        };
    }

    clearCache(trackId: string | null = null): void {
        if (trackId) this._cache.delete(trackId);
        else this._cache.clear();
    }

    sync(currentTime: number): void {
        const lyrics = this._currentLyrics;
        if (!lyrics || !lyrics.synced || lyrics.lines.length === 0) return;

        let idx = -1;
        for (let i = 0; i < lyrics.lines.length; i++) {
            const t = lyrics.lines[i].time;
            if (t !== null && t <= currentTime + 0.08) idx = i;
            else if (t !== null && t > currentTime + 0.08) break;
        }

        if (idx === this._activeIndex) return;
        this._activeIndex = idx;

        for (const { container } of this._containers) {
            const lineEls = container.querySelectorAll('.lyric-line');
            lineEls.forEach((el, i) => {
                el.classList.toggle('active', i === idx);
                el.classList.toggle('past', idx !== -1 && i < idx);
            });
            const activeEl = idx >= 0 ? lineEls[idx] : null;
            if (activeEl) {
                activeEl.scrollIntoView({ behavior: 'smooth', block: 'center' });
            }
        }
    }

    renderAll(): void {
        for (const entry of this._containers) {
            this._renderInto(entry);
        }
    }

    _renderInto({ container, onSeek }: LyricsContainerEntry): void {
        const lyrics = this._currentLyrics;
        if (!lyrics || lyrics.lines.length === 0) {
            container.innerHTML =
                '<div class="lyrics-empty">No local lyrics found.<br><small>Embed lyrics tags or place a matching .lrc file next to the track.</small></div>';
            return;
        }

        container.innerHTML = lyrics.lines
            .map((line, i) => {
                const timeAttr = line.time !== null ? ` data-time="${line.time}"` : '';
                const cls = i === this._activeIndex ? ' active' : '';
                return `<p class="lyric-line${cls}"${timeAttr}>${escapeHtml(line.text)}</p>`;
            })
            .join('');

        if (onSeek && lyrics.synced) {
            container.querySelectorAll<HTMLElement>('.lyric-line[data-time]').forEach((el) => {
                el.addEventListener('click', () => {
                    const t = parseFloat(el.dataset.time || '');
                    if (Number.isFinite(t)) onSeek(t);
                });
            });
        }
    }
}

export const lyricsManager = new LyricsManager();
