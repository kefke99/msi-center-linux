#!/bin/bash
# MSI Center installeren (of updaten). Gewoon starten met: ./install.sh
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
    echo "Rust ontbreekt. Installeer het eerst met:  sudo pacman -S --needed rust"
    exit 1
fi

echo "1/3 Bouwen (eerste keer duurt een paar minuten)…"
cargo build --release

echo "2/3 App, icoon en menu-item plaatsen"
install -Dm755 target/release/msi-center "$HOME/.local/bin/msi-center"
install -Dm644 assets/msi-center.svg "$HOME/.local/share/icons/hicolor/scalable/apps/msi-center.svg"
mkdir -p "$HOME/.local/share/applications"
sed "s|@BIN@|$HOME/.local/bin/msi-center|" assets/msi-center.desktop > "$HOME/.local/share/applications/msi-center.desktop"
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
kbuildsycoca6 >/dev/null 2>&1 || true

echo "3/3 Systeemdeel"
if [ -f /etc/systemd/system/msi-center-restore.service ] && cmp -s system/msi-center-apply /usr/local/lib/msi-center/msi-center-apply; then
    echo "    Systeemdeel is al geïnstalleerd en up-to-date."
else
    echo "    Voer nu zelf uit (geeft de app rechten en zet de opstart-service klaar):"
    echo
    echo "        sudo ./system/install-system.sh"
    echo
    echo "    Log daarna uit en weer in."
fi

echo
echo "Klaar. Je vindt MSI Center in het startmenu."
