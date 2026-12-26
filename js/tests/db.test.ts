import { expect, test, describe, beforeEach, afterEach } from 'bun:test';
import { MusicDatabase } from '../db.ts';

describe('MusicDatabase', () => {
    let db: MusicDatabase;
    const TEST_DB_NAME = 'TestMusyncDB';

    beforeEach(async () => {
        db = new MusicDatabase();
        db.dbName = TEST_DB_NAME;
        await new Promise((resolve) => {
            const req = indexedDB.deleteDatabase(TEST_DB_NAME);
            req.onsuccess = resolve;
            req.onerror = resolve;
        });
    });

    afterEach(async () => {
        if (db.db) db.db.close();
        await new Promise((resolve) => {
            const req = indexedDB.deleteDatabase(TEST_DB_NAME);
            req.onsuccess = resolve;
            req.onerror = resolve;
        });
    });

    test('opens database and creates local stores', async () => {
        const opened = await db.open();
        expect(opened.name).toBe(TEST_DB_NAME);
        expect(opened.objectStoreNames.contains('local_folders')).toBe(true);
        expect(opened.objectStoreNames.contains('favorites_tracks')).toBe(true);
        expect(opened.objectStoreNames.contains('history_tracks')).toBe(true);
        expect(opened.objectStoreNames.contains('user_playlists')).toBe(true);
    });

    test('saves and deletes local folders', async () => {
        await db.saveLocalFolder({ id: 'f1', name: 'Music', handle: null, addedAt: 1, trackCount: 3 });
        const list = await db.getLocalFolders();
        expect(list).toHaveLength(1);
        expect(list[0].name).toBe('Music');

        await db.deleteLocalFolder('f1');
        expect(await db.getLocalFolders()).toHaveLength(0);
    });

    test('toggleFavorite adds and removes tracks', async () => {
        const track = { id: 'local:f1:a.flac', title: 'Test', artist: { name: 'Artist' } };
        expect(await db.toggleFavorite('track', track)).toBe(true);
        expect((await db.getFavorites('track')).length).toBe(1);
        expect(await db.toggleFavorite('track', track)).toBe(false);
        expect((await db.getFavorites('track')).length).toBe(0);
    });

    test('addToHistory deduplicates tracks', async () => {
        await db.addToHistory({ id: 't1', title: 'Track 1' });
        await new Promise((r) => setTimeout(r, 5));
        await db.addToHistory({ id: 't2', title: 'Track 2' });
        await new Promise((r) => setTimeout(r, 5));
        await db.addToHistory({ id: 't1', title: 'Track 1' });

        const history = await db.getHistory();
        expect(history.map((h) => h.id)).toEqual(['t1', 't2']);
    });

    test('playlist create, add, remove, delete', async () => {
        const pl = await db.createPlaylist('Favorites Mix', 'Offline');
        expect(pl.name).toBe('Favorites Mix');

        await db.addTrackToPlaylist(pl.id, { id: 't1', title: 'One' });
        await db.addTrackToPlaylist(pl.id, { id: 't2', title: 'Two' });
        expect((await db.getPlaylist(pl.id))?.tracks).toHaveLength(2);

        await db.removeTrackFromPlaylist(pl.id, 't1');
        expect((await db.getPlaylist(pl.id))?.tracks.map((t) => t.id)).toEqual(['t2']);

        await db.deletePlaylist(pl.id);
        expect(await db.getPlaylist(pl.id)).toBeUndefined();
    });

    test('togglePin manages pinned sidebar items', async () => {
        const item = { id: 'pl-1', title: 'Roadtrip', href: '/playlist/pl-1' };
        expect(await db.togglePin(item)).toBe(true);
        expect(await db.getPinnedItems()).toHaveLength(1);
        expect(await db.togglePin(item)).toBe(false);
        expect(await db.getPinnedItems()).toHaveLength(0);
    });
});
