import * as React from 'react';
import { useEffect, useRef, useState } from 'react';
import { Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, X } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { Select } from '@/ui/select.tsx';
import { LyricsView } from './lyrics-view.tsx';
import { Visualizer } from '@/lib/visualizer.ts';
import { visualizerSettings } from '@/lib/storage.ts';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle, REPEAT_MODE } from '@/lib/utils.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';

const VISUALIZER_OPTIONS = [
  { value: 'none', label: 'No Visualizer' },
  { value: 'lcd', label: 'LCD' },
  { value: 'unknown_pleasures_webgl', label: 'Unknown Pleasures' },
  { value: 'kawarp', label: 'Kawarp' },
  { value: 'butterchurn', label: 'Butterchurn' },
];

function getInitialPreset() {
  if (!visualizerSettings.isEnabled()) return 'none';
  const saved = visualizerSettings.getPreset();
  if (saved === 'unknown-pleasures') return 'unknown_pleasures_webgl';
  return VISUALIZER_OPTIONS.some((o) => o.value === saved) ? saved : 'lcd';
}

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
  const visualizerRef = useRef<Visualizer | null>(null);
  const [preset, setPreset] = useState(getInitialPreset);

  // Create and destroy Visualizer alongside the fullscreen overlay / canvas mount
  useEffect(() => {
    if (!fullscreenOpen) {
      visualizerRef.current?.destroy();
      visualizerRef.current = null;
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas || !player) return;

    const viz = new Visualizer(canvas, player.audio);
    visualizerRef.current = viz;

    return () => {
      viz.destroy();
      if (visualizerRef.current === viz) {
        visualizerRef.current = null;
      }
    };
  }, [fullscreenOpen, player]);

  // Load only the active preset and sync playback state immediately
  useEffect(() => {
    const viz = visualizerRef.current;
    if (!fullscreenOpen || !viz) return;

    if (!visualizerSettings.isEnabled() || preset === 'none') {
      viz.stop();
      return;
    }

    let cancelled = false;
    void viz
      .switchPreset(preset)
      .then(() => {
        if (cancelled) return;
        if (isPlaying) {
          void viz.start();
        } else {
          viz.stop();
        }
      })
      .catch((err) => {
        console.warn('[fullscreen] Visualizer init skipped:', err);
      });

    return () => {
      cancelled = true;
    };
  }, [fullscreenOpen, player, preset, isPlaying]);

  const handlePresetChange = React.useCallback((val: string) => {
    setPreset(val);
    if (val === 'none') {
      visualizerSettings.setEnabled(false);
      visualizerRef.current?.stop?.();
    } else {
      visualizerSettings.setEnabled(true);
      visualizerSettings.setPreset(val);
    }
  }, []);

  // Cycle visualizers with ArrowUp / ArrowDown or k / j while fullscreen is open
  useEffect(() => {
    if (!fullscreenOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const isUp = e.key === 'ArrowUp' || e.key === 'k';
      const isDown = e.key === 'ArrowDown' || e.key === 'j';
      if (!isUp && !isDown) return;
      if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.closest('[role="listbox"]'))
      ) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      const idx = VISUALIZER_OPTIONS.findIndex((o) => o.value === preset);
      const delta = isDown ? 1 : -1;
      const nextIdx = ((idx === -1 ? 0 : idx) + delta + VISUALIZER_OPTIONS.length) % VISUALIZER_OPTIONS.length;
      handlePresetChange(VISUALIZER_OPTIONS[nextIdx].value);
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [fullscreenOpen, preset, handlePresetChange]);

  if (!fullscreenOpen) return null;

  const cover = currentTrack ? getAlbumCover(currentTrack) : COVER_PLACEHOLDER;
  const pct = duration > 0 ? Math.max(0, Math.min(100, (currentTime / duration) * 100)) : 0;
  const RepeatIcon = repeatMode === REPEAT_MODE.ONE ? Repeat1 : Repeat;

  const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!player) return;
    const rect = e.currentTarget.getBoundingClientRect();
    player.seekRatio((e.clientX - rect.left) / Math.max(1, rect.width));
  };

  return (
    <div className="fixed inset-0 z-70 flex flex-col bg-bg">
      <div className="pointer-events-none absolute inset-0 overflow-hidden">
        <canvas ref={canvasRef} className="h-full w-full" />
      </div>
      <div className="pointer-events-none absolute inset-0 bg-black/35" />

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
        <div className="mx-auto flex w-full max-w-105 flex-col items-center gap-3 text-center">
          <img
            src={cover}
            alt=""
            data-fullscreen-cover=""
            className="aspect-square w-full max-w-85 rounded-app border border-white/10 bg-card object-cover shadow-2xl"
          />
          <div className="mt-2 w-full truncate text-2xl font-bold text-fg">
            {currentTrack ? getTrackTitle(currentTrack) : 'No track playing'}
          </div>
          <div className="w-full truncate text-sm text-muted">{currentTrack ? getTrackArtists(currentTrack) : ''}</div>
          {currentTrack?.album?.title && (
            <div className="w-full truncate text-xs text-muted/80">{currentTrack.album.title}</div>
          )}

          <div className="mt-2 flex w-full flex-col gap-1.5">
            <div
              role="slider"
              tabIndex={0}
              aria-label="Seek"
              aria-valuenow={Math.round(currentTime)}
              aria-valuemin={0}
              aria-valuemax={Math.round(duration)}
              onClick={handleSeek}
              onKeyDown={(e) => {
                if (!player) return;
                if (e.key === 'ArrowRight') {
                  e.preventDefault();
                  e.stopPropagation();
                  player.seek((player.audio.currentTime || 0) + 5);
                } else if (e.key === 'ArrowLeft') {
                  e.preventDefault();
                  e.stopPropagation();
                  player.seek((player.audio.currentTime || 0) - 5);
                } else if (e.key === 'Home') {
                  e.preventDefault();
                  player.seek(0);
                } else if (e.key === 'End') {
                  e.preventDefault();
                  player.seek(duration);
                }
              }}
              className="h-1.5 w-full cursor-pointer overflow-hidden rounded-full bg-white/20 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-primary"
            >
              <div className="h-full rounded-full bg-primary" style={{ width: `${pct}%` }} />
            </div>
            <div className="flex justify-between text-xs text-muted tabular-nums">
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
            <Button variant="circle" size="circle-lg" title="Play / Pause" onClick={() => player?.togglePlay()}>
              {isPlaying ? <Pause size={28} fill="currentColor" /> : <Play size={28} fill="currentColor" />}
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
