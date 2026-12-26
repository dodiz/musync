import { useEffect, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { TrackList } from '@/components/TrackList.tsx';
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
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="m-0 text-[28px] font-bold tracking-[-0.025em]">Recently Played</h1>
                    <p className="m-0 mt-1 text-[13px] text-[var(--muted)]">{history.length} entries stored locally</p>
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
