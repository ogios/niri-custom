# Maintainer: cosmo <aur@dawnson.is>
# Maintainer: FreeFull <jazz2rulez@gmail.com>
# Contributor: Julius Michaelis <gitter@liftm.de.de>
# Contributor: Nebulosa  <nebulosa2007-at-yandex-dot-ru>

## The following variable can be customized at build time.
## Use env or export to change at your wish
##
##   Example: env _sccache=y makepkg -sc
##
## Default is: None => not use sccache
##
## More info: https://github.com/mozilla/sccache
: ${_sccache:=}

pkgname=niri-custom-git
pkgver=f9be2c8
pkgrel=3
pkgdesc="Scrollable-tiling Wayland compositor"
arch=(x86_64 aarch64)
url="https://github.com/ogios/${pkgname%-git}"
license=(GPL-3.0-or-later)
depends=(cairo glib2 libdisplay-info libinput libpipewire libxkbcommon mesa pango pixman seatd)
makedepends=(clang rust git makepkg-git-lfs-proto)
[[ -n ${_sccache} ]] && makedepends+=(sccache)
optdepends=('fuzzel: application launcher similar to rofi drun mode'
            'waybar: highly customizable Wayland bar'
            'alacritty: a cross-platform OpenGL terminal emulator'
            'mako: notification daemon for Wayland'
            'swaybg: wallpaper tool for Wayland compositors'
            'swaylock: screen locker for Wayland'
            'xdg-desktop-portal-gtk: implements most of the basic functionality'
            'xdg-desktop-portal-gnome: screencasting support'
            'gnome-keyring: implements the secret portal, for certain apps to work'
            'polkit-gnome: when apps need to ask for root permissions')
provides=(${pkgname%-git}=${pkgver} niri=${pkgver})
conflicts=(${pkgname%-git}-bin ${pkgname%-git} niri niri-bin niri-git)
options=(!debug !lto !strip)
source=(${pkgname%-git}::git-lfs+$url.git smithay-nvidia-read-fence.patch)
b2sums=('SKIP'
        '18d3bab2a87e8719fab014c9d66ee7f516508430613f66831d2824feea016777e7dd26bb80f47022b30438804adcd69d5400a717f5bda5fa0cbbefedc865cbc0')

pkgver() {
  cd ${pkgname%-git}
  git describe --always --long --tags --abbrev=7 | sed 's/\([^-]*-g\)/r\1/;s/-/./g;s/^v//'
}

prepare() {
  cd ${pkgname%-git}
  # Tuning cargo
  export CARGO_HOME=${srcdir}/${pkgname%-git}/.cargo    # Download all to src directory, not in ~/.cargo

  cargo fetch --locked --target "$(rustc -vV | sed -n 's/host: //p')"
}

build() {
  cd ${pkgname%-git}

  # Tuning rust compiler
  export RUSTFLAGS="--remap-path-prefix=${srcdir}=/"    # Prevent warning: 'Package contains reference to $srcdir'
  [[ -n ${_sccache} ]] && export RUSTC_WRAPPER=sccache  # If $_sccache not empty, build using binary cache

  # Tuning cargo
  export CARGO_HOME=${srcdir}/${pkgname%-git}/.cargo    # Use downloaded earlier from src directory, not from ~/.cargo
  export CARGO_TARGET_DIR=target                        # Place the output in target relative to the current directory

  # Override only this build's Smithay; leave the shared Cargo checkout untouched.
  local smithay_rev=2bfaac35071c939d093102ccb4edec072c55fe5b
  local checkout=("$CARGO_HOME"/git/checkouts/smithay-*/"${smithay_rev:0:7}")
  local patched="$srcdir/smithay-nvidia"
  [[ $(git -C "${checkout[0]}" rev-parse HEAD) == "$smithay_rev" ]] || return 1
  mkdir -p "$patched"
  git -C "${checkout[0]}" archive "$smithay_rev" | tar -x -C "$patched"
  patch -d "$patched" -p1 --fuzz=0 < "$srcdir/smithay-nvidia-read-fence.patch"

  # The two path dependencies have no git source in the package-local lockfile.
  local overrides=(
    --config 'patch."https://github.com/Smithay/smithay.git".smithay.path="../smithay-nvidia"'
    --config 'patch."https://github.com/Smithay/smithay.git".smithay-drm-extras.path="../smithay-nvidia/smithay-drm-extras"'
  )
  (
    cp Cargo.lock "$srcdir/Cargo.lock.original"
    trap 'cp "$srcdir/Cargo.lock.original" Cargo.lock' EXIT
    sed -i "\\|^source = \"git+https://github.com/Smithay/smithay.git?rev=$smithay_rev#$smithay_rev\"$|d" Cargo.lock
    cargo build --frozen --release "${overrides[@]}"
  )
}

package() {
  cd ${pkgname%-git}
  # install -Dm755 target/release/${pkgname%-git}                       -t ${pkgdir}/usr/bin/
  install -Dm755 target/release/niri                       -t ${pkgdir}/usr/bin/
  install -Dm755 resources/niri-session                    -t ${pkgdir}/usr/bin/
  install -Dm644 resources/default-config.kdl                         -t ${pkgdir}/usr/share/doc/niri
  install -Dm644 resources/niri.desktop                    -t ${pkgdir}/usr/share/wayland-sessions/
  install -Dm644 resources/niri-portals.conf               -t ${pkgdir}/usr/share/xdg-desktop-portal/
  install -Dm644 resources/niri{.service,-shutdown.target} -t ${pkgdir}/usr/lib/systemd/user/
}
