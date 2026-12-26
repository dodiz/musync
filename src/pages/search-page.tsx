import { useApp } from '@/context/app-context.tsx';
import { ArtistGrid } from '@/components/artist-grid.tsx';
import { AlbumGrid } from '@/components/album-grid.tsx';
import { TrackList } from '@/components/track-list.tsx';
import { localLibrary } from '@/lib/local-library.ts';

export function SearchPage({ query }: { query: string }) {
  const { libraryVersion } = useApp();
  void libraryVersion;

  const results = localLibrary.search(query);

  return (
    <div>
      <div className="page-header">
        <div>
          <h1 className="page-title">Search</h1>
          <p className="page-subtitle">
            {results.tracks.length} tracks · {results.albums.length} albums · {results.artists.length} artists
          </p>
        </div>
      </div>

      {results.artists.length > 0 && (
        <>
          <h2 className="section-heading">Artists</h2>
          <ArtistGrid artists={results.artists.slice(0, 8)} />
        </>
      )}
      {results.albums.length > 0 && (
        <>
          <h2 className="section-heading">Albums</h2>
          <AlbumGrid albums={results.albums.slice(0, 8)} />
        </>
      )}
      <h2 className="section-heading">Tracks</h2>
      <TrackList tracks={results.tracks} emptyText="No matching local tracks." />
    </div>
  );
}
