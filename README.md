# Musync

![](preview.png)

A fast, minimal desktop music player written in **Rust** with **GPUI**, built for **Linux / Wayland first (Hyprland)**.

> [!NOTE]
> **AI Disclaimer:** AI coding assistants were heavily used throughout the development of this project.
> Better disclaimer: This project has become completely vibecoded slop, but I've been using it daily 
> and it looks fine. Uses about a maximum of 260MB of RAM, somehow, but it remain constant after many use. 
> Made it because I wanted an easy integration with discord. Enjoy.

- Native GPU-accelerated UI (`gpui` + `wgpu` / Vulkan) with automatic Wayland fractional scaling
- Minimal & self-hosted friendly — plays local folders and optional OpenSubsonic / Subsonic servers (Navidrome, Gonic, Airsonic, etc.) with no telemetry or ads
- Built-in Discord bot streaming & Rich Presence — stream live playback straight to Discord voice channels with your own bot token, slash commands, and *Listening to…* status (zero network/IPC activity while disabled)
- Cast to Device (Google Cast & DLNA / UPnP) — stream local files, album art, and OpenSubsonic tracks to Chromecast, Nest, Google TV, Sonos, and DLNA renderers with Spotify Connect-style playback & volume sync
- Bundled Lucide SVG icons, SQLite cache, and pure-Rust audio decoding in a single native binary
- Neat design, inspired by Monochrome

## Features

- **Unified Sources (Local Folders + OpenSubsonic / Subsonic)** — Connect multiple local music folders (via native XDG portal dialogs `rfd`, live recursive `notify` watching, and incremental diff scanning) alongside OpenSubsonic / Subsonic servers such as **Navidrome**, Gonic, Airsonic, Ampache, and LMS. Remote tracks stream progressively in their original format with a configurable LRU disk cache (or `Off` for zero retention), lazy deduplicated cover art caching, and automatic Now Playing / scrobbling.
- **Discord Bot Streaming & Rich Presence (opt-in)** — Stream live playback straight from Musync into Discord voice channels using your own bot token (`serenity` + `songbird` with DAVE E2EE and statically bundled `libopus`). Switch between **Discord Only** and **Discord + Local** output, adjust bot volume independently, auto-pause on connect/disconnect, auto-leave empty channels, and control playback from the player-bar Discord popover (multi-server voice picker & quick **Commands** toggle) or via Discord slash commands (`/join`, `/leave`, `/play`, `/search`, `/playlist`, `/pause`, `/skip`, `/prev`, `/queue`, `/clear`, `/np`, `/shuffle`) with `Voice Channel`, `Everyone`, or `Allowlist` access control. Also supports cross-platform **Rich Presence** IPC (*Listening to…* with seek-synced timestamps), debounced **Now Playing** channel/webhook embeds, and a guided **Settings → Discord** setup wizard with invite link generator.
- **Cast to Device (Google Cast & DLNA / UPnP)** — Discover Chromecast / Google TV / Nest speakers (mDNS `_googlecast._tcp.local` & Avahi) and DLNA / UPnP MediaRenderers (SSDP + manual IP entry) from the player bar (**`C`**). Streams local files, album artwork, and proxied OpenSubsonic tracks over a session-scoped LAN HTTP/1.1 Range bridge (`TCP 47830–47839`, with automatic Symphonia 16-bit WAV PCM transcoding for unsupported codecs) and mirrors play/pause, seek, queue auto-advance, and device volume.
- **Instant startup cache** — Metadata, settings, favorites, history, playlists (including cached server playlists for offline browsing), and `128px` cover thumbnails are persisted in SQLite (`~/.local/share/musync/musync.db`, WAL mode) so the library renders immediately on launch.
- **Portable & synced playlists** — Supports local SQLite playlists, `.m3u` / `.m3u8` folder playlists (compatible with VLC, mpv, foobar2000), and two-way synced OpenSubsonic server playlists (add, remove, reorder, rename, create, and delete).
- **Pure-Rust audio & DSP** — Decodes FLAC, MP3, M4A/AAC, ALAC, WAV, OGG/Vorbis, MKV, and CAF via `symphonia`, outputting directly through `cpal` (PipeWire/ALSA) with instant click-free pause/resume. Includes ReplayGain (`Off` / `Track` / `Album` + preamp + peak limiting), 10-band parametric EQ (`biquad`), AutoEq `.txt`/`.csv` import, Bauer bs2b crossfeed, mono audio, exponential volume, playback speed (`0.25x–3.0x`), sleep timer, and lazy waveform seek bar.
- **Desktop integration** — Native Wayland StatusNotifierItem system tray (`ksni`) and MPRIS2 media controls (`souvlaki` / `playerctl`).
- **Instant offline search** — Fuzzy search across tracks, albums, and artists with `nucleo-matcher`.
- **Responsive UI & theming** — Adapts cleanly to narrow/tiled Hyprland windows. Includes `GTK` (live-reloads `~/.config/gtk-4.0/gtk.css` / `gtk-3.0/gtk.css`), `Dark`, and `Light` themes, dynamic accent extraction from cover art, and `Inter` / `Monospace` fonts.

## Shortcuts

| Key                                  | Action                                                  |
| ------------------------------------ | ------------------------------------------------------- |
| `Space`                              | Play / Pause                                            |
| `←` / `→`                            | Seek ±5s                                                |
| `Shift+←` / `Shift+→`                | Previous / Next track                                   |
| `↑` / `↓` (or `Shift+↑`/`↓`, `-`/`=`)| Volume ±5%                                              |
| `M`                                  | Mute / Unmute                                           |
| `S` / `R`                            | Toggle Shuffle / Cycle Repeat                           |
| `Shift+L` / `Q`                      | Toggle Lyrics / Queue panel                             |
| `C`                                  | Open Cast device picker popover                         |
| `F`                                  | Toggle fullscreen player                                |
| `h` / `j` / `k` / `l` (`Tab`)        | Navigate lists, grids, sidebar, tabs & focus zones      |
| `gg` / `G`                           | Jump to top / bottom item                               |
| `Ctrl+D` / `Ctrl+U`                  | Jump half-page down / up                                |
| `Enter`                              | Play focused track / activate context menu item         |
| `l` / `o` (or `Shift+F10`)           | Open focused track context menu (`h` / `Esc` closes)    |
| `p` (or `a`)                         | Toggle focused/selected track(s) in playlist            |
| `x` / `Shift+J` `Shift+K` / `Ctrl+A` | Toggle / range / select all tracks (`Esc` clears)       |
| `d` / `Delete`                       | Remove focused queue item                               |
| `/` or `Ctrl+K`                      | Search library (or filter inside open playlist)         |
| `Ctrl+B` / `gp`                      | Toggle / focus Playlists sidebar                        |
| `gf` `gl` `gs` / `1`–`2` / `Ctrl+,`  | Go to Sources tab / Library / Settings                  |
| `Ctrl+Tab` / `Ctrl+Shift+Tab`        | Next / previous Library tab                             |
| `F5` / `Ctrl+R`                      | Sync all sources                                        |
| `Ctrl+Z`                             | Undo last edit (or text input edit)                     |
| `Ctrl+Shift+Z` / `Ctrl+Y`            | Redo                                                    |
| `Backspace` / `Alt+←` / `Alt+→`      | Back / Forward                                          |
| `Esc`                                | Close menu / fullscreen / clear selection / close panel |

## Getting Started

Requires Rust/Cargo plus standard Linux Wayland/audio development libraries (`alsa-lib`, `dbus`, `fontconfig`, `libxcb`, `libxkbcommon`, `vulkan-icd-loader`, `wayland`, `pkgconf`, `cmake`, `clang`).

```bash
# Run in dev mode
cargo run

# Run with live UI hot-reload (official GPUI 0.3 hot-reload feature)
cargo binstall dioxus-cli # or: cargo install dioxus-cli
dx serve --hot-patch --features hot-reload

# Build release binary
cargo build --release
./target/release/musync

# Optional: build without Discord or Cast support
cargo build --release --no-default-features
```

For faster incremental Linux linking in dev mode, you can also configure `lld` in `~/.cargo/config.toml`:

```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=lld"]
```

### Build & Install on Arch Linux (`pacman`)

```bash
makepkg -si
```

Or install the `.pkg.tar.zst` artifact built by GitHub Actions:

```bash
sudo pacman -U musync-1.4-1-x86_64.pkg.tar.zst
```

### Checks

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

## License

Unlicense — see [license](license).
