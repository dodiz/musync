import { Folder, FolderPlus, RefreshCw, Trash2 } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { EmptyState } from '@/components/empty-state.tsx';
import { localLibrary } from '@/lib/local-library.ts';
import { showNotification } from '@/lib/notifications.ts';
import { formatBytes } from '@/lib/utils.ts';

export function FoldersPage() {
  const { folders, tracks, navigate, promptAddFolder, rescanAllFolders } = useApp();
  const totalSize = formatBytes(localLibrary.getTotalSizeBytes());

  return (
    <div>
      <div className="page-header">
        <div>
          <h1 className="page-title">Local Folders</h1>
          <p className="page-subtitle">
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
        <div data-kb-list="" className="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3.5">
          {folders.map((f) => (
            <div
              key={f.id}
              className="flex flex-col gap-3 rounded-app border border-border bg-card p-4 transition-colors hover:bg-card-hover"
            >
              <div
                role="button"
                tabIndex={0}
                data-kb-item=""
                onClick={() => navigate('/library')}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    navigate('/library');
                  }
                }}
                className="flex cursor-pointer items-center gap-3 rounded-app-sm focus-visible:outline-none"
              >
                <div className="flex size-11 shrink-0 items-center justify-center rounded-app-sm border border-border bg-bg-elevated text-primary">
                  <Folder size={22} />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-heading font-semibold text-fg">{f.name}</div>
                  <div className="mt-0.5 text-xs text-muted">{f.scanning ? 'Scanning…' : `${f.trackCount} tracks`}</div>
                  <div className="mt-0.5 truncate text-xs text-muted" title={f.path}>
                    {f.path}
                  </div>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="secondary" size="sm" onClick={() => void localLibrary.scanFolder(f.id)}>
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
