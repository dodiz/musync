import { useEffect, useState } from 'react';
import { ListMusic } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/ui/dialog.tsx';
import { Button } from '@/ui/button.tsx';
import { Input } from '@/ui/input.tsx';
import { Textarea } from '@/ui/textarea.tsx';
import { Select } from '@/ui/select.tsx';
import { Badge } from '@/ui/badge.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';

export function PlaylistModals() {
  const {
    folders,
    folderPlaylists,
    dbPlaylists,
    createPlaylistOpen,
    closeCreatePlaylistModal,
    createPlaylistCallback,
    openCreatePlaylistModal,
    addToPlaylistTrack,
    closeAddToPlaylistModal,
    onPlaylistChanged,
  } = useApp();

  const [name, setName] = useState('');
  const [desc, setDesc] = useState('');
  const [folderId, setFolderId] = useState('');

  useEffect(() => {
    if (createPlaylistOpen) {
      setName('');
      setDesc('');
      setFolderId(folders[0]?.id || '');
    }
  }, [createPlaylistOpen, folders]);

  const handleCreate = async () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    try {
      const pl = folderId
        ? await localLibrary.createFolderPlaylist(folderId, trimmed)
        : await db.createPlaylist(trimmed, desc.trim());
      showNotification(folderId ? `Saved "${pl.name}.m3u8"` : `Created "${pl.name}"`);
      const cb = createPlaylistCallback;
      closeCreatePlaylistModal();
      onPlaylistChanged();
      cb?.(pl);
    } catch (err: any) {
      showNotification(`Could not create playlist: ${err?.message || err}`, 'error');
    }
  };

  const locationOptions = [
    ...folders.map((f: any) => ({ value: f.id, label: `Folder: ${f.name} (.m3u8)` })),
    { value: '', label: 'App database only' },
  ];

  const allPlaylists = [...folderPlaylists, ...dbPlaylists];

  return (
    <>
      <Dialog open={createPlaylistOpen} onOpenChange={(o) => !o && closeCreatePlaylistModal()}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>New Playlist</DialogTitle>
          </DialogHeader>
          <Input
            placeholder="Playlist name"
            maxLength={100}
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void handleCreate()}
          />
          <Textarea
            placeholder="Description (optional, app-only playlists)"
            value={desc}
            onChange={(e) => setDesc(e.target.value)}
          />
          <label className="flex flex-col gap-1 text-xs text-muted">
            Save location
            <Select value={folderId} onValueChange={setFolderId} options={locationOptions} className="w-full" />
          </label>
          <DialogFooter>
            <Button variant="secondary" onClick={closeCreatePlaylistModal}>
              Cancel
            </Button>
            <Button variant="primary" onClick={() => void handleCreate()}>
              Create
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={Boolean(addToPlaylistTrack)} onOpenChange={(o) => !o && closeAddToPlaylistModal()}>
        {(() => {
          const pendingTracks = addToPlaylistTrack
            ? Array.isArray(addToPlaylistTrack)
              ? addToPlaylistTrack
              : [addToPlaylistTrack]
            : [];
          const isMulti = pendingTracks.length > 1;
          return (
            <DialogContent>
              <DialogHeader>
                <DialogTitle>
                  {isMulti ? `Add ${pendingTracks.length} Tracks to Playlist` : 'Add to Playlist'}
                </DialogTitle>
              </DialogHeader>
              <div className="flex max-h-65 flex-col gap-1.5 overflow-y-auto">
                {allPlaylists.length === 0 ? (
                  <p className="m-0 text-sm text-muted">No playlists yet.</p>
                ) : (
                  allPlaylists.map((pl: any) => (
                    <Button
                      key={pl.id}
                      variant="secondary"
                      className="justify-between"
                      onClick={async () => {
                        if (pendingTracks.length === 0) return;
                        if (pl.isFilePlaylist) {
                          await localLibrary.addTracksToFolderPlaylist(pl.id, pendingTracks);
                        } else {
                          await db.addTracksToPlaylist(pl.id, pendingTracks);
                        }
                        showNotification(
                          isMulti ? `Added ${pendingTracks.length} tracks to "${pl.name}"` : 'Added to playlist'
                        );
                        onPlaylistChanged();
                        closeAddToPlaylistModal();
                      }}
                    >
                      <span className="flex min-w-0 items-center gap-2 truncate">
                        <ListMusic size={16} className="shrink-0" />
                        <span className="truncate">{pl.name}</span>
                      </span>
                      {pl.isFilePlaylist && <Badge>.m3u8</Badge>}
                    </Button>
                  ))
                )}
              </div>
              <DialogFooter>
                <Button
                  variant="secondary"
                  onClick={() => {
                    const tracksToAdd = pendingTracks;
                    closeAddToPlaylistModal();
                    openCreatePlaylistModal(async (pl) => {
                      if (tracksToAdd.length === 0) return;
                      if (pl.isFilePlaylist) {
                        await localLibrary.addTracksToFolderPlaylist(pl.id, tracksToAdd);
                      } else {
                        await db.addTracksToPlaylist(pl.id, tracksToAdd);
                      }
                      showNotification(
                        tracksToAdd.length > 1
                          ? `Added ${tracksToAdd.length} tracks to "${pl.name}"`
                          : `Added to "${pl.name}"`
                      );
                      onPlaylistChanged();
                    });
                  }}
                >
                  New Playlist
                </Button>
                <Button variant="secondary" onClick={closeAddToPlaylistModal}>
                  Close
                </Button>
              </DialogFooter>
            </DialogContent>
          );
        })()}
      </Dialog>
    </>
  );
}
