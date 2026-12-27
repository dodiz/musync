import { useEffect, useRef } from 'react';
import { useApp } from '@/context/app-context.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';
import { cn } from '@/lib/utils.ts';

export function ContextMenu() {
  const { player, contextMenu, hideContextMenu, openAddToPlaylistModal, navigate, onPlaylistChanged } = useApp();

  const menuRef = useRef<HTMLDivElement | null>(null);
  const prevFocusRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!contextMenu) return;
    prevFocusRef.current = document.activeElement as HTMLElement | null;
    const firstBtn = menuRef.current?.querySelector<HTMLButtonElement>('[role="menuitem"]');
    firstBtn?.focus();

    const onClick = (e: MouseEvent) => {
      if (!menuRef.current?.contains(e.target as Node)) hideContextMenu();
    };
    const onKeyDown = (e: KeyboardEvent) => {
      const buttons = Array.from(menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []);
      if (buttons.length === 0) return;
      const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);

      switch (e.key) {
        case 'ArrowDown':
        case 'j':
          e.preventDefault();
          e.stopPropagation();
          buttons[(idx + 1) % buttons.length].focus();
          break;
        case 'ArrowUp':
        case 'k':
          e.preventDefault();
          e.stopPropagation();
          buttons[(idx - 1 + buttons.length) % buttons.length].focus();
          break;
        case 'Home':
        case 'g':
          e.preventDefault();
          e.stopPropagation();
          buttons[0].focus();
          break;
        case 'End':
        case 'G':
          e.preventDefault();
          e.stopPropagation();
          buttons[buttons.length - 1].focus();
          break;
        case 'Escape':
        case 'q':
          e.preventDefault();
          e.stopPropagation();
          hideContextMenu();
          prevFocusRef.current?.focus();
          break;
      }
    };
    document.addEventListener('mousedown', onClick);
    document.addEventListener('keydown', onKeyDown, true);
    return () => {
      document.removeEventListener('mousedown', onClick);
      document.removeEventListener('keydown', onKeyDown, true);
    };
  }, [contextMenu, hideContextMenu]);

  if (!contextMenu) return null;

  const { track, tracks, x, y, playlistId } = contextMenu;
  const targetTracks = tracks && tracks.length > 0 ? tracks : [track];
  const isMulti = targetTracks.length > 1;
  const countLabel = isMulti ? ` (${targetTracks.length})` : '';

  const items: Array<{ label: string; danger?: boolean; action: () => void | Promise<void> }> = [
    {
      label: `Play next${countLabel}`,
      action: () => {
        player?.enqueueMany(targetTracks, true);
        showNotification(isMulti ? `Added ${targetTracks.length} tracks to play next` : 'Added to play next');
      },
    },
    {
      label: `Add to queue${countLabel}`,
      action: () => {
        player?.enqueueMany(targetTracks, false);
        showNotification(isMulti ? `Added ${targetTracks.length} tracks to queue` : 'Added to queue');
      },
    },
    {
      label: isMulti ? `Add ${targetTracks.length} to playlist…` : 'Add to playlist…',
      action: () => openAddToPlaylistModal(isMulti ? targetTracks : track),
    },
  ];

  if (!isMulti && track.album?.id) {
    items.push({
      label: 'Go to album',
      action: () => navigate(`/album/${encodeURIComponent(track.album.id)}`),
    });
  }
  if (!isMulti && track.artist?.name) {
    items.push({
      label: 'Go to artist',
      action: () => navigate(`/artist/${encodeURIComponent(`artist:${track.artist.name.toLowerCase()}`)}`),
    });
  }
  if (playlistId) {
    items.push({
      label: isMulti ? `Remove ${targetTracks.length} from playlist` : 'Remove from playlist',
      danger: true,
      action: async () => {
        const ids = targetTracks.map((t) => t.id);
        if (localLibrary.getFolderPlaylist(playlistId)) {
          await localLibrary.removeTracksFromFolderPlaylist(playlistId, ids);
        } else {
          await db.removeTracksFromPlaylist(playlistId, ids);
        }
        showNotification(isMulti ? `Removed ${targetTracks.length} tracks from playlist` : 'Removed from playlist');
        onPlaylistChanged();
      },
    });
  }

  const left = Math.max(8, Math.min(x, window.innerWidth - 210));
  const top = Math.max(8, Math.min(y, window.innerHeight - items.length * 34 - 16));

  return (
    <div
      ref={menuRef}
      role="menu"
      style={{ left, top }}
      className="fixed z-110 flex w-49 flex-col gap-0.5 rounded-app-sm border border-border bg-bg-elevated p-1 shadow-2xl"
    >
      {items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          onClick={() => {
            hideContextMenu();
            prevFocusRef.current?.focus();
            void item.action();
          }}
          className={cn(
            'w-full cursor-pointer rounded-sm px-2.5 py-1.5 text-left text-body transition-colors hover:bg-card-hover focus-visible:bg-card-hover focus-visible:outline-none',
            item.danger ? 'text-danger' : 'text-fg'
          )}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}
