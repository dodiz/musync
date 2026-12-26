// js/storage.js - local-only preferences (themes, fonts, EQ, DSP, visualizer, playback)

function readJSON(key, fallback) {
    try {
        const raw = localStorage.getItem(key);
        return raw ? JSON.parse(raw) : fallback;
    } catch {
        return fallback;
    }
}

function writeJSON(key, value) {
    try {
        localStorage.setItem(key, JSON.stringify(value));
    } catch {
        // ignore quota errors
    }
}

function readBool(key, defaultValue) {
    try {
        const val = localStorage.getItem(key);
        return val === null ? defaultValue : val === 'true';
    } catch {
        return defaultValue;
    }
}

function writeBool(key, value) {
    try {
        localStorage.setItem(key, value ? 'true' : 'false');
    } catch {
        // ignore
    }
}

function readNum(key, defaultValue) {
    try {
        const val = localStorage.getItem(key);
        const parsed = val === null ? NaN : parseFloat(val);
        return Number.isFinite(parsed) ? parsed : defaultValue;
    } catch {
        return defaultValue;
    }
}

function writeNum(key, value) {
    try {
        localStorage.setItem(key, String(value));
    } catch {
        // ignore
    }
}

export const themeManager = {
    STORAGE_KEY: 'player-theme',
    CUSTOM_CSS_KEY: 'custom_theme_css',
    THEMES: ['system', 'dark', 'light', 'oled', 'midnight', 'rose', 'ocean', 'forest', 'custom'],

    getTheme() {
        try {
            return localStorage.getItem(this.STORAGE_KEY) || 'dark';
        } catch {
            return 'dark';
        }
    },

    resolveTheme(theme = this.getTheme()) {
        if (theme === 'system') {
            return window.matchMedia?.('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
        }
        return theme;
    },

    setTheme(theme) {
        try {
            localStorage.setItem(this.STORAGE_KEY, theme);
        } catch {
            // ignore
        }
        this.applyTheme(theme);
    },

    applyTheme(theme = this.getTheme()) {
        const resolved = this.resolveTheme(theme);
        const map = { dark: 'dark', light: 'white', oled: 'oled', midnight: 'ocean', rose: 'rose', ocean: 'ocean', forest: 'forest', custom: 'custom' };
        document.documentElement.setAttribute('data-theme', map[resolved] || resolved);
        const existing = document.getElementById('custom-theme-style');
        if (theme === 'custom') {
            const css = this.getCustomCss();
            if (css) {
                const el = existing || document.createElement('style');
                el.id = 'custom-theme-style';
                el.textContent = css;
                if (!existing) document.head.appendChild(el);
            }
        } else if (existing) {
            existing.remove();
        }
    },

    getCustomCss() {
        try {
            return localStorage.getItem(this.CUSTOM_CSS_KEY) || '';
        } catch {
            return '';
        }
    },

    setCustomCss(css) {
        try {
            localStorage.setItem(this.CUSTOM_CSS_KEY, css || '');
        } catch {
            // ignore
        }
        if (this.getTheme() === 'custom') this.applyTheme('custom');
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

    getFont() {
        try {
            const val = localStorage.getItem(this.STORAGE_KEY);
            return val && this.FONTS.some((f) => f.id === val) ? val : 'inter';
        } catch {
            return 'inter';
        }
    },

    setFont(fontId) {
        try {
            localStorage.setItem(this.STORAGE_KEY, fontId);
        } catch {
            // ignore
        }
        this.applyFont(fontId);
    },

    applyFont(fontId = this.getFont()) {
        const entry = this.FONTS.find((f) => f.id === fontId) || this.FONTS[0];
        document.documentElement.style.setProperty('--font-sans', entry.family);
        document.body.style.fontFamily = entry.family;
    },
};

export const dynamicColorSettings = {
    isEnabled: () => readBool('dynamic-color-enabled', true),
    setEnabled: (v) => writeBool('dynamic-color-enabled', v),
};

export const disableBlurEffectsSettings = {
    ROOT_CLASS: 'disable-blur-effects',
    isEnabled: () => readBool('disable-blur-effects', false),
    setEnabled(v) {
        writeBool('disable-blur-effects', v);
        this.apply(v);
    },
    apply(v = this.isEnabled()) {
        document.documentElement.classList.toggle(this.ROOT_CLASS, Boolean(v));
    },
};

export const waveformSettings = {
    isEnabled: () => readBool('waveform-enabled', true),
    setEnabled: (v) => writeBool('waveform-enabled', v),
};

export const replayGainSettings = {
    getMode() {
        try {
            return localStorage.getItem('replaygain-mode') || 'off';
        } catch {
            return 'off';
        }
    },
    setMode(mode) {
        try {
            localStorage.setItem('replaygain-mode', mode);
        } catch {
            // ignore
        }
    },
    getPreamp: () => readNum('replaygain-preamp', 0),
    setPreamp: (db) => writeNum('replaygain-preamp', Math.max(-15, Math.min(15, Number(db) || 0))),
};

export const monoAudioSettings = {
    isEnabled: () => readBool('mono-audio-enabled', false),
    setEnabled: (v) => writeBool('mono-audio-enabled', v),
};

export const exponentialVolumeSettings = {
    isEnabled: () => readBool('exponential-volume-enabled', true),
    setEnabled: (v) => writeBool('exponential-volume-enabled', v),
    applyCurve(value) {
        const v = Math.max(0, Math.min(1, value));
        return this.isEnabled() ? v * v * v : v;
    },
    inverseCurve(value) {
        const v = Math.max(0, Math.min(1, value));
        return this.isEnabled() ? Math.cbrt(v) : v;
    },
};

export const crossfadeSettings = {
    isEnabled: () => readBool('crossfade-enabled', false),
    setEnabled: (v) => writeBool('crossfade-enabled', v),
    getDuration: () => Math.max(1, Math.min(12, readNum('crossfade-duration', 5))),
    setDuration: (s) => writeNum('crossfade-duration', Math.max(1, Math.min(12, Number(s) || 5))),
};

export const silenceRemovalSettings = {
    isEnabled: () => readBool('silence-removal-enabled', false),
    setEnabled: (v) => writeBool('silence-removal-enabled', v),
};

export const playbackSettings = {
    getVolume: () => Math.max(0, Math.min(1, readNum('player-volume', 0.85))),
    setVolume: (v) => writeNum('player-volume', Math.max(0, Math.min(1, Number(v) || 0))),
    getSpeed: () => Math.max(0.25, Math.min(3, readNum('player-speed', 1))),
    setSpeed: (v) => writeNum('player-speed', Math.max(0.25, Math.min(3, Number(v) || 1))),
    getRepeat: () => {
        try {
            return localStorage.getItem('player-repeat') || 'off';
        } catch {
            return 'off';
        }
    },
    setRepeat: (v) => {
        try {
            localStorage.setItem('player-repeat', v);
        } catch {
            // ignore
        }
    },
    isShuffle: () => readBool('player-shuffle', false),
    setShuffle: (v) => writeBool('player-shuffle', v),
};

export const equalizerSettings = {
    MIN_BANDS: 3,
    MAX_BANDS: 32,

    isEnabled: () => readBool('eq-enabled', false),
    setEnabled: (v) => writeBool('eq-enabled', v),

    getBandCount: () => Math.max(3, Math.min(32, Math.round(readNum('eq-band-count', 10)))),
    setBandCount: (n) => writeNum('eq-band-count', Math.max(3, Math.min(32, Math.round(Number(n) || 10)))),

    getFreqRange: () => readJSON('eq-freq-range', { min: 31, max: 16000 }),
    getRange: () => readJSON('eq-freq-range', { min: 31, max: 16000 }),
    setFreqRange: (min, max) => writeJSON('eq-freq-range', { min: Number(min) || 31, max: Number(max) || 16000 }),

    getPreamp: () => readNum('eq-preamp', 0),
    setPreamp: (db) => writeNum('eq-preamp', Math.max(-20, Math.min(20, Number(db) || 0))),

    getPreset() {
        try {
            return localStorage.getItem('eq-preset') || 'flat';
        } catch {
            return 'flat';
        }
    },
    setPreset(key) {
        try {
            localStorage.setItem('eq-preset', key);
        } catch {
            // ignore
        }
    },

    getGains(count = this.getBandCount()) {
        const stored = readJSON('eq-gains', null);
        if (Array.isArray(stored) && stored.length === count) return stored.map((v) => Number(v) || 0);
        if (Array.isArray(stored) && stored.length > 0) return this.interpolateGains(stored, count);
        return new Array(count).fill(0);
    },
    setGains: (gains) => writeJSON('eq-gains', gains),

    getCustomFrequencies(count = this.getBandCount()) {
        const stored = readJSON('eq-custom-freqs', null);
        return Array.isArray(stored) && stored.length === count ? stored : null;
    },
    setCustomFrequencies: (freqs) => writeJSON('eq-custom-freqs', freqs),

    getBandTypes(count = this.getBandCount()) {
        const stored = readJSON('eq-band-types', null);
        return Array.isArray(stored) && stored.length === count ? stored : new Array(count).fill('peaking');
    },
    setBandTypes: (types) => writeJSON('eq-band-types', types),

    getBandQs(count = this.getBandCount()) {
        const stored = readJSON('eq-band-qs', null);
        return Array.isArray(stored) && stored.length === count ? stored : new Array(count).fill(1.4);
    },
    setBandQs: (qs) => writeJSON('eq-band-qs', qs),

    getBandChannels(count = this.getBandCount()) {
        const stored = readJSON('eq-band-channels', null);
        return Array.isArray(stored) && stored.length === count ? stored : new Array(count).fill('stereo');
    },
    setBandChannels: (channels) => writeJSON('eq-band-channels', channels),

    // Graphic EQ
    isGraphicEqEnabled: () => readBool('geq-enabled', false),
    setGraphicEqEnabled: (v) => writeBool('geq-enabled', v),
    getGraphicEqBandCount: () => Math.max(3, Math.min(32, Math.round(readNum('geq-band-count', 10)))),
    setGraphicEqBandCount: (n) => writeNum('geq-band-count', Math.max(3, Math.min(32, Math.round(Number(n) || 10)))),
    getGraphicEqFreqRange: () => readJSON('geq-freq-range', { min: 31, max: 16000 }),
    setGraphicEqFreqRange: (min, max) => writeJSON('geq-freq-range', { min: Number(min) || 31, max: Number(max) || 16000 }),
    getGraphicEqPreamp: () => readNum('geq-preamp', 0),
    setGraphicEqPreamp: (db) => writeNum('geq-preamp', Math.max(-20, Math.min(20, Number(db) || 0))),
    getGraphicEqGains(count = this.getGraphicEqBandCount()) {
        const stored = readJSON('geq-gains', null);
        if (Array.isArray(stored) && stored.length === count) return stored.map((v) => Number(v) || 0);
        if (Array.isArray(stored) && stored.length > 0) return this.interpolateGains(stored, count);
        return new Array(count).fill(0);
    },
    setGraphicEqGains: (gains) => writeJSON('geq-gains', gains),

    interpolateGains(oldGains, newCount) {
        if (!Array.isArray(oldGains) || oldGains.length === 0) return new Array(newCount).fill(0);
        if (oldGains.length === newCount) return [...oldGains];
        if (oldGains.length === 1) return new Array(newCount).fill(oldGains[0]);
        const result = [];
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
    setEnabled: (v) => writeBool('binaural-enabled', v),
    getCrossfeedEnabled: () => readBool('binaural-crossfeed-enabled', true),
    setCrossfeedEnabled: (v) => writeBool('binaural-crossfeed-enabled', v),
    getCrossfeedLevel: () => readNum('binaural-crossfeed-level', 0.35),
    setCrossfeedLevel: (v) => writeNum('binaural-crossfeed-level', v),
    getHrtfPreset() {
        try {
            return localStorage.getItem('binaural-hrtf-preset') || 'neutral';
        } catch {
            return 'neutral';
        }
    },
    setHrtfPreset(p) {
        try {
            localStorage.setItem('binaural-hrtf-preset', p);
        } catch {
            // ignore
        }
    },
    getWideningEnabled: () => readBool('binaural-widening-enabled', false),
    setWideningEnabled: (v) => writeBool('binaural-widening-enabled', v),
    getWideningAmount: () => readNum('binaural-widening-amount', 0.3),
    setWideningAmount: (v) => writeNum('binaural-widening-amount', v),
};

export const visualizerSettings = {
    isEnabled: () => readBool('visualizer-enabled', true),
    setEnabled: (v) => writeBool('visualizer-enabled', v),
    getPreset() {
        try {
            return localStorage.getItem('visualizer-preset') || 'lcd';
        } catch {
            return 'lcd';
        }
    },
    setPreset(p) {
        try {
            localStorage.setItem('visualizer-preset', p);
        } catch {
            // ignore
        }
    },
    getMode() {
        try {
            return localStorage.getItem('visualizer-mode') || 'blended';
        } catch {
            return 'blended';
        }
    },
    setMode(m) {
        try {
            localStorage.setItem('visualizer-mode', m);
        } catch {
            // ignore
        }
    },
    getSensitivity: () => readNum('visualizer-sensitivity', 1.0),
    setSensitivity: (v) => writeNum('visualizer-sensitivity', v),
    getDimAmount: () => readNum('visualizer-dim-amount', 0.3),
    setDimAmount: (v) => writeNum('visualizer-dim-amount', v),
    isSmartIntensityEnabled: () => readBool('visualizer-smart-intensity', true),
    setSmartIntensityEnabled: (v) => writeBool('visualizer-smart-intensity', v),
    isButterchurnCycleEnabled: () => readBool('butterchurn-cycle', true),
    setButterchurnCycleEnabled: (v) => writeBool('butterchurn-cycle', v),
    isButterchurnRandomizeEnabled: () => readBool('butterchurn-randomize', true),
    setButterchurnRandomizeEnabled: (v) => writeBool('butterchurn-randomize', v),
    getButterchurnCycleDuration: () => readNum('butterchurn-cycle-duration', 25),
    setButterchurnCycleDuration: (v) => writeNum('butterchurn-cycle-duration', v),
};

export const sidebarSettings = {
    isCollapsed: () => readBool('sidebar-collapsed', false),
    setCollapsed: (v) => writeBool('sidebar-collapsed', v),
};
