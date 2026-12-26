import { useApp } from '@/context/AppContext.tsx';
import { EmptyState } from './EmptyState.tsx';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';

export function ArtistGrid({ artists }: { artists: any[] }) {
    const { navigate } = useApp();

    if (!artists || artists.length === 0) {
        return <EmptyState description="No artists found yet." />;
    }

    return (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(175px,1fr))] gap-4">
            {artists.map((a) => (
                <div
                    key={a.id}
                    onClick={() => navigate(`/artist/${encodeURIComponent(a.id)}`)}
                    className="flex cursor-pointer flex-col gap-2.5 rounded-[var(--radius)] border border-[var(--border)] bg-[var(--card)] p-3 transition-colors hover:bg-[var(--card-hover)]"
                >
                    <div className="aspect-square overflow-hidden rounded-full bg-[var(--bg-elevated)]">
                        <img
                            src={a.cover || COVER_PLACEHOLDER}
                            alt=""
                            loading="lazy"
                            className="h-full w-full object-cover"
                        />
                    </div>
                    <div className="min-w-0">
                        <h3 className="m-0 truncate text-sm font-semibold text-[var(--fg)]">{a.name}</h3>
                        <p className="m-0 mt-0.5 truncate text-xs text-[var(--muted)]">
                            {a.tracks.length} tracks · {a.albums.length} albums
                        </p>
                    </div>
                </div>
            ))}
        </div>
    );
}
