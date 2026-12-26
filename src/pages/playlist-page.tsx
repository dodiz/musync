import { useEffect, useState } from 'react';
import { ListMusic, Play, Trash2 } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/track-list.tsx';
import { EmptyState } from '@/components/empty-state.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';

export function PlaylistPage({ playlistId }: { playlistId: string }) {
  const { player, navigate, libraryVersion, playlistVersion, onPlaylistChanged } = useApp();
  const [playlist, setPlaylist] = useState<any>(undefined);
  const [pinned, setPinned] = useState(false);

  useEffect(() => {
    let cancelled = false;
    async function load() {
      const filePl = localLibrary.getFolderPlaylist(playlistId);
      const pl = filePl || (await db.getPlaylist(playlistId));
      const isP = pl ? await db.isPinned(pl.id) : false;
      if (!cancelled) {
        setPlaylist(pl ?? null);
        setPinned(isP);
      }
    }
    void load();
    return () => {
      cancelled = true;
    };
  }, [playlistId, libraryVersion, playlistVersion]);

  if (playlist === undefined) return null;
  if (!playlist) {
    return (
      <EmptyState
        title="Playlist not found"
        actions={
          <Button variant="secondary" onClick={() => navigate('/playlists')}>
            Back to Playlists
          </Button>
        }
      />
    );
  }

  const tracks = localLibrary.hydrateTracks(playlist.tracks);

  return (
    <div>
      <div className="detail-header">
        <div className="detail-cover flex items-center justify-center text-muted">
          <ListMusic size={56} />
        </div>
        <div className="detail-info">
          <span className="detail-eyebrow">{playlist.isFilePlaylist ? 'Folder Playlist (.m3u8)' : 'Playlist'}</span>
          <h1 className="detail-title">{playlist.name}</h1>
          {playlist.description && <div className="detail-meta">{playlist.description}</div>}
          <div className="detail-meta">{tracks.length} tracks</div>
          <div className="detail-actions">
            {tracks.length > 0 && (
              <Button
                variant="primary"
                onClick={() => {
                  player?.setQueue(tracks, 0);
                  player?.playCurrent();
                }}
              >
                <Play size={16} fill="currentColor" />
                <span>Play</span>
              </Button>
            )}
            <Button
              variant="secondary"
              onClick={async () => {
                const nowPinned = await db.togglePin({
                  id: playlist.id,
                  title: playlist.name,
                  href: `/playlist/${encodeURIComponent(playlist.id)}`,
                });
                setPinned(nowPinned);
                onPlaylistChanged();
              }}
            >
              {pinned ? 'Unpin' : 'Pin'}
            </Button>
            <Button
              variant="danger"
              onClick={async () => {
                if (playlist.isFilePlaylist) {
                  await localLibrary.deleteFolderPlaylist(playlist.id);
                } else {
                  await db.deletePlaylist(playlist.id);
                }
                showNotification('Playlist deleted');
                onPlaylistChanged();
                navigate('/playlists');
              }}
            >
              <Trash2 size={16} />
              <span>{playlist.isFilePlaylist ? 'Delete .m3u8' : 'Delete'}</span>
            </Button>
          </div>
        </div>
      </div>

      <TrackList
        tracks={tracks}
        playlistId={playlist.id}
        emptyText="Add tracks to this playlist using the + or menu button on any song."
      />
    </div>
  );
}
