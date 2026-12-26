import { useApp } from '@/context/AppContext.tsx';
import { ArtistGrid } from '@/components/ArtistGrid.tsx';
import { AlbumGrid } from '@/components/AlbumGrid.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { localLibrary } from '@/lib/local-library.ts';

export function SearchPage({ query }: { query: string }) {
    const { libraryVersion } = useApp();
    void libraryVersion;

    const results = localLibrary.search(query);

    return (
        <div>
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">Search</h1>
                    <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">
                        {results.tracks.length} tracks · {results.albums.length} albums · {results.artists.length}{' '}
                        artists
                    </p>
                </div>
            </div>

            {results.artists.length > 0 && (
                <>
                    <h2 className="mb-3 mt-6 text-base font-semibold">Artists</h2>
                    <ArtistGrid artists={results.artists.slice(0, 8)} />
                </>
            )}
            {results.albums.length > 0 && (
                <>
                    <h2 className="mb-3 mt-6 text-base font-semibold">Albums</h2>
                    <AlbumGrid albums={results.albums.slice(0, 8)} />
                </>
            )}
            <h2 className="mb-3 mt-6 text-base font-semibold">Tracks</h2>
            <TrackList tracks={results.tracks} emptyText="No matching local tracks." />
        </div>
    );
}
