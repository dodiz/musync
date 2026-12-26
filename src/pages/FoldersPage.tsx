import { Folder, FolderPlus, RefreshCw, Trash2 } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { EmptyState } from '@/components/EmptyState.tsx';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';
import { formatBytes } from '@/lib/utils.ts';

export function FoldersPage() {
    const { folders, tracks, navigate, promptAddFolder, rescanAllFolders } = useApp();
    const totalSize = formatBytes(localLibrary.getTotalSizeBytes());

    return (
        <div>
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">Local Folders</h1>
                    <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">
                        {folders.length} {folders.length === 1 ? 'folder' : 'folders'} · {tracks.length} tracks
                        {tracks.length > 0 ? ` · ${totalSize}` : ''} · Desktop offline
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    <Button variant="primary" onClick={promptAddFolder}>
                        <FolderPlus size={18} />
                        <span>Add Folder</span>
                    </Button>
                    {folders.length > 0 && (
                        <Button variant="secondary" onClick={rescanAllFolders}>
                            <RefreshCw size={16} />
                            <span>Rescan All</span>
                        </Button>
                    )}
                </div>
            </div>

            {folders.length === 0 ? (
                <EmptyState
                    icon={<Folder size={42} />}
                    title="No music folders added yet"
                    description="Choose one or more folders on your computer containing FLAC, MP3, M4A, WAV, OGG, AAC, or Opus files. Everything stays local — zero uploads, zero internet required."
                    actions={
                        <Button variant="primary" onClick={promptAddFolder}>
                            <FolderPlus size={18} />
                            <span>Choose Music Folder</span>
                        </Button>
                    }
                />
            ) : (
                <div className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3.5">
                    {folders.map((f) => (
                        <div
                            key={f.id}
                            className="flex flex-col gap-3 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] p-4 transition-colors hover:bg-[var(--card-hover)]"
                        >
                            <div
                                onClick={() => navigate(`/folder/${encodeURIComponent(f.id)}`)}
                                className="flex cursor-pointer items-center gap-3"
                            >
                                <div className="flex size-11 shrink-0 items-center justify-center rounded-[var(--radius-sm)] border border-[var(--border)] bg-[var(--bg-elevated)] text-[var(--primary)]">
                                    <Folder size={22} />
                                </div>
                                <div className="min-w-0 flex-1">
                                    <div className="truncate text-[15px] font-semibold text-[var(--fg)]">{f.name}</div>
                                    <div className="mt-0.5 text-xs text-[var(--muted)]">
                                        {f.scanning ? 'Scanning…' : `${f.trackCount} tracks`}
                                    </div>
                                    <div className="mt-0.5 truncate text-xs text-[var(--muted)]" title={f.path}>
                                        {f.path}
                                    </div>
                                </div>
                            </div>
                            <div className="flex flex-wrap items-center gap-2">
                                <Button
                                    variant="secondary"
                                    size="sm"
                                    onClick={() => navigate(`/folder/${encodeURIComponent(f.id)}`)}
                                >
                                    Open
                                </Button>
                                <Button
                                    variant="secondary"
                                    size="sm"
                                    onClick={() => void localLibrary.scanFolder(f.id)}
                                >
                                    <RefreshCw size={14} />
                                    <span>Rescan</span>
                                </Button>
                                <Button
                                    variant="danger"
                                    size="sm"
                                    className="ml-auto"
                                    onClick={async () => {
                                        await localLibrary.removeFolder(f.id);
                                        showNotification('Folder removed');
                                    }}
                                >
                                    <Trash2 size={14} />
                                    <span>Remove</span>
                                </Button>
                            </div>
                        </div>
                    ))}
                </div>
            )}
        </div>
    );
}
