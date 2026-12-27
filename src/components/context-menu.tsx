import { useEffect, useRef } from 'react';
import { useApp } from '@/context/app-context.tsx';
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
