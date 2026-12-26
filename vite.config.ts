import { defineConfig } from 'vite';
import svgUse from './vite-plugin-svg-use.js';
import { playwright } from '@vitest/browser-playwright';

export default defineConfig({
    test: {
        exclude: ['**/node_modules/**', '**/dist/**', '**/release/**', '.claude/**'],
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
    base: '/',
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
        include: ['fuse.js'],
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
    plugins: [svgUse()],
});
