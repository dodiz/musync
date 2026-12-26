// js/router.js - local-only client-side router
import { getTrackArtists } from './utils.ts';

export const APP_TITLE = 'Musync';

export function navigate(path: string) {
    const normalized = path.startsWith('/') ? path : `/${path}`;
    if (normalized === window.location.pathname) return;
    window.history.pushState({}, '', normalized);
    window.dispatchEvent(new PopStateEvent('popstate'));
}

export function createRouter(ui: any) {
    return async () => {
        if (window.location.hash && window.location.hash.length > 1) {
            const hash = window.location.hash.slice(1);
            if (hash.startsWith('/')) {
                window.history.replaceState(null, '', hash);
            }
        }

        let path = window.location.pathname.replace(/^\/+|\/+$/g, '');
        if (!path || path === 'index.html' || path === 'home') path = 'folders';

        const parts = path.split('/');
        const page = parts[0];
        const param = parts.slice(1).join('/');

        switch (page) {
            case 'folders':
                await ui.renderFoldersPage();
                break;
            case 'folder':
                await ui.renderLocalFolderPage(decodeURIComponent(param));
                break;
            case 'library':
                await ui.renderLibraryPage(param || undefined);
                break;
            case 'playlists':
                await ui.renderLibraryPage('playlists');
                break;
            case 'playlist':
                await ui.renderPlaylistPage(decodeURIComponent(param));
                break;
            case 'album':
                await ui.renderAlbumPage(decodeURIComponent(param));
                break;
            case 'artist':
                await ui.renderArtistPage(decodeURIComponent(param));
                break;
            case 'recent':
                await ui.renderRecentPage();
                break;
            case 'search':
                await ui.renderSearchPage(decodeURIComponent(param));
                break;
            case 'settings':
                await ui.renderSettingsPage();
                break;
            default:
                await ui.renderFoldersPage();
                break;
        }
    };
}

export function updateTabTitle(player: any) {
    if (player?.currentTrack) {
        document.title = `${player.currentTrack.title} • ${getTrackArtists(player.currentTrack)}`;
    } else {
        document.title = APP_TITLE;
    }
}
