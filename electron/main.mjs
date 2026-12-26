import { app, BrowserWindow, dialog, ipcMain, Menu, nativeImage, protocol, session, Tray } from 'electron';
import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import { Readable } from 'node:stream';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const APP_ROOT = path.resolve(__dirname, '..');
const DIST_DIR = path.join(APP_ROOT, 'dist');
const DEV_URL = process.env.ELECTRON_DEV_URL || '';

const AUDIO_EXTS = new Set(['.flac', '.mp3', '.m4a', '.wav', '.ogg', '.aac', '.opus', '.webm']);
const IMAGE_EXTS = new Set(['.jpg', '.jpeg', '.png', '.webp']);
const PLAYLIST_EXTS = new Set(['.m3u', '.m3u8']);
const IGNORED_TEMP_EXTS = new Set(['.part', '.tmp', '.crdownload', '.swp']);
const WATCH_DEBOUNCE_MS = 700;

const MIME_TYPES = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
    '.mjs': 'text/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
    '.svg': 'image/svg+xml',
    '.png': 'image/png',
    '.jpg': 'image/jpeg',
    '.jpeg': 'image/jpeg',
    '.webp': 'image/webp',
    '.woff2': 'font/woff2',
    '.wasm': 'application/wasm',
    '.flac': 'audio/flac',
    '.mp3': 'audio/mpeg',
    '.m4a': 'audio/mp4',
    '.wav': 'audio/wav',
    '.ogg': 'audio/ogg',
    '.aac': 'audio/aac',
    '.opus': 'audio/opus',
    '.webm': 'audio/webm',
    '.lrc': 'text/plain; charset=utf-8',
    '.m3u': 'audio/x-mpegurl; charset=utf-8',
    '.m3u8': 'application/vnd.apple.mpegurl; charset=utf-8',
};

// Privileged schemes must be registered before app is ready.
protocol.registerSchemesAsPrivileged([
    {
        scheme: 'app',
        privileges: {
            standard: true,
            secure: true,
            supportFetchAPI: true,
            corsEnabled: true,
            stream: true,
        },
    },
    {
        scheme: 'local-media',
        privileges: {
            standard: true,
            secure: true,
            supportFetchAPI: true,
            corsEnabled: true,
            stream: true,
        },
    },
]);

// Use native Wayland on Hyprland/Linux when available (crisp rendering + StatusNotifierItem tray).
if (process.platform === 'linux') {
    app.commandLine.appendSwitch('ozone-platform-hint', 'auto');
}

// --- Persisted allowlist of user-selected music folders ---
const allowedFolders = new Set();

function allowlistFile() {
    return path.join(app.getPath('userData'), 'folders.json');
}

async function loadAllowlist() {
    try {
        const raw = await fsp.readFile(allowlistFile(), 'utf8');
        const list = JSON.parse(raw);
        if (Array.isArray(list)) {
            for (const dir of list) {
                if (typeof dir === 'string' && dir) {
                    allowedFolders.add(path.resolve(dir));
                }
            }
        }
    } catch {
        // First run or unreadable file
    }
}

async function saveAllowlist() {
    try {
        await fsp.mkdir(path.dirname(allowlistFile()), { recursive: true });
        await fsp.writeFile(allowlistFile(), JSON.stringify([...allowedFolders], null, 2), 'utf8');
    } catch (err) {
        console.error('[main] failed to save allowlist:', err);
    }
}

function isPathAllowed(targetPath) {
    if (typeof targetPath !== 'string' || !targetPath) return false;
    const resolved = path.resolve(targetPath);
    for (const root of allowedFolders) {
        const rel = path.relative(root, resolved);
        if (rel === '' || (!rel.startsWith('..') && !path.isAbsolute(rel))) {
            return true;
        }
    }
    return false;
}

function getMime(filePath) {
    return MIME_TYPES[path.extname(filePath).toLowerCase()] || 'application/octet-stream';
}

// --- Custom app:// protocol serving dist/ with SPA fallback ---
function registerAppProtocol() {
    protocol.handle('app', async (request) => {
        const url = new URL(request.url);
        let reqPath = decodeURIComponent(url.pathname);
        if (reqPath === '/' || reqPath === '') reqPath = '/index.html';

        let filePath = path.resolve(DIST_DIR, '.' + reqPath);
        const rel = path.relative(DIST_DIR, filePath);
        if (rel.startsWith('..') || path.isAbsolute(rel)) {
            return new Response('Forbidden', { status: 403 });
        }

        try {
            const stat = await fsp.stat(filePath);
            if (stat.isDirectory()) {
                filePath = path.join(DIST_DIR, 'index.html');
            }
        } catch {
            // Extension-less route -> SPA fallback to index.html
            if (!path.extname(reqPath)) {
                filePath = path.join(DIST_DIR, 'index.html');
            } else {
                return new Response('Not Found', { status: 404 });
            }
        }

        const data = await fsp.readFile(filePath);
        return new Response(data, {
            status: 200,
            headers: {
                'Content-Type': getMime(filePath),
                'Cache-Control': 'no-cache',
            },
        });
    });
}

// --- Custom local-media:// protocol with HTTP Range streaming ---
const MEDIA_CORS_HEADERS = {
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Methods': 'GET, HEAD, OPTIONS',
    'Access-Control-Allow-Headers': 'Range',
    'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges',
};

function registerMediaProtocol() {
    protocol.handle('local-media', async (request) => {
        if (request.method === 'OPTIONS') {
            return new Response(null, { status: 204, headers: MEDIA_CORS_HEADERS });
        }

        const url = new URL(request.url);
        const filePath = url.searchParams.get('p');
        if (!filePath || !isPathAllowed(filePath)) {
            return new Response('Forbidden', { status: 403, headers: MEDIA_CORS_HEADERS });
        }

        const resolved = path.resolve(filePath);
        let stat;
        try {
            stat = await fsp.stat(resolved);
            if (!stat.isFile()) return new Response('Not Found', { status: 404, headers: MEDIA_CORS_HEADERS });
        } catch {
            return new Response('Not Found', { status: 404, headers: MEDIA_CORS_HEADERS });
        }

        const total = stat.size;
        const mime = getMime(resolved);
        const rangeHeader = request.headers.get('range');

        if (request.method === 'HEAD') {
            return new Response(null, {
                status: 200,
                headers: {
                    ...MEDIA_CORS_HEADERS,
                    'Content-Type': mime,
                    'Content-Length': String(total),
                    'Accept-Ranges': 'bytes',
                },
            });
        }

        if (rangeHeader) {
            const match = /^bytes=(\d*)-(\d*)$/.exec(rangeHeader.trim());
            if (!match) {
                return new Response(null, {
                    status: 416,
                    headers: { ...MEDIA_CORS_HEADERS, 'Content-Range': `bytes */${total}` },
                });
            }

            let start = match[1] ? Number.parseInt(match[1], 10) : 0;
            let end = match[2] ? Number.parseInt(match[2], 10) : total - 1;
            if (!match[1] && match[2]) {
                // Suffix range: bytes=-N
                start = Math.max(0, total - Number.parseInt(match[2], 10));
                end = total - 1;
            }
            if (!Number.isFinite(start) || !Number.isFinite(end) || start > end || start >= total) {
                return new Response(null, {
                    status: 416,
                    headers: { ...MEDIA_CORS_HEADERS, 'Content-Range': `bytes */${total}` },
                });
            }
            end = Math.min(end, total - 1);
            const chunkSize = end - start + 1;
            const stream = fs.createReadStream(resolved, { start, end });

            return new Response(Readable.toWeb(stream), {
                status: 206,
                headers: {
                    ...MEDIA_CORS_HEADERS,
                    'Content-Type': mime,
                    'Content-Length': String(chunkSize),
                    'Content-Range': `bytes ${start}-${end}/${total}`,
                    'Accept-Ranges': 'bytes',
                },
            });
        }

        const stream = fs.createReadStream(resolved);
        return new Response(Readable.toWeb(stream), {
            status: 200,
            headers: {
                ...MEDIA_CORS_HEADERS,
                'Content-Type': mime,
                'Content-Length': String(total),
                'Accept-Ranges': 'bytes',
            },
        });
    });
}

// --- Recursive folder scan ---
async function scanDirectory(rootDir) {
    const resolvedRoot = path.resolve(rootDir);
    const results = [];

    async function walk(currentDir) {
        let entries;
        try {
            entries = await fsp.readdir(currentDir, { withFileTypes: true });
        } catch {
            return;
        }
        for (const entry of entries) {
            const fullPath = path.join(currentDir, entry.name);
            if (entry.isDirectory()) {
                await walk(fullPath);
            } else if (entry.isFile()) {
                const ext = path.extname(entry.name).toLowerCase();
                if (AUDIO_EXTS.has(ext) || IMAGE_EXTS.has(ext) || PLAYLIST_EXTS.has(ext) || ext === '.lrc') {
                    try {
                        const stat = await fsp.stat(fullPath);
                        const relativePath = path.relative(resolvedRoot, fullPath).split(path.sep).join('/');
                        const lastSlash = relativePath.lastIndexOf('/');
                        results.push({
                            path: fullPath,
                            name: entry.name,
                            relativePath,
                            dir: lastSlash === -1 ? '' : relativePath.slice(0, lastSlash),
                            size: stat.size,
                            lastModified: Math.floor(stat.mtimeMs),
                        });
                    } catch {
                        // Skip unreadable file
                    }
                }
            }
        }
    }

    await walk(resolvedRoot);
    return results;
}

// --- Live recursive folder watchers ---
const watchers = new Map(); // resolvedDir -> { watcher, timer }

function isRelevantWatchEvent(filename) {
    if (!filename) return true;
    const segments = String(filename).split(/[\\/]/);
    if (segments.some((s) => s.startsWith('.'))) return false;
    const ext = path.extname(segments[segments.length - 1]).toLowerCase();
    if (IGNORED_TEMP_EXTS.has(ext)) return false;
    // Empty extension usually means a directory was added, renamed, or deleted.
    if (!ext) return true;
    return AUDIO_EXTS.has(ext) || IMAGE_EXTS.has(ext) || PLAYLIST_EXTS.has(ext) || ext === '.lrc';
}

function scheduleFolderSync(resolvedDir) {
    const entry = watchers.get(resolvedDir);
    if (!entry) return;
    if (entry.timer) clearTimeout(entry.timer);
    entry.timer = setTimeout(() => {
        entry.timer = null;
        if (mainWindow && !mainWindow.isDestroyed()) {
            mainWindow.webContents.send('folders:changed', resolvedDir);
        }
    }, WATCH_DEBOUNCE_MS);
}

function startWatchingFolder(dirPath) {
    const resolved = path.resolve(dirPath);
    if (watchers.has(resolved)) return;
    try {
        const watcher = fs.watch(resolved, { recursive: true }, (_eventType, filename) => {
            if (!isRelevantWatchEvent(filename)) return;
            scheduleFolderSync(resolved);
        });
        watcher.on('error', (err) => {
            console.warn('[main] watcher error for', resolved, err?.message || err);
            stopWatchingFolder(resolved);
        });
        watchers.set(resolved, { watcher, timer: null });
    } catch (err) {
        console.warn('[main] failed to watch folder', resolved, err?.message || err);
    }
}

function stopWatchingFolder(dirPath) {
    const resolved = path.resolve(dirPath);
    const entry = watchers.get(resolved);
    if (!entry) return;
    if (entry.timer) clearTimeout(entry.timer);
    try {
        entry.watcher.close();
    } catch {
        // ignore
    }
    watchers.delete(resolved);
}

function stopAllWatchers() {
    for (const dir of watchers.keys()) {
        stopWatchingFolder(dir);
    }
}

// --- IPC Handlers ---
function registerIpcHandlers() {
    ipcMain.handle('folders:pick', async () => {
        const res = await dialog.showOpenDialog({
            title: 'Select Music Folders',
            properties: ['openDirectory', 'multiSelections'],
        });
        if (res.canceled || !res.filePaths.length) return [];
        const picked = res.filePaths.map((p) => path.resolve(p));
        for (const p of picked) {
            allowedFolders.add(p);
            startWatchingFolder(p);
        }
        await saveAllowlist();
        return picked.map((p) => ({ path: p, name: path.basename(p) || p }));
    });

    ipcMain.handle('folders:register', async (_event, dirPath) => {
        if (typeof dirPath !== 'string' || !dirPath) return false;
        const resolved = path.resolve(dirPath);
        allowedFolders.add(resolved);
        startWatchingFolder(resolved);
        await saveAllowlist();
        return true;
    });

    ipcMain.handle('folders:unregister', async (_event, dirPath) => {
        if (typeof dirPath !== 'string' || !dirPath) return false;
        const resolved = path.resolve(dirPath);
        allowedFolders.delete(resolved);
        stopWatchingFolder(resolved);
        await saveAllowlist();
        return true;
    });

    ipcMain.handle('folders:scan', async (_event, dirPath) => {
        if (!isPathAllowed(dirPath)) {
            throw new Error('Folder is not registered');
        }
        return scanDirectory(dirPath);
    });

    ipcMain.handle('fs:readBytes', async (_event, filePath) => {
        if (!isPathAllowed(filePath)) {
            throw new Error('Access denied');
        }
        const buf = await fsp.readFile(path.resolve(filePath));
        return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
    });

    ipcMain.handle('fs:readText', async (_event, filePath) => {
        if (!isPathAllowed(filePath)) {
            throw new Error('Access denied');
        }
        return fsp.readFile(path.resolve(filePath), 'utf8');
    });

    ipcMain.handle('fs:writeText', async (_event, filePath, content) => {
        if (!isPathAllowed(filePath)) {
            throw new Error('Access denied');
        }
        if (typeof content !== 'string') {
            throw new Error('Invalid content');
        }
        const resolved = path.resolve(filePath);
        await fsp.mkdir(path.dirname(resolved), { recursive: true });
        await fsp.writeFile(resolved, content, 'utf8');
        return true;
    });

    ipcMain.handle('fs:deleteFile', async (_event, filePath) => {
        if (!isPathAllowed(filePath)) {
            throw new Error('Access denied');
        }
        await fsp.unlink(path.resolve(filePath));
        return true;
    });
}

// --- Hardened network & navigation guard ---
function installOfflineGuard() {
    session.defaultSession.webRequest.onBeforeRequest((details, callback) => {
        const url = details.url;
        if (
            url.startsWith('app://') ||
            url.startsWith('local-media://') ||
            url.startsWith('data:') ||
            url.startsWith('blob:') ||
            url.startsWith('devtools://') ||
            url.startsWith('chrome-extension://')
        ) {
            return callback({ cancel: false });
        }
        if (
            DEV_URL &&
            (url.startsWith('http://localhost:5173') ||
                url.startsWith('ws://localhost:5173') ||
                url.startsWith('http://127.0.0.1:5173') ||
                url.startsWith('ws://127.0.0.1:5173'))
        ) {
            return callback({ cancel: false });
        }
        return callback({ cancel: true });
    });
}

// --- Main Window & System Tray ---
let mainWindow = null;
let tray = null;
let isQuitting = false;
let playerState = { title: '', artist: '', playing: false };

function showWindow() {
    if (!mainWindow) {
        createWindow();
        return;
    }
    if (mainWindow.isMinimized()) mainWindow.restore();
    mainWindow.show();
    mainWindow.focus();
}

function toggleWindow() {
    if (mainWindow?.isVisible() && !mainWindow.isMinimized()) {
        mainWindow.hide();
    } else {
        showWindow();
    }
}

function sendPlayerCommand(cmd) {
    if (mainWindow && !mainWindow.isDestroyed()) {
        mainWindow.webContents.send('player:command', cmd);
    }
}

function updateTrayMenu() {
    if (!tray) return;
    const nowPlaying = playerState.title
        ? `${playerState.title}${playerState.artist ? ` — ${playerState.artist}` : ''}`
        : 'Nothing playing';
    tray.setToolTip(playerState.title ? `Musync — ${nowPlaying}` : 'Musync');
    const visible = Boolean(mainWindow?.isVisible() && !mainWindow.isMinimized());
    tray.setContextMenu(
        Menu.buildFromTemplate([
            { label: nowPlaying, enabled: false },
            { type: 'separator' },
            { label: visible ? 'Hide' : 'Show', click: toggleWindow },
            { type: 'separator' },
            { label: playerState.playing ? 'Pause' : 'Play', click: () => sendPlayerCommand('toggle') },
            { label: 'Previous', click: () => sendPlayerCommand('prev') },
            { label: 'Next', click: () => sendPlayerCommand('next') },
            { type: 'separator' },
            {
                label: 'Quit',
                click: () => {
                    isQuitting = true;
                    app.quit();
                },
            },
        ])
    );
}

function createTray() {
    if (tray) return;
    try {
        const icon = nativeImage.createFromPath(path.join(__dirname, 'tray-icon.png'));
        tray = new Tray(icon);
        tray.on('click', toggleWindow);
        updateTrayMenu();
    } catch (err) {
        console.warn('[main] Tray creation failed:', err);
        tray = null;
    }
}

function createWindow() {
    mainWindow = new BrowserWindow({
        width: 1280,
        height: 820,
        minWidth: 720,
        minHeight: 520,
        title: 'Musync',
        backgroundColor: '#09090b',
        autoHideMenuBar: true,
        icon: path.join(__dirname, 'icon.png'),
        webPreferences: {
            preload: path.join(__dirname, 'preload.cjs'),
            contextIsolation: true,
            nodeIntegration: false,
            sandbox: true,
        },
    });

    mainWindow.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    mainWindow.webContents.on('will-navigate', (event, targetUrl) => {
        const allowed = targetUrl.startsWith('app://local') || (DEV_URL && targetUrl.startsWith(DEV_URL));
        if (!allowed) event.preventDefault();
    });

    mainWindow.on('close', (event) => {
        if (!isQuitting && tray) {
            event.preventDefault();
            mainWindow.hide();
            updateTrayMenu();
        }
    });

    mainWindow.on('show', updateTrayMenu);
    mainWindow.on('hide', updateTrayMenu);

    const entryUrl = DEV_URL || 'app://local/folders';
    mainWindow.loadURL(entryUrl);

    mainWindow.on('closed', () => {
        mainWindow = null;
    });
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
    app.quit();
} else {
    app.on('second-instance', () => showWindow());

    app.on('before-quit', () => {
        isQuitting = true;
        stopAllWatchers();
    });

    app.whenReady().then(async () => {
        await loadAllowlist();
        for (const dir of allowedFolders) {
            startWatchingFolder(dir);
        }
        registerAppProtocol();
        registerMediaProtocol();
        registerIpcHandlers();
        ipcMain.on('player:state', (_event, next) => {
            if (!next || typeof next !== 'object') return;
            playerState = {
                title: String(next.title || ''),
                artist: String(next.artist || ''),
                playing: Boolean(next.playing),
            };
            updateTrayMenu();
        });
        installOfflineGuard();
        createTray();
        createWindow();

        app.on('activate', () => {
            showWindow();
        });
    });

    app.on('window-all-closed', () => {
        if (process.platform !== 'darwin' && !tray) app.quit();
    });
}
