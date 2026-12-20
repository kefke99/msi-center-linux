#!/bin/bash
# MSI Center installeren (of updaten). Gewoon starten met: ./install.sh
set -euo pipefail
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
    echo "Rust ontbreekt. Installeer het eerst met:  sudo pacman -S --needed rust"
    exit 1
fi

echo "1/4 Bouwen (eerste keer duurt een paar minuten)…"
cargo build --release

echo "2/4 App, icoon en menu-item plaatsen"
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

echo "3/4 Equalizer voor de koptelefoon (PipeWire)"
EQ_DIR="$HOME/.config/pipewire/filter-chain.conf.d"
EQ_NEW="$EQ_DIR/msi-center-headset-eq.conf"
EQ_OLD="$EQ_DIR/razer-barracuda-eq.conf"
BACKUP="$HOME/.config/msi-center/backup"
# Alleen als de koptelefoon (USB 1532:0574) er is, of de equalizer al eerder is ingesteld.
if [ -f "$EQ_NEW" ] || [ -f "$EQ_OLD" ] || grep -qs '^PRODUCT=1532/574/' /sys/bus/usb/devices/*/uevent; then
    EQ_ARGS=()
    mkdir -p "$BACKUP"
    if [ -f "$EQ_OLD" ]; then
        # De bekende eerdere EQ is omgerekend naar de preset "Mijn EQ".
        if echo "0e3a0b6c8fb8072b60c551c1abc3135f23bce9b7aa6972b20352a4fbd9769afd  $EQ_OLD" | sha256sum -c --status; then
            EQ_ARGS=(--mijn-eq)
        else
            echo "    Let op: je oude EQ is aangepast en kan niet worden omgerekend. Je begint met 'Plat'."
        fi
        mv --backup=numbered "$EQ_OLD" "$BACKUP/"
        echo "    Oude EQ bewaard in $BACKUP (uninstall.sh zet hem terug)"
    fi
    EQ_BEFORE="$(cat "$EQ_NEW" 2>/dev/null || true)"
    "$HOME/.local/bin/msi-center" --eq-install "${EQ_ARGS[@]}"
    if ! systemctl --user is-enabled --quiet filter-chain.service; then
        systemctl --user enable --quiet filter-chain.service
        touch "$BACKUP/filter-chain-aangezet"
    fi
    if [ "$EQ_BEFORE" != "$(cat "$EQ_NEW")" ] || ! systemctl --user is-active --quiet filter-chain.service; then
        systemctl --user restart filter-chain.service
        echo "    Equalizer actief (je geluid kan heel even haperen)"
    fi
else
    echo "    Geen Razer Barracuda X Chroma gevonden: overgeslagen."
    echo "    Heb je hem wel? Steek de dongle erin en start ./install.sh opnieuw."
fi

if pgrep -x -u "$USER" msi-center >/dev/null; then
    echo "    De app stond open en wordt opnieuw gestart"
    pkill -x -u "$USER" msi-center || true
    for _ in $(seq 50); do pgrep -x -u "$USER" msi-center >/dev/null || break; sleep 0.1; done
    setsid "$HOME/.local/bin/msi-center" >/dev/null 2>&1 < /dev/null &
fi

echo "4/4 Systeemdeel"
if [ -f /etc/systemd/system/msi-center-restore.service ] &&
    cmp -s system/msi-center-apply /usr/local/lib/msi-center/msi-center-apply &&
    cmp -s system/70-msi-center-headset.rules /etc/udev/rules.d/70-msi-center-headset.rules; then
    echo "    Systeemdeel is al geïnstalleerd en up-to-date."
else
    echo "    Voer nu zelf uit (geeft de app rechten en zet de opstart-service klaar):"
    echo
    echo "        sudo ./system/install-system.sh"
    echo
    echo "    Was dit de eerste installatie? Log daarna uit en weer in."
fi

echo
echo "Klaar. Je vindt MSI Center in het startmenu."
