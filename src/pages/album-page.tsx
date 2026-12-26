import { Play } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/track-list.tsx';
import { EmptyState } from '@/components/empty-state.tsx';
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
      <div className="detail-header">
        <img src={album.cover || COVER_PLACEHOLDER} alt="" className="detail-cover" />
        <div className="detail-info">
          <span className="detail-eyebrow">Album</span>
          <h1 className="detail-title">{album.title}</h1>
          <div className="detail-meta">
            {album.artist?.name || ''}
            {album.releaseDate ? ` · ${album.releaseDate}` : ''} · {album.tracks.length} tracks ·{' '}
            {formatTime(album.duration)}
          </div>
          <div className="detail-actions">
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
