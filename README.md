# Musync

An offline-first Electron desktop music player built around your local folders.

- No accounts, no cloud sync, no telemetry, no ads, no downloads
- External network requests are blocked at both the CSP and Electron session layers
- Bundled Inter font and assets — works fully offline

## Features

- **Local folders with live sync** — Add multiple music folders via native OS dialogs. Recursive file watching + incremental diff scanning keep tracks, covers, `.lrc` lyrics, and `.m3u8` playlists in sync without re-reading unchanged files.
- **Portable playlists** — Create, edit, and delete `.m3u8` playlists directly inside your music folders (compatible with VLC, mpv, foobar2000, etc.) or keep app-only playlists in IndexedDB.
- **Rich audio & metadata** — Reads FLAC, MP3, M4A, WAV, OGG, AAC, Opus, and WebM via TagLib WASM (tags, embedded/sibling cover art, ReplayGain, embedded/sibling `.lrc` lyrics).
- **Audio DSP & visuals** — Parametric EQ, local AutoEq `.txt`/`.csv` import, binaural crossfeed, mono audio, exponential volume curve, playback speed, sleep timer, waveform seek bar, and fullscreen visualizers (`LCD`, `Particles`, `Kawarp`, `Unknown Pleasures`, `Butterchurn`).
- **Desktop integration** — Native Wayland support on Linux/Hyprland, system tray controls with close-to-tray, MediaSession controls, and keyboard shortcuts.
- **Instant offline search** — Fuzzy search across tracks, albums, and artists with Fuse.js.
- **Local library tools** — Likes, pinned sidebar items, recently played history, JSON backup export/import, and built-in themes (`System`, `Dark`, `Light`, `OLED`, `Midnight`, `Rose`, `Ocean`, `Forest`).

## Shortcuts

| Key                                  | Action                                                  |
| ------------------------------------ | ------------------------------------------------------- |
| `Space`                              | Play / Pause                                            |
| `←` / `→`                            | Seek ±5s                                                |
| `Shift+←` / `Shift+→`                | Previous / Next track                                   |
| `Shift+↑` / `Shift+↓` or `-`/`=`     | Volume ±5%                                              |
| `M`                                  | Mute / Unmute                                           |
| `S` / `R`                            | Toggle Shuffle / Cycle Repeat                           |
| `L` / `Q`                            | Toggle Lyrics / Queue panel                             |
| `F`                                  | Toggle fullscreen player                                |
| `↑` / `↓` or `k` / `j`               | Cycle visualizers (fullscreen) / Move list              |
| `h` / `l` or `←` / `→`               | Move across album/artist/playlist grids                 |
| `gg` / `G`                           | Jump to top / bottom item                               |
| `Ctrl+D` / `Ctrl+U`                  | Scroll half-page down / up                              |
| `Enter`                              | Play track or open focused item                         |
| `o` (or `Shift+F10`)                 | Open track context menu                                 |
| `a`                                  | Add focused/selected track(s) to playlist               |
| `x` / `Shift+J` `Shift+K` / `Ctrl+A` | Toggle / range / select all tracks (Esc clears)         |
| `d` / `Delete`                       | Remove focused queue item                               |
| `/` or `Shift+/` or `Ctrl/Cmd+K`     | Focus search                                            |
| `gf` `gl` `gp` `gr` `gs` / `1`-`5`   | Go to Folders / Library / Playlists / Recent / Settings |
| `Alt+←` / `Alt+→`                    | Back / Forward                                          |
| `Ctrl/Cmd+B`                         | Toggle sidebar                                          |
| `Esc`                                | Close menu / fullscreen / panel / blur search           |

## Getting Started

Requires [Bun](https://bun.sh/).

```bash
bun install
bun pm trust electron   # download Electron runtime binary (first time)
bun run dev             # run Vite + Electron in dev mode
```

### Build & Package

```bash
bun run build           # build renderer bundle to dist/
bun run electron:start  # build and launch Electron using app://local/
bun run electron:pack   # unpacked desktop app in release/
bun run electron:dist   # installer (AppImage / NSIS / DMG) in release/
```

## License

Apache-2.0 — see [license](license).
