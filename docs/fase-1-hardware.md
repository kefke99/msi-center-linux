# Fase 1 – Hardware-onderzoek (14 december 2026)

## Laptop

| | |
|---|---|
| Model | MSI Stealth 15 A13VF (bord MS-16V6, SKU 16V6.1) |
| BIOS | E16V6IMS.111 (01-09-2025) |
| EC-firmware | 16V6EMS1.104 (21-07-2023) |
| CPU / GPU | Intel Core i7-13620H + NVIDIA RTX 4060 Laptop (hybride, met MUX) |

## Driver

- De `msi-ec` die in de kernel zit, kent deze firmware niet ("Firmware version is not supported").
- De GitHub-versie (`msi-ec-dkms-git`, AUR) wel: `"16V6EMS1.1", // Stealth 15 A13V` → configuratie `CONF_G2_1`.
- Geïnstalleerd via DKMS (bouwt mee bij elke kernelupdate, ook voor de LTS-kernel).

## Wat werkt

| Functie | Ondersteund | Aangestuurd via |
|---|---|---|
| Shift mode | Eco / Comfort / Turbo (geen Sport) | `/sys/devices/platform/msi-ec/shift_mode` |
| Fan mode | Auto / Silent / Advanced | `msi-ec/fan_mode` |
| Cooler Boost | ja | `msi-ec/cooler_boost` |
| Super Battery | ja | `msi-ec/super_battery` |
| Webcam aan/uit | ja (stond uit in de EC) | `msi-ec/webcam` |
| Fn/Win wisselen | ja | `msi-ec/fn_key` |
| Laadlimiet | ja | `/sys/class/power_supply/BAT1/charge_control_end_threshold` |
| Toetsenbordverlichting | 0–3 | `/sys/class/leds/msiacpi::kbd_backlight` |
| Fan-RPM | ja | hwmon `msi_wmi_platform` |
| CPU-temperatuur | ja | hwmon `coretemp` |
| CPU-vermogen | ja (alleen root, via udev voor groep `msi`) | RAPL `intel-rapl:0/energy_uj` |
| GPU-gegevens | ja, alleen als de GPU wakker is | NVML |
| GPU-modus | Intel / Hybride via envycontrol; alleen-NVIDIA via MUX in BIOS | `envycontrol` + pkexec |

## Keuzes van Kevin

- GPU-modus, CPU-vermogen en Fan mode "Advanced": tonen (met uitleg).
- Techniek: Rust + Slint.
