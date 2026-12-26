import { Play, RefreshCw } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/TrackList.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
import { localLibrary } from '@/lib/local-library.ts';

export function FolderDetailPage({ folderId }: { folderId: string }) {
    const { player, folders, navigate, libraryVersion } = useApp();
    void libraryVersion;

    const folder = folders.find((f) => f.id === folderId);
    if (!folder) {
        return (
            <EmptyState
                title="Folder not found"
                actions={
                    <Button variant="secondary" onClick={() => navigate('/folders')}>
                        Back to Folders
                    </Button>
                }
            />
        );
    }

    const tracks = localLibrary.getTracksByFolder(folderId);

    return (
        <div>
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">{folder.name}</h1>
                    <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">{tracks.length} tracks</p>
                </div>
                <div className="flex gap-2">
                    {tracks.length > 0 && (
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
                    )}
                    <Button variant="secondary" onClick={() => void localLibrary.scanFolder(folderId)}>
                        <RefreshCw size={16} />
                        <span>Rescan</span>
                    </Button>
                </div>
            </div>

            <TrackList tracks={tracks} emptyText="No supported audio files found in this folder." />
        </div>
    );
}
