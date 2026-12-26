// js/player.ts - 100% offline local-file audio player
import { REPEAT_MODE, getTrackArtists, getTrackTitle, getAlbumCover } from './utils.ts';
import { playbackSettings, replayGainSettings, exponentialVolumeSettings, crossfadeSettings } from './storage.ts';
import { audioContextManager } from './audio-context.ts';
import { getReplayGainScale } from './replay-gain.ts';
import { db } from './db.ts';
import { localLibrary } from './local-library.ts';
import { showNotification } from './notifications.ts';

type PlayerListener = (event: string, payload?: any) => void;

export class Player {
    static instance: Player | null = null;

    audio: HTMLAudioElement;
    queue: any[];
    originalQueue: any[];
    currentIndex: number;
    currentTrack: any;
    currentObjectUrl: string | null;
    repeatMode: string;
    shuffle: boolean;
    volume: number;
    speed: number;
    _listeners: Set<PlayerListener>;
    _historyLoggedId: string | null;
    _sleepTimer: ReturnType<typeof setTimeout> | null;
    _sleepEndsAt: number | null;
    _audioCtxInitialized: boolean;

    constructor(audioElement: HTMLAudioElement) {
        this.audio = audioElement;
        this.queue = [];
        this.originalQueue = [];
        this.currentIndex = -1;
        this.currentTrack = null;
        this.currentObjectUrl = null;
        this.repeatMode = playbackSettings.getRepeat();
        this.shuffle = playbackSettings.isShuffle();
        this.volume = playbackSettings.getVolume();
        this.speed = playbackSettings.getSpeed();
        this._listeners = new Set();
        this._historyLoggedId = null;
        this._sleepTimer = null;
        this._sleepEndsAt = null;
        this._audioCtxInitialized = false;

        this.audio.preload = 'auto';
        this.audio.playbackRate = this.speed;

        this._bindAudioEvents();
        this._setupMediaSession();
        this.applyVolume();
    }

    static initialize(audioElement: HTMLAudioElement): Player {
        if (!Player.instance) {
            Player.instance = new Player(audioElement);
        }
        return Player.instance;
    }

    subscribe(fn: PlayerListener): () => void {
        this._listeners.add(fn);
        return () => {
            this._listeners.delete(fn);
        };
    }

    _emit(event: string, payload: Record<string, any> = {}): void {
        for (const fn of this._listeners) {
            try {
                fn(event, payload);
            } catch (err) {
                console.error('[player] listener error:', err);
            }
        }
    }

    _ensureAudioContext(): void {
        if (this._audioCtxInitialized) {
            if (audioContextManager.audioContext?.state === 'suspended') {
                audioContextManager.audioContext.resume().catch(() => {});
            }
            return;
        }
        try {
            audioContextManager.init(this.audio);
            this._audioCtxInitialized = true;
            this.applyVolume();
        } catch (err) {
            console.warn('[player] Web Audio init skipped:', err);
        }
    }

    _bindAudioEvents(): void {
        this.audio.addEventListener('play', () => {
            this._ensureAudioContext();
            this._updateMediaSessionState('playing');
            this._emit('state', { playing: true });
        });

        this.audio.addEventListener('pause', () => {
            this._updateMediaSessionState('paused');
            this._emit('state', { playing: false });
        });

        this.audio.addEventListener('timeupdate', () => {
            this._updatePositionState();
            this._emit('time', {
                currentTime: this.audio.currentTime || 0,
                duration: this.duration,
            });
            if (this.currentTrack && this._historyLoggedId !== this.currentTrack.id && this.audio.currentTime >= 5) {
                this._historyLoggedId = this.currentTrack.id;
                db.addToHistory(this.currentTrack).catch(() => {});
            }
        });

        this.audio.addEventListener('loadedmetadata', () => {
            this._updatePositionState();
            this._emit('meta', { duration: this.duration });
        });

        this.audio.addEventListener('ended', () => {
            if (this.repeatMode === REPEAT_MODE.ONE) {
                this.audio.currentTime = 0;
                this.audio.play().catch(() => {});
                return;
            }
            this.next(true);
        });

        this.audio.addEventListener('error', () => {
            const err = this.audio.error;
            console.error('[player] audio error:', {
                code: err?.code,
                message: err?.message,
                src: this.audio.src,
            });
            if (this.currentTrack) {
                showNotification(`Could not play "${getTrackTitle(this.currentTrack)}"`, 'error');
            }
            this._emit('state', { playing: false });
        });
    }

    get duration(): number {
        const d = this.audio.duration;
        if (Number.isFinite(d) && d > 0) return d;
        return this.currentTrack?.duration || 0;
    }

    get isPlaying(): boolean {
        return !this.audio.paused && !this.audio.ended;
    }

    setQueue(tracks: any[], startIndex = 0): void {
        const hydrated = localLibrary.hydrateTracks(tracks || []).filter(Boolean);
        this.originalQueue = [...hydrated];
        if (hydrated.length === 0) {
            this.queue = [];
            this.currentIndex = -1;
            this._emit('queue');
            return;
        }

        const startTrack = hydrated[Math.max(0, Math.min(startIndex, hydrated.length - 1))];
        if (this.shuffle && hydrated.length > 1) {
            const rest = hydrated.filter((t) => t.id !== startTrack.id);
            for (let i = rest.length - 1; i > 0; i--) {
                const j = Math.floor(Math.random() * (i + 1));
                [rest[i], rest[j]] = [rest[j], rest[i]];
            }
            this.queue = [startTrack, ...rest];
            this.currentIndex = 0;
        } else {
            this.queue = [...hydrated];
            this.currentIndex = Math.max(0, Math.min(startIndex, hydrated.length - 1));
        }
        this._emit('queue');
    }

    enqueue(track: any, playNext = false): void {
        if (!track) return;
        const t = localLibrary.getTrackById(track.id) || track;
        if (!this.queue.length) {
            this.setQueue([t], 0);
            this.playCurrent();
            return;
        }
        if (playNext) {
            this.queue.splice(this.currentIndex + 1, 0, t);
            this.originalQueue.push(t);
        } else {
            this.queue.push(t);
            this.originalQueue.push(t);
        }
        this._emit('queue');
    }

    removeFromQueue(index: number): void {
        if (index < 0 || index >= this.queue.length) return;
        const [removed] = this.queue.splice(index, 1);
        if (removed) {
            const origIdx = this.originalQueue.findIndex((t) => t.id === removed.id);
            if (origIdx !== -1) this.originalQueue.splice(origIdx, 1);
        }
        if (index < this.currentIndex) this.currentIndex--;
        else if (index === this.currentIndex) {
            if (this.queue.length === 0) {
                this.currentIndex = -1;
                this.stop();
            } else {
                this.currentIndex = Math.min(this.currentIndex, this.queue.length - 1);
                this.playCurrent();
            }
        }
        this._emit('queue');
    }

    clearQueue(): void {
        this.queue = this.currentTrack ? [this.currentTrack] : [];
        this.originalQueue = [...this.queue];
        this.currentIndex = this.currentTrack ? 0 : -1;
        this._emit('queue');
    }

    async playIndex(index: number): Promise<void> {
        if (index < 0 || index >= this.queue.length) return;
        this.currentIndex = index;
        await this.playCurrent();
    }

    async playCurrent(): Promise<void> {
        const track = this.queue[this.currentIndex];
        if (!track) return;

        const liveTrack = localLibrary.getTrackById(track.id) || track;
        if (!liveTrack.mediaUrl) {
            showNotification(`"${getTrackTitle(liveTrack)}" is unavailable — rescan its folder in Folders.`, 'error');
            return;
        }

        this.currentTrack = liveTrack;
        this._historyLoggedId = null;

        this.audio.src = liveTrack.mediaUrl;
        this.audio.playbackRate = this.speed;
        this.applyVolume();
        this._updateMediaSessionMetadata(liveTrack);
        this._emit('track', { track: liveTrack });

        try {
            this._ensureAudioContext();
            await this.audio.play();
        } catch (err: any) {
            if (err?.name !== 'AbortError') {
                console.warn('[player] play failed:', err);
            }
        }
    }

    togglePlay(): void {
        if (!this.currentTrack) {
            if (this.queue.length > 0) this.playCurrent();
            return;
        }
        if (this.audio.paused) {
            this._ensureAudioContext();
            this.audio.play().catch((err) => {
                if (err?.name !== 'AbortError') showNotification('Could not resume playback', 'error');
            });
        } else {
            this.audio.pause();
        }
    }

    stop(): void {
        this.audio.pause();
        this.audio.removeAttribute('src');
        this.currentTrack = null;
        this._emit('track', { track: null });
        this._emit('state', { playing: false });
    }

    prev(): void {
        if (this.queue.length === 0) return;
        if (this.audio.currentTime > 3) {
            this.audio.currentTime = 0;
            return;
        }
        if (this.currentIndex > 0) {
            this.currentIndex--;
        } else if (this.repeatMode === REPEAT_MODE.ALL) {
            this.currentIndex = this.queue.length - 1;
        } else {
            this.audio.currentTime = 0;
            return;
        }
        this.playCurrent();
    }

    next(auto = false): void {
        if (this.queue.length === 0) return;
        if (this.currentIndex + 1 < this.queue.length) {
            this.currentIndex++;
            this.playCurrent();
        } else if (this.repeatMode === REPEAT_MODE.ALL || !auto) {
            this.currentIndex = 0;
            this.playCurrent();
        } else {
            this.audio.pause();
            this._emit('state', { playing: false });
        }
    }

    seek(seconds: number): void {
        const d = this.duration;
        if (!Number.isFinite(d) || d <= 0) return;
        this.audio.currentTime = Math.max(0, Math.min(d, seconds));
    }

    seekRatio(ratio: number): void {
        const d = this.duration;
        if (!Number.isFinite(d) || d <= 0) return;
        this.audio.currentTime = Math.max(0, Math.min(1, ratio)) * d;
    }

    setVolume(value: number): void {
        this.volume = Math.max(0, Math.min(1, Number(value) || 0));
        playbackSettings.setVolume(this.volume);
        this.applyVolume();
        this._emit('volume', { volume: this.volume });
    }

    applyVolume(): void {
        const curved = exponentialVolumeSettings.applyCurve(this.volume);
        const rgScale = getReplayGainScale(this.currentTrack?.replayGain || null, {
            mode: replayGainSettings.getMode(),
            preampDb: replayGainSettings.getPreamp(),
        });
        const effective = Math.max(0, Math.min(1, curved * rgScale));
        if (audioContextManager.isReady?.()) {
            this.audio.volume = 1;
            audioContextManager.setVolume(effective);
        } else {
            this.audio.volume = effective;
        }
    }

    setSpeed(rate: number): void {
        this.speed = Math.max(0.25, Math.min(3, Number(rate) || 1));
        this.audio.playbackRate = this.speed;
        playbackSettings.setSpeed(this.speed);
        this._emit('speed', { speed: this.speed });
    }

    toggleShuffle(): void {
        this.shuffle = !this.shuffle;
        playbackSettings.setShuffle(this.shuffle);
        if (this.queue.length > 1) {
            const current = this.queue[this.currentIndex];
            if (this.shuffle) {
                const rest = this.originalQueue.filter((t) => t.id !== current?.id);
                for (let i = rest.length - 1; i > 0; i--) {
                    const j = Math.floor(Math.random() * (i + 1));
                    [rest[i], rest[j]] = [rest[j], rest[i]];
                }
                this.queue = current ? [current, ...rest] : rest;
                this.currentIndex = current ? 0 : -1;
            } else {
                this.queue = [...this.originalQueue];
                this.currentIndex = current
                    ? Math.max(
                          0,
                          this.queue.findIndex((t) => t.id === current.id)
                      )
                    : -1;
            }
        }
        this._emit('shuffle', { shuffle: this.shuffle });
        this._emit('queue');
    }

    cycleRepeat(): void {
        const order = [REPEAT_MODE.OFF, REPEAT_MODE.ALL, REPEAT_MODE.ONE];
        const nextIdx = (order.indexOf(this.repeatMode as any) + 1) % order.length;
        this.repeatMode = order[nextIdx];
        playbackSettings.setRepeat(this.repeatMode);
        this._emit('repeat', { repeatMode: this.repeatMode });
    }

    setSleepTimer(minutes: number): void {
        this.clearSleepTimer();
        if (!minutes || minutes <= 0) return;
        this._sleepEndsAt = Date.now() + minutes * 60 * 1000;
        this._sleepTimer = setTimeout(
            () => {
                this.audio.pause();
                this._sleepTimer = null;
                this._sleepEndsAt = null;
                showNotification('Sleep timer paused playback');
                this._emit('sleep-timer', { endsAt: null });
            },
            minutes * 60 * 1000
        );
        showNotification(`Sleep timer set for ${minutes} min`);
        this._emit('sleep-timer', { endsAt: this._sleepEndsAt });
    }

    clearSleepTimer(): void {
        if (this._sleepTimer) clearTimeout(this._sleepTimer);
        this._sleepTimer = null;
        this._sleepEndsAt = null;
        this._emit('sleep-timer', { endsAt: null });
    }

    _setupMediaSession(): void {
        if (!('mediaSession' in navigator)) return;
        const set = (action: MediaSessionAction, handler: MediaSessionActionHandler) => {
            try {
                navigator.mediaSession.setActionHandler(action, handler);
            } catch {
                // unsupported action
            }
        };
        set('play', () => this.togglePlay());
        set('pause', () => this.togglePlay());
        set('previoustrack', () => this.prev());
        set('nexttrack', () => this.next());
        set('seekto', (details) => {
            if (typeof details.seekTime === 'number') this.seek(details.seekTime);
        });
    }

    _updateMediaSessionMetadata(track: any): void {
        if (!('mediaSession' in navigator) || typeof MediaMetadata === 'undefined') return;
        const cover = getAlbumCover(track);
        navigator.mediaSession.metadata = new MediaMetadata({
            title: getTrackTitle(track),
            artist: getTrackArtists(track),
            album: track.album?.title || '',
            artwork: cover && (cover.startsWith('blob:') || cover.startsWith('local-media:')) ? [{ src: cover }] : [],
        });
    }

    _updateMediaSessionState(state: MediaSessionPlaybackState): void {
        if (!('mediaSession' in navigator)) return;
        try {
            navigator.mediaSession.playbackState = state;
        } catch {
            // ignore
        }
    }

    _updatePositionState(): void {
        if (!('mediaSession' in navigator) || !navigator.mediaSession.setPositionState) return;
        const d = this.duration;
        if (!Number.isFinite(d) || d <= 0) return;
        try {
            navigator.mediaSession.setPositionState({
                duration: d,
                playbackRate: this.audio.playbackRate || 1,
                position: Math.min(d, Math.max(0, this.audio.currentTime || 0)),
            });
        } catch {
            // ignore
        }
    }

    isCrossfadeEnabled(): boolean {
        return crossfadeSettings.isEnabled();
    }
}
