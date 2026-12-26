import * as React from 'react';
import { useEffect, useRef, useState } from 'react';
import { Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, X } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { Select } from '@/ui/select.tsx';
import { LyricsView } from './LyricsView.tsx';
import { Visualizer } from '@/lib/visualizer.ts';
import { visualizerSettings } from '@/lib/storage.ts';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle, REPEAT_MODE } from '@/lib/utils.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';

const VISUALIZER_OPTIONS = [
    { value: 'none', label: 'No Visualizer' },
    { value: 'lcd', label: 'LCD' },
    { value: 'particles', label: 'Particles' },
    { value: 'unknown_pleasures_webgl', label: 'Unknown Pleasures' },
    { value: 'kawarp', label: 'Kawarp' },
    { value: 'butterchurn', label: 'Butterchurn' },
];

export function FullscreenOverlay() {
    const {
        player,
        fullscreenOpen,
        closeFullscreen,
        currentTrack,
        isPlaying,
        currentTime,
        duration,
        shuffle,
        repeatMode,
    } = useApp();

    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const visualizerRef = useRef<any>(null);
    const [preset, setPreset] = useState(() =>
        visualizerSettings.isEnabled() ? visualizerSettings.getPreset() : 'none'
    );

    useEffect(() => {
        if (!fullscreenOpen) {
            visualizerRef.current?.stop?.();
            return;
        }
        const canvas = canvasRef.current;
        if (!canvas || !player) return;

        let cancelled = false;
        async function syncViz() {
            if (!visualizerSettings.isEnabled() || preset === 'none') {
                visualizerRef.current?.stop?.();
                return;
            }
            try {
                if (!visualizerRef.current && canvas && player) {
                    const viz = new Visualizer(canvas, player.audio);
                    await viz.initPresets();
                    if (cancelled) return;
                    visualizerRef.current = viz;
                }
                const viz = visualizerRef.current;
                if (viz && typeof viz.setPreset === 'function') viz.setPreset(preset);
                if (isPlaying) viz?.start?.();
                else viz?.stop?.();
            } catch (err) {
                console.warn('[fullscreen] Visualizer init skipped:', err);
            }
        }
        void syncViz();
        return () => {
            cancelled = true;
        };
    }, [fullscreenOpen, preset, isPlaying, player]);

    useEffect(() => {
        return () => {
            visualizerRef.current?.stop?.();
        };
    }, []);

    if (!fullscreenOpen) return null;

    const cover = currentTrack ? getAlbumCover(currentTrack) : COVER_PLACEHOLDER;
    const pct = duration > 0 ? Math.max(0, Math.min(100, (currentTime / duration) * 100)) : 0;
    const RepeatIcon = repeatMode === REPEAT_MODE.ONE ? Repeat1 : Repeat;

    const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => {
        if (!player) return;
        const rect = e.currentTarget.getBoundingClientRect();
        player.seekRatio((e.clientX - rect.left) / Math.max(1, rect.width));
    };

    const handlePresetChange = (val: string) => {
        setPreset(val);
        if (val === 'none') {
            visualizerSettings.setEnabled(false);
            visualizerRef.current?.stop?.();
        } else {
            visualizerSettings.setEnabled(true);
            visualizerSettings.setPreset(val);
        }
    };

    return (
        <div className="fixed inset-0 z-[70] flex flex-col bg-[var(--bg)]">
            <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 h-full w-full" />
            <div className="pointer-events-none absolute inset-0 bg-black/55 backdrop-blur-md" />

            <div className="relative z-10 flex items-center justify-between px-6 py-4">
                <Select
                    value={preset}
                    onValueChange={handlePresetChange}
                    options={VISUALIZER_OPTIONS}
                    aria-label="Visualizer"
                />
                <Button variant="ghost" size="icon" title="Close (Esc)" onClick={closeFullscreen}>
                    <X size={22} />
                </Button>
            </div>

            <div className="relative z-10 grid flex-1 grid-cols-1 items-center gap-10 overflow-hidden px-10 pb-10 md:grid-cols-2">
                <div className="mx-auto flex w-full max-w-[420px] flex-col items-center gap-3 text-center">
                    <img
                        src={cover}
                        alt=""
                        className="aspect-square w-full max-w-[340px] rounded-[var(--radius)] border border-white/10 bg-[var(--card)] object-cover shadow-2xl"
                    />
                    <div className="mt-2 w-full truncate text-2xl font-bold text-[var(--fg)]">
                        {currentTrack ? getTrackTitle(currentTrack) : 'No track playing'}
                    </div>
                    <div className="w-full truncate text-sm text-[var(--muted)]">
                        {currentTrack ? getTrackArtists(currentTrack) : ''}
                    </div>
                    {currentTrack?.album?.title && (
                        <div className="w-full truncate text-xs text-[var(--muted)]/80">{currentTrack.album.title}</div>
                    )}

                    <div className="mt-2 flex w-full flex-col gap-1.5">
                        <div
                            onClick={handleSeek}
                            className="h-1.5 w-full cursor-pointer overflow-hidden rounded-full bg-white/20"
                        >
                            <div className="h-full rounded-full bg-[var(--primary)]" style={{ width: `${pct}%` }} />
                        </div>
                        <div className="flex justify-between text-xs text-[var(--muted)] tabular-nums">
                            <span>{formatTime(currentTime)}</span>
                            <span>{formatTime(duration)}</span>
                        </div>
                    </div>

                    <div className="mt-2 flex items-center gap-4">
                        <Button
                            variant="ghost"
                            size="icon"
                            title="Shuffle"
                            active={shuffle}
                            onClick={() => player?.toggleShuffle()}
                        >
                            <Shuffle size={20} />
                        </Button>
                        <Button variant="ghost" size="icon" title="Previous" onClick={() => player?.prev()}>
                            <SkipBack size={26} />
                        </Button>
                        <Button
                            variant="circle"
                            size="circle-lg"
                            title="Play / Pause"
                            onClick={() => player?.togglePlay()}
                        >
                            {isPlaying ? (
                                <Pause size={28} fill="currentColor" />
                            ) : (
                                <Play size={28} fill="currentColor" />
                            )}
                        </Button>
                        <Button variant="ghost" size="icon" title="Next" onClick={() => player?.next()}>
                            <SkipForward size={26} />
                        </Button>
                        <Button
                            variant="ghost"
                            size="icon"
                            title="Repeat"
                            active={repeatMode !== REPEAT_MODE.OFF}
                            onClick={() => player?.cycleRepeat()}
                        >
                            <RepeatIcon size={20} />
                        </Button>
                    </div>
                </div>

                <div className="hidden h-full max-h-[70vh] overflow-y-auto pr-2 md:block">
                    <LyricsView className="text-xl leading-relaxed" />
                </div>
            </div>
        </div>
    );
}
