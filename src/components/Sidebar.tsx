import { Clock, Folder, FolderPlus, Library, ListMusic, PanelLeftClose, Settings } from 'lucide-react';
import { useApp } from '@/context/AppContext.tsx';
import { Button } from '@/ui/button.tsx';
import { cn } from '@/lib/utils.ts';

const NAV_ITEMS = [
    { id: 'folders', label: 'Folders', path: '/folders', icon: Folder },
    { id: 'library', label: 'Library', path: '/library', icon: Library },
    { id: 'playlists', label: 'Playlists', path: '/playlists', icon: ListMusic },
    { id: 'recent', label: 'Recent', path: '/recent', icon: Clock },
    { id: 'settings', label: 'Settings', path: '/settings', icon: Settings },
];

export function Sidebar() {
    const {
        route,
        navigate,
        pinnedItems,
        folders,
        tracks,
        isScanning,
        sidebarCollapsed,
        toggleSidebar,
        mobileMenuOpen,
        setMobileMenuOpen,
        promptAddFolder,
    } = useApp();

    const activeSection =
        route.page === 'local-folder'
            ? 'folders'
            : route.page === 'library' && route.param === 'playlists'
              ? 'playlists'
              : route.page === 'playlist'
                ? 'playlists'
                : route.page === 'album' || route.page === 'artist'
                  ? 'library'
                  : route.page;

    return (
        <>
            <aside
                className={cn(
                    'z-30 flex flex-col gap-4 overflow-y-auto border-r border-[var(--border)] bg-[var(--bg-elevated)] px-3 py-3.5 transition-[width,transform] duration-200',
                    sidebarCollapsed ? 'w-[68px]' : 'w-[240px]',
                    'max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:w-[240px] max-md:bottom-[82px]',
                    mobileMenuOpen ? 'max-md:translate-x-0' : 'max-md:-translate-x-full'
                )}
            >
                <div
                    className={cn(
                        'flex items-center gap-2 px-1 py-0.5',
                        sidebarCollapsed ? 'justify-center' : 'justify-between'
                    )}
                >
                    <a
                        href="/folders"
                        onClick={(e) => {
                            e.preventDefault();
                            navigate('/folders');
                        }}
                        className="flex items-center gap-2.5 text-[15px] font-bold tracking-[-0.01em]"
                    >
                        <img src="/images/app-icon.svg" alt="" className="size-7 shrink-0" />
                        {!sidebarCollapsed && <span>Musync</span>}
                    </a>
                    {!sidebarCollapsed && (
                        <Button
                            variant="ghost"
                            size="icon"
                            title="Toggle sidebar"
                            onClick={toggleSidebar}
                            className="max-md:hidden"
                        >
                            <PanelLeftClose size={18} />
                        </Button>
                    )}
                </div>

                {sidebarCollapsed && (
                    <Button
                        variant="ghost"
                        size="icon"
                        title="Expand sidebar"
                        onClick={toggleSidebar}
                        className="mx-auto max-md:hidden"
                    >
                        <PanelLeftClose size={18} className="rotate-180" />
                    </Button>
                )}

                <nav className="flex flex-col gap-1" aria-label="Primary">
                    {NAV_ITEMS.map((item) => {
                        const Icon = item.icon;
                        const active = activeSection === item.id;
                        return (
                            <a
                                key={item.id}
                                href={item.path}
                                title={sidebarCollapsed ? item.label : undefined}
                                onClick={(e) => {
                                    e.preventDefault();
                                    navigate(item.path);
                                }}
                                className={cn(
                                    'flex items-center gap-3 rounded-[var(--radius-sm)] py-2.5 text-[14px] font-medium transition-colors',
                                    sidebarCollapsed ? 'justify-center px-0' : 'px-3',
                                    active
                                        ? 'bg-[var(--card-hover)] text-[var(--fg)]'
                                        : 'text-[var(--muted)] hover:bg-[var(--card)] hover:text-[var(--fg)]'
                                )}
                            >
                                <Icon size={20} className="shrink-0" />
                                {!sidebarCollapsed && <span>{item.label}</span>}
                            </a>
                        );
                    })}
                </nav>

                {!sidebarCollapsed && pinnedItems.length > 0 && (
                    <div className="flex flex-col gap-1.5 border-t border-[var(--border)] pt-3">
                        <div className="px-2.5 text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--muted)]">
                            Pinned
                        </div>
                        <div className="flex flex-col gap-0.5">
                            {pinnedItems.map((item) => (
                                <a
                                    key={item.id}
                                    href={item.href}
                                    onClick={(e) => {
                                        e.preventDefault();
                                        navigate(item.href);
                                    }}
                                    className="flex items-center gap-2.5 rounded-[var(--radius-sm)] px-3 py-2 text-[13px] font-medium text-[var(--muted)] transition-colors hover:bg-[var(--card)] hover:text-[var(--fg)]"
                                >
                                    <ListMusic size={16} className="shrink-0" />
                                    <span className="truncate">{item.title}</span>
                                </a>
                            ))}
                        </div>
                    </div>
                )}

                <div className="mt-auto flex flex-col gap-2">
                    <Button
                        variant="secondary"
                        className={cn('w-full', sidebarCollapsed && 'px-0')}
                        title="Add Folder"
                        onClick={promptAddFolder}
                    >
                        <FolderPlus size={18} className="shrink-0" />
                        {!sidebarCollapsed && <span>Add Folder</span>}
                    </Button>
                    {!sidebarCollapsed && (isScanning || tracks.length > 0) && (
                        <div className="p-1 text-center text-xs text-[var(--muted)]">
                            {isScanning
                                ? `Scanning... ${tracks.length} tracks`
                                : `${tracks.length} ${tracks.length === 1 ? 'track' : 'tracks'} · ${folders.length} ${folders.length === 1 ? 'folder' : 'folders'}`}
                        </div>
                    )}
                </div>
            </aside>

            {mobileMenuOpen && (
                <div
                    className="fixed inset-0 z-20 bg-black/50 md:hidden"
                    onClick={() => setMobileMenuOpen(false)}
                    aria-hidden="true"
                />
            )}
        </>
    );
}
