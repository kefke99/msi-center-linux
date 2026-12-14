#!/bin/bash
# MSI Center volledig verwijderen. Gewoon starten met: ./uninstall.sh
set -uo pipefail
cd "$(dirname "$0")"

echo "App, icoon, menu-item, autostart en instellingen verwijderen"
rm -f "$HOME/.local/bin/msi-center"
rm -f "$HOME/.local/share/icons/hicolor/scalable/apps/msi-center.svg"
rm -f "$HOME/.local/share/applications/msi-center.desktop"
rm -f "$HOME/.config/autostart/msi-center.desktop"
rm -rf "$HOME/.config/msi-center"
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
kbuildsycoca6 >/dev/null 2>&1 || true

if [ -e /etc/systemd/system/msi-center-restore.service ] || [ -e /usr/local/lib/msi-center ]; then
    echo
    echo "Systeemdeel verwijderen (je wachtwoord wordt gevraagd):"
    sudo ./system/uninstall-system.sh
fi

echo
echo "MSI Center is verwijderd."
echo "De driver en Rust heb je apart geïnstalleerd; zie README als je die ook weg wilt."
