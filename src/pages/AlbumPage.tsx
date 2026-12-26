import { Play } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
import { localLibrary } from '@/lib/local-library.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';
import { formatTime } from '@/lib/utils.ts';

export function AlbumPage({ albumId }: { albumId: string }) {
    const { player, navigate, libraryVersion } = useApp();
    void libraryVersion;

    const album = localLibrary.getAlbum(albumId);
    if (!album) {
        return (
            <EmptyState
                title="Album not found"
                actions={
                    <Button variant="secondary" onClick={() => navigate('/library')}>
                        Back to Library
                    </Button>
                }
            />
        );
    }

    return (
        <div>
            <div className="mb-6 flex flex-wrap items-end gap-6">
                <img
                    src={album.cover || COVER_PLACEHOLDER}
                    alt=""
                    className="size-48 shrink-0 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] object-cover"
                />
                <div className="flex min-w-0 flex-1 flex-col gap-2">
                    <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--muted)]">
                        Album
                    </span>
                    <h1 className="m-0 text-[32px] font-bold tracking-[-0.025em]">{album.title}</h1>
                    <div className="text-[13px] text-[var(--muted)]">
                        {album.artist?.name || ''}
                        {album.releaseDate ? ` · ${album.releaseDate}` : ''} · {album.tracks.length} tracks ·{' '}
                        {formatTime(album.duration)}
                    </div>
                    <div className="mt-2 flex flex-wrap items-center gap-2.5">
                        <Button
                            variant="primary"
                            onClick={() => {
                                player?.setQueue(album.tracks, 0);
                                player?.playCurrent();
                            }}
                        >
                            <Play size={16} fill="currentColor" />
                            <span>Play</span>
                        </Button>
                    </div>
                </div>
            </div>

            <TrackList tracks={album.tracks} />
        </div>
    );
}
