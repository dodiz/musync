import { spawn } from 'node:child_process';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, '..');
const DEV_URL = 'http://localhost:5173';

function waitForServer(url, timeoutMs = 20000) {
    const start = Date.now();
    return new Promise((resolve, reject) => {
        const ping = () => {
            const req = http.get(url, (res) => {
                res.resume();
                resolve();
            });
            req.on('error', () => {
                if (Date.now() - start > timeoutMs) {
                    reject(new Error(`Timed out waiting for ${url}`));
                } else {
                    setTimeout(ping, 200);
                }
            });
        };
        ping();
    });
}

const vite = spawn('bunx', ['vite', '--port', '5173', '--strictPort'], {
    cwd: root,
    stdio: 'inherit',
});

let electron = null;

function shutdown(code = 0) {
    if (electron && !electron.killed) electron.kill('SIGTERM');
    if (vite && !vite.killed) vite.kill('SIGTERM');
    process.exit(code);
}

process.on('SIGINT', () => shutdown(0));
process.on('SIGTERM', () => shutdown(0));

vite.on('exit', (code) => {
    if (!electron) shutdown(code ?? 1);
});

waitForServer(DEV_URL)
    .then(() => {
        electron = spawn('bunx', ['electron', '.'], {
            cwd: root,
            stdio: 'inherit',
            env: { ...process.env, ELECTRON_DEV_URL: DEV_URL },
        });
        electron.on('exit', (code) => shutdown(code ?? 0));
    })
    .catch((err) => {
        console.error(err.message);
        shutdown(1);
    });
