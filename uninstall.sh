#!/bin/bash
# MSI Center volledig verwijderen. Gewoon starten met: ./uninstall.sh
set -uo pipefail
cd "$(dirname "$0")"

# Nederlands als je systeem Nederlands is, anders Engels.
case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in nl*) NL=1 ;; *) NL= ;; esac
t() { if [ -n "$NL" ]; then echo "$1"; else echo "$2"; fi; }

t "Equalizer voor de koptelefoon verwijderen" \
    "Removing the headset equalizer"
EQ_DIR="$HOME/.config/pipewire/filter-chain.conf.d"
BACKUP="$HOME/.config/msi-center/backup"
if [ -f "$EQ_DIR/msi-center-headset-eq.conf" ]; then
    rm -f "$EQ_DIR/msi-center-headset-eq.conf"
    if [ -f "$BACKUP/razer-barracuda-eq.conf" ]; then
        if ! cp -n "$BACKUP/razer-barracuda-eq.conf" "$EQ_DIR/"; then
            t "Je oude EQ kon niet worden teruggezet. Er is verder niets verwijderd." \
                "Your old EQ could not be restored. Nothing else was removed."
            exit 1
        fi
        t "    Je oude EQ (razer-barracuda-eq.conf) is teruggezet" \
            "    Your old EQ (razer-barracuda-eq.conf) was restored"
    fi
    if [ -f "$BACKUP/filter-chain-aangezet" ]; then
        systemctl --user disable --now --quiet filter-chain.service
    else
        systemctl --user restart filter-chain.service
    fi
    rmdir "$EQ_DIR" "$HOME/.config/pipewire" 2>/dev/null
fi

t "App, icoon, menu-item, sneltoets, autostart en instellingen verwijderen" \
    "Removing the app, icon, menu entry, shortcut, autostart and settings"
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
    t "Systeemdeel verwijderen (je wachtwoord wordt gevraagd):" \
        "Removing the system part (asks for your password):"
    sudo ./system/uninstall-system.sh
fi

echo
t "MSI Center is verwijderd." \
    "MSI Center has been removed."
t "De driver en Rust heb je apart geïnstalleerd; zie README als je die ook weg wilt." \
    "You installed the driver and Rust separately; see the README if you want to remove those too."
