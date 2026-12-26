import { useEffect, useState } from 'react';
import { ListMusic, Play, Trash2 } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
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
            <div className="mb-6 flex flex-wrap items-end gap-6">
                <div className="flex size-48 shrink-0 items-center justify-center rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] text-[var(--muted)]">
                    <ListMusic size={56} />
                </div>
                <div className="flex min-w-0 flex-1 flex-col gap-2">
                    <span className="text-[11px] font-semibold uppercase tracking-[0.08em] text-[var(--muted)]">
                        {playlist.isFilePlaylist ? 'Folder Playlist (.m3u8)' : 'Playlist'}
                    </span>
                    <h1 className="m-0 text-[32px] font-bold tracking-[-0.025em]">{playlist.name}</h1>
                    {playlist.description && (
                        <div className="text-[13px] text-[var(--muted)]">{playlist.description}</div>
                    )}
                    <div className="text-[13px] text-[var(--muted)]">{tracks.length} tracks</div>
                    <div className="mt-2 flex flex-wrap items-center gap-2.5">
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
