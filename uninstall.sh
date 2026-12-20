#!/bin/bash
# MSI Center volledig verwijderen. Gewoon starten met: ./uninstall.sh
set -uo pipefail
cd "$(dirname "$0")"

echo "Equalizer voor de koptelefoon verwijderen"
EQ_DIR="$HOME/.config/pipewire/filter-chain.conf.d"
BACKUP="$HOME/.config/msi-center/backup"
if [ -f "$EQ_DIR/msi-center-headset-eq.conf" ]; then
    rm -f "$EQ_DIR/msi-center-headset-eq.conf"
    if [ -f "$BACKUP/razer-barracuda-eq.conf" ]; then
        if ! cp -n "$BACKUP/razer-barracuda-eq.conf" "$EQ_DIR/"; then
            echo "Je oude EQ kon niet worden teruggezet. Er is verder niets verwijderd."
            exit 1
        fi
        echo "    Je oude EQ (razer-barracuda-eq.conf) is teruggezet"
    fi
    if [ -f "$BACKUP/filter-chain-aangezet" ]; then
        systemctl --user disable --now --quiet filter-chain.service
    else
        systemctl --user restart filter-chain.service
    fi
    rmdir "$EQ_DIR" "$HOME/.config/pipewire" 2>/dev/null
fi

echo "App, icoon, menu-item, sneltoets, autostart en instellingen verwijderen"
rm -f "$HOME/.local/bin/msi-center"
rm -f "$HOME/.local/share/icons/hicolor/scalable/apps/msi-center.svg"
rm -f "$HOME/.local/share/applications/msi-center.desktop"
rm -f "$HOME/.config/autostart/msi-center.desktop"
rm -rf "$HOME/.config/msi-center"
rm -f "$HOME/.local/share/applications/msi-center-cycle-shift.desktop"
gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
    --method org.kde.KGlobalAccel.unregister 'msi-center-cycle-shift.desktop' '_launch' >/dev/null 2>&1 || true
kwriteconfig6 --file kglobalshortcutsrc --group services --group msi-center-cycle-shift.desktop --key _launch --delete 2>/dev/null || true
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
