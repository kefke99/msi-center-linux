#!/bin/bash
# MSI Center - systeemdeel installeren. Start met: sudo ./system/install-system.sh
set -euo pipefail

# Nederlands als je systeem Nederlands is, anders Engels.
case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in nl*) NL=1 ;; *) NL= ;; esac
t() { if [ -n "$NL" ]; then echo "$1"; else echo "$2"; fi; }
if [ "$EUID" -ne 0 ]; then
    t "Start dit script met sudo: sudo ./system/install-system.sh" \
        "Run this script with sudo: sudo ./system/install-system.sh"
    exit 1
fi
USERNAME="${SUDO_USER:?Start dit script met sudo vanuit je eigen account}"
HERE="$(cd "$(dirname "$0")" && pwd)"

t "1/7 Groep 'msi' aanmaken en $USERNAME toevoegen" \
    "1/7 Creating group 'msi' and adding $USERNAME"
groupadd -r -f msi
usermod -aG msi "$USERNAME"

t "2/7 Hulpscripts plaatsen in /usr/local/lib/msi-center/" \
    "2/7 Installing helper scripts in /usr/local/lib/msi-center/"
install -Dm755 "$HERE/msi-center-apply" /usr/local/lib/msi-center/msi-center-apply
install -Dm755 "$HERE/msi-center-gpumode" /usr/local/lib/msi-center/msi-center-gpumode

t "3/7 udev-regels en polkit-regel plaatsen" \
    "3/7 Installing udev rules and polkit policy"
install -Dm644 "$HERE/99-msi-center.rules" /etc/udev/rules.d/99-msi-center.rules
install -Dm644 "$HERE/70-msi-center-headset.rules" /etc/udev/rules.d/70-msi-center-headset.rules
install -Dm644 "$HERE/org.msicenter.gpumode.policy" /usr/share/polkit-1/actions/org.msicenter.gpumode.policy

t "4/7 Map voor opgeslagen instellingen: /var/lib/msi-center" \
    "4/7 Folder for saved settings: /var/lib/msi-center"
install -d -m 2775 -g msi /var/lib/msi-center
if [ ! -f /var/lib/msi-center/state ]; then
    install -m 0664 -g msi /dev/null /var/lib/msi-center/state
fi

t "5/7 Opstart-service activeren (draait 1x bij opstarten en stopt dan)" \
    "5/7 Enabling the startup service (runs once at boot, then stops)"
install -Dm644 "$HERE/msi-center-restore.service" /etc/systemd/system/msi-center-restore.service
systemctl daemon-reload
systemctl enable msi-center-restore.service

t "6/7 Auto Tune klaarzetten (verandert nog niets aan je laptop)" \
    "6/7 Setting up Auto Tune (does not change your laptop yet)"
TUNE="$HERE/../autotune/target/release/msi-autotune"
if [ -x "$TUNE" ]; then
    # stress-ng controleert of de processor foutloos rekent.
    if ! command -v stress-ng >/dev/null && command -v pacman >/dev/null; then
        pacman -S --needed --noconfirm stress-ng
    fi
    install -Dm755 "$TUNE" /usr/local/lib/msi-center/msi-autotune
    install -Dm644 "$HERE/org.msicenter.autotune.policy" /usr/share/polkit-1/actions/org.msicenter.autotune.policy
    install -Dm644 -t /etc/systemd/system "$HERE/msi-autotune.service" "$HERE/msi-autotune-resume.service"
    systemctl daemon-reload
    systemctl enable msi-autotune.service msi-autotune-resume.service
    systemctl start msi-autotune.service
else
    t "    Overgeslagen: start eerst ./install.sh, dat bouwt Auto Tune." \
        "    Skipped: run ./install.sh first, it builds Auto Tune."
fi

t "7/7 Rechten nu meteen toepassen" \
    "7/7 Applying permissions now"
udevadm control --reload
/usr/local/lib/msi-center/msi-center-apply perms
# Koptelefoon: regel meteen toepassen als de dongle er al in zit.
for h in /sys/class/hidraw/*; do
    if grep -qs '^HID_ID=0003:00001532:00000574$' "$h/device/uevent"; then
        udevadm trigger --action=change --settle "$h"
    fi
done

echo
t "Klaar. Was dit de eerste keer? Log dan uit en weer in, zodat je account lid is van groep 'msi'." \
    "Done. Was this the first time? Then log out and back in, so your account joins group 'msi'."
