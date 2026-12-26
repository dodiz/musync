import { defineConfig } from 'vite';
import { VitePWA } from 'vite-plugin-pwa';
import svgUse from './vite-plugin-svg-use.js';
import { playwright } from '@vitest/browser-playwright';

export default defineConfig({
    test: {
        exclude: ['**/node_modules/**', '**/dist/**', '.claude/**'],
        browser: {
            enabled: true,
            provider: playwright({
                launchOptions: {
                    args: ['--disable-web-security'],
                },
            }),
            headless: !!process.env.HEADLESS,
            instances: [{ browser: 'chromium' }],
        },
    },
    base: './',
    define: {
        __VITEST__: !!process.env.VITEST,
    },
    worker: {
        format: 'es',
    },
    resolve: {
        alias: {
            '!lucide': '/node_modules/lucide-static/icons',
            '!': '/node_modules',
            events: '/node_modules/events/events.js',
        },
    },
    optimizeDeps: {
        include: ['workbox-window', 'fuse.js'],
    },
    build: {
        outDir: 'dist',
        emptyOutDir: true,
        sourcemap: false,
        minify: 'esbuild',
        reportCompressedSize: false,
        rollupOptions: {
            treeshake: true,
        },
    },
    plugins: [
        svgUse(),
        VitePWA({
            registerType: 'autoUpdate',
            devOptions: {
                enabled: false,
            },
            workbox: {
                skipWaiting: true,
                clientsClaim: true,
                globPatterns: ['**/*.{js,css,html,svg,png,webp,woff2,wasm,json}'],
                cleanupOutdatedCaches: true,
                maximumFileSizeToCacheInBytes: 15 * 1024 * 1024,
            },
            manifest: false, // Use public/manifest.json
        }),
    ],
});
