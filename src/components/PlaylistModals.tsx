import { useEffect, useState } from 'react';
import { ListMusic } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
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
                    <label className="flex flex-col gap-1 text-xs text-[var(--muted)]">
                        Save location
                        <Select
                            value={folderId}
                            onValueChange={setFolderId}
                            options={locationOptions}
                            className="w-full"
                        />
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
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Add to Playlist</DialogTitle>
                    </DialogHeader>
                    <div className="flex max-h-[260px] flex-col gap-1.5 overflow-y-auto">
                        {allPlaylists.length === 0 ? (
                            <p className="m-0 text-sm text-[var(--muted)]">No playlists yet.</p>
                        ) : (
                            allPlaylists.map((pl: any) => (
                                <Button
                                    key={pl.id}
                                    variant="secondary"
                                    className="justify-between"
                                    onClick={async () => {
                                        if (!addToPlaylistTrack) return;
                                        if (pl.isFilePlaylist) {
                                            await localLibrary.addTrackToFolderPlaylist(pl.id, addToPlaylistTrack);
                                        } else {
                                            await db.addTrackToPlaylist(pl.id, addToPlaylistTrack);
                                        }
                                        showNotification('Added to playlist');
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
                                const track = addToPlaylistTrack;
                                closeAddToPlaylistModal();
                                openCreatePlaylistModal(async (pl) => {
                                    if (!track) return;
                                    if (pl.isFilePlaylist) {
                                        await localLibrary.addTrackToFolderPlaylist(pl.id, track);
                                    } else {
                                        await db.addTrackToPlaylist(pl.id, track);
                                    }
                                    showNotification(`Added to "${pl.name}"`);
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
            </Dialog>
        </>
    );
}
