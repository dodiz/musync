import { useEffect, useState } from 'react';
import { FolderPlus, ListMusic, Play, Plus } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { Tabs, TabsList, TabsTrigger } from '@/ui/tabs.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { AlbumGrid } from '@/components/AlbumGrid.tsx';
import { ArtistGrid } from '@/components/ArtistGrid.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';

export function LibraryPage({ initialTab = 'tracks' }: { initialTab?: string }) {
    const {
        player,
        tracks,
        albums,
        artists,
        folderPlaylists,
        dbPlaylists,
        likedIds,
        navigate,
        promptAddFolder,
        openCreatePlaylistModal,
        libraryVersion,
        playlistVersion,
    } = useApp();

    const [tab, setTab] = useState(initialTab || 'tracks');
    const [likedTracks, setLikedTracks] = useState<any[]>([]);

    useEffect(() => {
        if (initialTab) setTab(initialTab);
    }, [initialTab]);

    useEffect(() => {
        if (tab !== 'liked') return;
        let cancelled = false;
        db.getFavorites('track').then((favs) => {
            if (!cancelled) setLikedTracks(localLibrary.hydrateTracks(favs));
        });
        return () => {
            cancelled = true;
        };
    }, [tab, likedIds, libraryVersion]);

    void playlistVersion;
    const allPlaylists = [...folderPlaylists, ...dbPlaylists];

    return (
        <div>
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">
                        {tab === 'playlists' ? 'Playlists' : 'Library'}
                    </h1>
                    <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">Indexed from your local folders</p>
                </div>
                <div className="flex gap-2">
                    {tab === 'playlists' ? (
                        <Button variant="primary" onClick={() => openCreatePlaylistModal()}>
                            <Plus size={16} />
                            <span>New Playlist</span>
                        </Button>
                    ) : tab === 'liked' && likedTracks.length > 0 ? (
                        <Button
                            variant="primary"
                            onClick={() => {
                                player?.setQueue(likedTracks, 0);
                                player?.playCurrent();
                            }}
                        >
                            <Play size={16} fill="currentColor" />
                            <span>Play All</span>
                        </Button>
                    ) : tracks.length > 0 ? (
                        <Button
                            variant="primary"
                            onClick={() => {
                                player?.setQueue(tracks, 0);
                                player?.playCurrent();
                            }}
                        >
                            <Play size={16} fill="currentColor" />
                            <span>Play All</span>
                        </Button>
                    ) : (
                        <Button variant="primary" onClick={promptAddFolder}>
                            <FolderPlus size={16} />
                            <span>Add Folder</span>
                        </Button>
                    )}
                </div>
            </div>

            <Tabs
                value={tab}
                onValueChange={(v) => {
                    const next = String(v);
                    setTab(next);
                    if (next === 'playlists') navigate('/playlists', true);
                    else navigate(`/library/${next}`, true);
                }}
            >
                <TabsList>
                    <TabsTrigger value="tracks">Tracks ({tracks.length})</TabsTrigger>
                    <TabsTrigger value="albums">Albums ({albums.length})</TabsTrigger>
                    <TabsTrigger value="artists">Artists ({artists.length})</TabsTrigger>
                    <TabsTrigger value="liked">Liked ({likedIds.size})</TabsTrigger>
                    <TabsTrigger value="playlists">Playlists</TabsTrigger>
                </TabsList>
            </Tabs>

            {tab === 'tracks' && <TrackList tracks={tracks} emptyText="Add a local folder to browse your tracks." />}
            {tab === 'albums' && <AlbumGrid albums={albums} />}
            {tab === 'artists' && <ArtistGrid artists={artists} />}
            {tab === 'liked' && <TrackList tracks={likedTracks} emptyText="Tracks you like will appear here." />}
            {tab === 'playlists' &&
                (allPlaylists.length === 0 ? (
                    <EmptyState
                        icon={<ListMusic size={36} />}
                        title="No playlists yet"
                        description="Create a playlist saved as a portable .m3u8 file inside any music folder, or stored in the app."
                    />
                ) : (
                    <div className="grid grid-cols-[repeat(auto-fill,minmax(175px,1fr))] gap-4">
                        {allPlaylists.map((pl: any) => (
                            <div
                                key={pl.id}
                                onClick={() => navigate(`/playlist/${encodeURIComponent(pl.id)}`)}
                                className="flex cursor-pointer flex-col gap-2.5 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] p-3 transition-colors hover:bg-[var(--card-hover)]"
                            >
                                <div className="flex aspect-square items-center justify-center rounded-[var(--radius-sm)] bg-[var(--bg-elevated)] text-[var(--muted)]">
                                    <ListMusic size={42} />
                                </div>
                                <div className="min-w-0">
                                    <h3 className="m-0 truncate text-sm font-semibold text-[var(--fg)]">{pl.name}</h3>
                                    <p className="m-0 mt-0.5 truncate text-xs text-[var(--muted)]">
                                        {pl.tracks.length} tracks
                                        {pl.isFilePlaylist ? ` · ${pl.folderName} (.m3u8)` : ''}
                                    </p>
                                </div>
                            </div>
                        ))}
                    </div>
                ))}
        </div>
    );
}
