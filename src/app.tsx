import { useEffect, useRef } from 'react';
import { AppProvider, useApp } from '@/context/app-context.tsx';
import { Sidebar } from '@/components/sidebar.tsx';
import { TopBar } from '@/components/top-bar.tsx';
import { PlayerBar } from '@/components/player-bar.tsx';
import { SidePanel } from '@/components/side-panel.tsx';
import { FullscreenOverlay } from '@/components/fullscreen-overlay.tsx';
import { ContextMenu } from '@/components/context-menu.tsx';
import { PlaylistModals } from '@/components/playlist-modals.tsx';
import { ToastViewport } from '@/ui/toast.tsx';
import { FoldersPage } from '@/pages/folders-page.tsx';
import { FolderDetailPage } from '@/pages/folder-detail-page.tsx';
import { LibraryPage } from '@/pages/library-page.tsx';
import { AlbumPage } from '@/pages/album-page.tsx';
import { ArtistPage } from '@/pages/artist-page.tsx';
import { PlaylistPage } from '@/pages/playlist-page.tsx';
import { RecentPage } from '@/pages/recent-page.tsx';
import { SearchPage } from '@/pages/search-page.tsx';
import { SettingsPage } from '@/pages/settings-page.tsx';

function AppShell() {
  const { route } = useApp();
  const mainViewRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (mainViewRef.current) mainViewRef.current.scrollTop = 0;
  }, [route.page, route.param]);

  const renderPage = () => {
    switch (route.page) {
      case 'folders':
        return <FoldersPage />;
      case 'local-folder':
        return <FolderDetailPage folderId={route.param} />;
      case 'library':
        return <LibraryPage initialTab={route.param || 'tracks'} />;
      case 'album':
        return <AlbumPage albumId={route.param} />;
      case 'artist':
        return <ArtistPage artistId={route.param} />;
      case 'playlist':
        return <PlaylistPage playlistId={route.param} />;
      case 'recent':
        return <RecentPage />;
      case 'search':
        return <SearchPage query={route.param} />;
      case 'settings':
        return <SettingsPage />;
      default:
        return <FoldersPage />;
    }
  };

  return (
    <div className="flex h-full flex-col overflow-hidden bg-[var(--bg)] text-[var(--fg)]">
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          <TopBar />
          <main ref={mainViewRef} className="flex-1 overflow-y-auto px-7 pb-9 pt-6 max-sm:px-4">
            <div className="mx-auto max-w-[1280px]">{renderPage()}</div>
          </main>
        </div>
        <SidePanel />
      </div>
      <PlayerBar />
      <FullscreenOverlay />
      <ContextMenu />
      <PlaylistModals />
      <ToastViewport />
    </div>
  );
}

export function App() {
  return (
    <AppProvider>
      <AppShell />
    </AppProvider>
  );
}
