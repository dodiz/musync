import { Heart, MoreHorizontal } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { EmptyState } from './empty-state.tsx';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle } from '@/lib/utils.ts';
import { cn } from '@/lib/utils.ts';

export interface TrackListProps {
  tracks: any[];
  emptyText?: string;
  playlistId?: string;
}

export function TrackList({ tracks, emptyText = 'No tracks here yet.', playlistId }: TrackListProps) {
  const { player, currentTrack, likedIds, toggleLikeTrack, showTrackContextMenu, openAddToPlaylistModal } = useApp();

  if (!tracks || tracks.length === 0) {
    return <EmptyState description={emptyText} />;
  }

  return (
    <div role="list" data-kb-list="" className="flex flex-col gap-0.5">
      {tracks.map((track, idx) => {
        const isPlaying = currentTrack?.id === track.id;
        const liked = likedIds.has(track.id);
        return (
          <div
            key={`${track.id}-${idx}`}
            role="listitem"
            tabIndex={0}
            data-kb-item=""
            onClick={() => {
              player?.setQueue(tracks, idx);
              player?.playCurrent();
            }}
            onKeyDown={(e) => {
              if (e.target !== e.currentTarget) return;
              if (e.key === 'Enter') {
                e.preventDefault();
                player?.setQueue(tracks, idx);
                player?.playCurrent();
              } else if (e.key === 'a' && !e.ctrlKey && !e.metaKey && !e.altKey) {
                e.preventDefault();
                openAddToPlaylistModal(track);
              } else if (
                (e.key === 'o' && !e.ctrlKey && !e.metaKey && !e.altKey) ||
                e.key === 'ContextMenu' ||
                (e.shiftKey && e.key === 'F10')
              ) {
                e.preventDefault();
                const rect = e.currentTarget.getBoundingClientRect();
                showTrackContextMenu(track, rect.left + 48, rect.bottom + 2, playlistId);
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              showTrackContextMenu(track, e.clientX, e.clientY, playlistId);
            }}
            className={cn(
              'grid min-w-0 cursor-pointer grid-cols-[40px_minmax(0,2fr)_minmax(0,1.2fr)_56px_68px] items-center gap-2 overflow-hidden rounded-app-sm px-1.5 py-1.5 transition-colors hover:bg-card focus-visible:bg-card sm:gap-3 sm:px-2.5 max-md:grid-cols-[40px_minmax(0,1fr)_52px_64px] max-sm:grid-cols-[40px_minmax(0,1fr)_auto]',
              isPlaying && 'bg-card-hover'
            )}
          >
            <img
              src={getAlbumCover(track)}
              alt=""
              loading="lazy"
              className="size-10 rounded-app-sm bg-bg-elevated object-cover"
            />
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
                  showTrackContextMenu(track, rect.left, rect.bottom + 4, playlistId);
                }}
              >
                <MoreHorizontal size={16} />
              </Button>
            </div>
          </div>
        );
      })}
    </div>
  );
}
