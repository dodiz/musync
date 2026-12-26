import { Heart, MoreHorizontal } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { EmptyState } from './EmptyState.tsx';
import { formatTime, getAlbumCover, getTrackArtists, getTrackTitle } from '@/lib/utils.ts';
import { cn } from '@/lib/utils.ts';

export interface TrackListProps {
    tracks: any[];
    emptyText?: string;
    playlistId?: string;
}

export function TrackList({ tracks, emptyText = 'No tracks here yet.', playlistId }: TrackListProps) {
    const { player, currentTrack, likedIds, toggleLikeTrack, showTrackContextMenu } = useApp();

    if (!tracks || tracks.length === 0) {
        return <EmptyState description={emptyText} />;
    }

    return (
        <div className="flex flex-col gap-0.5">
            {tracks.map((track, idx) => {
                const isPlaying = currentTrack?.id === track.id;
                const liked = likedIds.has(track.id);
                return (
                    <div
                        key={`${track.id}-${idx}`}
                        onClick={() => {
                            player?.setQueue(tracks, idx);
                            player?.playCurrent();
                        }}
                        onContextMenu={(e) => {
                            e.preventDefault();
                            showTrackContextMenu(track, e.clientX, e.clientY, playlistId);
                        }}
                        className={cn(
                            'grid cursor-pointer grid-cols-[32px_40px_minmax(0,2fr)_minmax(0,1.2fr)_56px_76px] items-center gap-3 rounded-[var(--radius-sm)] px-2.5 py-1.5 transition-colors hover:bg-[var(--card)] max-sm:grid-cols-[40px_minmax(0,1fr)_auto]',
                            isPlaying && 'bg-[var(--card-hover)]'
                        )}
                    >
                        <div className="text-center text-xs text-[var(--muted)] tabular-nums max-sm:hidden">
                            {track.trackNumber || idx + 1}
                        </div>
                        <img
                            src={getAlbumCover(track)}
                            alt=""
                            loading="lazy"
                            className="size-10 rounded-[6px] bg-[var(--bg-elevated)] object-cover"
                        />
                        <div className="min-w-0">
                            <div
                                className={cn(
                                    'truncate text-[13px] font-medium',
                                    isPlaying ? 'text-[var(--primary)]' : 'text-[var(--fg)]'
                                )}
                            >
                                {getTrackTitle(track)}
                            </div>
                            <div className="truncate text-xs text-[var(--muted)]">{getTrackArtists(track)}</div>
                        </div>
                        <div className="truncate text-xs text-[var(--muted)] max-sm:hidden">
                            {track.album?.title || ''}
                        </div>
                        <div className="text-right text-xs text-[var(--muted)] tabular-nums max-sm:hidden">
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
