#!/bin/bash
# MSI Center - systeemdeel verwijderen. Start met: sudo ./system/uninstall-system.sh
set -uo pipefail

# Nederlands als je systeem Nederlands is, anders Engels.
case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in nl*) NL=1 ;; *) NL= ;; esac
t() { if [ -n "$NL" ]; then echo "$1"; else echo "$2"; fi; }
if [ "$EUID" -ne 0 ]; then
    t "Start dit script met sudo: sudo ./system/uninstall-system.sh" \
        "Run this script with sudo: sudo ./system/uninstall-system.sh"
    exit 1
fi

if [ -x /usr/local/lib/msi-center/msi-autotune ] && ! /usr/local/lib/msi-center/msi-autotune reset; then
    t "Auto Tune kon niet meteen terugzetten. Na een herstart staat alles weer op fabriek." \
        "Auto Tune could not restore right away. After a reboot everything is back to factory settings."
fi
systemctl disable --now msi-autotune.service msi-autotune-resume.service 2>/dev/null
rm -f /etc/systemd/system/msi-autotune.service /etc/systemd/system/msi-autotune-resume.service
rm -f /usr/share/polkit-1/actions/org.msicenter.autotune.policy
rm -rf /var/lib/msi-autotune
systemctl disable msi-center-restore.service 2>/dev/null
rm -f /etc/systemd/system/msi-center-restore.service
rm -f /etc/udev/rules.d/99-msi-center.rules
rm -f /etc/udev/rules.d/70-msi-center-headset.rules
rm -f /usr/share/polkit-1/actions/org.msicenter.gpumode.policy
rm -rf /usr/local/lib/msi-center
rm -rf /var/lib/msi-center
if [ -n "${SUDO_USER:-}" ]; then
    gpasswd -d "$SUDO_USER" msi 2>/dev/null
fi
groupdel msi 2>/dev/null
systemctl daemon-reload
udevadm control --reload

t "Systeemdeel van MSI Center verwijderd. Na een herstart zijn alle rechten weer standaard." \
    "MSI Center system part removed. After a reboot all permissions are back to default."
