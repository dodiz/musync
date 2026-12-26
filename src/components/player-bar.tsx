import * as React from 'react';
import {
  AlignLeft,
  Heart,
  List,
  Maximize2,
  Pause,
  Play,
  Plus,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { Slider } from '@/ui/slider.tsx';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle, REPEAT_MODE } from '@/lib/utils.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';
import { cn } from '@/lib/utils.ts';

export function PlayerBar() {
  const {
    player,
    waveformCanvasRef,
    currentTrack,
    isPlaying,
    currentTime,
    duration,
    shuffle,
    repeatMode,
    volume,
    toggleMute,
    likedIds,
    toggleLikeTrack,
    openAddToPlaylistModal,
    toggleSidePanel,
    openFullscreen,
    sidePanelOpen,
    activePanelTab,
  } = useApp();

  const cover = currentTrack ? getAlbumCover(currentTrack) : COVER_PLACEHOLDER;
  const liked = currentTrack ? likedIds.has(currentTrack.id) : false;
  const pct = duration > 0 ? Math.max(0, Math.min(100, (currentTime / duration) * 100)) : 0;

  const handleSeek = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!player) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = (e.clientX - rect.left) / Math.max(1, rect.width);
    player.seekRatio(ratio);
  };

  const VolumeIcon = volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;
  const RepeatIcon = repeatMode === REPEAT_MODE.ONE ? Repeat1 : Repeat;

  return (
    <footer className="grid h-player w-full grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)_minmax(0,1fr)] items-center gap-3 overflow-hidden border-t border-border bg-bg-elevated px-4 max-lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] max-md:grid-cols-[minmax(0,1fr)_auto]">
      {/* Left: Now Playing */}
      <div className="flex min-w-0 items-center gap-3">
        <img
          src={cover}
          alt=""
          title="Open fullscreen"
          onClick={openFullscreen}
          className="size-12 shrink-0 cursor-pointer rounded-app-sm border border-border bg-card object-cover"
        />
        <div className="min-w-0 flex-1">
          <div className="truncate text-body font-semibold text-fg">
            {currentTrack ? getTrackTitle(currentTrack) : 'No track selected'}
          </div>
          <div className="truncate text-meta text-muted">
            {currentTrack ? getTrackArtists(currentTrack) : 'Add a folder to begin'}
          </div>
        </div>
        <Button
          variant="ghost"
          size="icon"
          title="Like"
          disabled={!currentTrack}
          onClick={() => currentTrack && toggleLikeTrack(currentTrack)}
          className={cn(liked && 'text-rose-500 hover:text-rose-400', 'max-sm:hidden')}
        >
          <Heart size={18} fill={liked ? 'currentColor' : 'none'} />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          title="Add to playlist"
          disabled={!currentTrack}
          onClick={() => currentTrack && openAddToPlaylistModal(currentTrack)}
          className="max-lg:hidden"
        >
          <Plus size={18} />
        </Button>
      </div>

      {/* Center: Transport & Seek */}
      <div className="flex min-w-0 flex-col items-center gap-1.5">
        <div className="flex items-center gap-1.5 sm:gap-2">
          <Button
            variant="ghost"
            size="icon"
            title="Shuffle"
            active={shuffle}
            onClick={() => player?.toggleShuffle()}
            className="max-sm:hidden"
          >
            <Shuffle size={17} />
          </Button>
          <Button variant="ghost" size="icon" title="Previous" onClick={() => player?.prev()}>
            <SkipBack size={19} />
          </Button>
          <Button variant="circle" size="circle" title="Play / Pause" onClick={() => player?.togglePlay()}>
            {isPlaying ? <Pause size={19} fill="currentColor" /> : <Play size={19} fill="currentColor" />}
          </Button>
          <Button variant="ghost" size="icon" title="Next" onClick={() => player?.next()}>
            <SkipForward size={19} />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            title="Repeat"
            active={repeatMode !== REPEAT_MODE.OFF}
            onClick={() => player?.cycleRepeat()}
            className="max-sm:hidden"
          >
            <RepeatIcon size={17} />
          </Button>
        </div>

        <div className="flex w-full max-w-[540px] items-center gap-2.5 max-md:hidden">
          <span className="w-10 text-right text-eyebrow text-muted tabular-nums">{formatTime(currentTime)}</span>
          <div
            role="slider"
            aria-label="Seek"
            aria-valuenow={Math.round(currentTime)}
            aria-valuemin={0}
            aria-valuemax={Math.round(duration)}
            onClick={handleSeek}
            className="group relative flex h-5 flex-1 cursor-pointer items-center"
          >
            <canvas ref={waveformCanvasRef} className="pointer-events-none absolute inset-0 h-full w-full" />
            <div className="relative h-1 w-full overflow-hidden rounded-full bg-border/60">
              <div className="h-full rounded-full bg-primary" style={{ width: `${pct}%` }} />
            </div>
          </div>
          <span className="w-10 text-eyebrow text-muted tabular-nums">{formatTime(duration)}</span>
        </div>
      </div>

      {/* Right: Tools & Volume */}
      <div className="flex min-w-0 items-center justify-end gap-1 max-md:hidden">
        <Button
          variant="ghost"
          size="icon"
          title="Lyrics (L)"
          active={sidePanelOpen && activePanelTab === 'lyrics'}
          onClick={() => toggleSidePanel('lyrics')}
        >
          <AlignLeft size={18} />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          title="Queue (Q)"
          active={sidePanelOpen && activePanelTab === 'queue'}
          onClick={() => toggleSidePanel('queue')}
        >
          <List size={18} />
        </Button>
        <Button variant="ghost" size="icon" title="Fullscreen (F)" onClick={openFullscreen}>
          <Maximize2 size={18} />
        </Button>
        <Button variant="ghost" size="icon" title="Mute (M)" onClick={toggleMute} className="max-lg:hidden">
          <VolumeIcon size={18} />
        </Button>
        <div className="w-24 shrink-0 max-lg:hidden">
          <Slider
            value={volume}
            min={0}
            max={1}
            step={0.01}
            aria-label="Volume"
            onValueChange={(v) => player?.setVolume(v)}
          />
        </div>
      </div>
    </footer>
  );
}
