import { useEffect, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/track-list.tsx';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';

export function RecentPage() {
  const { libraryVersion } = useApp();
  const [history, setHistory] = useState<any[]>([]);

  useEffect(() => {
    let cancelled = false;
    db.getHistory(200).then((items) => {
      if (!cancelled) setHistory(localLibrary.hydrateTracks(items));
    });
    return () => {
      cancelled = true;
    };
  }, [libraryVersion]);

  return (
    <div>
      <div className="page-header">
        <div>
          <h1 className="page-title">Recently Played</h1>
          <p className="page-subtitle">{history.length} entries stored locally</p>
        </div>
        {history.length > 0 && (
          <Button
            variant="secondary"
            onClick={async () => {
              await db.clearHistory();
              setHistory([]);
            }}
          >
            <Trash2 size={16} />
            <span>Clear History</span>
          </Button>
        )}
      </div>

      <TrackList tracks={history} emptyText="Tracks you listen to will appear here." />
    </div>
  );
}
