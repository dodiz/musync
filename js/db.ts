// js/db.js - Local IndexedDB persistence (folders, likes, playlists, history, settings)

export class MusicDatabase {
    constructor() {
        this.dbName = 'LocalMusicPlayerDB';
        this.version = 1;
        this.db = null;
    }

    async open() {
        if (this.db) return this.db;

        return new Promise((resolve, reject) => {
            const request = indexedDB.open(this.dbName, this.version);

            request.onerror = (event) => {
                console.error('[db] open error:', event.target.error);
                reject(event.target.error);
            };

            request.onsuccess = (event) => {
                this.db = event.target.result;
                this.db.onversionchange = () => {
                    try {
                        this.db?.close();
                    } catch {
                        // ignore
                    }
                    this.db = null;
                };
                this.db.onclose = () => {
                    this.db = null;
                };
                resolve(this.db);
            };

            request.onupgradeneeded = (event) => {
                const db = event.target.result;

                if (!db.objectStoreNames.contains('local_folders')) {
                    const s = db.createObjectStore('local_folders', { keyPath: 'id' });
                    s.createIndex('addedAt', 'addedAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('favorites_tracks')) {
                    const s = db.createObjectStore('favorites_tracks', { keyPath: 'id' });
                    s.createIndex('addedAt', 'addedAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('favorites_albums')) {
                    const s = db.createObjectStore('favorites_albums', { keyPath: 'id' });
                    s.createIndex('addedAt', 'addedAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('favorites_artists')) {
                    const s = db.createObjectStore('favorites_artists', { keyPath: 'id' });
                    s.createIndex('addedAt', 'addedAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('history_tracks')) {
                    const s = db.createObjectStore('history_tracks', { keyPath: 'timestamp' });
                    s.createIndex('timestamp', 'timestamp', { unique: true });
                }
                if (!db.objectStoreNames.contains('user_playlists')) {
                    const s = db.createObjectStore('user_playlists', { keyPath: 'id' });
                    s.createIndex('createdAt', 'createdAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('user_folders')) {
                    const s = db.createObjectStore('user_folders', { keyPath: 'id' });
                    s.createIndex('createdAt', 'createdAt', { unique: false });
                }
                if (!db.objectStoreNames.contains('settings')) {
                    db.createObjectStore('settings');
                }
                if (!db.objectStoreNames.contains('pinned_items')) {
                    const s = db.createObjectStore('pinned_items', { keyPath: 'id' });
                    s.createIndex('pinnedAt', 'pinnedAt', { unique: false });
                }
            };
        });
    }

    async _tx(storeName, mode, fn) {
        const db = await this.open();
        return new Promise((resolve, reject) => {
            const tx = db.transaction([storeName], mode);
            const store = tx.objectStore(storeName);
            const req = fn(store);
            if (!req) {
                tx.oncomplete = () => resolve();
                tx.onerror = () => reject(tx.error);
                return;
            }
            req.onsuccess = () => resolve(req.result);
            req.onerror = () => reject(req.error);
        });
    }

    // --- Strip non-serializable fields (File handles / live blobs) before saving ---
    _minifyTrack(track) {
        if (!track) return null;
        return {
            id: track.id,
            title: track.title,
            artist: track.artist,
            artists: track.artists,
            album: {
                id: track.album?.id || '',
                title: track.album?.title || 'Unknown Album',
                artist: track.album?.artist || track.artist,
                cover: '/images/cover-placeholder.svg',
                releaseDate: track.album?.releaseDate || null,
            },
            trackNumber: track.trackNumber || null,
            discNumber: track.discNumber || null,
            duration: track.duration || 0,
            folderId: track.folderId || null,
            folderName: track.folderName || null,
            relativePath: track.relativePath || null,
            dirPath: track.dirPath || '',
            isLocal: true,
        };
    }

    // --- Local Folders ---
    async getLocalFolders() {
        const list = await this._tx('local_folders', 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (a.addedAt || 0) - (b.addedAt || 0));
    }

    async saveLocalFolder(folder) {
        return this._tx('local_folders', 'readwrite', (s) => s.put(folder));
    }

    async deleteLocalFolder(id) {
        return this._tx('local_folders', 'readwrite', (s) => s.delete(id));
    }

    // --- Settings ---
    async getSetting(key) {
        return this._tx('settings', 'readonly', (s) => s.get(key));
    }

    async saveSetting(key, value) {
        return this._tx('settings', 'readwrite', (s) => s.put(value, key));
    }

    async deleteSetting(key) {
        return this._tx('settings', 'readwrite', (s) => s.delete(key));
    }

    // --- Favorites ---
    async isFavorite(type, id) {
        const storeName = `favorites_${type}s`;
        const item = await this._tx(storeName, 'readonly', (s) => s.get(id));
        return Boolean(item);
    }

    async toggleFavorite(type, item) {
        const storeName = `favorites_${type}s`;
        const id = item.id;
        const exists = await this.isFavorite(type, id);
        if (exists) {
            await this._tx(storeName, 'readwrite', (s) => s.delete(id));
            return false;
        }
        const entry =
            type === 'track'
                ? { ...this._minifyTrack(item), addedAt: Date.now() }
                : { ...item, cover: '/images/cover-placeholder.svg', addedAt: Date.now() };
        await this._tx(storeName, 'readwrite', (s) => s.put(entry));
        return true;
    }

    async getFavorites(type) {
        const storeName = `favorites_${type}s`;
        const list = await this._tx(storeName, 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (b.addedAt || 0) - (a.addedAt || 0));
    }

    // --- History ---
    async addToHistory(track) {
        if (!track?.id) return;
        const db = await this.open();
        // Remove previous entry for the same track so recents stay deduplicated
        const existing = await this.getHistory(500);
        const dupes = existing.filter((e) => e.id === track.id);
        if (dupes.length > 0) {
            await new Promise((resolve, reject) => {
                const tx = db.transaction(['history_tracks'], 'readwrite');
                const store = tx.objectStore('history_tracks');
                dupes.forEach((d) => store.delete(d.timestamp));
                tx.oncomplete = () => resolve();
                tx.onerror = () => reject(tx.error);
            });
        }
        const entry = { ...this._minifyTrack(track), timestamp: Date.now() };
        await this._tx('history_tracks', 'readwrite', (s) => s.put(entry));

        // Cap at 500 entries
        const all = await this.getHistory(600);
        if (all.length > 500) {
            const toDelete = all.slice(500);
            const tx = db.transaction(['history_tracks'], 'readwrite');
            const store = tx.objectStore('history_tracks');
            toDelete.forEach((item) => store.delete(item.timestamp));
        }
    }

    async getHistory(limit = 200) {
        const list = await this._tx('history_tracks', 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (b.timestamp || 0) - (a.timestamp || 0)).slice(0, limit);
    }

    async clearHistory() {
        return this._tx('history_tracks', 'readwrite', (s) => s.clear());
    }

    // --- User Playlists ---
    async getPlaylists() {
        const list = await this._tx('user_playlists', 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (b.createdAt || 0) - (a.createdAt || 0));
    }

    async getPlaylist(id) {
        return this._tx('user_playlists', 'readonly', (s) => s.get(id));
    }

    async createPlaylist(name, description = '') {
        const id = `pl-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
        const playlist = {
            id,
            name: String(name || 'Untitled Playlist').trim(),
            description: String(description || '').trim(),
            tracks: [],
            createdAt: Date.now(),
            updatedAt: Date.now(),
        };
        await this._tx('user_playlists', 'readwrite', (s) => s.put(playlist));
        return playlist;
    }

    async updatePlaylist(playlist) {
        playlist.updatedAt = Date.now();
        await this._tx('user_playlists', 'readwrite', (s) => s.put(playlist));
        return playlist;
    }

    async deletePlaylist(id) {
        return this._tx('user_playlists', 'readwrite', (s) => s.delete(id));
    }

    async addTrackToPlaylist(playlistId, track) {
        const pl = await this.getPlaylist(playlistId);
        if (!pl) return null;
        if (pl.tracks.some((t) => t.id === track.id)) return pl;
        pl.tracks.push(this._minifyTrack(track));
        return this.updatePlaylist(pl);
    }

    async removeTrackFromPlaylist(playlistId, trackId) {
        const pl = await this.getPlaylist(playlistId);
        if (!pl) return null;
        pl.tracks = pl.tracks.filter((t) => t.id !== trackId);
        return this.updatePlaylist(pl);
    }

    // --- Playlist Folders ---
    async getFolders() {
        const list = await this._tx('user_folders', 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (a.createdAt || 0) - (b.createdAt || 0));
    }

    async saveFolder(folder) {
        return this._tx('user_folders', 'readwrite', (s) => s.put(folder));
    }

    async deleteFolder(id) {
        return this._tx('user_folders', 'readwrite', (s) => s.delete(id));
    }

    // --- Pinned Items ---
    async getPinnedItems() {
        const list = await this._tx('pinned_items', 'readonly', (s) => s.getAll());
        return (list || []).sort((a, b) => (a.pinnedAt || 0) - (b.pinnedAt || 0));
    }

    async isPinned(id) {
        const item = await this._tx('pinned_items', 'readonly', (s) => s.get(id));
        return Boolean(item);
    }

    async togglePin(item) {
        const exists = await this.isPinned(item.id);
        if (exists) {
            await this._tx('pinned_items', 'readwrite', (s) => s.delete(item.id));
            return false;
        }
        await this._tx('pinned_items', 'readwrite', (s) => s.put({ ...item, pinnedAt: Date.now() }));
        return true;
    }

    // --- Export / Import JSON Backup ---
    async exportData() {
        const [
            favorites_tracks,
            favorites_albums,
            favorites_artists,
            history_tracks,
            user_playlists,
            user_folders,
            pinned_items,
        ] = await Promise.all([
            this.getFavorites('track'),
            this.getFavorites('album'),
            this.getFavorites('artist'),
            this.getHistory(500),
            this.getPlaylists(),
            this.getFolders(),
            this.getPinnedItems(),
        ]);

        const localStorageData = {};
        for (let i = 0; i < localStorage.length; i++) {
            const k = localStorage.key(i);
            if (k) localStorageData[k] = localStorage.getItem(k);
        }

        return {
            version: 1,
            exportedAt: new Date().toISOString(),
            favorites_tracks,
            favorites_albums,
            favorites_artists,
            history_tracks,
            user_playlists,
            user_folders,
            pinned_items,
            localStorage: localStorageData,
        };
    }

    async importData(data) {
        if (!data || typeof data !== 'object') throw new Error('Invalid backup file');
        const db = await this.open();
        const stores = [
            'favorites_tracks',
            'favorites_albums',
            'favorites_artists',
            'history_tracks',
            'user_playlists',
            'user_folders',
            'pinned_items',
        ];
        for (const name of stores) {
            const rows = data[name];
            if (!Array.isArray(rows)) continue;
            await new Promise((resolve, reject) => {
                const tx = db.transaction([name], 'readwrite');
                const store = tx.objectStore(name);
                for (const row of rows) {
                    if (row && typeof row === 'object') store.put(row);
                }
                tx.oncomplete = () => resolve();
                tx.onerror = () => reject(tx.error);
            });
        }
        if (data.localStorage && typeof data.localStorage === 'object') {
            for (const [k, v] of Object.entries(data.localStorage)) {
                if (typeof v === 'string') localStorage.setItem(k, v);
            }
        }
    }

    async clearAllData() {
        const db = await this.open();
        const names = Array.from(db.objectStoreNames);
        await Promise.all(names.map((name) => this._tx(name, 'readwrite', (s) => s.clear())));
    }
}

export const db = new MusicDatabase();
