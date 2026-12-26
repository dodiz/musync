// js/waveform.js - offline Web Audio peak extraction and progress waveform renderer

export class WaveformGenerator {
    _cache: Map<string, Float32Array>;
    _decodeCtx: AudioContext | null;
    _peaks: Float32Array | null;
    _currentTrackId: string | null;

    constructor() {
        this._cache = new Map();
        this._decodeCtx = null;
        this._peaks = null;
        this._currentTrackId = null;
    }

    _getContext() {
        if (!this._decodeCtx) {
            const Ctx = window.AudioContext || window.webkitAudioContext;
            if (Ctx) this._decodeCtx = new Ctx();
        }
        return this._decodeCtx;
    }

    async loadFromFile(track: any, bars = 120): Promise<Float32Array | null> {
        if (!track?.filePath || !track?.id) {
            this._peaks = null;
            this._currentTrackId = null;
            return null;
        }
        if (this._cache.has(track.id)) {
            this._peaks = this._cache.get(track.id) ?? null;
            this._currentTrackId = track.id;
            return this._peaks;
        }

        // Skip huge files (>150MB) to keep memory snappy
        if ((track.size || 0) > 150 * 1024 * 1024) {
            this._peaks = null;
            this._currentTrackId = track.id;
            return null;
        }

        try {
            const ctx = this._getContext();
            if (!ctx) return null;
            const bytes = await window.electronAPI.readBytes(track.filePath);
            const buf = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
            const audioBuffer = await ctx.decodeAudioData(buf);
            const raw = audioBuffer.getChannelData(0);
            const blockSize = Math.max(1, Math.floor(raw.length / bars));
            const peaks = new Float32Array(bars);
            let max = 0;

            for (let i = 0; i < bars; i++) {
                let sum = 0;
                const start = i * blockSize;
                const end = Math.min(raw.length, start + blockSize);
                for (let j = start; j < end; j++) {
                    const v = Math.abs(raw[j]);
                    if (v > sum) sum = v;
                }
                peaks[i] = sum;
                if (sum > max) max = sum;
            }

            if (max > 0) {
                for (let i = 0; i < bars; i++) peaks[i] /= max;
            }

            if (this._cache.size > 40) {
                const oldest = this._cache.keys().next().value;
                if (oldest !== undefined) this._cache.delete(oldest);
            }
            this._cache.set(track.id, peaks);
            this._peaks = peaks;
            this._currentTrackId = track.id;
            return peaks;
        } catch {
            this._peaks = null;
            this._currentTrackId = track.id;
            return null;
        }
    }

    draw(canvas: HTMLCanvasElement | null, progress = 0) {
        if (!canvas) return;
        const ctx = canvas.getContext('2d');
        if (!ctx) return;
        const dpr = window.devicePixelRatio || 1;
        const rect = canvas.getBoundingClientRect();
        const w = Math.max(1, Math.floor(rect.width));
        const h = Math.max(1, Math.floor(rect.height));

        if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
            canvas.width = w * dpr;
            canvas.height = h * dpr;
        }

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, w, h);

        const peaks = this._peaks;
        if (!peaks || peaks.length === 0) return;

        const barW = w / peaks.length;
        const gap = Math.max(1, barW * 0.3);
        const styles = getComputedStyle(document.documentElement);
        const activeColor = styles.getPropertyValue('--primary').trim() || '#ffffff';
        const idleColor = 'rgba(255,255,255,0.22)';

        for (let i = 0; i < peaks.length; i++) {
            const x = i * barW;
            const barH = Math.max(2, peaks[i] * (h - 2));
            const y = (h - barH) / 2;
            const ratio = i / peaks.length;
            ctx.fillStyle = ratio <= progress ? activeColor : idleColor;
            ctx.fillRect(x, y, Math.max(1, barW - gap), barH);
        }
    }

    clear() {
        this._peaks = null;
        this._currentTrackId = null;
    }
}

export const waveformGenerator = new WaveformGenerator();
