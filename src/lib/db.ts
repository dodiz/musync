// js/db.ts - Local IndexedDB persistence (folders, likes, playlists, history, settings)

export interface LocalFolderRecord {
  id: string;
  name: string;
  path?: string;
  handle?: any;
  addedAt: number;
  trackCount: number;
}

export interface PlaylistRecord {
  id: string;
  name: string;
  description: string;
  tracks: any[];
  createdAt: number;
  updatedAt: number;
  isFilePlaylist?: boolean;
}

export interface PinnedItem {
  id: string;
  title: string;
  href: string;
  pinnedAt?: number;
}

export interface CachedCoverRecord {
  id: string;
  folderId: string;
  type: string;
  bytes: Uint8Array;
}

export class MusicDatabase {
  dbName: string;
  version: number;
  db: IDBDatabase | null;

  constructor() {
    this.dbName = 'LocalMusicPlayerDB';
    this.version = 2;
    this.db = null;
  }

  async open(): Promise<IDBDatabase> {
    if (this.db) return this.db;

    return new Promise((resolve, reject) => {
      const request = indexedDB.open(this.dbName, this.version);

      request.onerror = (event: Event) => {
        const err = (event.target as IDBOpenDBRequest).error;
        console.error('[db] open error:', err);
        reject(err);
      };

      request.onsuccess = (event: Event) => {
        const db = (event.target as IDBOpenDBRequest).result;
        this.db = db;
        db.onversionchange = () => {
          try {
            this.db?.close();
          } catch {
            // ignore
          }
          this.db = null;
        };
        db.onclose = () => {
          this.db = null;
        };
        resolve(db);
      };

      request.onupgradeneeded = (event: IDBVersionChangeEvent) => {
        const db = (event.target as IDBOpenDBRequest).result;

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
        if (!db.objectStoreNames.contains('cached_tracks')) {
          const s = db.createObjectStore('cached_tracks', { keyPath: 'id' });
          s.createIndex('folderId', 'folderId', { unique: false });
        }
        if (!db.objectStoreNames.contains('cached_covers')) {
          const s = db.createObjectStore('cached_covers', { keyPath: 'id' });
          s.createIndex('folderId', 'folderId', { unique: false });
        }
      };
    });
  }

  async _tx<T = any>(
    storeName: string,
    mode: IDBTransactionMode,
    fn: (store: IDBObjectStore) => IDBRequest<T> | void
  ): Promise<T> {
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction([storeName], mode);
      const store = tx.objectStore(storeName);
      const req = fn(store);
      if (!req) {
        tx.oncomplete = () => resolve(undefined as T);
        tx.onerror = () => reject(tx.error);
        return;
      }
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  }

  _minifyTrack(track: any): any {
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

  async getLocalFolders(): Promise<LocalFolderRecord[]> {
    const list = await this._tx<LocalFolderRecord[]>('local_folders', 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (a.addedAt || 0) - (b.addedAt || 0));
  }

  async saveLocalFolder(folder: LocalFolderRecord): Promise<IDBValidKey> {
    return this._tx('local_folders', 'readwrite', (s) => s.put(folder));
  }

  async deleteLocalFolder(id: string): Promise<undefined> {
    await this.clearFolderCache(id);
    return this._tx('local_folders', 'readwrite', (s) => s.delete(id));
  }

  async getCachedTracksForFolder(folderId: string): Promise<any[]> {
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_tracks'], 'readonly');
      const index = tx.objectStore('cached_tracks').index('folderId');
      const req = index.getAll(folderId);
      req.onsuccess = () => resolve(req.result || []);
      req.onerror = () => reject(req.error);
    });
  }

  async replaceCachedTracksForFolder(folderId: string, tracks: any[]): Promise<void> {
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_tracks'], 'readwrite');
      const store = tx.objectStore('cached_tracks');
      const index = store.index('folderId');
      const keysReq = index.getAllKeys(folderId);
      keysReq.onsuccess = () => {
        for (const key of keysReq.result || []) {
          store.delete(key);
        }
        for (const track of tracks) {
          if (track) store.put(track);
        }
      };
      keysReq.onerror = () => reject(keysReq.error);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  async getCachedCoversForFolder(folderId: string): Promise<CachedCoverRecord[]> {
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_covers'], 'readonly');
      const index = tx.objectStore('cached_covers').index('folderId');
      const req = index.getAll(folderId);
      req.onsuccess = () => resolve(req.result || []);
      req.onerror = () => reject(req.error);
    });
  }

  async putCachedCovers(covers: CachedCoverRecord[]): Promise<void> {
    if (covers.length === 0) return;
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_covers'], 'readwrite');
      const store = tx.objectStore('cached_covers');
      for (const cover of covers) {
        store.put(cover);
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  async deleteCachedCovers(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_covers'], 'readwrite');
      const store = tx.objectStore('cached_covers');
      for (const id of ids) {
        store.delete(id);
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  async clearFolderCache(folderId: string): Promise<void> {
    const db = await this.open();
    return new Promise((resolve, reject) => {
      const tx = db.transaction(['cached_tracks', 'cached_covers'], 'readwrite');
      for (const storeName of ['cached_tracks', 'cached_covers']) {
        const store = tx.objectStore(storeName);
        const index = store.index('folderId');
        const keysReq = index.getAllKeys(folderId);
        keysReq.onsuccess = () => {
          for (const key of keysReq.result || []) {
            store.delete(key);
          }
        };
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    });
  }

  async getSetting<T = any>(key: string): Promise<T | undefined> {
    return this._tx('settings', 'readonly', (s) => s.get(key));
  }

  async saveSetting(key: string, value: unknown): Promise<IDBValidKey> {
    return this._tx('settings', 'readwrite', (s) => s.put(value, key));
  }

  async deleteSetting(key: string): Promise<undefined> {
    return this._tx('settings', 'readwrite', (s) => s.delete(key));
  }

  async isFavorite(type: string, id: string): Promise<boolean> {
    const storeName = `favorites_${type}s`;
    const item = await this._tx(storeName, 'readonly', (s) => s.get(id));
    return Boolean(item);
  }

  async toggleFavorite(type: string, item: any): Promise<boolean> {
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

  async getFavorites(type: string): Promise<any[]> {
    const storeName = `favorites_${type}s`;
    const list = await this._tx<any[]>(storeName, 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (b.addedAt || 0) - (a.addedAt || 0));
  }

  async addToHistory(track: any): Promise<void> {
    if (!track?.id) return;
    const db = await this.open();
    const existing = await this.getHistory(500);
    const dupes = existing.filter((e) => e.id === track.id);
    if (dupes.length > 0) {
      await new Promise<void>((resolve, reject) => {
        const tx = db.transaction(['history_tracks'], 'readwrite');
        const store = tx.objectStore('history_tracks');
        dupes.forEach((d) => store.delete(d.timestamp));
        tx.oncomplete = () => resolve();
        tx.onerror = () => reject(tx.error);
      });
    }
    const entry = { ...this._minifyTrack(track), timestamp: Date.now() };
    await this._tx('history_tracks', 'readwrite', (s) => s.put(entry));

    const all = await this.getHistory(600);
    if (all.length > 500) {
      const toDelete = all.slice(500);
      const tx = db.transaction(['history_tracks'], 'readwrite');
      const store = tx.objectStore('history_tracks');
      toDelete.forEach((item) => store.delete(item.timestamp));
    }
  }

  async getHistory(limit = 200): Promise<any[]> {
    const list = await this._tx<any[]>('history_tracks', 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (b.timestamp || 0) - (a.timestamp || 0)).slice(0, limit);
  }

  async clearHistory(): Promise<undefined> {
    return this._tx('history_tracks', 'readwrite', (s) => s.clear());
  }

  async getPlaylists(): Promise<PlaylistRecord[]> {
    const list = await this._tx<PlaylistRecord[]>('user_playlists', 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (b.createdAt || 0) - (a.createdAt || 0));
  }

  async getPlaylist(id: string): Promise<PlaylistRecord | undefined> {
    return this._tx('user_playlists', 'readonly', (s) => s.get(id));
  }

  async createPlaylist(name: string, description = ''): Promise<PlaylistRecord> {
    const id = `pl-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const playlist: PlaylistRecord = {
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

  async updatePlaylist(playlist: PlaylistRecord): Promise<PlaylistRecord> {
    playlist.updatedAt = Date.now();
    await this._tx('user_playlists', 'readwrite', (s) => s.put(playlist));
    return playlist;
  }

  async deletePlaylist(id: string): Promise<undefined> {
    return this._tx('user_playlists', 'readwrite', (s) => s.delete(id));
  }

  async addTrackToPlaylist(playlistId: string, track: any): Promise<PlaylistRecord | null> {
    return this.addTracksToPlaylist(playlistId, [track]);
  }

  async addTracksToPlaylist(playlistId: string, tracks: any[]): Promise<PlaylistRecord | null> {
    const pl = await this.getPlaylist(playlistId);
    if (!pl) return null;
    const existing = new Set(pl.tracks.map((t) => t.id));
    let changed = false;
    for (const track of tracks) {
      if (!track || existing.has(track.id)) continue;
      pl.tracks.push(this._minifyTrack(track));
      existing.add(track.id);
      changed = true;
    }
    return changed ? this.updatePlaylist(pl) : pl;
  }

  async removeTrackFromPlaylist(playlistId: string, trackId: string): Promise<PlaylistRecord | null> {
    return this.removeTracksFromPlaylist(playlistId, [trackId]);
  }

  async removeTracksFromPlaylist(playlistId: string, trackIds: string[]): Promise<PlaylistRecord | null> {
    const pl = await this.getPlaylist(playlistId);
    if (!pl) return null;
    const removeSet = new Set(trackIds);
    const next = pl.tracks.filter((t) => !removeSet.has(t.id));
    if (next.length === pl.tracks.length) return pl;
    pl.tracks = next;
    return this.updatePlaylist(pl);
  }

  async getFolders(): Promise<any[]> {
    const list = await this._tx<any[]>('user_folders', 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (a.createdAt || 0) - (b.createdAt || 0));
  }

  async saveFolder(folder: any): Promise<IDBValidKey> {
    return this._tx('user_folders', 'readwrite', (s) => s.put(folder));
  }

  async deleteFolder(id: string): Promise<undefined> {
    return this._tx('user_folders', 'readwrite', (s) => s.delete(id));
  }

  async getPinnedItems(): Promise<PinnedItem[]> {
    const list = await this._tx<PinnedItem[]>('pinned_items', 'readonly', (s) => s.getAll());
    return (list || []).sort((a, b) => (a.pinnedAt || 0) - (b.pinnedAt || 0));
  }

  async isPinned(id: string): Promise<boolean> {
    const item = await this._tx('pinned_items', 'readonly', (s) => s.get(id));
    return Boolean(item);
  }

  async togglePin(item: PinnedItem): Promise<boolean> {
    const exists = await this.isPinned(item.id);
    if (exists) {
      await this._tx('pinned_items', 'readwrite', (s) => s.delete(item.id));
      return false;
    }
    await this._tx('pinned_items', 'readwrite', (s) => s.put({ ...item, pinnedAt: Date.now() }));
    return true;
  }
}

export const db = new MusicDatabase();
