// js/app.ts - offline Electron desktop music player entry point
import '@fontsource-variable/inter';
import { db } from './db.ts';
import { localLibrary } from './local-library.ts';
import { Player } from './player.ts';
import { UIRenderer } from './ui.ts';
import { createRouter, updateTabTitle } from './router.ts';
import { getTrackTitle, getTrackArtists } from './utils.ts';
import { themeManager, fontSettings, disableBlurEffectsSettings } from './storage.ts';
import { hapticLight } from './haptics.ts';

async function boot() {
    themeManager.applyTheme();
    fontSettings.applyFont();
    disableBlurEffectsSettings.apply();

    if (navigator.storage?.persist) {
        navigator.storage.persist().catch(() => {});
    }

    await db.open();

    const audioEl = document.getElementById('audio-player') as HTMLAudioElement;
    const player = Player.initialize(audioEl);
    const ui = new UIRenderer(player);
    await ui.init();

    const route = createRouter(ui);
    window.addEventListener('popstate', () => {
        route();
        updateTabTitle(player);
    });
    const pushTrayState = () => {
        window.electronAPI?.updatePlayerState?.({
            title: player.currentTrack ? getTrackTitle(player.currentTrack) : '',
            artist: player.currentTrack ? getTrackArtists(player.currentTrack) : '',
            playing: player.isPlaying,
        });
    };
    player.subscribe((ev: string) => {
        if (ev === 'track') updateTabTitle(player);
        if (ev === 'track' || ev === 'state') pushTrayState();
    });
    window.electronAPI?.onPlayerCommand?.((cmd) => {
        if (cmd === 'toggle') player.togglePlay();
        else if (cmd === 'prev') player.prev();
        else if (cmd === 'next') player.next();
    });

    // Global keyboard shortcuts
    document.addEventListener('keydown', (e) => {
        const tag = document.activeElement?.tagName;
        const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';

        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
            e.preventDefault();
            document.getElementById('search-input')?.focus();
            return;
        }
        if (e.key === 'Escape') {
            ui.closeFullscreen();
            ui.hideContextMenu();
            return;
        }
        if (typing) return;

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
                if (player.volume > 0) {
                    ui._lastMutedVolume = player.volume;
                    player.setVolume(0);
                } else {
                    player.setVolume(ui._lastMutedVolume || 0.85);
                }
                break;
            case 'KeyL':
                ui.toggleSidePanel('lyrics');
                break;
            case 'KeyQ':
                ui.toggleSidePanel('queue');
                break;
            case 'KeyF':
                ui.openFullscreen();
                break;
        }
    });

    await route();
    await localLibrary.init();
    ui.refreshCurrentView();
}

boot().catch((err) => {
    console.error('[app] startup failed:', err);
});
