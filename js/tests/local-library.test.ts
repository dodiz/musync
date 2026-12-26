import { describe, test, expect } from 'bun:test';
import { isAudioFilename, findSiblingAssets, buildLibraryIndexes, makeTrackId } from '../local-library.ts';
import { parseLRC } from '../lyrics.ts';

describe('local-library.js', () => {
    test('isAudioFilename recognizes common local audio formats', () => {
        expect(isAudioFilename('track.flac')).toBe(true);
        expect(isAudioFilename('song.MP3')).toBe(true);
        expect(isAudioFilename('audio.opus')).toBe(true);
        expect(isAudioFilename('cover.jpg')).toBe(false);
        expect(isAudioFilename('lyrics.lrc')).toBe(false);
    });

    test('findSiblingAssets matches exact cover, folder cover, and lrc file', () => {
        const exactFile = { name: '01 Track.jpg' };
        const folderFile = { name: 'cover.png' };
        const lrcFile = { name: '01 Track.lrc' };
        const entries = [
            { dir: 'Album', name: '01 Track.flac', file: {} },
            { dir: 'Album', name: '01 Track.jpg', file: exactFile },
            { dir: 'Album', name: 'cover.png', file: folderFile },
            { dir: 'Album', name: '01 Track.lrc', file: lrcFile },
        ];
        const found = findSiblingAssets(entries, 'Album/01 Track.flac');
        expect(found.siblingCoverFile).toBe(exactFile);
        expect(found.siblingLrcFile).toBe(lrcFile);
    });

    test('buildLibraryIndexes groups albums and sorts tracks by disc/track number', () => {
        const tracks = [
            {
                id: makeTrackId('f1', 'a/2.flac'),
                title: 'Two',
                artist: { name: 'Artist A' },
                artists: [{ name: 'Artist A' }],
                album: { id: 'alb1', title: 'Album 1', artist: { name: 'Artist A' }, cover: 'blob:1' },
                discNumber: 1,
                trackNumber: 2,
                duration: 120,
            },
            {
                id: makeTrackId('f1', 'a/1.flac'),
                title: 'One',
                artist: { name: 'Artist A' },
                artists: [{ name: 'Artist A' }],
                album: {
                    id: 'alb1',
                    title: 'Album 1',
                    artist: { name: 'Artist A' },
                    cover: 'images/cover-placeholder.svg',
                },
                discNumber: 1,
                trackNumber: 1,
                duration: 100,
            },
        ];

        const { albums, artists } = buildLibraryIndexes(tracks);
        expect(albums).toHaveLength(1);
        expect(albums[0].cover).toBe('blob:1');
        expect(albums[0].duration).toBe(220);
        expect(albums[0].tracks.map((t: any) => t.title)).toEqual(['One', 'Two']);
        expect(artists).toHaveLength(1);
        expect(artists[0].name).toBe('Artist A');
    });
});

describe('lyrics.js parseLRC', () => {
    test('parses synced timestamps and sorts chronologically', () => {
        const parsed = parseLRC('[ar:Artist]\n[00:10.50]Second\n[00:02.00]First\n');
        expect(parsed.synced).toBe(true);
        expect(parsed.lines).toEqual([
            { time: 2, text: 'First' },
            { time: 10.5, text: 'Second' },
        ]);
    });

    test('handles plain unsynced lyrics', () => {
        const parsed = parseLRC('Line one\nLine two');
        expect(parsed.synced).toBe(false);
        expect(parsed.lines).toHaveLength(2);
    });
});
