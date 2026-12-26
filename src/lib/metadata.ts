// js/metadata.ts - Electron local audio metadata reader via TagLib WASM
import { getMetadataWithTagLib } from './taglib.ts';

export const COVER_PLACEHOLDER = '/images/cover-placeholder.svg';

export interface ReplayGainValues {
    trackReplayGain: number | null;
    albumReplayGain: number | null;
    trackPeakAmplitude: number | null;
    albumPeakAmplitude: number | null;
}

export interface Track {
    id: string;
    title: string;
    artists: Array<{ name: string }>;
    artist: { name: string };
    album: {
        id: string;
        title: string;
        artist: { name: string };
        cover: string;
        releaseDate: string | null;
    };
    trackNumber: number | null;
    discNumber: number | null;
    duration: number;
    bpm: number | null;
    copyright: string | null;
    explicit: boolean;
    replayGain: ReplayGainValues | null;
    lyrics: string | null;
    lrcPath: string | null;
    isLocal: boolean;
    filePath: string;
    mediaUrl: string;
    filename: string;
    folderId: string;
    folderName: string;
    relativePath: string;
    dirPath: string;
    lastModified: number;
    size: number;
    _ownsCoverUrl: boolean;
    _playlistFolderId?: string;
}

export interface FileEntry {
    path: string;
    name: string;
    relativePath: string;
    dir: string;
    size: number;
    lastModified: number;
    file?: File;
}

export interface ReadTrackOptions {
    id?: string;
    folderId?: string;
    folderName?: string;
    siblingCoverPath?: string | null;
    siblingLrcPath?: string | null;
}

function parseReplayGainDb(val: unknown): number | null {
    if (val === null || val === undefined) return null;
    if (typeof val === 'number') return Number.isFinite(val) ? val : null;
    const parsed = Number.parseFloat(String(val));
    return Number.isFinite(parsed) ? parsed : null;
}

function splitArtists(raw: unknown): string[] {
    if (!raw) return [];
    return String(raw)
        .split(/\s*(?:;|\/|,|\bfeat\.?\b|\bft\.?\b)\s*/i)
        .map((s) => s.trim())
        .filter(Boolean);
}

/**
 * Reads metadata from a local audio file via Electron IPC + TagLib WASM.
 */
export async function readTrackMetadata(fileEntry: FileEntry, opts: ReadTrackOptions = {}): Promise<Track> {
    const filename = fileEntry.name || 'Unknown Track';
    const relativePath = fileEntry.relativePath || filename;
    const folderId = opts.folderId || 'local';
    const folderName = opts.folderName || 'Local Folder';
    const api = window.electronAPI;

    const metadata: Track = {
        id: opts.id || `local:${folderId}:${relativePath}`,
        title: filename.replace(/\.[^/.]+$/, ''),
        artists: [{ name: 'Unknown Artist' }],
        artist: { name: 'Unknown Artist' },
        album: {
            id: '',
            title: 'Unknown Album',
            artist: { name: 'Unknown Artist' },
            cover: opts.siblingCoverPath ? api.getMediaUrl(opts.siblingCoverPath) : COVER_PLACEHOLDER,
            releaseDate: null,
        },
        trackNumber: null,
        discNumber: null,
        duration: 0,
        bpm: null,
        copyright: null,
        explicit: false,
        replayGain: null,
        lyrics: null,
        lrcPath: opts.siblingLrcPath || null,
        isLocal: true,
        filePath: fileEntry.path,
        mediaUrl: api.getMediaUrl(fileEntry.path),
        filename,
        folderId,
        folderName,
        relativePath,
        dirPath: fileEntry.dir || '',
        lastModified: fileEntry.lastModified || 0,
        size: fileEntry.size || 0,
        _ownsCoverUrl: false,
    };

    try {
        const bytes = await api.readBytes(fileEntry.path);
        const data = await getMetadataWithTagLib(bytes, filename, true);
        if (data) {
            if (data.title) metadata.title = data.title.trim() || metadata.title;

            const artistNames = splitArtists(data.artist);
            if (artistNames.length > 0) {
                metadata.artists = artistNames.map((name) => ({ name }));
                metadata.artist = metadata.artists[0];
            }

            if (data.albumTitle) {
                metadata.album.title = data.albumTitle.trim() || metadata.album.title;
            }
            if (data.releaseDate) metadata.album.releaseDate = data.releaseDate;

            const albumArtistName = data.albumArtist?.trim();
            if (albumArtistName) {
                metadata.album.artist = { name: albumArtistName };
            } else if (metadata.artist.name !== 'Unknown Artist') {
                metadata.album.artist = { name: metadata.artist.name };
            }

            metadata.trackNumber = data.trackNumber || null;
            metadata.discNumber = data.discNumber || null;
            metadata.duration = Number.isFinite(data.duration) ? data.duration : 0;
            metadata.bpm = data.bpm || null;
            metadata.copyright = data.copyright || null;
            metadata.explicit = Boolean(data.explicit);
            metadata.lyrics = data.lyrics || null;

            if (data.replayGain) {
                const trackGain = parseReplayGainDb(data.replayGain.trackReplayGain);
                const albumGain = parseReplayGainDb(data.replayGain.albumReplayGain);
                const trackPeak = parseReplayGainDb(data.replayGain.trackPeakAmplitude);
                const albumPeak = parseReplayGainDb(data.replayGain.albumPeakAmplitude);
                if (trackGain !== null || albumGain !== null) {
                    metadata.replayGain = {
                        trackReplayGain: trackGain,
                        albumReplayGain: albumGain,
                        trackPeakAmplitude: trackPeak,
                        albumPeakAmplitude: albumPeak,
                    };
                }
            }

            if (data.cover?.data?.length) {
                const coverBytes = new Uint8Array(data.cover.data);
                const blob = new Blob([coverBytes], { type: data.cover.type || 'image/jpeg' });
                metadata.album.cover = URL.createObjectURL(blob);
                metadata._ownsCoverUrl = true;
            }
        }
    } catch (err) {
        console.warn('[metadata] Failed to read tags for', relativePath, err);
    }

    const albumArtistKey = (metadata.album.artist?.name || metadata.artist?.name || 'unknown').toLowerCase();
    const albumTitleKey = (metadata.album.title || 'unknown').toLowerCase();
    metadata.album.id = `album:${albumArtistKey}::${albumTitleKey}`;

    return metadata;
}
