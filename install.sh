#!/bin/bash
# MSI Center installeren (of updaten). Gewoon starten met: ./install.sh
set -euo pipefail
cd "$(dirname "$0")"

# Nederlands als je systeem Nederlands is, anders Engels.
case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in nl*) NL=1 ;; *) NL= ;; esac
t() { if [ -n "$NL" ]; then echo "$1"; else echo "$2"; fi; }

if ! command -v cargo >/dev/null; then
    t "Rust ontbreekt. Installeer het eerst met:  sudo pacman -S --needed rust" \
        "Rust is missing. Install it first with:  sudo pacman -S --needed rust"
    exit 1
fi

t "1/4 Bouwen (eerste keer duurt een paar minuten)…" \
    "1/4 Building (takes a few minutes the first time)…"
cargo build --release
# Het hulpprogramma voor Auto Tune draait als root en bevat daarom geen interfacecode.
cargo build --release --manifest-path autotune/Cargo.toml

t "2/4 App, icoon en menu-item plaatsen" \
    "2/4 Installing the app, icon and menu entry"
install -Dm755 target/release/msi-center "$HOME/.local/bin/msi-center"
install -Dm644 assets/msi-center.svg "$HOME/.local/share/icons/hicolor/scalable/apps/msi-center.svg"
mkdir -p "$HOME/.local/share/applications"
sed "s|@BIN@|$HOME/.local/bin/msi-center|" assets/msi-center.desktop > "$HOME/.local/share/applications/msi-center.desktop"
sed "s|@BIN@|$HOME/.local/bin/msi-center|" assets/msi-center-cycle-shift.desktop > "$HOME/.local/share/applications/msi-center-cycle-shift.desktop"
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
kbuildsycoca6 >/dev/null 2>&1 || true

# Sneltoets Meta+Alt+M: volgende shift mode (alleen bij de eerste installatie)
if ! grep -q 'msi-center-cycle-shift.desktop' "$HOME/.config/kglobalshortcutsrc" 2>/dev/null; then
    NAME="$(t 'MSI Center: shift mode wisselen' 'MSI Center: switch shift mode')"
    ID="['msi-center-cycle-shift.desktop','_launch','$NAME','$NAME']"
    gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
        --method org.kde.KGlobalAccel.doRegister "$ID" >/dev/null 2>&1 &&
    gdbus call --session --dest org.kde.kglobalaccel --object-path /kglobalaccel \
        --method org.kde.KGlobalAccel.setForeignShortcut "$ID" "[402653261]" >/dev/null 2>&1 &&
    t "    Sneltoets Meta+Alt+M ingesteld (shift mode wisselen)" "    Shortcut Meta+Alt+M set (switch shift mode)"
fi

t "3/4 Equalizer voor de koptelefoon (PipeWire)" \
    "3/4 Equalizer for the headset (PipeWire)"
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
            t "    Let op: je oude EQ is aangepast en kan niet worden omgerekend. Je begint met 'Plat'." \
                "    Note: your old EQ was modified and cannot be converted. You start with 'Flat'."
        fi
        mv --backup=numbered "$EQ_OLD" "$BACKUP/"
        t "    Oude EQ bewaard in $BACKUP (uninstall.sh zet hem terug)" \
            "    Old EQ kept in $BACKUP (uninstall.sh puts it back)"
    fi
    EQ_BEFORE="$(cat "$EQ_NEW" 2>/dev/null || true)"
    "$HOME/.local/bin/msi-center" --eq-install "${EQ_ARGS[@]}"
    if ! systemctl --user is-enabled --quiet filter-chain.service; then
        systemctl --user enable --quiet filter-chain.service
        touch "$BACKUP/filter-chain-aangezet"
    fi
    if [ "$EQ_BEFORE" != "$(cat "$EQ_NEW")" ] || ! systemctl --user is-active --quiet filter-chain.service; then
        systemctl --user restart filter-chain.service
        t "    Equalizer actief (je geluid kan heel even haperen)" \
            "    Equalizer active (your sound may stutter for a moment)"
    fi
else
    t "    Geen Razer Barracuda X Chroma gevonden: overgeslagen." \
        "    No Razer Barracuda X Chroma found: skipped."
    t "    Voor elke koptelefoon: open de app, ga naar Audio en klik op 'Stel in'." \
        "    For any headset: open the app, go to Audio and click 'Set up'."
fi

if pgrep -x -u "$USER" msi-center >/dev/null; then
    t "    De app stond open en wordt opnieuw gestart" \
        "    The app was open and is being restarted"
    pkill -x -u "$USER" msi-center || true
    for _ in $(seq 50); do pgrep -x -u "$USER" msi-center >/dev/null || break; sleep 0.1; done
    setsid "$HOME/.local/bin/msi-center" >/dev/null 2>&1 < /dev/null &
fi

t "4/4 Systeemdeel" \
    "4/4 System part"
if [ -f /etc/systemd/system/msi-center-restore.service ] &&
    cmp -s system/msi-center-apply /usr/local/lib/msi-center/msi-center-apply &&
    cmp -s system/70-msi-center-headset.rules /etc/udev/rules.d/70-msi-center-headset.rules &&
    cmp -s autotune/target/release/msi-autotune /usr/local/lib/msi-center/msi-autotune; then
    t "    Systeemdeel is al geïnstalleerd en up-to-date." \
        "    The system part is already installed and up to date."
else
    t "    Voer nu zelf uit (geeft de app rechten en zet de opstart-service klaar):" \
        "    Now run this yourself (gives the app access and sets up the startup service):"
    echo
    echo "        sudo ./system/install-system.sh"
    echo
    t "    Was dit de eerste installatie? Log daarna uit en weer in." \
        "    Was this the first installation? Then log out and back in."
fi

echo
t "Klaar. Je vindt MSI Center in het startmenu." \
    "Done. You can find MSI Center in the start menu."
