// js/storage.ts - local-only preferences (themes, fonts, EQ, DSP, visualizer, playback)

function readJSON<T>(key: string, fallback: T): T {
    try {
        const raw = localStorage.getItem(key);
        return raw ? (JSON.parse(raw) as T) : fallback;
    } catch {
        return fallback;
    }
}

function writeJSON(key: string, value: unknown): void {
    try {
        localStorage.setItem(key, JSON.stringify(value));
    } catch {
        // ignore quota errors
    }
}

function readBool(key: string, defaultValue: boolean): boolean {
    try {
        const val = localStorage.getItem(key);
        return val === null ? defaultValue : val === 'true';
    } catch {
        return defaultValue;
    }
}

function writeBool(key: string, value: boolean): void {
    try {
        localStorage.setItem(key, value ? 'true' : 'false');
    } catch {
        // ignore
    }
}

function readNum(key: string, defaultValue: number): number {
    try {
        const val = localStorage.getItem(key);
        const parsed = val === null ? NaN : parseFloat(val);
        return Number.isFinite(parsed) ? parsed : defaultValue;
    } catch {
        return defaultValue;
    }
}

function writeNum(key: string, value: number): void {
    try {
        localStorage.setItem(key, String(value));
    } catch {
        // ignore
    }
}

export const themeManager = {
    STORAGE_KEY: 'player-theme',
    THEMES: ['system', 'dark', 'light', 'oled', 'midnight', 'rose', 'ocean', 'forest'],

    getTheme(): string {
        try {
            const val = localStorage.getItem(this.STORAGE_KEY) || 'dark';
            return this.THEMES.includes(val) ? val : 'dark';
        } catch {
            return 'dark';
        }
    },

    resolveTheme(theme?: string): string {
        const t = theme ?? this.getTheme();
        if (t === 'system') {
            return window.matchMedia?.('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
        }
        return t;
    },

    setTheme(theme: string): void {
        try {
            localStorage.setItem(this.STORAGE_KEY, theme);
        } catch {
            // ignore
        }
        this.applyTheme(theme);
    },

    applyTheme(theme?: string): void {
        const resolved = this.resolveTheme(theme ?? this.getTheme());
        const map: Record<string, string> = {
            dark: 'dark',
            light: 'white',
            oled: 'oled',
            midnight: 'ocean',
            rose: 'rose',
            ocean: 'ocean',
            forest: 'forest',
        };
        document.documentElement.setAttribute('data-theme', map[resolved] || 'dark');
    },
};

export const fontSettings = {
    STORAGE_KEY: 'player-font',
    FONTS: [
        {
            id: 'inter',
            label: 'Inter (bundled)',
            family: "'Inter Variable', system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif",
        },
        {
            id: 'system',
            label: 'System UI',
            family: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
        },
        { id: 'monospace', label: 'Monospace', family: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace' },
        { id: 'serif', label: 'Serif', family: 'ui-serif, Georgia, Cambria, serif' },
    ],

    getFont(): string {
        try {
            const val = localStorage.getItem(this.STORAGE_KEY);
            return val && this.FONTS.some((f) => f.id === val) ? val : 'inter';
        } catch {
            return 'inter';
        }
    },

    setFont(fontId: string): void {
        try {
            localStorage.setItem(this.STORAGE_KEY, fontId);
        } catch {
            // ignore
        }
        this.applyFont(fontId);
    },

    applyFont(fontId?: string): void {
        const entry = this.FONTS.find((f) => f.id === (fontId ?? this.getFont())) || this.FONTS[0];
        document.documentElement.style.setProperty('--font-sans', entry.family);
        document.body.style.fontFamily = entry.family;
    },
};

export const dynamicColorSettings = {
    isEnabled: () => readBool('dynamic-color-enabled', true),
    setEnabled: (v: boolean) => writeBool('dynamic-color-enabled', v),
};

export const disableBlurEffectsSettings = {
    ROOT_CLASS: 'disable-blur-effects',
    isEnabled: () => readBool('disable-blur-effects', false),
    setEnabled(v: boolean) {
        writeBool('disable-blur-effects', v);
        this.apply(v);
    },
    apply(v?: boolean) {
        document.documentElement.classList.toggle(this.ROOT_CLASS, Boolean(v ?? this.isEnabled()));
    },
};

export const waveformSettings = {
    isEnabled: () => readBool('waveform-enabled', true),
    setEnabled: (v: boolean) => writeBool('waveform-enabled', v),
};

export const replayGainSettings = {
    getMode(): string {
        try {
            return localStorage.getItem('replaygain-mode') || 'off';
        } catch {
            return 'off';
        }
    },
    setMode(mode: string): void {
        try {
            localStorage.setItem('replaygain-mode', mode);
        } catch {
            // ignore
        }
    },
    getPreamp: () => readNum('replaygain-preamp', 0),
    setPreamp: (db: number) => writeNum('replaygain-preamp', Math.max(-15, Math.min(15, Number(db) || 0))),
};

export const monoAudioSettings = {
    isEnabled: () => readBool('mono-audio-enabled', false),
    setEnabled: (v: boolean) => writeBool('mono-audio-enabled', v),
};

export const exponentialVolumeSettings = {
    isEnabled: () => readBool('exponential-volume-enabled', true),
    setEnabled: (v: boolean) => writeBool('exponential-volume-enabled', v),
    applyCurve(value: number): number {
        const v = Math.max(0, Math.min(1, value));
        return this.isEnabled() ? v * v * v : v;
    },
    inverseCurve(value: number): number {
        const v = Math.max(0, Math.min(1, value));
        return this.isEnabled() ? Math.cbrt(v) : v;
    },
};

export const crossfadeSettings = {
    isEnabled: () => readBool('crossfade-enabled', false),
    setEnabled: (v: boolean) => writeBool('crossfade-enabled', v),
    getDuration: () => Math.max(1, Math.min(12, readNum('crossfade-duration', 5))),
    setDuration: (s: number) => {
        const n = Number(s);
        writeNum('crossfade-duration', Math.max(1, Math.min(12, Number.isFinite(n) ? n : 5)));
    },
};

export const silenceRemovalSettings = {
    isEnabled: () => readBool('silence-removal-enabled', false),
    setEnabled: (v: boolean) => writeBool('silence-removal-enabled', v),
};

export const playbackSettings = {
    getVolume: () => Math.max(0, Math.min(1, readNum('player-volume', 0.85))),
    setVolume: (v: number) => writeNum('player-volume', Math.max(0, Math.min(1, Number(v) || 0))),
    getSpeed: () => Math.max(0.25, Math.min(3, readNum('player-speed', 1))),
    setSpeed: (v: number) => writeNum('player-speed', Math.max(0.25, Math.min(3, Number(v) || 1))),
    getRepeat(): string {
        try {
            return localStorage.getItem('player-repeat') || 'off';
        } catch {
            return 'off';
        }
    },
    setRepeat(v: string): void {
        try {
            localStorage.setItem('player-repeat', v);
        } catch {
            // ignore
        }
    },
    isShuffle: () => readBool('player-shuffle', false),
    setShuffle: (v: boolean) => writeBool('player-shuffle', v),
};

export const equalizerSettings = {
    MIN_BANDS: 3,
    MAX_BANDS: 32,

    isEnabled: () => readBool('eq-enabled', false),
    setEnabled: (v: boolean) => writeBool('eq-enabled', v),

    getBandCount: () => Math.max(3, Math.min(32, Math.round(readNum('eq-band-count', 10)))),
    setBandCount: (n: number) => writeNum('eq-band-count', Math.max(3, Math.min(32, Math.round(Number(n) || 10)))),

    getFreqRange: () => readJSON<{ min: number; max: number }>('eq-freq-range', { min: 31, max: 16000 }),
    getRange: () => readJSON<{ min: number; max: number }>('eq-freq-range', { min: 31, max: 16000 }),
    setFreqRange: (min: number, max: number) =>
        writeJSON('eq-freq-range', { min: Number(min) || 31, max: Number(max) || 16000 }),

    getPreamp: () => readNum('eq-preamp', 0),
    setPreamp: (db: number) => writeNum('eq-preamp', Math.max(-20, Math.min(20, Number(db) || 0))),

    getPreset(): string {
        try {
            return localStorage.getItem('eq-preset') || 'flat';
        } catch {
            return 'flat';
        }
    },
    setPreset(key: string): void {
        try {
            localStorage.setItem('eq-preset', key);
        } catch {
            // ignore
        }
    },

    getGains(count?: number): number[] {
        const c = count ?? this.getBandCount();
        const stored = readJSON<number[] | null>('eq-gains', null);
        if (Array.isArray(stored) && stored.length === c) return stored.map((v) => Number(v) || 0);
        if (Array.isArray(stored) && stored.length > 0) return this.interpolateGains(stored, c);
        return Array.from({ length: c }, () => 0);
    },
    setGains: (gains: number[]) => writeJSON('eq-gains', gains),

    getCustomFrequencies(count?: number): number[] | null {
        const c = count ?? this.getBandCount();
        const stored = readJSON<number[] | null>('eq-custom-freqs', null);
        return Array.isArray(stored) && stored.length === c ? stored : null;
    },
    setCustomFrequencies: (freqs: number[]) => writeJSON('eq-custom-freqs', freqs),

    getBandTypes(count?: number): string[] {
        const c = count ?? this.getBandCount();
        const stored = readJSON<string[] | null>('eq-band-types', null);
        return Array.isArray(stored) && stored.length === c ? stored : Array.from({ length: c }, () => 'peaking');
    },
    setBandTypes: (types: string[]) => writeJSON('eq-band-types', types),

    getBandQs(count?: number): number[] {
        const c = count ?? this.getBandCount();
        const stored = readJSON<number[] | null>('eq-band-qs', null);
        return Array.isArray(stored) && stored.length === c ? stored : Array.from({ length: c }, () => 1.4);
    },
    setBandQs: (qs: number[]) => writeJSON('eq-band-qs', qs),

    getBandChannels(count?: number): string[] {
        const c = count ?? this.getBandCount();
        const stored = readJSON<string[] | null>('eq-band-channels', null);
        return Array.isArray(stored) && stored.length === c ? stored : Array.from({ length: c }, () => 'stereo');
    },
    setBandChannels: (channels: string[]) => writeJSON('eq-band-channels', channels),

    // Graphic EQ
    isGraphicEqEnabled: () => readBool('geq-enabled', false),
    setGraphicEqEnabled: (v: boolean) => writeBool('geq-enabled', v),
    getGraphicEqBandCount: () => Math.max(3, Math.min(32, Math.round(readNum('geq-band-count', 10)))),
    setGraphicEqBandCount: (n: number) =>
        writeNum('geq-band-count', Math.max(3, Math.min(32, Math.round(Number(n) || 10)))),
    getGraphicEqFreqRange: () => readJSON<{ min: number; max: number }>('geq-freq-range', { min: 31, max: 16000 }),
    setGraphicEqFreqRange: (min: number, max: number) =>
        writeJSON('geq-freq-range', { min: Number(min) || 31, max: Number(max) || 16000 }),
    getGraphicEqPreamp: () => readNum('geq-preamp', 0),
    setGraphicEqPreamp: (db: number) => writeNum('geq-preamp', Math.max(-20, Math.min(20, Number(db) || 0))),
    getGraphicEqGains(count?: number): number[] {
        const c = count ?? this.getGraphicEqBandCount();
        const stored = readJSON<number[] | null>('geq-gains', null);
        if (Array.isArray(stored) && stored.length === c) return stored.map((v) => Number(v) || 0);
        if (Array.isArray(stored) && stored.length > 0) return this.interpolateGains(stored, c);
        return Array.from({ length: c }, () => 0);
    },
    setGraphicEqGains: (gains: number[]) => writeJSON('geq-gains', gains),

    interpolateGains(oldGains: number[], newCount: number): number[] {
        if (!Array.isArray(oldGains) || oldGains.length === 0) return Array.from({ length: newCount }, () => 0);
        if (oldGains.length === newCount) return [...oldGains];
        if (oldGains.length === 1) return Array.from({ length: newCount }, () => oldGains[0]);
        const result: number[] = [];
        for (let i = 0; i < newCount; i++) {
            const pos = (i / Math.max(1, newCount - 1)) * (oldGains.length - 1);
            const lo = Math.floor(pos);
            const hi = Math.min(oldGains.length - 1, lo + 1);
            const t = pos - lo;
            result.push(oldGains[lo] * (1 - t) + oldGains[hi] * t);
        }
        return result;
    },
};

export const binauralDspSettings = {
    isEnabled: () => readBool('binaural-enabled', false),
    setEnabled: (v: boolean) => writeBool('binaural-enabled', v),
    getCrossfeedEnabled: () => readBool('binaural-crossfeed-enabled', true),
    setCrossfeedEnabled: (v: boolean) => writeBool('binaural-crossfeed-enabled', v),
    getCrossfeedLevel(): 'low' | 'medium' | 'high' {
        try {
            const val = localStorage.getItem('binaural-crossfeed-level');
            return val === 'low' || val === 'medium' || val === 'high' ? val : 'medium';
        } catch {
            return 'medium';
        }
    },
    setCrossfeedLevel(v: 'low' | 'medium' | 'high'): void {
        try {
            localStorage.setItem('binaural-crossfeed-level', v);
        } catch {
            // ignore
        }
    },
    getHrtfPreset(): 'intimate' | 'studio' | 'wide' {
        try {
            const val = localStorage.getItem('binaural-hrtf-preset');
            return val === 'intimate' || val === 'studio' || val === 'wide' ? val : 'studio';
        } catch {
            return 'studio';
        }
    },
    setHrtfPreset(p: 'intimate' | 'studio' | 'wide'): void {
        try {
            localStorage.setItem('binaural-hrtf-preset', p);
        } catch {
            // ignore
        }
    },
    getWideningEnabled: () => readBool('binaural-widening-enabled', false),
    setWideningEnabled: (v: boolean) => writeBool('binaural-widening-enabled', v),
    getWideningAmount: () => readNum('binaural-widening-amount', 0.3),
    setWideningAmount: (v: number) => writeNum('binaural-widening-amount', v),
};

export const visualizerSettings = {
    isEnabled: () => readBool('visualizer-enabled', true),
    setEnabled: (v: boolean) => writeBool('visualizer-enabled', v),
    getPreset(): string {
        try {
            return localStorage.getItem('visualizer-preset') || 'lcd';
        } catch {
            return 'lcd';
        }
    },
    setPreset(p: string): void {
        try {
            localStorage.setItem('visualizer-preset', p);
        } catch {
            // ignore
        }
    },
    getMode(): string {
        try {
            return localStorage.getItem('visualizer-mode') || 'blended';
        } catch {
            return 'blended';
        }
    },
    setMode(m: string): void {
        try {
            localStorage.setItem('visualizer-mode', m);
        } catch {
            // ignore
        }
    },
    getSensitivity: () => readNum('visualizer-sensitivity', 1.0),
    setSensitivity: (v: number) => writeNum('visualizer-sensitivity', v),
    getDimAmount: () => readNum('visualizer-dim-amount', 0.3),
    setDimAmount: (v: number) => writeNum('visualizer-dim-amount', v),
    isSmartIntensityEnabled: () => readBool('visualizer-smart-intensity', true),
    setSmartIntensityEnabled: (v: boolean) => writeBool('visualizer-smart-intensity', v),
    isButterchurnCycleEnabled: () => readBool('butterchurn-cycle', true),
    setButterchurnCycleEnabled: (v: boolean) => writeBool('butterchurn-cycle', v),
    isButterchurnRandomizeEnabled: () => readBool('butterchurn-randomize', true),
    setButterchurnRandomizeEnabled: (v: boolean) => writeBool('butterchurn-randomize', v),
    getButterchurnCycleDuration: () => readNum('butterchurn-cycle-duration', 25),
    setButterchurnCycleDuration: (v: number) => writeNum('butterchurn-cycle-duration', v),
};

export const sidebarSettings = {
    isCollapsed: () => readBool('sidebar-collapsed', false),
    setCollapsed: (v: boolean) => writeBool('sidebar-collapsed', v),
};
