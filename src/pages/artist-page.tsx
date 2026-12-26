import { Play } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { AlbumGrid } from '@/components/album-grid.tsx';
import { TrackList } from '@/components/track-list.tsx';
import { EmptyState } from '@/components/empty-state.tsx';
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
      <div className="detail-header">
        <img src={artist.cover || COVER_PLACEHOLDER} alt="" className="detail-cover detail-cover-round" />
        <div className="detail-info">
          <span className="detail-eyebrow">Artist</span>
          <h1 className="detail-title">{artist.name}</h1>
          <div className="detail-meta">
            {artist.albums.length} albums · {artist.tracks.length} tracks
          </div>
          <div className="detail-actions">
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

      <h2 className="section-heading">Albums</h2>
      <AlbumGrid albums={artist.albums} />
      <h2 className="section-heading">Tracks</h2>
      <TrackList tracks={artist.tracks} />
    </div>
  );
}
