import * as React from 'react';
import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import { db } from '@/lib/db.ts';
import { localLibrary } from '@/lib/local-library.ts';
import { Player } from '@/lib/player.ts';
import { lyricsManager } from '@/lib/lyrics.ts';
import { waveformGenerator } from '@/lib/waveform.ts';
import { showNotification } from '@/lib/notifications.ts';
import { navigate as routerNavigate, parseRoute, updateTabTitle, type RouteState } from '@/lib/router.ts';
import { parseRawData, TARGETS } from '@/lib/autoeq-data.ts';
import { runAutoEqAlgorithm } from '@/lib/autoeq-engine.ts';
import { audioContextManager } from '@/lib/audio-context.ts';
import { getVibrantColorFromImage } from '@/lib/vibrant-color.ts';
import { COVER_PLACEHOLDER } from '@/lib/metadata.ts';
import {
    themeManager,
    fontSettings,
    dynamicColorSettings,
    disableBlurEffectsSettings,
    waveformSettings,
    equalizerSettings,
    sidebarSettings,
} from '@/lib/storage.ts';
import { getTrackArtists, getTrackTitle, getAlbumCover } from '@/lib/utils.ts';
import { hapticLight } from '@/lib/haptics.ts';

export type PanelTab = 'queue' | 'lyrics';

export interface ContextMenuState {
    track: any;
    x: number;
    y: number;
    playlistId?: string;
}

export interface AppContextValue {
    player: Player | null;
    audioRef: React.RefObject<HTMLAudioElement | null>;
    waveformCanvasRef: React.RefObject<HTMLCanvasElement | null>;
    backupInputRef: React.RefObject<HTMLInputElement | null>;
    autoeqInputRef: React.RefObject<HTMLInputElement | null>;

    route: RouteState;
    navigate: (path: string, replace?: boolean) => void;
    searchQuery: string;
    setSearchQuery: (q: string) => void;

    currentTrack: any;
    isPlaying: boolean;
    currentTime: number;
    duration: number;
    queue: any[];
    currentIndex: number;
    shuffle: boolean;
    repeatMode: string;
    volume: number;
    toggleMute: () => void;

    folders: any[];
    tracks: any[];
    albums: any[];
    artists: any[];
    folderPlaylists: any[];
    dbPlaylists: any[];
    isScanning: boolean;
    libraryVersion: number;

    likedIds: Set<string>;
    pinnedItems: any[];
    refreshLikedIds: () => Promise<void>;
    refreshPinnedItems: () => Promise<void>;
    refreshDbPlaylists: () => Promise<void>;
    toggleLikeTrack: (track: any) => Promise<void>;
    promptAddFolder: () => Promise<void>;
    rescanAllFolders: () => Promise<void>;

    sidebarCollapsed: boolean;
    toggleSidebar: () => void;
    mobileMenuOpen: boolean;
    setMobileMenuOpen: (open: boolean) => void;
    sidePanelOpen: boolean;
    activePanelTab: PanelTab;
    toggleSidePanel: (tab: PanelTab) => void;
    openSidePanel: (tab: PanelTab) => void;
    closeSidePanel: () => void;
    fullscreenOpen: boolean;
    openFullscreen: () => void;
    closeFullscreen: () => void;

    createPlaylistOpen: boolean;
    openCreatePlaylistModal: (onCreated?: (pl: any) => void) => void;
    closeCreatePlaylistModal: () => void;
    createPlaylistCallback: ((pl: any) => void) | null;
    addToPlaylistTrack: any;
    openAddToPlaylistModal: (track: any) => void;
    closeAddToPlaylistModal: () => void;

    contextMenu: ContextMenuState | null;
    showTrackContextMenu: (track: any, x: number, y: number, playlistId?: string) => void;
    hideContextMenu: () => void;

    settingsVersion: number;
    bumpSettingsVersion: () => void;
    triggerImportBackup: () => void;
    triggerImportAutoEq: () => void;
    onPlaylistChanged: () => void;
    playlistVersion: number;
}

const AppContext = createContext<AppContextValue | null>(null);

export function useApp(): AppContextValue {
    const ctx = useContext(AppContext);
    if (!ctx) throw new Error('useApp must be used within AppProvider');
    return ctx;
}

export function AppProvider({ children }: { children: React.ReactNode }) {
    const audioRef = useRef<HTMLAudioElement | null>(null);
    const waveformCanvasRef = useRef<HTMLCanvasElement | null>(null);
    const backupInputRef = useRef<HTMLInputElement | null>(null);
    const autoeqInputRef = useRef<HTMLInputElement | null>(null);
    const lastMutedVolumeRef = useRef(0.85);
    const createPlaylistCbRef = useRef<((pl: any) => void) | null>(null);

    const [player, setPlayer] = useState<Player | null>(null);
    const [route, setRoute] = useState<RouteState>(() => {
        if (window.location.hash && window.location.hash.length > 1) {
            const hash = window.location.hash.slice(1);
            if (hash.startsWith('/')) window.history.replaceState(null, '', hash);
        }
        return parseRoute(window.location.pathname);
    });
    const [searchQuery, setSearchQuery] = useState(() => {
        const r = parseRoute(window.location.pathname);
        return r.page === 'search' ? r.param : '';
    });

    const [currentTrack, setCurrentTrack] = useState<any>(null);
    const [isPlaying, setIsPlaying] = useState(false);
    const [currentTime, setCurrentTime] = useState(0);
    const [duration, setDuration] = useState(0);
    const [queue, setQueue] = useState<any[]>([]);
    const [currentIndex, setCurrentIndex] = useState(-1);
    const [shuffle, setShuffle] = useState(false);
    const [repeatMode, setRepeatMode] = useState('off');
    const [volume, setVolume] = useState(0.85);

    const [folders, setFolders] = useState<any[]>([]);
    const [tracks, setTracks] = useState<any[]>([]);
    const [albums, setAlbums] = useState<any[]>([]);
    const [artists, setArtists] = useState<any[]>([]);
    const [folderPlaylists, setFolderPlaylists] = useState<any[]>([]);
    const [dbPlaylists, setDbPlaylists] = useState<any[]>([]);
    const [isScanning, setIsScanning] = useState(false);
    const [libraryVersion, setLibraryVersion] = useState(0);
    const [playlistVersion, setPlaylistVersion] = useState(0);
    const [settingsVersion, setSettingsVersion] = useState(0);

    const [likedIds, setLikedIds] = useState<Set<string>>(() => new Set());
    const [pinnedItems, setPinnedItems] = useState<any[]>([]);

    const [sidebarCollapsed, setSidebarCollapsed] = useState(() => sidebarSettings.isCollapsed());
    const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
    const [sidePanelOpen, setSidePanelOpen] = useState(false);
    const [activePanelTab, setActivePanelTab] = useState<PanelTab>('queue');
    const [fullscreenOpen, setFullscreenOpen] = useState(false);

    const [createPlaylistOpen, setCreatePlaylistOpen] = useState(false);
    const [addToPlaylistTrack, setAddToPlaylistTrack] = useState<any>(null);
    const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

    const syncLibrarySnapshot = useCallback(() => {
        setFolders([...localLibrary.folders]);
        setTracks([...localLibrary.tracks]);
        setAlbums([...localLibrary.albums]);
        setArtists([...localLibrary.artists]);
        setFolderPlaylists([...localLibrary.folderPlaylists]);
        setIsScanning(localLibrary.isScanning);
        setLibraryVersion((v) => v + 1);
    }, []);

    const refreshLikedIds = useCallback(async () => {
        const favs = await db.getFavorites('track');
        setLikedIds(new Set(favs.map((f: any) => f.id)));
    }, []);

    const refreshPinnedItems = useCallback(async () => {
        const items = await db.getPinnedItems();
        setPinnedItems(items);
    }, []);

    const refreshDbPlaylists = useCallback(async () => {
        const pls = await db.getPlaylists();
        setDbPlaylists(pls);
    }, []);

    const onPlaylistChanged = useCallback(() => {
        setPlaylistVersion((v) => v + 1);
        void refreshDbPlaylists();
        void refreshPinnedItems();
    }, [refreshDbPlaylists, refreshPinnedItems]);

    const navigate = useCallback((path: string, replace = false) => {
        setMobileMenuOpen(false);
        setContextMenu(null);
        routerNavigate(path, replace);
    }, []);

    // Route listener
    useEffect(() => {
        const onPop = () => {
            const next = parseRoute(window.location.pathname);
            setRoute(next);
            setMobileMenuOpen(false);
            if (next.page === 'search') setSearchQuery(next.param);
        };
        window.addEventListener('popstate', onPop);
        return () => window.removeEventListener('popstate', onPop);
    }, []);

    // Boot DB, Player, LocalLibrary
    useEffect(() => {
        let mounted = true;
        let unsubPlayer: (() => void) | null = null;
        let unsubLib: (() => void) | null = null;
        let unsubCmd: (() => void) | null = null;

        async function boot() {
            themeManager.applyTheme();
            fontSettings.applyFont();
            disableBlurEffectsSettings.apply();

            if (navigator.storage?.persist) {
                navigator.storage.persist().catch(() => {});
            }

            await db.open();
            if (!mounted) return;

            await Promise.all([refreshLikedIds(), refreshPinnedItems(), refreshDbPlaylists()]);
            if (!mounted) return;

            const audioEl = audioRef.current;
            if (audioEl) {
                const p = Player.initialize(audioEl);
                setPlayer(p);
                setShuffle(p.shuffle);
                setRepeatMode(p.repeatMode);
                setVolume(p.volume);
                setCurrentTrack(p.currentTrack);
                setIsPlaying(p.isPlaying);
                setQueue([...p.queue]);
                setCurrentIndex(p.currentIndex);

                const pushTray = () => {
                    window.electronAPI?.updatePlayerState?.({
                        title: p.currentTrack ? getTrackTitle(p.currentTrack) : '',
                        artist: p.currentTrack ? getTrackArtists(p.currentTrack) : '',
                        playing: p.isPlaying,
                    });
                };

                unsubPlayer = p.subscribe((ev: string, payload?: any) => {
                    if (ev === 'track') {
                        const track = payload?.track ?? null;
                        setCurrentTrack(track);
                        setCurrentTime(0);
                        setDuration(p.duration);
                        updateTabTitle(track);
                        pushTray();
                        lyricsManager.loadForTrack(track);

                        if (track) {
                            const cover = getAlbumCover(track);
                            if (dynamicColorSettings.isEnabled() && cover !== COVER_PLACEHOLDER) {
                                const img = new Image();
                                img.crossOrigin = 'anonymous';
                                img.onload = () => {
                                    try {
                                        const color = getVibrantColorFromImage(img);
                                        if (color) document.documentElement.style.setProperty('--primary', color);
                                    } catch {
                                        // ignore
                                    }
                                };
                                img.src = cover;
                            }
                            if (waveformSettings.isEnabled() && track.filePath) {
                                waveformGenerator.loadFromFile(track).then(() => {
                                    const ratio = p.duration > 0 ? (p.audio.currentTime || 0) / p.duration : 0;
                                    waveformGenerator.draw(waveformCanvasRef.current, ratio);
                                });
                            } else {
                                waveformGenerator.clear();
                                waveformGenerator.draw(waveformCanvasRef.current, 0);
                            }
                        } else {
                            waveformGenerator.clear();
                            waveformGenerator.draw(waveformCanvasRef.current, 0);
                        }
                    } else if (ev === 'state') {
                        setIsPlaying(Boolean(payload?.playing));
                        pushTray();
                    } else if (ev === 'time') {
                        const t = payload?.currentTime ?? 0;
                        const d = payload?.duration ?? 0;
                        setCurrentTime(t);
                        setDuration(d);
                        lyricsManager.sync(t);
                        if (waveformSettings.isEnabled()) {
                            waveformGenerator.draw(waveformCanvasRef.current, d > 0 ? t / d : 0);
                        }
                    } else if (ev === 'meta') {
                        setDuration(payload?.duration ?? 0);
                    } else if (ev === 'queue') {
                        setQueue([...p.queue]);
                        setCurrentIndex(p.currentIndex);
                    } else if (ev === 'shuffle') {
                        setShuffle(p.shuffle);
                    } else if (ev === 'repeat') {
                        setRepeatMode(p.repeatMode);
                    } else if (ev === 'volume') {
                        setVolume(p.volume);
                    }
                });

                unsubCmd = window.electronAPI?.onPlayerCommand?.((cmd) => {
                    if (cmd === 'toggle') p.togglePlay();
                    else if (cmd === 'prev') p.prev();
                    else if (cmd === 'next') p.next();
                });
            }

            unsubLib = localLibrary.subscribe(() => {
                if (mounted) syncLibrarySnapshot();
            });

            await localLibrary.init();
            if (mounted) syncLibrarySnapshot();
        }

        boot().catch((err) => console.error('[app] startup failed:', err));

        return () => {
            mounted = false;
            unsubPlayer?.();
            unsubLib?.();
            unsubCmd?.();
        };
    }, [refreshLikedIds, refreshPinnedItems, refreshDbPlaylists, syncLibrarySnapshot]);

    const toggleMute = useCallback(() => {
        if (!player) return;
        if (player.volume > 0) {
            lastMutedVolumeRef.current = player.volume;
            player.setVolume(0);
        } else {
            player.setVolume(lastMutedVolumeRef.current || 0.85);
        }
    }, [player]);

    const toggleSidePanel = useCallback(
        (tab: PanelTab) => {
            if (sidePanelOpen && activePanelTab === tab) {
                setSidePanelOpen(false);
            } else {
                setActivePanelTab(tab);
                setSidePanelOpen(true);
            }
        },
        [sidePanelOpen, activePanelTab]
    );

    const openSidePanel = useCallback((tab: PanelTab) => {
        setActivePanelTab(tab);
        setSidePanelOpen(true);
    }, []);

    const closeSidePanel = useCallback(() => setSidePanelOpen(false), []);
    const openFullscreen = useCallback(() => setFullscreenOpen(true), []);
    const closeFullscreen = useCallback(() => setFullscreenOpen(false), []);

    // Global keyboard shortcuts
    useEffect(() => {
        const onKeyDown = (e: KeyboardEvent) => {
            const tag = document.activeElement?.tagName;
            const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

            if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
                e.preventDefault();
                document.getElementById('search-input')?.focus();
                return;
            }
            if (e.key === 'Escape') {
                setFullscreenOpen(false);
                setContextMenu(null);
                return;
            }
            if (typing || !player) return;

            switch (e.code) {
                case 'Space':
                    e.preventDefault();
                    player.togglePlay();
                    hapticLight();
                    break;
                case 'ArrowRight':
                    e.preventDefault();
                    if (e.shiftKey) player.next();
                    else player.seek((player.audio.currentTime || 0) + 5);
                    break;
                case 'ArrowLeft':
                    e.preventDefault();
                    if (e.shiftKey) player.prev();
                    else player.seek((player.audio.currentTime || 0) - 5);
                    break;
                case 'KeyM':
                    toggleMute();
                    break;
                case 'KeyL':
                    toggleSidePanel('lyrics');
                    break;
                case 'KeyQ':
                    toggleSidePanel('queue');
                    break;
                case 'KeyF':
                    setFullscreenOpen((prev) => !prev);
                    break;
            }
        };
        document.addEventListener('keydown', onKeyDown);
        return () => document.removeEventListener('keydown', onKeyDown);
    }, [player, toggleMute, toggleSidePanel]);

    const toggleSidebar = useCallback(() => {
        setSidebarCollapsed((prev) => {
            const next = !prev;
            sidebarSettings.setCollapsed(next);
            return next;
        });
    }, []);

    const toggleLikeTrack = useCallback(async (track: any) => {
        const liked = await db.toggleFavorite('track', track);
        setLikedIds((prev) => {
            const next = new Set(prev);
            if (liked) next.add(track.id);
            else next.delete(track.id);
            return next;
        });
    }, []);

    const promptAddFolder = useCallback(async () => {
        const added = await localLibrary.addFolders();
        if (added.length > 0) {
            showNotification(
                `Added ${added.length} folder${added.length === 1 ? '' : 's'} (${localLibrary.tracks.length} tracks)`
            );
            navigate('/folders');
        }
    }, [navigate]);

    const rescanAllFolders = useCallback(async () => {
        if (localLibrary.folders.length === 0) {
            showNotification('No folders added yet');
            return;
        }
        showNotification('Rescanning folders...');
        await localLibrary.rescanAll();
        showNotification(`Indexed ${localLibrary.tracks.length} tracks`);
    }, []);

    const openCreatePlaylistModal = useCallback((onCreated?: (pl: any) => void) => {
        createPlaylistCbRef.current = onCreated ?? null;
        setCreatePlaylistOpen(true);
    }, []);

    const closeCreatePlaylistModal = useCallback(() => {
        setCreatePlaylistOpen(false);
        createPlaylistCbRef.current = null;
    }, []);

    const openAddToPlaylistModal = useCallback((track: any) => setAddToPlaylistTrack(track), []);
    const closeAddToPlaylistModal = useCallback(() => setAddToPlaylistTrack(null), []);

    const showTrackContextMenu = useCallback((track: any, x: number, y: number, playlistId?: string) => {
        setContextMenu({ track, x, y, playlistId });
    }, []);
    const hideContextMenu = useCallback(() => setContextMenu(null), []);

    const handleBackupImport = useCallback(
        async (e: React.ChangeEvent<HTMLInputElement>) => {
            const file = e.target.files?.[0];
            if (!file) return;
            try {
                const data = JSON.parse(await file.text());
                await db.importData(data);
                await Promise.all([refreshLikedIds(), refreshPinnedItems(), refreshDbPlaylists()]);
                showNotification('Backup imported');
                setLibraryVersion((v) => v + 1);
            } catch (err: any) {
                showNotification(`Import failed: ${err?.message || err}`, 'error');
            }
            e.target.value = '';
        },
        [refreshLikedIds, refreshPinnedItems, refreshDbPlaylists]
    );

    const handleAutoEqImport = useCallback(async (e: React.ChangeEvent<HTMLInputElement>) => {
        const file = e.target.files?.[0];
        if (!file) return;
        try {
            const text = await file.text();
            const parsed = parseRawData(text);
            if (!parsed?.length) throw new Error('No measurement points found');
            const target = TARGETS.find((t: any) => t.id === 'harman_oe_2018')?.data || TARGETS[0]?.data || [];
            const bandCount = equalizerSettings.getBandCount();
            const bands = runAutoEqAlgorithm(parsed, target, bandCount);
            if (bands?.length) {
                audioContextManager.applyAutoEQBands(bands);
                showNotification(`Applied AutoEq profile from ${file.name}`);
                setSettingsVersion((v) => v + 1);
            }
        } catch (err: any) {
            showNotification(`AutoEq import failed: ${err?.message || err}`, 'error');
        }
        e.target.value = '';
    }, []);

    return (
        <AppContext.Provider
            value={{
                player,
                audioRef,
                waveformCanvasRef,
                backupInputRef,
                autoeqInputRef,
                route,
                navigate,
                searchQuery,
                setSearchQuery,
                currentTrack,
                isPlaying,
                currentTime,
                duration,
                queue,
                currentIndex,
                shuffle,
                repeatMode,
                volume,
                toggleMute,
                folders,
                tracks,
                albums,
                artists,
                folderPlaylists,
                dbPlaylists,
                isScanning,
                libraryVersion,
                likedIds,
                pinnedItems,
                refreshLikedIds,
                refreshPinnedItems,
                refreshDbPlaylists,
                toggleLikeTrack,
                promptAddFolder,
                rescanAllFolders,
                sidebarCollapsed,
                toggleSidebar,
                mobileMenuOpen,
                setMobileMenuOpen,
                sidePanelOpen,
                activePanelTab,
                toggleSidePanel,
                openSidePanel,
                closeSidePanel,
                fullscreenOpen,
                openFullscreen,
                closeFullscreen,
                createPlaylistOpen,
                openCreatePlaylistModal,
                closeCreatePlaylistModal,
                createPlaylistCallback: createPlaylistCbRef.current,
                addToPlaylistTrack,
                openAddToPlaylistModal,
                closeAddToPlaylistModal,
                contextMenu,
                showTrackContextMenu,
                hideContextMenu,
                settingsVersion,
                bumpSettingsVersion: () => setSettingsVersion((v) => v + 1),
                triggerImportBackup: () => backupInputRef.current?.click(),
                triggerImportAutoEq: () => autoeqInputRef.current?.click(),
                onPlaylistChanged,
                playlistVersion,
            }}
        >
            <audio ref={audioRef} id="audio-player" crossOrigin="anonymous" className="hidden" />
            <input
                ref={backupInputRef}
                type="file"
                accept="application/json,.json"
                className="hidden"
                onChange={handleBackupImport}
            />
            <input
                ref={autoeqInputRef}
                type="file"
                accept=".txt,.csv"
                className="hidden"
                onChange={handleAutoEqImport}
            />
            {children}
        </AppContext.Provider>
    );
}
