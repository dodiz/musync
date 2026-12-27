import { useApp } from '@/context/app-context.tsx';
import { EmptyState } from './empty-state.tsx';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';
import { focusRelativeItem } from '@/lib/kb-nav.ts';

export function ArtistGrid({ artists }: { artists: any[] }) {
  const { navigate } = useApp();

  if (!artists || artists.length === 0) {
    return <EmptyState description="No artists found yet." />;
  }

  return (
    <div data-kb-list="" className="grid grid-cols-[repeat(auto-fill,minmax(175px,1fr))] gap-4">
      {artists.map((a) => (
        <div
          key={a.id}
          role="button"
          tabIndex={0}
          data-kb-item=""
          onClick={() => navigate(`/artist/${encodeURIComponent(a.id)}`)}
          onKeyDown={(e) => {
            if (e.ctrlKey || e.metaKey || e.altKey) return;
            if (e.key === 'Enter') {
              e.preventDefault();
              navigate(`/artist/${encodeURIComponent(a.id)}`);
            } else if ((e.key === 'ArrowRight' || e.key === 'l') && !e.shiftKey) {
              e.preventDefault();
              e.stopPropagation();
              focusRelativeItem(e.currentTarget, 1);
            } else if ((e.key === 'ArrowLeft' || e.key === 'h') && !e.shiftKey) {
              e.preventDefault();
              e.stopPropagation();
              focusRelativeItem(e.currentTarget, -1);
            }
          }}
          className="media-card"
        >
          <div className="aspect-square overflow-hidden rounded-full bg-bg-elevated">
            <img src={a.cover || COVER_PLACEHOLDER} alt="" loading="lazy" className="h-full w-full object-cover" />
          </div>
          <div className="min-w-0">
            <h3 className="m-0 truncate text-sm font-semibold text-fg">{a.name}</h3>
            <p className="m-0 mt-0.5 truncate text-xs text-muted">
              {a.tracks.length} tracks · {a.albums.length} albums
            </p>
          </div>
        </div>
      ))}
    </div>
  );
}
