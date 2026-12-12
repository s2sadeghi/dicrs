pkgname=dicrs
pkgver=1.2.0
pkgrel=1
pkgdesc="Lightweight terminal dictionary application"
arch=('x86_64')
url="https://github.com/s2sadeghi/dicrs"
license=('GPL-3.0-or-later')
depends=()
options=('!debug')

package() {
    if [[ ! -x "$startdir/target/release/dicrs" ]]; then
        error "Prebuilt binary not found. Run: cargo build --release --locked"
        return 1
    fi

    install -Dm755 "$startdir/target/release/dicrs" \
        "$pkgdir/usr/bin/dicrs"

    if [[ -f "$startdir/LICENSE" ]]; then
        install -Dm644 "$startdir/LICENSE" \
            "$pkgdir/usr/share/licenses/dicrs/LICENSE"
    fi
}