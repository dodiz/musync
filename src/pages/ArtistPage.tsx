import { Play } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { AlbumGrid } from '@/components/AlbumGrid.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
import { localLibrary } from '@/lib/local-library.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';

export function ArtistPage({ artistId }: { artistId: string }) {
    const { player, navigate, libraryVersion } = useApp();
    void libraryVersion;

    const artist = localLibrary.getArtist(artistId);
    if (!artist) {
        return (
            <EmptyState
                title="Artist not found"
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
                    src={artist.cover || COVER_PLACEHOLDER}
                    alt=""
                    className="size-48 shrink-0 rounded-full border border-[var(--border)] bg-[var(--card)] object-cover"
                />
                <div className="flex min-w-0 flex-1 flex-col gap-2">
                    <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--muted)]">
                        Artist
                    </span>
                    <h1 className="m-0 text-[32px] font-bold tracking-[-0.025em]">{artist.name}</h1>
                    <div className="text-[13px] text-[var(--muted)]">
                        {artist.albums.length} albums · {artist.tracks.length} tracks
                    </div>
                    <div className="mt-2 flex flex-wrap items-center gap-2.5">
                        <Button
                            variant="primary"
                            onClick={() => {
                                player?.setQueue(artist.tracks, 0);
                                player?.playCurrent();
                            }}
                        >
                            <Play size={16} fill="currentColor" />
                            <span>Play All</span>
                        </Button>
                    </div>
                </div>
            </div>

            <h2 className="mb-3 mt-6 text-base font-semibold">Albums</h2>
            <AlbumGrid albums={artist.albums} />
            <h2 className="mb-3 mt-6 text-base font-semibold">Tracks</h2>
            <TrackList tracks={artist.tracks} />
        </div>
    );
}
