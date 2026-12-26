import { Trash2, X } from 'lucide-react';
import { useApp, type PanelTab } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { Tabs, TabsList, TabsTrigger } from '@/ui/tabs.tsx';
import { LyricsView } from './LyricsView.tsx';
import { getAlbumCover, getTrackArtists, getTrackTitle } from '@/lib/utils.ts';
import { cn } from '@/lib/utils.ts';

export function SidePanel() {
    const { player, sidePanelOpen, activePanelTab, openSidePanel, closeSidePanel, queue, currentIndex } = useApp();

    if (!sidePanelOpen) return null;

    return (
        <aside className="flex w-[320px] shrink-0 flex-col border-l border-[var(--border)] bg-[var(--bg-elevated)] max-lg:fixed max-lg:inset-y-0 max-lg:right-0 max-lg:bottom-[82px] max-lg:z-30 max-lg:shadow-2xl">
            <div className="flex items-center justify-between border-b border-[var(--border)] px-3 pt-1">
                <Tabs value={activePanelTab} onValueChange={(v) => openSidePanel(v as PanelTab)} className="flex-1">
                    <TabsList className="mb-0 border-b-0">
                        <TabsTrigger value="queue">Queue</TabsTrigger>
                        <TabsTrigger value="lyrics">Lyrics</TabsTrigger>
                    </TabsList>
                </Tabs>
                <Button variant="ghost" size="icon-sm" title="Close panel" onClick={closeSidePanel}>
                    <X size={18} />
                </Button>
            </div>

            <div className="flex-1 overflow-y-auto p-3">
                {activePanelTab === 'queue' ? (
                    queue.length === 0 ? (
                        <div className="py-10 text-center text-sm text-[var(--muted)]">Queue is empty</div>
                    ) : (
                        <div className="flex flex-col gap-1">
                            <div className="mb-2 flex items-center justify-between px-1">
                                <span className="text-xs text-[var(--muted)]">{queue.length} tracks</span>
                                <Button variant="secondary" size="sm" onClick={() => player?.clearQueue()}>
                                    Clear
                                </Button>
                            </div>
                            {queue.map((t, idx) => (
                                <div
                                    key={`${t.id}-${idx}`}
                                    onClick={() => player?.playIndex(idx)}
                                    className={cn(
                                        'flex cursor-pointer items-center gap-2.5 rounded-[var(--radius-sm)] p-1.5 transition-colors hover:bg-[var(--card)]',
                                        idx === currentIndex && 'bg-[var(--card-hover)]'
                                    )}
                                >
                                    <img
                                        src={getAlbumCover(t)}
                                        alt=""
                                        loading="lazy"
                                        className="size-10 shrink-0 rounded-[5px] bg-[var(--card)] object-cover"
                                    />
                                    <div className="min-w-0 flex-1">
                                        <div
                                            className={cn(
                                                'truncate text-[13px] font-medium',
                                                idx === currentIndex && 'text-[var(--primary)]'
                                            )}
                                        >
                                            {getTrackTitle(t)}
                                        </div>
                                        <div className="truncate text-xs text-[var(--muted)]">{getTrackArtists(t)}</div>
                                    </div>
                                    <Button
                                        variant="ghost"
                                        size="icon-sm"
                                        title="Remove"
                                        onClick={(e) => {
                                            e.stopPropagation();
                                            player?.removeFromQueue(idx);
                                        }}
                                    >
                                        <Trash2 size={14} />
                                    </Button>
                                </div>
                            ))}
                        </div>
                    )
                ) : (
                    <LyricsView />
                )}
            </div>
        </aside>
    );
}
