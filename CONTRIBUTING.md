# Contributing to Musync

Thanks for contributing! Musync is a strictly offline Electron desktop music player.

## Guidelines

- **Stay 100% offline** — Do not introduce external network calls, CDNs, analytics, telemetry, accounts, or remote assets.
- **Use Bun** — Always use `bun` / `bunx` for scripts and package management.
- **Keep Electron hardened** — Keep `contextIsolation: true`, `nodeIntegration: false`, `sandbox: true`, and validate all IPC file paths against the user-selected folder allowlist in `electron/main.mjs`.

## Development

```bash
bun install
bun pm trust electron
bun run dev
```

## Project Layout

- `electron/main.mjs` — Main process, `app://` and `local-media://` Range streaming protocols, allowlisted IPC, recursive folder watchers, tray/close-to-tray, and offline network guard.
- `electron/preload.cjs` — Minimal `window.electronAPI` bridge exposed via `contextBridge`.
- `electron/dev.mjs` — Dev launcher spawning Vite and Electron together.
- `js/local-library.js` — Multi-folder library index, incremental diff sync, `.m3u`/`.m3u8` parsing & writing, Fuse.js search.
- `js/metadata.js` & `js/taglib.worker.ts` — TagLib WASM metadata, ReplayGain, cover art, and embedded lyrics reader.
- `js/player.js` — Playback queue, `local-media://` streaming, ReplayGain, MediaSession, sleep timer.
- `js/audio-context.js`, `js/binaural-dsp.js`, `js/autoeq-*.js` — Web Audio EQ, AutoEq, and binaural DSP chain.
- `js/lyrics.js` — Embedded & sibling `.lrc` parser and synced viewer.
- `js/waveform.js` — Local Web Audio peak extractor and canvas renderer.
- `js/ui.js`, `js/router.js`, `js/storage.js`, `js/db.js` — Views, routing, local preferences, and IndexedDB storage.

## Checks

Run before opening a PR:

```bash
bun fmt:check         # check formatting (oxfmt)
bun fmt               # auto-format (oxfmt)
bun lint:js           # lint JS/TS (oxlint)
bun lint              # run oxlint, stylelint, and htmlhint
bun test              # run unit tests (bun test)
bun run build         # verify production Vite build
```
