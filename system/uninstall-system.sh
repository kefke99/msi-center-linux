#!/bin/bash
# MSI Center - systeemdeel verwijderen. Start met: sudo ./system/uninstall-system.sh
set -uo pipefail
if [ "$EUID" -ne 0 ]; then
    echo "Start dit script met sudo: sudo ./system/uninstall-system.sh"
    exit 1
fi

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

echo "Systeemdeel van MSI Center verwijderd. Na een herstart zijn alle rechten weer standaard."
