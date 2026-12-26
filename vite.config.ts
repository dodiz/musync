import { defineConfig } from 'vite';
import svgUse from './vite-plugin-svg-use.js';

export default defineConfig({
    base: '/',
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
