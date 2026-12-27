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
    <footer className="floating-player">
      {/* Now Playing meta */}
      <div className="floating-player-meta flex min-w-0 items-center gap-3">
        <button
          type="button"
          title="Open fullscreen (F)"
          onClick={openFullscreen}
          className="size-11 shrink-0 cursor-pointer overflow-hidden rounded-app-sm border border-white/10 bg-card p-0 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-primary md:size-12"
        >
          <img src={cover} alt="" data-player-cover="" className="h-full w-full object-cover" />
        </button>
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
          className={cn(liked && 'text-rose-500 hover:text-rose-400', 'max-md:hidden')}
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

      {/* Transport controls */}
      <div className="floating-player-transport flex items-center justify-center gap-2">
        <Button variant="ghost" size="icon" title="Shuffle" active={shuffle} onClick={() => player?.toggleShuffle()}>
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
        >
          <RepeatIcon size={17} />
        </Button>
      </div>

      {/* Progress / waveform seek bar */}
      <div className="floating-player-progress flex min-w-0 w-full max-w-140 items-center gap-2.5 justify-self-center">
        <span className="w-9 shrink-0 text-right text-eyebrow text-muted tabular-nums">{formatTime(currentTime)}</span>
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
          className="group relative flex h-5 flex-1 cursor-pointer items-center rounded-full focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-primary"
        >
          <canvas ref={waveformCanvasRef} className="pointer-events-none absolute inset-0 h-full w-full" />
          <div className="relative h-1 w-full overflow-hidden rounded-full bg-white/15">
            <div className="h-full rounded-full bg-primary" style={{ width: `${pct}%` }} />
          </div>
        </div>
        <span className="w-9 shrink-0 text-eyebrow text-muted tabular-nums">{formatTime(duration)}</span>
      </div>

      {/* Right / compact top-right tools */}
      <div className="floating-player-tools flex min-w-0 items-center justify-end gap-0.5 sm:gap-1">
        <Button
          variant="ghost"
          size="icon"
          title="Like"
          disabled={!currentTrack}
          onClick={() => currentTrack && toggleLikeTrack(currentTrack)}
          className={cn(liked && 'text-rose-500 hover:text-rose-400', 'md:hidden')}
        >
          <Heart size={18} fill={liked ? 'currentColor' : 'none'} />
        </Button>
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
        <Button variant="ghost" size="icon" title="Fullscreen (F)" onClick={openFullscreen} className="max-sm:hidden">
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
