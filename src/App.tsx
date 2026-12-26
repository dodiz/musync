import { useEffect, useRef } from 'react';
import { AppProvider, useApp } from '@/context/AppContext.tsx';
import { Sidebar } from '@/components/Sidebar.tsx';
import { TopBar } from '@/components/TopBar.tsx';
import { PlayerBar } from '@/components/PlayerBar.tsx';
import { SidePanel } from '@/components/SidePanel.tsx';
import { FullscreenOverlay } from '@/components/FullscreenOverlay.tsx';
import { ContextMenu } from '@/components/ContextMenu.tsx';
import { PlaylistModals } from '@/components/PlaylistModals.tsx';
import { ToastViewport } from '@/ui/toast.tsx';
import { FoldersPage } from '@/pages/FoldersPage.tsx';
import { FolderDetailPage } from '@/pages/FolderDetailPage.tsx';
import { LibraryPage } from '@/pages/LibraryPage.tsx';
import { AlbumPage } from '@/pages/AlbumPage.tsx';
import { ArtistPage } from '@/pages/ArtistPage.tsx';
import { PlaylistPage } from '@/pages/PlaylistPage.tsx';
import { RecentPage } from '@/pages/RecentPage.tsx';
import { SearchPage } from '@/pages/SearchPage.tsx';
import { SettingsPage } from '@/pages/SettingsPage.tsx';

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
