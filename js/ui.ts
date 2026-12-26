// js/ui.js - clean offline UI renderer for Musync
import { db } from './db.ts';
import { localLibrary } from './local-library.ts';
import { COVER_PLACEHOLDER } from './metadata.ts';
import { lyricsManager } from './lyrics.ts';
import { waveformGenerator } from './waveform.ts';
import { showNotification } from './notifications.ts';
import { navigate } from './router.ts';
import { Visualizer } from './visualizer.ts';
import { audioContextManager, getPresetsForBandCount } from './audio-context.ts';
import { parseRawData, TARGETS } from './autoeq-data.ts';
import { runAutoEqAlgorithm } from './autoeq-engine.ts';
import { getVibrantColorFromImage } from './vibrant-color.ts';
import {
    themeManager,
    fontSettings,
    dynamicColorSettings,
    disableBlurEffectsSettings,
    waveformSettings,
    replayGainSettings,
    monoAudioSettings,
    exponentialVolumeSettings,
    equalizerSettings,
    binauralDspSettings,
    visualizerSettings,
    sidebarSettings,
} from './storage.ts';
import {
    REPEAT_MODE,
    escapeHtml,
    formatTime,
    formatBytes,
    getTrackTitle,
    getTrackArtists,
    getAlbumCover,
    positionMenu,
    downloadJsonFile,
} from './utils.ts';
import {
    SVG_FOLDER,
    SVG_FOLDER_PLUS,
    SVG_HEART,
    SVG_HEART_FILLED,
    SVG_LIST_MUSIC,
    SVG_MENU,
    SVG_MUTE,
    SVG_PAUSE,
    SVG_PLAY,
    SVG_PLUS,
    SVG_REFRESH,
    SVG_REPEAT,
    SVG_REPEAT_ONE,
    SVG_TRASH,
    SVG_VOLUME,
    SVG_VOLUME_1,
} from './icons.ts';

export class UIRenderer {
    player: any;
    activePage: string;
    libraryTab: string;
    activePanelTab: string;
    likedIds: Set<string>;
    visualizer: any;
    _currentRouteParam: string | null;
    _lastMutedVolume: number;
    _detachSideLyrics: (() => void) | null;
    _detachFsLyrics: (() => void) | null;

    constructor(player: any) {
        this.player = player;
        this.activePage = 'folders';
        this.libraryTab = 'tracks';
        this.activePanelTab = 'queue';
        this.likedIds = new Set();
        this.visualizer = null;
        this._currentRouteParam = null;
        this._lastMutedVolume = 0.85;
        this._detachSideLyrics = null;
        this._detachFsLyrics = null;

        this._bindPlayerEvents();
        this._bindGlobalControls();
        this._bindLibraryEvents();
    }

    async init() {
        await this.refreshLikedIds();
        await this.renderPinnedItems();
        this._syncTransportState();
        this._syncVolumeUI();
        this._applySidebarCollapsed();
    }

    async refreshLikedIds() {
        const favs = await db.getFavorites('track');
        this.likedIds = new Set(favs.map((f) => f.id));
    }

    _applySidebarCollapsed() {
        const shell = document.getElementById('app-shell');
        shell?.classList.toggle('sidebar-collapsed', sidebarSettings.isCollapsed());
    }

    _setActiveNav(section: string) {
        document.querySelectorAll<HTMLElement>('.nav-link[data-nav]').forEach((link) => {
            link.classList.toggle('active', link.dataset.nav === `/${section}`);
        });
    }

    _showPage(pageId: string) {
        this.activePage = pageId;
        document.querySelectorAll('.page').forEach((p) => p.classList.remove('active'));
        document.getElementById(`page-${pageId}`)?.classList.add('active');
        document.getElementById('sidebar')?.classList.remove('open');
        document.getElementById('sidebar-backdrop')?.classList.remove('open');
        const mainView = document.getElementById('main-view');
        if (mainView) mainView.scrollTop = 0;
    }

    _bindPlayerEvents() {
        this.player.subscribe((event: string, payload: any) => {
            if (event === 'track') {
                this._updateNowPlaying(payload.track);
                this.renderQueue();
                this._highlightPlayingRows();
            } else if (event === 'state') {
                this._syncTransportState();
                this._highlightPlayingRows();
                if (this.visualizer) {
                    if (payload.playing) this.visualizer.start?.();
                    else this.visualizer.stop?.();
                }
            } else if (event === 'time') {
                this._updateProgressUI(payload.currentTime, payload.duration);
                lyricsManager.sync(payload.currentTime);
            } else if (event === 'meta') {
                this._updateProgressUI(this.player.audio.currentTime || 0, payload.duration);
            } else if (event === 'queue') {
                this.renderQueue();
            } else if (event === 'shuffle' || event === 'repeat') {
                this._syncTransportState();
            } else if (event === 'volume') {
                this._syncVolumeUI();
            }
        });
    }

    _bindLibraryEvents() {
        localLibrary.subscribe((reason) => {
            const statusEl = document.getElementById('sidebar-scan-status');
            if (statusEl) {
                if (localLibrary.isScanning) {
                    statusEl.hidden = false;
                    statusEl.textContent = `Scanning... ${localLibrary.tracks.length} tracks`;
                } else {
                    statusEl.hidden = localLibrary.tracks.length === 0;
                    statusEl.textContent = `${localLibrary.tracks.length} ${localLibrary.tracks.length === 1 ? 'track' : 'tracks'} · ${localLibrary.folders.length} ${localLibrary.folders.length === 1 ? 'folder' : 'folders'}`;
                }
            }

            if (
                reason === 'scan-start' ||
                reason === 'scan-progress' ||
                reason === 'scan-complete' ||
                reason === 'folders-changed' ||
                reason === 'playlists-changed'
            ) {
                this.refreshCurrentView();
            }
        });
    }

    refreshCurrentView() {
        switch (this.activePage) {
            case 'folders':
                this.renderFoldersPage();
                break;
            case 'local-folder':
                if (this._currentRouteParam) this.renderLocalFolderPage(this._currentRouteParam);
                break;
            case 'library':
                this.renderLibraryPage(this.libraryTab);
                break;
            case 'album':
                if (this._currentRouteParam) this.renderAlbumPage(this._currentRouteParam);
                break;
            case 'artist':
                if (this._currentRouteParam) this.renderArtistPage(this._currentRouteParam);
                break;
            case 'playlist':
                if (this._currentRouteParam) this.renderPlaylistPage(this._currentRouteParam);
                break;
            case 'search':
                this.renderSearchPage(this._currentRouteParam || '');
                break;
            default:
                break;
        }
    }

    _bindGlobalControls() {
        // Navigation links
        document.addEventListener('click', (e) => {
            const target = e.target as HTMLElement | null;
            const navLink = target?.closest<HTMLElement>('[data-nav]');
            if (navLink) {
                e.preventDefault();
                navigate(navLink.dataset.nav || '/folders');
                return;
            }
            if (!target?.closest('#context-menu')) {
                this.hideContextMenu();
            }
        });

        document.getElementById('nav-back-btn')?.addEventListener('click', () => window.history.back());
        document.getElementById('nav-forward-btn')?.addEventListener('click', () => window.history.forward());

        document.getElementById('sidebar-toggle')?.addEventListener('click', () => {
            sidebarSettings.setCollapsed(!sidebarSettings.isCollapsed());
            this._applySidebarCollapsed();
        });

        document.getElementById('mobile-menu-btn')?.addEventListener('click', () => {
            document.getElementById('sidebar')?.classList.toggle('open');
            document.getElementById('sidebar-backdrop')?.classList.toggle('open');
        });
        document.getElementById('sidebar-backdrop')?.addEventListener('click', () => {
            document.getElementById('sidebar')?.classList.remove('open');
            document.getElementById('sidebar-backdrop')?.classList.remove('open');
        });

        // Add folder triggers
        document.getElementById('sidebar-add-folder-btn')?.addEventListener('click', () => this.promptAddFolder());
        document.getElementById('header-rescan-btn')?.addEventListener('click', async () => {
            if (localLibrary.folders.length === 0) {
                showNotification('No folders added yet');
                return;
            }
            showNotification('Rescanning folders...');
            await localLibrary.rescanAll();
            showNotification(`Indexed ${localLibrary.tracks.length} tracks`);
        });

        // Search
        const searchInput = document.getElementById('search-input') as HTMLInputElement | null;
        const searchClear = document.getElementById('search-clear-btn') as HTMLButtonElement | null;
        searchInput?.addEventListener('input', () => {
            const val = searchInput.value.trim();
            if (searchClear) searchClear.hidden = !val;
            if (val) {
                if (this.activePage !== 'search') navigate(`/search/${encodeURIComponent(val)}`);
                else {
                    window.history.replaceState({}, '', `/search/${encodeURIComponent(val)}`);
                    this.renderSearchPage(val);
                }
            } else if (this.activePage === 'search') {
                navigate('/library');
            }
        });
        document.getElementById('search-form')?.addEventListener('submit', (e) => {
            e.preventDefault();
            const val = searchInput?.value.trim() || '';
            if (val) navigate(`/search/${encodeURIComponent(val)}`);
        });
        searchClear?.addEventListener('click', () => {
            if (searchInput) searchInput.value = '';
            searchClear.hidden = true;
            navigate('/library');
        });

        // Transport
        document.getElementById('btn-play')?.addEventListener('click', () => this.player.togglePlay());
        document.getElementById('fs-play')?.addEventListener('click', () => this.player.togglePlay());
        document.getElementById('btn-prev')?.addEventListener('click', () => this.player.prev());
        document.getElementById('fs-prev')?.addEventListener('click', () => this.player.prev());
        document.getElementById('btn-next')?.addEventListener('click', () => this.player.next());
        document.getElementById('fs-next')?.addEventListener('click', () => this.player.next());
        document.getElementById('btn-shuffle')?.addEventListener('click', () => this.player.toggleShuffle());
        document.getElementById('fs-shuffle')?.addEventListener('click', () => this.player.toggleShuffle());
        document.getElementById('btn-repeat')?.addEventListener('click', () => this.player.cycleRepeat());
        document.getElementById('fs-repeat')?.addEventListener('click', () => this.player.cycleRepeat());

        // Now playing actions
        document.getElementById('np-like-btn')?.addEventListener('click', async () => {
            if (!this.player.currentTrack) return;
            await this.toggleLikeTrack(this.player.currentTrack);
        });
        document.getElementById('np-add-playlist-btn')?.addEventListener('click', () => {
            if (!this.player.currentTrack) return;
            this.openAddToPlaylistModal(this.player.currentTrack);
        });
        document.getElementById('np-cover')?.addEventListener('click', () => this.openFullscreen());
        document.getElementById('btn-fullscreen')?.addEventListener('click', () => this.openFullscreen());
        document.getElementById('fs-close-btn')?.addEventListener('click', () => this.closeFullscreen());

        // Volume
        document.getElementById('volume-slider')?.addEventListener('input', (e) => {
            this.player.setVolume(parseFloat((e.target as HTMLInputElement).value));
        });
        document.getElementById('btn-mute')?.addEventListener('click', () => {
            if (this.player.volume > 0) {
                this._lastMutedVolume = this.player.volume;
                this.player.setVolume(0);
            } else {
                this.player.setVolume(this._lastMutedVolume || 0.85);
            }
        });

        // Progress seeking
        const bindSeek = (id: string) => {
            const el = document.getElementById(id);
            el?.addEventListener('click', (e) => {
                const rect = el.getBoundingClientRect();
                const ratio = (e.clientX - rect.left) / Math.max(1, rect.width);
                this.player.seekRatio(ratio);
            });
        };
        bindSeek('progress-track');
        bindSeek('fs-progress-track');

        // Side panel
        document.getElementById('btn-queue')?.addEventListener('click', () => this.toggleSidePanel('queue'));
        document.getElementById('btn-lyrics')?.addEventListener('click', () => this.toggleSidePanel('lyrics'));
        document.getElementById('side-panel-close')?.addEventListener('click', () => this.closeSidePanel());
        document.querySelectorAll<HTMLElement>('[data-panel-tab]').forEach((btn) => {
            btn.addEventListener('click', () => this.openSidePanel(btn.dataset.panelTab || 'queue'));
        });

        // Visualizer selector in fullscreen
        const vizSel = document.getElementById('fs-visualizer-select') as HTMLSelectElement | null;
        if (vizSel) {
            vizSel.value = visualizerSettings.getPreset();
            vizSel.addEventListener('change', () => {
                const val = vizSel.value;
                if (val === 'none') {
                    visualizerSettings.setEnabled(false);
                    this.visualizer?.stop?.();
                } else {
                    visualizerSettings.setEnabled(true);
                    visualizerSettings.setPreset(val);
                    this._startVisualizerIfNeeded();
                }
            });
        }

        // Backup & AutoEQ file inputs
        document.getElementById('import-backup-input')?.addEventListener('change', async (e) => {
            const input = e.target as HTMLInputElement;
            const file = input.files?.[0];
            if (!file) return;
            try {
                const data = JSON.parse(await file.text());
                await db.importData(data);
                await this.refreshLikedIds();
                await this.renderPinnedItems();
                showNotification('Backup imported');
                this.refreshCurrentView();
            } catch (err: any) {
                showNotification(`Import failed: ${err.message}`, 'error');
            }
            input.value = '';
        });

        document.getElementById('import-autoeq-input')?.addEventListener('change', async (e) => {
            const input = e.target as HTMLInputElement;
            const file = input.files?.[0];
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
                    if (this.activePage === 'settings') this.renderSettingsPage();
                }
            } catch (err: any) {
                showNotification(`AutoEq import failed: ${err.message}`, 'error');
            }
            input.value = '';
        });
    }

    async promptAddFolder() {
        const added = await localLibrary.addFolders();
        if (added.length > 0) {
            showNotification(
                `Added ${added.length} folder${added.length === 1 ? '' : 's'} (${localLibrary.tracks.length} tracks)`
            );
            navigate('/folders');
        }
    }

    async toggleLikeTrack(track: any) {
        const liked = await db.toggleFavorite('track', track);
        if (liked) this.likedIds.add(track.id);
        else this.likedIds.delete(track.id);
        this._syncNowPlayingLike();
        document.querySelectorAll(`[data-like-track="${CSS.escape(track.id)}"]`).forEach((btn) => {
            btn.classList.toggle('liked', liked);
            btn.innerHTML = liked ? SVG_HEART_FILLED(16) : SVG_HEART(16);
        });
        if (this.activePage === 'library' && this.libraryTab === 'liked') {
            this.renderLibraryPage('liked');
        }
    }

    _updateNowPlaying(track: any) {
        const coverEl = document.getElementById('np-cover') as HTMLImageElement | null;
        const titleEl = document.getElementById('np-title');
        const artistEl = document.getElementById('np-artist');
        const likeBtn = document.getElementById('np-like-btn') as HTMLButtonElement | null;
        const addBtn = document.getElementById('np-add-playlist-btn') as HTMLButtonElement | null;

        const fsCover = document.getElementById('fs-cover') as HTMLImageElement | null;
        const fsTitle = document.getElementById('fs-title');
        const fsArtist = document.getElementById('fs-artist');
        const fsAlbum = document.getElementById('fs-album');

        if (!track) {
            if (coverEl) coverEl.src = COVER_PLACEHOLDER;
            if (titleEl) titleEl.textContent = 'No track selected';
            if (artistEl) artistEl.textContent = 'Add a folder to begin';
            if (likeBtn) likeBtn.disabled = true;
            if (addBtn) addBtn.disabled = true;
            if (fsCover) fsCover.src = COVER_PLACEHOLDER;
            if (fsTitle) fsTitle.textContent = 'No track playing';
            if (fsArtist) fsArtist.textContent = '';
            if (fsAlbum) fsAlbum.textContent = '';
            waveformGenerator.clear();
            waveformGenerator.draw(document.getElementById('waveform-canvas') as HTMLCanvasElement | null, 0);
            lyricsManager.loadForTrack(null);
            return;
        }

        const cover = getAlbumCover(track);
        if (coverEl) {
            coverEl.src = cover;
            coverEl.onload = () => {
                if (dynamicColorSettings.isEnabled() && cover !== COVER_PLACEHOLDER) {
                    try {
                        const color = getVibrantColorFromImage(coverEl);
                        if (color) document.documentElement.style.setProperty('--primary', color);
                    } catch {
                        // ignore
                    }
                }
            };
        }
        if (titleEl) titleEl.textContent = getTrackTitle(track);
        if (artistEl) artistEl.textContent = getTrackArtists(track);
        if (likeBtn) likeBtn.disabled = false;
        if (addBtn) addBtn.disabled = false;
        this._syncNowPlayingLike();

        if (fsCover) fsCover.src = cover;
        if (fsTitle) fsTitle.textContent = getTrackTitle(track);
        if (fsArtist) fsArtist.textContent = getTrackArtists(track);
        if (fsAlbum) fsAlbum.textContent = track.album?.title || '';

        lyricsManager.loadForTrack(track);

        if (waveformSettings.isEnabled() && track.filePath) {
            waveformGenerator.loadFromFile(track).then(() => {
                const pct = this.player.duration > 0 ? this.player.audio.currentTime / this.player.duration : 0;
                waveformGenerator.draw(document.getElementById('waveform-canvas') as HTMLCanvasElement | null, pct);
            });
        } else {
            waveformGenerator.clear();
            waveformGenerator.draw(document.getElementById('waveform-canvas') as HTMLCanvasElement | null, 0);
        }
    }

    _syncNowPlayingLike() {
        const likeBtn = document.getElementById('np-like-btn');
        if (!likeBtn || !this.player.currentTrack) return;
        const liked = this.likedIds.has(this.player.currentTrack.id);
        likeBtn.classList.toggle('liked', liked);
        likeBtn.innerHTML = liked ? SVG_HEART_FILLED(18) : SVG_HEART(18);
    }

    _syncTransportState() {
        const playing = this.player.isPlaying;
        const playBtn = document.getElementById('btn-play');
        const fsPlay = document.getElementById('fs-play');
        if (playBtn) playBtn.innerHTML = playing ? SVG_PAUSE(19) : SVG_PLAY(19);
        if (fsPlay) fsPlay.innerHTML = playing ? SVG_PAUSE(28) : SVG_PLAY(28);

        document.getElementById('btn-shuffle')?.classList.toggle('active', this.player.shuffle);
        document.getElementById('fs-shuffle')?.classList.toggle('active', this.player.shuffle);

        const repeat = this.player.repeatMode;
        const repIcon = repeat === REPEAT_MODE.ONE ? SVG_REPEAT_ONE(17) : SVG_REPEAT(17);
        const repBtn = document.getElementById('btn-repeat');
        const fsRep = document.getElementById('fs-repeat');
        if (repBtn) {
            repBtn.classList.toggle('active', repeat !== REPEAT_MODE.OFF);
            repBtn.innerHTML = repIcon;
        }
        if (fsRep) {
            fsRep.classList.toggle('active', repeat !== REPEAT_MODE.OFF);
            fsRep.innerHTML = repeat === REPEAT_MODE.ONE ? SVG_REPEAT_ONE(20) : SVG_REPEAT(20);
        }
    }

    _syncVolumeUI() {
        const v = this.player.volume;
        const slider = document.getElementById('volume-slider') as HTMLInputElement | null;
        if (slider) slider.value = String(v);
        const muteBtn = document.getElementById('btn-mute');
        if (muteBtn) {
            muteBtn.innerHTML = v === 0 ? SVG_MUTE(18) : v < 0.5 ? SVG_VOLUME_1(18) : SVG_VOLUME(18);
        }
    }

    _updateProgressUI(currentTime: number, duration: number) {
        const ratio = duration > 0 ? Math.max(0, Math.min(1, currentTime / duration)) : 0;
        const pct = `${ratio * 100}%`;
        const fill = document.getElementById('progress-fill');
        const fsFill = document.getElementById('fs-progress-fill');
        if (fill) fill.style.width = pct;
        if (fsFill) fsFill.style.width = pct;

        const cur = formatTime(currentTime);
        const dur = formatTime(duration);
        const curEl = document.getElementById('time-current');
        const durEl = document.getElementById('time-duration');
        const fsCurEl = document.getElementById('fs-time-current');
        const fsDurEl = document.getElementById('fs-time-duration');
        if (curEl) curEl.textContent = cur;
        if (durEl) durEl.textContent = dur;
        if (fsCurEl) fsCurEl.textContent = cur;
        if (fsDurEl) fsDurEl.textContent = dur;

        if (waveformSettings.isEnabled()) {
            waveformGenerator.draw(document.getElementById('waveform-canvas') as HTMLCanvasElement | null, ratio);
        }
    }

    _highlightPlayingRows() {
        const id = this.player.currentTrack?.id;
        document.querySelectorAll<HTMLElement>('.track-row[data-track-id]').forEach((row) => {
            row.classList.toggle('playing', row.dataset.trackId === id);
        });
    }

    // --- Side Panel ---
    toggleSidePanel(tab: string) {
        const panel = document.getElementById('side-panel');
        if (!panel) return;
        if (!panel.hidden && this.activePanelTab === tab) {
            this.closeSidePanel();
            return;
        }
        this.openSidePanel(tab);
    }

    openSidePanel(tab: string) {
        const panel = document.getElementById('side-panel');
        if (!panel) return;
        panel.hidden = false;
        this.activePanelTab = tab;

        document.querySelectorAll<HTMLElement>('[data-panel-tab]').forEach((btn) => {
            btn.classList.toggle('active', btn.dataset.panelTab === tab);
        });

        const queueEl = document.getElementById('side-panel-queue');
        const lyricsEl = document.getElementById('side-panel-lyrics');
        if (queueEl) queueEl.hidden = tab !== 'queue';
        if (lyricsEl) lyricsEl.hidden = tab !== 'lyrics';

        if (tab === 'queue') {
            this.renderQueue();
        } else if (lyricsEl) {
            if (!this._detachSideLyrics) {
                this._detachSideLyrics = lyricsManager.attachContainer(lyricsEl, (t) => this.player.seek(t));
            }
            lyricsManager.renderAll();
        }
    }

    closeSidePanel() {
        const panel = document.getElementById('side-panel');
        if (panel) panel.hidden = true;
    }

    renderQueue() {
        const el = document.getElementById('side-panel-queue');
        if (!el) return;
        if (this.player.queue.length === 0) {
            el.innerHTML = '<div class="lyrics-empty">Queue is empty</div>';
            return;
        }
        el.innerHTML = `
            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
                <span style="font-size:12px;color:var(--muted);">${this.player.queue.length} tracks</span>
                <button class="btn btn-secondary btn-sm" id="clear-queue-btn" type="button">Clear</button>
            </div>
            ${this.player.queue
                .map(
                    (t: any, idx: number) => `
                <div class="queue-item${idx === this.player.currentIndex ? ' active' : ''}" data-q-index="${idx}">
                    <img src="${escapeHtml(getAlbumCover(t))}" alt="" loading="lazy" />
                    <div class="queue-item-meta">
                        <div class="track-title">${escapeHtml(getTrackTitle(t))}</div>
                        <div class="track-artist">${escapeHtml(getTrackArtists(t))}</div>
                    </div>
                    <button class="icon-btn" type="button" data-q-remove="${idx}" title="Remove">${SVG_TRASH(14)}</button>
                </div>`
                )
                .join('')}
        `;

        el.querySelector('#clear-queue-btn')?.addEventListener('click', () => this.player.clearQueue());
        el.querySelectorAll<HTMLElement>('[data-q-index]').forEach((row) => {
            row.addEventListener('click', (e) => {
                if ((e.target as HTMLElement | null)?.closest('[data-q-remove]')) return;
                this.player.playIndex(parseInt(row.dataset.qIndex || '0', 10));
            });
        });
        el.querySelectorAll<HTMLElement>('[data-q-remove]').forEach((btn) => {
            btn.addEventListener('click', (e) => {
                e.stopPropagation();
                this.player.removeFromQueue(parseInt(btn.dataset.qRemove || '0', 10));
            });
        });
    }

    // --- Fullscreen & Visualizer ---
    openFullscreen() {
        const overlay = document.getElementById('fullscreen-overlay');
        if (!overlay) return;
        overlay.hidden = false;
        const fsLyrics = document.getElementById('fs-lyrics');
        if (fsLyrics && !this._detachFsLyrics) {
            this._detachFsLyrics = lyricsManager.attachContainer(fsLyrics, (t) => this.player.seek(t));
        }
        lyricsManager.renderAll();
        this._startVisualizerIfNeeded();
    }

    closeFullscreen() {
        const overlay = document.getElementById('fullscreen-overlay');
        if (overlay) overlay.hidden = true;
        this.visualizer?.stop?.();
    }

    async _startVisualizerIfNeeded() {
        const overlay = document.getElementById('fullscreen-overlay');
        const canvas = document.getElementById('visualizer-canvas') as HTMLCanvasElement | null;
        if (!overlay || overlay.hidden || !canvas) return;
        if (!visualizerSettings.isEnabled()) {
            this.visualizer?.stop?.();
            return;
        }
        try {
            if (!this.visualizer) {
                this.visualizer = new Visualizer(canvas, this.player.audio);
                await this.visualizer.initPresets();
            }
            const preset = visualizerSettings.getPreset();
            if (typeof this.visualizer.setPreset === 'function') this.visualizer.setPreset(preset);
            if (this.player.isPlaying) this.visualizer.start?.();
        } catch (err) {
            console.warn('[ui] Visualizer init skipped:', err);
        }
    }

    // --- Pinned Sidebar ---
    async renderPinnedItems() {
        const section = document.getElementById('sidebar-pinned-section');
        const list = document.getElementById('sidebar-pinned-list');
        if (!section || !list) return;
        const items = await db.getPinnedItems();
        section.hidden = items.length === 0;
        list.innerHTML = items
            .map(
                (item) =>
                    `<a href="${escapeHtml(item.href)}" class="nav-link" data-nav="${escapeHtml(item.href)}">${SVG_LIST_MUSIC(16)}<span>${escapeHtml(item.title)}</span></a>`
            )
            .join('');
    }

    // --- Track List Helper ---
    _renderTrackList(
        container: HTMLElement | null,
        tracks: any[],
        opts: { emptyText?: string; playlistId?: string } = {}
    ) {
        if (!container) return;
        if (!tracks || tracks.length === 0) {
            container.innerHTML = `<div class="empty-state"><p>${escapeHtml(opts.emptyText || 'No tracks here yet.')}</p></div>`;
            return;
        }

        const currentId = this.player.currentTrack?.id;
        container.innerHTML = `<div class="track-list">${tracks
            .map((t: any, i: number) => {
                const liked = this.likedIds.has(t.id);
                return `
                <div class="track-row${t.id === currentId ? ' playing' : ''}" data-track-id="${escapeHtml(t.id)}" data-idx="${i}">
                    <div class="track-num">${t.trackNumber || i + 1}</div>
                    <img class="track-cover" src="${escapeHtml(getAlbumCover(t))}" alt="" loading="lazy" />
                    <div class="track-main">
                        <div class="track-title">${escapeHtml(getTrackTitle(t))}</div>
                        <div class="track-artist">${escapeHtml(getTrackArtists(t))}</div>
                    </div>
                    <div class="track-album">${escapeHtml(t.album?.title || '')}</div>
                    <div class="track-duration">${formatTime(t.duration)}</div>
                    <div class="track-actions">
                        <button class="icon-btn${liked ? ' liked' : ''}" type="button" data-like-track="${escapeHtml(t.id)}" title="Like">
                            ${liked ? SVG_HEART_FILLED(16) : SVG_HEART(16)}
                        </button>
                        <button class="icon-btn" type="button" data-menu-idx="${i}" title="More">${SVG_MENU(16)}</button>
                    </div>
                </div>`;
            })
            .join('')}</div>`;

        container.querySelectorAll<HTMLElement>('.track-row').forEach((row) => {
            const idx = parseInt(row.dataset.idx || '0', 10);
            const track = tracks[idx];
            row.addEventListener('click', (e) => {
                const target = e.target as HTMLElement | null;
                if (target?.closest('[data-like-track]') || target?.closest('[data-menu-idx]')) return;
                this.player.setQueue(tracks, idx);
                this.player.playCurrent();
            });
            row.addEventListener('contextmenu', (e) => {
                e.preventDefault();
                this.showTrackContextMenu(track, e.clientX, e.clientY, opts);
            });
        });

        container.querySelectorAll<HTMLElement>('[data-like-track]').forEach((btn) => {
            btn.addEventListener('click', (e) => {
                e.stopPropagation();
                const id = btn.dataset.likeTrack;
                const track = tracks.find((t: any) => t.id === id);
                if (track) this.toggleLikeTrack(track);
            });
        });

        container.querySelectorAll<HTMLElement>('[data-menu-idx]').forEach((btn) => {
            btn.addEventListener('click', (e) => {
                e.stopPropagation();
                const rect = btn.getBoundingClientRect();
                const track = tracks[parseInt(btn.dataset.menuIdx || '0', 10)];
                this.showTrackContextMenu(track, rect.left, rect.bottom + 4, opts);
            });
        });
    }

    showTrackContextMenu(track: any, x: number, y: number, opts: { playlistId?: string } = {}) {
        const menu = document.getElementById('context-menu');
        if (!menu || !track) return;
        const liked = this.likedIds.has(track.id);
        const items: Array<{ label: string; danger?: boolean; action: () => void | Promise<void> }> = [
            {
                label: 'Play now',
                action: () => {
                    this.player.setQueue([track], 0);
                    this.player.playCurrent();
                },
            },
            {
                label: 'Play next',
                action: () => {
                    this.player.enqueue(track, true);
                    showNotification('Added to play next');
                },
            },
            {
                label: 'Add to queue',
                action: () => {
                    this.player.enqueue(track, false);
                    showNotification('Added to queue');
                },
            },
            { label: liked ? 'Remove like' : 'Like track', action: () => this.toggleLikeTrack(track) },
            { label: 'Add to playlist…', action: () => this.openAddToPlaylistModal(track) },
        ];
        if (track.album?.id) {
            items.push({
                label: 'Go to album',
                action: () => navigate(`/album/${encodeURIComponent(track.album.id)}`),
            });
        }
        if (track.artist?.name) {
            items.push({
                label: 'Go to artist',
                action: () => navigate(`/artist/${encodeURIComponent(`artist:${track.artist.name.toLowerCase()}`)}`),
            });
        }
        if (opts.playlistId) {
            const playlistId = opts.playlistId;
            items.push({
                label: 'Remove from playlist',
                danger: true,
                action: async () => {
                    if (localLibrary.getFolderPlaylist(playlistId)) {
                        await localLibrary.removeTrackFromFolderPlaylist(playlistId, track.id);
                    } else {
                        await db.removeTrackFromPlaylist(playlistId, track.id);
                    }
                    showNotification('Removed from playlist');
                    this.renderPlaylistPage(playlistId);
                },
            });
        }

        menu.innerHTML = items
            .map(
                (it, i) =>
                    `<button type="button" class="${it.danger ? 'danger' : ''}" data-cm="${i}">${escapeHtml(it.label)}</button>`
            )
            .join('');
        menu.querySelectorAll<HTMLElement>('[data-cm]').forEach((btn) => {
            btn.addEventListener('click', () => {
                this.hideContextMenu();
                items[parseInt(btn.dataset.cm || '0', 10)].action();
            });
        });
        positionMenu(menu, x, y);
    }

    hideContextMenu() {
        const menu = document.getElementById('context-menu');
        if (menu) menu.style.display = 'none';
    }

    // --- Modals ---
    _openModal(html: string, onMount?: (root: HTMLElement, close: () => void) => void) {
        const root = document.getElementById('modal-root');
        if (!root) return () => {};
        root.innerHTML = `<div class="modal-backdrop"><div class="modal-box">${html}</div></div>`;
        const close = () => {
            root.innerHTML = '';
        };
        root.querySelector('.modal-backdrop')?.addEventListener('click', (e) => {
            if ((e.target as HTMLElement | null)?.classList.contains('modal-backdrop')) close();
        });
        onMount?.(root, close);
        return close;
    }

    openCreatePlaylistModal(onCreated?: (pl: any) => void) {
        const folderOpts = localLibrary.folders
            .map((f: any) => `<option value="${escapeHtml(f.id)}">Folder: ${escapeHtml(f.name)} (.m3u8)</option>`)
            .join('');
        this._openModal(
            `<h3>New Playlist</h3>
             <input type="text" id="pl-name-input" placeholder="Playlist name" maxlength="100" />
             <textarea id="pl-desc-input" placeholder="Description (optional, app-only playlists)"></textarea>
             <label style="display:flex;flex-direction:column;gap:4px;font-size:12px;color:var(--muted);">
                Save location
                <select id="pl-location-select" style="background:var(--card);border:1px solid var(--border);border-radius:var(--radius-sm);padding:8px 10px;color:var(--fg);font-size:13px;">
                    ${folderOpts}
                    <option value="">App database only</option>
                </select>
             </label>
             <div class="modal-actions">
                <button class="btn btn-secondary" type="button" data-close>Cancel</button>
                <button class="btn btn-primary" type="button" data-save>Create</button>
             </div>`,
            (root, close) => {
                const input = root.querySelector<HTMLInputElement>('#pl-name-input');
                input?.focus();
                root.querySelector('[data-close]')?.addEventListener('click', close);
                root.querySelector('[data-save]')?.addEventListener('click', async () => {
                    const name = input?.value.trim();
                    if (!name) return;
                    const desc = root.querySelector<HTMLTextAreaElement>('#pl-desc-input')?.value.trim() || '';
                    const folderId = root.querySelector<HTMLSelectElement>('#pl-location-select')?.value || '';
                    try {
                        const pl = folderId
                            ? await localLibrary.createFolderPlaylist(folderId, name)
                            : await db.createPlaylist(name, desc);
                        showNotification(folderId ? `Saved "${pl.name}.m3u8"` : `Created "${pl.name}"`);
                        close();
                        onCreated?.(pl);
                    } catch (err: any) {
                        showNotification(`Could not create playlist: ${err?.message || err}`, 'error');
                    }
                });
            }
        );
    }

    async openAddToPlaylistModal(track: any) {
        const dbPlaylists = await db.getPlaylists();
        const filePlaylists = localLibrary.folderPlaylists;
        const playlists = [...filePlaylists, ...dbPlaylists];
        this._openModal(
            `<h3>Add to Playlist</h3>
             <div style="display:flex;flex-direction:column;gap:6px;max-height:260px;overflow-y:auto;">
                ${
                    playlists.length === 0
                        ? '<p style="color:var(--muted);margin:0;">No playlists yet.</p>'
                        : playlists
                              .map(
                                  (pl: any) =>
                                      `<button class="btn btn-secondary" style="justify-content:space-between;" type="button" data-pick-pl="${escapeHtml(pl.id)}" data-is-file="${pl.isFilePlaylist ? '1' : '0'}">
                                          <span style="display:flex;align-items:center;gap:8px;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${SVG_LIST_MUSIC(16)}<span>${escapeHtml(pl.name)}</span></span>
                                          ${pl.isFilePlaylist ? `<span class="badge">.m3u8</span>` : ''}
                                      </button>`
                              )
                              .join('')
                }
             </div>
             <div class="modal-actions">
                <button class="btn btn-secondary" type="button" data-new>New Playlist</button>
                <button class="btn btn-secondary" type="button" data-close>Close</button>
             </div>`,
            (root, close) => {
                root.querySelector('[data-close]')?.addEventListener('click', close);
                root.querySelector('[data-new]')?.addEventListener('click', () => {
                    close();
                    this.openCreatePlaylistModal(async (pl: any) => {
                        if (pl.isFilePlaylist) {
                            await localLibrary.addTrackToFolderPlaylist(pl.id, track);
                        } else {
                            await db.addTrackToPlaylist(pl.id, track);
                        }
                        showNotification(`Added to "${pl.name}"`);
                    });
                });
                root.querySelectorAll<HTMLElement>('[data-pick-pl]').forEach((btn) => {
                    btn.addEventListener('click', async () => {
                        const plId = btn.dataset.pickPl || '';
                        if (btn.dataset.isFile === '1') {
                            await localLibrary.addTrackToFolderPlaylist(plId, track);
                        } else {
                            await db.addTrackToPlaylist(plId, track);
                        }
                        showNotification('Added to playlist');
                        close();
                    });
                });
            }
        );
    }

    // --- Pages ---
    async renderFoldersPage() {
        this._showPage('folders');
        this._setActiveNav('folders');
        const el = document.getElementById('page-folders');
        if (!el) return;

        const folders = localLibrary.folders;
        const totalTracks = localLibrary.tracks.length;
        const totalSize = formatBytes(localLibrary.getTotalSizeBytes());

        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">Local Folders</h1>
                    <p class="page-subtitle">
                        ${folders.length} ${folders.length === 1 ? 'folder' : 'folders'} · ${totalTracks} tracks${totalTracks ? ` · ${totalSize}` : ''} · Desktop offline
                    </p>
                </div>
                <div style="display:flex;gap:8px;flex-wrap:wrap;">
                    <button class="btn btn-primary" id="page-add-folder-btn" type="button">
                        ${SVG_FOLDER_PLUS(18)}<span>Add Folder</span>
                    </button>
                    ${
                        folders.length > 0
                            ? `<button class="btn btn-secondary" id="page-rescan-all-btn" type="button">${SVG_REFRESH(16)}<span>Rescan All</span></button>`
                            : ''
                    }
                </div>
            </div>
            ${
                folders.length === 0
                    ? `<div class="empty-state">
                         ${SVG_FOLDER(42)}
                         <h3>No music folders added yet</h3>
                         <p>Choose one or more folders on your computer containing FLAC, MP3, M4A, WAV, OGG, AAC, or Opus files. Everything stays local — zero uploads, zero internet required.</p>
                         <div class="empty-actions">
                            <button class="btn btn-primary" id="empty-add-folder-btn" type="button">${SVG_FOLDER_PLUS(18)}<span>Choose Music Folder</span></button>
                         </div>
                       </div>`
                    : `<div class="folder-grid">${folders
                          .map(
                              (f) => `
                        <div class="folder-card" data-folder-id="${escapeHtml(f.id)}">
                            <div class="folder-card-top" data-open-folder="${escapeHtml(f.id)}">
                                <div class="folder-icon-box">${SVG_FOLDER(22)}</div>
                                <div class="folder-card-meta">
                                    <div class="folder-card-name">${escapeHtml(f.name)}</div>
                                    <div class="folder-card-info">${f.scanning ? 'Scanning…' : `${f.trackCount} tracks`}</div>
                                    <div class="folder-card-info" title="${escapeHtml(f.path)}">${escapeHtml(f.path)}</div>
                                </div>
                            </div>
                            <div class="folder-card-actions">
                                <button class="btn btn-secondary btn-sm" type="button" data-open-folder="${escapeHtml(f.id)}">Open</button>
                                <button class="btn btn-secondary btn-sm" type="button" data-rescan-folder="${escapeHtml(f.id)}">${SVG_REFRESH(14)}<span>Rescan</span></button>
                                <button class="btn btn-danger btn-sm" type="button" data-remove-folder="${escapeHtml(f.id)}" style="margin-left:auto;">${SVG_TRASH(14)}<span>Remove</span></button>
                            </div>
                        </div>`
                          )
                          .join('')}</div>`
            }
        `;

        el.querySelector('#page-add-folder-btn')?.addEventListener('click', () => this.promptAddFolder());
        el.querySelector('#empty-add-folder-btn')?.addEventListener('click', () => this.promptAddFolder());
        el.querySelector('#page-rescan-all-btn')?.addEventListener('click', () => localLibrary.rescanAll());

        el.querySelectorAll<HTMLElement>('[data-open-folder]').forEach((btn) => {
            btn.addEventListener('click', () =>
                navigate(`/folder/${encodeURIComponent(btn.dataset.openFolder || '')}`)
            );
        });
        el.querySelectorAll<HTMLElement>('[data-rescan-folder]').forEach((btn) => {
            btn.addEventListener('click', () => localLibrary.scanFolder(btn.dataset.rescanFolder || ''));
        });
        el.querySelectorAll<HTMLElement>('[data-remove-folder]').forEach((btn) => {
            btn.addEventListener('click', async () => {
                await localLibrary.removeFolder(btn.dataset.removeFolder || '');
                showNotification('Folder removed');
            });
        });
    }

    async renderLocalFolderPage(folderId: string) {
        this._currentRouteParam = folderId;
        this._showPage('local-folder');
        this._setActiveNav('folders');
        const el = document.getElementById('page-local-folder');
        if (!el) return;

        const folder = localLibrary.folders.find((f) => f.id === folderId);
        if (!folder) {
            el.innerHTML = `<div class="empty-state"><h3>Folder not found</h3><button class="btn btn-secondary" type="button" data-nav="/folders">Back to Folders</button></div>`;
            return;
        }

        const tracks = localLibrary.getTracksByFolder(folderId);
        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">${escapeHtml(folder.name)}</h1>
                    <p class="page-subtitle">${tracks.length} tracks</p>
                </div>
                <div style="display:flex;gap:8px;">
                    ${tracks.length ? `<button class="btn btn-primary" id="folder-play-btn" type="button">${SVG_PLAY(16)}<span>Play All</span></button>` : ''}
                    <button class="btn btn-secondary" id="folder-rescan-btn" type="button">${SVG_REFRESH(16)}<span>Rescan</span></button>
                </div>
            </div>
            <div id="local-folder-tracks"></div>
        `;
        el.querySelector('#folder-play-btn')?.addEventListener('click', () => {
            this.player.setQueue(tracks, 0);
            this.player.playCurrent();
        });
        el.querySelector('#folder-rescan-btn')?.addEventListener('click', () => localLibrary.scanFolder(folderId));
        this._renderTrackList(el.querySelector('#local-folder-tracks'), tracks, {
            emptyText: 'No supported audio files found in this folder.',
        });
    }

    async renderLibraryPage(tab = this.libraryTab) {
        this.libraryTab = tab || 'tracks';
        this._showPage('library');
        this._setActiveNav(this.libraryTab === 'playlists' ? 'playlists' : 'library');
        const el = document.getElementById('page-library');
        if (!el) return;

        const tabs = [
            { id: 'tracks', label: `Tracks (${localLibrary.tracks.length})` },
            { id: 'albums', label: `Albums (${localLibrary.albums.length})` },
            { id: 'artists', label: `Artists (${localLibrary.artists.length})` },
            { id: 'liked', label: `Liked (${this.likedIds.size})` },
            { id: 'playlists', label: 'Playlists' },
        ];

        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">${this.libraryTab === 'playlists' ? 'Playlists' : 'Library'}</h1>
                    <p class="page-subtitle">Indexed from your local folders</p>
                </div>
                <div style="display:flex;gap:8px;">
                    ${
                        this.libraryTab === 'playlists'
                            ? `<button class="btn btn-primary" id="new-playlist-btn" type="button">${SVG_PLUS(16)}<span>New Playlist</span></button>`
                            : localLibrary.tracks.length
                              ? `<button class="btn btn-primary" id="lib-play-all-btn" type="button">${SVG_PLAY(16)}<span>Play All</span></button>`
                              : `<button class="btn btn-primary" id="lib-add-folder-btn" type="button">${SVG_FOLDER_PLUS(16)}<span>Add Folder</span></button>`
                    }
                </div>
            </div>
            <div class="tabs">
                ${tabs.map((t) => `<button class="tab-btn${t.id === this.libraryTab ? ' active' : ''}" type="button" data-lib-tab="${t.id}">${escapeHtml(t.label)}</button>`).join('')}
            </div>
            <div id="library-body"></div>
        `;

        el.querySelectorAll<HTMLElement>('[data-lib-tab]').forEach((btn) => {
            btn.addEventListener('click', () => this.renderLibraryPage(btn.dataset.libTab));
        });
        el.querySelector('#lib-add-folder-btn')?.addEventListener('click', () => this.promptAddFolder());
        el.querySelector('#new-playlist-btn')?.addEventListener('click', () =>
            this.openCreatePlaylistModal(() => this.renderLibraryPage('playlists'))
        );

        const body = el.querySelector<HTMLElement>('#library-body');
        if (!body) return;
        if (this.libraryTab === 'tracks') {
            el.querySelector('#lib-play-all-btn')?.addEventListener('click', () => {
                this.player.setQueue(localLibrary.tracks, 0);
                this.player.playCurrent();
            });
            this._renderTrackList(body, localLibrary.tracks, {
                emptyText: 'Add a local folder to browse your tracks.',
            });
        } else if (this.libraryTab === 'albums') {
            this._renderAlbumGrid(body, localLibrary.albums);
        } else if (this.libraryTab === 'artists') {
            this._renderArtistGrid(body, localLibrary.artists);
        } else if (this.libraryTab === 'liked') {
            const favs = await db.getFavorites('track');
            const hydrated = localLibrary.hydrateTracks(favs);
            el.querySelector('#lib-play-all-btn')?.addEventListener('click', () => {
                this.player.setQueue(hydrated, 0);
                this.player.playCurrent();
            });
            this._renderTrackList(body, hydrated, { emptyText: 'Tracks you like will appear here.' });
        } else if (this.libraryTab === 'playlists') {
            const dbPlaylists = await db.getPlaylists();
            const playlists = [...localLibrary.folderPlaylists, ...dbPlaylists];
            if (playlists.length === 0) {
                body.innerHTML = `<div class="empty-state">${SVG_LIST_MUSIC(36)}<h3>No playlists yet</h3><p>Create a playlist saved as a portable .m3u8 file inside any music folder, or stored in the app.</p></div>`;
            } else {
                body.innerHTML = `<div class="card-grid">${playlists
                    .map(
                        (pl) => `
                        <div class="card" data-open-pl="${escapeHtml(pl.id)}">
                            <div class="card-img-wrap" style="display:flex;align-items:center;justify-content:center;color:var(--muted);">
                                ${SVG_LIST_MUSIC(42)}
                            </div>
                            <h3 class="card-title">${escapeHtml(pl.name)}</h3>
                            <p class="card-subtitle">${pl.tracks.length} tracks${pl.isFilePlaylist ? ` · ${escapeHtml(pl.folderName)} (.m3u8)` : ''}</p>
                        </div>`
                    )
                    .join('')}</div>`;
                body.querySelectorAll<HTMLElement>('[data-open-pl]').forEach((card) => {
                    card.addEventListener('click', () =>
                        navigate(`/playlist/${encodeURIComponent(card.dataset.openPl || '')}`)
                    );
                });
            }
        }
    }

    _renderAlbumGrid(container: HTMLElement | null, albums: any[]) {
        if (!container) return;
        if (!albums || albums.length === 0) {
            container.innerHTML = '<div class="empty-state"><p>No albums found yet.</p></div>';
            return;
        }
        container.innerHTML = `<div class="card-grid">${albums
            .map(
                (a) => `
                <div class="card" data-open-album="${escapeHtml(a.id)}">
                    <div class="card-img-wrap">
                        <img class="card-img" src="${escapeHtml(a.cover || COVER_PLACEHOLDER)}" alt="" loading="lazy" />
                    </div>
                    <h3 class="card-title">${escapeHtml(a.title)}</h3>
                    <p class="card-subtitle">${escapeHtml(a.artist?.name || '')}</p>
                </div>`
            )
            .join('')}</div>`;
        container.querySelectorAll<HTMLElement>('[data-open-album]').forEach((card) => {
            card.addEventListener('click', () =>
                navigate(`/album/${encodeURIComponent(card.dataset.openAlbum || '')}`)
            );
        });
    }

    _renderArtistGrid(container: HTMLElement | null, artists: any[]) {
        if (!container) return;
        if (!artists || artists.length === 0) {
            container.innerHTML = '<div class="empty-state"><p>No artists found yet.</p></div>';
            return;
        }
        container.innerHTML = `<div class="card-grid">${artists
            .map(
                (a) => `
                <div class="card" data-open-artist="${escapeHtml(a.id)}">
                    <div class="card-img-wrap round">
                        <img class="card-img" src="${escapeHtml(a.cover || COVER_PLACEHOLDER)}" alt="" loading="lazy" />
                    </div>
                    <h3 class="card-title">${escapeHtml(a.name)}</h3>
                    <p class="card-subtitle">${a.tracks.length} tracks · ${a.albums.length} albums</p>
                </div>`
            )
            .join('')}</div>`;
        container.querySelectorAll<HTMLElement>('[data-open-artist]').forEach((card) => {
            card.addEventListener('click', () =>
                navigate(`/artist/${encodeURIComponent(card.dataset.openArtist || '')}`)
            );
        });
    }

    async renderAlbumPage(albumId: string) {
        this._currentRouteParam = albumId;
        this._showPage('album');
        this._setActiveNav('library');
        const el = document.getElementById('page-album');
        if (!el) return;

        const album = localLibrary.getAlbum(albumId);
        if (!album) {
            el.innerHTML = `<div class="empty-state"><h3>Album not found</h3><button class="btn btn-secondary" type="button" data-nav="/library">Back to Library</button></div>`;
            return;
        }

        el.innerHTML = `
            <div class="detail-header">
                <img class="detail-cover" src="${escapeHtml(album.cover || COVER_PLACEHOLDER)}" alt="" />
                <div class="detail-info">
                    <span class="detail-eyebrow">Album</span>
                    <h1 class="detail-title">${escapeHtml(album.title)}</h1>
                    <div class="detail-meta">${escapeHtml(album.artist?.name || '')}${album.releaseDate ? ` · ${escapeHtml(album.releaseDate)}` : ''} · ${album.tracks.length} tracks · ${formatTime(album.duration)}</div>
                    <div class="detail-actions">
                        <button class="btn btn-primary" id="album-play-btn" type="button">${SVG_PLAY(16)}<span>Play</span></button>
                    </div>
                </div>
            </div>
            <div id="album-tracks"></div>
        `;
        el.querySelector('#album-play-btn')?.addEventListener('click', () => {
            this.player.setQueue(album.tracks, 0);
            this.player.playCurrent();
        });
        this._renderTrackList(el.querySelector('#album-tracks'), album.tracks);
    }

    async renderArtistPage(artistId: string) {
        this._currentRouteParam = artistId;
        this._showPage('artist');
        this._setActiveNav('library');
        const el = document.getElementById('page-artist');
        if (!el) return;

        const artist = localLibrary.getArtist(artistId);
        if (!artist) {
            el.innerHTML = `<div class="empty-state"><h3>Artist not found</h3><button class="btn btn-secondary" type="button" data-nav="/library">Back to Library</button></div>`;
            return;
        }

        el.innerHTML = `
            <div class="detail-header">
                <img class="detail-cover round" src="${escapeHtml(artist.cover || COVER_PLACEHOLDER)}" alt="" />
                <div class="detail-info">
                    <span class="detail-eyebrow">Artist</span>
                    <h1 class="detail-title">${escapeHtml(artist.name)}</h1>
                    <div class="detail-meta">${artist.albums.length} albums · ${artist.tracks.length} tracks</div>
                    <div class="detail-actions">
                        <button class="btn btn-primary" id="artist-play-btn" type="button">${SVG_PLAY(16)}<span>Play All</span></button>
                    </div>
                </div>
            </div>
            <h2 class="section-heading">Albums</h2>
            <div id="artist-albums"></div>
            <h2 class="section-heading">Tracks</h2>
            <div id="artist-tracks"></div>
        `;
        el.querySelector('#artist-play-btn')?.addEventListener('click', () => {
            this.player.setQueue(artist.tracks, 0);
            this.player.playCurrent();
        });
        this._renderAlbumGrid(el.querySelector('#artist-albums'), artist.albums);
        this._renderTrackList(el.querySelector('#artist-tracks'), artist.tracks);
    }

    async renderPlaylistPage(playlistId: string) {
        this._currentRouteParam = playlistId;
        this._showPage('playlist');
        this._setActiveNav('playlists');
        const el = document.getElementById('page-playlist');
        if (!el) return;

        const filePl = localLibrary.getFolderPlaylist(playlistId);
        const pl = filePl || (await db.getPlaylist(playlistId));
        if (!pl) {
            el.innerHTML = `<div class="empty-state"><h3>Playlist not found</h3><button class="btn btn-secondary" type="button" data-nav="/playlists">Back to Playlists</button></div>`;
            return;
        }

        const tracks = localLibrary.hydrateTracks(pl.tracks);
        const pinned = await db.isPinned(pl.id);

        el.innerHTML = `
            <div class="detail-header">
                <div class="detail-cover" style="display:flex;align-items:center;justify-content:center;color:var(--muted);">${SVG_LIST_MUSIC(56)}</div>
                <div class="detail-info">
                    <span class="detail-eyebrow">${pl.isFilePlaylist ? 'Folder Playlist (.m3u8)' : 'Playlist'}</span>
                    <h1 class="detail-title">${escapeHtml(pl.name)}</h1>
                    ${pl.description ? `<div class="detail-meta">${escapeHtml(pl.description)}</div>` : ''}
                    <div class="detail-meta">${tracks.length} tracks</div>
                    <div class="detail-actions">
                        ${tracks.length ? `<button class="btn btn-primary" id="pl-play-btn" type="button">${SVG_PLAY(16)}<span>Play</span></button>` : ''}
                        <button class="btn btn-secondary" id="pl-pin-btn" type="button">${pinned ? 'Unpin' : 'Pin'}</button>
                        <button class="btn btn-danger" id="pl-delete-btn" type="button">${SVG_TRASH(16)}<span>${pl.isFilePlaylist ? 'Delete .m3u8' : 'Delete'}</span></button>
                    </div>
                </div>
            </div>
            <div id="pl-tracks"></div>
        `;
        el.querySelector('#pl-play-btn')?.addEventListener('click', () => {
            this.player.setQueue(tracks, 0);
            this.player.playCurrent();
        });
        el.querySelector('#pl-pin-btn')?.addEventListener('click', async () => {
            await db.togglePin({ id: pl.id, title: pl.name, href: `/playlist/${encodeURIComponent(pl.id)}` });
            await this.renderPinnedItems();
            this.renderPlaylistPage(pl.id);
        });
        el.querySelector('#pl-delete-btn')?.addEventListener('click', async () => {
            if (pl.isFilePlaylist) {
                await localLibrary.deleteFolderPlaylist(pl.id);
            } else {
                await db.deletePlaylist(pl.id);
            }
            showNotification('Playlist deleted');
            navigate('/playlists');
        });
        this._renderTrackList(el.querySelector('#pl-tracks'), tracks, {
            emptyText: 'Add tracks to this playlist using the + or menu button on any song.',
            playlistId: pl.id,
        });
    }

    async renderRecentPage() {
        this._showPage('recent');
        this._setActiveNav('recent');
        const el = document.getElementById('page-recent');
        if (!el) return;

        const history = localLibrary.hydrateTracks(await db.getHistory(200));
        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">Recently Played</h1>
                    <p class="page-subtitle">${history.length} entries stored locally</p>
                </div>
                ${history.length ? `<button class="btn btn-secondary" id="clear-history-btn" type="button">${SVG_TRASH(16)}<span>Clear History</span></button>` : ''}
            </div>
            <div id="recent-tracks"></div>
        `;
        el.querySelector('#clear-history-btn')?.addEventListener('click', async () => {
            await db.clearHistory();
            this.renderRecentPage();
        });
        this._renderTrackList(el.querySelector('#recent-tracks'), history, {
            emptyText: 'Tracks you listen to will appear here.',
        });
    }

    async renderSearchPage(query: string) {
        this._currentRouteParam = query;
        this._showPage('search');
        this._setActiveNav('');
        const el = document.getElementById('page-search');
        if (!el) return;

        const input = document.getElementById('search-input') as HTMLInputElement | null;
        if (input && input.value !== query) input.value = query;
        const clearBtn = document.getElementById('search-clear-btn');
        if (clearBtn) clearBtn.hidden = !query;

        const results = localLibrary.search(query);
        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">Search</h1>
                    <p class="page-subtitle">${results.tracks.length} tracks · ${results.albums.length} albums · ${results.artists.length} artists</p>
                </div>
            </div>
            ${results.artists.length ? '<h2 class="section-heading">Artists</h2><div id="sr-artists"></div>' : ''}
            ${results.albums.length ? '<h2 class="section-heading">Albums</h2><div id="sr-albums"></div>' : ''}
            <h2 class="section-heading">Tracks</h2>
            <div id="sr-tracks"></div>
        `;
        if (results.artists.length)
            this._renderArtistGrid(el.querySelector('#sr-artists'), results.artists.slice(0, 8));
        if (results.albums.length) this._renderAlbumGrid(el.querySelector('#sr-albums'), results.albums.slice(0, 8));
        this._renderTrackList(el.querySelector('#sr-tracks'), results.tracks, {
            emptyText: 'No matching local tracks.',
        });
    }

    async renderSettingsPage() {
        this._showPage('settings');
        this._setActiveNav('settings');
        const el = document.getElementById('page-settings');
        if (!el) return;

        const bandCount = equalizerSettings.getBandCount();
        const gains = equalizerSettings.getGains(bandCount);
        const freqs = audioContextManager.frequencies || [];
        const presets = getPresetsForBandCount(bandCount);

        el.innerHTML = `
            <div class="page-header">
                <div>
                    <h1 class="page-title">Settings</h1>
                    <p class="page-subtitle">All preferences stay in local browser storage</p>
                </div>
            </div>

            <div class="settings-group">
                <h3>Appearance</h3>
                <div class="setting-row">
                    <div class="setting-label"><strong>Theme</strong><span>Color scheme for the player</span></div>
                    <select id="set-theme">
                        ${themeManager.THEMES.map((t) => `<option value="${t}"${t === themeManager.getTheme() ? ' selected' : ''}>${t[0].toUpperCase() + t.slice(1)}</option>`).join('')}
                    </select>
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Font</strong><span>Bundled local & system fonts only</span></div>
                    <select id="set-font">
                        ${fontSettings.FONTS.map((f) => `<option value="${f.id}"${f.id === fontSettings.getFont() ? ' selected' : ''}>${escapeHtml(f.label)}</option>`).join('')}
                    </select>
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Dynamic Accent Color</strong><span>Extract accent color from cover art</span></div>
                    <input type="checkbox" id="set-dynamic-color"${dynamicColorSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Disable Blur Effects</strong><span>Improves performance on older devices</span></div>
                    <input type="checkbox" id="set-disable-blur"${disableBlurEffectsSettings.isEnabled() ? ' checked' : ''} />
                </div>
            </div>

            <div class="settings-group">
                <h3>Audio & Playback</h3>
                <div class="setting-row">
                    <div class="setting-label"><strong>ReplayGain</strong><span>Normalize loudness using embedded tags</span></div>
                    <select id="set-rg-mode">
                        ${['off', 'track', 'album'].map((m) => `<option value="${m}"${m === replayGainSettings.getMode() ? ' selected' : ''}>${m[0].toUpperCase() + m.slice(1)}</option>`).join('')}
                    </select>
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>ReplayGain Preamp (dB)</strong><span>Adjustment before limiting</span></div>
                    <input type="number" id="set-rg-preamp" min="-15" max="15" step="0.5" value="${replayGainSettings.getPreamp()}" />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Playback Speed</strong><span>0.25x to 3.0x</span></div>
                    <input type="number" id="set-speed" min="0.25" max="3" step="0.05" value="${this.player.speed}" />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Exponential Volume</strong><span>More natural volume curve</span></div>
                    <input type="checkbox" id="set-exp-vol"${exponentialVolumeSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Mono Audio</strong><span>Sum stereo channels to mono</span></div>
                    <input type="checkbox" id="set-mono"${monoAudioSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Waveform Bar</strong><span>Decode local audio peaks in the seek bar</span></div>
                    <input type="checkbox" id="set-waveform"${waveformSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Sleep Timer</strong><span>Pause playback automatically</span></div>
                    <div style="display:flex;gap:6px;">
                        <button class="btn btn-secondary btn-sm" data-sleep="15" type="button">15m</button>
                        <button class="btn btn-secondary btn-sm" data-sleep="30" type="button">30m</button>
                        <button class="btn btn-secondary btn-sm" data-sleep="60" type="button">60m</button>
                        <button class="btn btn-secondary btn-sm" data-sleep="0" type="button">Off</button>
                    </div>
                </div>
            </div>

            <div class="settings-group">
                <h3>Equalizer & AutoEq</h3>
                <div class="setting-row">
                    <div class="setting-label"><strong>Enable EQ</strong><span>${bandCount}-band parametric equalizer</span></div>
                    <input type="checkbox" id="set-eq-enabled"${equalizerSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Preset</strong><span>Apply a built-in EQ curve</span></div>
                    <select id="set-eq-preset">
                        <option value="flat">Flat</option>
                        ${Object.entries(presets || {})
                            .map(
                                ([k, p]) =>
                                    `<option value="${escapeHtml(k)}"${k === equalizerSettings.getPreset() ? ' selected' : ''}>${escapeHtml(p?.name || k)}</option>`
                            )
                            .join('')}
                    </select>
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Import Local AutoEq File</strong><span>Load a .txt / .csv headphone measurement</span></div>
                    <button class="btn btn-secondary btn-sm" id="set-import-autoeq" type="button">Import File</button>
                </div>
                <div class="eq-grid">
                    ${gains
                        .map((g, i) => {
                            const hz = freqs[i] || 0;
                            const label = hz >= 1000 ? `${(hz / 1000).toFixed(1)}k` : `${hz || i + 1}`;
                            return `<div class="eq-band">
                                <input type="range" min="-12" max="12" step="0.5" value="${g}" data-eq-band="${i}" />
                                <span>${label}</span>
                            </div>`;
                        })
                        .join('')}
                </div>
            </div>

            <div class="settings-group">
                <h3>Binaural DSP</h3>
                <div class="setting-row">
                    <div class="setting-label"><strong>Enable Binaural / Crossfeed</strong><span>Headphone spatial processing</span></div>
                    <input type="checkbox" id="set-binaural-enabled"${binauralDspSettings.isEnabled() ? ' checked' : ''} />
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Crossfeed</strong><span>Subtle left-right blending for headphones</span></div>
                    <input type="checkbox" id="set-crossfeed"${binauralDspSettings.getCrossfeedEnabled() ? ' checked' : ''} />
                </div>
            </div>

            <div class="settings-group">
                <h3>Backup & Data</h3>
                <div class="setting-row">
                    <div class="setting-label"><strong>Export / Import Backup</strong><span>Saves likes, playlists, history, and settings as JSON</span></div>
                    <div style="display:flex;gap:8px;">
                        <button class="btn btn-secondary btn-sm" id="set-export-btn" type="button">Export JSON</button>
                        <button class="btn btn-secondary btn-sm" id="set-import-btn" type="button">Import JSON</button>
                    </div>
                </div>
                <div class="setting-row">
                    <div class="setting-label"><strong>Reset All Local Data</strong><span>Clears saved folders, playlists, likes, history, and settings</span></div>
                    <button class="btn btn-danger btn-sm" id="set-reset-btn" type="button">Reset Everything</button>
                </div>
            </div>
        `;

        el.querySelector('#set-theme')?.addEventListener('change', (e) =>
            themeManager.setTheme((e.target as HTMLSelectElement).value)
        );
        el.querySelector('#set-font')?.addEventListener('change', (e) =>
            fontSettings.setFont((e.target as HTMLSelectElement).value)
        );
        el.querySelector('#set-dynamic-color')?.addEventListener('change', (e) =>
            dynamicColorSettings.setEnabled((e.target as HTMLInputElement).checked)
        );
        el.querySelector('#set-disable-blur')?.addEventListener('change', (e) =>
            disableBlurEffectsSettings.setEnabled((e.target as HTMLInputElement).checked)
        );
        el.querySelector('#set-rg-mode')?.addEventListener('change', (e) => {
            replayGainSettings.setMode((e.target as HTMLSelectElement).value);
            this.player.applyVolume();
        });
        el.querySelector('#set-rg-preamp')?.addEventListener('change', (e) => {
            replayGainSettings.setPreamp(parseFloat((e.target as HTMLInputElement).value));
            this.player.applyVolume();
        });
        el.querySelector('#set-speed')?.addEventListener('change', (e) =>
            this.player.setSpeed(parseFloat((e.target as HTMLInputElement).value))
        );
        el.querySelector('#set-exp-vol')?.addEventListener('change', (e) => {
            exponentialVolumeSettings.setEnabled((e.target as HTMLInputElement).checked);
            this.player.applyVolume();
        });
        el.querySelector('#set-mono')?.addEventListener('change', (e) =>
            audioContextManager.toggleMonoAudio((e.target as HTMLInputElement).checked)
        );
        el.querySelector('#set-waveform')?.addEventListener('change', (e) =>
            waveformSettings.setEnabled((e.target as HTMLInputElement).checked)
        );
        el.querySelectorAll<HTMLElement>('[data-sleep]').forEach((btn) => {
            btn.addEventListener('click', () => {
                const min = parseInt(btn.dataset.sleep || '0', 10);
                if (min > 0) this.player.setSleepTimer(min);
                else {
                    this.player.clearSleepTimer();
                    showNotification('Sleep timer cancelled');
                }
            });
        });

        el.querySelector('#set-eq-enabled')?.addEventListener('change', (e) =>
            audioContextManager.toggleEQ((e.target as HTMLInputElement).checked)
        );
        el.querySelector('#set-eq-preset')?.addEventListener('change', (e) => {
            audioContextManager.applyPreset((e.target as HTMLSelectElement).value);
            this.renderSettingsPage();
        });
        el.querySelector('#set-import-autoeq')?.addEventListener('click', () =>
            document.getElementById('import-autoeq-input')?.click()
        );
        el.querySelectorAll<HTMLInputElement>('[data-eq-band]').forEach((slider) => {
            slider.addEventListener('input', () => {
                audioContextManager.setBandGain(parseInt(slider.dataset.eqBand || '0', 10), parseFloat(slider.value));
            });
        });

        el.querySelector('#set-binaural-enabled')?.addEventListener('change', (e) =>
            audioContextManager.toggleBinaural((e.target as HTMLInputElement).checked)
        );
        el.querySelector('#set-crossfeed')?.addEventListener('change', (e) =>
            audioContextManager.setBinauralCrossfeedEnabled((e.target as HTMLInputElement).checked)
        );

        el.querySelector('#set-export-btn')?.addEventListener('click', async () => {
            const data = await db.exportData();
            downloadJsonFile(`musync-backup-${new Date().toISOString().slice(0, 10)}.json`, data);
            showNotification('Backup exported');
        });
        el.querySelector('#set-import-btn')?.addEventListener('click', () =>
            document.getElementById('import-backup-input')?.click()
        );
        el.querySelector('#set-reset-btn')?.addEventListener('click', async () => {
            if (!window.confirm('Reset all local folders, playlists, likes, history, and settings?')) return;
            await db.clearAllData();
            localStorage.clear();
            window.location.reload();
        });
    }
}
