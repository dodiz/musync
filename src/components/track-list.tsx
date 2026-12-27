import { useCallback, useEffect, useState } from 'react';
import { Check, Heart, ListPlus, MoreHorizontal, Play, Trash2, X } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { EmptyState } from './empty-state.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle } from '@/lib/utils.ts';
import { focusRelativeItem } from '@/lib/kb-nav.ts';
import { cn } from '@/lib/utils.ts';

export interface TrackListProps {
  tracks: any[];
  emptyText?: string;
  playlistId?: string;
}

export function TrackList({ tracks, emptyText = 'No tracks here yet.', playlistId }: TrackListProps) {
  const {
    player,
    currentTrack,
    likedIds,
    toggleLikeTrack,
    showTrackContextMenu,
    openAddToPlaylistModal,
    onPlaylistChanged,
  } = useApp();

  const [selectedIndices, setSelectedIndices] = useState<Set<number>>(() => new Set());
  const [anchorIndex, setAnchorIndex] = useState<number | null>(null);

  // Clear selection when the track list changes (switching tab/page/playlist)
  useEffect(() => {
    setSelectedIndices(new Set());
    setAnchorIndex(null);
  }, [tracks]);

  const clearSelection = useCallback(() => {
    setSelectedIndices(new Set());
    setAnchorIndex(null);
  }, []);

  const getSelectedTracks = useCallback(
    () =>
      Array.from(selectedIndices)
        .sort((a, b) => a - b)
        .map((i) => tracks[i])
        .filter(Boolean),
    [selectedIndices, tracks]
  );

  const selectRange = useCallback(
    (from: number, to: number) => {
      const start = Math.max(0, Math.min(from, to));
      const end = Math.min(tracks.length - 1, Math.max(from, to));
      const next = new Set<number>();
      for (let i = start; i <= end; i++) next.add(i);
      setSelectedIndices(next);
    },
    [tracks.length]
  );

  const toggleIndex = useCallback((idx: number) => {
    setSelectedIndices((prev) => {
      const next = new Set(prev);
      if (next.has(idx)) next.delete(idx);
      else next.add(idx);
      return next;
    });
    setAnchorIndex(idx);
  }, []);

  const handleOpenMenu = useCallback(
    (track: any, idx: number, x: number, y: number) => {
      if (selectedIndices.has(idx) && selectedIndices.size > 1) {
        showTrackContextMenu(track, x, y, playlistId, getSelectedTracks());
      } else {
        showTrackContextMenu(track, x, y, playlistId);
      }
    },
    [selectedIndices, showTrackContextMenu, playlistId, getSelectedTracks]
  );

  if (!tracks || tracks.length === 0) {
    return <EmptyState description={emptyText} />;
  }

  const selectedCount = selectedIndices.size;

  return (
    <div className="flex flex-col gap-2">
      {selectedCount > 0 && (
        <div className="sticky top-0 z-10 flex flex-wrap items-center gap-2 rounded-app-sm border border-border bg-bg-elevated/95 px-3 py-2 backdrop-blur-md">
          <span className="mr-1 text-body font-semibold text-fg">{selectedCount} selected</span>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              const items = getSelectedTracks();
              player?.enqueueMany(items, true);
              showNotification(`Added ${items.length} tracks to play next`);
              clearSelection();
            }}
          >
            <Play size={14} />
            <span>Play next</span>
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              const items = getSelectedTracks();
              player?.enqueueMany(items, false);
              showNotification(`Added ${items.length} tracks to queue`);
              clearSelection();
            }}
          >
            <ListPlus size={14} />
            <span>Add to queue</span>
          </Button>
          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              openAddToPlaylistModal(getSelectedTracks());
            }}
          >
            <ListPlus size={14} />
            <span>Add to playlist</span>
          </Button>
          {playlistId && (
            <Button
              variant="danger"
              size="sm"
              onClick={async () => {
                const items = getSelectedTracks();
                const ids = items.map((t) => t.id);
                if (localLibrary.getFolderPlaylist(playlistId)) {
                  await localLibrary.removeTracksFromFolderPlaylist(playlistId, ids);
                } else {
                  await db.removeTracksFromPlaylist(playlistId, ids);
                }
                showNotification(`Removed ${items.length} tracks from playlist`);
                clearSelection();
                onPlaylistChanged();
              }}
            >
              <Trash2 size={14} />
              <span>Remove</span>
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon-sm"
            title="Clear selection (Esc)"
            className="ml-auto"
            onClick={clearSelection}
          >
            <X size={15} />
          </Button>
        </div>
      )}

      <div role="list" aria-multiselectable="true" data-kb-list="" className="flex flex-col gap-0.5">
        {tracks.map((track, idx) => {
          const isPlaying = currentTrack?.id === track.id;
          const liked = likedIds.has(track.id);
          const selected = selectedIndices.has(idx);
          return (
            <div
              key={`${track.id}-${idx}`}
              role="listitem"
              aria-selected={selected}
              tabIndex={0}
              data-kb-item=""
              onClick={(e) => {
                if (e.metaKey || e.ctrlKey) {
                  e.preventDefault();
                  toggleIndex(idx);
                  return;
                }
                if (e.shiftKey) {
                  e.preventDefault();
                  const anchor = anchorIndex ?? idx;
                  selectRange(anchor, idx);
                  setAnchorIndex(anchor);
                  return;
                }
                if (selectedCount > 0) clearSelection();
                player?.setQueue(tracks, idx);
                player?.playCurrent();
              }}
              onKeyDown={(e) => {
                if (e.target !== e.currentTarget) return;

                if (e.key === 'Escape' && selectedCount > 0) {
                  e.preventDefault();
                  e.stopPropagation();
                  clearSelection();
                  return;
                }

                if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
                  e.preventDefault();
                  e.stopPropagation();
                  selectRange(0, tracks.length - 1);
                  setAnchorIndex(idx);
                  return;
                }

                if (e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
                  if (e.key === 'J' || e.key === 'ArrowDown') {
                    e.preventDefault();
                    e.stopPropagation();
                    const nextIdx = Math.min(tracks.length - 1, idx + 1);
                    const anchor = anchorIndex ?? idx;
                    selectRange(anchor, nextIdx);
                    setAnchorIndex(anchor);
                    if (nextIdx !== idx) focusRelativeItem(e.currentTarget, 1);
                    return;
                  }
                  if (e.key === 'K' || e.key === 'ArrowUp') {
                    e.preventDefault();
                    e.stopPropagation();
                    const prevIdx = Math.max(0, idx - 1);
                    const anchor = anchorIndex ?? idx;
                    selectRange(anchor, prevIdx);
                    setAnchorIndex(anchor);
                    if (prevIdx !== idx) focusRelativeItem(e.currentTarget, -1);
                    return;
                  }
                }

                if (e.key === 'x' && !e.ctrlKey && !e.metaKey && !e.altKey) {
                  e.preventDefault();
                  toggleIndex(idx);
                  return;
                }

                if (e.key === 'Enter') {
                  e.preventDefault();
                  if (selectedCount > 0 && selected) {
                    const items = getSelectedTracks();
                    player?.setQueue(items, 0);
                    player?.playCurrent();
                  } else {
                    player?.setQueue(tracks, idx);
                    player?.playCurrent();
                  }
                } else if (e.key === 'a' && !e.ctrlKey && !e.metaKey && !e.altKey) {
                  e.preventDefault();
                  openAddToPlaylistModal(selectedCount > 0 ? getSelectedTracks() : track);
                } else if (
                  (e.key === 'o' && !e.ctrlKey && !e.metaKey && !e.altKey) ||
                  e.key === 'ContextMenu' ||
                  (e.shiftKey && e.key === 'F10')
                ) {
                  e.preventDefault();
                  const rect = e.currentTarget.getBoundingClientRect();
                  handleOpenMenu(track, idx, rect.left + 48, rect.bottom + 2);
                }
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                handleOpenMenu(track, idx, e.clientX, e.clientY);
              }}
              className={cn(
                'grid min-w-0 cursor-pointer grid-cols-[40px_minmax(0,2fr)_minmax(0,1.2fr)_56px_68px] items-center gap-2 overflow-hidden rounded-app-sm px-1.5 py-1.5 transition-colors hover:bg-card focus-visible:bg-card sm:gap-3 sm:px-2.5 max-md:grid-cols-[40px_minmax(0,1fr)_52px_64px] max-sm:grid-cols-[40px_minmax(0,1fr)_auto]',
                isPlaying && 'bg-card-hover',
                selected && 'bg-primary/12 ring-1 ring-inset ring-primary/40 hover:bg-primary/16'
              )}
            >
              <div className="relative size-10 overflow-hidden rounded-app-sm bg-bg-elevated">
                <img src={getAlbumCover(track)} alt="" loading="lazy" className="h-full w-full object-cover" />
                {selected && (
                  <div className="absolute inset-0 flex items-center justify-center bg-primary/80 text-primary-fg">
                    <Check size={18} strokeWidth={3} />
                  </div>
                )}
              </div>
              <div className="min-w-0">
                <div className={cn('truncate text-body font-medium', isPlaying ? 'text-primary' : 'text-fg')}>
                  {getTrackTitle(track)}
                </div>
                <div className="truncate text-meta text-muted">{getTrackArtists(track)}</div>
              </div>
              <div className="truncate text-meta text-muted max-md:hidden">{track.album?.title || ''}</div>
              <div className="text-right text-meta text-muted tabular-nums max-sm:hidden">
                {formatTime(track.duration)}
              </div>
              <div className="flex items-center justify-end gap-0.5">
                <Button
                  variant="ghost"
                  size="icon-sm"
                  title="Like"
                  onClick={(e) => {
                    e.stopPropagation();
                    toggleLikeTrack(track);
                  }}
                  className={cn(liked && 'text-rose-500 hover:text-rose-400')}
                >
                  <Heart size={15} fill={liked ? 'currentColor' : 'none'} />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  title="More"
                  onClick={(e) => {
                    e.stopPropagation();
                    const rect = e.currentTarget.getBoundingClientRect();
                    handleOpenMenu(track, idx, rect.left, rect.bottom + 4);
                  }}
                >
                  <MoreHorizontal size={16} />
                </Button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
