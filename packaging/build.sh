#!/bin/bash
# Bouwt het pakket uit de laatste commit van deze map. Resultaat: dist/*.pkg.tar.zst
set -euo pipefail
cd "$(dirname "$0")/.."
REPO="$PWD"
# Buiten je eigen map bouwen: het bouwpad komt in het pakket te staan.
B=/var/tmp/msi-center-pkg
mkdir -p "$B" dist
cp packaging/PKGBUILD packaging/msi-center-linux.install "$B/"
cd "$B"
MSI_CENTER_SRC="git+file://$REPO#commit=$(git -C "$REPO" rev-parse HEAD)" \
    PACKAGER="kefke99 <17219905+kefke99@users.noreply.github.com>" \
    BUILDDIR="$B/build" SRCDEST="$B/src" PKGDEST="$REPO/dist" PKGEXT=.pkg.tar.zst \
    makepkg -f -C --noconfirm "$@"
