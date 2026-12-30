# Maintainer: dodiz <donato.dizenzo96@gmail.com>
pkgname=musync
pkgver=0.4
pkgrel=1
pkgdesc="Minimal desktop music player for local files and OpenSubsonic (Rust + GPUI)"
arch=('x86_64')
url="https://github.com/dodiz/musync"
license=('Unlicense')
depends=(
  'alsa-lib'
  'dbus'
  'fontconfig'
  'gcc-libs'
  'glibc'
  'hicolor-icon-theme'
  'libxcb'
  'libxkbcommon'
  'libxkbcommon-x11'
  'vulkan-icd-loader'
  'wayland'
)
makedepends=('cargo' 'pkgconf' 'cmake' 'clang')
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
  install -Dm644 "license" "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
