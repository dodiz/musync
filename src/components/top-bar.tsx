import * as React from 'react';
import { ChevronLeft, ChevronRight, Menu, RefreshCw, Search, X } from 'lucide-react';
import { useApp } from '@/context/app-context.tsx';
import { Button } from '@/ui/button.tsx';
import { focusEdgeItem } from '@/lib/kb-nav.ts';

export function TopBar() {
  const { route, navigate, searchQuery, setSearchQuery, setMobileMenuOpen, rescanAllFolders } = useApp();

  const handleChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = e.target.value;
    setSearchQuery(val);
    const trimmed = val.trim();
    if (trimmed) {
      if (route.page !== 'search') navigate(`/search/${encodeURIComponent(trimmed)}`);
      else navigate(`/search/${encodeURIComponent(trimmed)}`, true);
    } else if (route.page === 'search') {
      navigate('/library');
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = searchQuery.trim();
    if (trimmed) navigate(`/search/${encodeURIComponent(trimmed)}`);
  };

  const handleClear = () => {
    setSearchQuery('');
    navigate('/library');
  };

  return (
    <header className="flex h-topbar shrink-0 items-center gap-2 border-b border-border bg-bg px-3 md:gap-3 md:px-5">
      <Button
        variant="ghost"
        size="icon"
        title="Menu"
        className="shrink-0 md:hidden"
        onClick={() => setMobileMenuOpen(true)}
      >
        <Menu size={20} />
      </Button>

      <div className="flex items-center gap-1 max-md:hidden">
        <Button variant="ghost" size="icon" title="Back" onClick={() => window.history.back()}>
          <ChevronLeft size={18} />
        </Button>
        <Button variant="ghost" size="icon" title="Forward" onClick={() => window.history.forward()}>
          <ChevronRight size={18} />
        </Button>
      </div>

      <form
        onSubmit={handleSubmit}
        role="search"
        className="flex h-9 min-w-0 max-w-120 flex-1 items-center gap-2 rounded-full border border-border bg-card px-3 focus-within:border-primary"
      >
        <Search size={16} className="shrink-0 text-muted" />
        <input
          id="search-input"
          type="search"
          value={searchQuery}
          onChange={handleChange}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              if (!searchQuery) {
                e.preventDefault();
                e.currentTarget.blur();
              }
            } else if (e.key === 'ArrowDown' || (e.ctrlKey && e.key === 'n')) {
              e.preventDefault();
              focusEdgeItem('first', document.querySelector('.main-view'));
            }
          }}
          placeholder="Search local tracks, albums, artists..."
          autoComplete="off"
          spellCheck={false}
          className="min-w-0 flex-1 border-0 bg-transparent text-body text-fg outline-none placeholder:text-muted"
        />
        {searchQuery && (
          <Button variant="ghost" size="icon-sm" title="Clear" onClick={handleClear}>
            <X size={14} />
          </Button>
        )}
      </form>

      <div className="ml-auto flex items-center gap-2">
        <Button variant="ghost" size="icon" title="Rescan folders" onClick={rescanAllFolders}>
          <RefreshCw size={18} />
        </Button>
      </div>
    </header>
  );
}
