// js/app.js - 100% offline local-folder music player entry point
import '@fontsource-variable/inter';
import { registerSW } from 'virtual:pwa-register';
import { db } from './db.js';
import { localLibrary } from './local-library.js';
import { Player } from './player.js';
import { UIRenderer } from './ui.js';
import { createRouter, updateTabTitle } from './router.js';
import { themeManager, fontSettings, disableBlurEffectsSettings } from './storage.js';
import { hapticLight } from './haptics.js';

async function boot() {
    themeManager.applyTheme();
    fontSettings.applyFont();
    disableBlurEffectsSettings.apply();

    if (navigator.storage?.persist) {
        navigator.storage.persist().catch(() => {});
    }

    await db.open();

    const audioEl = document.getElementById('audio-player');
    const player = Player.initialize(audioEl);
    const ui = new UIRenderer(player);
    await ui.init();

    const route = createRouter(ui);
    window.addEventListener('popstate', () => {
        route();
        updateTabTitle(player);
    });
    player.subscribe((ev) => {
        if (ev === 'track') updateTabTitle(player);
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

    // Register offline precaching service worker
    try {
        registerSW({ immediate: true });
    } catch {
        // ignore in unsupported dev environments
    }
}

boot().catch((err) => {
    console.error('[app] startup failed:', err);
});
