# MSI Center for Linux

[Nederlands](README.md)

A small, fast app for MSI laptops on Linux: performance, fans, battery, sensors and your headset in one window.

<p align="center"><img src="docs/screenshots/en/overzicht.png" width="420" alt="Overview tab with CPU, GPU, memory, fans and battery"></p>

- **Light:** starts in about 0.2 seconds and uses about 23 MB of memory (26 MB while the NVIDIA GPU is awake).
- **Nothing in the background:** close the window and the app is really gone.
- **Power-friendly:** it only measures while the window is open and visible, and never wakes the NVIDIA GPU.
- **Careful:** all laptop settings go through the `msi-ec` driver and the kernel. The app never writes to the EC chip itself.

> This is a hobby project. It is not made or endorsed by MSI or Razer. Use it at your own risk.

## Will it work for me?

| | |
|---|---|
| **Tested on** | Only an MSI Stealth 15 A13VF with CachyOS, KDE Plasma and Wayland |
| **Other MSI laptops** | Should work if [msi-ec](https://github.com/BeardOverflow/msi-ec) supports your model, with Intel or AMD. Untested. The app hides what your laptop can't do |
| **Desktop PCs** | Overview and Audio only, because msi-ec is made for laptops. Untested |
| **Other distributions** | Untested. The package is for Arch, CachyOS and other Arch-based systems |
| **Auto Tune** | Only tested on one laptop with an RTX 40 series card (RTX 4060) and an Intel i7-13620H. Works only on laptops with Intel and NVIDIA; otherwise the app hides the tab. See [Auto Tune](#auto-tune) |
| **Headset** | Tested with the Razer Barracuda X Chroma and its USB dongle (`1532:0574`). For others, see [Other headsets](#other-headsets) |
| **Language** | English and Dutch. The app follows your system, and you can change it under Settings |

## The tabs

**Overview**, shown above: CPU, GPU, memory, fans, battery, disks and network, with graphs of the last minute.

| Performance | Battery | System |
|---|---|---|
| <img src="docs/screenshots/en/prestaties.png" width="260" alt="Performance tab"> | <img src="docs/screenshots/en/batterij.png" width="260" alt="Battery tab"> | <img src="docs/screenshots/en/systeem.png" width="260" alt="System tab"> |
| Shift mode (Eco, Comfort, Turbo), fan mode, Cooler Boost and GPU mode | Battery health, charge limit (60, 80, 100 % or the slider), Super Battery and [calibration](#battery-calibration) | Webcam on/off, swap the Fn and Windows keys, keyboard backlight |

| Audio: Equalizer | Audio: Lighting | Audio: Other |
|---|---|---|
| <img src="docs/screenshots/en/audio-equalizer.png" width="260" alt="Equalizer"> | <img src="docs/screenshots/en/audio-verlichting.png" width="260" alt="Lighting"> | <img src="docs/screenshots/audio-overig.png" width="260" alt="Sidetone and auto power-off"> |
| 10 bands (±12 dB) through PipeWire, presets and your own presets. Keeps working when the app is closed | Static, breathing, spectrum, wave or off. Animated effects only run while the app is open | Sidetone and automatic power-off, remembered by the headset (photo in Dutch) |

**Settings**: profiles for gaming, work and silence, accent colour, language, start at login, and restoring your settings after a reboot.

<img src="docs/screenshots/en/instellingen.png" width="260" alt="Settings tab">

## Battery calibration

For when the battery percentage is no longer right. The app charges the battery fully, lets it drain to 7 % and charges it fully again. Linux cannot drain the battery while the charger is connected, so you get a notification when to unplug it and when to plug it back in. Your own charge limit comes back afterwards. If you close the app halfway, it continues when you open it again. Once every few months is enough. Tested with a simulated battery, not yet with a full cycle on a real one.

## Auto Tune

> **Only tested on an RTX 40 series card**, and to be exact on one laptop: an MSI Stealth 15 A13VF with an RTX 4060 and an Intel i7-13620H. The full run passed there, with a 35-minute final test without errors: the graphics card got 3 % faster at 15 % less power, the processor 7 % slower at 21 % less power. Other laptops may behave differently. Use it at your own risk.
>
> Auto Tune is new and not in the 0.3 package yet. To try it now, [build it yourself](#build-it-yourself).

<img src="docs/screenshots/en/auto-tune.png" width="260" alt="Auto Tune tab">

Auto Tune finds settings that let your processor and NVIDIA card do more per watt. One click on **Start Auto Tune**, and after about 50 minutes a table shows the difference.

| Step | What happens |
|---|---|
| Measuring | Speed, power and temperature at factory settings |
| Processor | Lowers the power limit step by step. This may cost at most 8 % speed under full load |
| Graphics card, core | Raises the clock offset by 30 MHz at a time until there is an error (at most +240), then stays 45 MHz below the last good value |
| Graphics card, clock | Finds the most efficient maximum clock that is at least as fast as factory |
| Video memory | Only if you turn it on |
| Final test | 35 minutes of calculations with error checking: first together, then separately |

**Safety**
- Never more voltage, and never a higher power limit than factory. BIOS locks are left alone.
- Stops at once at 97 °C (processor) or 86 °C (graphics card), on a calculation error, a driver error, or when the charger is unplugged.
- Everything is temporary while searching. If the laptop freezes, a reboot brings everything back, and Auto Tune stays below that value next time.
- If the laptop did not shut down cleanly while the settings were on, it starts at factory settings. Holding the power button counts too.
- **Restore factory settings** is always one click away.

**Good to know**
- The graphics card is tested with calculations, not with real 3D images. If you see glitches or a game crashes, restore factory settings.
- If your processor already gets hotter than 97 °C under full load at factory settings, Auto Tune stops at the first measurement.
- Needs `stress-ng` and NVIDIA driver 555 or newer.

In a terminal (the package puts it in `/usr/lib/msi-center`):
```bash
/usr/local/lib/msi-center/msi-autotune status
```
With `sudo` you can also use `detect` (what can my laptop do?), `tune --proef` (a short trial run that keeps nothing) and `reset`. The log is in `/var/log/msi-autotune.log`.

## Other headsets

- **Equalizer and volume** work with any headset or headphones: choose yours in the Audio tab and click **Set up**.
- **Battery, sidetone, automatic power-off, lighting on/off and more** work through [HeadsetControl](https://github.com/Sapd/HeadsetControl), which knows many models from Logitech, SteelSeries, HyperX, Corsair and others. [Check the list](https://github.com/Sapd/HeadsetControl#supported-devices) for yours. The app only shows what HeadsetControl reports for your headset.

I don't own any of these headsets, so I could only test this part with example data. Please [open an issue](https://github.com/kefke99/msi-center-linux/issues) to tell me if yours works.

## Install (Arch, CachyOS)

1. **MSI laptop? Install the driver** from the AUR. You also need your kernel's headers (for example `linux-cachyos-headers`). Skip this step on a desktop PC.
   ```bash
   paru -S msi-ec-dkms-git
   ```
2. **Download the app:**
   ```bash
   curl -LO https://github.com/kefke99/msi-center-linux/releases/latest/download/msi-center-linux-x86_64.pkg.tar.zst
   ```
3. **Install it:**
   ```bash
   sudo pacman -U msi-center-linux-x86_64.pkg.tar.zst
   ```
4. **Restart your computer once.** You will find **MSI Center** in the start menu.

The package also sets up access for your account and a service that restores your settings once at boot. To update, repeat steps 2 and 3.

**Meta+Alt+M** switches to the next shift mode (KDE Plasma). To switch GPU mode you also need `envycontrol` from the AUR.

## Uninstall

```bash
sudo pacman -R msi-center-linux
```

The driver stays installed. Your own app settings stay in `~/.config/msi-center`; you can delete that folder.

## Build it yourself

You need `rust` and `git`.

```bash
git clone https://github.com/kefke99/msi-center-linux.git
```
```bash
cd msi-center-linux
```
```bash
./install.sh
```
```bash
sudo ./system/install-system.sh
```

Then log out and back in. `./uninstall.sh` removes everything again. Run it before you switch to the package: the two can't be installed together.

## Credits

- [msi-ec](https://github.com/BeardOverflow/msi-ec), the driver behind the laptop features
- [HeadsetControl](https://github.com/Sapd/HeadsetControl), for all other headsets
- [OpenRazer #2704](https://github.com/openrazer/openrazer/issues/2704), [batterywatch](https://github.com/itayavra/batterywatch), [razer-headset-linux](https://github.com/Godera3/razer-headset-linux), [Periphera](https://github.com/AUSSIEbattler96-AI/Periphera) and OpenRGB, for the Razer headset research
- Built with the help of [Claude Code](https://claude.com/claude-code)

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="140" alt="Made with Slint"></a>

## License

[MIT](LICENSE). MSI, Razer and NVIDIA are trademarks of their owners.
