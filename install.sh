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
sed "s|@BIN@|$HOME/.local/bin/msi-center|" assets/msi-center-cycle-shift.desktop > "$HOME/.local/share/applications/msi-center-cycle-shift.desktop"
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
kbuildsycoca6 >/dev/null 2>&1 || true

# Sneltoets Meta+Alt+M: volgende shift mode (alleen bij de eerste installatie)
if ! grep -q 'msi-center-cycle-shift.desktop' "$HOME/.config/kglobalshortcutsrc" 2>/dev/null; then
    ID="['msi-center-cycle-shift.desktop','_launch','MSI Center: shift mode wisselen','MSI Center: shift mode wisselen']"
    gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
        --method org.kde.KGlobalAccel.doRegister "$ID" >/dev/null 2>&1 &&
    gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
        --method org.kde.KGlobalAccel.setForeignShortcut "$ID" "[402653261]" >/dev/null 2>&1 &&
    echo "    Sneltoets Meta+Alt+M ingesteld (shift mode wisselen)"
fi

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
