// js/local-library.js - Electron native multi-folder library scanner, index, and Fuse search
import Fuse from 'fuse.js';
import { db } from './db.ts';
import { readTrackMetadata, COVER_PLACEHOLDER } from './metadata.ts';
import { lyricsManager } from './lyrics.ts';

export const AUDIO_EXTENSIONS = ['.flac', '.mp3', '.m4a', '.wav', '.ogg', '.aac', '.opus', '.webm'];
const IMAGE_EXTENSIONS = ['.jpg', '.jpeg', '.png', '.webp'];
const PLAYLIST_EXTENSIONS = ['.m3u', '.m3u8'];
const COVER_BASENAMES = new Set(['cover', 'folder', 'front', 'album', 'artwork']);

export function isPlaylistFilename(name: string): boolean {
    const lower = String(name || '').toLowerCase();
    return PLAYLIST_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

function normalizeRelPath(p: string): string {
    const parts = String(p || '')
        .replace(/\\/g, '/')
        .split('/');
    const out = [];
    for (const part of parts) {
        if (!part || part === '.') continue;
        if (part === '..') out.pop();
        else out.push(part);
    }
    return out.join('/');
}

function relativeFromDir(fromDir: string, toPath: string): string {
    const fromParts = fromDir ? fromDir.replace(/\\/g, '/').split('/').filter(Boolean) : [];
    const toParts = toPath.replace(/\\/g, '/').split('/').filter(Boolean);
    let common = 0;
    while (common < fromParts.length && common < toParts.length && fromParts[common] === toParts[common]) {
        common++;
    }
    return [...Array.from({ length: fromParts.length - common }, () => '..'), ...toParts.slice(common)].join('/');
}

function sanitizePlaylistFilename(name: string): string {
    return (
        String(name || 'Playlist')
            .trim()
            // eslint-disable-next-line no-control-regex
            .replace(/[<>:"/\\|?*\x00-\x1f]/g, '_')
            .replace(/\.+$/, '') || 'Playlist'
    );
}

export function serializeM3U8(playlistDir: string, tracks: any[] = []): string {
    const lines = ['#EXTM3U'];
    for (const track of tracks) {
        const dur = Math.round(Number(track.duration) || -1);
        const artist = track.artist?.name || '';
        const title = track.title || '';
        lines.push(`#EXTINF:${dur},${artist ? `${artist} - ${title}` : title}`);
        if (track.relativePath && track.folderId === track._playlistFolderId) {
            lines.push(relativeFromDir(playlistDir, track.relativePath));
        } else if (track.filePath) {
            lines.push(track.filePath);
        } else if (track.relativePath) {
            lines.push(track.relativePath);
        }
    }
    return lines.join('\n') + '\n';
}

export function parseM3U8Entries(
    text: string,
    playlistDir = ''
): Array<{ raw: string; isAbs: boolean; resolvedRel: string }> {
    const entries = [];
    for (const rawLine of String(text || '').split(/\r?\n/)) {
        const line = rawLine.trim();
        if (!line || line.startsWith('#')) continue;
        const clean = line.replace(/\\/g, '/');
        const isAbs = clean.startsWith('/') || /^[a-zA-Z]:\//.test(clean);
        entries.push({
            raw: clean,
            isAbs,
            resolvedRel: isAbs ? clean : normalizeRelPath(playlistDir ? `${playlistDir}/${clean}` : clean),
        });
    }
    return entries;
}

export function isAudioFilename(name: string): boolean {
    const lower = String(name || '').toLowerCase();
    return AUDIO_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

export function findSiblingAssets(fileEntries: any[], targetRelativePath: string) {
    const lastSlash = targetRelativePath.lastIndexOf('/');
    const dir = lastSlash === -1 ? '' : targetRelativePath.slice(0, lastSlash);
    const filename = lastSlash === -1 ? targetRelativePath : targetRelativePath.slice(lastSlash + 1);
    const lastDot = filename.lastIndexOf('.');
    const baseLower = (lastDot === -1 ? filename : filename.slice(0, lastDot)).toLowerCase();

    let exactCover = null;
    let folderCover = null;
    let lrc = null;

    for (const item of fileEntries) {
        if (item.dir !== dir) continue;
        const fName = item.name;
        const fDot = fName.lastIndexOf('.');
        const fBase = (fDot === -1 ? fName : fName.slice(0, fDot)).toLowerCase();
        const fExt = fDot === -1 ? '' : fName.slice(fDot).toLowerCase();

        if (fExt === '.lrc' && fBase === baseLower) {
            lrc = item;
        } else if (IMAGE_EXTENSIONS.includes(fExt)) {
            if (fBase === baseLower) exactCover = item;
            else if (!folderCover && COVER_BASENAMES.has(fBase)) folderCover = item;
        }
    }

    const cover = exactCover || folderCover;
    return {
        siblingCoverPath: cover?.path || null,
        siblingLrcPath: lrc?.path || null,
        siblingCoverFile: cover?.file || null,
        siblingLrcFile: lrc?.file || null,
    };
}

export function makeTrackId(folderId: string, relativePath: string): string {
    return `local:${folderId}:${relativePath}`;
}

export function buildLibraryIndexes(tracks: any[]) {
    const trackById = new Map();
    const albumMap = new Map();
    const artistMap = new Map();

    for (const track of tracks) {
        trackById.set(track.id, track);

        const albumTitle = track.album?.title || 'Unknown Album';
        const albumArtist = track.album?.artist?.name || track.artist?.name || 'Unknown Artist';
        const albumId = track.album?.id || `album:${albumArtist.toLowerCase()}::${albumTitle.toLowerCase()}`;
        if (!albumMap.has(albumId)) {
            albumMap.set(albumId, {
                id: albumId,
                title: albumTitle,
                artist: { name: albumArtist },
                cover: track.album?.cover || COVER_PLACEHOLDER,
                releaseDate: track.album?.releaseDate || null,
                tracks: [],
                duration: 0,
            });
        }
        const album = albumMap.get(albumId);
        if (album.cover === COVER_PLACEHOLDER && track.album?.cover && track.album.cover !== COVER_PLACEHOLDER) {
            album.cover = track.album.cover;
        }
        if (!album.releaseDate && track.album?.releaseDate) album.releaseDate = track.album.releaseDate;
        album.tracks.push(track);
        album.duration += track.duration || 0;

        const credited = track.artists?.length ? track.artists : [{ name: 'Unknown Artist' }];
        const seenNames = new Set();
        for (const a of credited) {
            const name = a?.name || 'Unknown Artist';
            const key = name.toLowerCase();
            if (seenNames.has(key)) continue;
            seenNames.add(key);
            const artistId = `artist:${key}`;
            if (!artistMap.has(artistId)) {
                artistMap.set(artistId, {
                    id: artistId,
                    name,
                    cover: track.album?.cover || COVER_PLACEHOLDER,
                    tracks: [],
                    albumIds: new Set(),
                });
            }
            const artist = artistMap.get(artistId);
            if (artist.cover === COVER_PLACEHOLDER && track.album?.cover && track.album.cover !== COVER_PLACEHOLDER) {
                artist.cover = track.album.cover;
            }
            artist.tracks.push(track);
            artist.albumIds.add(albumId);
        }
    }

    for (const album of albumMap.values()) {
        album.tracks.sort((a: any, b: any) => {
            const dA = a.discNumber || 1;
            const dB = b.discNumber || 1;
            if (dA !== dB) return dA - dB;
            const tA = a.trackNumber || 9999;
            const tB = b.trackNumber || 9999;
            if (tA !== tB) return tA - tB;
            return (a.title || '').localeCompare(b.title || '');
        });
    }

    const albums = Array.from(albumMap.values()).sort((a, b) => a.title.localeCompare(b.title));
    const artists = Array.from(artistMap.values())
        .map((a) => ({
            ...a,
            albums: Array.from(a.albumIds)
                .map((id) => albumMap.get(id))
                .filter(Boolean)
                .sort((x, y) => x.title.localeCompare(y.title)),
        }))
        .sort((a, b) => a.name.localeCompare(b.name));

    return { trackById, albumMap, artistMap: new Map(artists.map((a) => [a.id, a])), albums, artists };
}

export class LocalLibrary {
    folders: any[];
    tracksByFolder: Map<string, any[]>;
    folderPlaylistsByFolder: Map<string, any[]>;
    folderPlaylists: any[];
    tracks: any[];
    trackById: Map<string, any>;
    albums: any[];
    albumMap: Map<string, any>;
    artists: any[];
    artistMap: Map<string, any>;
    _fuseTracks: Fuse<any> | null;
    _fuseAlbums: Fuse<any> | null;
    _fuseArtists: Fuse<any> | null;
    _listeners: Set<(reason: string) => void>;
    isScanning: boolean;
    _pendingRescan: Set<string>;
    _unsubscribeWatcher: (() => void) | null;

    constructor() {
        this.folders = []; // { id, name, path, addedAt, trackCount, scanning, error }
        this.tracksByFolder = new Map();
        this.folderPlaylistsByFolder = new Map();
        this.folderPlaylists = [];
        this.tracks = [];
        this.trackById = new Map();
        this.albums = [];
        this.albumMap = new Map();
        this.artists = [];
        this.artistMap = new Map();
        this._fuseTracks = null;
        this._fuseAlbums = null;
        this._fuseArtists = null;
        this._listeners = new Set();
        this.isScanning = false;
        this._pendingRescan = new Set();
        this._unsubscribeWatcher = null;
    }

    subscribe(listener: (reason: string) => void): () => void {
        this._listeners.add(listener);
        return () => {
            this._listeners.delete(listener);
        };
    }

    _emit(reason = 'update') {
        for (const fn of this._listeners) {
            try {
                fn(reason);
            } catch (err: any) {
                console.error('[local-library] listener error:', err);
            }
        }
    }

    _revokeTracks(tracks: any[] = []): void {
        for (const t of tracks) {
            if (t?._ownsCoverUrl && t.album?.cover?.startsWith('blob:')) {
                try {
                    URL.revokeObjectURL(t.album.cover);
                } catch {
                    // ignore
                }
            }
        }
    }

    _rebuildIndexes() {
        const all = [];
        for (const folder of this.folders) {
            const list = this.tracksByFolder.get(folder.id) || [];
            folder.trackCount = list.length;
            all.push(...list);
        }
        all.sort((a, b) => {
            const art = (a.artist?.name || '').localeCompare(b.artist?.name || '');
            if (art !== 0) return art;
            const alb = (a.album?.title || '').localeCompare(b.album?.title || '');
            if (alb !== 0) return alb;
            return (a.trackNumber || 9999) - (b.trackNumber || 9999);
        });

        this.tracks = all;
        const { trackById, albumMap, artistMap, albums, artists } = buildLibraryIndexes(all);
        this.trackById = trackById;
        this.albumMap = albumMap;
        this.artistMap = artistMap;
        this.albums = albums;
        this.artists = artists;

        this._fuseTracks = new Fuse(all, {
            keys: [
                { name: 'title', weight: 2 },
                { name: 'artist.name', weight: 1.5 },
                { name: 'album.title', weight: 1.2 },
                { name: 'folderName', weight: 0.5 },
                { name: 'relativePath', weight: 0.5 },
            ],
            threshold: 0.35,
            ignoreLocation: true,
        });
        this._fuseAlbums = new Fuse(albums, {
            keys: [
                { name: 'title', weight: 2 },
                { name: 'artist.name', weight: 1.2 },
            ],
            threshold: 0.35,
            ignoreLocation: true,
        });
        this._fuseArtists = new Fuse(artists, {
            keys: ['name'],
            threshold: 0.35,
            ignoreLocation: true,
        });
    }

    async init() {
        const saved = await db.getLocalFolders();
        this.folders = saved
            .filter((f) => typeof f.path === 'string' && f.path)
            .map((f) => ({
                ...f,
                trackCount: f.trackCount || 0,
                scanning: false,
                error: null,
            }));

        this._emit('init');

        if (!this._unsubscribeWatcher && window.electronAPI?.onFolderChanged) {
            this._unsubscribeWatcher = window.electronAPI.onFolderChanged((dirPath) => {
                const folder = this.folders.find((f) => f.path === dirPath);
                if (folder) {
                    this.scanFolder(folder.id, { incremental: true });
                }
            });
        }

        for (const folder of this.folders) {
            await window.electronAPI.registerFolder(folder.path);
            await this.scanFolder(folder.id, { incremental: true });
        }
    }

    async addFolders() {
        const picked = await window.electronAPI.pickFolders();
        if (!picked?.length) return [];

        const added = [];
        for (const item of picked) {
            const existing = this.folders.find((f) => f.path === item.path);
            if (existing) {
                await this.scanFolder(existing.id);
                added.push(existing);
                continue;
            }

            const folder = {
                id: `folder-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
                name: item.name,
                path: item.path,
                addedAt: Date.now(),
                trackCount: 0,
                scanning: false,
                error: null,
            };

            await db.saveLocalFolder({
                id: folder.id,
                name: folder.name,
                path: folder.path,
                addedAt: folder.addedAt,
                trackCount: 0,
            });

            this.folders.push(folder);
            added.push(folder);
            this._emit('folders-changed');
            await this.scanFolder(folder.id);
        }

        return added;
    }

    async scanFolder(folderId: string, { incremental = true }: { incremental?: boolean } = {}): Promise<any[]> {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder) return [];
        if (folder.scanning) {
            // Queue one follow-up sync so changes arriving mid-scan aren't dropped.
            this._pendingRescan.add(folderId);
            return this.tracksByFolder.get(folderId) || [];
        }

        folder.scanning = true;
        folder.error = null;
        this.isScanning = true;
        this._emit('scan-start');

        try {
            const entries = await window.electronAPI.scanFolder(folder.path);
            const prevTracks = this.tracksByFolder.get(folder.id) || [];
            const prevByPath = new Map(prevTracks.map((t) => [t.relativePath, t]));
            const audioEntries = entries.filter((e) => isAudioFilename(e.name));
            const newTracks: any[] = [];
            const keptPaths = new Set();
            let changed = false;
            let readCount = 0;

            const BATCH_UI_UPDATE = 16;
            for (let i = 0; i < audioEntries.length; i++) {
                const entry = audioEntries[i];
                const { siblingCoverPath, siblingLrcPath } = findSiblingAssets(entries, entry.relativePath);
                const existing = incremental ? prevByPath.get(entry.relativePath) : null;

                if (existing && existing.size === entry.size && existing.lastModified === entry.lastModified) {
                    keptPaths.add(entry.relativePath);
                    if (existing.lrcPath !== siblingLrcPath) {
                        existing.lrcPath = siblingLrcPath;
                        lyricsManager.clearCache(existing.id);
                        changed = true;
                    }
                    if (!existing._ownsCoverUrl) {
                        const nextCover = siblingCoverPath
                            ? window.electronAPI.getMediaUrl(siblingCoverPath)
                            : COVER_PLACEHOLDER;
                        if (existing.album.cover !== nextCover) {
                            existing.album.cover = nextCover;
                            changed = true;
                        }
                    }
                    newTracks.push(existing);
                    continue;
                }

                // File is new or modified — read tags and release any old cover blob URL.
                if (existing) {
                    this._revokeTracks([existing]);
                    lyricsManager.clearCache(existing.id);
                    keptPaths.add(entry.relativePath);
                }

                const meta = await readTrackMetadata(entry, {
                    id: makeTrackId(folder.id, entry.relativePath),
                    folderId: folder.id,
                    folderName: folder.name,
                    siblingCoverPath,
                    siblingLrcPath,
                });
                newTracks.push(meta);
                changed = true;
                readCount++;

                if (readCount % BATCH_UI_UPDATE === 0) {
                    this.tracksByFolder.set(folder.id, [...newTracks]);
                    this._rebuildIndexes();
                    this._emit('scan-progress');
                }
            }

            // Revoke cover URLs for deleted files.
            const removed = prevTracks.filter((t) => !keptPaths.has(t.relativePath));
            if (removed.length > 0) {
                this._revokeTracks(removed);
                for (const r of removed) lyricsManager.clearCache(r.id);
                changed = true;
            }

            // Parse .m3u / .m3u8 playlist files inside this folder
            const playlistEntries = entries.filter((e) => isPlaylistFilename(e.name));
            const trackByRel = new Map(newTracks.map((t) => [t.relativePath, t]));
            const parsedPlaylists: any[] = [];
            for (const pe of playlistEntries) {
                try {
                    const text = await window.electronAPI.readText(pe.path);
                    const refs = parseM3U8Entries(text, pe.dir);
                    const tracks = refs
                        .map((r) =>
                            r.isAbs
                                ? newTracks.find((t) => t.filePath === r.raw) ||
                                  this.tracks.find((t) => t.filePath === r.raw)
                                : trackByRel.get(r.resolvedRel)
                        )
                        .filter(Boolean);
                    parsedPlaylists.push({
                        id: `m3u:${folder.id}:${pe.relativePath}`,
                        name: pe.name.replace(/\.(m3u8?|M3U8?)$/, ''),
                        description: `Saved in ${folder.name}/${pe.relativePath}`,
                        folderId: folder.id,
                        folderName: folder.name,
                        filePath: pe.path,
                        relativePath: pe.relativePath,
                        dirPath: pe.dir || '',
                        tracks,
                        isFilePlaylist: true,
                    });
                } catch (err: any) {
                    console.warn('[local-library] failed to parse playlist:', pe.path, err);
                }
            }
            const prevPls = this.folderPlaylistsByFolder.get(folder.id) || [];
            if (prevPls.length !== parsedPlaylists.length) {
                changed = true;
            } else {
                for (let j = 0; j < parsedPlaylists.length; j++) {
                    if (
                        prevPls[j].filePath !== parsedPlaylists[j].filePath ||
                        prevPls[j].tracks.length !== parsedPlaylists[j].tracks.length ||
                        prevPls[j].tracks.some((t: any, k: number) => t.id !== parsedPlaylists[j].tracks[k].id)
                    ) {
                        changed = true;
                        break;
                    }
                }
            }
            this.folderPlaylistsByFolder.set(folder.id, parsedPlaylists);
            this._rebuildFolderPlaylists();

            this.tracksByFolder.set(folder.id, newTracks);
            if (changed || prevTracks.length === 0) {
                this._rebuildIndexes();
            }

            folder.scanning = false;
            folder.trackCount = newTracks.length;
            this.isScanning = this.folders.some((f) => f.scanning);

            if (changed || prevTracks.length !== newTracks.length) {
                await db.saveLocalFolder({
                    id: folder.id,
                    name: folder.name,
                    path: folder.path,
                    addedAt: folder.addedAt,
                    trackCount: folder.trackCount,
                });
            }

            this._emit(changed ? 'scan-complete' : 'scan-idle');
            return newTracks;
        } catch (err: any) {
            console.error('[local-library] scan failed:', err);
            folder.error = err?.message || 'Failed to read folder';
            folder.scanning = false;
            this.isScanning = this.folders.some((f) => f.scanning);
            this._emit('scan-error');
            return [];
        } finally {
            if (this._pendingRescan.has(folderId)) {
                this._pendingRescan.delete(folderId);
                this.scanFolder(folderId, { incremental: true });
            }
        }
    }

    async rescanAll() {
        for (const folder of this.folders) {
            await this.scanFolder(folder.id);
        }
    }

    async removeFolder(folderId: string): Promise<void> {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder) return;

        const tracks = this.tracksByFolder.get(folderId);
        if (tracks) this._revokeTracks(tracks);
        this.tracksByFolder.delete(folderId);
        this.folderPlaylistsByFolder.delete(folderId);
        this._rebuildFolderPlaylists();

        this.folders = this.folders.filter((f) => f.id !== folderId);
        await db.deleteLocalFolder(folderId);
        await window.electronAPI.unregisterFolder(folder.path);
        this._rebuildIndexes();
        this._emit('folders-changed');
    }

    _rebuildFolderPlaylists() {
        const list = [];
        for (const folder of this.folders) {
            list.push(...(this.folderPlaylistsByFolder.get(folder.id) || []));
        }
        list.sort((a, b) => a.name.localeCompare(b.name));
        this.folderPlaylists = list;
    }

    getFolderPlaylist(id: string): any {
        return this.folderPlaylists.find((p) => p.id === id) || null;
    }

    async createFolderPlaylist(folderId: string, name: string, initialTracks: any[] = []): Promise<any> {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder) throw new Error('Folder not found');
        const safeName = sanitizePlaylistFilename(name);
        const relPath = `${safeName}.m3u8`;
        const sep = folder.path.includes('\\') ? '\\' : '/';
        const filePath = `${folder.path.replace(/[\\/]+$/, '')}${sep}${relPath}`;
        const playlist = {
            id: `m3u:${folder.id}:${relPath}`,
            name: String(name || safeName).trim(),
            description: `Saved in ${folder.name}/${relPath}`,
            folderId: folder.id,
            folderName: folder.name,
            filePath,
            relativePath: relPath,
            dirPath: '',
            tracks: [...initialTracks],
            isFilePlaylist: true,
        };
        await this._writeFolderPlaylist(playlist);
        const existing = (this.folderPlaylistsByFolder.get(folder.id) || []).filter((p) => p.id !== playlist.id);
        existing.push(playlist);
        this.folderPlaylistsByFolder.set(folder.id, existing);
        this._rebuildFolderPlaylists();
        this._emit('playlists-changed');
        return playlist;
    }

    async _writeFolderPlaylist(playlist: any): Promise<void> {
        const tagged = playlist.tracks.map((t: any) => ({ ...t, _playlistFolderId: playlist.folderId }));
        const content = serializeM3U8(playlist.dirPath || '', tagged);
        await window.electronAPI.writeText(playlist.filePath, content);
    }

    async addTrackToFolderPlaylist(playlistId: string, track: any): Promise<any> {
        const pl = this.getFolderPlaylist(playlistId);
        if (!pl || !track) return null;
        if (pl.tracks.some((t: any) => t.id === track.id)) return pl;
        pl.tracks.push(this.getTrackById(track.id) || track);
        await this._writeFolderPlaylist(pl);
        this._emit('playlists-changed');
        return pl;
    }

    async removeTrackFromFolderPlaylist(playlistId: string, trackId: string): Promise<any> {
        const pl = this.getFolderPlaylist(playlistId);
        if (!pl) return null;
        pl.tracks = pl.tracks.filter((t: any) => t.id !== trackId);
        await this._writeFolderPlaylist(pl);
        this._emit('playlists-changed');
        return pl;
    }

    async deleteFolderPlaylist(playlistId: string): Promise<void> {
        const pl = this.getFolderPlaylist(playlistId);
        if (!pl) return;
        await window.electronAPI.deleteFile(pl.filePath);
        const list = (this.folderPlaylistsByFolder.get(pl.folderId) || []).filter((p) => p.id !== playlistId);
        this.folderPlaylistsByFolder.set(pl.folderId, list);
        this._rebuildFolderPlaylists();
        this._emit('playlists-changed');
    }

    getTrackById(id: string): any {
        return this.trackById.get(id) || null;
    }

    getTracksByFolder(folderId: string): any[] {
        return this.tracksByFolder.get(folderId) || [];
    }

    hydrateTracks(tracks: any[] = []): any[] {
        return tracks.map((t) => this.trackById.get(t.id) || t).filter(Boolean);
    }

    getAlbum(id: string): any {
        return this.albumMap.get(id) || null;
    }

    getArtist(id: string): any {
        return this.artistMap.get(id) || null;
    }

    search(query: string) {
        const q = String(query || '').trim();
        if (!q) {
            return {
                tracks: this.tracks.slice(0, 100),
                albums: this.albums.slice(0, 50),
                artists: this.artists.slice(0, 50),
            };
        }
        return {
            tracks: (this._fuseTracks?.search(q) || []).map((r) => r.item).slice(0, 150),
            albums: (this._fuseAlbums?.search(q) || []).map((r) => r.item).slice(0, 60),
            artists: (this._fuseArtists?.search(q) || []).map((r) => r.item).slice(0, 60),
        };
    }

    getTotalSizeBytes() {
        return this.tracks.reduce((sum, t) => sum + (t.size || 0), 0);
    }
}

export const localLibrary = new LocalLibrary();
