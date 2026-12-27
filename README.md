# Musync

A fast, offline-first desktop music player written in **Rust** with **GPUI**, built for **Linux / Wayland first (Hyprland)**.

- Native GPU-accelerated UI (`gpui` + `wgpu` / Vulkan) with automatic Wayland fractional scaling
- 100% local & offline — no accounts, no cloud sync, no telemetry, no ads, no network requests
- Bundled Lucide SVG icons, SQLite cache, and pure-Rust audio decoding in a single native binary
- Neat design, inspired by Monochrome

## Features

- **Local folders with live sync** — Add multiple music folders via native XDG portal dialogs (`rfd`). Recursive watching (`notify`) + incremental diff scanning keep tracks, covers, `.lrc` lyrics, and `.m3u8` playlists in sync without re-reading unchanged files.
- **Instant startup cache** — Metadata, settings, favorites, history, playlists, and `128px` cover thumbnails are persisted in SQLite (`~/.local/share/musync/musync.db`, WAL mode) so the library renders immediately on launch.
- **Portable playlists** — Supports `.m3u` / `.m3u8` playlists stored inside your music folders (compatible with VLC, mpv, foobar2000, etc.) as well as app-only SQLite playlists with batch add/remove.
- **Pure-Rust audio & DSP** — Decodes FLAC, MP3, M4A/AAC, ALAC, WAV, OGG/Vorbis, MKV, and CAF via `symphonia`, outputting directly through `cpal` (PipeWire/ALSA) with instant click-free pause/resume. Includes ReplayGain (`Off` / `Track` / `Album` + preamp + peak limiting), 10-band parametric EQ (`biquad`), AutoEq `.txt`/`.csv` import, Bauer bs2b crossfeed, mono audio, exponential volume, playback speed (`0.25x–3.0x`), sleep timer, and lazy waveform seek bar.
- **Desktop integration** — Native Wayland StatusNotifierItem system tray (`ksni`) and MPRIS2 media controls (`souvlaki` / `playerctl`).
- **Instant offline search** — Fuzzy search across tracks, albums, and artists with `nucleo-matcher`.
- **Responsive UI & theming** — Adapts cleanly to narrow/tiled Hyprland windows. Includes `Dark`, `Light`, `OLED`, `Ocean`, `Rose`, and `Forest` themes, dynamic accent extraction from cover art, and `Inter` / `Monospace` fonts.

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
| `↑` / `↓` or `k` / `j`               | Move list                                               |
| `gg` / `G`                           | Jump to top / bottom item                               |
| `Ctrl+D` / `Ctrl+U`                  | Jump half-page down / up                                |
| `Enter`                              | Play focused track                                      |
| `o` (or `Shift+F10`)                 | Open track context menu                                 |
| `a`                                  | Add focused/selected track(s) to playlist               |
| `x` / `Shift+J` `Shift+K` / `Ctrl+A` | Toggle / range / select all tracks (`Esc` clears)       |
| `d` / `Delete`                       | Remove focused queue item                               |
| `/` or `Shift+/` or `Ctrl+K`         | Focus search                                            |
| `gf` `gl` `gp` `gr` `gs` / `1`–`5`   | Go to Folders / Library / Playlists / Recent / Settings |
| `Alt+←` / `Alt+→`                    | Back / Forward                                          |
| `Ctrl+B`                             | Toggle sidebar                                          |
| `Esc`                                | Close menu / fullscreen / clear selection / close panel |

## Getting Started

The Rust app lives in `rust/` (until migration from electron happens) and requires Rust/Cargo plus standard Linux Wayland/audio development libraries (`alsa-lib`, `dbus`, `fontconfig`, `libxcb`, `libxkbcommon`, `vulkan-icd-loader`, `wayland`, `pkgconf`, `cmake`, `clang`).

```bash
# Run in dev mode
cargo run --manifest-path rust/Cargo.toml

# Build release binary
cargo build --manifest-path rust/Cargo.toml --release
./rust/target/release/musync
```

### Build & Install on Arch Linux (`pacman`)

```bash
cd rust && makepkg -si
```

Or install the `.pkg.tar.zst` artifact built by GitHub Actions:

```bash
sudo pacman -U musync-1.0.0-1-x86_64.pkg.tar.zst
```

### Checks

```bash
cargo fmt --manifest-path rust/Cargo.toml --check
cargo clippy --manifest-path rust/Cargo.toml --all-targets -- -D warnings
```

## License

Apache-2.0 — see [license](license).
