// js/local-library.js - multi-folder offline library scanner, index, and Fuse search
import Fuse from 'fuse.js';
import { db } from './db.js';
import { readTrackMetadata, COVER_PLACEHOLDER } from './metadata.js';

export const AUDIO_EXTENSIONS = ['.flac', '.mp3', '.m4a', '.wav', '.ogg', '.aac', '.opus', '.webm'];
const IMAGE_EXTENSIONS = ['.jpg', '.jpeg', '.png', '.webp'];
const COVER_BASENAMES = new Set(['cover', 'folder', 'front', 'album', 'artwork']);

export function isAudioFilename(name) {
    const lower = String(name || '').toLowerCase();
    return AUDIO_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

export function isImageFilename(name) {
    const lower = String(name || '').toLowerCase();
    return IMAGE_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

export function findSiblingAssets(fileEntries, targetRelativePath) {
    const lastSlash = targetRelativePath.lastIndexOf('/');
    const dir = lastSlash === -1 ? '' : targetRelativePath.slice(0, lastSlash);
    const filename = lastSlash === -1 ? targetRelativePath : targetRelativePath.slice(lastSlash + 1);
    const lastDot = filename.lastIndexOf('.');
    const baseLower = (lastDot === -1 ? filename : filename.slice(0, lastDot)).toLowerCase();

    let exactCover = null;
    let folderCover = null;
    let lrcFile = null;

    for (const item of fileEntries) {
        if (item.dir !== dir) continue;
        const fName = item.name;
        const fDot = fName.lastIndexOf('.');
        const fBase = (fDot === -1 ? fName : fName.slice(0, fDot)).toLowerCase();
        const fExt = fDot === -1 ? '' : fName.slice(fDot).toLowerCase();

        if (fExt === '.lrc' && fBase === baseLower) {
            lrcFile = item.file;
        } else if (IMAGE_EXTENSIONS.includes(fExt)) {
            if (fBase === baseLower) exactCover = item.file;
            else if (!folderCover && COVER_BASENAMES.has(fBase)) folderCover = item.file;
        }
    }

    return {
        siblingCoverFile: exactCover || folderCover,
        siblingLrcFile: lrcFile,
    };
}

export function makeTrackId(folderId, relativePath) {
    return `local:${folderId}:${relativePath}`;
}

export function buildLibraryIndexes(tracks) {
    const trackById = new Map();
    const albumMap = new Map();
    const artistMap = new Map();

    for (const track of tracks) {
        trackById.set(track.id, track);

        // Album grouping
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

        // Artist grouping (include all credited artists)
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
        album.tracks.sort((a, b) => {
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
    constructor() {
        this.folders = []; // { id, name, handle?, persisted, permission, trackCount, scanning, error }
        this.tracksByFolder = new Map(); // folderId -> Track[]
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
    }

    get supportsDirectoryPicker() {
        return typeof window !== 'undefined' && typeof window.showDirectoryPicker === 'function';
    }

    subscribe(listener) {
        this._listeners.add(listener);
        return () => this._listeners.delete(listener);
    }

    _emit(reason = 'update') {
        for (const fn of this._listeners) {
            try {
                fn(reason);
            } catch (err) {
                console.error('[local-library] listener error:', err);
            }
        }
    }

    _revokeTracks(tracks = []) {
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
        this.folders = saved.map((f) => ({
            ...f,
            persisted: true,
            permission: 'prompt',
            trackCount: f.trackCount || 0,
            scanning: false,
            error: null,
        }));

        // Check permission silently without prompting on startup
        for (const folder of this.folders) {
            if (!folder.handle) {
                folder.permission = 'missing';
                continue;
            }
            try {
                if (typeof folder.handle.queryPermission === 'function') {
                    folder.permission = await folder.handle.queryPermission({ mode: 'read' });
                } else {
                    folder.permission = 'granted';
                }
            } catch {
                folder.permission = 'prompt';
            }
        }

        this._emit('init');

        // Auto-scan any folders that already have read permission
        const granted = this.folders.filter((f) => f.permission === 'granted');
        for (const folder of granted) {
            await this.scanFolder(folder.id);
        }
    }

    async addFolderWithPicker() {
        if (!this.supportsDirectoryPicker) {
            throw new Error('Directory picker not supported in this browser. Use the folder file input instead.');
        }

        const handle = await window.showDirectoryPicker({ mode: 'read' });

        // Deduplicate against already saved handles
        for (const existing of this.folders) {
            if (existing.handle && typeof existing.handle.isSameEntry === 'function') {
                try {
                    if (await existing.handle.isSameEntry(handle)) {
                        await this.scanFolder(existing.id);
                        return existing;
                    }
                } catch {
                    // ignore comparison errors
                }
            }
        }

        const folder = {
            id: `folder-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
            name: handle.name || 'Music Folder',
            handle,
            addedAt: Date.now(),
            persisted: true,
            permission: 'granted',
            trackCount: 0,
            scanning: false,
            error: null,
        };

        await db.saveLocalFolder({
            id: folder.id,
            name: folder.name,
            handle: folder.handle,
            addedAt: folder.addedAt,
            trackCount: 0,
        });

        this.folders.push(folder);
        this._emit('folders-changed');
        await this.scanFolder(folder.id);
        return folder;
    }

    async addFolderFromFileList(fileList) {
        const files = Array.from(fileList || []);
        if (files.length === 0) return null;

        const firstPath = files[0].webkitRelativePath || files[0].name;
        const rootName = firstPath.includes('/') ? firstPath.split('/')[0] : 'Local Folder';
        const folderId = `session-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;

        const folder = {
            id: folderId,
            name: rootName,
            handle: null,
            addedAt: Date.now(),
            persisted: false,
            permission: 'granted',
            trackCount: 0,
            scanning: true,
            error: null,
        };

        this.folders.push(folder);
        this._emit('folders-changed');

        const entries = files.map((file) => {
            const rel = file.webkitRelativePath || file.name;
            const lastSlash = rel.lastIndexOf('/');
            return {
                file,
                name: file.name,
                relativePath: rel,
                dir: lastSlash === -1 ? '' : rel.slice(0, lastSlash),
            };
        });

        await this._ingestEntries(folder, entries);
        return folder;
    }

    async requestFolderPermission(folderId) {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder?.handle) return false;
        if (typeof folder.handle.requestPermission === 'function') {
            const state = await folder.handle.requestPermission({ mode: 'read' });
            folder.permission = state;
            this._emit('folders-changed');
            if (state === 'granted') {
                await this.scanFolder(folderId);
                return true;
            }
            return false;
        }
        folder.permission = 'granted';
        await this.scanFolder(folderId);
        return true;
    }

    async scanFolder(folderId) {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder || !folder.handle) return [];
        if (folder.scanning) return this.tracksByFolder.get(folderId) || [];

        folder.scanning = true;
        folder.error = null;
        this.isScanning = true;
        this._emit('scan-start');

        try {
            if (typeof folder.handle.queryPermission === 'function') {
                let perm = await folder.handle.queryPermission({ mode: 'read' });
                if (perm !== 'granted' && typeof folder.handle.requestPermission === 'function') {
                    perm = await folder.handle.requestPermission({ mode: 'read' });
                }
                folder.permission = perm;
                if (perm !== 'granted') {
                    folder.scanning = false;
                    this._emit('folders-changed');
                    return [];
                }
            }

            const entries = [];
            async function walk(dirHandle, prefix = '') {
                for await (const entry of dirHandle.values()) {
                    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
                    if (entry.kind === 'file') {
                        const lower = entry.name.toLowerCase();
                        if (isAudioFilename(lower) || isImageFilename(lower) || lower.endsWith('.lrc')) {
                            const file = await entry.getFile();
                            entries.push({ file, name: entry.name, relativePath: rel, dir: prefix });
                        }
                    } else if (entry.kind === 'directory') {
                        await walk(entry, rel);
                    }
                }
            }
            await walk(folder.handle);

            return await this._ingestEntries(folder, entries);
        } catch (err) {
            console.error('[local-library] scan failed:', err);
            folder.error = err?.message || 'Failed to read folder';
            folder.scanning = false;
            this.isScanning = this.folders.some((f) => f.scanning);
            this._emit('scan-error');
            return [];
        }
    }

    async _ingestEntries(folder, entries) {
        const prev = this.tracksByFolder.get(folder.id);
        const audioEntries = entries.filter((e) => isAudioFilename(e.name));
        const newTracks = [];

        this.tracksByFolder.set(folder.id, newTracks);
        if (prev) this._revokeTracks(prev);

        const BATCH_UI_UPDATE = 12;
        for (let i = 0; i < audioEntries.length; i++) {
            const entry = audioEntries[i];
            const { siblingCoverFile, siblingLrcFile } = findSiblingAssets(entries, entry.relativePath);
            const meta = await readTrackMetadata(entry.file, {
                id: makeTrackId(folder.id, entry.relativePath),
                filename: entry.name,
                folderId: folder.id,
                folderName: folder.name,
                relativePath: entry.relativePath,
                siblingCoverFile,
                siblingLrcFile,
            });
            newTracks.push(meta);

            if ((i + 1) % BATCH_UI_UPDATE === 0 || i === audioEntries.length - 1) {
                this._rebuildIndexes();
                this._emit('scan-progress');
            }
        }

        if (audioEntries.length === 0) {
            this._rebuildIndexes();
        }

        folder.scanning = false;
        folder.trackCount = newTracks.length;
        this.isScanning = this.folders.some((f) => f.scanning);

        if (folder.persisted) {
            await db.saveLocalFolder({
                id: folder.id,
                name: folder.name,
                handle: folder.handle,
                addedAt: folder.addedAt,
                trackCount: folder.trackCount,
            });
        }

        this._emit('scan-complete');
        return newTracks;
    }

    async rescanAll() {
        for (const folder of this.folders) {
            if (folder.handle) await this.scanFolder(folder.id);
        }
    }

    async removeFolder(folderId) {
        const folder = this.folders.find((f) => f.id === folderId);
        if (!folder) return;

        const tracks = this.tracksByFolder.get(folderId);
        if (tracks) this._revokeTracks(tracks);
        this.tracksByFolder.delete(folderId);

        this.folders = this.folders.filter((f) => f.id !== folderId);
        if (folder.persisted) {
            await db.deleteLocalFolder(folderId);
        }
        this._rebuildIndexes();
        this._emit('folders-changed');
    }

    getTrackById(id) {
        return this.trackById.get(id) || null;
    }

    getTracksByFolder(folderId) {
        return this.tracksByFolder.get(folderId) || [];
    }

    hydrateTracks(tracks = []) {
        return tracks
            .map((t) => this.trackById.get(t.id) || t)
            .filter(Boolean);
    }

    getAlbum(id) {
        return this.albumMap.get(id) || null;
    }

    getArtist(id) {
        return this.artistMap.get(id) || null;
    }

    search(query) {
        const q = String(query || '').trim();
        if (!q) {
            return { tracks: this.tracks.slice(0, 100), albums: this.albums.slice(0, 50), artists: this.artists.slice(0, 50) };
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
