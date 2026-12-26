// js/metadata.js - local-only audio metadata reader via TagLib WASM
import { getMetadataWithTagLib } from './taglib.ts';

export const COVER_PLACEHOLDER = 'images/cover-placeholder.svg';

function parseReplayGainDb(val) {
    if (val === null || val === undefined) return null;
    if (typeof val === 'number') return Number.isFinite(val) ? val : null;
    const parsed = Number.parseFloat(String(val));
    return Number.isFinite(parsed) ? parsed : null;
}

function splitArtists(raw) {
    if (!raw) return [];
    return String(raw)
        .split(/\s*(?:;|\/|,|\bfeat\.?\b|\bft\.?\b)\s*/i)
        .map((s) => s.trim())
        .filter(Boolean);
}

/**
 * Reads metadata from a local audio File.
 * @param {File} file
 * @param {object} [opts]
 * @param {string} [opts.id]
 * @param {string} [opts.folderId]
 * @param {string} [opts.folderName]
 * @param {string} [opts.relativePath]
 * @param {File | null} [opts.siblingCoverFile]
 * @param {File | null} [opts.siblingLrcFile]
 * @param {boolean} [opts.allowBlobCover]
 */
export async function readTrackMetadata(file, opts = {}) {
    const filename = opts.filename || file?.name || 'Unknown Track';
    const relativePath = opts.relativePath || filename;
    const folderId = opts.folderId || 'session';
    const folderName = opts.folderName || 'Local Folder';
    const dirPath = relativePath.includes('/') ? relativePath.slice(0, relativePath.lastIndexOf('/')) : '';

    const metadata = {
        id: opts.id || `local:${folderId}:${relativePath}`,
        title: filename.replace(/\.[^/.]+$/, ''),
        artists: [{ name: 'Unknown Artist' }],
        artist: { name: 'Unknown Artist' },
        album: {
            id: '',
            title: 'Unknown Album',
            artist: { name: 'Unknown Artist' },
            cover: COVER_PLACEHOLDER,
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
        lrcFile: opts.siblingLrcFile || null,
        isLocal: true,
        file,
        filename,
        folderId,
        folderName,
        relativePath,
        dirPath,
        lastModified: file?.lastModified || 0,
        size: file?.size || 0,
    };

    try {
        const data = await getMetadataWithTagLib(file, filename, true);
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

            if (opts.allowBlobCover !== false && data.cover?.data?.length) {
                const blob = new Blob([data.cover.data], { type: data.cover.type || 'image/jpeg' });
                metadata.album.cover = URL.createObjectURL(blob);
                metadata._ownsCoverUrl = true;
            }
        }
    } catch (err) {
        console.warn('[metadata] Failed to read tags for', relativePath, err);
    }

    if (metadata.album.cover === COVER_PLACEHOLDER && opts.siblingCoverFile && opts.allowBlobCover !== false) {
        metadata.album.cover = URL.createObjectURL(opts.siblingCoverFile);
        metadata._ownsCoverUrl = true;
    }

    const albumArtistKey = (metadata.album.artist?.name || metadata.artist?.name || 'unknown').toLowerCase();
    const albumTitleKey = (metadata.album.title || 'unknown').toLowerCase();
    metadata.album.id = `album:${albumArtistKey}::${albumTitleKey}`;

    return metadata;
}
