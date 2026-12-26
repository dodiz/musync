import { getTrackArtists } from './utils.ts';

export const APP_TITLE = 'Musync';

export interface RouteState {
    page: 'folders' | 'local-folder' | 'library' | 'album' | 'artist' | 'playlist' | 'recent' | 'search' | 'settings';
    param: string;
}

export function parseRoute(pathname = window.location.pathname): RouteState {
    let path = pathname.replace(/^\/+|\/+$/g, '');
    if (!path || path === 'index.html' || path === 'home') path = 'folders';

    const parts = path.split('/');
    const seg = parts[0];
    const param = decodeURIComponent(parts.slice(1).join('/'));

    switch (seg) {
        case 'folders':
            return { page: 'folders', param: '' };
        case 'folder':
            return { page: 'local-folder', param };
        case 'library':
            return { page: 'library', param: param || 'tracks' };
        case 'playlists':
            return { page: 'library', param: 'playlists' };
        case 'playlist':
            return { page: 'playlist', param };
        case 'album':
            return { page: 'album', param };
        case 'artist':
            return { page: 'artist', param };
        case 'recent':
            return { page: 'recent', param: '' };
        case 'search':
            return { page: 'search', param };
        case 'settings':
            return { page: 'settings', param: '' };
        default:
            return { page: 'folders', param: '' };
    }
}

export function navigate(path: string, replace = false): void {
    const normalized = path.startsWith('/') ? path : `/${path}`;
    if (normalized === window.location.pathname && !replace) return;
    if (replace) window.history.replaceState({}, '', normalized);
    else window.history.pushState({}, '', normalized);
    window.dispatchEvent(new PopStateEvent('popstate'));
}

export function updateTabTitle(track: any): void {
    if (track) {
        document.title = `${track.title} • ${getTrackArtists(track)}`;
    } else {
        document.title = APP_TITLE;
    }
}
