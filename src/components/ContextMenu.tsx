import { useEffect, useRef } from 'react';
import { useApp } from '@/context/AppContext.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';
import { cn } from '@/lib/utils.ts';

export function ContextMenu() {
    const {
        player,
        contextMenu,
        hideContextMenu,
        likedIds,
        toggleLikeTrack,
        openAddToPlaylistModal,
        navigate,
        onPlaylistChanged,
    } = useApp();

    const menuRef = useRef<HTMLDivElement | null>(null);

    useEffect(() => {
        if (!contextMenu) return;
        const onClick = (e: MouseEvent) => {
            if (!menuRef.current?.contains(e.target as Node)) hideContextMenu();
        };
        document.addEventListener('mousedown', onClick);
        return () => document.removeEventListener('mousedown', onClick);
    }, [contextMenu, hideContextMenu]);

    if (!contextMenu) return null;

    const { track, x, y, playlistId } = contextMenu;
    const liked = likedIds.has(track.id);

    const items: Array<{ label: string; danger?: boolean; action: () => void | Promise<void> }> = [
        {
            label: 'Play now',
            action: () => {
                player?.setQueue([track], 0);
                player?.playCurrent();
            },
        },
        {
            label: 'Play next',
            action: () => {
                player?.enqueue(track, true);
                showNotification('Added to play next');
            },
        },
        {
            label: 'Add to queue',
            action: () => {
                player?.enqueue(track, false);
                showNotification('Added to queue');
            },
        },
        { label: liked ? 'Remove like' : 'Like track', action: () => toggleLikeTrack(track) },
        { label: 'Add to playlist…', action: () => openAddToPlaylistModal(track) },
    ];

    if (track.album?.id) {
        items.push({
            label: 'Go to album',
            action: () => navigate(`/album/${encodeURIComponent(track.album.id)}`),
        });
    }
    if (track.artist?.name) {
        items.push({
            label: 'Go to artist',
            action: () => navigate(`/artist/${encodeURIComponent(`artist:${track.artist.name.toLowerCase()}`)}`),
        });
    }
    if (playlistId) {
        items.push({
            label: 'Remove from playlist',
            danger: true,
            action: async () => {
                if (localLibrary.getFolderPlaylist(playlistId)) {
                    await localLibrary.removeTrackFromFolderPlaylist(playlistId, track.id);
                } else {
                    await db.removeTrackFromPlaylist(playlistId, track.id);
                }
                showNotification('Removed from playlist');
                onPlaylistChanged();
            },
        });
    }

    const left = Math.max(8, Math.min(x, window.innerWidth - 210));
    const top = Math.max(8, Math.min(y, window.innerHeight - items.length * 34 - 16));

    return (
        <div
            ref={menuRef}
            style={{ left, top }}
            className="fixed z-[110] flex w-[196px] flex-col gap-0.5 rounded-[var(--radius-sm)] border border-[var(--border)] bg-[var(--bg-elevated)] p-1 shadow-2xl"
        >
            {items.map((item) => (
                <button
                    key={item.label}
                    type="button"
                    onClick={() => {
                        hideContextMenu();
                        void item.action();
                    }}
                    className={cn(
                        'w-full cursor-pointer rounded-sm px-2.5 py-1.5 text-left text-[13px] transition-colors hover:bg-[var(--card-hover)]',
                        item.danger ? 'text-[var(--danger)]' : 'text-[var(--fg)]'
                    )}
                >
                    {item.label}
                </button>
            ))}
        </div>
    );
}
