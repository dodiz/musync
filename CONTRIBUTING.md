# Contributing to Musync

Thanks for contributing! Musync is a strictly offline **Rust + GPUI** desktop music player built for **Linux / Wayland first (Hyprland)**.

## Guidelines

- **Stay 100% offline** — Do not introduce external network calls, analytics, telemetry, accounts, or remote assets. Embed icons/assets at compile time via `include_bytes!`.
- **Keep Wayland/Hyprland first** — Layouts must stay responsive down to narrow tiled windows and respect native Wayland scaling.
- **No emoji icons** — Use embedded Lucide SVGs in `assets/icons/` through `src/ui/icons.rs`.
- **Keep audio responsive** — Never block the UI thread or audio callback with disk I/O, tag parsing, or waveform decoding.

## Development

Requires Rust/Cargo and Linux Wayland/audio dev libraries (`alsa-lib`, `dbus`, `fontconfig`, `libxcb`, `libxkbcommon`, `vulkan-icd-loader`, `wayland`, `pkgconf`, `cmake`, `clang`).

```bash
cargo run            # run in debug mode
cargo build --release # build optimized binary at target/release/musync
makepkg -si          # build & install Arch package via pacman
```

## Project Layout

- `src/main.rs` — App entrypoint and GPUI Wayland window setup.
- `src/models.rs` — Core data types, settings, theme/font enums, and formatting helpers.
- `src/theme.rs` — Color palettes, typography scale, and layout constants.
- `src/db.rs` — Bundled `rusqlite` SQLite store (`~/.local/share/musync/musync.db`, WAL mode).
- `src/library.rs` — Recursive folder scanner, `lofty` metadata/cover/lyrics extraction, `notify` watcher, and `nucleo-matcher` fuzzy search.
- `src/cover_cache.rs` — In-memory thumbnail/full cover cache and dynamic accent color extraction.
- `src/playlist.rs` — `.m3u` / `.m3u8` parser and serializer.
- `src/lyrics.rs` — Synced `.lrc` and plain lyrics parser.
- `src/audio/` — `symphonia` + `cpal` playback engine (`mod.rs`), `biquad` EQ / crossfeed / AutoEq importer (`dsp.rs`), and lazy peak extractor (`waveform.rs`).
- `src/tray.rs` — Native Wayland StatusNotifierItem tray (`ksni`).
- `src/mpris.rs` — MPRIS2 media controls (`souvlaki`).
- `src/ui/` — GPUI shell (`shell.rs`), state & keyboard navigation (`state.rs`), pages (`pages.rs`), fullscreen view (`fullscreen.rs`), Lucide icon registry (`icons.rs`), and shared widgets (`widgets.rs`).
- `assets/` — App icons and embedded Lucide SVGs.
- `PKGBUILD` & `musync.desktop` — Arch Linux packaging metadata.

## Checks

Run before opening a PR:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo build --release
```
