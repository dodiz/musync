pkgname=musync
pkgver=1.1
pkgrel=1
pkgdesc="Offline local folder desktop music player (Rust + GPUI)"
arch=('x86_64')
license=('Apache-2.0')
depends=('alsa-lib' 'dbus' 'fontconfig' 'libxcb' 'libxkbcommon' 'libxkbcommon-x11' 'vulkan-icd-loader' 'wayland')
makedepends=('rust' 'cargo' 'pkgconf' 'cmake' 'clang')
source=()
options=('!debug' '!lto')

build() {
  cd "$startdir"
  cargo build --release --locked
}

package() {
  cd "$startdir"
  install -Dm755 "target/release/musync" "$pkgdir/usr/bin/musync"
  install -Dm644 "musync.desktop" "$pkgdir/usr/share/applications/musync.desktop"
  install -Dm644 "assets/icon.png" "$pkgdir/usr/share/icons/hicolor/512x512/apps/musync.png"
  install -Dm644 "assets/app-icon.svg" "$pkgdir/usr/share/icons/hicolor/scalable/apps/musync.svg"
}
