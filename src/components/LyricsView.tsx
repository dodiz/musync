import { useEffect, useRef } from 'react';
import { lyricsManager } from '@/lib/lyrics.ts';
import { useApp } from '@/context/AppContext.tsx';
import { cn } from '@/lib/utils.ts';

export function LyricsView({ className }: { className?: string }) {
    const containerRef = useRef<HTMLDivElement | null>(null);
    const { player, currentTrack } = useApp();

    useEffect(() => {
        const el = containerRef.current;
        if (!el) return;
        const detach = lyricsManager.attachContainer(el, (t) => player?.seek(t));
        lyricsManager.renderAll();
        return detach;
    }, [player, currentTrack]);

    return (
        <div
            ref={containerRef}
            className={cn(
                'flex flex-col gap-2 text-base leading-relaxed text-[var(--muted)] [&_.lyric-line]:cursor-pointer [&_.lyric-line]:rounded [&_.lyric-line]:px-2 [&_.lyric-line]:py-1 [&_.lyric-line]:transition-colors [&_.lyric-line:hover]:text-[var(--fg)] [&_.lyric-line.active]:text-[var(--fg)] [&_.lyric-line.active]:font-semibold [&_.lyrics-empty]:py-10 [&_.lyrics-empty]:text-center [&_.lyrics-empty]:text-sm [&_.lyrics-empty]:text-[var(--muted)]',
                className
            )}
        />
    );
}
