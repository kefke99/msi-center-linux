# MSI Center for Linux

[Nederlands](README.md)

A small, fast app for MSI laptops on Linux: performance, fans, battery, sensors and a Razer headset in one window.

<p align="center"><img src="docs/screenshots/overzicht.png" width="420" alt="Overview tab with CPU, GPU, memory, fans and battery"></p>

- **Light:** starts in about 0.2 seconds and uses about 22 MB of memory (26 MB while the NVIDIA GPU is awake).
- **Nothing in the background:** close the window and the app is really gone.
- **Power-friendly:** it only measures while the window is open and visible, and never wakes the NVIDIA GPU.
- **Careful:** all laptop settings go through the `msi-ec` driver and the kernel. The app never writes to the EC chip itself.

> This is a hobby project. It is not made or endorsed by MSI or Razer. Use it at your own risk.

## Will it work for me?

| | |
|---|---|
| **Tested on** | Only an MSI Stealth 15 A13VF with CachyOS, KDE Plasma and Wayland |
| **Other MSI laptops** | May work if [msi-ec](https://github.com/BeardOverflow/msi-ec) supports your model, but untested. The app hides what your laptop can't do |
| **Other distributions** | Untested. The steps below are for Arch and CachyOS |
| **Headset** | Only the Razer Barracuda X Chroma with its USB dongle (`1532:0574`). Everything else works without it |
| **Language** | The app and its scripts are in Dutch |

## The tabs

**Overzicht (Overview)**, shown above: CPU, GPU, memory, fans, battery, disks and network, with graphs of the last minute.

| Prestaties (Performance) | Batterij (Battery) | Systeem (System) |
|---|---|---|
| <img src="docs/screenshots/prestaties.png" width="260" alt="Performance tab"> | <img src="docs/screenshots/batterij.png" width="260" alt="Battery tab"> | <img src="docs/screenshots/systeem.png" width="260" alt="System tab"> |
| Shift mode (Eco, Comfort, Turbo), fan mode, Cooler Boost and GPU mode | Battery health, charge limit (60, 80, 100 % or the slider) and Super Battery | Webcam on/off, swap the Fn and Windows keys, keyboard backlight |

| Audio: Equalizer | Audio: Verlichting (Lighting) | Audio: Overig (Other) |
|---|---|---|
| <img src="docs/screenshots/audio-equalizer.png" width="260" alt="Equalizer"> | <img src="docs/screenshots/audio-verlichting.png" width="260" alt="Lighting"> | <img src="docs/screenshots/audio-overig.png" width="260" alt="Sidetone and auto power-off"> |
| 10 bands (±12 dB) through PipeWire, presets and your own presets. Keeps working when the app is closed | Static, breathing, spectrum, wave or off. Animated effects only run while the app is open | Sidetone and automatic power-off, remembered by the headset |

**Instellingen (Settings)**: profiles for gaming, work and silence, accent colour, start at login, and restoring your settings after a reboot.

<img src="docs/screenshots/instellingen.png" width="260" alt="Settings tab">

## Install (Arch, CachyOS)

1. Install Rust and git:
   ```bash
   sudo pacman -S --needed rust git
   ```
2. Install the driver from the AUR. You also need your kernel's headers (for example `linux-cachyos-headers`). Reboot afterwards.
   ```bash
   paru -S msi-ec-dkms-git
   ```
3. Get the code:
   ```bash
   git clone https://github.com/GEBRUIKERSNAAM/msi-center-linux.git
   ```
   ```bash
   cd msi-center-linux
   ```
4. Build and install the app (without `sudo`). If you have the headset, plug in the dongle first: the equalizer is only set up when it is found.
   ```bash
   ./install.sh
   ```
5. Install the system part. It creates the group `msi`, adds udev rules so the app can change settings without root, and adds a service that runs once at boot to restore your settings:
   ```bash
   sudo ./system/install-system.sh
   ```
6. **Log out and back in.** You will find **MSI Center** in the start menu.

**Meta+Alt+M** switches to the next shift mode (KDE Plasma). To switch GPU mode you also need `envycontrol` from the AUR.

## Uninstall

```bash
./uninstall.sh
```

This removes the app and the system part. The driver and Rust stay installed.

## Credits

- [msi-ec](https://github.com/BeardOverflow/msi-ec), the driver behind the laptop features
- [OpenRazer #2704](https://github.com/openrazer/openrazer/issues/2704), [batterywatch](https://github.com/itayavra/batterywatch), [razer-headset-linux](https://github.com/Godera3/razer-headset-linux), [Periphera](https://github.com/AUSSIEbattler96-AI/Periphera) and OpenRGB, for the headset research
- Built with the help of [Claude Code](https://claude.com/claude-code)

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="140" alt="Made with Slint"></a>

## License

[MIT](LICENSE). MSI, Razer and NVIDIA are trademarks of their owners.
